use std::time::Duration;

use super::{
    super::{CartProgress, RoomSimulation},
    *,
};
use crate::{
    pvp_mode::START_IMMEDIATELY,
    script_expr::{Scope, Variable},
    script_wire::Value,
    world::GAME_MODE_ENTITY,
};

fn assert_cart_gate_tags(cart: &CartProgress, expected: &serde_json::Value) {
    let expected = expected.as_array().unwrap();
    assert_eq!(expected.len(), 2);
    for (variable, tag) in [12576, 12577].into_iter().zip(expected) {
        let tag = tag
            .as_str()
            .map(|tag| orpheus_core::parse_guid(tag).unwrap())
            .unwrap_or(0);
        assert_eq!(
            cart.vm.resolved_variable(
                ROOT_INSTANCE,
                Variable {
                    scope: Scope::Instance,
                    id: variable,
                },
            ),
            Some(Value::Asset(tag)),
        );
    }
}

fn assert_cart_gate_publication(
    room: &mut RoomSimulation,
    cart_wire: u32,
    expected: &serde_json::Value,
    mode_contract: &serde_json::Value,
) {
    let publications = room.world.resource_scope(
        |ecs, mut cart: bevy_ecs::change_detection::Mut<'_, CartProgress>| {
            let subject = cart.subject;
            cart.vm
                .room_publications(&mut RoomScriptWorld::new(ecs, subject))
                .unwrap()
        },
    );
    let mut gates = publications
        .iter()
        .filter(|publication| publication.message.id == CART_GATE_TARGETS);
    let publication = gates.next().expect("cart gate publication");
    assert!(gates.next().is_none());
    assert_eq!(publication.source.entity, cart_wire);
    assert_eq!(
        publication.recipients.as_deref(),
        Some(&[GAME_MODE_ENTITY][..])
    );
    let parameters = &publication.message.parameters;
    for (parameter, placeables) in [0x054a, 0x054b]
        .into_iter()
        .zip(expected.as_array().unwrap())
    {
        let expected: Vec<_> = placeables
            .as_array()
            .unwrap()
            .iter()
            .map(|placeable| Value::Entity(MAP_ENTITY_BIT | placeable.as_u64().unwrap() as u32))
            .collect();
        match &parameters[&parameter] {
            Value::Null => assert!(expected.is_empty()),
            Value::Array(values) => assert_eq!(values, &expected),
            value => panic!("unexpected gate targets {value:?}"),
        }
    }
    assert!(!script_expr::truthy(&parameters[&0x054c]));

    let topic = |key: &str| orpheus_core::parse_guid(mode_contract[key].as_str().unwrap()).unwrap();
    let (request, opened, closed) = (
        topic("request"),
        topic("opened_notice"),
        topic("closed_notice"),
    );
    assert_eq!(topic("subscription"), CART_GATE_TARGETS);
    let publications = room.mode_gate_publications().unwrap();
    let mut actual = Vec::new();
    for publication in publications {
        let topic = publication.message.id;
        if ![request, opened, closed].contains(&topic) {
            continue;
        }
        assert_eq!(publication.source.entity, GAME_MODE_ENTITY);
        let targets = publication.recipients.expect("directed gate provider");
        let opening = match topic {
            topic if topic == request => {
                let parameters = &publication.message.parameters;
                assert_eq!(parameters.len(), 3);
                for parameter in mode_contract["startup_parameters"].as_array().unwrap() {
                    let parameter = parameter.as_u64().unwrap() as u32;
                    assert!(matches!(&parameters[&parameter], Value::Array(values)
                        if values.len() == 1 && !script_expr::truthy(&values[0])));
                }
                let key = mode_contract["request_open_parameter"].as_u64().unwrap() as u32;
                let Value::Bool(opening) = parameters[&key] else {
                    panic!("expected authored gate open value");
                };
                opening
            }
            topic if topic == opened => {
                assert!(publication.message.parameters.is_empty());
                true
            }
            _ => {
                assert!(publication.message.parameters.is_empty());
                false
            }
        };
        actual.push((topic, opening, targets));
    }
    let expected_gate_targets = expected;
    let mut expected = Vec::new();
    for (placeables, opening, notice) in [
        (&expected_gate_targets[0], true, opened),
        (&expected_gate_targets[1], false, closed),
    ] {
        let targets: Vec<_> = placeables
            .as_array()
            .unwrap()
            .iter()
            .map(|id| MAP_ENTITY_BIT | id.as_u64().unwrap() as u32)
            .collect();
        if !targets.is_empty() {
            expected.push((request, opening, targets.clone()));
            expected.push((notice, opening, targets));
        }
    }
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the 104319 runtime with authored rail waypoint bindings"]
fn prepared_player_drive_resolves_physical_arrival_through_the_placed_waypoint() {
    use crate::{
        game_clock::FIRST_TICK, game_combat::PlayerBodyState, game_heroes::SOLDIER,
        game_replication::BodyId, mover_settings::SOLDIER_BODY, pvp_mode::PvpObjectiveRuntime,
    };

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-waypoint-placement-v1.json"
    ))
    .unwrap();
    let case = &contract["commanded_arrival"];
    let guid = |key: &str| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
    let map = catalog
        .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
        .unwrap();
    let node = case["node"].as_u64().unwrap() as usize;
    let target = MAP_ENTITY_BIT | case["placeable"].as_u64().unwrap() as u32;
    for (name, section) in case["sections"].as_object().unwrap() {
        let expected_tags = &case["gate_tags_after"][name];
        let mut map = map.clone();
        if section.is_number() {
            let route = map.payload_route.as_mut().unwrap();
            let binding = route
                .waypoints
                .get_mut(&node)
                .unwrap()
                .script_bindings
                .iter_mut()
                .find(|binding| binding.variables.contains_key(&12576))
                .unwrap();
            for (variable, tag) in [12576, 12577]
                .into_iter()
                .zip(expected_tags.as_array().unwrap())
            {
                binding.variables.insert(
                    variable,
                    serde_json::json!({"$": "STU_357DABBB", "m_7D7C86A1": tag}),
                );
            }
        }
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let mut tick = FIRST_TICK;
        let mut step = |scene: &mut crate::scene_assets::PreparedScene, ms| {
            tick += 1;
            let now = Duration::from_millis(ms);
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, tick, now).unwrap();
        };
        for ms in [0, 30_000, 75_000] {
            step(&mut scene, ms);
        }
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!("missing prepared Escort round");
        };
        let marker = round.mover.track.node_distances[node];
        let cart_wire = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
        round.mover.distance = marker - 0.01;
        round.mover.next_route_event = node;
        let [x, y, z] = round.pose().position;
        let body = BodyId {
            entity: 0xa000_0100,
            generation: 1,
        };
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 1, [x, y + 1.0, z], 0)
            .unwrap();
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                body, 1, 1, 1, SOLDIER, mover, None, FIRST_TICK, None,
            ))
            .unwrap();

        if let Some(section) = section.as_i64() {
            scene.simulation_mut().world.resource_scope(
                |ecs, mut cart: bevy_ecs::change_detection::Mut<'_, CartProgress>| {
                    let waypoint = cart.waypoints.placements.get_mut(&node).unwrap();
                    let entity = spawn_subject(ecs, waypoint.wire, waypoint.position);
                    waypoint
                        .vm
                        .set_entity_variable(
                            10548,
                            Value::Integer(section),
                            &mut RoomScriptWorld::new(ecs, entity),
                        )
                        .unwrap();
                    ecs.despawn(entity);
                },
            );
        }
        for ms in [75_016, 75_032] {
            step(&mut scene, ms);
            let round = scene.payload_round().unwrap();
            assert!(round.mover.distance >= marker);
            let stage = case["stage_after"][name].as_u64().unwrap() as usize;
            assert_eq!(round.stage, stage);
            assert_eq!(round.mover.rollback_floor >= marker, stage == 1);
            assert_cart_gate_publication(
                scene.simulation_mut(),
                cart_wire,
                &case["gate_targets_after"][name],
                &contract["mode_gate_publications"],
            );
            let cart = scene.simulation().world.resource::<CartProgress>();
            assert_cart_gate_tags(cart, expected_tags);
            let waypoint = &cart.waypoints.placements[&node];
            assert_eq!(waypoint.wire, target);
            assert_eq!(
                waypoint.vm.resolved_variable(
                    ROOT_INSTANCE,
                    Variable {
                        scope: Scope::Instance,
                        id: 40
                    }
                ),
                Some(Value::Entity(cart_wire)),
            );
            assert_eq!(
                cart.vm.resolved_variable(
                    ROOT_INSTANCE,
                    Variable {
                        scope: Scope::Instance,
                        id: 687
                    }
                ),
                Some(Value::Entity(target)),
            );
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the 104319 runtime with authored rail waypoint bindings"]
fn prepared_route_auto_drive_delivers_arrival_to_its_end_placement() {
    use crate::{
        game_clock::FIRST_TICK, game_combat::PlayerBodyState, game_heroes::SOLDIER,
        game_replication::BodyId, mover_settings::SOLDIER_BODY, pvp_mode::PvpObjectiveRuntime,
    };

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-waypoint-placement-v1.json"
    ))
    .unwrap();
    let case = &contract["later_automatic_arrival"];
    let guid = |key: &str| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
    let start = case["start_node"].as_u64().unwrap() as usize;
    let end = case["end_node"].as_u64().unwrap() as usize;
    let target = MAP_ENTITY_BIT | case["end_placeable"].as_u64().unwrap() as u32;
    let wait = case["wait_ms"].as_u64().unwrap();
    let mut map = catalog
        .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
        .unwrap();
    let route = map.payload_route.as_mut().unwrap();
    assert_eq!(route.nodes[start].auto_drive_to, Some(end));
    assert_eq!(route.nodes[end].wait_seconds, 0.0);
    route.waypoints.get_mut(&end).unwrap().script_bindings[0]
        .variables
        .insert(955, serde_json::json!(wait as f64 / 1000.0));
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let mut tick = FIRST_TICK;
    let mut step = |scene: &mut crate::scene_assets::PreparedScene, ms| {
        tick += 1;
        let now = Duration::from_millis(ms);
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
    };
    for ms in [0, 30_000, 75_000] {
        step(&mut scene, ms);
    }

    let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("missing prepared Escort round");
    };
    let start_distance = round.mover.track.node_distances[start];
    let end_distance = round.mover.track.node_distances[end];
    let cart_wire = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
    round.mover.distance = start_distance - 0.01;
    round.mover.next_route_event = start;
    let [x, y, z] = round.pose().position;
    let body = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    let mover = scene
        .player_spawn_mover_at(SOLDIER_BODY, 1, [x, y + 1.0, z], 0)
        .unwrap();
    scene
        .simulation_mut()
        .spawn_player_body(PlayerBodyState::new(
            body, 1, 1, 1, SOLDIER, mover, None, FIRST_TICK, None,
        ))
        .unwrap();
    step(&mut scene, 75_016);
    let mover = &scene.payload_round().unwrap().mover;
    assert_eq!(mover.distance, start_distance);
    assert_eq!(mover.route_drive_end, end_distance);
    let starts_driving = (mover.route_wait_until * 1000.0).round() as u64;
    assert_cart_gate_tags(
        scene.simulation().world.resource::<CartProgress>(),
        &case["gate_tags_at_start"],
    );
    assert_cart_gate_publication(
        scene.simulation_mut(),
        cart_wire,
        &case["gate_targets_at_start"],
        &contract["mode_gate_publications"],
    );
    let outside = scene
        .player_spawn_mover_at(SOLDIER_BODY, 1, [x + 100.0, y + 1.0, z], 0)
        .unwrap();
    scene.simulation_mut().player_body_mut(body).unwrap().mover = outside;
    let mut arrival = starts_driving;
    let mut automatic_hold_sampled = false;
    while scene.payload_round().unwrap().mover.distance < end_distance {
        arrival += 16;
        assert!(arrival < starts_driving + 30_000);
        step(&mut scene, arrival);
        let cart = scene.simulation().world.resource::<CartProgress>();
        if let Some(hold) = &cart.view.automatic_hold {
            automatic_hold_sampled = true;
            assert!(!cart.view.overtime_held_open);
            assert_eq!(crate::script_expr::to_int(&hold.arrivals, -1), 1);
        }
    }
    assert!(automatic_hold_sampled);

    let round = scene.payload_round().unwrap();
    assert_eq!(round.stage, 0);
    assert!(round.mover.pushers.is_empty());
    assert_eq!(round.mover.distance, end_distance);
    assert_eq!(round.mover.route_rollback_floor, end_distance);
    assert_cart_gate_publication(
        scene.simulation_mut(),
        cart_wire,
        &case["gate_targets_at_end"],
        &contract["mode_gate_publications"],
    );
    let cart = scene.simulation().world.resource::<CartProgress>();
    assert_cart_gate_tags(cart, &case["gate_tags_at_end"]);
    let waypoint = &cart.waypoints.placements[&end];
    assert_eq!(waypoint.wire, target);
    let instance = |id| Variable {
        scope: Scope::Instance,
        id,
    };
    assert_eq!(
        cart.vm.resolved_variable(ROOT_INSTANCE, instance(687)),
        Some(Value::Entity(target)),
    );
    assert_eq!(
        waypoint.vm.resolved_variable(ROOT_INSTANCE, instance(40)),
        Some(Value::Entity(cart_wire)),
    );
    let deadline = Duration::from_millis(arrival + wait);
    let dwell = cart.dwell.as_ref().unwrap();
    assert_eq!(dwell.resume_at(&cart.vm), Some(deadline));

    for (ms, expected) in [(arrival + wait - 1, Some(deadline)), (arrival + wait, None)] {
        step(&mut scene, ms);
        let cart = scene.simulation().world.resource::<CartProgress>();
        assert_eq!(cart.dwell.as_ref().unwrap().resume_at(&cart.vm), expected);
        assert_eq!(scene.payload_round().unwrap().mover.distance, end_distance);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the 104319 runtime with authored rail waypoint bindings"]
fn prepared_payload_waypoints_bind_and_update_the_native_cart_range() {
    const SECTION: Variable = Variable {
        scope: Scope::Entity,
        id: 10548,
    };
    const SOURCE: Variable = Variable {
        scope: Scope::Entity,
        id: 2190,
    };
    const WAIT: Variable = Variable {
        scope: Scope::Instance,
        id: 955,
    };
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-waypoint-placement-v1.json"
    ))
    .unwrap();
    let override_range = &contract["range_override"];
    for case in contract["prepared_cases"].as_array().unwrap() {
        let guid = |key: &str| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
        let map = catalog
            .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
            .unwrap();
        let graph = case["graph"].as_u64().unwrap() as u32;
        let sample = &case["sample"];
        let mut scene = assets
            .prepare_custom(map.clone(), 0, START_IMMEDIATELY)
            .unwrap();
        let check_range = |cart: &CartProgress, range: &serde_json::Value| {
            let [publication] = cart.waypoints.publications.as_slice() else {
                panic!("expected one native cart range publisher");
            };
            assert_eq!(publication.message.id, WAYPOINT_RANGE);
            assert_eq!(publication.source.graph, cart.view.graph);
            let lo = range[0].as_i64().unwrap();
            let hi = range[1].as_i64().unwrap();
            assert_eq!(
                publication.message.parameters.get(&0x502),
                Some(&Value::Integer(lo))
            );
            assert_eq!(
                publication.message.parameters.get(&0x503),
                Some(&Value::Integer(hi))
            );
            let expected = case["waypoint_placeables"].as_object().unwrap();
            assert_eq!(cart.waypoints.placements.len(), expected.len());
            for (index, placeable) in expected {
                let waypoint = &cart.waypoints.placements[&index.parse::<usize>().unwrap()];
                assert_eq!(
                    waypoint.wire,
                    MAP_ENTITY_BIT | placeable.as_u64().unwrap() as u32
                );
                let snapshot = waypoint.vm.snapshot().unwrap();
                assert!(snapshot.diagnostics.is_empty());
                assert_eq!(snapshot.entity, waypoint.wire);
                assert_eq!(snapshot.instances[&ROOT_INSTANCE].graph, graph);
                if let Some(section) = case["checkpoint_sections"]
                    .get(index.as_str())
                    .and_then(|v| v.as_i64())
                {
                    assert_eq!(
                        waypoint.vm.resolved_variable(ROOT_INSTANCE, SECTION),
                        Some(Value::Integer(section))
                    );
                    let source = if (lo..=hi).contains(&section) {
                        Value::Entity(publication.source.entity)
                    } else {
                        Value::Null
                    };
                    assert_eq!(
                        waypoint.vm.resolved_variable(ROOT_INSTANCE, SOURCE),
                        Some(source),
                        "{} waypoint {:#010x}, section {section}, bounds {lo}–{hi}",
                        case["map"],
                        waypoint.wire,
                    );
                }
            }
        };
        let cart = scene.simulation().world.resource::<CartProgress>();
        check_range(cart, &case["range"]);
        let index = sample["node"].as_u64().unwrap() as usize;
        assert_eq!(
            cart.waypoints.placements[&index]
                .vm
                .resolved_variable(ROOT_INSTANCE, WAIT),
            Some(Value::Integer(sample["wait_seconds"].as_i64().unwrap()))
        );

        for (second, bounds) in [(30, override_range), (31, &case["range"])] {
            scene.simulation_mut().world.resource_scope(
                |ecs, mut cart: bevy_ecs::change_detection::Mut<'_, CartProgress>| {
                    let mut host = RoomScriptWorld::new(ecs, cart.subject);
                    for (offset, id) in [12454, 12455].into_iter().enumerate() {
                        let value = Value::Integer(bounds[offset].as_i64().unwrap());
                        cart.vm
                            .set_instance_variable(ROOT_INSTANCE, id, value, &mut host)
                            .unwrap();
                    }
                },
            );
            let now = Duration::from_secs(second);
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, second as u32 * 64, now).unwrap();
            let cart = scene.simulation().world.resource::<CartProgress>();
            check_range(cart, bounds);
            let source = Value::Entity(cart.waypoints.publications[0].source.entity);
            for node in case["checkpoint_sections"].as_object().unwrap().keys() {
                let waypoint = &cart.waypoints.placements[&node.parse::<usize>().unwrap()];
                let baseline = scene
                    .simulation()
                    .checkpoint_initial_variables(waypoint.wire);
                assert_eq!(
                    baseline.and_then(|values| values.get(&SOURCE.id)),
                    Some(&source)
                );
            }
        }

        let mut unbound_map = map;
        unbound_map
            .payload_route
            .as_mut()
            .unwrap()
            .waypoints
            .get_mut(&index)
            .unwrap()
            .script_bindings
            .retain(|binding| binding.graph != graph);
        let error = assets
            .prepare_custom(unbound_map, 0, START_IMMEDIATELY)
            .err()
            .unwrap();
        assert_eq!(
            error.to_string(),
            "waypoint has no unique attached range receiver"
        );
    }
}
