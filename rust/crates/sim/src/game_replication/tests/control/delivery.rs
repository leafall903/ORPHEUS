use super::*;
use serde_json::Value as Json;

fn first_frame(record: &Record) -> u32 {
    BitReader::new(record.update.chunk.as_ref().unwrap().as_bytes())
        .w_u32()
        .unwrap()
}

fn assert_round_context(world: &WorldDelivery, fixture: &Json, sample: &Json, progress: &Value) {
    let mode = world.payload_mode_view.as_ref().unwrap();
    let id = fixture["context_variable"].as_u64().unwrap() as u32;
    let time = &sample["time"];
    let Value::Map(context) = &mode.entity_variables()[&id] else {
        panic!("missing Control round HUD at {time}");
    };
    let capturing = sample["capturing"].as_bool().unwrap();
    let contested = sample["contested"].as_bool().unwrap();
    for (member, expected) in [
        (0x5af0, Value::Integer(sample["owner"].as_i64().unwrap())),
        (0x5a8f, Value::Integer(sample["capturer"].as_i64().unwrap())),
        (0x06da, Value::Bool(capturing || contested)),
        (0x59c0, progress.clone()),
        (0x2690, Value::Bool(contested)),
    ] {
        let actual = context
            .iter()
            .find_map(|(key, value)| (*key == Value::Integer(member)).then_some(value));
        assert_eq!(actual, Some(&expected), "{time} HUD member {member:#x}");
    }
}

fn assert_point_presentation(
    world: &WorldDelivery,
    scene: &PreparedScene,
    fixture: &Json,
    sample: &Json,
) {
    let time = &sample["time"];
    let owner = Value::Integer(sample["owner"].as_i64().unwrap());
    let capturer = Value::Integer(sample["capturer"].as_i64().unwrap());
    let capturing = sample["capturing"].as_bool().unwrap();
    let contested = sample["contested"].as_bool().unwrap();
    let round = scene.control_round().unwrap();
    let stage = round.stage();
    let point = MAP_ENTITY_BIT | round.stages[stage].point.placeable;
    let view = &world.objective_views[&point];
    assert!(view.stream.delivered() > 0);
    let presence = view.capture_state.unwrap();
    assert!(presence.active && presence.waypoint);
    let vars = view.snapshot.entity_variables();
    assert_eq!(vars[&0x63], owner, "{time} point owner");
    assert_eq!(vars[&0x62], capturer, "{time} capturing team");
    assert_eq!(vars[&0x2694], Value::Bool(capturing), "{time}");
    assert_eq!(vars[&0x2690], Value::Bool(contested), "{time}");
    assert_eq!(
        view.snapshot.instance_variables(1).unwrap()[&0x27ac],
        Value::Bool(false),
        "{time} point unlocked"
    );
    let progress = crate::script_expr::to_float(&vars[&0x268a]);
    if sample["partial_progress"].as_bool() == Some(true) {
        assert!(progress > 0.0 && progress < 1.0, "{time}: {progress}");
    } else {
        assert_eq!(progress, 0.0, "{time}");
    }

    assert_round_context(world, fixture, sample, &vars[&0x268a]);

    let outlines = &scene.map().objectives[stage].outlines;
    assert!(!outlines.is_empty());
    for &outline in outlines {
        let entity = MAP_ENTITY_BIT | outline;
        assert!(world.identity_ready(entity));
        let view = &world.objective_views[&entity];
        assert!(view.stream.delivered() > 0);
        let vars = view.snapshot.instance_variables(1).unwrap();
        let owner_var = fixture["outline"]["owner"].as_u64().unwrap() as u32;
        let locked_var = fixture["outline"]["locked"].as_u64().unwrap() as u32;
        assert_eq!(vars[&owner_var], owner, "{time} outline {entity:#x}");
        assert_eq!(
            vars[&locked_var],
            Value::Bool(false),
            "{time} outline {entity:#x}"
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 Control map and mode graph"]
fn prepared_control_recapture_retries_point_and_mode_and_bootstraps_opponent() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let timeline: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/control-round-v1.json"
    ))
    .unwrap();
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/control-recapture-delivery-v1.json"
    ))
    .unwrap();
    let recapture = &timeline["vm_recapture"];
    let expected = &timeline["expected"];
    let delivery = &contract["expected"];
    let map_guid = orpheus_core::parse_guid(contract["map"].as_str().unwrap()).unwrap();
    let stage = contract["stage"].as_u64().unwrap() as usize;
    let mut map = catalog
        .game_map(map_guid, MODE_CONTROL, "Control", false, &[6, 6])
        .unwrap();
    let rules = &mut map
        .capture_course
        .as_mut()
        .unwrap()
        .control
        .as_mut()
        .unwrap()
        .rules;
    rules.fixed_stage = Some(stage);
    rules.capture_scale_bits =
        Some((recapture["capture_scale"].as_f64().unwrap() as f32).to_bits());
    rules.score_scale_bits = Some((recapture["score_scale"].as_f64().unwrap() as f32).to_bits());
    let position = map.objectives[stage].capture_boxes[0][4..7]
        .try_into()
        .unwrap();
    let point = MAP_ENTITY_BIT | map.objectives[stage].placeable.unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let card = PlayerCard::default();
    let existing_team = contract["viewers"]["existing_team"].as_u64().unwrap() as u8;
    let late_team = contract["viewers"]["late_team"].as_u64().unwrap() as u8;
    assert_ne!(existing_team, late_team);
    let start = |scene: &PreparedScene, slot, team, tick| {
        let owner = crate::world::player_entity(slot);
        let mut world = WorldDelivery::new(owner);
        world
            .start(
                scene,
                &PlayerAppearance {
                    entity: owner,
                    team,
                    slot: i8::try_from(slot).unwrap(),
                    card: &card,
                },
                tick,
            )
            .unwrap();
        world
    };
    let mut viewer = start(&scene, 0, existing_team, FIRST_TICK);
    flush(&mut viewer);
    for time in recapture["opening_samples"].as_array().unwrap() {
        let seconds = time.as_f64().unwrap();
        advance(&mut scene, seconds, &[]);
        deliver(&mut viewer, &scene, existing_team, seconds);
    }
    assert_eq!(scene.control_round().unwrap().phase, MatchPhase::Active);
    assert_eq!(scene.control_round().unwrap().stage(), stage);

    let checkpoints = delivery["checkpoints"].as_array().unwrap();
    let mut checked = 0;
    for step in recapture["steps"].as_array().unwrap() {
        let seconds = step["time"].as_f64().unwrap();
        let actors: Vec<_> = step["teams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| {
                let team = value.as_u64().unwrap() as u8;
                ActorSample::living(0x100 + u32::from(team), team, position)
            })
            .collect();
        advance(&mut scene, seconds, &actors);
        let Some(sample) = checkpoints.iter().find(|row| row["time"] == step["time"]) else {
            deliver(&mut viewer, &scene, existing_team, seconds);
            continue;
        };
        let owner = sample["owner"].as_i64().unwrap();
        let now = Duration::from_secs_f64(seconds);
        let tick = FIRST_TICK + (seconds * 64.0) as u32;
        if sample["retry_point"].as_bool() == Some(true) {
            let baseline = viewer.objective_views[&point].stream.delivered();
            viewer
                .queue_custom_mode_presentation(&scene, tick, existing_team, now)
                .unwrap();
            assert!(
                !viewer.mode.data_in_flight(),
                "mode changed before point acknowledgment"
            );
            let delta = send(&mut viewer, point);
            assert_eq!(first_frame(&delta), baseline + 1);
            viewer.acknowledge(outcome(Arc::clone(&delta), false), now);
            assert_eq!(viewer.objective_views[&point].stream.delivered(), baseline);
            viewer
                .queue_custom_mode_presentation(&scene, tick, existing_team, now)
                .unwrap();
            assert!(
                !viewer.mode.data_in_flight(),
                "mode changed after lost point acknowledgment"
            );
            let retry = send(&mut viewer, point);
            assert!(Arc::ptr_eq(&delta, &retry));
            assert_eq!(delta.update.chunk, retry.update.chunk);
            viewer.acknowledge(outcome(retry, true), now);
            assert!(viewer.objective_views[&point].stream.delivered() > baseline);
        }
        if sample["retry_mode"].as_bool() == Some(true) {
            let baseline = viewer.mode.delivered();
            viewer
                .queue_custom_mode_presentation(&scene, tick, existing_team, now)
                .unwrap();
            let delta = send(&mut viewer, GAME_MODE_ENTITY);
            assert!(baseline > 0);
            assert_eq!(first_frame(&delta), baseline + 1);
            viewer.acknowledge(outcome(Arc::clone(&delta), false), now);
            assert_eq!(viewer.mode.delivered(), baseline);
            let retry = send(&mut viewer, GAME_MODE_ENTITY);
            assert!(Arc::ptr_eq(&delta, &retry));
            assert_eq!(delta.update.chunk, retry.update.chunk);
            viewer.acknowledge(outcome(retry, true), now);
            assert!(viewer.mode.delivered() > baseline);
        }
        deliver(&mut viewer, &scene, existing_team, seconds);
        assert_owner(&viewer, &expected["owner_publication"], owner);
        assert_point_presentation(&viewer, &scene, delivery, sample);
        let round = scene.control_round().unwrap();
        let percentages = serde_json::json!(round.scores);
        let score = &expected["score_hud"];
        assert_score_hud(&viewer, score, &score["initial_wins"], &percentages);

        if sample["late_join"].as_bool() == Some(true) {
            let mut late = start(&scene, 1, late_team, tick);
            let mut full = None;
            for offset in 0..20 {
                late.present(&scene, tick + offset).unwrap();
                late.queue_custom_mode_presentation(&scene, tick + offset, late_team, now)
                    .unwrap();
                if late.mode.data_in_flight() {
                    full = Some(send(&mut late, GAME_MODE_ENTITY));
                    break;
                }
                flush(&mut late);
            }
            let full = full.expect("late connection Control baseline");
            assert_eq!(late.mode.delivered(), 0);
            assert_eq!(
                u64::from(first_frame(&full)),
                delivery["late_first_frame"].as_u64().unwrap()
            );
            late.acknowledge(outcome(full, true), now);
            assert!(late.mode.delivered() > 0);
            assert_owner(&late, &expected["owner_publication"], owner);
            assert_round_context(&late, delivery, sample, &Value::Float(round.progress));
            assert_round_number(&late, &expected["round_number_publication"], "initial");
            assert_phase_hud(&late, &expected["phase_hud"], "battle");
            assert_current_point(
                &late,
                &scene,
                expected["current_point"]["stack_state"].as_u64().unwrap() as u16,
            );
            assert_score_hud(&late, score, &score["initial_wins"], &percentages);
            deliver(&mut late, &scene, late_team, seconds);
            assert_point_presentation(&late, &scene, delivery, sample);
            let existing_mode = viewer.payload_mode_view.as_ref().unwrap();
            let late_mode = late.payload_mode_view.as_ref().unwrap();
            assert_eq!(
                existing_mode.acknowledged_callout(),
                late_mode.acknowledged_callout()
            );
        }
        checked += 1;
    }
    assert_eq!(checked, checkpoints.len());
}
