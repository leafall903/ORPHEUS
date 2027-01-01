use super::*;
use crate::{vitals::Death, world::player_entity};

fn sample_room(scene: &mut PreparedScene, at: f64, tick: &mut u32) {
    let now = Duration::from_secs_f64(at);
    *tick = (*tick + 1).max(FIRST_TICK + (at * 64.0) as u32);
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, *tick, now).unwrap();
    scene.advance_custom_mode(now, [1, 1]).unwrap();
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 Control map and mode graph"]
fn prepared_control_recapture_uses_live_room_roster() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/control-live-roster-v1.json"
    )))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let stage = input["fixed_stage"].as_u64().unwrap() as usize;
    let inactive = input["inactive_stage"].as_u64().unwrap() as usize;
    let capture_scale = input["capture_scale"].as_f64().unwrap();
    let score_scale = input["score_scale"].as_f64().unwrap();
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map_guid = orpheus_core::parse_guid(input["map"].as_str().unwrap()).unwrap();
    let mut map = catalog
        .game_map(map_guid, MODE_CONTROL, "Control", false, &[6, 6])
        .unwrap();
    let center = |stage: usize| {
        map.objectives[stage].capture_boxes[0][4..7]
            .try_into()
            .unwrap()
    };
    let point = center(stage);
    let other_point = center(inactive);
    let rules = &mut map
        .capture_course
        .as_mut()
        .unwrap()
        .control
        .as_mut()
        .unwrap()
        .rules;
    rules.fixed_stage = Some(stage);
    rules.capture_scale_bits = Some((capture_scale as f32).to_bits());
    rules.score_scale_bits = Some((score_scale as f32).to_bits());
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let card = PlayerCard::default();
    let appearance = PlayerAppearance {
        entity: player_entity(0),
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut viewer = WorldDelivery::new(appearance.entity);
    let mut tick = FIRST_TICK;
    viewer.start(&scene, &appearance, tick).unwrap();
    flush(&mut viewer);
    let opening = input["opening"].as_array().unwrap();
    for (sample, at) in opening.iter().enumerate() {
        let at = at.as_f64().unwrap();
        sample_room(&mut scene, at, &mut tick);
        deliver(&mut viewer, &scene, 0, at);
        let round = scene.control_round().unwrap();
        assert!(round.occupancy.team0.is_empty());
        assert!(round.occupancy.team1.is_empty());
        if sample == 0 {
            assert_ne!(round.phase, MatchPhase::Active);
        }
    }
    let round = scene.control_round().unwrap();
    assert_eq!(round.phase, MatchPhase::Active);
    assert_eq!(round.stage(), stage);
    assert_eq!(round.capture_scale, capture_scale);
    assert_eq!(round.score_scale, score_scale);
    assert!(round.stages[stage].point.zone.contains(point));
    assert!(round.stages[inactive].point.zone.contains(other_point));
    assert!(!round.stages[stage].point.zone.contains(other_point));

    let [team0, team1, dead] = [0, 1, 2].map(|slot| BodyId {
        entity: player_entity(slot) | 1,
        generation: 1,
    });
    for (id, slot, team, start) in [
        (team0, 0, 0, other_point),
        (team1, 1, 1, other_point),
        (dead, 2, 0, point),
    ] {
        scene
            .simulation_mut()
            .spawn_player_body(fixture_player_state(
                id,
                player_entity(slot),
                slot as u8,
                team,
                start,
                200.0,
                false,
            ))
            .unwrap();
    }
    let (_, damage, _) = scene
        .simulation_mut()
        .damage_player_body_by_wire(
            dead,
            1000.0,
            Death {
                time: opening.last().unwrap().as_f64().unwrap(),
                frame: tick,
                killer: 0,
            },
            None,
        )
        .unwrap();
    assert!(damage.killed);

    let bodies = [team0, team1];
    let saved = expected["stored_overtime_score"].as_f64().unwrap();
    for (sample, step) in contract["steps"].as_array().unwrap().iter().enumerate() {
        let at = step["time"].as_f64().unwrap();
        let inside: [bool; 2] = serde_json::from_value(step["inside"].clone()).unwrap();
        for (body, inside) in bodies.into_iter().zip(inside) {
            let position = if inside { point } else { other_point };
            let player = scene.simulation_mut().player_body_mut(body).unwrap();
            assert!(player.alive());
            player.mover = mover_at(position);
        }
        sample_room(&mut scene, at, &mut tick);
        let round = scene.control_round().unwrap();
        if sample == 0 {
            let corpse = scene.simulation().player_body(dead).unwrap();
            assert!(!corpse.alive());
            assert!(
                round.stages[stage]
                    .point
                    .zone
                    .contains(corpse.mover.pose().position)
            );
        }
        assert_eq!(round.stage(), stage);
        let winner = step["winner"].as_u64();
        assert_eq!(round.round_winner.map(u64::from), winner, "{at}");
        if winner.is_some() {
            assert!(round.occupancy.team0.is_empty());
            assert!(round.occupancy.team1.is_empty());
        } else {
            for (team, actual) in [&round.occupancy.team0, &round.occupancy.team1]
                .into_iter()
                .enumerate()
            {
                let expected = inside[team].then_some(bodies[team].entity);
                assert_eq!(actual.as_slice(), expected.as_slice(), "{at}: team {team}");
            }
        }
        assert_eq!(round.contested, inside == [true, true], "{at}");
        if let Some(overtime) = step["overtime"].as_bool() {
            assert_eq!(round.overtime, overtime, "{at}");
        }
        if let Some(stored) = step["stored_scores"].as_array() {
            for team in stored {
                assert!(
                    (round.scores[team.as_u64().unwrap() as usize] - saved).abs() < 0.001,
                    "{at}"
                );
            }
        }
        if let Some(owner) = step["owner"].as_i64() {
            assert_eq!(i64::from(round.owner), owner, "{at}");
            deliver(&mut viewer, &scene, 0, at);
            assert_owner(&viewer, &expected["owner_publication"], owner);
        }
        if let Some(owner) = step["late_owner"].as_i64() {
            let late_appearance = PlayerAppearance {
                entity: player_entity(3),
                slot: 3,
                team: 1,
                card: &card,
            };
            let mut late = WorldDelivery::new(late_appearance.entity);
            late.start(&scene, &late_appearance, tick).unwrap();
            deliver(&mut late, &scene, 1, at);
            for world in [&viewer, &late] {
                assert_owner(world, &expected["owner_publication"], owner);
                assert_score_hud(
                    world,
                    &expected["score_hud"],
                    &expected["score_hud"]["initial_wins"],
                    &serde_json::json!([saved, saved]),
                );
                assert_progress(
                    world,
                    expected["hud_overtime_progress"].as_f64().unwrap(),
                    expected["hud_goal"].as_i64().unwrap(),
                );
            }
        }
    }
}
