use super::*;
use crate::world::player_entity;

fn sample(scene: &mut PreparedScene, tick: &mut u32, at: f64) -> Option<u8> {
    let now = Duration::from_secs_f64(at);
    *tick = (*tick + 1).max(FIRST_TICK + (at * 64.0) as u32);
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, *tick, now).unwrap();
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    scene.simulation_mut().take_match_winner()
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 Control map and mode graph"]
fn prepared_control_rotates_authored_stages_until_the_deciding_round() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/control-five-rounds-v1.json"
    ))
    .unwrap();
    let publication: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/control-round-v1.json"
    ))
    .unwrap();
    let hud = &publication["expected"];
    let mut numbers = hud["round_number_publication"].clone();
    let clock = &hud["intermission_clock"];
    let wait = Duration::from_nanos(clock["number_wall_ns"].as_u64().unwrap()).as_secs_f64();
    let state = hud["current_point"]["stack_state"].as_u64().unwrap() as u16;
    let input = &contract["input"];
    let expected = &contract["expected"];
    let winner = expected["winner"].as_u64().unwrap() as u8;
    let occupants: [u8; 5] = serde_json::from_value(input["occupants"].clone()).unwrap();
    let wins: [[u32; 2]; 5] = serde_json::from_value(expected["wins"].clone()).unwrap();
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let guid = orpheus_core::parse_guid(input["map"].as_str().unwrap()).unwrap();
    let mut map = catalog
        .game_map(guid, MODE_CONTROL, "Control", false, &[6, 6])
        .unwrap();
    let names = registered_stage_names(&map);
    let centers: Vec<[f64; 3]> = map
        .objectives
        .iter()
        .map(|point| point.capture_boxes[0][4..7].try_into().unwrap())
        .collect();
    assert_eq!(centers.len(), expected["stages"].as_u64().unwrap() as usize);
    let rules = &mut map
        .capture_course
        .as_mut()
        .unwrap()
        .control
        .as_mut()
        .unwrap()
        .rules;
    rules.points_to_win = Some(input["points_to_win"].as_u64().unwrap() as u32);
    rules.capture_scale_bits = Some((input["capture_scale"].as_f64().unwrap() as f32).to_bits());
    rules.score_scale_bits = Some((input["score_scale"].as_f64().unwrap() as f32).to_bits());
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let card = PlayerCard::default();
    let mut viewer = WorldDelivery::new(player_entity(0));
    let mut tick = FIRST_TICK;
    viewer
        .start(
            &scene,
            &PlayerAppearance {
                entity: player_entity(0),
                slot: 0,
                team: 0,
                card: &card,
            },
            tick,
        )
        .unwrap();
    flush(&mut viewer);
    assert_eq!(sample(&mut scene, &mut tick, 0.0), None);
    deliver(&mut viewer, &scene, 0, 0.0);
    let mut setup = 30.0;
    let mut stages = Vec::new();
    let mut prior = [0_u32; 2];
    let bodies = [0, 1].map(|slot| BodyId {
        entity: player_entity(slot) | 1,
        generation: 1,
    });

    // Compatibility supplies the stage and scores. Read the resulting mounted
    // publications independently of the ECS capture-zone roster.
    for (index, team) in occupants.into_iter().enumerate() {
        numbers["current"] = expected["round_numbers"][index].clone();
        assert_eq!(sample(&mut scene, &mut tick, setup), None);
        let round = scene.control_round().unwrap();
        assert_eq!(round.phase, MatchPhase::Setup);
        assert_eq!(round.round_index, index);
        assert_eq!(round.round_wins, prior);
        assert_eq!(round.scores, [0.0; 2]);
        assert_eq!(round.owner, -1);
        assert_eq!(round.progress, 0.0);
        assert_eq!(round.round_winner, None);
        assert_eq!(round.winner, None);
        assert!(round.occupancy.team0.is_empty() && round.occupancy.team1.is_empty());
        let stage = round.stage();
        let other = (stage + 1) % centers.len();
        assert!(!round.stages[stage].point.zone.contains(centers[other]));
        assert!(round.stages[other].point.zone.contains(centers[other]));
        stages.push(stage);
        deliver(&mut viewer, &scene, 0, setup);
        assert_phase_hud(&viewer, &hud["phase_hud"], "setup");
        assert_current_point(&viewer, &scene, state);
        assert_spawn_candidates(&viewer, &scene);
        assert_round_number(&viewer, &numbers, "current");
        assert_score_hud(
            &viewer,
            &hud["score_hud"],
            &serde_json::json!(prior),
            &hud["score_hud"]["fresh_round_percent"],
        );

        for (slot, body) in bodies.into_iter().enumerate() {
            if index == 0 {
                scene
                    .simulation_mut()
                    .spawn_player_body(fixture_player_state(
                        body,
                        player_entity(slot),
                        slot as u8,
                        slot as u8,
                        centers[other],
                        200.0,
                        false,
                    ))
                    .unwrap();
            }
            let player = scene.simulation_mut().player_body_mut(body).unwrap();
            assert!(player.alive());
            player.mover = mover_at(centers[other]);
        }
        let unlock = setup + expected["unlock_after_setup"].as_f64().unwrap();
        assert_eq!(sample(&mut scene, &mut tick, unlock), None);
        assert_eq!(scene.control_round().unwrap().phase, MatchPhase::Unlock);
        deliver(&mut viewer, &scene, 0, unlock);
        assert_phase_hud(&viewer, &hud["phase_hud"], "unlock");
        let active = setup + expected["active_after_setup"].as_f64().unwrap();
        assert_eq!(sample(&mut scene, &mut tick, active), None);
        let round = scene.control_round().unwrap();
        assert_eq!(round.phase, MatchPhase::Active);
        assert!(round.occupancy.team0.is_empty() && round.occupancy.team1.is_empty());
        deliver(&mut viewer, &scene, 0, active);
        assert_stage_hud(&viewer, &hud["stage_hud"], &names, stage, "battle");
        assert_phase_hud(&viewer, &hud["phase_hud"], "battle");
        let inside = bodies[usize::from(team)];
        scene
            .simulation_mut()
            .player_body_mut(inside)
            .unwrap()
            .mover = mover_at(centers[stage]);
        let captured = active + input["seconds_to_capture_sample"].as_f64().unwrap();
        assert_eq!(sample(&mut scene, &mut tick, captured), None);
        let round = scene.control_round().unwrap();
        assert_eq!(round.owner, team as i8);
        assert!(!round.contested);
        for (slot, list) in [&round.occupancy.team0, &round.occupancy.team1]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                list.as_slice(),
                (slot == usize::from(team))
                    .then_some(inside.entity)
                    .as_slice()
            );
        }
        deliver(&mut viewer, &scene, 0, captured);
        assert_current_point(&viewer, &scene, state);
        let end = active + input["seconds_to_result_sample"].as_f64().unwrap();
        let last = index + 1 == occupants.len();
        assert_eq!(sample(&mut scene, &mut tick, end), last.then_some(winner));
        let round = scene.control_round().unwrap();
        assert_eq!(
            round.phase,
            if last {
                MatchPhase::Complete
            } else {
                MatchPhase::RoundEnd
            }
        );
        let slow = expected["slow_state"].as_u64().unwrap() as u16;
        let scale = expected["slow_scale"].as_f64().unwrap();
        assert_eq!(round.movement_scale(), if last { 1.0 } else { scale });
        let root = &scene
            .simulation()
            .control_mode_snapshot()
            .unwrap()
            .instances[&1];
        assert_eq!(
            root.states.get(&slow).is_some_and(|row| row.active
                && matches!(
                    row.kind,
                    crate::script_init::StateKind::CinematicTimeScale { .. }
                )),
            !last
        );
        assert_eq!(round.round_winner, Some(team));
        assert_eq!(round.winner, last.then_some(winner));
        assert_eq!(round.round_wins, wins[index]);
        assert!(round.occupancy.team0.is_empty() && round.occupancy.team1.is_empty());
        prior = wins[index];
        deliver(&mut viewer, &scene, 0, end);
        let phase = if last { "final" } else { "intermission" };
        assert_phase_hud_for_winner(&viewer, &hud["phase_hud"], phase, winner);
        assert_round_number(&viewer, &numbers, "current");
        let mut percent = [0, 0];
        percent[usize::from(team)] = 100;
        assert_score_hud(
            &viewer,
            &hud["score_hud"],
            &serde_json::json!(prior),
            &serde_json::json!(percent),
        );
        if last {
            assert_eq!(scene.simulation_mut().take_match_winner(), None);
            let after = end + expected["setup_after"].as_f64().unwrap();
            assert_eq!(sample(&mut scene, &mut tick, after), None);
            let round = scene.control_round().unwrap();
            assert_eq!(round.phase, MatchPhase::Complete);
            assert_eq!(round.winner, Some(winner));
            assert_eq!(round.round_index, index);
            assert_eq!(round.movement_scale(), 1.0);
            deliver(&mut viewer, &scene, 0, after);
            assert_round_number(&viewer, &numbers, "current");
        } else {
            let summary = (Duration::from_secs_f64(end)
                + Duration::from_secs_f64(expected["summary_after"].as_f64().unwrap()))
            .as_secs_f64();
            let vm = scene.simulation().control_mode_snapshot().unwrap();
            for key in ["slow", "number", "setup"] {
                let state = clock[format!("{key}_wait")].as_u64().unwrap() as u16;
                assert!(vm.instances[&1].states[&state].active);
                let due = vm.now_ms + clock[format!("{key}_script_ms")].as_u64().unwrap();
                assert!(
                    vm.pending_timers[&1]
                        .iter()
                        .any(|row| row.raw_state == state && row.due_ms == due)
                );
            }
            assert_eq!(sample(&mut scene, &mut tick, summary - 0.002), None);
            assert_eq!(scene.control_round().unwrap().movement_scale(), scale);
            assert_eq!(sample(&mut scene, &mut tick, summary), None);
            let round = scene.control_round().unwrap();
            assert_eq!(round.phase, MatchPhase::Complete);
            assert_eq!(round.winner, None);
            assert_eq!(round.movement_scale(), 1.0);
            let root = &scene
                .simulation()
                .control_mode_snapshot()
                .unwrap()
                .instances[&1];
            assert!(!root.states.get(&slow).is_some_and(|row| row.active));
            deliver(&mut viewer, &scene, 0, summary);
            assert_round_number(&viewer, &numbers, "current");
            assert_eq!(sample(&mut scene, &mut tick, end + wait), None);
            assert_eq!(scene.control_round().unwrap().round_index, index);
            deliver(&mut viewer, &scene, 0, end + wait);
            numbers["next"] = expected["round_numbers"][index + 1].clone();
            assert_round_number(&viewer, &numbers, "next");
            assert_current_point(&viewer, &scene, state);
            setup = (Duration::from_secs_f64(end)
                + Duration::from_secs_f64(expected["setup_after"].as_f64().unwrap()))
            .as_secs_f64();
            assert_eq!(scene.control_round().unwrap().deadline, setup);
        }
    }
    assert!(stages.windows(2).all(|pair| pair[0] != pair[1]));
    stages[..centers.len()].sort_unstable();
    assert_eq!(
        stages[..centers.len()],
        (0..centers.len()).collect::<Vec<_>>()
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 Control map and mode graph"]
fn prepared_control_clock_crosses_summary_and_setup_in_one_sample() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/control-round-v1.json"
    ))
    .unwrap();
    let expected = &contract["expected"];
    let clock = &expected["intermission_clock"];
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(
            0x0800_0000_0000_04b7,
            MODE_CONTROL,
            "Control",
            false,
            &[6, 6],
        )
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    for at in [0.0, 30.0, 60.0, 90.0] {
        advance(&mut scene, at, &[]);
    }
    let ended = Duration::from_secs(91);
    let Some(PvpObjectiveRuntime::Control(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("missing Control round")
    };
    round.finish_round(0, ended.as_secs_f64());
    scene.simulation_mut().sync_control_hud(ended).unwrap();
    let start = scene.simulation().control_mode_snapshot().unwrap().now_ms;
    for ms in 1..=8 {
        advance(
            &mut scene,
            (ended + Duration::from_millis(ms)).as_secs_f64(),
            &[],
        );
    }
    let scale = expected["round_end_scale"].as_f64().unwrap();
    assert_eq!(scene.control_round().unwrap().movement_scale(), scale);
    assert_eq!(
        scene.simulation().control_mode_snapshot().unwrap().now_ms,
        start + (8.0 * scale) as u64
    );
    let setup = ended + Duration::from_nanos(clock["setup_wall_ns"].as_u64().unwrap());
    let at = (setup + Duration::from_millis(100)).as_secs_f64();
    // Sampling twice must neither re-arm the waits nor publish a second number.
    for _ in 0..2 {
        advance(&mut scene, at, &[]);
        let round = scene.control_round().unwrap();
        assert_eq!(round.phase, MatchPhase::Setup);
        assert_eq!(round.round_index, 1);
        assert_eq!(round.movement_scale(), 1.0);
        let vm = scene.simulation().control_mode_snapshot().unwrap();
        assert_eq!(
            vm.now_ms,
            start + clock["setup_script_ms"].as_u64().unwrap() + 100
        );
        for key in ["slow_wait", "number_wait", "setup_wait"] {
            let raw = clock[key].as_u64().unwrap() as u16;
            assert!(
                !vm.instances[&1]
                    .states
                    .get(&raw)
                    .is_some_and(|row| row.active)
            );
        }
        let number = expected["round_number_publication"]["variable"]
            .as_u64()
            .unwrap() as u32;
        assert_eq!(
            crate::script_expr::to_float(&vm.resolved_bindings[&(0, number)]),
            1.0
        );
    }
}
