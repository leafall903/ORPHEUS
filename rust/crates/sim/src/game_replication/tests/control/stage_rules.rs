use super::*;
use crate::{
    pvp_rules::{ASSEMBLY_TIME, CustomModeRules},
    script_init::StateKind,
};

fn assert_stage_selection(
    scene: &PreparedScene,
    expected: &serde_json::Value,
    stage: usize,
    selected: Option<usize>,
    label: &str,
) {
    let id = |key: &str| expected[key].as_u64().unwrap() as u32;
    let snapshot = scene.simulation().control_mode_snapshot().unwrap();
    let root = &snapshot.instances[&1];
    let selector = &root.states[&(id("selector") as u16)];
    assert!(selector.active, "{label}");
    assert_eq!(
        selector.kind,
        StateKind::Switch { case: selected },
        "{label}"
    );
    assert_eq!(
        root.states
            .get(&(id("rotation") as u16))
            .is_some_and(|state| state.active),
        selected.is_none(),
        "{label}"
    );
    let stage_id = id("stage");
    let stage_value = Value::Integer(stage as i64);
    assert_eq!(root.variables[&stage_id], stage_value, "{label}");
    assert_eq!(snapshot.variables[&stage_id], Value::Null, "{label}");
    assert_eq!(
        snapshot.resolved_bindings[&(0, stage_id)],
        stage_value,
        "{label}"
    );
    let sources = &snapshot.bindings[&(0, stage_id)];
    assert_eq!(sources.len(), 1, "{label}");
    assert_eq!(
        (sources[0].instance, sources[0].raw_state),
        (1, id("stage_stack") as u16),
        "{label}"
    );
    let round = scene.control_round().unwrap();
    assert_eq!(
        snapshot.resolved_bindings[&(0, id("current_point"))],
        Value::Entity(MAP_ENTITY_BIT | round.stages[stage].point.placeable),
        "{label}"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Control map and graphs"]
fn prepared_control_room_consumes_authored_stage_rules() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/control-room-stage-rules-v1.json"
    )))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let round_contract: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/control-round-v1.json"
    )))
    .unwrap();
    let publication = &round_contract["expected"];
    let scores = &publication["score_hud"];
    let owner = &publication["owner_publication"];
    let round_number = &publication["round_number_publication"];
    let current_point_stack = publication["current_point"]["stack_state"]
        .as_u64()
        .unwrap() as u16;
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(
            orpheus_core::parse_guid(input["map"].as_str().unwrap()).unwrap(),
            MODE_CONTROL,
            "Control",
            false,
            &[6, 6],
        )
        .unwrap();
    let names = registered_stage_names(&map);
    let rule = input["rule"].as_u64().unwrap() as u32;
    let default = orpheus_core::parse_guid(expected["default"].as_str().unwrap()).unwrap();
    assert_eq!(
        assets.graphs().mode_ruleset_value(MODE_CONTROL, 0, rule),
        Some(Value::Asset(default))
    );
    for case in input["cases"].as_array().unwrap() {
        let label = case["name"].as_str().unwrap();
        let rows = |source: &str| {
            case[source]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| crate::pvp_rules::SettingRow {
                    id: rule,
                    raw: row[0].as_u64().unwrap() as u32,
                    value_type: row[1].as_u64().unwrap() as u32,
                })
                .collect()
        };
        let rules = CustomModeRules {
            map_overrides: rows("map_overrides"),
            mode_overrides: rows("mode_overrides"),
        };
        let compatibility_stage = case["compatibility_stage"]
            .as_u64()
            .map(|value| value as usize);
        let mut map = map.clone();
        map.capture_course
            .as_mut()
            .unwrap()
            .control
            .as_mut()
            .unwrap()
            .rules
            .fixed_stage = compatibility_stage;
        let direct_prepare = case["direct_prepare"].as_bool().unwrap_or(false);
        let mut scene = if direct_prepare {
            assets.prepare_custom(map, 0, START_IMMEDIATELY)
        } else {
            assets.prepare_custom_room(map, 0, &rules)
        }
        .unwrap_or_else(|error| panic!("{label}: {error}"));
        let round = scene.control_round().unwrap();
        let stage = round.stage();
        let selected = case["selected"].as_u64().map(|value| value as usize);
        let fixed_stage = if direct_prepare {
            compatibility_stage
        } else {
            selected
        };
        assert_eq!(round.fixed_stage, fixed_stage, "{label}");
        assert_eq!(
            stage,
            fixed_stage.unwrap_or(round.stage_order[0]),
            "{label}"
        );
        let stage_order = round.stage_order.clone();

        assert_stage_selection(&scene, expected, stage, selected, label);
        scene.advance_custom_mode(Duration::ZERO, [6, 6]).unwrap();
        let setup_at = ASSEMBLY_TIME.as_secs_f64();
        advance(&mut scene, setup_at, &[]);
        let round = scene.control_round().unwrap();
        assert_eq!(round.phase, MatchPhase::Setup, "{label}");
        assert_eq!(round.stage(), stage, "{label}");
        assert_stage_selection(&scene, expected, stage, selected, label);
        if direct_prepare {
            continue;
        }

        let start = |scene: &PreparedScene, entity, team, at: f64| {
            let mut viewer = WorldDelivery::new(entity);
            viewer
                .start(
                    scene,
                    &PlayerAppearance {
                        entity,
                        team,
                        slot: 0,
                        card: &PlayerCard::default(),
                    },
                    FIRST_TICK + (at * 64.0) as u32,
                )
                .unwrap();
            viewer
        };
        let mut first = start(&scene, OWNER, 0, setup_at);
        deliver(&mut first, &scene, 0, setup_at);
        let old_point = assert_current_point(&first, &scene, current_point_stack);
        assert_round_number(&first, round_number, "initial");

        let unlock_at = round.deadline;
        advance(&mut scene, unlock_at, &[]);
        let battle_at = scene.control_round().unwrap().deadline;
        advance(&mut scene, battle_at, &[]);
        let round = scene.control_round().unwrap();
        assert_eq!(round.phase, MatchPhase::Active, "{label}");
        let target = &round.stages[stage].point;
        let capture_at = battle_at + target.capture_seconds / round.capture_scale + 0.1;
        let win_at = capture_at + 120.0 / round.score_scale + 0.5;
        let attacker = ActorSample::living(0x100, 0, target.position);
        advance(&mut scene, capture_at, &[attacker]);
        deliver(&mut first, &scene, 0, capture_at);
        assert_owner(&first, owner, 0);

        advance(&mut scene, win_at, &[]);
        deliver(&mut first, &scene, 0, win_at);
        let round = scene.control_round().unwrap();
        assert_eq!(round.phase, MatchPhase::RoundEnd, "{label}");
        assert_eq!(round.round_winner, Some(0), "{label}");
        assert_eq!(
            assert_current_point(&first, &scene, current_point_stack),
            old_point
        );
        assert_round_number(&first, round_number, "initial");
        assert_score_hud(
            &first,
            scores,
            &scores["ordinary_round_wins"],
            &scores["ordinary_round_percent"],
        );

        let summary_at = round.deadline;
        advance(&mut scene, summary_at, &[]);
        let next_setup_at = scene.control_round().unwrap().deadline;
        let acknowledged = first.mode.delivered();
        advance(&mut scene, next_setup_at, &[]);
        let round = scene.control_round().unwrap();
        let next_stage = fixed_stage.unwrap_or(stage_order[1]);
        assert_eq!(round.round_index, 1, "{label}");
        assert_eq!(round.phase, MatchPhase::Setup, "{label}");
        assert_eq!(round.fixed_stage, fixed_stage, "{label}");
        assert_eq!(round.stage_order, stage_order, "{label}");
        assert_eq!(round.stage(), next_stage, "{label}");
        assert_eq!(round.round_winner, None, "{label}");
        assert_eq!(round.owner, -1, "{label}");
        assert_eq!(round.progress, 0.0, "{label}");
        assert_stage_selection(&scene, expected, next_stage, selected, label);

        deliver(&mut first, &scene, 0, next_setup_at);
        assert!(first.mode.delivered() > acknowledged, "{label}");
        let point = assert_current_point(&first, &scene, current_point_stack);
        assert_eq!(
            point != old_point,
            case["second_round_point_changes"].as_bool().unwrap(),
            "{label}"
        );
        let mut late = start(&scene, OWNER + 1, 1, next_setup_at);
        deliver(&mut late, &scene, 1, next_setup_at);
        for (team, viewer) in [&first, &late].into_iter().enumerate() {
            assert_eq!(
                assert_current_point(viewer, &scene, current_point_stack),
                point
            );
            assert_stage_hud(
                viewer,
                &publication["stage_hud"],
                &names,
                next_stage,
                "setup",
            );
            assert_round_number(viewer, round_number, "after_intermission_wait");
            assert_owner(viewer, owner, owner["neutral"].as_i64().unwrap());
            assert_score_hud(
                viewer,
                scores,
                &scores["ordinary_round_wins"],
                &scores["fresh_round_percent"],
            );
            assert_viewer_wins(viewer, &scores["ordinary_viewer_wins"][team]);
        }
    }
}
