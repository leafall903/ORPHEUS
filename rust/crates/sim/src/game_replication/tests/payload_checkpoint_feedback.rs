use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_combat::PlayerBodyState,
    mover_settings::SOLDIER_BODY,
    pvp_mode::{PvpObjectiveRuntime, START_IMMEDIATELY, presentation},
    room_primitives::MAP_ENTITY_BIT,
    script_snapshot_wire::SnapshotEncoder,
    script_wire::Value as ScriptValue,
};

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 payload placement and native graph catalog"]
fn prepared_payload_checkpoint_dispatches_authored_feedback_in_order() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-checkpoint-feedback-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let node = input["rail_node"].as_u64().unwrap() as usize;
    let arrival = input["arrival_ms"].as_u64().unwrap();
    let actions = expected["actions"].as_array().unwrap();
    let positions: Vec<_> = actions
        .iter()
        .map(|row| row["position"].as_u64().unwrap() as u16)
        .collect();
    let attack_variable = expected["attacking_team_variable"].as_u64().unwrap() as u32;
    let team_value = ScriptValue::Integer(expected["attacking_team"].as_i64().unwrap());
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(
            guid(&input["map"]),
            guid(&input["mode"]),
            "",
            false,
            &[6, 6],
        )
        .unwrap();
    let card = PlayerCard::default();

    for feedback in [true, false] {
        let mut map = map.clone();
        if !feedback {
            let waypoint = map
                .payload_route
                .as_mut()
                .unwrap()
                .waypoints
                .get_mut(&node)
                .unwrap();
            let binding = waypoint
                .script_bindings
                .iter_mut()
                .find(|row| u64::from(row.graph) == input["waypoint_graph"].as_u64().unwrap())
                .unwrap();
            binding.variables.insert(
                input["feedback_variable"].as_u64().unwrap() as u32,
                serde_json::json!(false),
            );
        }
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let mut tick = FIRST_TICK;
        let mut step = |scene: &mut PreparedScene, ms| {
            tick += 1;
            let now = Duration::from_millis(ms);
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, tick, now).unwrap();
            (tick, now)
        };
        step(&mut scene, 0);
        step(&mut scene, 30_000);
        let before = step(&mut scene, 75_000);
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!("missing prepared Escort round");
        };
        let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
        round.mover.distance = round.mover.track.node_distances[node] - 0.01;
        round.mover.next_route_event = node;
        let [x, y, z] = round.pose().position;
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 1, [x, y + 1.0, z], 0)
            .unwrap();
        let attacker = BodyId {
            entity: 0xa000_0100,
            generation: 1,
        };
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                attacker, 1, 1, 1, SOLDIER, mover, None, FIRST_TICK, None,
            ))
            .unwrap();
        let enqueue = |world: &mut WorldDelivery, scene: &PreparedScene, team, (frame, now)| {
            world
                .queue_custom_mode_presentation(scene, frame, team, now)
                .unwrap();
        };
        let join = |scene: &PreparedScene, owner, team, (frame, now)| {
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
                    frame,
                )
                .unwrap();
            for _ in 0..24 {
                enqueue(&mut world, scene, team, (frame, now));
                flush(&mut world);
            }
            drop(world.take_payload_cues());
            world
        };
        let mut attack = join(&scene, OWNER, 1, before);
        let mut defense = join(&scene, OWNER + 0x100, 0, before);
        step(&mut scene, arrival);
        let at = step(&mut scene, arrival + 16);
        let round = scene.payload_round().unwrap();
        assert_eq!(
            round.stage as u64,
            expected["checkpoint_stage"].as_u64().unwrap()
        );
        let (graphs, codecs) = scene.payload_presentation().unwrap();
        let projected = presentation::cart(
            graphs,
            round,
            scene.simulation().cart_progress().unwrap(),
            false,
            at.1.as_secs_f64(),
            None,
        )
        .unwrap();
        let graph = graphs.graph(projected.instances[&1].graph).unwrap();
        for (&position, row) in positions.iter().zip(actions) {
            let action = graph
                .remote_node(row["remote_slot"].as_u64().unwrap() as usize)
                .unwrap();
            assert_eq!(action.pos, position);
            assert_eq!(
                action.literal_game_message_id(),
                Some(guid(&row["message"]))
            );
        }
        let dispatched: Vec<_> = projected
            .callouts
            .iter()
            .filter(|action| positions.contains(&action.callout.position))
            .collect();
        if feedback {
            assert_eq!(
                dispatched
                    .iter()
                    .map(|action| action.callout.position)
                    .collect::<Vec<_>>(),
                positions
            );
            assert_eq!(dispatched[0].values[&(1, attack_variable)], team_value);
            assert!(dispatched[1].values.is_empty());
        } else {
            assert!(dispatched.is_empty());
        }

        let encoder = SnapshotEncoder::new(graphs, codecs);
        let retired_graph = expected["retired_effect_graph"].as_u64().unwrap() as u32;
        let retired_stimulus = expected["retired_server_stimulus"].as_u64().unwrap();
        for (world, team) in [(&mut attack, 1), (&mut defense, 0)] {
            for action in &dispatched {
                let mut delivered = false;
                for _ in 0..24 {
                    let base = world.objective_views[&cart].snapshot.clone();
                    enqueue(world, &scene, team, at);
                    let view = &world.objective_views[&cart];
                    if view.snapshot.acknowledged_callout() != action.callout.serial {
                        flush(world);
                        continue;
                    }
                    let first = view.stream.delivered() + 1;
                    let last = view.stream.latest_data();
                    let mut expected = presentation::cart_with_attachments(
                        &encoder,
                        round,
                        scene.simulation(),
                        false,
                        at.1.as_secs_f64(),
                        Some(&base),
                    )
                    .unwrap();
                    let frame = encoder
                        .mounted_vm_delta(&base, &mut expected, last, &[])
                        .unwrap()
                        .unwrap();
                    assert_eq!(expected.acknowledged_callout(), action.callout.serial);
                    let chunk = crate::script_wire::chunk(&frame, first, last - first).unwrap();
                    let sent = send(world, cart);
                    assert_eq!(sent.update.chunk.as_ref(), Some(&chunk));
                    world.acknowledge(outcome(Arc::clone(&sent), false), at.1);
                    enqueue(world, &scene, team, at);
                    let retry = send(world, cart);
                    assert!(Arc::ptr_eq(&sent, &retry));
                    world.acknowledge(outcome(retry, true), at.1);
                    delivered = true;
                    break;
                }
                assert!(
                    delivered,
                    "checkpoint action {:?} for team {team}",
                    action.callout
                );
            }
            for _ in 0..12 {
                enqueue(world, &scene, team, at);
                flush(world);
            }
            assert!(
                !world
                    .payload_mode_view
                    .as_ref()
                    .unwrap()
                    .has_graph(retired_graph)
            );
            assert!(
                !world
                    .take_payload_cues()
                    .iter()
                    .any(|cue| u64::from(cue.stimulus) == retired_stimulus)
            );
        }
        let late = join(&scene, OWNER + 0x200, 0, at);
        let snapshot = &late.objective_views[&cart].snapshot;
        assert!(snapshot.callouts.is_empty());
        assert_eq!(
            snapshot.instance_variables(1).unwrap()[&attack_variable],
            team_value
        );
        assert_eq!(
            snapshot.acknowledged_callout(),
            projected.callouts.last().unwrap().callout.serial
        );
    }
}
