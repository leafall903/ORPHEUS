use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_content::MapCatalog,
    pvp_mode::{MODE_HYBRID, PvpObjectiveRuntime, START_IMMEDIATELY, presentation},
    room_primitives::{ActorSample, MAP_ENTITY_BIT},
};

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 Escort and Hybrid placement graphs"]
fn prepared_cart_activation_sends_the_authored_callout_once() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-cart-activation-v1.json"
    ))
    .unwrap();
    let expected = &fixture["expected"];
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let number = |name| expected[name].as_u64().unwrap() as usize;
    let action_position = number("position") as u16;
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let card = PlayerCard::default();

    for mode_name in ["escort", "hybrid"] {
        let input = &fixture["input"][mode_name];
        let mode = guid(&input["mode"]);
        let map = catalog
            .game_map(guid(&input["map"]), mode, mode_name, false, &[6, 6])
            .unwrap();
        let point = map
            .objectives
            .iter()
            .find(|row| row.kind == "point")
            .map(|point| {
                let position = point.capture_boxes[0][4..7].try_into().unwrap();
                (
                    ActorSample::living(OWNER | 1, 1, position),
                    point.capture_seconds.unwrap().ceil() as u64,
                )
            });
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let cart = MAP_ENTITY_BIT | scene.payload_round().unwrap().payload_placeable.unwrap();
        let tick = |at| FIRST_TICK + at as u32;
        let sample = |scene: &mut PreparedScene, at, actors: &[ActorSample]| {
            let now = Duration::from_secs(at);
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            if mode == MODE_HYBRID {
                let PvpObjectiveRuntime::Hybrid(round) =
                    scene.simulation_mut().pvp_objective_mut().unwrap()
                else {
                    panic!("expected Hybrid")
                };
                round.advance(at as f64, actors);
                scene
                    .simulation_mut()
                    .sync_timed_objective(tick(at), now)
                    .unwrap();
            } else {
                let (room, queries) = scene.bot_simulation();
                room.finish_tick(&queries, tick(at), now).unwrap();
            }
            scene.advance_custom_mode(now, [1, 1]).unwrap();
        };
        let queue = |world: &mut WorldDelivery, scene: &PreparedScene, team, at| {
            world.present(scene, tick(at)).unwrap();
            world
                .queue_custom_mode_presentation(scene, tick(at), team, Duration::from_secs(at))
                .unwrap();
        };
        let join = |scene: &PreparedScene, owner, team, at| {
            let mut world = WorldDelivery::new(owner);
            world
                .start(
                    scene,
                    &PlayerAppearance {
                        entity: owner,
                        slot: team as i8,
                        team,
                        card: &card,
                    },
                    tick(at),
                )
                .unwrap();
            for _ in 0..24 {
                queue(&mut world, scene, team, at);
                flush(&mut world);
            }
            world
        };
        let project = |scene: &PreparedScene, at: u64| {
            let (graphs, _) = scene.payload_presentation().unwrap();
            presentation::cart(
                graphs,
                scene.payload_round().unwrap(),
                scene.simulation().cart_progress().unwrap(),
                false,
                at as f64,
                None,
            )
            .unwrap()
        };
        let callout_count = |snapshot: &ProjectedSnapshot| {
            snapshot
                .callouts
                .iter()
                .filter(|action| action.callout.position == action_position)
                .count()
        };
        sample(&mut scene, 0, &[]);
        sample(&mut scene, 30, &[]);
        let mut before_activation = 30;
        if mode == MODE_HYBRID {
            sample(&mut scene, 75, &[]);
            before_activation = 75;
        }
        assert_eq!(
            callout_count(&project(&scene, before_activation)),
            number("prior_actions")
        );
        let mut attack = join(&scene, OWNER, 1, before_activation);
        let mut defense = join(&scene, OWNER + 0x100, 0, before_activation);
        let active_at = if mode == MODE_HYBRID {
            let (actor, capture_seconds) = point.expect("Hybrid capture point");
            let at = 76 + capture_seconds;
            sample(&mut scene, 76, &[actor]);
            sample(&mut scene, at, &[actor]);
            at
        } else {
            sample(&mut scene, 75, &[]);
            75
        };
        let projected = project(&scene, active_at);
        assert_eq!(callout_count(&projected), number("activation_actions"));
        let action = projected
            .callouts
            .iter()
            .find(|action| action.callout.position == action_position)
            .unwrap()
            .callout;
        let (graphs, codecs) = scene.payload_presentation().unwrap();
        let graph = graphs
            .graph(projected.instances[&action.instance].graph)
            .unwrap();
        let node = graph.remote_node(number("remote_slot")).unwrap();
        assert_eq!(node.pos, action.position);
        assert_eq!(
            node.literal_game_message_id(),
            Some(guid(&expected["message"]))
        );
        let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs);
        let check_cues = |world: &mut WorldDelivery| {
            let retired = expected["retired_server_stimuli"].as_array().unwrap();
            assert!(!world.take_payload_cues().iter().any(|cue| {
                retired
                    .iter()
                    .any(|old| old.as_u64() == Some(u64::from(cue.stimulus)))
            }));
        };
        for (world, team) in [(&mut attack, 1), (&mut defense, 0)] {
            let mut delivered = false;
            for _ in 0..24 {
                let view = &world.objective_views[&cart];
                let base = view.snapshot.clone();
                assert_eq!(base.acknowledged_callout(), 0);
                queue(world, &scene, team, active_at);
                let view = &world.objective_views[&cart];
                if view.snapshot.acknowledged_callout() != action.serial {
                    flush(world);
                    continue;
                }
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
                let expected_delta =
                    crate::script_wire::chunk(&frame, first, last - first).unwrap();
                let sent = send(world, cart);
                assert_eq!(sent.update.chunk.as_ref(), Some(&expected_delta));
                world.acknowledge(
                    outcome(Arc::clone(&sent), false),
                    Duration::from_secs(active_at),
                );
                queue(world, &scene, team, active_at);
                let retry = send(world, cart);
                assert!(Arc::ptr_eq(&sent, &retry));
                world.acknowledge(outcome(retry, true), Duration::from_secs(active_at));
                delivered = true;
                break;
            }
            assert!(delivered, "{mode_name} team {team}");
            for _ in 0..10 {
                queue(world, &scene, team, active_at);
                flush(world);
            }
            check_cues(world);
            assert_eq!(
                world.objective_views[&cart].snapshot.acknowledged_callout(),
                action.serial
            );
        }
        let mut late = join(&scene, OWNER + 0x200, 0, active_at);
        let baseline = &late.objective_views[&cart].snapshot;
        assert!(baseline.callouts.is_empty());
        assert_eq!(baseline.acknowledged_callout(), action.serial);
        check_cues(&mut late);

        sample(&mut scene, active_at + 1, &[]);
        assert_eq!(
            callout_count(&project(&scene, active_at + 1)),
            number("activation_actions")
        );
    }
}
