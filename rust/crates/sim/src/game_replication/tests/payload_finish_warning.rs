use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_content::MapCatalog,
    pvp_mode::{PvpObjectiveRuntime, START_IMMEDIATELY, presentation},
    room_primitives::MAP_ENTITY_BIT,
};

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 Escort placement graphs"]
fn prepared_cart_finish_warning_cancels_wait_and_replicates_authored_callout() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-finish-warning-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let expected = &fixture["expected"];
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let number = |name| expected[name].as_u64().unwrap() as usize;
    let music = number("music_state") as u16;
    let position = number("callout_position") as u16;
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(
            guid(&input["map"]),
            guid(&input["mode"]),
            "Escort",
            false,
            &[6, 6],
        )
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let cart = MAP_ENTITY_BIT | scene.payload_round().unwrap().payload_placeable.unwrap();
    let mut tick = FIRST_TICK;
    let mut step = |scene: &mut PreparedScene, ms, remaining: Option<f64>| {
        tick += 1;
        let now = Duration::from_millis(ms);
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        if let Some(remaining) = remaining {
            let Some(PvpObjectiveRuntime::Escort(round)) =
                scene.simulation_mut().pvp_objective_mut()
            else {
                panic!("expected Escort");
            };
            round.mover.distance = round.mover.track.total_length - remaining;
            round.mover.last_attacker = now.as_secs_f64();
        }
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
        (tick, now)
    };
    step(&mut scene, 0, None);
    step(&mut scene, 30_000, None);
    let active = step(&mut scene, 75_000, None);
    let card = PlayerCard::default();
    let queue = |world: &mut WorldDelivery, scene: &PreparedScene, team, (tick, now)| {
        world.present(scene, tick).unwrap();
        world
            .queue_custom_mode_presentation(scene, tick, team, now)
            .unwrap();
    };
    let settle = |world: &mut WorldDelivery, scene: &PreparedScene, team, stamp| {
        for _ in 0..24 {
            queue(world, scene, team, stamp);
            flush(world);
        }
    };
    let join = |scene: &PreparedScene, entity, team, stamp: (u32, Duration)| {
        let mut world = WorldDelivery::new(entity);
        world
            .start(
                scene,
                &PlayerAppearance {
                    entity,
                    slot: team as i8,
                    team,
                    card: &card,
                },
                stamp.0,
            )
            .unwrap();
        settle(&mut world, scene, team, stamp);
        world
    };
    let mut attack = join(&scene, OWNER, 1, active);
    let mut defense = join(&scene, OWNER + 0x100, 0, active);
    let mut sent_serial = None;
    for row in input["samples"].as_array().unwrap() {
        let ms = row[0].as_u64().unwrap();
        let stamp = step(&mut scene, ms, row[1].as_f64());
        let music_active = row[2].as_bool().unwrap();
        let expected_callouts = row[3].as_u64().unwrap() as usize;
        let (graphs, codecs) = scene.payload_presentation().unwrap();
        let snapshot = presentation::cart(
            graphs,
            scene.payload_round().unwrap(),
            scene.simulation().cart_progress().unwrap(),
            false,
            stamp.1.as_secs_f64(),
            None,
        )
        .unwrap();
        let mut actions = snapshot
            .callouts
            .iter()
            .filter(|action| action.callout.position == position);
        assert_eq!(actions.clone().count(), expected_callouts, "at {ms} ms");
        assert_eq!(
            snapshot.state_payload(1, music).is_some(),
            music_active,
            "at {ms} ms"
        );
        let action = actions.next_back().map(|action| action.callout);
        let graph = graphs.graph(snapshot.instances[&1].graph).unwrap();
        let publisher = graph.remote_node(number("music_remote")).unwrap();
        assert_eq!(publisher.state, Some(music));
        assert_eq!(
            publisher.literal_game_message_id(),
            Some(guid(&expected["music_message"]))
        );
        let notice = graph.remote_node(number("callout_remote")).unwrap();
        assert_eq!(notice.pos, position);
        assert_eq!(
            notice.literal_game_message_id(),
            Some(guid(&expected["callout_message"]))
        );
        for (world, team) in [(&mut attack, 1), (&mut defense, 0)] {
            if let Some(action) = action.filter(|action| Some(action.serial) != sent_serial) {
                let base = world.objective_views[&cart].snapshot.clone();
                queue(world, &scene, team, stamp);
                let view = &world.objective_views[&cart];
                assert_eq!(view.snapshot.acknowledged_callout(), action.serial);
                let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs);
                let first = view.stream.delivered() + 1;
                let last = view.stream.latest_data();
                let frame = encoder
                    .mounted_delta_with_actions(
                        Some(&base),
                        &view.snapshot,
                        last,
                        &[(action.instance, action.position)],
                    )
                    .unwrap()
                    .unwrap();
                let delta = crate::script_wire::chunk(&frame, first, last - first).unwrap();
                let sent = send(world, cart);
                assert_eq!(sent.update.chunk.as_ref(), Some(&delta));
                world.acknowledge(outcome(Arc::clone(&sent), false), stamp.1);
                queue(world, &scene, team, stamp);
                let retry = send(world, cart);
                assert!(Arc::ptr_eq(&sent, &retry));
                world.acknowledge(outcome(retry, true), stamp.1);
            }
            settle(world, &scene, team, stamp);
            let view = &world.objective_views[&cart].snapshot;
            assert_eq!(
                view.state_payload(1, music).is_some(),
                music_active,
                "team {team} at {ms} ms"
            );
            assert!(!world.take_payload_cues().iter().any(|cue| {
                Some(u64::from(cue.stimulus)) == expected["retired_server_stimulus"].as_u64()
            }));
        }
        if let Some(action) = action.filter(|action| Some(action.serial) != sent_serial) {
            let late = join(&scene, OWNER + 0x200, 0, stamp);
            let snapshot = &late.objective_views[&cart].snapshot;
            assert!(snapshot.state_payload(1, music).is_some());
            assert_eq!(snapshot.acknowledged_callout(), action.serial);
            assert!(snapshot.callouts.is_empty());
            sent_serial = Some(action.serial);
        }
    }
    assert!(sent_serial.is_some());
}
