mod delivery;
mod five_rounds;
mod recapture;
mod respawn;
mod stage_rules;

use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_content::MapCatalog,
    pvp_mode::{MODE_CONTROL, PvpObjectiveRuntime, START_IMMEDIATELY, presentation},
    room_primitives::{ActorSample, BarrierKind, MAP_ENTITY_BIT},
    script_wire::Value,
    world::GAME_MODE_ENTITY,
};

fn advance(scene: &mut PreparedScene, seconds: f64, actors: &[ActorSample]) {
    let now = Duration::from_secs_f64(seconds);
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let Some(PvpObjectiveRuntime::Control(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("control runtime not prepared");
    };
    round.advance(seconds, actors);
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    scene.simulation_mut().sync_control_hud(now).unwrap();
}

fn deliver(world: &mut WorldDelivery, scene: &PreparedScene, team: u8, seconds: f64) {
    for offset in 0..20 {
        let tick = FIRST_TICK + offset + (seconds * 64.0) as u32;
        world.present(scene, tick).unwrap();
        world
            .queue_custom_mode_presentation(scene, tick, team, Duration::from_secs_f64(seconds))
            .unwrap();
        flush(world);
    }
}

pub(super) fn assert_progress(world: &WorldDelivery, progress: f64, goal: i64) {
    let mode = world.payload_mode_view.as_ref().unwrap();
    assert_eq!(
        mode.instance_variables(1).unwrap()[&0x349c],
        Value::Float(f64::from(progress as f32)),
    );
    assert_eq!(mode.entity_variables()[&0x34f3], Value::Integer(goal));
    assert_eq!(
        mode.state_payload(1, 134).unwrap()["top"],
        Value::Bool(true),
    );
}

fn assert_current_point(world: &WorldDelivery, scene: &PreparedScene, state: u16) -> Value {
    let round = scene.control_round().unwrap();
    let points: Vec<_> = round
        .stages
        .iter()
        .map(|stage| Value::Entity(MAP_ENTITY_BIT | stage.point.placeable))
        .collect();
    let point = points[round.stage()].clone();
    let mode = world.payload_mode_view.as_ref().unwrap();
    let instance = mode.instance_variables(1).unwrap();
    assert_eq!(mode.entity_variables()[&0x26ad], point);
    assert!(!instance.contains_key(&0x26ad));
    assert_eq!(instance[&0x27a2], Value::Integer(round.stage() as i64));
    assert_eq!(instance[&0x27b4], Value::Array(points));
    assert_eq!(
        mode.state_payload(1, state).unwrap()["top"],
        Value::Bool(true)
    );
    point
}

fn assert_stage_hud(
    world: &WorldDelivery,
    contract: &serde_json::Value,
    names: &[Value],
    stage: usize,
    phase: &str,
) {
    let id = |key| contract[key].as_u64().unwrap() as u32;
    let label = Value::Asset(
        orpheus_core::parse_guid(contract["labels"][stage].as_str().unwrap()).unwrap(),
    );
    let mode = world.payload_mode_view.as_ref().unwrap();
    let entity = mode.entity_variables();
    let instance = mode.instance_variables(1).unwrap();
    assert_eq!(entity[&id("name_variable")], names[stage], "{phase}");
    assert!(!instance.contains_key(&id("name_variable")));
    assert_eq!(
        instance[&id("registered_names")],
        Value::Array(names.to_vec())
    );
    assert_eq!(
        mode.state_payload(1, id("name_publisher_state") as u16)
            .unwrap()["top"],
        Value::Bool(true)
    );
    assert!(
        !mode
            .instance_states(1)
            .unwrap()
            .contains(&(id("client_context_state") as u16))
    );
    let Value::Map(context) = &entity[&id("context_variable")] else {
        panic!("missing Control round HUD context");
    };
    let member = |key| {
        context
            .iter()
            .find(|(member, _)| *member == Value::Integer(i64::from(id(key))))
            .map(|(_, value)| value)
    };
    assert_eq!(member("label_member"), Some(&label));
    assert_eq!(
        member("lock_member"),
        Some(&Value::Bool(contract["locks"][phase].as_bool().unwrap())),
        "{phase}",
    );
}

fn registered_stage_names(map: &crate::game_content::GameMap) -> Vec<Value> {
    map.objectives
        .iter()
        .map(|goal| {
            Value::Asset(orpheus_core::parse_guid(goal.submap_name.as_deref().unwrap()).unwrap())
        })
        .collect()
}

fn assert_round_number(world: &WorldDelivery, contract: &serde_json::Value, expected: &str) {
    let variable = contract["variable"].as_u64().unwrap() as u32;
    let state = contract["publisher_state"].as_u64().unwrap() as u16;
    let mode = world.payload_mode_view.as_ref().unwrap();
    let shared = &mode.entity_variables()[&variable];
    assert_eq!(shared, &mode.instance_variables(1).unwrap()[&variable]);
    assert_eq!(
        crate::script_expr::to_float(shared),
        contract[expected].as_f64().unwrap()
    );
    assert_eq!(
        mode.state_payload(1, state).unwrap()["top"],
        Value::Bool(true)
    );
}

fn body_phase_contract() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/control-body-phase-v1.json"
    ))
    .unwrap()
}

fn assert_phase_hud(world: &WorldDelivery, contract: &serde_json::Value, phase: &str) {
    assert_phase_hud_for_winner(world, contract, phase, 0);
}

fn assert_phase_hud_for_winner(
    world: &WorldDelivery,
    contract: &serde_json::Value,
    phase: &str,
    expected_winner: u8,
) {
    let mode = world.payload_mode_view.as_ref().unwrap();
    let mode_phase = &contract["mode_phase"];
    let variable = mode_phase["variable"].as_u64().unwrap() as u32;
    let stack = mode_phase["publisher_state"].as_u64().unwrap() as u16;
    let expected_phase = Value::Integer(mode_phase["expected"][phase].as_i64().unwrap());
    assert_eq!(
        mode.entity_variables()[&variable],
        expected_phase,
        "{phase}"
    );
    assert_eq!(
        mode.instance_variables(1).unwrap()[&variable],
        expected_phase,
        "{phase}"
    );
    let state = mode.state_payload(1, stack).expect("mode phase stack");
    assert_eq!(state["top"], Value::Bool(true), "{phase}");
    assert_eq!(state["under"], Value::Bool(false), "{phase}");
    let states = mode.instance_states(1).unwrap();
    let body_phase = body_phase_contract();
    let expected_body = body_phase["expected"][phase].as_u64();
    for key in ["waiting", "active"] {
        let state = body_phase["wire"][key][0].as_u64().unwrap();
        assert_eq!(
            states.contains(&(state as u16)),
            expected_body == Some(state),
            "{phase}"
        );
    }
    let ended = &body_phase["round_ended"];
    for key in ["intermission", "final"] {
        let state = ended["wire"][key][0].as_u64().unwrap() as u16;
        assert_eq!(states.contains(&state), phase == key, "{phase} 0713");
    }
    assert_eq!(
        mode.instance_variables(1).unwrap()[&(ended["mode_variable"].as_u64().unwrap() as u32)],
        Value::Float(ended["parameter_value"].as_f64().unwrap()),
        "{phase} 0713 parameter"
    );
    let receivers = mode.instance_states(2).unwrap();
    let expected = &contract["expected"][phase];
    let provider = expected[0].as_u64().unwrap() as u16;
    let active = expected[1].as_u64().unwrap() as usize;
    for state in contract["providers"].as_array().unwrap() {
        let state = state.as_u64().unwrap() as u16;
        assert_eq!(
            states.contains(&state),
            state == provider,
            "{phase} provider {state}"
        );
    }
    let scoreboard = &contract["scoreboard_permission"];
    let active_permission = scoreboard["expected"][phase].as_u64();
    for state in scoreboard["states"].as_array().unwrap() {
        let raw = state.as_u64().unwrap();
        assert_eq!(
            states.contains(&(raw as u16)),
            active_permission == Some(raw),
            "{phase} scoreboard permission state {raw}"
        );
    }
    for (index, flag) in contract["flags"].as_array().unwrap().iter().enumerate() {
        let flag = flag.as_u64().unwrap() as u32;
        let registration = contract["receivers"][index].as_u64().unwrap() as u16;
        let stack = contract["stacks"][index].as_u64().unwrap() as u16;
        assert_eq!(mode.entity_variables()[&flag], Value::Bool(index == active));
        assert_eq!(receivers.contains(&registration), index == active);
        assert_eq!(
            mode.state_payload(2, stack)
                .and_then(|payload| payload.get("top")),
            (index == active).then_some(&Value::Bool(true)),
        );
    }
    if phase == "final" {
        let winner = contract["final_winner_variable"].as_u64().unwrap() as u32;
        assert_eq!(
            mode.instance_variables(2).unwrap()[&winner],
            Value::Integer(i64::from(expected_winner))
        );
    }
}

fn assert_owner(world: &WorldDelivery, contract: &serde_json::Value, team: i64) {
    let variable = contract["variable"].as_u64().unwrap() as u32;
    let state = contract["publisher_state"].as_u64().unwrap() as u16;
    let mode = world.payload_mode_view.as_ref().unwrap();
    assert_eq!(mode.entity_variables()[&variable], Value::Integer(team));
    assert_eq!(
        mode.instance_variables(1).unwrap()[&variable],
        Value::Integer(team)
    );
    assert_eq!(
        mode.state_payload(1, state).unwrap()["top"],
        Value::Bool(true)
    );
}

fn expected_spawn_candidates(scene: &PreparedScene) -> [Vec<u32>; 2] {
    let tags = [
        [0x0d60_0000_0000_0310, 0x0d60_0000_0000_0341],
        [0x0d60_0000_0000_030d, 0x0d60_0000_0000_03cc],
        [0x0d60_0000_0000_03ce, 0x0d60_0000_0000_03cd],
    ][scene.control_round().unwrap().stage()];
    tags.map(|tag| {
        scene
            .map()
            .spawn_placements
            .iter()
            .filter(|(_, marker)| marker.tags.contains(&tag))
            .map(|(&id, _)| MAP_ENTITY_BIT | id)
            .collect()
    })
}

fn assert_spawn_candidates(world: &WorldDelivery, scene: &PreparedScene) -> [Vec<u32>; 2] {
    let expected = expected_spawn_candidates(scene);
    for team in &expected {
        assert_eq!(team.len(), 6);
        assert!(team.iter().all(|&entity| world.identity_ready(entity)));
    }
    let view = world.payload_mode_view.as_ref().unwrap();
    assert_eq!(
        view.entity_variables()[&0x8006],
        Value::Array(
            expected
                .iter()
                .map(|team| Value::Array(team.iter().copied().map(Value::Entity).collect()))
                .collect()
        )
    );
    expected
}

fn assert_score_hud(
    world: &WorldDelivery,
    contract: &serde_json::Value,
    wins: &serde_json::Value,
    percent: &serde_json::Value,
) {
    let mode = world.payload_mode_view.as_ref().unwrap();
    let instance = mode.instance_variables(1).unwrap();
    let entity = mode.entity_variables();
    for (output, inputs, expected) in [
        (0x09c3, [0x13e4, 0x13e5], wins),
        (0x4c73, [0x1330, 0x1331], percent),
    ] {
        let Value::Array(values) = &entity[&output] else {
            panic!("score publisher did not return an array");
        };
        assert_eq!(values.len(), inputs.len());
        assert!(!instance.contains_key(&output));
        for ((value, id), expected) in values.iter().zip(inputs).zip(expected.as_array().unwrap()) {
            assert!(!entity.contains_key(&id));
            assert_eq!(value, &instance[&id]);
            assert!(
                (crate::script_expr::to_float(value) - expected.as_f64().unwrap()).abs() < 1e-8,
                "score {id:#x} is {value:?}, expected {expected}"
            );
        }
    }
    for state in contract["publisher_states"].as_array().unwrap() {
        assert_eq!(
            mode.state_payload(1, state.as_u64().unwrap() as u16)
                .unwrap()["top"],
            Value::Bool(true)
        );
    }
}

fn assert_viewer_wins(world: &WorldDelivery, expected: &serde_json::Value) {
    let mode = world.payload_mode_view.as_ref().unwrap();
    let entity = mode.entity_variables();
    let instance = mode.instance_variables(1).unwrap();
    for (id, value) in [0x1846, 0x1847]
        .into_iter()
        .zip(expected.as_array().unwrap())
    {
        assert_eq!(
            crate::script_expr::to_float(&entity[&id]),
            value.as_f64().unwrap()
        );
        assert!(!instance.contains_key(&id));
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Control map and graphs"]
fn prepared_control_registers_authored_points_before_publication() {
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut map = catalog
        .game_map(
            0x0800_0000_0000_04b7,
            MODE_CONTROL,
            "Control",
            false,
            &[6, 6],
        )
        .unwrap();
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/control-round-v1.json"
    ))
    .unwrap();
    let input = &contract["input"]["point_registration"];
    let expected = &contract["expected"]["current_point"];
    let names = registered_stage_names(&map);
    let point_table = Value::Array(
        expected["registered_order"]
            .as_array()
            .unwrap()
            .iter()
            .map(|stage| {
                let goal = &map.objectives[stage.as_u64().unwrap() as usize];
                Value::Entity(MAP_ENTITY_BIT | goal.placeable.unwrap())
            })
            .collect(),
    );
    // The catalog normally supplies stage order. Start the placement scripts
    // in the opposite order to exercise the receiver's sender tag predicates.
    map.objectives = input["mount_order"]
        .as_array()
        .unwrap()
        .iter()
        .map(|stage| map.objectives[stage.as_u64().unwrap() as usize].clone())
        .collect();
    let scene = assets
        .prepare_custom(map.clone(), 0, START_IMMEDIATELY)
        .unwrap();
    let owner = OWNER;
    let mut world = WorldDelivery::new(owner);
    world
        .start(
            &scene,
            &PlayerAppearance {
                entity: owner,
                slot: 0,
                team: 0,
                card: &PlayerCard::default(),
            },
            FIRST_TICK,
        )
        .unwrap();
    deliver(&mut world, &scene, 0, 0.0);
    let baseline = world.payload_mode_view.as_ref().unwrap();
    assert_eq!(
        baseline.instance_variables(1).unwrap()[&0x27b4],
        point_table
    );
    assert_current_point(
        &world,
        &scene,
        expected["stack_state"].as_u64().unwrap() as u16,
    );
    assert_stage_hud(
        &world,
        &contract["expected"]["stage_hud"],
        &names,
        scene.control_round().unwrap().stage(),
        "waiting",
    );

    // Removing the first submap's tag makes its registration overwrite the
    // third slot on the authored receiver's default branch.
    let stage = input["remove_submap_tag"].as_u64().unwrap() as usize;
    let first = map
        .objectives
        .iter_mut()
        .find(|goal| goal.stage == Some(stage))
        .unwrap();
    first.target_tags.clear();
    assert_eq!(expected["reject_incomplete_registration"], true);
    let Err(error) = assets.prepare_custom(map, 0, START_IMMEDIATELY) else {
        panic!("room accepted a point table with a missing submap");
    };
    assert!(error.to_string().contains("invalid Control point table"));
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Control map and graphs"]
fn prepared_control_current_point_rotates_with_reliable_mode_frames() {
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
    let names = registered_stage_names(&map);
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/control-round-v1.json"
    ))
    .unwrap();
    let scores = &contract["expected"]["score_hud"];
    let phase_hud = &contract["expected"]["phase_hud"];
    let stage_hud = &contract["expected"]["stage_hud"];
    let round_number = &contract["expected"]["round_number_publication"];
    let graph = assets
        .graphs()
        .graph(
            assets
                .graphs()
                .mode_scripts(MODE_CONTROL)
                .unwrap()
                .graph
                .unwrap(),
        )
        .unwrap();
    let remote = round_number["remote_state"].as_u64().unwrap() as usize;
    assert_eq!(
        graph.remote_node(remote).unwrap().state,
        Some(round_number["publisher_state"].as_u64().unwrap() as u16)
    );
    let mode_phase = &phase_hud["mode_phase"];
    assert_eq!(
        graph
            .remote_node(stage_hud["name_remote_state"].as_u64().unwrap() as usize)
            .unwrap()
            .state,
        Some(stage_hud["name_publisher_state"].as_u64().unwrap() as u16)
    );
    assert_eq!(
        graph
            .remote_node(mode_phase["remote_state"].as_u64().unwrap() as usize)
            .unwrap()
            .state,
        Some(mode_phase["publisher_state"].as_u64().unwrap() as u16)
    );
    let clock = &contract["expected"]["intermission_clock"];
    let contract = &contract["expected"]["current_point"];
    let spawns: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/control-spawn-candidates-v1.json"
    ))
    .unwrap();
    let spawns = &spawns["expected"];
    assert_eq!(spawns["shared_variable"], 0x8006);
    assert_eq!(spawns["team_count"], 2);
    let state = contract["stack_state"].as_u64().unwrap() as u16;
    let card = PlayerCard::default();
    let start = |scene: &PreparedScene, owner, team| {
        let mut world = WorldDelivery::new(owner);
        world
            .start(
                scene,
                &PlayerAppearance {
                    entity: owner,
                    slot: 0,
                    team,
                    card: &card,
                },
                FIRST_TICK,
            )
            .unwrap();
        world
    };
    let mut first = start(&scene, OWNER, 0);
    let mut second = start(&scene, OWNER + 1, 1);
    flush(&mut second);
    let held_marker = expected_spawn_candidates(&scene)[0][0];
    let marker = first
        .ready()
        .into_iter()
        .find(|ready| ready.record.update.entity == held_marker)
        .unwrap();
    let index = marker.index;
    let marker = marker.tracked();
    first.sent(&[index]);
    flush(&mut first);
    first
        .queue_custom_mode_presentation(&scene, FIRST_TICK, 0, Duration::ZERO)
        .unwrap();
    let round = scene.control_round().unwrap();
    let entity = MAP_ENTITY_BIT | round.stages[round.stage()].point.placeable;
    let descriptor = send(&mut first, entity);
    first.acknowledge(outcome(Arc::clone(&descriptor), false), Duration::ZERO);
    let retry = send(&mut first, entity);
    assert!(Arc::ptr_eq(&descriptor, &retry));
    first
        .queue_custom_mode_presentation(&scene, FIRST_TICK + 1, 0, Duration::ZERO)
        .unwrap();
    assert_eq!(first.mode.latest_data(), 0);
    first.acknowledge(outcome(retry, true), Duration::ZERO);
    for _ in 0..3 {
        first
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 1, 0, Duration::ZERO)
            .unwrap();
        flush(&mut first);
    }
    assert!(!first.identity_ready(held_marker));
    assert_eq!(
        first.mode.latest_data() != 0,
        spawns["first_mode_frame_before_marker_ack"]
            .as_bool()
            .unwrap(),
    );
    first.acknowledge(outcome(marker, true), Duration::ZERO);
    first
        .queue_custom_mode_presentation(&scene, FIRST_TICK + 1, 0, Duration::ZERO)
        .unwrap();
    let full = send(&mut first, GAME_MODE_ENTITY);
    let mut chunk = BitReader::new(full.update.chunk.as_ref().unwrap().as_bytes());
    assert_eq!(
        u64::from(chunk.w_u32().unwrap()),
        spawns["initial_frame_base"].as_u64().unwrap(),
    );
    first.acknowledge(outcome(full, true), Duration::ZERO);
    assert_round_number(&first, round_number, "initial");
    assert_phase_hud(&first, phase_hud, "waiting");
    assert_stage_hud(
        &first,
        stage_hud,
        &names,
        scene.control_round().unwrap().stage(),
        "waiting",
    );
    let old_spawns = assert_spawn_candidates(&first, &scene);

    for (time, phase) in [
        (0.0, "assemble"),
        (30.0, "setup"),
        (60.0, "unlock"),
        (90.0, "battle"),
    ] {
        advance(&mut scene, time, &[]);
        deliver(&mut first, &scene, 0, time);
        deliver(&mut second, &scene, 1, time);
        assert_eq!(
            assert_current_point(&first, &scene, state),
            assert_current_point(&second, &scene, state),
        );
        for viewer in [&first, &second] {
            assert_phase_hud(viewer, phase_hud, phase);
            assert_stage_hud(
                viewer,
                stage_hud,
                &names,
                scene.control_round().unwrap().stage(),
                phase,
            );
            assert_score_hud(
                viewer,
                scores,
                &scores["initial_wins"],
                &scores["fresh_round_percent"],
            );
            assert_viewer_wins(viewer, &scores["initial_wins"]);
        }
    }
    let old_point = assert_current_point(&first, &scene, state);
    let round = scene.control_round().unwrap();
    let target = &round.stages[round.stage()].point;
    let capture_time = 90.0 + target.capture_seconds / round.capture_scale + 0.1;
    let score_time = capture_time + 120.0 / round.score_scale + 0.5;
    let attacker = ActorSample::living(0x100, 0, target.position);
    advance(&mut scene, capture_time, &[attacker]);
    deliver(&mut first, &scene, 0, capture_time);
    deliver(&mut second, &scene, 1, capture_time);
    advance(&mut scene, score_time, &[]);
    let score_now = Duration::from_secs_f64(score_time);
    let applied = first.mode.delivered();
    first
        .queue_custom_mode_presentation(
            &scene,
            FIRST_TICK + (score_time * 64.0) as u32,
            0,
            score_now,
        )
        .unwrap();
    let score_delta = send(&mut first, GAME_MODE_ENTITY);
    let mut chunk = BitReader::new(score_delta.update.chunk.as_ref().unwrap().as_bytes());
    assert_eq!(chunk.w_u32().unwrap(), applied + 1);
    assert_phase_hud(&first, phase_hud, "intermission");
    first.acknowledge(outcome(Arc::clone(&score_delta), false), score_now);
    let retry = send(&mut first, GAME_MODE_ENTITY);
    assert!(Arc::ptr_eq(&score_delta, &retry));
    first.acknowledge(outcome(retry, true), score_now);
    assert_eq!(assert_current_point(&first, &scene, state), old_point);
    deliver(&mut second, &scene, 1, score_time);
    let round = scene.control_round().unwrap();
    assert_eq!(round.phase, MatchPhase::RoundEnd);
    for (team, viewer) in [&first, &second].into_iter().enumerate() {
        assert_phase_hud(viewer, phase_hud, "intermission");
        assert_stage_hud(viewer, stage_hud, &names, round.stage(), "intermission");
        assert_round_number(viewer, round_number, "initial");
        assert_score_hud(
            viewer,
            scores,
            &scores["ordinary_round_wins"],
            &scores["ordinary_round_percent"],
        );
        assert_viewer_wins(viewer, &scores["ordinary_viewer_wins"][team]);
    }
    let summary_time = round.deadline;
    advance(&mut scene, summary_time, &[]);
    deliver(&mut first, &scene, 0, summary_time);
    deliver(&mut second, &scene, 1, summary_time);
    assert_phase_hud(&first, phase_hud, "intermission");
    assert_phase_hud(&second, phase_hud, "intermission");
    assert_eq!(assert_current_point(&first, &scene, state), old_point);
    let spectator_team = crate::room_primitives::SPECTATOR_TEAM;
    let mut late = start(&scene, OWNER + 2, spectator_team);
    deliver(&mut late, &scene, spectator_team, summary_time);
    assert_phase_hud(&late, phase_hud, "intermission");

    let due = Duration::from_secs_f64(score_time)
        + Duration::from_nanos(clock["number_wall_ns"].as_u64().unwrap());
    let before_due = (due - Duration::from_millis(1)).as_secs_f64();
    advance(&mut scene, before_due, &[]);
    deliver(&mut first, &scene, 0, before_due);
    assert_round_number(&first, round_number, "initial");

    advance(&mut scene, due.as_secs_f64(), &[]);
    assert_eq!(scene.control_round().unwrap().round_index, 0);
    let applied = first.mode.delivered();
    first
        .queue_custom_mode_presentation(
            &scene,
            FIRST_TICK + (due.as_secs_f64() * 64.0) as u32 + 20,
            0,
            due,
        )
        .unwrap();
    let number_delta = send(&mut first, GAME_MODE_ENTITY);
    let mut chunk = BitReader::new(number_delta.update.chunk.as_ref().unwrap().as_bytes());
    assert_eq!(chunk.w_u32().unwrap(), applied + 1);
    assert_round_number(&first, round_number, "after_intermission_wait");
    first.acknowledge(outcome(Arc::clone(&number_delta), false), due);
    let retry = send(&mut first, GAME_MODE_ENTITY);
    assert!(Arc::ptr_eq(&number_delta, &retry));
    first.acknowledge(outcome(retry, true), due);
    assert!(first.mode.delivered() > applied);
    assert_eq!(assert_current_point(&first, &scene, state), old_point);

    let time = scene.control_round().unwrap().deadline;
    advance(&mut scene, time, &[]);
    let now = Duration::from_secs_f64(time);
    assert_eq!(scene.control_round().unwrap().round_index, 1);
    let baseline = first.mode.delivered();
    let mut pending = None;
    for offset in 0..20 {
        let tick = FIRST_TICK + (time * 64.0) as u32 + offset;
        first.present(&scene, tick).unwrap();
        first
            .queue_custom_mode_presentation(&scene, tick, 0, now)
            .unwrap();
        if first.mode.data_in_flight() {
            pending = Some(send(&mut first, GAME_MODE_ENTITY));
            break;
        }
        flush(&mut first);
    }
    let delta = pending.expect("current point mode delta");
    let mut chunk = BitReader::new(delta.update.chunk.as_ref().unwrap().as_bytes());
    let first_frame = chunk.w_u32().unwrap();
    assert_eq!(first_frame, baseline + 1);
    let last = first_frame + chunk.w_var().unwrap();
    assert_eq!(first.mode.delivered(), baseline);
    assert_phase_hud(&first, phase_hud, "setup");
    assert_score_hud(
        &first,
        scores,
        &scores["ordinary_round_wins"],
        &scores["fresh_round_percent"],
    );
    let current_point = assert_current_point(&first, &scene, state);
    assert_eq!(
        current_point != old_point,
        contract["rotation_changes_entity"].as_bool().unwrap(),
    );
    let rotated_spawns = assert_spawn_candidates(&first, &scene);
    assert_eq!(
        old_spawns
            .iter()
            .zip(&rotated_spawns)
            .all(|(old, new)| old != new),
        spawns["rotation_changes_both_teams"].as_bool().unwrap(),
    );
    first.acknowledge(outcome(Arc::clone(&delta), false), now);
    let retry = send(&mut first, GAME_MODE_ENTITY);
    assert_eq!(
        Arc::ptr_eq(&delta, &retry),
        spawns["retry_reuses_mode_delta"].as_bool().unwrap(),
    );
    first.acknowledge(outcome(retry, true), now);
    assert_eq!(first.mode.delivered(), last);

    deliver(&mut second, &scene, 1, time);
    assert_eq!(assert_current_point(&second, &scene, state), current_point);
    assert_eq!(assert_spawn_candidates(&second, &scene), rotated_spawns);
    let mut late = start(&scene, OWNER + 3, spectator_team);
    deliver(&mut late, &scene, spectator_team, time);
    for viewer in [&first, &second, &late] {
        assert_phase_hud(viewer, phase_hud, "setup");
        assert_stage_hud(
            viewer,
            stage_hud,
            &names,
            scene.control_round().unwrap().stage(),
            "setup",
        );
        assert_round_number(viewer, round_number, "after_intermission_wait");
    }
    assert_eq!(assert_current_point(&late, &scene, state), current_point);
    assert_eq!(
        assert_spawn_candidates(&late, &scene) == rotated_spawns,
        spawns["late_join_uses_rotated_candidates"]
            .as_bool()
            .unwrap(),
    );
    for (team, viewer) in [(1, &second), (2, &late)] {
        assert_score_hud(
            viewer,
            scores,
            &scores["ordinary_round_wins"],
            &scores["fresh_round_percent"],
        );
        assert_viewer_wins(viewer, &scores["ordinary_viewer_wins"][team]);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Control map and graphs"]
fn prepared_control_publishes_authored_hud_progress_and_goal() {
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
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/control-round-v1.json"
    ))
    .unwrap();
    let expected = &contract["expected"];
    let ownership = &expected["owner_publication"];
    let neutral = ownership["neutral"].as_i64().unwrap();
    let mode_graph = assets
        .graphs()
        .graph(
            assets
                .graphs()
                .mode_scripts(MODE_CONTROL)
                .unwrap()
                .graph
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        mode_graph
            .remote_node(ownership["remote_state"].as_u64().unwrap() as usize)
            .unwrap()
            .state,
        Some(ownership["publisher_state"].as_u64().unwrap() as u16),
    );
    assert_eq!(
        mode_graph
            .remote_node(ownership["cue_remote"].as_u64().unwrap() as usize)
            .unwrap()
            .pos,
        ownership["cue_position"].as_u64().unwrap() as u16,
    );
    let card = PlayerCard::default();
    let mut world = WorldDelivery::new(OWNER);
    world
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
    flush(&mut world);
    let goal = expected["hud_goal"].as_i64().unwrap();
    for time in [0.0, 30.0, 75.0, 90.0] {
        advance(&mut scene, time, &[]);
        deliver(&mut world, &scene, 0, time);
        assert_progress(&world, 0.0, goal);
        assert_owner(&world, ownership, neutral);
    }
    for (index, sample) in expected["hud_progress"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let Some(PvpObjectiveRuntime::Control(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!("control runtime not prepared");
        };
        let owner = sample["owner"].as_i64().unwrap();
        round.owner = owner as i8;
        round.scores = serde_json::from_value(sample["scores"].clone()).unwrap();
        let at = 91.0 + index as f64;
        scene
            .simulation_mut()
            .sync_control_hud(Duration::from_secs_f64(at))
            .unwrap();
        let hud = scene.simulation().control_hud().unwrap();
        if owner != neutral {
            let cue = hud.owner.cues.last().unwrap();
            let variable = ownership["variable"].as_u64().unwrap() as u32;
            assert_eq!(cue.callout.serial, index as u32);
            assert_eq!(cue.values[&(1, variable)], Value::Integer(owner));
        }
        if owner == 1 {
            let now = Duration::from_secs_f64(at);
            let baseline = world.mode.delivered();
            let mut pending = None;
            for offset in 0..20 {
                let tick = FIRST_TICK + (at * 64.0) as u32 + offset;
                world.present(&scene, tick).unwrap();
                world
                    .queue_custom_mode_presentation(&scene, tick, 0, now)
                    .unwrap();
                if world.mode.data_in_flight() {
                    pending = Some(send(&mut world, GAME_MODE_ENTITY));
                    break;
                }
                flush(&mut world);
            }
            let delta = pending.expect("Control owner change mode delta");
            let mut reader = BitReader::new(delta.update.chunk.as_ref().unwrap().as_bytes());
            assert_eq!(reader.w_u32().unwrap(), baseline + 1);
            assert_owner(&world, ownership, owner);
            assert_eq!(
                world
                    .payload_mode_view
                    .as_ref()
                    .unwrap()
                    .acknowledged_callout(),
                2
            );
            world.acknowledge(outcome(Arc::clone(&delta), false), now);
            let retry = send(&mut world, GAME_MODE_ENTITY);
            assert!(Arc::ptr_eq(&delta, &retry));
            world.acknowledge(outcome(retry, true), now);
            assert!(world.mode.delivered() > baseline);

            let observer = crate::room_primitives::SPECTATOR_TEAM;
            let mut late = WorldDelivery::new(OWNER + 1);
            late.start(
                &scene,
                &PlayerAppearance {
                    entity: OWNER + 1,
                    slot: 1,
                    team: observer,
                    card: &card,
                },
                FIRST_TICK,
            )
            .unwrap();
            deliver(&mut late, &scene, observer, at);
            assert_owner(&late, ownership, owner);
            let baseline = late.mode.delivered();
            deliver(&mut late, &scene, observer, at);
            assert_eq!(late.mode.delivered(), baseline);
        }
        deliver(&mut world, &scene, 0, at);
        assert_progress(&world, sample["value"].as_f64().unwrap(), goal);
        assert_owner(&world, ownership, owner);
        let scores = &expected["score_hud"];
        assert_score_hud(&world, scores, &scores["initial_wins"], &sample["scores"]);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Control maps, graphs and collision"]
fn prepared_control_transitions_and_retires_each_native_presenter() {
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let card = PlayerCard::default();
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/control-round-v1.json"
    ))
    .unwrap();
    let expected = &contract["expected"];
    let mut maps = 0;
    for listing in catalog.map_catalog() {
        let Some(mut map) = catalog.game_map(listing.guid, MODE_CONTROL, "Control", false, &[6, 6])
        else {
            continue;
        };
        if map.mode_guid != MODE_CONTROL {
            continue;
        }
        let Some(course) = map.capture_course.as_mut() else {
            continue;
        };
        assert_eq!(course.control.as_ref().unwrap().healing_rooms.len(), 6);
        assert!(
            map.objectives
                .iter()
                .all(|point| !point.capture_boxes.is_empty() && !point.outlines.is_empty())
        );
        course.control.as_mut().unwrap().rules.fixed_stage = Some(2);
        let goal = &map.objectives[2];
        let entity = MAP_ENTITY_BIT | goal.placeable.unwrap();
        let position = goal.capture_boxes[0][4..7].try_into().unwrap();
        let doors: Vec<_> = course
            .barriers
            .iter()
            .filter(|entry| {
                entry.kind == BarrierKind::Door && entry.rooms.iter().any(|&(stage, _)| stage == 2)
            })
            .map(|entry| entry.entity)
            .collect();
        assert!(!doors.is_empty());
        let names = registered_stage_names(&map);
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        assert_eq!(scene.control_round().unwrap().stage(), 2);
        let assert_doors = |world: &WorldDelivery, index: usize| {
            for &door in &doors {
                let view = &world.objective_views[&door];
                let pose = &view.door_state.as_ref().unwrap().pose;
                assert_eq!(
                    format!("{pose:?}"),
                    expected["opening_door_poses"][index].as_str().unwrap()
                );
                if index < 2 {
                    assert_eq!(
                        view.snapshot.entity_variables()[&0x22a5],
                        Value::Bool(false)
                    );
                    assert_eq!(
                        view.snapshot.state_payload(1, 1).unwrap()["counter"],
                        Value::Integer(2)
                    );
                }
            }
        };
        let mut world = WorldDelivery::new(OWNER);
        world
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
        flush(&mut world);
        advance(&mut scene, 0.0, &[]);
        deliver(&mut world, &scene, 0, 0.0);
        let point_state = expected["current_point"]["stack_state"].as_u64().unwrap() as u16;
        assert_eq!(
            assert_current_point(&world, &scene, point_state),
            Value::Entity(entity)
        );
        assert_doors(&world, 0);
        advance(&mut scene, 20.0, &[]);
        deliver(&mut world, &scene, 0, 20.0);
        advance(&mut scene, 30.0, &[]);
        deliver(&mut world, &scene, 0, 30.0);
        assert_doors(&world, 1);
        let objective = &world.objective_views[&entity].snapshot;
        assert_eq!(
            objective.instance_variables(1).unwrap()[&0x3f75],
            Value::Asset(0x0030_2fdb)
        );
        assert_eq!(
            objective.instance_variables(1).unwrap()[&0x27ac],
            Value::Bool(true)
        );
        assert_spawn_candidates(&world, &scene);

        for time in [55.0, 60.0, 87.0, 90.0] {
            advance(&mut scene, time, &[]);
            deliver(&mut world, &scene, 0, time);
        }
        assert_doors(&world, 3);
        let objective = &world.objective_views[&entity].snapshot;
        assert_eq!(
            objective.instance_variables(1).unwrap()[&0x27ac],
            Value::Bool(false)
        );
        let actors = [ActorSample::living(0x100, 0, position)];
        for (time, occupants) in [(98.0, &actors[..]), (216.8, &[][..])] {
            advance(&mut scene, time, occupants);
            deliver(&mut world, &scene, 0, time);
        }
        let before = world
            .payload_mode_view
            .as_ref()
            .unwrap()
            .instance_variables(1)
            .unwrap()[&0x1330]
            .clone();
        assert!((99.0 - crate::script_expr::to_float(&before)).abs() < 1e-8);
        let old_audio = world.payload_audio.unwrap();
        let old_mode = world.payload_mode_view.as_ref().unwrap().clone();
        advance(&mut scene, 218.0, &[]);
        deliver(&mut world, &scene, 0, 218.0);
        let round = scene.control_round().unwrap();
        let actions = presentation::control::actions(
            scene.objective_presentation().unwrap().0,
            scene.map().mode_guid,
            &old_audio,
            &world.payload_audio.unwrap(),
            &old_mode,
            round,
            0.0,
            0.0,
        )
        .unwrap();
        let expected_actions = expected["round_end_mode_actions"].as_array().unwrap();
        assert_eq!(
            actions,
            expected_actions
                .iter()
                .map(|item| (1, item.as_u64().unwrap() as u16))
                .collect::<Vec<_>>()
        );
        let result = world.payload_mode_view.as_ref().unwrap();
        assert!(!result.has_instance(4));
        assert!(result.instance_states(1).unwrap().contains(&59));
        assert_owner(&world, &expected["owner_publication"], -1);
        assert_eq!(
            world.objective_views[&entity]
                .snapshot
                .instance_variables(1)
                .unwrap()[&0x3f75],
            Value::Null
        );
        let clock = &expected["intermission_clock"];
        let at = |key: &str| {
            (Duration::from_secs(218) + Duration::from_nanos(clock[key].as_u64().unwrap()))
                .as_secs_f64()
        };
        let summary = at("summary_wall_ns");
        let setup = at("setup_wall_ns");
        assert_eq!(round.deadline, summary);
        for time in [224.99, 225.0, summary - 0.002] {
            advance(&mut scene, time, &[]);
            deliver(&mut world, &scene, 0, time);
            assert!(!world.payload_mode_view.as_ref().unwrap().has_instance(4));
            assert_eq!(
                scene.control_round().unwrap().movement_scale(),
                expected["round_end_scale"].as_f64().unwrap()
            );
        }
        advance(&mut scene, summary, &[]);
        assert_eq!(scene.control_round().unwrap().deadline, setup);
        assert_eq!(scene.control_round().unwrap().movement_scale(), 1.0);
        deliver(&mut world, &scene, 0, summary);
        let result = world.payload_mode_view.as_ref().unwrap();
        assert!(result.has_instance(4));
        assert_eq!(
            result
                .state_payload(1, 59)
                .and_then(|payload| payload.get("which")),
            Some(&Value::Bool(false))
        );

        for time in [232.99, 233.0, setup - 0.002] {
            advance(&mut scene, time, &[]);
            deliver(&mut world, &scene, 0, time);
            assert!(world.payload_mode_view.as_ref().unwrap().has_instance(4));
        }
        for offset in [0.0, 19.0, 20.0, 30.0, 60.0] {
            let time = setup + offset;
            advance(&mut scene, time, &[]);
            deliver(&mut world, &scene, 0, time);
            let snapshot = world.payload_mode_view.as_ref().unwrap();
            assert!(!snapshot.has_instance(4));
            if offset == 20.0 {
                let effect =
                    orpheus_core::parse_guid(expected["next_round_music"].as_str().unwrap())
                        .unwrap();
                assert_eq!(
                    snapshot
                        .instance_variables(presentation::CHECKPOINT_SOUND_INSTANCE)
                        .unwrap()[&0x6ede],
                    Value::Asset(effect)
                );
            } else {
                assert!(!snapshot.has_instance(presentation::CHECKPOINT_SOUND_INSTANCE));
            }
        }
        let final_time = setup + 188.0;
        for (time, occupants) in [
            (setup + 68.0, &actors[..]),
            (setup + 186.8, &[][..]),
            (final_time, &[][..]),
        ] {
            advance(&mut scene, time, occupants);
            deliver(&mut world, &scene, 0, time);
        }
        let result = world.payload_mode_view.as_ref().unwrap();
        assert_eq!(scene.control_round().unwrap().winner, Some(0));
        assert_phase_hud(&world, &expected["phase_hud"], "final");
        assert_stage_hud(&world, &expected["stage_hud"], &names, 2, "final");
        assert_owner(&world, &expected["owner_publication"], -1);
        assert_round_number(&world, &expected["round_number_publication"], "final_round");
        assert_eq!(
            result.instance_variables(1).unwrap()[&0x1330],
            Value::Float(
                expected["match_result"]["last_hud_percent"]
                    .as_f64()
                    .unwrap()
            )
        );
        let scores = &expected["score_hud"];
        assert_score_hud(
            &world,
            scores,
            &scores["final_wins"],
            &scores["ordinary_round_percent"],
        );
        assert_viewer_wins(&world, &scores["final_wins"]);
        assert!(result.instance_states(2).unwrap().contains(&42));
        assert!(result.has_instance(6));
        let spectator = crate::room_primitives::SPECTATOR_TEAM;
        let mut late = WorldDelivery::new(OWNER + 1);
        late.start(
            &scene,
            &PlayerAppearance {
                entity: OWNER + 1,
                slot: 1,
                team: spectator,
                card: &card,
            },
            FIRST_TICK,
        )
        .unwrap();
        deliver(&mut late, &scene, spectator, final_time);
        assert_phase_hud(&late, &expected["phase_hud"], "final");
        assert_stage_hud(&late, &expected["stage_hud"], &names, 2, "final");
        assert!(!late.payload_mode_view.as_ref().unwrap().has_instance(6));
        let publication = &expected["round_number_publication"];
        let after_final_wait = final_time
            + Duration::from_nanos(clock["setup_wall_ns"].as_u64().unwrap()).as_secs_f64()
            + 0.001;
        advance(&mut scene, after_final_wait, &[]);
        deliver(&mut world, &scene, 0, after_final_wait);
        assert_round_number(&world, publication, "final_round");
        maps += 1;
    }
    assert_eq!(maps, 6);
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 Control map and native body graphs"]
fn prepared_control_body_phase_follows_authored_publication() {
    use crate::{game_instance::RETAIL_QUANTA, script_player::OwnerBodySpawn};

    let contract = body_phase_contract();
    let guid = |key| orpheus_core::parse_guid(contract[key].as_str().unwrap()).unwrap();
    let ended = &contract["round_ended"];
    let ended_topic = orpheus_core::parse_guid(ended["topic"].as_str().unwrap()).unwrap();
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mode_scripts = assets.graphs().mode_scripts(guid("mode")).unwrap();
    let mode = assets.graphs().graph(mode_scripts.graph.unwrap()).unwrap();
    let body_graph = guid("body_graph") as u32;
    for key in ["waiting", "active"] {
        let [state, remote]: [u16; 2] =
            serde_json::from_value(contract["wire"][key].clone()).unwrap();
        let node = mode.remote_node(usize::from(remote)).unwrap();
        assert_eq!(node.state, Some(state));
        assert_eq!(node.literal_game_message_id(), Some(guid("topic")));
    }
    for key in ["intermission", "final"] {
        let [state, remote]: [u16; 2] = serde_json::from_value(ended["wire"][key].clone()).unwrap();
        let node = mode.remote_node(usize::from(remote)).unwrap();
        assert_eq!(node.state, Some(state));
        assert_eq!(node.literal_game_message_id(), Some(ended_topic));
    }
    let map = catalog
        .game_map(guid("map"), guid("mode"), "Control", false, &[6, 6])
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let hero = assets.heroes().get(SOLDIER).unwrap();
    let spawn = |scene: &mut PreparedScene, slot, team, frame| {
        assert_eq!(mode_scripts.teams[&team].body, Some(body_graph));
        let controller = crate::world::player_entity(usize::from(slot));
        let id = BodyId {
            entity: controller | 1,
            generation: 1,
        };
        let mover = scene.player_spawn_mover(hero.body, team).unwrap();
        let runtime = scene
            .owner_body_runtime(
                hero,
                OwnerBodySpawn {
                    controller,
                    entity: id.entity,
                    body_filter: crate::match_scene::HERO_BIT | team_bit(team).unwrap(),
                    slot,
                    frame,
                    pose: mover.pose(),
                    eye_position: None,
                    quanta: RETAIL_QUANTA,
                    skin: 0,
                },
            )
            .unwrap();
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                id, controller, slot, team, SOLDIER, mover, runtime, frame, None,
            ))
            .unwrap();
        id
    };
    let check = |scene: &PreparedScene, ids: &[BodyId], phase: &str| {
        let publications = scene.simulation().control_body_phase_publications();
        let expected = contract["expected"][phase].as_u64();
        let expected_ended = ended["wire"][phase][0].as_u64();
        assert_eq!(
            publications.len(),
            usize::from(expected.is_some()) + usize::from(expected_ended.is_some()),
        );
        if let Some(state) = expected {
            let publication = &publications[0];
            assert_eq!(publication.source.entity, GAME_MODE_ENTITY);
            assert_eq!(
                publication.source.node,
                Some(mode.state(state as usize).unwrap().pos)
            );
            assert_eq!(publication.recipients, None);
            assert_eq!(publication.message.id, guid("topic"));
            assert_eq!(publication.message.parameters.len(), 1);
            let slot = contract["parameter_slot"].as_u64().unwrap() as u32;
            assert_eq!(
                publication.message.parameters[&slot],
                Value::Bool(contract["parameter_value"].as_bool().unwrap())
            );
        }
        if let Some(state) = expected_ended {
            let publication = &publications[0];
            assert_eq!(publication.source.entity, GAME_MODE_ENTITY);
            assert_eq!(
                publication.source.node,
                Some(mode.state(state as usize).unwrap().pos)
            );
            assert_eq!(publication.message.id, ended_topic);
            assert_eq!(publication.recipients, None);
            assert_eq!(publication.message.parameters.len(), 1);
            assert_eq!(
                publication.message.parameters[&(ended["parameter_slot"].as_u64().unwrap() as u32)],
                Value::Float(ended["parameter_value"].as_f64().unwrap())
            );
        }
        for &id in ids {
            let root = super::timed_body_phase::body_root(
                scene,
                id,
                body_graph,
                &contract["body_root_visible"],
            );
            let active = |state| root.states.get(&state).is_some_and(|row| row.active);
            assert!(active(contract["receiver_state"].as_u64().unwrap() as u16));
            assert!(active(ended["receiver_state"].as_u64().unwrap() as u16));
            let sender = ended["sender_variable"].as_u64().unwrap() as u32;
            let flag = ended["receiver_variable"].as_u64().unwrap() as u32;
            let sender_value = root.variables.get(&sender);
            let round_ended = root.variables.get(&flag);
            if expected_ended.is_some() {
                assert_eq!(sender_value, Some(&Value::Entity(GAME_MODE_ENTITY)));
                assert_eq!(round_ended, Some(&Value::Bool(true)));
            } else {
                assert!(sender_value.is_none_or(|value| *value == Value::Null));
                assert_ne!(round_ended, Some(&Value::Bool(true)));
                if phase == "after_intermission" {
                    assert_eq!(round_ended, Some(&Value::Bool(false)));
                }
            }
            for state in contract["provider_present_states"].as_array().unwrap() {
                assert_eq!(
                    active(state.as_u64().unwrap() as u16),
                    expected.is_some(),
                    "{phase} {id:?} {state}"
                );
            }
        }
    };
    let mut ids = vec![
        spawn(&mut scene, 0, 0, FIRST_TICK),
        spawn(&mut scene, 1, 1, FIRST_TICK),
    ];
    check(&scene, &ids, "waiting");
    for (time, phase) in [
        (0.0, "assemble"),
        (30.0, "setup"),
        (60.0, "unlock"),
        (90.0, "battle"),
    ] {
        advance(&mut scene, time, &[]);
        check(&scene, &ids, phase);
    }
    ids.push(spawn(&mut scene, 2, 1, FIRST_TICK + 90 * 64));
    check(&scene, &ids, "battle");
    let score = |scene: &mut PreparedScene, active_since, attacker| {
        let round = scene.control_round().unwrap();
        let point = &round.stages[round.stage()].point;
        let capture_time = active_since + point.capture_seconds / round.capture_scale + 0.1;
        let score_time = capture_time + 120.0 / round.score_scale + 0.5;
        let actor = ActorSample::living(attacker, 0, point.position);
        advance(scene, capture_time, &[actor]);
        advance(scene, score_time, &[]);
        score_time
    };
    let first_score = score(&mut scene, 90.0, ids[0].entity);
    assert_eq!(scene.control_round().unwrap().phase, MatchPhase::RoundEnd);
    ids.push(spawn(
        &mut scene,
        3,
        0,
        FIRST_TICK + (first_score * 64.0) as u32,
    ));
    check(&scene, &ids, "intermission");

    let step_to_deadline = |scene: &mut PreparedScene| {
        let deadline = scene.control_round().unwrap().deadline;
        advance(scene, deadline, &[]);
        deadline
    };
    step_to_deadline(&mut scene);
    check(&scene, &ids, "intermission");
    step_to_deadline(&mut scene);
    assert_eq!(scene.control_round().unwrap().phase, MatchPhase::Setup);
    check(&scene, &ids, "after_intermission");
    step_to_deadline(&mut scene);
    let active_since = step_to_deadline(&mut scene);
    assert_eq!(scene.control_round().unwrap().phase, MatchPhase::Active);
    let final_score = score(&mut scene, active_since, ids[0].entity);
    assert_eq!(scene.control_round().unwrap().phase, MatchPhase::Complete);
    ids.push(spawn(
        &mut scene,
        4,
        1,
        FIRST_TICK + (final_score * 64.0) as u32,
    ));
    check(&scene, &ids, "final");
}
