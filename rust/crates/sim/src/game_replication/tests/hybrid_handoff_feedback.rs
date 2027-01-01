use super::{
    payload::{flush, send},
    *,
};
use crate::{
    pvp_mode::{PvpObjectiveRuntime, START_IMMEDIATELY, hud_clock_seconds, presentation},
    room_primitives::ActorSample,
    script_snapshot_wire::SnapshotEncoder,
    script_wire::Value as ScriptValue,
};

fn tick_at(now: Duration) -> u32 {
    FIRST_TICK + (now.as_millis() / u128::from(FRAME_MS)) as u32
}

fn step(scene: &mut PreparedScene, now: Duration, actors: &[ActorSample]) {
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let Some(PvpObjectiveRuntime::Hybrid(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("missing prepared Hybrid round");
    };
    round.advance(now.as_secs_f64(), actors);
    scene
        .simulation_mut()
        .sync_timed_objective(tick_at(now), now)
        .unwrap();
    scene.advance_custom_mode(now, [1, 1]).unwrap();
}

fn enqueue(world: &mut WorldDelivery, scene: &PreparedScene, team: u8, now: Duration) {
    world.present(scene, tick_at(now)).unwrap();
    world
        .queue_custom_mode_presentation(scene, tick_at(now), team, now)
        .unwrap();
}

fn settle(world: &mut WorldDelivery, scene: &PreparedScene, team: u8, now: Duration) {
    for _ in 0..16 {
        enqueue(world, scene, team, now);
        flush(world);
    }
}

fn join(scene: &PreparedScene, team: u8, now: Duration) -> WorldDelivery {
    let mut world = WorldDelivery::new(OWNER);
    world
        .start(
            scene,
            &PlayerAppearance {
                entity: OWNER,
                slot: 0,
                team,
                card: &PlayerCard::default(),
            },
            tick_at(now),
        )
        .unwrap();
    flush(&mut world);
    settle(&mut world, scene, team, now);
    world
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Hybrid map, mode and collision assets"]
fn prepared_hybrid_handoff_delivers_authored_feedback_after_the_wait() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/hybrid-handoff-feedback-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let expected = &fixture["expected"];
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(
            guid(&input["map"]),
            guid(&input["mode"]),
            "Hybrid",
            false,
            &[6, 6],
        )
        .unwrap();
    let point = map
        .objectives
        .iter()
        .find(|row| row.kind == "point")
        .unwrap();
    let attacking_team = expected["attacking_team"].as_u64().unwrap() as u8;
    let attack_variable = expected["attacking_team_variable"].as_u64().unwrap() as u32;
    let actor = ActorSample::living(
        OWNER + 1,
        attacking_team,
        point.capture_boxes[0][4..7].try_into().unwrap(),
    );
    let captured = Duration::from_secs(76 + point.capture_seconds.unwrap().ceil() as u64);
    let wait = expected["wait_ms"].as_u64().unwrap();
    let first_due_sample = captured + Duration::from_millis(wait.div_ceil(FRAME_MS) * FRAME_MS);
    let previous_sample = first_due_sample - Duration::from_millis(FRAME_MS);

    for end_battle in [false, true] {
        let mut scene = assets
            .prepare_custom(map.clone(), 0, START_IMMEDIATELY)
            .unwrap();
        for seconds in [0, 30, 75] {
            step(&mut scene, Duration::from_secs(seconds), &[]);
        }
        let capture_started = Duration::from_secs(76);
        step(&mut scene, capture_started, &[actor]);
        let mut observers: Vec<_> = input["observer_teams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|team| {
                let team = team.as_u64().unwrap() as u8;
                (team, join(&scene, team, capture_started))
            })
            .collect();
        step(&mut scene, captured, &[actor]);
        assert!(scene.payload_round().unwrap().unlocked_objective());

        let (graphs, _) = scene.payload_presentation().unwrap();
        let mode = graphs
            .mode_scripts(scene.map().mode_guid)
            .unwrap()
            .graph
            .unwrap();
        let graph = graphs.graph(mode).unwrap();
        let positions: Vec<_> = expected["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let action = graph
                    .remote_node(row["remote_slot"].as_u64().unwrap() as usize)
                    .unwrap();
                assert_eq!(
                    action.literal_game_message_id(),
                    Some(guid(&row["message"]))
                );
                action.pos
            })
            .collect();
        let assert_silent = |scene: &PreparedScene| {
            let objectives = scene.simulation().timed_objectives().unwrap();
            assert!(
                objectives
                    .frame_actions
                    .iter()
                    .all(|action| { !positions.contains(&action.callout.position) })
            );
        };
        assert_silent(&scene);
        for (team, world) in &mut observers {
            settle(world, &scene, *team, captured);
            assert_eq!(world.payload_audio.unwrap().stage, 1);
            let legacy_graph = expected["retired_effect_graph"].as_u64().unwrap() as u32;
            assert!(
                !world
                    .payload_mode_view
                    .as_ref()
                    .unwrap()
                    .has_graph(legacy_graph)
            );
            let stimuli = expected["retired_server_stimuli"].as_array().unwrap();
            assert!(!world.take_payload_cues().iter().any(|cue| {
                stimuli
                    .iter()
                    .any(|stimulus| stimulus.as_u64() == Some(u64::from(cue.stimulus)))
            }));
        }

        if end_battle {
            let ends =
                captured + Duration::from_millis(input["leave_battle_after_ms"].as_u64().unwrap());
            let Some(PvpObjectiveRuntime::Hybrid(round)) =
                scene.simulation_mut().pvp_objective_mut()
            else {
                panic!("missing Hybrid round after capture");
            };
            round.escort.deadline = ends.as_secs_f64();
            step(&mut scene, ends, &[]);
            assert_eq!(
                scene.payload_round().unwrap().phase,
                crate::pvp_mode::MatchPhase::Complete
            );
        }
        step(&mut scene, previous_sample, &[]);
        assert_silent(&scene);
        step(&mut scene, first_due_sample, &[]);
        if end_battle {
            assert_silent(&scene);
            continue;
        }

        let round = scene.payload_round().unwrap();
        let objectives = scene.simulation().timed_objectives().unwrap();
        let actions: Vec<_> = objectives
            .frame_actions
            .iter()
            .filter(|action| positions.contains(&action.callout.position))
            .collect();
        assert_eq!(
            actions
                .iter()
                .map(|action| action.callout.position)
                .collect::<Vec<_>>(),
            positions,
        );
        for action in &actions {
            assert_eq!(action.callout.instance, 1);
            assert_eq!(
                action.values[&(0, attack_variable)],
                ScriptValue::Integer(i64::from(attacking_team))
            );
        }

        let (graphs, codecs) = scene.payload_presentation().unwrap();
        let encoder = SnapshotEncoder::new(graphs, codecs);
        for (team, mut world) in observers {
            for action in &actions {
                let base = world.payload_mode_view.clone().unwrap();
                enqueue(&mut world, &scene, team, first_due_sample);
                let last = world.mode.latest_data();
                let first = world.mode.delivered() + 1;
                let now = first_due_sample.as_secs_f64();
                let mut expected = presentation::mode(
                    graphs,
                    scene.map(),
                    round,
                    round.phase,
                    presentation::ObjectiveClock {
                        now,
                        remaining: hud_clock_seconds(round.deadline - now),
                    },
                    team,
                    objectives,
                )
                .unwrap();
                let frame = encoder
                    .mounted_vm_delta(&base, &mut expected, last, &[])
                    .unwrap()
                    .unwrap();
                assert_eq!(expected.acknowledged_callout(), action.callout.serial);
                assert_eq!(
                    world
                        .payload_mode_view
                        .as_ref()
                        .unwrap()
                        .acknowledged_callout(),
                    action.callout.serial
                );
                let chunk = crate::script_wire::chunk(&frame, first, last - first).unwrap();
                let sent = send(&mut world, GAME_MODE_ENTITY);
                assert_eq!(sent.update.chunk.as_ref(), Some(&chunk));
                world.acknowledge(outcome(Arc::clone(&sent), false), first_due_sample);
                enqueue(&mut world, &scene, team, first_due_sample);
                let retry = send(&mut world, GAME_MODE_ENTITY);
                assert!(Arc::ptr_eq(&sent, &retry));
                world.acknowledge(outcome(retry, true), first_due_sample);
                assert_eq!(world.mode.delivered(), last);
            }
        }

        let late = join(&scene, 0, first_due_sample);
        let snapshot = late.payload_mode_view.unwrap();
        assert!(snapshot.callouts.is_empty());
        assert_eq!(
            snapshot.acknowledged_callout(),
            actions.last().unwrap().callout.serial
        );
    }
}
