mod live_roster;

use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 Control map and mode graph"]
fn prepared_control_recaptures_at_saved_ninety_nine() {
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/control-round-v1.json"
    ))
    .unwrap();
    let case = &contract["vm_recapture"];
    let mut map = catalog
        .game_map(
            0x0800_0000_0000_04b7,
            MODE_CONTROL,
            "Control",
            false,
            &[6, 6],
        )
        .unwrap();
    let rules = &mut map
        .capture_course
        .as_mut()
        .unwrap()
        .control
        .as_mut()
        .unwrap()
        .rules;
    rules.fixed_stage = Some(2);
    rules.capture_scale_bits = Some((case["capture_scale"].as_f64().unwrap() as f32).to_bits());
    rules.score_scale_bits = Some((case["score_scale"].as_f64().unwrap() as f32).to_bits());
    let position = map.objectives[2].capture_boxes[0][4..7].try_into().unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let card = PlayerCard::default();
    let appearance = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut viewer = WorldDelivery::new(OWNER);
    viewer.start(&scene, &appearance, FIRST_TICK).unwrap();
    flush(&mut viewer);
    for tick in case["opening_samples"].as_array().unwrap() {
        let at = tick.as_f64().unwrap();
        advance(&mut scene, at, &[]);
        deliver(&mut viewer, &scene, 0, at);
    }
    let initial = scene.control_round().unwrap();
    assert_eq!(initial.phase, MatchPhase::Active);
    assert_eq!(initial.stage(), 2);
    assert_eq!(
        initial.capture_scale,
        case["capture_scale"].as_f64().unwrap()
    );
    assert_eq!(initial.score_scale, case["score_scale"].as_f64().unwrap());
    let steps = case["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 14);
    for step in steps {
        let at = step["time"].as_f64().unwrap();
        let actors = step["teams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| {
                let team = value.as_u64().unwrap() as u8;
                ActorSample::living(0x100 + u32::from(team), team, position)
            })
            .collect::<Vec<_>>();
        advance(&mut scene, at, &actors);
        let round = scene.control_round().unwrap();
        assert_eq!(
            round.round_winner.map(u64::from),
            step["winner"].as_u64(),
            "{at}"
        );
        if let Some(expected) = step["contested"].as_bool() {
            assert_eq!(round.contested, expected, "{at}");
        }
        if let Some(expected) = step["overtime"].as_bool() {
            assert_eq!(
                round.overtime, expected,
                "{at}: owner {}, scores {:?}",
                round.owner, round.scores
            );
        }
        if let Some(owner) = step["owner"].as_i64() {
            assert_eq!(i64::from(round.owner), owner, "{at}");
            deliver(&mut viewer, &scene, 0, at);
            assert_owner(&viewer, &contract["expected"]["owner_publication"], owner);
        }
        if let Some(stored) = step["stored_scores"].as_array() {
            let saved = case["stored_overtime_score"].as_f64().unwrap();
            for index in stored {
                assert!(
                    (round.scores[index.as_u64().unwrap() as usize] - saved).abs() < 0.001,
                    "{at}"
                );
            }
            if stored.len() == 2 {
                let mut late = WorldDelivery::new(OWNER);
                late.start(&scene, &appearance, FIRST_TICK).unwrap();
                deliver(&mut late, &scene, 0, at);
                let scores = &contract["expected"]["score_hud"];
                for world in [&viewer, &late] {
                    assert_owner(
                        world,
                        &contract["expected"]["owner_publication"],
                        i64::from(round.owner),
                    );
                    assert_score_hud(
                        world,
                        scores,
                        &scores["initial_wins"],
                        &serde_json::json!([saved, saved]),
                    );
                    assert_progress(
                        world,
                        case["hud_overtime_progress"].as_f64().unwrap(),
                        case["hud_goal"].as_i64().unwrap(),
                    );
                }
            }
        }
    }
}
