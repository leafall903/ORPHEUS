use super::{
    payload::{cart_visible_feet, flush, send},
    *,
};
use crate::{
    game_combat::PlayerBodyState,
    game_content::MapCatalog,
    mover_settings::SOLDIER_BODY,
    pvp_mode::{PvpObjectiveRuntime, START_IMMEDIATELY},
    room_primitives::{MAP_ENTITY_BIT, SPECTATOR_TEAM},
    script_wire::Value as ScriptValue,
    vitals::Death,
};

fn step_room(scene: &mut PreparedScene, frame: u32, now: Duration) {
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, frame, now).unwrap();
    scene.advance_custom_mode(now, [1, 1]).unwrap();
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 timed objectives and tagged spawn placements"]
fn prepared_timed_player_deaths_respawn_at_the_mode_selected_placement() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-respawn-candidates-v1.json"
    ))
    .unwrap();
    let expected = &contract["expected"]["ordinary_death"];
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let card = PlayerCard::default();
    let viewers = std::array::from_fn::<_, 4, _>(|index| PlayerAppearance {
        entity: OWNER + ((index as u32 + 1) << 8),
        slot: (index % 2) as i8,
        team: (index % 2) as u8,
        card: &card,
    });

    for case in contract["input"]["cases"].as_array().unwrap() {
        let guid = |key| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
        let map = catalog
            .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
            .unwrap();
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        for seconds in [0, 30, 75] {
            step_room(
                &mut scene,
                FIRST_TICK + seconds as u32,
                Duration::from_secs(seconds),
            );
        }
        let (frame, capture_time) = complete_first_objective(&mut scene, &assets);
        let current: [Vec<u32>; 2] = serde_json::from_value(case["next_section"].clone()).unwrap();
        let delay = scene
            .simulation()
            .player_respawn_delay(scene.map().mode_guid)
            .expect("timed mode config has a player respawn deadline");
        let hero = scene.heroes().get(SOLDIER).unwrap().clone();
        let mut players = viewers.each_ref().map(|viewer| {
            let mut world = WorldDelivery::new(viewer.entity);
            world.start(&scene, viewer, frame).unwrap();
            world.created.insert(viewer.entity);
            world
        });
        for (world, viewer) in players.iter_mut().zip(&viewers) {
            world
                .switch(
                    &mut scene,
                    viewer,
                    frame,
                    RETAIL_QUANTA,
                    viewer.entity | 1,
                    (&hero, SkinTheme::default()),
                )
                .unwrap();
            let body = world.active_body_id().unwrap_or_else(|| {
                panic!(
                    "{} team {}: controller {:08X} failed body admission before the respawn test",
                    scene.map().name,
                    viewer.team,
                    viewer.entity
                )
            });
            assert!(scene.simulation().player_body(body).unwrap().alive());
        }
        let tick = frame + (delay.as_millis() / u128::from(crate::script_runtime::FRAME_MS)) as u32;
        let due = capture_time + delay;
        for world in &players {
            let dead = world.active_body_id().unwrap();
            let (_, damage, _) = scene
                .simulation_mut()
                .damage_player_body_by_wire(
                    dead,
                    f64::MAX,
                    Death {
                        time: capture_time.as_secs_f64(),
                        frame,
                        killer: 0,
                    },
                    None,
                )
                .unwrap();
            assert!(damage.killed);
            scene.simulation_mut().schedule_player_respawn(dead, due);
        }
        step_room(&mut scene, tick, due);
        let mut previous = [None; 2];
        for (world, viewer) in players.iter_mut().zip(&viewers) {
            let team = usize::from(viewer.team);
            let dead = world.active_body_id().unwrap();
            world
                .advance_player_respawn(
                    &mut scene,
                    viewer,
                    tick,
                    RETAIL_QUANTA,
                    due - Duration::from_nanos(1),
                )
                .unwrap();
            assert_eq!(
                world.active_body_id() == Some(dead),
                expected["preserves_existing_deadline"].as_bool().unwrap(),
            );
            world
                .advance_player_respawn(&mut scene, viewer, tick, RETAIL_QUANTA, due)
                .unwrap();
            let fresh = world.active_body_id().unwrap();
            assert!(
                fresh.generation > dead.generation,
                "{} team {team}: controller {:08X} did not replace the dead body at the deadline",
                scene.map().name,
                viewer.entity
            );
            let pose = scene.simulation().player_body(fresh).unwrap().mover.pose();
            let mut matching_placements = current[team].iter().copied().filter(|id| {
                let spawn = scene.map().spawn_placements[id].spawn;
                let yaw = (spawn.yaw * 65536.0 / 360.0).round_ties_even() as i32;
                pose.yaw == yaw
                    && pose
                        .position
                        .into_iter()
                        .zip(spawn.position)
                        .all(|(actual, authored)| (actual - authored).abs() < 0.002)
            });
            let selected = matching_placements.next();
            assert_eq!(
                selected.is_some(),
                expected["uses_current_team_placement_pose"]
                    .as_bool()
                    .unwrap(),
                "{} team {team}: {pose:?}",
                scene.map().name,
            );
            // Some distinct authored markers share a pose. The replacement
            // body's pose can identify the selected marker only when unique.
            let unambiguous = selected.filter(|_| matching_placements.next().is_none());
            if let (Some(first), Some(second)) = (previous[team], unambiguous) {
                assert_eq!(
                    first != second,
                    expected["distinct_unambiguous_placements_within_history_window"]
                        .as_bool()
                        .unwrap(),
                );
            }
            previous[team] = unambiguous;
            world
                .advance_player_respawn(&mut scene, viewer, tick, RETAIL_QUANTA, due)
                .unwrap();
            assert_eq!(
                scene.simulation().player_body(dead).is_none()
                    && world.active_body_id() == Some(fresh),
                expected["retires_previous_body_once"].as_bool().unwrap(),
            );
        }
    }
}

fn complete_first_objective(scene: &mut PreparedScene, assets: &SceneAssets) -> (u32, Duration) {
    if let Some(capture) = scene.capture_round() {
        let point = capture.current();
        let feet = scene
            .map()
            .objectives
            .iter()
            .find(|row| row.placeable == Some(point.spec.placeable))
            .unwrap()
            .capture_boxes[0][4..7]
            .try_into()
            .unwrap();
        let captured = 76 + point.spec.capture_seconds.ceil() as u64;
        spawn_attacker(scene, feet);
        for seconds in [76, captured] {
            step_room(
                scene,
                FIRST_TICK + seconds as u32,
                Duration::from_secs(seconds),
            );
        }
        return (FIRST_TICK + captured as u32, Duration::from_secs(captured));
    }

    let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("missing Escort round");
    };
    let (distance, checkpoint) = round.checkpoints[0];
    round.mover.distance = distance - 0.01;
    round.mover.next_route_event = round
        .mover
        .track
        .nodes
        .iter()
        .position(|node| node.checkpoint == Some(checkpoint))
        .unwrap();
    let feet = cart_visible_feet(assets, scene, 2.0);
    spawn_attacker(scene, feet);
    let now = Duration::from_millis(75_032);
    step_room(scene, FIRST_TICK + 76, now - Duration::from_millis(16));
    let frame = FIRST_TICK + 77;
    step_room(scene, frame, now);
    assert_eq!(scene.payload_round().unwrap().stage, 1);
    (frame, now)
}

fn spawn_attacker(scene: &mut PreparedScene, feet: [f64; 3]) {
    let mover = scene
        .player_spawn_mover_at(SOLDIER_BODY, 1, feet, 0)
        .unwrap();
    let body = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    scene
        .simulation_mut()
        .spawn_player_body(PlayerBodyState::new(
            body, 1, 1, 1, SOLDIER, mover, None, FIRST_TICK, None,
        ))
        .unwrap();
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 timed objectives and tagged spawn placements"]
fn prepared_timed_spawn_candidates_follow_the_selected_objective_and_reliable_delivery() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-respawn-candidates-v1.json"
    ))
    .unwrap();
    let id = contract["expected"]["shared_variable"].as_u64().unwrap() as u32;
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let card = PlayerCard::default();
    let start_frame = FIRST_TICK;

    for case in contract["input"]["cases"].as_array().unwrap() {
        let guid = |key| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
        let map = catalog
            .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
            .unwrap();
        let markers = |section: &str| -> [Vec<u32>; 2] {
            let candidates: [Vec<u32>; 2] = serde_json::from_value(case[section].clone()).unwrap();
            candidates.map(|team| team.into_iter().map(|id| MAP_ENTITY_BIT | id).collect())
        };
        let initial = markers("waiting");
        let next = markers("next_section");
        let expected = |teams: &[Vec<u32>; 2]| {
            ScriptValue::Array(
                teams
                    .iter()
                    .map(|team| {
                        ScriptValue::Array(team.iter().copied().map(ScriptValue::Entity).collect())
                    })
                    .collect(),
            )
        };
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        assert_eq!(
            scene
                .simulation()
                .timed_objectives()
                .unwrap()
                .spawn_candidates
                .as_ref(),
            Some(&initial)
        );
        let join = |scene: &PreparedScene, owner, team, frame| {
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
                    frame,
                )
                .unwrap();
            world
        };
        let queue = |world: &mut WorldDelivery, scene: &PreparedScene, frame, team, now| {
            world.present(scene, frame).unwrap();
            world
                .queue_custom_mode_presentation(scene, frame, team, now)
                .unwrap();
        };
        let hold_marker = |world: &mut WorldDelivery, entity| {
            let marker = world
                .ready()
                .into_iter()
                .find(|ready| ready.record.update.entity == entity)
                .unwrap();
            let record = marker.tracked();
            world.sent(&[marker.index]);
            record
        };
        let mode_has = |world: &WorldDelivery, candidates: &ScriptValue| {
            world
                .payload_mode_view
                .as_ref()
                .and_then(|view| view.entity_variables().get(&id))
                == Some(candidates)
        };
        let mut player = join(&scene, OWNER, 1, start_frame);
        let initial_marker = initial[0][0];
        let next_marker = *next
            .iter()
            .flatten()
            .find(|id| !initial.iter().any(|team| team.contains(id)))
            .unwrap();
        let held_initial = hold_marker(&mut player, initial_marker);
        let held_next = hold_marker(&mut player, next_marker);
        flush(&mut player);
        for _ in 0..24 {
            queue(&mut player, &scene, start_frame, 1, Duration::ZERO);
            flush(&mut player);
        }
        assert_eq!(player.mode.latest_data(), 0);
        assert!(!player.identity_ready(initial_marker));
        player.acknowledge(outcome(held_initial, true), Duration::ZERO);
        queue(&mut player, &scene, start_frame, 1, Duration::ZERO);
        let full = send(&mut player, GAME_MODE_ENTITY);
        let mut chunk = BitReader::new(full.update.chunk.as_ref().unwrap().as_bytes());
        assert_eq!(
            chunk.w_u32().unwrap(),
            contract["expected"]["initial_frame_base"].as_u64().unwrap() as u32
        );
        assert!(mode_has(&player, &expected(&initial)));
        player.acknowledge(outcome(full, true), Duration::ZERO);

        for seconds in [0, 30, 75] {
            let now = Duration::from_secs(seconds);
            let frame = FIRST_TICK + seconds as u32;
            step_room(&mut scene, frame, now);
            for _ in 0..24 {
                queue(&mut player, &scene, frame, 1, now);
                flush(&mut player);
            }
        }

        let (section_frame, now) = complete_first_objective(&mut scene, &assets);
        assert_eq!(
            scene
                .simulation()
                .timed_objectives()
                .unwrap()
                .spawn_candidates
                .as_ref(),
            Some(&next)
        );

        for _ in 0..24 {
            queue(&mut player, &scene, section_frame, 1, now);
            flush(&mut player);
        }
        assert!(mode_has(&player, &expected(&initial)));
        assert!(!player.identity_ready(next_marker));
        player.acknowledge(outcome(held_next, true), now);
        for _ in 0..24 {
            queue(&mut player, &scene, section_frame, 1, now);
            if mode_has(&player, &expected(&next)) {
                break;
            }
            flush(&mut player);
        }
        assert!(mode_has(&player, &expected(&next)));
        let baseline = player.mode.delivered();
        let delta = send(&mut player, GAME_MODE_ENTITY);
        let mut chunk = BitReader::new(delta.update.chunk.as_ref().unwrap().as_bytes());
        assert_eq!(chunk.w_u32().unwrap(), baseline + 1);
        player.acknowledge(outcome(Arc::clone(&delta), false), now);
        let retry = send(&mut player, GAME_MODE_ENTITY);
        assert!(Arc::ptr_eq(&delta, &retry));
        player.acknowledge(outcome(retry, true), now);

        let mut late = join(&scene, OWNER + 1, SPECTATOR_TEAM, section_frame);
        for _ in 0..24 {
            queue(&mut late, &scene, section_frame, SPECTATOR_TEAM, now);
            flush(&mut late);
        }
        assert!(mode_has(&late, &expected(&next)));
    }
}
