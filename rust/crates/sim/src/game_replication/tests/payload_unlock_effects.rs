use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_content::MapCatalog,
    pvp_mode::{PvpObjectiveRuntime, START_IMMEDIATELY},
    room_primitives::{ActorSample, MAP_ENTITY_BIT},
    script_wire::Value as ScriptValue,
};

fn step(scene: &mut PreparedScene, tick: u32, at: Duration, actors: &[ActorSample]) {
    scene.advance_custom_mode(at, [1, 1]).unwrap();
    if let Some(PvpObjectiveRuntime::Hybrid(round)) = scene.simulation_mut().pvp_objective_mut() {
        round.advance(at.as_secs_f64(), actors);
        scene
            .simulation_mut()
            .sync_timed_objective(tick, at)
            .unwrap();
    } else {
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, tick, at).unwrap();
    }
    scene.advance_custom_mode(at, [1, 1]).unwrap();
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 payload placement graphs"]
fn prepared_cart_unlock_runs_placement_effects_on_the_authored_timer() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-cart-unlock-effects-v1.json"
    ))
    .unwrap();
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let expected = &contract["expected"];
    let expected_counter = expected["activation_counter"].as_i64().unwrap();
    let state = expected["state"].as_u64().unwrap() as u16;
    let progress_variable = expected["progress_variable"].as_u64().unwrap() as u32;
    let threshold_variable = expected["threshold_variable"].as_u64().unwrap() as u32;
    let threshold = expected["threshold"].as_f64().unwrap();
    let assert_threshold = |value: Option<&ScriptValue>| {
        let Some(ScriptValue::Float(value)) = value else {
            panic!("missing cart progress threshold");
        };
        assert!((value - threshold).abs() < 1e-6);
    };
    let tick = |at: Duration| FIRST_TICK + at.as_millis() as u32;
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let card = PlayerCard::default();
    for case in contract["input"]["cases"].as_array().unwrap() {
        let (mode_name, mode_field) = if case["hybrid"].as_bool().unwrap() {
            ("hybrid", "hybrid_mode")
        } else {
            ("escort", "escort_mode")
        };
        let map = catalog
            .game_map(
                guid(&case["map"]),
                guid(&contract["input"][mode_field]),
                mode_name,
                false,
                &[6, 6],
            )
            .unwrap();
        let capture = map
            .objectives
            .iter()
            .find(|row| row.kind == "point")
            .map(|point| {
                let position = point.capture_boxes[0][4..7].try_into().unwrap();
                let time = Duration::from_secs(point.capture_seconds.unwrap().ceil() as u64);
                (ActorSample::living(OWNER | 1, 1, position), time)
            });
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let cart = MAP_ENTITY_BIT | scene.payload_round().unwrap().payload_placeable.unwrap();
        let effect_graph = case["graph"].as_u64().map(|id| id as u32);
        if let Some(graph_id) = effect_graph {
            let graph = assets.graphs().graph(graph_id).unwrap();
            let remote = case["remote"].as_u64().unwrap() as usize;
            assert_eq!(graph.remote_node(remote).unwrap().state, Some(state));
            assert!(graph.entries.iter().flatten().any(|&pos| {
                graph.node(pos).unwrap().literal_game_message_id()
                    == Some(guid(&expected["message"]))
            }));
        }
        let mappings: Vec<_> = case["progress"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let graph_id = row[0].as_u64().unwrap() as u32;
                let state = row[1].as_u64().unwrap() as u16;
                let graph = assets.graphs().graph(graph_id).unwrap();
                let node = graph
                    .remote_node(row[2].as_u64().unwrap() as usize)
                    .unwrap();
                assert_eq!(node.state, Some(state));
                assert_eq!(node.class, "STUStatescriptStateDataFlowMapping");
                assert!(graph.entries.iter().flatten().any(|&pos| {
                    graph.node(pos).unwrap().literal_game_message_id()
                        == Some(guid(&expected["progress_message"]))
                }));
                (graph_id, state)
            })
            .collect();
        let assert_mappings = |scene: &PreparedScene, activation: Option<Duration>| {
            let vm = scene.simulation().cart_script_snapshot().unwrap();
            let mut active = Vec::new();
            for &(graph, state) in &mappings {
                let (&id, root) = vm
                    .instances
                    .iter()
                    .find(|(_, instance)| instance.graph == graph)
                    .unwrap();
                let running = root.states.get(&state).filter(|state| state.active);
                assert_eq!(
                    running.map(|state| (state.start_ms, state.activation)),
                    activation.map(|at| (at.as_millis() as u64, 1))
                );
                if running.is_some() {
                    assert_threshold(root.variables.get(&threshold_variable));
                    active.push((id, state));
                }
            }
            assert_eq!(
                vm.instances
                    .values()
                    .filter(|root| root.variables.contains_key(&threshold_variable))
                    .count(),
                active.len()
            );
            active
        };
        let assert_projected_mappings = |world: &WorldDelivery, active: &[(u16, u16)]| {
            let snapshot = &world.objective_views[&cart].snapshot;
            for &(instance, state) in active {
                assert!(snapshot.state_payload(instance, state).is_some());
                assert_threshold(
                    snapshot
                        .instance_variables(instance)
                        .unwrap()
                        .get(&threshold_variable),
                );
            }
        };
        let assert_projected_progress = |world: &WorldDelivery, sample: f64| {
            let view = &world.objective_views[&cart];
            let Some(ScriptValue::Float(progress)) =
                view.snapshot.entity_variables().get(&progress_variable)
            else {
                panic!("missing shared cart progress");
            };
            assert!((progress - sample).abs() < 1e-6);
        };

        let queue = |world: &mut WorldDelivery, scene: &PreparedScene, team, at| {
            world.present(scene, tick(at)).unwrap();
            world
                .queue_custom_mode_presentation(scene, tick(at), team, at)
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
        let battle = Duration::from_secs(75);
        for at in [Duration::ZERO, Duration::from_secs(30)] {
            step(&mut scene, tick(at), at, &[]);
        }
        assert_mappings(&scene, None);
        let delay = Duration::from_millis(case["delay_ms"].as_u64().unwrap());
        let (prior, activation, deadline) = if let Some((actor, capture_time)) = capture {
            step(&mut scene, tick(battle), battle, &[]);
            assert_mappings(&scene, None);
            let capture_start = battle + Duration::from_secs(1);
            let handoff = capture_start + capture_time;
            for at in [capture_start, handoff] {
                step(&mut scene, tick(at), at, &[actor]);
            }
            let deadline = handoff + delay;
            let prior = deadline - Duration::from_millis(1);
            step(&mut scene, tick(prior), prior, &[]);
            (prior, handoff, deadline)
        } else {
            assert!(delay.is_zero());
            (Duration::from_secs(30), battle, battle)
        };
        let instance = effect_graph.map(|graph_id| {
            scene
                .simulation()
                .cart_script_snapshot()
                .unwrap()
                .instances
                .iter()
                .find_map(|(&id, instance)| (instance.graph == graph_id).then_some(id))
                .unwrap()
        });
        let mut attack = join(&scene, OWNER, 1, prior);
        let mut defense = join(&scene, OWNER + 0x100, 0, prior);
        let before_unlock = assert_mappings(&scene, (activation < deadline).then_some(activation));
        for world in [&attack, &defense] {
            assert_projected_mappings(world, &before_unlock);
            if let Some(instance) = instance {
                let snapshot = &world.objective_views[&cart].snapshot;
                assert_eq!(Some(snapshot.instances[&instance].graph), effect_graph);
                assert_eq!(
                    snapshot.state_payload(instance, state).is_none(),
                    expected["inactive_before_deadline"].as_bool().unwrap()
                );
            }
        }

        step(&mut scene, tick(deadline), deadline, &[]);
        let vm = scene.simulation().cart_script_snapshot().unwrap();
        if let Some(instance) = instance {
            let effect = &vm.instances[&instance].states[&state];
            assert!(effect.active);
            assert_eq!(effect.start_ms, deadline.as_millis() as u64);
            assert_eq!(i64::from(effect.activation), expected_counter);
        }
        let active = assert_mappings(&scene, Some(activation));
        let counter = |world: &WorldDelivery| {
            world.objective_views[&cart]
                .snapshot
                .state_payload(instance?, state)
                .and_then(|effect| effect.get("counter"))
                .cloned()
        };
        let expected_effect = instance.map(|_| ScriptValue::Integer(expected_counter));
        for (world, team) in [(&mut attack, 1), (&mut defense, 0)] {
            if instance.is_none() {
                for _ in 0..24 {
                    queue(world, &scene, team, deadline);
                    flush(world);
                }
                assert_projected_mappings(world, &active);
                continue;
            }
            for _ in 0..24 {
                queue(world, &scene, team, deadline);
                if counter(world).is_some() {
                    break;
                }
                flush(world);
            }
            assert_eq!(counter(world), expected_effect);
            let sent = send(world, cart);
            world.acknowledge(outcome(Arc::clone(&sent), false), deadline);
            queue(world, &scene, team, deadline);
            let retry = send(world, cart);
            assert_eq!(
                Arc::ptr_eq(&sent, &retry),
                expected["retry_preserves_chunk"].as_bool().unwrap()
            );
            world.acknowledge(outcome(retry, true), deadline);
            let view = &world.objective_views[&cart];
            assert_eq!(view.stream.delivered(), view.stream.latest_data());
            assert_projected_mappings(world, &active);
        }

        let later = deadline + Duration::from_millis(1);
        step(&mut scene, tick(later), later, &[]);
        let late = join(&scene, OWNER + 0x200, 0, later);
        assert_eq!(
            counter(&late).is_some(),
            instance.is_some() && expected["late_join_has_active_state"].as_bool().unwrap()
        );
        assert_eq!(counter(&late), expected_effect);
        assert_projected_mappings(&late, &active);

        let travel = later + Duration::from_secs(10);
        step(&mut scene, tick(travel), travel, &[]);
        let samples = contract["input"]["rail_samples"].as_array().unwrap();
        for (index, sample) in samples.iter().enumerate() {
            let sample = sample.as_f64().unwrap();
            let at = travel + Duration::from_millis(index as u64 + 1);
            let round = match scene.simulation_mut().pvp_objective_mut().unwrap() {
                PvpObjectiveRuntime::Escort(round) => round,
                PvpObjectiveRuntime::Hybrid(round) => &mut round.escort,
                _ => panic!("expected timed payload room"),
            };
            round.mover.distance = sample * round.mover.track.total_length;
            scene
                .simulation_mut()
                .sync_timed_objective(tick(at), at)
                .unwrap();
            assert_eq!(assert_mappings(&scene, Some(activation)), active);
            for (world, team) in [(&mut attack, 1), (&mut defense, 0)] {
                queue(world, &scene, team, at);
                assert_projected_mappings(world, &active);
                assert_projected_progress(world, sample);
                let sent = send(world, cart);
                world.acknowledge(outcome(Arc::clone(&sent), false), at);
                queue(world, &scene, team, at);
                let retry = send(world, cart);
                assert!(Arc::ptr_eq(&sent, &retry));
                world.acknowledge(outcome(retry, true), at);
            }
            if index + 1 == samples.len() {
                let late = join(&scene, OWNER + 0x300, 0, at);
                assert_projected_mappings(&late, &active);
                assert_projected_progress(&late, sample);
            }
        }
    }
}
