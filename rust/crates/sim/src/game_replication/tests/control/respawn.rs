use super::*;
use crate::{game_clock::TICK_PERIOD, vitals::Death};

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 Control submaps and player bodies"]
fn prepared_deaths_use_the_rotated_team_selector() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/control-spawn-candidates-v1.json"
    )))
    .unwrap();
    let input = &contract["input"]["ordinary_death"];
    let guid = |key| orpheus_core::parse_guid(input[key].as_str().unwrap()).unwrap();
    let expected = &contract["expected"]["ordinary_death"];
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(guid("map"), guid("mode"), "Control", false, &[6, 6])
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let initial = expected_spawn_candidates(&scene);
    for now in [0.0, 30.0, 60.0, 90.0] {
        advance(&mut scene, now, &[]);
    }
    // Rotate through the score and intermission instead of setting a stage by hand.
    let round = scene.control_round().unwrap();
    let target = &round.stages[round.stage()].point;
    let capture = 90.0 + target.capture_seconds / round.capture_scale + 0.1;
    let score = capture + 120.0 / round.score_scale + 0.5;
    let actor = ActorSample::living(0x100, 0, target.position);
    advance(&mut scene, capture, &[actor]);
    advance(&mut scene, score, &[]);
    let mut at = score;
    for _ in 0..4 {
        at = scene.control_round().unwrap().deadline;
        advance(&mut scene, at, &[]);
    }
    assert_eq!(scene.control_round().unwrap().phase, MatchPhase::Active);
    let current = expected_spawn_candidates(&scene);
    assert!(
        current
            .iter()
            .zip(initial)
            .all(|(now, old)| now.iter().all(|id| !old.contains(id)))
    );
    let now = Duration::from_secs_f64(at);
    let delay = scene
        .simulation()
        .player_respawn_delay(scene.map().mode_guid)
        .unwrap();
    let due = now + delay;
    let tick = |time: Duration| FIRST_TICK + (time.as_millis() / TICK_PERIOD.as_millis()) as u32;
    let hero = scene.heroes().get(SOLDIER).unwrap().clone();
    let card = PlayerCard::default();
    let mut players = Vec::new();
    for team in 0..2u8 {
        for slot in 0..input["players_per_team"].as_u64().unwrap() {
            let owner = crate::world::player_entity(players.len());
            let viewer = PlayerAppearance {
                entity: owner,
                slot: slot as i8,
                team,
                card: &card,
            };
            let mut world = WorldDelivery::new(owner);
            world.start(&scene, &viewer, tick(now)).unwrap();
            world.created.insert(owner);
            world
                .switch(
                    &mut scene,
                    &viewer,
                    tick(now),
                    RETAIL_QUANTA,
                    owner | 1,
                    (&hero, SkinTheme::default()),
                )
                .unwrap();
            let id = world.active_body_id().unwrap();
            assert!(
                scene
                    .simulation_mut()
                    .select_respawn_placement(id, tick(now))
                    .unwrap()
                    .is_none()
            );
            players.push((world, viewer, id));
        }
    }
    for (_, _, id) in &players {
        let (_, damage, _) = scene
            .simulation_mut()
            .damage_player_body_by_wire(
                *id,
                f64::MAX,
                Death {
                    time: at,
                    frame: tick(now),
                    killer: 0,
                },
                None,
            )
            .unwrap();
        assert!(damage.killed);
        scene.simulation_mut().schedule_player_respawn(*id, due);
    }
    advance(&mut scene, due.as_secs_f64(), &[]);
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, tick(due), due).unwrap();
    let mut previous = [None; 2];
    for (mut world, viewer, dead) in players {
        let team = usize::from(viewer.team);
        world
            .advance_player_respawn(
                &mut scene,
                &viewer,
                tick(due),
                RETAIL_QUANTA,
                due - Duration::from_nanos(1),
            )
            .unwrap();
        assert_eq!(world.active_body_id(), Some(dead));
        world
            .advance_player_respawn(&mut scene, &viewer, tick(due), RETAIL_QUANTA, due)
            .unwrap();
        let fresh = world.active_body_id().unwrap();
        assert!(fresh.generation > dead.generation);
        let pose = scene.simulation().player_body(fresh).unwrap().mover.pose();
        let snapshot = scene.simulation().control_mode_snapshot().unwrap();
        let selector =
            orpheus_core::parse_guid(expected["selector"].as_str().unwrap()).unwrap() as u32;
        let mut selectors = snapshot
            .instances
            .values()
            .filter(|row| row.graph == selector);
        let vm = selectors.next().expect("mounted spawn selector");
        assert!(selectors.next().is_none());
        let target = expected["controller_local"].as_u64().unwrap() as u32;
        assert_eq!(
            vm.variables.get(&target),
            Some(&Value::Entity(viewer.entity))
        );
        let selected = expected["placement_locals"][team].as_u64().unwrap() as u32;
        let Some(&Value::Entity(marker)) = vm.variables.get(&selected) else {
            panic!("selector omitted the placement for team {team}");
        };
        assert!(current[team].contains(&marker));
        let spawn = scene.map().spawn_placements[&(marker & !MAP_ENTITY_BIT)].spawn;
        let matches = pose.yaw == (spawn.yaw * 65536.0 / 360.0).round_ties_even() as i32
            && pose
                .position
                .into_iter()
                .zip(spawn.position)
                .all(|(a, b)| (a - b).abs() < 0.002);
        assert_eq!(
            matches,
            expected["current_team_pose"].as_bool().unwrap(),
            "{team}: {pose:?}"
        );
        if let Some(first) = previous[team] {
            assert_eq!(
                first != marker,
                expected["avoid_recent_marker"].as_bool().unwrap()
            );
        }
        previous[team] = Some(marker);
        world
            .advance_player_respawn(&mut scene, &viewer, tick(due), RETAIL_QUANTA, due)
            .unwrap();
        assert_eq!(world.active_body_id(), Some(fresh));
        assert!(scene.simulation().player_body(dead).is_none());
    }
}
