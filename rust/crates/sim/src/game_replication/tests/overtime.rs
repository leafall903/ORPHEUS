use super::{
    payload::{assert_cart_forward_motion, cart_unlock_contract, flush, send},
    *,
};
use crate::{
    pvp_mode::{
        MODE_ASSAULT, MODE_CONTROL, MODE_ESCORT, MODE_HYBRID, PvpObjectiveRuntime,
        START_IMMEDIATELY,
    },
    room_primitives::ActorSample,
    script_wire::Value as ScriptValue,
    world::GAME_MODE_ENTITY,
};

fn advance(scene: &mut PreparedScene, at: f64, actors: &[ActorSample]) {
    let now = Duration::from_secs_f64(at);
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    scene
        .simulation_mut()
        .pvp_objective_mut()
        .unwrap()
        .advance(at, actors);
    scene
        .simulation_mut()
        .sync_timed_objective(FIRST_TICK + now.as_millis() as u32, now)
        .unwrap();
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    scene.simulation_mut().sync_control_hud(now).unwrap();
}

fn deliver(world: &mut WorldDelivery, scene: &PreparedScene, team: u8, at: f64) {
    for offset in 0..24 {
        let tick = FIRST_TICK + (at * 64.0) as u32 + offset;
        world.present(scene, tick).unwrap();
        world
            .queue_custom_mode_presentation(scene, tick, team, Duration::from_secs_f64(at))
            .unwrap();
        flush(world);
    }
}

fn assert_hud(
    world: &WorldDelivery,
    active: bool,
    remaining: f64,
    fraction: f64,
    stack: u16,
    burn: u16,
) {
    assert_overtime_fill(world, active, remaining, fraction, stack);
    let mode = world.payload_mode_view.as_ref().expect("mounted mode");
    assert_eq!(mode.state_payload(1, burn).is_some(), active);
}

fn assert_overtime_fill(
    world: &WorldDelivery,
    active: bool,
    remaining: f64,
    fraction: f64,
    stack: u16,
) {
    let mode = world.payload_mode_view.as_ref().expect("mounted mode");
    let entity = mode.entity_variables();
    assert_eq!(entity[&0x0d40], ScriptValue::Bool(active));
    let ScriptValue::Float(seconds) = entity[&0x1b3b] else {
        panic!("missing overtime seconds")
    };
    assert!(
        (seconds - remaining).abs() < 1e-6,
        "{seconds} != {remaining}"
    );
    assert_eq!(
        mode.instance_variables(1).unwrap()[&0x1e25],
        ScriptValue::Float(5.0)
    );
    let ScriptValue::Map(context) = &entity[&0x59dc] else {
        panic!("missing HUD map")
    };
    let Some((_, ScriptValue::Float(fill))) = context
        .iter()
        .find(|(key, _)| *key == ScriptValue::Integer(0x59da))
    else {
        panic!("missing overtime fill")
    };
    assert!((fill - fraction).abs() < 1e-6, "{fill} != {fraction}");
    assert_eq!(mode.state_payload(1, stack).is_some(), active);
    assert_eq!(mode.state_payload(1, 177).is_some(), active);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 objective maps, graphs and collision"]
fn prepared_objective_overtime_delivers_hud_countdown_retry_and_late_join() {
    let _root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let card = PlayerCard::default();
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/objective-overtime-v1.json"
    ))
    .unwrap();
    let expected = &contract["expected"]["overtime_cues"];
    let sample = |i: usize| {
        contract["input"]["burn_sample_offsets"][i]
            .as_f64()
            .unwrap()
    };
    let remaining = |i: usize| contract["expected"]["burn_remaining"][i].as_f64().unwrap();
    let capacity = contract["expected"]["touch_fuse_capacity"]
        .as_f64()
        .unwrap();
    for (mode_id, name, hybrid_payload) in [
        (MODE_ASSAULT, "Assault", false),
        (MODE_ESCORT, "Escort", false),
        (MODE_HYBRID, "Hybrid", false),
        (MODE_HYBRID, "Hybrid", true),
        (MODE_CONTROL, "Control", false),
    ] {
        let map = catalog
            .map_catalog()
            .into_iter()
            .filter_map(|listing| catalog.game_map(listing.guid, mode_id, name, false, &[6, 6]))
            .find(|map| {
                map.mode_guid == mode_id
                    && match mode_id {
                        MODE_ESCORT => map.payload_route.is_some(),
                        MODE_HYBRID => map.payload_route.is_some() && map.capture_course.is_some(),
                        _ => map.capture_course.is_some(),
                    }
            })
            .expect("prepared objective course");
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let start_peer = |scene: &PreparedScene, team| {
            let mut peer = WorldDelivery::new(OWNER);
            peer.start(
                scene,
                &PlayerAppearance {
                    entity: OWNER,
                    slot: 0,
                    team,
                    card: &card,
                },
                FIRST_TICK,
            )
            .unwrap();
            peer
        };
        let mut peer = start_peer(&scene, 1);
        let mut other = start_peer(&scene, 0);
        for at in [0.0, 30.0, 75.0, 90.0] {
            advance(&mut scene, at, &[]);
            deliver(&mut peer, &scene, 1, at);
            deliver(&mut other, &scene, 0, at);
        }
        if hybrid_payload {
            let capture = scene.capture_round().unwrap().current();
            let attacker = ActorSample::living(0x100, 1, capture.spec.position);
            let at = 90.0 + capture.spec.capture_seconds + 0.1;
            advance(&mut scene, at, &[attacker]);
            deliver(&mut peer, &scene, 1, at);
            deliver(&mut other, &scene, 0, at);
        }
        let (touch, position, stack, burn) =
            match scene.simulation_mut().pvp_objective_mut().unwrap() {
                PvpObjectiveRuntime::Assault(round) => {
                    (round.deadline, round.current().spec.position, 131, 136)
                }
                PvpObjectiveRuntime::Escort(round) => {
                    (round.deadline, round.pose().position, 131, 136)
                }
                PvpObjectiveRuntime::Hybrid(round) if hybrid_payload => {
                    let at = round.escort.deadline;
                    round.advance(at - 3.0, &[]);
                    (at, round.escort.pose().position, 131, 136)
                }
                PvpObjectiveRuntime::Hybrid(round) => (
                    round.capture.deadline,
                    round.capture.current().spec.position,
                    131,
                    136,
                ),
                PvpObjectiveRuntime::Control(round) => {
                    let position = round.stages[round.stage()].point.position;
                    round.advance(
                        90.0 + round.stages[round.stage()].point.capture_seconds + 0.1,
                        &[ActorSample::living(0x101, 0, position)],
                    );
                    assert_eq!(round.owner, 0);
                    (round.last_update + 118.8, position, 80, 81)
                }
                PvpObjectiveRuntime::Deathmatch(_)
                | PvpObjectiveRuntime::Elimination(_)
                | PvpObjectiveRuntime::Ctf(_) => unreachable!(),
            };
        let contest = [
            ActorSample::living(0x100, 1, position),
            ActorSample::living(0x101, 0, position),
        ];
        advance(&mut scene, touch - 2.0, &contest);
        advance(&mut scene, touch - 1.0, &[]);
        deliver(&mut peer, &scene, 1, touch - 1.0);
        deliver(&mut other, &scene, 0, touch - 1.0);
        assert_hud(&peer, false, 0.0, 0.0, stack, burn);

        let check_cues = |world: &WorldDelivery, stage: &str| {
            let count = world
                .payload_cues
                .iter()
                .filter(|&&cue| cue == crate::pvp_mode::CUE_OVERTIME)
                .count();
            assert_eq!(
                count as u64,
                expected[stage].as_u64().unwrap(),
                "{name} payload={hybrid_payload} {stage}"
            );
        };
        check_cues(&peer, "before");
        check_cues(&other, "before");

        // Control's threshold is derived from floating point score accumulation.
        advance(&mut scene, touch + sample(0), &[]);
        let now = Duration::from_secs_f64(touch + sample(0));
        peer.queue_custom_mode_presentation(&scene, FIRST_TICK, 1, now)
            .unwrap();
        let enter = send(&mut peer, GAME_MODE_ENTITY);
        peer.acknowledge(outcome(Arc::clone(&enter), false), now);
        let retry = send(&mut peer, GAME_MODE_ENTITY);
        assert!(Arc::ptr_eq(&enter, &retry));
        peer.acknowledge(outcome(retry, true), now);
        assert_hud(
            &peer,
            true,
            remaining(0),
            remaining(0) / capacity,
            stack,
            burn,
        );
        check_cues(&peer, "present_at_entry");
        deliver(&mut other, &scene, 0, touch + sample(0));
        assert_hud(
            &other,
            true,
            remaining(0),
            remaining(0) / capacity,
            stack,
            burn,
        );
        check_cues(&other, "present_at_entry");
        if mode_id == MODE_CONTROL {
            for world in [&peer, &other] {
                super::control::assert_progress(world, 0.99, 1);
            }
        }

        for i in [1, 2] {
            let previous = peer.mode.latest_data();
            advance(&mut scene, touch + sample(i), &[]);
            deliver(&mut peer, &scene, 1, touch + sample(i));
            assert!(peer.mode.latest_data() > previous, "{name} sample {i}");
            assert_hud(
                &peer,
                true,
                remaining(i),
                remaining(i) / capacity,
                stack,
                burn,
            );
        }
        let mut late = start_peer(&scene, 0);
        deliver(&mut late, &scene, 0, touch + sample(2));
        assert_hud(
            &late,
            true,
            remaining(2),
            remaining(2) / capacity,
            stack,
            burn,
        );
        check_cues(&late, "late_join");
        check_cues(&peer, "present_at_entry");
        if mode_id == MODE_CONTROL {
            super::control::assert_progress(&late, 0.99, 1);
        }

        let exit = if mode_id == MODE_HYBRID && !hybrid_payload {
            let PvpObjectiveRuntime::Hybrid(round) =
                scene.simulation_mut().pvp_objective_mut().unwrap()
            else {
                unreachable!("selected Hybrid course");
            };
            round.capture.points[0].progress = 0.99;
            let at = touch + 3.0;
            advance(&mut scene, at, &contest[..1]);
            assert!(scene.payload_round().unwrap().unlocked_objective());
            at
        } else {
            let at = touch + 5.01;
            advance(&mut scene, at, &[]);
            at
        };
        deliver(&mut peer, &scene, 1, exit);
        assert_hud(&peer, false, 0.0, 0.0, stack, burn);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 King's Row room"]
fn prepared_hybrid_automatic_cart_holds_overtime_until_waypoint_arrival() {
    assert_prepared_hybrid_cart_overtime(false);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 King's Row room"]
fn prepared_hybrid_cart_unlock_holds_overtime_through_automatic_handoff() {
    assert_prepared_hybrid_cart_overtime(true);
}

fn assert_prepared_hybrid_cart_overtime(expires_during_unlock: bool) {
    use crate::{
        mover_settings::SOLDIER_BODY,
        pvp_mode::{FIRST_DEFENDING_TEAM, MatchPhase},
        room_primitives::MAP_ENTITY_BIT,
    };

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/objective-overtime-v1.json"
    ))
    .unwrap();
    let case = &fixture["first_automatic_cart_segment"];
    let unlock_case = &fixture["cart_unlock"];
    let clip = cart_unlock_contract();
    let locked = clip["states"]["locked"].as_u64().unwrap() as u16;
    let unlocking = clip["states"]["unlocking"].as_u64().unwrap() as u16;
    let latch = clip["variables"]["latch"].as_u64().unwrap() as u32;
    let duration = clip["variables"]["duration"].as_u64().unwrap() as u32;
    let clip_case = &clip["kings_row_hybrid"];
    let guid = |key| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
    let sample = case["sample_ms"].as_u64().unwrap();
    let hold_stack = case["hold_stack"].as_u64().unwrap() as u16;
    let hold_variable = case["hold_variable"].as_u64().unwrap() as u32;
    let counter = case["arrival_counter"].as_u64().unwrap() as u32;
    let forward = &case["forward"];
    let start_counter = forward["start_counter"].as_i64().unwrap();
    let capacity = case["fuse_seconds"].as_f64().unwrap();
    let map = catalog
        .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
        .unwrap();
    let point = map
        .objectives
        .iter()
        .find(|row| row.kind == "point")
        .unwrap();
    let capture_position = point.capture_boxes[0][4..7].try_into().unwrap();
    let capture_ms = (point.capture_seconds.unwrap() * 1000.0).ceil() as u64;
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let cart = MAP_ENTITY_BIT | scene.payload_round().unwrap().payload_placeable.unwrap();
    let attacker = avatar(1, 1);
    scene
        .simulation_mut()
        .spawn_player_body(fixture_player_state(
            attacker,
            OWNER,
            1,
            1,
            capture_position,
            200.0,
            false,
        ))
        .unwrap();
    let start = |scene: &PreparedScene, owner, team| {
        let mut world = WorldDelivery::new(owner);
        world
            .start(
                scene,
                &PlayerAppearance {
                    entity: owner,
                    slot: i8::from(team == 0),
                    team,
                    card: &PlayerCard::default(),
                },
                FIRST_TICK,
            )
            .unwrap();
        world
    };
    let mut peer = start(&scene, OWNER, 1);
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
    let handoff = 75_000 + capture_ms + sample;
    step(&mut scene, handoff);
    let round = scene.payload_round().unwrap();
    assert!(round.unlocked_objective());
    let unlock = round.unlock.as_ref().unwrap();
    let unlock_start = (unlock.starts_at().unwrap() * 1000.0).round() as u64;
    let unlocked = ((unlock.starts_at().unwrap() + unlock.duration) * 1000.0).round() as u64;
    assert_eq!(
        unlock_start - handoff,
        clip_case["delay_ms"].as_u64().unwrap()
    );
    assert_eq!(
        unlocked - unlock_start,
        clip_case["duration_ms"].as_u64().unwrap()
    );
    let [x, y, z] = round.pose().position;
    let outside = scene
        .player_spawn_mover_at(SOLDIER_BODY, 1, [x + 100.0, y + 1.0, z], 0)
        .unwrap();
    scene
        .simulation_mut()
        .player_body_mut(attacker)
        .unwrap()
        .mover = outside;
    let deadline = if expires_during_unlock {
        unlocked - unlock_case["deadline_before_unlock_ms"].as_u64().unwrap()
    } else {
        unlocked + case["deadline_after_unlock_ms"].as_u64().unwrap()
    };
    let Some(PvpObjectiveRuntime::Hybrid(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("missing prepared Hybrid round");
    };
    round.escort.deadline = deadline as f64 / 1000.0;

    let secs = |ms| Duration::from_millis(ms).as_secs_f64();
    let retry = |world: &mut WorldDelivery, scene: &PreparedScene, entity, ms| {
        let now = Duration::from_millis(ms);
        let tick = FIRST_TICK + (now.as_secs_f64() * 64.0) as u32 + 24;
        world
            .queue_custom_mode_presentation(scene, tick, 1, now)
            .unwrap();
        let sent = send(world, entity);
        world.acknowledge(outcome(Arc::clone(&sent), false), now);
        let retry = send(world, entity);
        assert_eq!(sent.update, retry.update);
        world.acknowledge(outcome(retry, true), now);
    };
    let delay_stack = unlock_case["delay_hold_stack"].as_u64().unwrap() as u16;
    let animation_stack = unlock_case["animation_hold_stack"].as_u64().unwrap() as u16;
    step(&mut scene, unlock_start - 1);
    deliver(&mut peer, &scene, 1, secs(unlock_start - 1));
    let snapshot = &peer.objective_views[&cart].snapshot;
    assert!(snapshot.state_payload(1, delay_stack).is_some());
    assert!(snapshot.state_payload(1, animation_stack).is_none());
    let unlock_counter = ScriptValue::Integer(clip_case["start_counter"].as_i64().unwrap());
    assert_eq!(
        snapshot.state_payload(1, locked).unwrap()["counter"],
        unlock_counter
    );
    assert!(snapshot.state_payload(1, unlocking).is_none());
    assert!(!snapshot.instance_variables(1).unwrap().contains_key(&latch));
    assert_eq!(
        snapshot.entity_variables()[&hold_variable],
        ScriptValue::Bool(true)
    );
    step(&mut scene, unlock_start);
    retry(&mut peer, &scene, cart, unlock_start);
    let delta_time = ScriptValue::Integer(clip_case["unlock_delta_elapsed_ms"].as_i64().unwrap());
    let snapshot = &peer.objective_views[&cart].snapshot;
    assert!(snapshot.state_payload(1, locked).is_none());
    assert_eq!(
        snapshot.state_payload(1, unlocking).unwrap()["counter"],
        unlock_counter
    );
    assert_eq!(
        snapshot.state_payload(1, unlocking).unwrap()["time"],
        delta_time
    );
    assert!(!snapshot.instance_variables(1).unwrap().contains_key(&latch));
    assert_eq!(
        snapshot.instance_variables(1).unwrap()[&duration],
        ScriptValue::Float(clip_case["duration_ms"].as_f64().unwrap() / 1000.0)
    );
    step(&mut scene, unlocked - 1);
    if expires_during_unlock {
        retry(&mut peer, &scene, GAME_MODE_ENTITY, unlocked - 1);
    }
    deliver(&mut peer, &scene, 1, secs(unlocked - 1));
    let snapshot = &peer.objective_views[&cart].snapshot;
    assert!(snapshot.state_payload(1, hold_stack).is_none());
    assert!(snapshot.state_payload(1, delay_stack).is_none());
    assert!(snapshot.state_payload(1, animation_stack).is_some());
    assert_eq!(
        snapshot.state_payload(1, unlocking).unwrap()["time"],
        delta_time
    );
    assert_eq!(
        snapshot.entity_variables()[&hold_variable],
        ScriptValue::Bool(true)
    );
    let round = scene.payload_round().unwrap();
    assert_eq!(round.mover.distance, 0.0);
    assert_eq!(round.overtime, expires_during_unlock);
    if expires_during_unlock {
        let mut locked_late = start(&scene, OWNER + 0x200, 0);
        deliver(&mut locked_late, &scene, 0, secs(unlocked - 1));
        let snapshot = &locked_late.objective_views[&cart].snapshot;
        assert!(snapshot.state_payload(1, locked).is_none());
        let payload = snapshot.state_payload(1, unlocking).unwrap();
        assert_eq!(payload["counter"], unlock_counter);
        assert_eq!(
            payload["time"],
            ScriptValue::Integer(clip_case["late_join_elapsed_ms"].as_i64().unwrap())
        );
        for world in [&peer, &locked_late] {
            assert_overtime_fill(world, true, capacity, 1.0, 131);
            assert!(
                world
                    .payload_mode_view
                    .as_ref()
                    .unwrap()
                    .state_payload(1, 136)
                    .is_none()
            );
        }
        assert!(
            locked_late.objective_views[&cart]
                .snapshot
                .state_payload(1, animation_stack)
                .is_some()
        );
    }
    step(&mut scene, unlocked + sample);
    let first_overtime_sample = (unlocked + sample).max(deadline + sample);
    if first_overtime_sample > unlocked + sample {
        step(&mut scene, first_overtime_sample);
    }
    let round = scene.payload_round().unwrap();
    assert!(round.mover.active_auto_drive && round.mover.distance > 0.0);
    assert!(round.mover.pushers.is_empty() && round.mover.blockers.is_empty());
    assert!(round.overtime);

    let mut late = start(&scene, OWNER + 0x100, 0);
    retry(&mut peer, &scene, cart, first_overtime_sample);
    if !expires_during_unlock {
        retry(&mut peer, &scene, GAME_MODE_ENTITY, first_overtime_sample);
    }
    deliver(&mut late, &scene, 0, secs(first_overtime_sample));
    for world in [&peer, &late] {
        let snapshot = &world.objective_views[&cart].snapshot;
        assert!(snapshot.state_payload(1, locked).is_none());
        assert!(snapshot.state_payload(1, unlocking).is_none());
    }
    for world in [&peer, &late] {
        assert_overtime_fill(world, true, capacity, 1.0, 131);
        assert_cart_forward_motion(world, cart, forward, Some(start_counter));
        assert!(
            world
                .payload_mode_view
                .as_ref()
                .unwrap()
                .state_payload(1, 136)
                .is_none()
        );
        let snapshot = &world.objective_views[&cart].snapshot;
        assert!(snapshot.state_payload(1, hold_stack).is_some());
        assert!(snapshot.state_payload(1, animation_stack).is_none());
        assert_eq!(
            snapshot.entity_variables()[&hold_variable],
            ScriptValue::Bool(true)
        );
        assert_eq!(
            crate::script_expr::to_int(&snapshot.instance_variables(1).unwrap()[&counter], -1),
            case["arrivals_while_held"].as_i64().unwrap()
        );
    }

    let mut arrival = first_overtime_sample;
    while scene.payload_round().unwrap().mover.active_auto_drive {
        arrival += sample;
        assert!(
            arrival < unlocked + 30_000,
            "initial automatic segment did not end"
        );
        step(&mut scene, arrival);
    }
    let round = scene.payload_round().unwrap();
    assert_eq!(round.mover.distance, round.mover.auto_drive_end);
    assert!(round.overtime);
    for (world, team) in [(&mut peer, 1), (&mut late, 0)] {
        deliver(world, &scene, team, secs(arrival));
        assert_cart_forward_motion(world, cart, forward, None);
        assert_hud(world, true, capacity, 1.0, 131, 136);
        let snapshot = &world.objective_views[&cart].snapshot;
        assert!(snapshot.state_payload(1, hold_stack).is_none());
        assert_eq!(
            snapshot.entity_variables()[&hold_variable],
            ScriptValue::Bool(false)
        );
    }
    let burning = arrival + 1000 + sample;
    step(&mut scene, burning);
    deliver(&mut peer, &scene, 1, secs(burning));
    let remaining = capacity - secs(burning - arrival);
    assert_hud(&peer, true, remaining, remaining / capacity, 131, 136);
    let expired = arrival + (capacity * 1000.0).ceil() as u64 + sample;
    step(&mut scene, expired);
    let round = scene.payload_round().unwrap();
    assert_eq!(round.phase, MatchPhase::Complete);
    assert_eq!(round.winner, Some(FIRST_DEFENDING_TEAM));
    deliver(&mut peer, &scene, 1, secs(expired));
    assert_hud(&peer, false, 0.0, 0.0, 131, 136);
}
