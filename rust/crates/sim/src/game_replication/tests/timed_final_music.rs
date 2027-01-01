use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_content::MapCatalog, pvp_mode::START_IMMEDIATELY, script_expr, world::GAME_MODE_ENTITY,
};

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 timed objective mode graphs and placements"]
fn prepared_timed_rooms_publish_final_music_from_the_mode_clock() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-mode-final-music-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let stack = expected["clock_stack"].as_u64().unwrap() as u16;
    let publisher = expected["publisher"].as_u64().unwrap() as u16;
    let rounded = expected["rounded_clock"].as_u64().unwrap() as u32;
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let card = PlayerCard::default();
    let queue = |peer: &mut WorldDelivery, scene: &PreparedScene, team, (tick, now)| {
        peer.present(scene, tick).unwrap();
        peer.queue_custom_mode_presentation(scene, tick, team, now)
            .unwrap();
    };
    let deliver = |peer: &mut WorldDelivery, scene: &PreparedScene, team, stamp| {
        for _ in 0..24 {
            queue(peer, scene, team, stamp);
            flush(peer);
        }
    };
    let join = |scene: &PreparedScene, entity, team, stamp: (u32, Duration)| {
        let mut peer = WorldDelivery::new(entity);
        peer.start(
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
        deliver(&mut peer, scene, team, stamp);
        peer
    };
    let check_peer = |peer: &WorldDelivery, clock: Option<f64>, published| {
        let mode = peer.payload_mode_view.as_ref().unwrap();
        assert_eq!(mode.state_payload(1, stack).is_some(), clock.is_some());
        assert_eq!(mode.state_payload(1, publisher).is_some(), published);
        assert_eq!(
            mode.entity_variables()
                .get(&rounded)
                .map(script_expr::to_float),
            clock
        );
    };

    for room in input["rooms"].as_array().unwrap() {
        let mode_id = guid(&room["mode"]);
        let graph_id = assets
            .graphs()
            .mode_scripts(mode_id)
            .unwrap()
            .graph
            .unwrap();
        let graph = assets.graphs().graph(graph_id).unwrap();
        for (remote, state) in [
            ("clock_stack_remote", stack),
            ("publisher_remote", publisher),
        ] {
            let node = graph
                .remote_node(expected[remote].as_u64().unwrap() as usize)
                .unwrap();
            assert_eq!(node.state, Some(state));
        }
        assert_eq!(
            graph
                .state(usize::from(publisher))
                .unwrap()
                .literal_game_message_id(),
            Some(guid(&expected["message"]))
        );

        let map = catalog
            .game_map(
                guid(&room["map"]),
                mode_id,
                room["name"].as_str().unwrap(),
                false,
                &[6, 6],
            )
            .unwrap();
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let mut tick = FIRST_TICK;
        let mut step = |scene: &mut PreparedScene, now| {
            tick += 1;
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, tick, now).unwrap();
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            (tick, now)
        };
        step(&mut scene, Duration::ZERO);
        let setup = step(&mut scene, Duration::from_secs(30));
        let mut attack = join(&scene, OWNER, 1, setup);
        let mut defense = join(&scene, OWNER + 0x100, 0, setup);
        check_peer(&attack, None, false);
        check_peer(&defense, None, false);
        step(&mut scene, Duration::from_secs(75));

        // Hybrid still has the capture point active here.
        let deadline = scene
            .capture_round()
            .map(|round| round.deadline)
            .or_else(|| scene.payload_round().map(|round| round.deadline))
            .map(Duration::from_secs_f64)
            .unwrap();
        for row in input["samples"].as_array().unwrap() {
            let now = deadline - Duration::from_millis(row["remaining_ms"].as_u64().unwrap());
            let stamp = step(&mut scene, now);
            let clock = row["rounded_seconds"].as_f64();
            let published = row["published"].as_bool().unwrap();
            let music = scene
                .simulation()
                .timed_objectives()
                .unwrap()
                .final_music
                .as_ref();
            assert_eq!(
                music.map(|view| (view.stack.state, script_expr::to_float(&view.rounded.1))),
                clock.map(|seconds| (stack, seconds))
            );
            assert_eq!(
                music.and_then(|view| view.publisher),
                published.then_some(publisher)
            );

            for (peer, team) in [(&mut attack, 1), (&mut defense, 0)] {
                if row["retry"].as_bool() == Some(true) {
                    queue(peer, &scene, team, stamp);
                    check_peer(peer, clock, published);
                    let sent = send(peer, GAME_MODE_ENTITY);
                    peer.acknowledge(outcome(Arc::clone(&sent), false), now);
                    let retry = send(peer, GAME_MODE_ENTITY);
                    assert!(Arc::ptr_eq(&sent, &retry));
                    peer.acknowledge(outcome(retry, true), now);
                }
                deliver(peer, &scene, team, stamp);
                check_peer(peer, clock, published);
            }
            if row["late_join"].as_bool() == Some(true) {
                let late = join(&scene, OWNER + 0x200, 0, stamp);
                check_peer(&late, clock, published);
            }
        }
    }
}
