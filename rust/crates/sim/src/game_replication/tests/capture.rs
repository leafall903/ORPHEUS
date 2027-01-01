use super::{
    payload::{
        assert_cart_activation, assert_cart_progress, assert_cart_refreshes,
        assert_checkpoint_baselines, assert_payload_hud_progress as assert_objective_hud_progress,
        assert_timed_hud_goal, assert_timed_live_score, assert_timed_objective_hud,
        cart_visible_feet, flush, send, timed_objective_contract,
    },
    *,
};
use crate::{
    game_content::MapCatalog,
    pvp_mode::{MODE_ASSAULT, PvpObjectiveRuntime, START_IMMEDIATELY},
    room_primitives::{ActorSample, MAP_ENTITY_BIT},
    script_wire::Value as ScriptValue,
};

fn advance(scene: &mut PreparedScene, at: u64, actors: &[ActorSample]) {
    let duration = Duration::from_secs(at);
    scene.advance_custom_mode(duration, [1, 1]).unwrap();
    let Some(PvpObjectiveRuntime::Assault(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("missing capture course");
    };
    round.advance(duration.as_secs_f64(), actors);
    scene
        .simulation_mut()
        .sync_timed_objective(FIRST_TICK + at as u32, duration)
        .unwrap();
    scene.advance_custom_mode(duration, [1, 1]).unwrap();
}

fn deliver(world: &mut WorldDelivery, scene: &PreparedScene, team: u8, at: u64) {
    for offset in 0..10 {
        world.present(scene, FIRST_TICK + offset).unwrap();
        world
            .queue_custom_mode_presentation(
                scene,
                FIRST_TICK + offset,
                team,
                Duration::from_secs(at),
            )
            .unwrap();
        flush(world);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 timed capture and tagged placement bindings"]
fn prepared_capture_outline_lock_follows_the_setup_provider_and_retries() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-tagged-placement-radius-v1.json"
    ))
    .unwrap();
    let prepared = &fixture["prepared_room"];
    let contract = &prepared["setup_delivery"];
    let variable = contract["lock_variable"].as_u64().unwrap() as u32;
    let locked = contract["locked"].as_bool().unwrap();
    let setup = Duration::from_millis(contract["setup_ms"].as_u64().unwrap());
    let active = Duration::from_millis(contract["active_ms"].as_u64().unwrap());
    let card = PlayerCard::default();
    for case in prepared["maps"].as_array().unwrap() {
        let guid = |key| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
        let map = maps
            .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
            .unwrap();
        let placements: Vec<[u32; 2]> =
            serde_json::from_value(case["point_outline"].clone()).unwrap();
        let [point, outline] = placements[0].map(|id| MAP_ENTITY_BIT | id);
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let lock = |scene: &PreparedScene| scene.simulation().prepared_outline_lock(outline, point);
        let step = |scene: &mut PreparedScene, frame, now| {
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, frame, now).unwrap();
        };
        let join = |scene: &PreparedScene, team, frame| {
            let mut world = WorldDelivery::new(OWNER);
            world
                .start(
                    scene,
                    &PlayerAppearance {
                        entity: OWNER,
                        slot: 0,
                        team,
                        card: &card,
                    },
                    frame,
                )
                .unwrap();
            flush(&mut world);
            world
        };
        let mut viewer = join(&scene, 0, FIRST_TICK);
        step(&mut scene, FIRST_TICK, Duration::ZERO);
        assert_eq!(lock(&scene), None);
        step(&mut scene, FIRST_TICK + 1, setup);
        assert_eq!(lock(&scene), Some(locked));
        if let Some(&[other_point, other_outline]) = placements.get(1) {
            let room = scene.simulation();
            assert_eq!(
                room.prepared_outline_lock(outline, MAP_ENTITY_BIT | other_point),
                None
            );
            assert_eq!(
                room.prepared_outline_lock(MAP_ENTITY_BIT | other_outline, point),
                None
            );
        }

        let enqueue = |world: &mut WorldDelivery, team, offset| {
            world
                .queue_custom_mode_presentation(&scene, FIRST_TICK + 1 + offset, team, setup)
                .unwrap();
        };
        let mut identity = None;
        for offset in 0..24 {
            enqueue(&mut viewer, 0, offset);
            let ready = viewer.ready();
            if let Some(record) = ready.iter().find(|r| r.record.update.entity == outline) {
                assert!(record.record.update.chunk.is_none());
                assert!(record.record.update.operation.is_some());
                let tracked = record.tracked();
                viewer.sent(&[record.index]);
                identity = Some(tracked);
                break;
            }
            flush(&mut viewer);
        }
        let identity = identity.expect("prepared outline placement create");
        enqueue(&mut viewer, 0, 24);
        assert!(!viewer.objective_views.contains_key(&outline));
        viewer.acknowledge(outcome(identity, true), setup);
        let first =
            (25..49)
                .find_map(|offset| {
                    enqueue(&mut viewer, 0, offset);
                    if viewer.ready().iter().any(|r| {
                        r.record.update.entity == outline && r.record.update.chunk.is_some()
                    }) {
                        Some(send(&mut viewer, outline))
                    } else {
                        flush(&mut viewer);
                        None
                    }
                })
                .expect("outline first frame");
        let mut chunk = BitReader::new(first.update.chunk.as_ref().unwrap().as_bytes());
        assert_eq!(chunk.w_u32().unwrap(), 0);
        viewer.acknowledge(outcome(Arc::clone(&first), false), setup);
        enqueue(&mut viewer, 0, 49);
        let retry = send(&mut viewer, outline);
        assert!(Arc::ptr_eq(&first, &retry));
        viewer.acknowledge(outcome(retry, true), setup);
        assert_eq!(
            viewer.objective_views[&outline]
                .snapshot
                .instance_variables(1)
                .unwrap()[&variable],
            ScriptValue::Bool(locked)
        );

        let mut late = join(&scene, 1, FIRST_TICK + 50);
        for offset in 50..74 {
            enqueue(&mut late, 1, offset);
            flush(&mut late);
        }
        assert_eq!(
            late.objective_views[&outline]
                .snapshot
                .instance_variables(1)
                .unwrap()[&variable],
            ScriptValue::Bool(locked)
        );
        step(&mut scene, FIRST_TICK + 75, active);
        assert_eq!(lock(&scene), None);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 timed capture and tagged placement bindings"]
fn prepared_setup_resamples_only_the_current_points_outline_until_withdrawal() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-tagged-placement-radius-v1.json"
    ))
    .unwrap();
    let prepared = &fixture["prepared_room"];
    let samples: Vec<(u64, Option<bool>)> =
        serde_json::from_value(prepared["setup_delivery"]["sampled_locks"].clone()).unwrap();
    let cases = prepared["maps"].as_array().unwrap();
    assert!(!cases.is_empty() && !samples.is_empty());
    for case in cases {
        let guid = |key| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
        let map = maps
            .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
            .unwrap();
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let pairs: Vec<[u32; 2]> = serde_json::from_value(case["point_outline"].clone()).unwrap();
        assert!(!pairs.is_empty());
        for (frame, &(millis, expected)) in samples.iter().enumerate() {
            let now = Duration::from_millis(millis);
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, FIRST_TICK + frame as u32, now)
                .unwrap();
            for (index, &[point, outline]) in pairs.iter().enumerate() {
                let actual = scene
                    .simulation()
                    .prepared_outline_lock(MAP_ENTITY_BIT | outline, MAP_ENTITY_BIT | point);
                assert_eq!(
                    actual,
                    if index == 0 { expected } else { None },
                    "{case} at {millis} ms, point {point}"
                );
            }
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a freshly derived 104319 runtime with capture placement bindings"]
fn prepared_timed_capture_rooms_keep_authored_point_bindings() {
    use crate::pvp_mode::MODE_HYBRID;

    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let fixture = timed_objective_contract();
    let contract = &fixture["prepared_capture_placement"];
    let reset = orpheus_core::parse_guid(contract["reset_message"].as_str().unwrap()).unwrap();
    let outline_provider =
        orpheus_core::parse_guid(contract["outline_provider"].as_str().unwrap()).unwrap();
    let capture_seconds = contract["capture_seconds_variable"].as_u64().unwrap() as u32;
    let decay_seconds = contract["decay_seconds_variable"].as_u64().unwrap() as u32;

    for (map, mode, name, durations) in [
        (
            0x0800_0000_0000_0165,
            MODE_ASSAULT,
            "Assault",
            &[(30.0, 30.0), (18.0, 22.0)][..],
        ),
        (
            0x0800_0000_0000_00d4,
            MODE_HYBRID,
            "Hybrid",
            &[(32.0, 32.0)][..],
        ),
    ] {
        let map = catalog.game_map(map, mode, name, false, &[6, 6]).unwrap();
        let mut missing = map.clone();
        missing
            .objectives
            .iter_mut()
            .find(|goal| goal.kind == "point")
            .unwrap()
            .script_bindings
            .clear();
        let error = assets.prepare_custom(missing, 0, START_IMMEDIATELY).err();
        assert!(
            error
                .expect("room must reject a point without its presenter binding")
                .to_string()
                .contains("has no unique attached presenter")
        );
        let mut missing = map.clone();
        let point = missing
            .objectives
            .iter_mut()
            .find(|goal| goal.outline.is_some())
            .unwrap();
        point.outline_script_bindings = point.script_bindings.clone();
        let error = assets.prepare_custom(missing, 0, START_IMMEDIATELY).err();
        assert!(
            error
                .expect("room must reject an outline without its own presenter binding")
                .to_string()
                .contains("capture outline")
        );

        let scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let graphs = scene.objective_presentation().unwrap().0;
        let mut delivery = WorldDelivery::new(OWNER);
        delivery
            .start(
                &scene,
                &PlayerAppearance {
                    entity: OWNER,
                    slot: 0,
                    team: 1,
                    card: &PlayerCard::default(),
                },
                FIRST_TICK,
            )
            .unwrap();
        flush(&mut delivery);
        deliver(&mut delivery, &scene, 1, 0);
        let points: Vec<_> = scene
            .map()
            .objectives
            .iter()
            .filter(|goal| goal.kind == "point")
            .collect();
        assert_eq!(points.len(), durations.len());
        for point in points {
            let (capture, decay) = durations[point.objective.unwrap() as usize];
            assert!(!point.capture_boxes.is_empty());
            let registration = point.initialization_script.as_ref().unwrap();
            let mut receivers = point.script_bindings.iter().filter(|binding| {
                assert_ne!(binding.graph, registration.graph);
                graphs
                    .graph(binding.graph)
                    .unwrap()
                    .nodes
                    .iter()
                    .any(|node| {
                        node.runs_on_server()
                            && node.class == "STUStatescriptEntryGameMessage"
                            && node.literal_game_message_id() == Some(reset)
                    })
            });
            let binding = receivers.next().expect("point reset receiver");
            assert!(receivers.next().is_none());
            assert_eq!(binding.variables[&capture_seconds].as_f64(), Some(capture));
            assert_eq!(binding.variables[&decay_seconds].as_f64(), Some(decay));
            let entity = MAP_ENTITY_BIT | point.placeable.unwrap();
            assert_eq!(
                scene.simulation().capture_point_graph(entity),
                Some(binding.graph)
            );
            assert!(
                delivery.objective_views[&entity]
                    .snapshot
                    .has_graph(binding.graph)
            );
            let mut outlines = point.outline_script_bindings.iter().filter(|binding| {
                graphs
                    .graph(binding.graph)
                    .unwrap()
                    .nodes
                    .iter()
                    .any(|node| {
                        node.runs_on_server()
                            && node.class == "STUStatescriptStateGameMessageEntry"
                            && node.literal_game_message_id() == Some(outline_provider)
                    })
            });
            let outline = outlines.next().expect("outline provider receiver");
            assert!(outlines.next().is_none());
            assert_eq!(
                scene
                    .simulation()
                    .capture_outline_graph(MAP_ENTITY_BIT | point.outline.unwrap()),
                Some(outline.graph)
            );
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Hybrid maps, scripts and collision"]
fn prepared_hybrid_retires_capture_before_switching_to_the_payload() {
    use crate::pvp_mode::MODE_HYBRID;
    use crate::room_primitives::BarrierKind;

    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let card = PlayerCard::default();
    let mut count = 0;
    let mut scripted_starts = 0;
    let mut signed_rooms = 0;
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/hybrid-round-v1.json"
    ))
    .unwrap();
    let sign_state = &fixture["expected"]["restricted_sign"];
    let contract = timed_objective_contract();
    let refresh_contract = &contract["prepared_room"];
    let refresh_position = refresh_contract["refresh_action_position"]
        .as_u64()
        .unwrap() as u16;
    let refresh_remote = refresh_contract["refresh_remote_slot"].as_i64().unwrap() as i32;
    let before_handoff = refresh_contract["hybrid_capture_refreshes"]
        .as_u64()
        .unwrap();
    let after_handoff = refresh_contract["hybrid_handoff_refreshes"]
        .as_u64()
        .unwrap();
    let assert_signs = |world: &WorldDelivery, signs: &[u32], state: &str| {
        for entity in signs {
            assert!(world.identity_ready(*entity));
            let sign = &world.objective_views[entity].snapshot;
            let flags = sign.instance_variables(1).unwrap();
            for (key, field) in [(0x0877, "hide_blue"), (0x0878, "hide_red")] {
                assert_eq!(
                    flags[&key],
                    ScriptValue::Bool(sign_state[field].as_bool().unwrap())
                );
            }
            let state = sign_state[state].as_u64().unwrap() as u16;
            assert_eq!(
                sign.instance_states(1).unwrap(),
                [state].into_iter().collect()
            );
        }
    };
    for listing in catalog.map_catalog() {
        let Some(map) = catalog.game_map(listing.guid, MODE_HYBRID, "Hybrid", false, &[6, 6])
        else {
            continue;
        };
        let Some(route) = &map.payload_route else {
            continue;
        };
        let signs: Vec<_> = route
            .barriers
            .iter()
            .filter(|entry| {
                entry.kind == BarrierKind::RestrictedSign && entry.rooms.contains(&(2, 1))
            })
            .map(|entry| entry.entity)
            .collect();
        if !signs.is_empty() {
            assert_eq!(
                signs.len() as u64,
                sign_state["signs_per_variant"].as_u64().unwrap()
            );
            signed_rooms += 1;
        }
        assert_eq!(route.stage_seconds, [180.0, 120.0]);
        assert_eq!(route.later_spawns.len(), 2);
        assert!(route.later_spawns.iter().all(|spawns| {
            [0, 1]
                .into_iter()
                .all(|team| spawns.iter().any(|spawn| spawn.team == Some(team)))
        }));
        let point = map
            .objectives
            .iter()
            .find(|goal| goal.kind == "point")
            .unwrap();
        let point_id = MAP_ENTITY_BIT | point.placeable.unwrap();
        let rim_id = MAP_ENTITY_BIT | point.outline.unwrap();
        let outline_locked =
            timed_objective_contract()["prepared_capture_placement"]["outline_locked_variable"]
                .as_u64()
                .unwrap() as u32;
        let point_position = point.capture_boxes[0][4..7].try_into().unwrap();
        let capture_seconds = point.capture_seconds.unwrap().ceil() as u64;
        let cart = map
            .objectives
            .iter()
            .find(|goal| goal.kind == "payload")
            .unwrap();
        let cart_id = MAP_ENTITY_BIT | cart.placeable.unwrap();
        let unlock_delay = cart.unlock_delay;
        let unlock_duration = cart.unlock_seconds;
        let auto_drive = cart.auto_drive;
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let rim_graph = scene.simulation().capture_outline_graph(rim_id).unwrap();
        if !signs.is_empty() {
            let graph = scene.payload_presentation().unwrap().0.graph(0xf6).unwrap();
            let state = sign_state["visible_state"].as_u64().unwrap() as usize;
            let slot = sign_state["remote_slot"].as_u64().unwrap() as usize;
            assert_eq!(
                graph.remote_positions()[slot],
                graph.state(state).unwrap().pos
            );
        }
        let mut attack = WorldDelivery::new(OWNER);
        let mut defend = WorldDelivery::new(OWNER);
        for (world, team) in [(&mut attack, 1), (&mut defend, 0)] {
            world
                .start(
                    &scene,
                    &PlayerAppearance {
                        entity: OWNER,
                        slot: 0,
                        team,
                        card: &card,
                    },
                    FIRST_TICK,
                )
                .unwrap();
            flush(world);
            assert!(world.identity_ready(cart_id));
            world
                .queue_custom_mode_presentation(&scene, FIRST_TICK, team, Duration::ZERO)
                .unwrap();
            assert_eq!(world.mode.latest_data(), 0);
            assert_checkpoint_baselines(world, &scene, "hybrid");
            let ready = world.ready();
            let initial_pose = ready
                .iter()
                .find_map(|record| {
                    (record.record.update.entity == cart_id)
                        .then_some(record.record.update.movement)
                        .flatten()
                })
                .expect("locked cart pose before the mode baseline");
            assert_eq!(
                initial_pose.position,
                scene.payload_round().unwrap().pose().position
            );
            assert_eq!(initial_pose.velocity, [0.0; 3]);
            let checkpoint = MAP_ENTITY_BIT | scene.payload_round().unwrap().checkpoints[0].1;
            let first = send(world, checkpoint);
            world.acknowledge(outcome(Arc::clone(&first), false), Duration::ZERO);
            world
                .queue_custom_mode_presentation(&scene, FIRST_TICK + 1, team, Duration::ZERO)
                .unwrap();
            assert_eq!(world.mode.latest_data(), 0);
            let retry = send(world, checkpoint);
            assert!(Arc::ptr_eq(&first, &retry));
            world.acknowledge(outcome(retry, true), Duration::ZERO);
            flush(world);
            deliver(world, &scene, team, 0);
            assert!(signs.iter().all(|&entity| !world.identity_ready(entity)));
        }
        let step = |scene: &mut PreparedScene, at: u64, actors: &[ActorSample]| {
            scene
                .advance_custom_mode(Duration::from_secs(at), [1, 1])
                .unwrap();
            let Some(PvpObjectiveRuntime::Hybrid(round)) =
                scene.simulation_mut().pvp_objective_mut()
            else {
                panic!("missing authored hybrid round");
            };
            round.advance(at as f64, actors);
            scene
                .simulation_mut()
                .sync_timed_objective(FIRST_TICK + at as u32, Duration::from_secs(at))
                .unwrap();
            scene
                .advance_custom_mode(Duration::from_secs(at), [1, 1])
                .unwrap();
        };
        let goals: Vec<_> = std::iter::once(ScriptValue::Entity(point_id))
            .chain(
                scene
                    .payload_round()
                    .unwrap()
                    .checkpoints
                    .iter()
                    .map(|&(_, placeable)| ScriptValue::Entity(MAP_ENTITY_BIT | placeable)),
            )
            .collect();
        assert_eq!(
            scene
                .simulation()
                .timed_objectives()
                .map(|view| view.goals.as_slice()),
            Some(goals.as_slice())
        );
        let goals = ScriptValue::Array(goals);
        step(&mut scene, 0, &[]);
        step(&mut scene, 30, &[]);
        for (world, team) in [(&mut attack, 1), (&mut defend, 0)] {
            deliver(world, &scene, team, 30);
            assert!(world.identity_ready(rim_id));
            let rim = &world.objective_views[&rim_id].snapshot;
            assert!(rim.has_graph(rim_graph));
            assert_eq!(
                rim.instance_variables(1).unwrap()[&outline_locked],
                ScriptValue::Bool(true)
            );
            assert_cart_activation(world, cart_id, false);
            assert_cart_progress(world, cart_id, 0.0);
            let values = world.payload_mode_view.as_ref().unwrap().entity_variables();
            assert_eq!(values[&0x3058], goals);
            assert_eq!(values[&0x2937], ScriptValue::Entity(point_id));
            assert_timed_objective_hud(world, None);
        }

        step(&mut scene, 75, &[]);
        assert_eq!(scene.payload_round().unwrap().deadline, 375.0);
        let attacker = ActorSample::living(0xa000_8500, 1, point_position);
        let defender = ActorSample::living(0xa000_8600, 0, point_position);
        step(&mut scene, 76, &[attacker, defender]);
        assert_eq!(scene.capture_round().unwrap().current().progress, 0.0);
        deliver(&mut attack, &scene, 1, 76);
        deliver(&mut defend, &scene, 0, 76);
        assert_timed_objective_hud(&attack, None);
        assert_timed_objective_hud(&defend, None);
        step(&mut scene, 77, &[attacker]);
        let progress = scene.capture_round().unwrap().current().progress;
        assert!(progress > 0.0 && progress < 1.0);
        assert_cart_refreshes(&scene, before_handoff);
        deliver(&mut attack, &scene, 1, 77);
        deliver(&mut defend, &scene, 0, 77);
        for world in [&attack, &defend] {
            assert_timed_objective_hud(world, None);
            assert_objective_hud_progress(world, progress);
            assert_timed_hud_goal(world, true);
        }
        let captured_at = 76 + capture_seconds;
        step(&mut scene, captured_at, &[attacker]);
        assert_cart_refreshes(&scene, after_handoff);
        let action = scene.simulation().timed_objectives().unwrap().frame_actions[0].callout;
        assert_eq!(action.position, refresh_position);
        let (graphs, codecs) = scene.payload_presentation().unwrap();
        let mode_graph = graphs
            .mode_scripts(scene.map().mode_guid)
            .and_then(|scripts| scripts.graph)
            .and_then(|graph| graphs.graph(graph))
            .unwrap();
        assert_eq!(
            mode_graph.node(action.position).unwrap().remote,
            refresh_remote
        );
        let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs);
        assert_eq!(scene.payload_round().unwrap().deadline, 555.0);
        let first_checkpoint =
            ScriptValue::Entity(MAP_ENTITY_BIT | scene.payload_round().unwrap().checkpoints[0].1);
        assert_eq!(
            scene.simulation().timed_objectives().unwrap().current,
            first_checkpoint
        );
        attack
            .queue_custom_mode_presentation(&scene, FIRST_TICK, 1, Duration::from_secs(captured_at))
            .unwrap();
        let retired = send(&mut attack, point_id);
        let capture_mode = attack.mode.latest_data();
        attack.acknowledge(outcome(Arc::clone(&retired), false), Duration::ZERO);
        attack
            .queue_custom_mode_presentation(&scene, FIRST_TICK, 1, Duration::from_secs(captured_at))
            .unwrap();
        assert_eq!(attack.mode.latest_data(), capture_mode);
        let retried = send(&mut attack, point_id);
        assert!(Arc::ptr_eq(&retired, &retried));
        attack.acknowledge(outcome(retried, true), Duration::ZERO);
        flush(&mut attack);

        for (world, team) in [(&mut attack, 1), (&mut defend, 0)] {
            let mut refresh_delivered = false;
            for offset in 0..10 {
                let tick = FIRST_TICK + offset;
                let at = Duration::from_secs(captured_at);
                let previous = world.payload_mode_view.clone().unwrap();
                world.present(&scene, tick).unwrap();
                world
                    .queue_custom_mode_presentation(&scene, tick, team, at)
                    .unwrap();
                let current = world.payload_mode_view.as_ref().unwrap();
                if current.acknowledged_callout() == action.serial {
                    let first_frame = world.mode.delivered() + 1;
                    let last_frame = world.mode.latest_data();
                    let expected = encoder
                        .mounted_delta_with_actions(
                            Some(&previous),
                            current,
                            last_frame,
                            &[(action.instance, action.position)],
                        )
                        .unwrap()
                        .unwrap();
                    let expected =
                        crate::script_wire::chunk(&expected, first_frame, last_frame - first_frame)
                            .unwrap();
                    let sent = send(world, GAME_MODE_ENTITY);
                    assert_eq!(sent.update.chunk.as_ref(), Some(&expected));
                    world.acknowledge(outcome(Arc::clone(&sent), false), Duration::ZERO);
                    world
                        .queue_custom_mode_presentation(&scene, tick, team, at)
                        .unwrap();
                    assert_eq!(world.mode.latest_data(), last_frame);
                    let retry = send(world, GAME_MODE_ENTITY);
                    assert!(Arc::ptr_eq(&sent, &retry));
                    world.acknowledge(outcome(retry, true), Duration::ZERO);
                    assert_eq!(world.mode.delivered(), last_frame);
                    refresh_delivered = true;
                    break;
                }
                flush(world);
            }
            assert!(refresh_delivered);
            deliver(world, &scene, team, captured_at);
            assert!(!world.identity_ready(rim_id));
            let point = &world.objective_views[&point_id].snapshot;
            assert_eq!(
                point.entity_variables()[&0x28a0],
                ScriptValue::Array(vec![ScriptValue::Entity(attacker.entity)])
            );
            assert!(
                !world.objective_views[&point_id]
                    .capture_state
                    .unwrap()
                    .waypoint
            );
            assert_eq!(world.payload_audio.unwrap().stage, 1);
            assert_eq!(
                world
                    .payload_mode_view
                    .as_ref()
                    .unwrap()
                    .instance_variables(1)
                    .unwrap()[&0x2937],
                first_checkpoint
            );
            assert!(world.payload_progress_bound);
            assert_timed_objective_hud(world, Some(cart_id));
            assert_timed_live_score(world, "first_completion");
            assert_cart_activation(world, cart_id, true);
            assert_cart_progress(world, cart_id, 0.0);
            assert_objective_hud_progress(world, 0.0);
            assert!(
                world.objective_views[&cart_id]
                    .snapshot
                    .instance_states(1)
                    .unwrap()
                    .contains(&137)
            );
        }

        let unlocking_at = captured_at + unlock_delay.ceil() as u64;
        step(&mut scene, unlocking_at, &[]);
        assert_eq!(scene.payload_round().unwrap().mover.distance, 0.0);
        let mut late = WorldDelivery::new(OWNER);
        late.start(
            &scene,
            &PlayerAppearance {
                entity: OWNER,
                slot: 0,
                team: 0,
                card: &card,
            },
            FIRST_TICK,
        )
        .unwrap();
        deliver(&mut late, &scene, 0, unlocking_at);
        assert_checkpoint_baselines(&late, &scene, "hybrid");
        assert_timed_objective_hud(&late, Some(cart_id));
        assert_timed_live_score(&late, "first_completion");
        assert_cart_activation(&late, cart_id, true);
        assert_cart_progress(&late, cart_id, 0.0);
        assert_objective_hud_progress(&late, 0.0);
        assert_timed_hud_goal(&late, true);
        assert_eq!(
            late.payload_mode_view
                .as_ref()
                .unwrap()
                .acknowledged_callout(),
            action.serial
        );
        assert!(!late.identity_ready(rim_id));
        assert!(late.objective_views[&point_id].capture_state.is_none());
        assert_eq!(
            late.payload_mode_view.as_ref().unwrap().entity_variables()[&0x3058],
            goals
        );
        assert_eq!(
            late.payload_mode_view
                .as_ref()
                .unwrap()
                .instance_variables(1)
                .unwrap()[&0x2937],
            first_checkpoint
        );
        let view = &late.objective_views[&cart_id].snapshot;
        assert!(view.instance_states(1).unwrap().contains(&21));
        assert!(!view.instance_variables(1).unwrap().contains_key(&0x0854));
        assert_eq!(
            view.instance_variables(1).unwrap()[&0x30a6],
            ScriptValue::Integer(1)
        );
        assert_eq!(late.payload_audio.unwrap().stage, 1);

        let moving_at = captured_at + (unlock_delay + unlock_duration).ceil() as u64;
        let section_var = sign_state["section_variable"].as_u64().unwrap() as u32;
        for &entity in &signs {
            let sign = scene.simulation().room_sign_snapshot(entity).unwrap();
            assert!(!sign.instances[&1].variables.contains_key(&section_var));
        }
        let step_room = |scene: &mut PreparedScene, at: u64| {
            let now = Duration::from_secs(at);
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, FIRST_TICK + at as u32, now)
                .unwrap();
            scene.advance_custom_mode(now, [1, 1]).unwrap();
        };
        let rail_attacker = if signs.is_empty() {
            step(&mut scene, moving_at + 1, &[]);
            None
        } else {
            // The authored arrival runs in finish_tick, which samples live room bodies.
            step_room(&mut scene, moving_at + 1);
            let body = avatar(1, 1);
            let feet = cart_visible_feet(&assets, &scene, 2.0);
            scene
                .simulation_mut()
                .spawn_player_body(fixture_player_state(
                    body,
                    OWNER + 1,
                    1,
                    1,
                    feet,
                    200.0,
                    false,
                ))
                .unwrap();
            Some(body)
        };
        let moved = scene.payload_round().unwrap().mover.distance;
        if auto_drive {
            assert!(moved > 0.0);
            scripted_starts += 1;
        } else {
            assert_eq!(moved, 0.0);
        }

        // Both checkpoints are reached by moving through their real rail nodes.
        let mut at = moving_at + 1;
        for stage in 1..=2 {
            while scene.payload_round().unwrap().stage < stage {
                at += 1;
                assert!(
                    at < moving_at + 400,
                    "payload failed to reach checkpoint in {}",
                    listing.name
                );
                if let Some(body) = rail_attacker {
                    let feet = cart_visible_feet(&assets, &scene, 2.0);
                    scene.simulation_mut().player_body_mut(body).unwrap().mover = mover_at(feet);
                    step_room(&mut scene, at);
                } else {
                    let position = scene.payload_round().unwrap().pose().position;
                    step(
                        &mut scene,
                        at,
                        &[ActorSample::living(attacker.entity, 1, position)],
                    );
                }
                if scene.payload_round().unwrap().gate_impact_started.is_some() && stage == 2 {
                    deliver(&mut attack, &scene, 1, at);
                }
            }
            deliver(&mut attack, &scene, 1, at);
            deliver(&mut defend, &scene, 0, at);
            let rail = &scene.payload_round().unwrap().mover;
            let progress = rail.distance / rail.track.total_length;
            assert_cart_progress(&attack, cart_id, progress);
            assert_cart_progress(&defend, cart_id, progress);
            assert_objective_hud_progress(&attack, progress);
            assert_objective_hud_progress(&defend, progress);
            if stage == 1 {
                assert_timed_live_score(&attack, "second_completion");
                assert_timed_live_score(&defend, "second_completion");
                assert_eq!(scene.payload_round().unwrap().deadline, 675.0);
                assert_eq!(attack.payload_audio.unwrap().stage, 2);
                assert_eq!(defend.payload_audio.unwrap().stage, 2);
                if !signs.is_empty() {
                    assert!(signs.iter().all(|&entity| !attack.identity_ready(entity)));
                    let now = Duration::from_secs(at);
                    let change_team =
                        |world: &mut WorldDelivery, scene: &mut PreparedScene, team| {
                            world.change_viewer_team(team, scene.simulation_mut());
                            world.queue_player_seat(
                                crate::match_scene::player_seat_update(OWNER, team, 0, false, true)
                                    .unwrap(),
                                None,
                            );
                        };
                    change_team(&mut attack, &mut scene, 0);
                    attack
                        .queue_custom_mode_presentation(&scene, FIRST_TICK, 0, now)
                        .unwrap();
                    assert!(
                        attack
                            .ready()
                            .iter()
                            .all(|record| !signs.contains(&record.record.update.entity))
                    );
                    flush(&mut attack);

                    attack
                        .queue_custom_mode_presentation(&scene, FIRST_TICK, 0, now)
                        .unwrap();
                    let intro = attack
                        .ready()
                        .into_iter()
                        .find(|record| record.record.update.entity == signs[0])
                        .unwrap();
                    assert!(matches!(
                        intro.record.update.operation,
                        Some(Operation::Placeable(_))
                    ));
                    let index = intro.index;
                    let first = intro.tracked();
                    attack.sent(&[index]);
                    attack.acknowledge(outcome(Arc::clone(&first), false), now);
                    assert!(
                        attack
                            .ready()
                            .iter()
                            .any(|record| Arc::ptr_eq(&first, &record.tracked()))
                    );
                    deliver(&mut attack, &scene, 0, at);
                    assert_signs(&attack, &signs, "visible_state");
                    assert_signs(&defend, &signs, "visible_state");

                    let id = |key: &str| sign_state[key].as_u64().unwrap() as u32;
                    let suppression_var = id("suppression_variable");
                    let assert_room_signs = |scene: &PreparedScene, section, suppressed| {
                        for &entity in &signs {
                            let snapshot = scene.simulation().room_sign_snapshot(entity).unwrap();
                            assert_eq!(
                                snapshot.instances[&1].variables.get(&section_var),
                                Some(&ScriptValue::Integer(section)),
                                "{} sign {entity:#010x} did not bind section {section}",
                                listing.name,
                            );
                            assert_eq!(
                                snapshot.variables.get(&suppression_var)
                                    == Some(&ScriptValue::Bool(true)),
                                suppressed,
                            );
                        }
                    };
                    assert_room_signs(
                        &scene,
                        sign_state["checkpoint_section"].as_i64().unwrap(),
                        false,
                    );
                    let topic = |key: &str| {
                        orpheus_core::parse_guid(sign_state[key].as_str().unwrap()).unwrap()
                    };
                    let dispatch = |scene: &mut PreparedScene, sender, id, parameters| {
                        scene
                            .simulation_mut()
                            .dispatch_room_sign_message(
                                at * 1000,
                                sender,
                                crate::script_init::RoomMessage { id, parameters },
                            )
                            .unwrap();
                    };
                    let sender = MAP_ENTITY_BIT | scene.payload_round().unwrap().checkpoints[0].1;
                    let matching_section = sign_state["matching_section"].as_i64().unwrap();
                    dispatch(
                        &mut scene,
                        sender,
                        topic("section_message"),
                        crate::script_wire::Variables::from([(
                            id("section_parameter"),
                            ScriptValue::Integer(matching_section),
                        )]),
                    );
                    assert_room_signs(&scene, matching_section, true);

                    for world in [&mut attack, &mut defend] {
                        world
                            .queue_custom_mode_presentation(&scene, FIRST_TICK, 0, now)
                            .unwrap();
                        let sent = send(world, signs[0]);
                        world.acknowledge(outcome(Arc::clone(&sent), false), now);
                        let retry = send(world, signs[0]);
                        assert!(Arc::ptr_eq(&sent, &retry));
                        world.acknowledge(outcome(retry, true), now);
                        deliver(world, &scene, 0, at);
                        assert_signs(world, &signs, "suppressed_state");
                    }
                    let mut late_defender = WorldDelivery::new(OWNER);
                    late_defender
                        .start(
                            &scene,
                            &PlayerAppearance {
                                entity: OWNER,
                                slot: 0,
                                team: 0,
                                card: &card,
                            },
                            FIRST_TICK,
                        )
                        .unwrap();
                    deliver(&mut late_defender, &scene, 0, at);
                    assert_signs(&late_defender, &signs, "suppressed_state");

                    dispatch(
                        &mut scene,
                        GAME_MODE_ENTITY,
                        topic("reset_message"),
                        crate::script_wire::Variables::new(),
                    );
                    assert_room_signs(&scene, matching_section, false);
                    deliver(&mut defend, &scene, 0, at);
                    assert_signs(&defend, &signs, "visible_state");

                    change_team(&mut attack, &mut scene, 1);
                    deliver(&mut attack, &scene, 1, at);
                    assert!(signs.iter().all(|&entity| !attack.identity_ready(entity)));
                    assert_signs(&defend, &signs, "visible_state");
                }
            }
        }
        assert_eq!(attack.payload_audio.unwrap().winner, Some(1));
        assert_eq!(defend.payload_audio.unwrap().phase, MatchPhase::Complete);
        assert_eq!(scene.payload_round().unwrap().stage, 2);
        assert!(signs.iter().all(|&entity| !defend.identity_ready(entity)));
        count += 1;
    }
    assert_eq!((count, scripted_starts), (10, 6));
    assert_eq!(
        signed_rooms,
        sign_state["signed_variants"].as_u64().unwrap()
    );
}

fn room_shapes_at(scene: &mut PreparedScene, at: u64) -> usize {
    let (simulation, queries) = scene.bot_simulation();
    simulation
        .finish_tick(
            &queries,
            FIRST_TICK + at as u32 * 60,
            Duration::from_secs(at),
        )
        .unwrap();
    simulation.payload_contact_world().unwrap().shapes().len()
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Assault maps, scripts and collision"]
fn prepared_capture_course_acknowledges_point_switch_and_late_join() {
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/assault-round-v1.json"
    ))
    .unwrap();
    let waypoint = u64::from_str_radix(
        fixture["presentation"]["waypoint_type"]
            .as_str()
            .unwrap()
            .trim_start_matches("0x"),
        16,
    )
    .unwrap();
    let card = PlayerCard::default();
    let capture_refreshes = timed_objective_contract()["expected"]["capture_only_refreshes"]
        .as_u64()
        .unwrap();
    let mut maps = 0;
    for listing in catalog.map_catalog() {
        let Some(map) = catalog.game_map(listing.guid, MODE_ASSAULT, "Assault", false, &[6, 6])
        else {
            continue;
        };
        let Some(course) = &map.capture_course else {
            continue;
        };
        assert!(!course.room_models.is_empty());
        assert!(!course.later_spawns[0].is_empty());
        let points: [crate::game_content::MapObjective; 2] =
            map.objectives.clone().try_into().unwrap();
        assert!(
            points
                .iter()
                .all(|point| !point.capture_boxes.is_empty() && point.decay_seconds.is_some())
        );
        let ids = points
            .each_ref()
            .map(|point| MAP_ENTITY_BIT | point.placeable.unwrap());
        let rims = points
            .each_ref()
            .map(|point| MAP_ENTITY_BIT | point.outline.unwrap());
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let rim_graphs = rims.map(|rim| scene.simulation().capture_outline_graph(rim).unwrap());
        assert_cart_refreshes(&scene, capture_refreshes);
        let goals = ids.map(ScriptValue::Entity).to_vec();
        assert_eq!(
            scene
                .simulation()
                .timed_objectives()
                .map(|view| view.goals.as_slice()),
            Some(goals.as_slice())
        );
        let goals = ScriptValue::Array(goals);
        assert!(scene.simulation().payload_contact_world().is_some());
        let mut attack = WorldDelivery::new(OWNER);
        let mut defend = WorldDelivery::new(OWNER);
        for (world, team) in [(&mut attack, 1), (&mut defend, 0)] {
            world
                .start(
                    &scene,
                    &PlayerAppearance {
                        entity: OWNER,
                        slot: 0,
                        team,
                        card: &card,
                    },
                    FIRST_TICK,
                )
                .unwrap();
            flush(world);
            world
                .queue_custom_mode_presentation(&scene, FIRST_TICK, team, Duration::ZERO)
                .unwrap();
            assert_eq!(world.mode.latest_data(), 0);
            let descriptor = send(world, ids[0]);
            world.acknowledge(outcome(Arc::clone(&descriptor), false), Duration::ZERO);
            world
                .queue_custom_mode_presentation(&scene, FIRST_TICK, team, Duration::ZERO)
                .unwrap();
            let retried = send(world, ids[0]);
            assert!(Arc::ptr_eq(&descriptor, &retried));
            world.acknowledge(outcome(retried, true), Duration::ZERO);
            flush(world);
            deliver(world, &scene, team, 0);
            assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Waiting);
            let values = world.payload_mode_view.as_ref().unwrap().entity_variables();
            assert_eq!(values[&0x3058], goals);
            assert_eq!(values[&0x2937], ScriptValue::Entity(ids[0]));
            assert_objective_hud_progress(world, 0.0);
            assert_timed_hud_goal(world, false);
            assert_timed_objective_hud(world, None);
            assert_timed_live_score(world, "initial");
            assert!(
                !world.objective_views[&ids[0]]
                    .capture_state
                    .unwrap()
                    .waypoint
            );
        }
        advance(&mut scene, 0, &[]);
        advance(&mut scene, 30, &[]);
        let closed_room_shapes = room_shapes_at(&mut scene, 30);
        for (world, team, text) in [(&mut attack, 1, 0x10c4), (&mut defend, 0, 0x10c5)] {
            deliver(world, &scene, team, 30);
            let state = world.objective_views[&ids[0]]
                .snapshot
                .instance_variables(1)
                .unwrap();
            assert_eq!(state[&0x27ac], ScriptValue::Bool(true));
            assert_eq!(state[&0x3f75], ScriptValue::Asset(waypoint));
            assert_eq!(state[&0x2f61], ScriptValue::Integer(3));
            assert!(world.identity_ready(rims[0]));
            assert!(!world.identity_ready(rims[1]));
            assert!(
                world.objective_views[&rims[0]]
                    .snapshot
                    .has_graph(rim_graphs[0])
            );
            assert_eq!(
                world.payload_mode_view.as_ref().unwrap().entity_variables()[&0x0783],
                ScriptValue::Asset(0x0de0_0000_0000_0000 | text)
            );
        }
        advance(&mut scene, 75, &[]);
        let now = Duration::from_secs(75);
        let applied = attack.objective_views[&rims[0]].stream.delivered();
        for offset in 0..10 {
            attack
                .queue_custom_mode_presentation(&scene, FIRST_TICK + offset, 1, now)
                .unwrap();
            if attack.ready().iter().any(|entry| {
                entry.record.update.entity == rims[0] && entry.record.update.chunk.is_some()
            }) {
                break;
            }
            flush(&mut attack);
        }
        let unlock = send(&mut attack, rims[0]);
        let mut chunk = BitReader::new(unlock.update.chunk.as_ref().unwrap().as_bytes());
        assert_eq!(chunk.w_u32().unwrap(), applied + 1);
        attack.acknowledge(outcome(Arc::clone(&unlock), false), now);
        attack
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 10, 1, now)
            .unwrap();
        let retry = send(&mut attack, rims[0]);
        assert!(Arc::ptr_eq(&unlock, &retry));
        attack.acknowledge(outcome(retry, true), now);
        assert!(attack.objective_views[&rims[0]].stream.delivered() > applied);
        flush(&mut attack);
        let attacker = ActorSample::living(
            0xa000_8500,
            1,
            points[0].capture_boxes[0][4..7].try_into().unwrap(),
        );
        let a_seconds = points[0].capture_seconds.unwrap() as u64;
        let b_seconds = points[1].capture_seconds.unwrap() as u64;
        for segment in [1, 2] {
            let at = 75 + (a_seconds * segment).div_ceil(3);
            advance(&mut scene, at, &[attacker]);
            let progress = scene.capture_round().unwrap().current().progress;
            assert_eq!(
                scene.simulation().timed_objectives().unwrap().hud.progress,
                ScriptValue::Float(progress)
            );
            if segment == 2 {
                let now = Duration::from_secs(at);
                attack
                    .queue_custom_mode_presentation(&scene, FIRST_TICK + 10, 1, now)
                    .unwrap();
                let delta = send(&mut attack, GAME_MODE_ENTITY);
                attack.acknowledge(outcome(Arc::clone(&delta), false), now);
                attack
                    .queue_custom_mode_presentation(&scene, FIRST_TICK + 10, 1, now)
                    .unwrap();
                let retry = send(&mut attack, GAME_MODE_ENTITY);
                assert!(Arc::ptr_eq(&delta, &retry));
                attack.acknowledge(outcome(retry, true), now);
            }
            for (world, team) in [(&mut attack, 1), (&mut defend, 0)] {
                deliver(world, &scene, team, at);
                assert!(world.payload_progress_bound);
                let point = &world.objective_views[&ids[0]].snapshot;
                assert_eq!(
                    point.instance_variables(1).unwrap()[&0x27ac],
                    ScriptValue::Bool(false)
                );
                let fields = point.entity_variables();
                assert_eq!(
                    fields[&0x266d],
                    ScriptValue::Array(vec![ScriptValue::Entity(attacker.entity)])
                );
                let ScriptValue::Float(progress) = fields[&0x268a] else {
                    panic!("missing progress")
                };
                assert!(progress + 1e-9 >= segment as f64 / 3.0);
                assert_objective_hud_progress(world, progress);
            }
        }
        assert!(room_shapes_at(&mut scene, 75 + (a_seconds * 2).div_ceil(3)) < closed_room_shapes);
        let switch_at = 75 + a_seconds;
        advance(&mut scene, switch_at, &[attacker]);
        assert_eq!(scene.capture_round().unwrap().stage, 1);
        assert_cart_refreshes(&scene, capture_refreshes);
        assert_eq!(
            scene.simulation().timed_objectives().unwrap().current,
            ScriptValue::Entity(ids[1])
        );
        assert_eq!(scene.capture_round().unwrap().deadline, 495.0);
        attack
            .queue_custom_mode_presentation(&scene, FIRST_TICK, 1, Duration::from_secs(switch_at))
            .unwrap();
        let retire = send(&mut attack, ids[0]);
        attack.acknowledge(outcome(Arc::clone(&retire), false), Duration::ZERO);
        attack
            .queue_custom_mode_presentation(&scene, FIRST_TICK, 1, Duration::from_secs(switch_at))
            .unwrap();
        assert!(
            !attack.objective_views[&ids[1]]
                .capture_state
                .unwrap()
                .waypoint
        );
        let retry = send(&mut attack, ids[0]);
        assert!(Arc::ptr_eq(&retire, &retry));
        attack.acknowledge(outcome(retry, true), Duration::ZERO);
        flush(&mut attack);
        deliver(&mut attack, &scene, 1, switch_at);
        deliver(&mut defend, &scene, 0, switch_at);
        let mut late = WorldDelivery::new(OWNER);
        late.start(
            &scene,
            &PlayerAppearance {
                entity: OWNER,
                slot: 0,
                team: 1,
                card: &card,
            },
            FIRST_TICK,
        )
        .unwrap();
        deliver(&mut late, &scene, 1, switch_at);
        for world in [&attack, &defend, &late] {
            assert_timed_objective_hud(world, None);
            assert_objective_hud_progress(world, 0.0);
            assert_timed_hud_goal(world, true);
            assert_timed_live_score(world, "first_completion");
            assert_eq!(
                u64::from(
                    world
                        .payload_mode_view
                        .as_ref()
                        .unwrap()
                        .acknowledged_callout()
                ),
                capture_refreshes
            );
            assert_eq!(
                world.payload_mode_view.as_ref().unwrap().entity_variables()[&0x3058],
                goals
            );
            assert_eq!(
                world.payload_mode_view.as_ref().unwrap().entity_variables()[&0x2937],
                ScriptValue::Entity(ids[1])
            );
            assert!(
                !world.objective_views[&ids[0]]
                    .capture_state
                    .unwrap()
                    .waypoint
            );
            assert!(
                world.objective_views[&ids[0]]
                    .capture_state
                    .unwrap()
                    .completed
            );
            assert!(world.objective_views[&ids[1]].capture_state.unwrap().active);
            assert!(!world.identity_ready(rims[0]));
            assert!(world.identity_ready(rims[1]));
            assert!(
                world.objective_views[&rims[1]]
                    .snapshot
                    .has_graph(rim_graphs[1])
            );
        }
        let attacker = ActorSample::living(
            attacker.entity,
            1,
            points[1].capture_boxes[0][4..7].try_into().unwrap(),
        );
        advance(&mut scene, switch_at + b_seconds, &[attacker]);
        for (world, team) in [(&mut attack, 1), (&mut defend, 0), (&mut late, 1)] {
            deliver(world, &scene, team, switch_at + b_seconds);
            assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Complete);
            assert_timed_live_score(world, "second_completion");
            assert_eq!(
                world.payload_mode_view.as_ref().unwrap().entity_variables()[&0x1d65],
                ScriptValue::Integer(1)
            );
            assert_eq!(
                world.payload_mode_view.as_ref().unwrap().entity_variables()[&0x3101],
                ScriptValue::Array(vec![ScriptValue::Integer(0), ScriptValue::Integer(2)])
            );
            assert!(
                !world.objective_views[&ids[1]]
                    .capture_state
                    .unwrap()
                    .waypoint
            );
            assert!(!world.identity_ready(rims[1]));
        }
        maps += 1;
    }
    assert_eq!(maps, 6);
}
