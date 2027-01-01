use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 King's Row room"]
fn prepared_hybrid_uses_player_rail_command_after_initial_auto_drive() {
    use crate::{mover_settings::SOLDIER_BODY, pvp_mode::PvpObjectiveRuntime};

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-room-tracking-v1.json"
    ))
    .unwrap();
    let case = &fixture["hybrid"];
    let guid = |key| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut map = catalog
        .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
        .unwrap();
    let route = map.payload_route.as_mut().unwrap();
    route.speed_scale = case["ruleset_speed"].as_f64().unwrap();
    let arrival_wait = case["arrival_wait_ms"].as_u64().unwrap();
    assert_eq!(route.nodes[1].wait_seconds, 0.0);
    route.waypoints.get_mut(&1).unwrap().script_bindings[0]
        .variables
        .insert(955, serde_json::json!(arrival_wait as f64 / 1000.0));
    let point = map
        .objectives
        .iter()
        .find(|row| row.kind == "point")
        .unwrap();
    let point_position = point.capture_boxes[0][4..7].try_into().unwrap();
    let capture_ms = (point.capture_seconds.unwrap() * 1000.0).ceil() as u64;
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let Some(PvpObjectiveRuntime::Hybrid(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("missing prepared Hybrid round");
    };
    round.escort.mover.curve.auto_drive_speed =
        case["compatibility_automatic_speed"].as_f64().unwrap();
    let attacker = avatar(1, 1);
    scene
        .simulation_mut()
        .spawn_player_body(fixture_player_state(
            attacker,
            OWNER,
            1,
            1,
            point_position,
            200.0,
            false,
        ))
        .unwrap();
    let mut tick = FIRST_TICK;
    let mut step = |scene: &mut PreparedScene, ms| {
        tick += 1;
        let now = Duration::from_millis(ms);
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
    };
    for ms in [0, 30_000, 75_000] {
        step(&mut scene, ms);
    }
    let handoff = 75_000 + capture_ms + 16;
    step(&mut scene, handoff);
    assert!(scene.payload_round().unwrap().unlocked_objective());
    let position_attacker = |scene: &mut PreparedScene, offset| {
        let [x, y, z] = scene.payload_round().unwrap().pose().position;
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 1, [x + offset, y + 1.0, z], 0)
            .unwrap();
        scene
            .simulation_mut()
            .player_body_mut(attacker)
            .unwrap()
            .mover = mover;
    };
    let delay = case["unlock_delay_ms"].as_u64().unwrap();
    let duration = case["unlock_duration_ms"].as_u64().unwrap();
    let starts_driving = handoff + delay + duration;
    position_attacker(&mut scene, 100.0);
    for ms in [
        handoff + delay - 1,
        handoff + delay,
        starts_driving - 1,
        starts_driving,
    ] {
        step(&mut scene, ms);
        assert_eq!(scene.payload_round().unwrap().mover.distance, 0.0);
    }
    step(&mut scene, starts_driving + 16);
    let round = scene.payload_round().unwrap();
    assert!(round.mover.active_auto_drive);
    assert!(round.mover.pushers.is_empty());
    let expected = case["expected_automatic_speed"].as_f64().unwrap();
    assert!((round.mover.speed - expected).abs() < 1e-6);
    assert!((round.mover.distance - expected * 0.016).abs() < 1e-6);
    let mut ms = starts_driving + 16;
    while scene.payload_round().unwrap().mover.active_auto_drive {
        ms += 16;
        assert!(
            ms < starts_driving + 30_000,
            "initial automatic segment did not end"
        );
        step(&mut scene, ms);
    }
    let mover = &scene.payload_round().unwrap().mover;
    let before = mover.distance;
    assert_eq!(before, mover.auto_drive_end);
    assert!((mover.route_wait_until - (ms + arrival_wait) as f64 / 1000.0).abs() < 1e-8);
    position_attacker(&mut scene, 0.0);
    step(&mut scene, ms + 16);
    assert_eq!(scene.payload_round().unwrap().mover.distance, before);
    step(&mut scene, ms + arrival_wait + 16);
    let round = scene.payload_round().unwrap();
    let expected = case["expected_player_speed"].as_f64().unwrap();
    assert_eq!(round.mover.pushers, [attacker.entity]);
    assert!((round.mover.distance - before - expected * 0.016).abs() < 1e-6);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Dorado room"]
fn prepared_payload_defender_return_restarts_the_authored_release_wait() {
    use crate::{mover_settings::SOLDIER_BODY, script_wire::Value as ScriptValue};

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-push-block-v1.json"
    ))
    .unwrap();
    let interval = contract["input"]["sample_interval_ms"].as_u64().unwrap();
    let return_after = contract["input"]["return_after_ms"].as_u64().unwrap();
    let overshoot = contract["input"]["overshoot_ms"].as_u64().unwrap();
    let hold = contract["expected"]["release_after_ms"].as_u64().unwrap();
    let stack = contract["expected"]["block_stack_state"].as_u64().unwrap() as u16;
    let variable = contract["expected"]["block_variable"].as_u64().unwrap() as u32;
    let forward = &contract["forward"];
    let first_start = forward["start_counter"].as_i64().unwrap();
    let restart = forward["restart_counter"].as_i64().unwrap();
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(0x0800_0000_0000_02c3, MODE_ESCORT, "Escort", false, &[6, 6])
        .unwrap();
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
    for ms in [0, 30_000, 75_000] {
        step(&mut scene, ms);
    }

    let round = scene.payload_round().unwrap();
    let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
    let position = round.pose().position;
    let speed = contract["expected"]["player_speed"].as_f64().unwrap();
    let outside = [
        position[0] + round.mover.curve.push_radius + 1.0,
        position[1],
        position[2],
    ];
    let defender = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    for (team, entity) in [(0, defender.entity), (1, defender.entity + 1)] {
        let id = BodyId {
            entity,
            generation: 1,
        };
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, team, position, 0)
            .unwrap();
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                id,
                u32::from(team) + 1,
                team,
                team,
                SOLDIER,
                mover,
                None,
                FIRST_TICK,
                None,
            ))
            .unwrap();
    }
    let move_defender = |scene: &mut PreparedScene, position| {
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 0, position, 0)
            .unwrap();
        scene
            .simulation_mut()
            .player_body_mut(defender)
            .unwrap()
            .mover = mover;
    };
    let assert_block = |world: &WorldDelivery, blocked: bool| {
        let view = &world.objective_views[&cart].snapshot;
        assert_eq!(view.instance_states(1).unwrap().contains(&stack), blocked);
        assert_eq!(
            view.instance_variables(1).unwrap()[&variable],
            ScriptValue::Bool(blocked)
        );
    };
    let card = PlayerCard::default();
    let join = |scene: &PreparedScene, (frame, now), entity, team: u8| {
        let mut world = WorldDelivery::new(entity);
        let viewer = PlayerAppearance {
            entity,
            slot: i8::try_from(team).unwrap(),
            team,
            card: &card,
        };
        world.start(scene, &viewer, frame).unwrap();
        for _ in 0..24 {
            world
                .queue_custom_mode_presentation(scene, frame, team, now)
                .unwrap();
            flush(&mut world);
        }
        world
    };
    let occupied = 75_000 + interval;
    let first_leave = occupied + interval;
    let second_leave = first_leave + return_after + interval;
    let occupied_sample = step(&mut scene, occupied);
    let mut observer = join(&scene, occupied_sample, OWNER, 1);
    assert_block(&observer, true);
    assert_cart_forward_motion(&observer, cart, forward, None);

    move_defender(&mut scene, outside);
    step(&mut scene, first_leave);
    move_defender(&mut scene, position);
    step(&mut scene, first_leave + return_after);
    move_defender(&mut scene, outside);
    step(&mut scene, second_leave);
    step(&mut scene, first_leave + hold);
    let before_release = step(&mut scene, second_leave + hold - 1);
    assert_eq!(scene.payload_round().unwrap().mover.distance, 0.0);
    assert!(scene.payload_round().unwrap().mover.blockers.is_empty());
    assert_block(&join(&scene, before_release, OWNER + 0x100, 0), true);

    // Cross the authored deadline between samples. Only the time beyond the
    // release belongs to the player-driven rail integration.
    let (frame, now) = step(&mut scene, second_leave + hold + overshoot);
    let distance = scene.payload_round().unwrap().mover.distance;
    assert!((distance - speed * overshoot as f64 / 1000.0).abs() < 1e-8);
    observer
        .queue_custom_mode_presentation(&scene, frame, 1, now)
        .unwrap();
    assert_block(&observer, false);
    assert_cart_forward_motion(&observer, cart, forward, Some(first_start));
    let release = send(&mut observer, cart);
    observer.acknowledge(outcome(Arc::clone(&release), false), now);
    observer
        .queue_custom_mode_presentation(&scene, frame, 1, now)
        .unwrap();
    let retry = send(&mut observer, cart);
    assert!(Arc::ptr_eq(&release, &retry));
    observer.acknowledge(outcome(retry, true), now);
    let late = join(&scene, (frame, now), OWNER + 0x200, 0);
    assert_block(&late, false);
    assert_cart_forward_motion(&late, cart, forward, Some(first_start));

    let blocked_at = second_leave + hold + overshoot + interval;
    move_defender(&mut scene, position);
    let (frame, now) = step(&mut scene, blocked_at);
    observer
        .queue_custom_mode_presentation(&scene, frame, 1, now)
        .unwrap();
    flush(&mut observer);
    assert_block(&observer, true);
    assert_cart_forward_motion(&observer, cart, forward, None);

    move_defender(&mut scene, outside);
    let leave_at = blocked_at + interval;
    step(&mut scene, leave_at);
    step(&mut scene, leave_at + hold - 1);
    let before = scene.payload_round().unwrap().mover.distance;
    let (frame, now) = step(&mut scene, leave_at + hold);
    assert_eq!(scene.payload_round().unwrap().mover.distance, before);
    observer
        .queue_custom_mode_presentation(&scene, frame, 1, now)
        .unwrap();
    assert_cart_forward_motion(&observer, cart, forward, Some(restart));
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 runtime with authored rail waypoint bindings"]
fn prepared_payload_dwell_uses_waypoint_vm_and_replicates_the_hold() {
    use crate::{mover_settings::SOLDIER_BODY, script_wire::Value as ScriptValue};

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-waypoint-dwell-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let guid = |key: &str| orpheus_core::parse_guid(input[key].as_str().unwrap()).unwrap();
    let node = input["rail_index"].as_u64().unwrap() as usize;
    let arrival = input["arrival_ms"].as_u64().unwrap();
    let after_release = input["after_release_ms"].as_u64().unwrap();
    let stack = expected["stack_state"].as_u64().unwrap() as u16;
    let variable = expected["hold_variable"].as_u64().unwrap() as u32;
    let hold_value = ScriptValue::Integer(expected["hold_value"].as_i64().unwrap());
    let speed = expected["player_speed"].as_f64().unwrap();
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
        .unwrap();
    for wait in input["wait_ms"].as_array().unwrap() {
        let wait = wait.as_u64().unwrap();
        let mut map = map.clone();
        let route = map.payload_route.as_mut().unwrap();
        route.nodes[node].wait_seconds = input["legacy_wait_seconds"].as_f64().unwrap();
        let binding = route
            .waypoints
            .get_mut(&node)
            .unwrap()
            .script_bindings
            .iter_mut()
            .find(|binding| u64::from(binding.graph) == input["waypoint_graph"].as_u64().unwrap())
            .unwrap();
        binding.variables.insert(
            input["wait_variable"].as_u64().unwrap() as u32,
            serde_json::json!(wait as f64 / 1000.0),
        );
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
        for ms in [0, 30_000] {
            step(&mut scene, ms);
        }
        let before = step(&mut scene, arrival - 16);
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!("missing prepared Escort round");
        };
        let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
        let marker = round.mover.track.node_distances[node];
        round.mover.distance = marker - 0.01;
        round.mover.next_route_event = node;
        let [x, y, z] = round.pose().position;
        let attacker = BodyId {
            entity: 0xa000_0100,
            generation: 1,
        };
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 1, [x, y + 1.0, z], 0)
            .unwrap();
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                attacker, 1, 1, 1, SOLDIER, mover, None, FIRST_TICK, None,
            ))
            .unwrap();
        let assert_hold = |world: &WorldDelivery, active: bool| {
            let snapshot = &world.objective_views[&cart].snapshot;
            assert_eq!(snapshot.state_payload(1, stack).is_some(), active);
            assert_eq!(
                snapshot.instance_variables(1).unwrap().get(&variable),
                active.then_some(&hold_value)
            );
        };
        let card = PlayerCard::default();
        let enqueue = |world: &mut WorldDelivery, scene: &PreparedScene, (frame, now), team| {
            world
                .queue_custom_mode_presentation(scene, frame, team, now)
                .unwrap();
        };
        let join = |scene: &PreparedScene, (frame, now), entity, team: u8| {
            let mut world = WorldDelivery::new(entity);
            world
                .start(
                    scene,
                    &PlayerAppearance {
                        entity,
                        slot: i8::try_from(team).unwrap(),
                        team,
                        card: &card,
                    },
                    frame,
                )
                .unwrap();
            for _ in 0..24 {
                enqueue(&mut world, scene, (frame, now), team);
                flush(&mut world);
            }
            world
        };
        let mut observer = join(&scene, before, OWNER, 1);
        let snapshot = &observer.objective_views[&cart].snapshot;
        let graph = assets.graphs().graph(snapshot.instances[&1].graph).unwrap();
        let hold_node = graph.state(usize::from(stack)).unwrap();
        let remote = expected["remote_slot"].as_u64().unwrap() as usize;
        assert_eq!(graph.remote_nodes[remote], Some(hold_node.pos));
        assert_hold(&observer, false);

        let reached = step(&mut scene, arrival);
        let round = scene.payload_round().unwrap();
        assert_eq!(
            round.stage,
            expected["committed_section"].as_u64().unwrap() as usize
        );
        assert_eq!(round.mover.rollback_floor, marker);
        if wait == 0 {
            assert!(round.mover.distance > marker);
            let late = join(&scene, reached, OWNER + 0x100, 0);
            assert_hold(&late, false);
            continue;
        }

        assert_eq!(round.mover.distance, marker);
        assert_eq!(
            round.mover.route_wait_until,
            Duration::from_millis(arrival + wait).as_secs_f64()
        );
        enqueue(&mut observer, &scene, reached, 1);
        assert_hold(&observer, true);
        let held = send(&mut observer, cart);
        observer.acknowledge(outcome(Arc::clone(&held), false), reached.1);
        enqueue(&mut observer, &scene, reached, 1);
        let retry = send(&mut observer, cart);
        assert!(Arc::ptr_eq(&held, &retry));
        observer.acknowledge(outcome(retry, true), reached.1);
        flush(&mut observer);
        let before_release = step(&mut scene, arrival + wait - 1);
        assert_eq!(scene.payload_round().unwrap().mover.distance, marker);
        let mut late = join(&scene, before_release, OWNER + 0x100, 0);
        assert_hold(&late, true);

        let released = step(&mut scene, arrival + wait + after_release);
        let distance = scene.payload_round().unwrap().mover.distance;
        assert!((distance - marker - speed * after_release as f64 / 1000.0).abs() < 1e-8);
        for (world, team) in [(&mut observer, 1), (&mut late, 0)] {
            enqueue(world, &scene, released, team);
            assert_hold(world, false);
            let delta = send(world, cart);
            world.acknowledge(outcome(Arc::clone(&delta), false), released.1);
            enqueue(world, &scene, released, team);
            let retry = send(world, cart);
            assert!(Arc::ptr_eq(&delta, &retry));
            world.acknowledge(outcome(retry, true), released.1);
        }
    }
}

pub(in crate::game_replication::tests) fn assert_checkpoint_baselines(
    world: &WorldDelivery,
    scene: &PreparedScene,
    mode: &str,
) {
    use crate::script_wire::{self, Value as ScriptValue, Variables};

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-checkpoint-baseline-v1.json"
    ))
    .unwrap();
    let expected = &fixture["expected"];
    let kind = orpheus_core::parse_guid(expected["objective_kind"].as_str().unwrap()).unwrap();
    let round = scene.payload_round().unwrap();
    let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
    let fields = expected[mode].as_array().unwrap();
    assert_eq!(round.checkpoints.len(), fields.len());
    if mode == "hybrid" {
        assert_eq!(
            round.stage_seconds,
            serde_json::from_value::<Vec<f64>>(expected["hybrid_round_seconds"].clone()).unwrap()
        );
    }
    for ((_, placeable), row) in round.checkpoints.iter().zip(fields) {
        let entity = MAP_ENTITY_BIT | placeable;
        let checkpoint = &world.objective_views[&entity];
        let expected = Variables::from([
            (0x2931, ScriptValue::Asset(kind)),
            (0x2934, ScriptValue::Integer(row[0].as_i64().unwrap())),
            (0x2938, ScriptValue::Float(row[1].as_f64().unwrap())),
            (0x088e, ScriptValue::Entity(cart)),
        ]);
        assert_eq!(checkpoint.snapshot.entity_variables(), &expected);
        if checkpoint.stream.delivered() == 0 {
            let actual = world
                .ready()
                .into_iter()
                .filter(|ready| ready.record.update.entity == entity)
                .find_map(|ready| ready.record.update.chunk.as_ref())
                .expect("checkpoint full frame ready after placement acknowledgement");
            let payload = script_wire::remote_full(&[], &expected).unwrap();
            assert_eq!(actual, &script_wire::chunk(&payload, 0, 1).unwrap());
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Escort maps, scripts and collision"]
fn prepared_payload_uses_authored_routes_and_acknowledged_objective_frames() {
    use crate::script_wire::Value as ScriptValue;
    use std::collections::{BTreeMap, BTreeSet};

    let door_fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/route-gate-door-v1.json"
    ))
    .unwrap();
    let doors_by_map: BTreeMap<String, Vec<u32>> =
        serde_json::from_value(door_fixture["escort_baseline_doors"].clone()).unwrap();
    let fixture = timed_objective_contract();
    let unlock = cart_unlock_contract();
    let settlement = cart_settlement_contract();
    let refreshes = fixture["prepared_room"]["escort_startup_refreshes"]
        .as_u64()
        .unwrap();
    let case: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/escort-assembly-seat-pose-v1.json"
    ))
    .unwrap();
    let headings = &case["expected"]["setup_heading"];
    let setup_heading = |team: &str| {
        ScriptValue::Asset(orpheus_core::parse_guid(headings[team].as_str().unwrap()).unwrap())
    };
    let attack_member = case["expected"]["round_context_attack_member"]
        .as_i64()
        .unwrap();
    let seat_fields = &case["expected"]["live_seat"];
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut count = 0;
    let mut slopes = 0;
    for listing in catalog.map_catalog() {
        let Some(map) = catalog.game_map(listing.guid, MODE_ESCORT, "Escort", false, &[6, 6])
        else {
            continue;
        };
        let Some(route) = &map.payload_route else {
            continue;
        };
        assert!(route.nodes.len() > route.stage_seconds.len() + 1);
        assert_eq!(route.stage_seconds, [240.0, 150.0, 90.0]);
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        assert_cart_refreshes(&scene, refreshes);
        let round = scene.payload_round().unwrap();
        let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
        let checkpoint = MAP_ENTITY_BIT | round.checkpoints[0].1;
        let goals: Vec<_> = round
            .checkpoints
            .iter()
            .map(|&(_, placeable)| ScriptValue::Entity(MAP_ENTITY_BIT | placeable))
            .collect();
        assert_eq!(
            scene
                .simulation()
                .timed_objectives()
                .map(|view| view.goals.as_slice()),
            Some(goals.as_slice())
        );
        let goals = ScriptValue::Array(goals);
        let contacts = scene.simulation().payload_contact_world().unwrap();
        assert!(contacts.layer_start() > 0);
        assert!(contacts.shape(contacts.layer_start() as u32).is_some());
        let card = PlayerCard::default();
        let mut world = WorldDelivery::new(OWNER);
        let mut tick = FIRST_TICK;
        let mut advance = |world: &mut WorldDelivery, scene: &PreparedScene, now| {
            tick += 1;
            world
                .queue_custom_mode_presentation(scene, tick, 1, Duration::from_secs(now))
                .unwrap();
        };
        let viewer = PlayerAppearance {
            entity: OWNER,
            slot: 0,
            team: 1,
            card: &card,
        };
        world.start(&scene, &viewer, FIRST_TICK).unwrap();
        advance(&mut world, &scene, 0);
        assert!(world.objective_views.is_empty());
        flush(&mut world);
        advance(&mut world, &scene, 0);
        let map_guid = format!("0x{:016X}", listing.guid);
        let doors = doors_by_map
            .get(&map_guid)
            .unwrap_or_else(|| panic!("missing Escort door baseline for {map_guid}"));
        let expected_baselines: BTreeSet<_> = round
            .checkpoints
            .iter()
            .map(|&(_, placeable)| MAP_ENTITY_BIT | placeable)
            .chain(
                scene
                    .simulation()
                    .placed_pickup_snapshots()
                    .map(|snapshot| snapshot.entity),
            )
            .chain(doors.iter().map(|&placeable| MAP_ENTITY_BIT | placeable))
            .collect();
        let actual_baselines = world
            .objective_views
            .keys()
            .copied()
            .collect::<BTreeSet<_>>();
        assert_eq!(
            actual_baselines, expected_baselines,
            "Escort baseline {map_guid}"
        );
        for &placeable in doors {
            let entity = MAP_ENTITY_BIT | placeable;
            assert!(
                world.identity_ready(entity),
                "unacknowledged door {entity:#x}"
            );
        }
        assert_eq!(world.mode.latest_data(), 0);
        assert_checkpoint_baselines(&world, &scene, "escort");
        let first = send(&mut world, checkpoint);
        world.acknowledge(outcome(Arc::clone(&first), false), Duration::ZERO);
        advance(&mut world, &scene, 0);
        assert_eq!(world.mode.latest_data(), 0);
        let retry = send(&mut world, checkpoint);
        assert!(Arc::ptr_eq(&first, &retry));
        world.acknowledge(outcome(retry, true), Duration::ZERO);
        flush(&mut world);
        advance(&mut world, &scene, 0);
        assert_eq!(world.mode.latest_data(), 1);
        assert_timed_objective_hud(&world, Some(cart));
        assert_timed_live_score(&world, "initial");
        assert_payload_hud_progress(&world, 0.0);
        assert_timed_hud_goal(&world, false);
        assert_eq!(
            world.payload_mode_view.as_ref().unwrap().entity_variables()[&0x3058],
            goals
        );
        assert_eq!(
            world
                .payload_mode_view
                .as_ref()
                .unwrap()
                .instance_variables(1)
                .unwrap()[&0x2937],
            ScriptValue::Entity(checkpoint)
        );
        assert!(!world.objective_views.contains_key(&cart));
        flush(&mut world);
        advance(&mut world, &scene, 0);
        assert_eq!(world.objective_views[&cart].stream.latest_data(), 1);
        assert_cart_activation(&world, cart, false);
        assert_cart_progress(&world, cart, 0.0);
        let snapshot = &world.objective_views[&cart].snapshot;
        let lock_state = unlock["states"]["locked"].as_u64().unwrap() as u16;
        let duration = unlock["variables"]["duration"].as_u64().unwrap() as u32;
        assert_eq!(
            snapshot.state_payload(1, lock_state).is_some(),
            unlock["standard_escort"]["locked"].as_bool().unwrap()
        );
        assert_eq!(
            snapshot.instance_variables(1).unwrap()[&duration],
            ScriptValue::Float(unlock["standard_escort"]["duration_ms"].as_f64().unwrap() / 1000.0)
        );
        flush(&mut world);
        world.present(&scene, FIRST_TICK).unwrap();
        flush(&mut world);
        scene.advance_custom_mode(Duration::ZERO, [0, 1]).unwrap();
        advance(&mut world, &scene, 0);
        flush(&mut world);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Assemble);
        let mut reopen = pick_hero(OWNER, 0);
        let hex = case["input"]["reopen_pick_parameters"].as_str().unwrap();
        reopen.fields.insert(
            0x80,
            Value::Blob(
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect(),
            ),
        );
        let first_hero = 0x02e0_0000_0000_006e;
        let replacement = 0x02e0_0000_0000_0002;
        for (message, confirmed) in [
            (pick_hero(OWNER, first_hero), Some(first_hero)),
            (reopen, None),
            (pick_hero(OWNER, replacement), Some(replacement)),
        ] {
            world.queue_game_message(FIRST_TICK + 16, Duration::ZERO, message);
            world
                .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
                .unwrap();
            assert!(world.active_body_id().is_none());
            assert!(world.select_open);
            assert_eq!(
                world.assembly_choice.filter(|_| world.assembly_confirmed),
                confirmed
            );
            flush(&mut world);
        }
        scene
            .advance_custom_mode(Duration::from_secs(30), [0, 1])
            .unwrap();
        advance(&mut world, &scene, 30);
        world
            .advance_assembly_selection(
                &mut scene,
                &viewer,
                FIRST_TICK + 16,
                RETAIL_QUANTA,
                Duration::from_secs(30),
            )
            .unwrap();
        assert!(world.active_body_id().is_none());
        flush(&mut world);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Setup);
        world
            .advance_assembly_selection(
                &mut scene,
                &viewer,
                FIRST_TICK + 17,
                RETAIL_QUANTA,
                Duration::from_secs(30),
            )
            .unwrap();
        assert_eq!(
            world.body.expect("setup releases the selected hero").hero,
            replacement
        );
        flush(&mut world);
        let vars = world.payload_mode_view.as_ref().unwrap().entity_variables();
        assert_eq!(vars[&0x0783], setup_heading("attack"));
        let ScriptValue::Map(context) = &vars[&0x59dc] else {
            panic!("missing round context")
        };
        assert!(context.contains(&(ScriptValue::Integer(attack_member), ScriptValue::Integer(1))));
        let (graphs, _) = scene.payload_presentation().unwrap();
        let defend = crate::pvp_mode::presentation::mode(
            graphs,
            scene.map(),
            scene.payload_round().unwrap(),
            MatchPhase::Setup,
            crate::pvp_mode::presentation::ObjectiveClock {
                now: 30.0,
                remaining: crate::pvp_mode::hud_clock_seconds(
                    scene.payload_round().unwrap().deadline - 30.0,
                ),
            },
            0,
            scene.simulation().timed_objectives().unwrap(),
        )
        .unwrap();
        assert_eq!(defend.entity_variables()[&0x0783], setup_heading("defense"));
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!()
        };
        round.advance(75.0, &[]);
        scene
            .advance_custom_mode(Duration::from_secs(75), [0, 1])
            .unwrap();
        scene
            .simulation_mut()
            .sync_timed_objective(FIRST_TICK + 75 * 8, Duration::from_secs(75))
            .unwrap();
        advance(&mut world, &scene, 75);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Setup);
        assert_cart_activation(&world, cart, true);
        let activation = send(&mut world, cart);
        world.acknowledge(outcome(Arc::clone(&activation), false), Duration::ZERO);
        advance(&mut world, &scene, 75);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Setup);
        let activation_retry = send(&mut world, cart);
        assert!(Arc::ptr_eq(&activation, &activation_retry));
        world.acknowledge(outcome(activation_retry, true), Duration::ZERO);
        flush(&mut world);
        advance(&mut world, &scene, 75);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Active);
        flush(&mut world);
        advance(&mut world, &scene, 75);
        assert!(world.payload_progress_bound);
        flush(&mut world);
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!()
        };
        let position = round.mover.pose().position;
        round.advance(
            76.0,
            &[ActorSample {
                entity: 177,
                team: 1,
                position,
                alive: true,
            }],
        );
        assert!(round.mover.distance >= 1.39);
        let progress = round.mover.distance / round.mover.track.total_length;
        assert_ne!(progress, round.stage_progress().1);
        scene
            .simulation_mut()
            .sync_timed_objective(FIRST_TICK + 76 * 8, Duration::from_secs(76))
            .unwrap();
        advance(&mut world, &scene, 76);
        assert_cart_progress(&world, cart, progress);
        assert_payload_hud_progress(&world, progress);
        assert!(
            world
                .ready()
                .iter()
                .any(|record| record.record.update.entity == cart
                    && record.record.update.movement.is_some())
        );
        let cart_delta = send(&mut world, cart);
        world.acknowledge(outcome(Arc::clone(&cart_delta), false), Duration::ZERO);
        advance(&mut world, &scene, 76);
        let cart_retry = send(&mut world, cart);
        assert!(Arc::ptr_eq(&cart_delta, &cart_retry));
        world.acknowledge(outcome(cart_retry, true), Duration::ZERO);
        let progress_delta = send(&mut world, GAME_MODE_ENTITY);
        world.acknowledge(outcome(Arc::clone(&progress_delta), false), Duration::ZERO);
        advance(&mut world, &scene, 76);
        let progress_retry = send(&mut world, GAME_MODE_ENTITY);
        assert!(Arc::ptr_eq(&progress_delta, &progress_retry));
        world.acknowledge(outcome(progress_retry, true), Duration::ZERO);
        flush(&mut world);
        let mut elapsed = 76.0;
        if listing.guid == 0x0800_0000_0000_02c3 {
            let Some(PvpObjectiveRuntime::Escort(round)) =
                scene.simulation_mut().pvp_objective_mut()
            else {
                panic!()
            };
            elapsed = round.mover.last_attacker + round.mover.curve.rollback_delay + 1.0;
            round.advance(elapsed, &[]);
            let retreated = round.mover.distance / round.mover.track.total_length;
            assert!(retreated < progress);
            scene
                .simulation_mut()
                .sync_timed_objective(
                    FIRST_TICK + (elapsed * 8.0) as u32,
                    Duration::from_secs_f64(elapsed),
                )
                .unwrap();
            advance(&mut world, &scene, elapsed as u64);
            assert_cart_progress(&world, cart, retreated);
            assert_payload_hud_progress(&world, retreated);
            flush(&mut world);
        }
        let mut checked_slope = false;
        while scene.payload_round().unwrap().stage == 0 && elapsed < 314.0 {
            elapsed += 0.125;
            let Some(PvpObjectiveRuntime::Escort(round)) =
                scene.simulation_mut().pvp_objective_mut()
            else {
                panic!()
            };
            let position = round.pose().position;
            round.advance(
                elapsed,
                &[ActorSample {
                    entity: 177,
                    team: 1,
                    position,
                    alive: true,
                }],
            );
            let pitch = i32::from(round.pose().pitch);
            scene
                .simulation_mut()
                .sync_timed_objective(
                    FIRST_TICK + (elapsed * 8.0) as u32,
                    Duration::from_secs_f64(elapsed),
                )
                .unwrap();
            if !checked_slope && pitch != 0 {
                advance(&mut world, &scene, elapsed as u64);
                let movement = world
                    .ready()
                    .iter()
                    .find(|record| {
                        record.record.update.entity == cart
                            && record.record.update.movement.is_some()
                    })
                    .and_then(|record| record.record.update.movement)
                    .expect("the cart sends a pose when the track changes pitch");
                assert_eq!((movement.pitch, movement.body_pitch), (0, pitch));
                flush(&mut world);
                checked_slope = true;
                slopes += 1;
            }
        }
        assert_eq!(scene.payload_round().unwrap().stage, 1, "{}", listing.name);
        let next =
            ScriptValue::Entity(MAP_ENTITY_BIT | scene.payload_round().unwrap().checkpoints[1].1);
        assert_eq!(scene.simulation().timed_objectives().unwrap().current, next);
        let at = Duration::from_secs_f64(elapsed);
        advance(&mut world, &scene, at.as_secs());
        assert!(!world.payload_mode_view.as_ref().unwrap().has_graph(0x224e));
        assert_eq!(
            world
                .payload_mode_view
                .as_ref()
                .unwrap()
                .instance_variables(1)
                .unwrap()[&0x2937],
            next
        );
        let delta = send(&mut world, GAME_MODE_ENTITY);
        assert_timed_objective_hud(&world, Some(cart));
        assert_timed_live_score(&world, "first_completion");
        assert_cart_refreshes(&scene, refreshes);
        world.acknowledge(outcome(Arc::clone(&delta), false), Duration::ZERO);
        advance(&mut world, &scene, at.as_secs());
        let retry = send(&mut world, GAME_MODE_ENTITY);
        assert!(Arc::ptr_eq(&delta, &retry));
        world.acknowledge(outcome(retry, true), Duration::ZERO);
        flush(&mut world);

        let mut late = WorldDelivery::new(OWNER + 0x100);
        late.start(
            &scene,
            &PlayerAppearance {
                entity: OWNER + 0x100,
                slot: 1,
                team: 0,
                card: &card,
            },
            FIRST_TICK,
        )
        .unwrap();
        flush(&mut late);
        for frame in 0..3 {
            late.queue_custom_mode_presentation(&scene, FIRST_TICK + frame, 0, at)
                .unwrap();
            flush(&mut late);
        }
        assert_checkpoint_baselines(&late, &scene, "escort");
        assert_timed_objective_hud(&late, Some(cart));
        assert_timed_live_score(&late, "first_completion");
        assert_eq!(
            u64::from(
                late.payload_mode_view
                    .as_ref()
                    .unwrap()
                    .acknowledged_callout()
            ),
            refreshes
        );
        let mode = late.payload_mode_view.as_ref().unwrap().entity_variables();
        assert_eq!(mode[&0x3058], goals);
        assert_eq!(mode[&0x2934], crate::script_wire::Value::Integer(1));
        assert_eq!(
            late.payload_mode_view
                .as_ref()
                .unwrap()
                .instance_variables(1)
                .unwrap()[&0x2937],
            next
        );
        assert_eq!(
            mode[&0x0783],
            crate::script_wire::Value::Asset(0x0de0_0000_0000_00f7)
        );
        let cart_values = |viewer: &WorldDelivery| {
            viewer.objective_views[&cart]
                .snapshot
                .instance_variables(1)
                .unwrap()[&0x1d9e]
                .clone()
        };
        let expected = cart_values(&late);
        assert_eq!(cart_values(&world), expected);
        let rail = &scene.payload_round().unwrap().mover;
        let progress = rail.distance / rail.track.total_length;
        assert_cart_activation(&late, cart, true);
        assert_cart_progress(&world, cart, progress);
        assert_cart_progress(&late, cart, progress);
        assert_payload_hud_progress(&world, progress);
        assert_payload_hud_progress(&late, progress);
        assert_timed_hud_goal(&world, true);
        assert_timed_hud_goal(&late, true);

        world.change_viewer_team(0, scene.simulation_mut());
        let player_seat = |slot, clear| {
            crate::match_scene::player_seat_update(OWNER, 0, slot, false, clear).unwrap()
        };
        world.queue_player_seat(player_seat(0, true), None);
        world.queue_player_seat(player_seat(1, false), None);
        world
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 9, 0, at)
            .unwrap();
        assert_eq!(cart_values(&world), expected);
        let ready = world
            .ready()
            .into_iter()
            .find(|record| matches!(record.record.delivery, Delivery::PlayerSeat { .. }))
            .unwrap();
        let seat = ready.tracked();
        let Some(Operation::Update(components)) = &seat.update.operation else {
            panic!()
        };
        let expected_indices = [
            seat_fields["team_component"].as_u64().unwrap(),
            seat_fields["seat_component"].as_u64().unwrap(),
            seat_fields["reset_components"][0].as_u64().unwrap(),
            seat_fields["reset_components"][1].as_u64().unwrap(),
        ];
        assert_eq!(
            components
                .iter()
                .map(|component| u64::from(component.index))
                .collect::<Vec<_>>(),
            expected_indices
        );
        world.sent(&[ready.index]);
        world.acknowledge(outcome(seat, true), at);
        world
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 10, 0, at)
            .unwrap();
        let refresh = send(&mut world, cart);
        assert_eq!(
            cart_values(&world),
            crate::script_wire::Value::Array(Vec::new())
        );
        world
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 11, 0, at)
            .unwrap();
        assert_eq!(
            cart_values(&world),
            crate::script_wire::Value::Array(Vec::new())
        );
        assert_eq!(cart_values(&late), expected);
        world.acknowledge(outcome(refresh, true), at);
        world
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 12, 0, at)
            .unwrap();
        assert_eq!(cart_values(&world), expected);

        let finish = Duration::from_secs_f64(elapsed + 1.0);
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!("missing prepared Escort round")
        };
        round.deadline = finish.as_secs_f64();
        round.advance(finish.as_secs_f64(), &[]);
        let finish_frame = FIRST_TICK + ((elapsed + 1.0) * 8.0) as u32;
        scene
            .simulation_mut()
            .sync_timed_objective(finish_frame, finish)
            .unwrap();
        scene.advance_custom_mode(finish, [0, 1]).unwrap();
        late.queue_custom_mode_presentation(&scene, finish_frame, 0, finish)
            .unwrap();
        assert_cart_activation(&late, cart, false);
        let snapshot = &late.objective_views[&cart].snapshot;
        let timeout = &settlement["defending_timeout"];
        assert_eq!(
            snapshot.instance_variables(1).unwrap()
                [&(settlement["latch"].as_u64().unwrap() as u32)],
            ScriptValue::Bool(timeout["settled"].as_bool().unwrap())
        );
        assert_eq!(
            snapshot
                .state_payload(1, settlement["animation"].as_u64().unwrap() as u16)
                .is_some(),
            timeout["animation_active"].as_bool().unwrap()
        );
        let withdrawal = send(&mut late, cart);
        late.acknowledge(outcome(Arc::clone(&withdrawal), false), finish);
        late.queue_custom_mode_presentation(&scene, finish_frame, 0, finish)
            .unwrap();
        let withdrawal_retry = send(&mut late, cart);
        assert!(Arc::ptr_eq(&withdrawal, &withdrawal_retry));
        late.acknowledge(outcome(withdrawal_retry, true), finish);
        count += 1;
    }
    assert_eq!(count, 6);
    assert!(slopes > 0);
}
