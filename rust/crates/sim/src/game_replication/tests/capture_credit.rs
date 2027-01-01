use super::*;
use crate::{
    pvp_mode::{AssaultRound, MatchPhase, PvpObjectiveRuntime, START_IMMEDIATELY},
    script_init::RoomMessage,
    script_player::OwnerBodySpawn,
    script_wire::{Value as ScriptValue, Variables},
    world::GAME_MODE_ENTITY,
};

fn capture(scene: &PreparedScene) -> &AssaultRound {
    match scene.simulation().pvp_objective().unwrap() {
        PvpObjectiveRuntime::Assault(round) => round,
        PvpObjectiveRuntime::Hybrid(round) => &round.capture,
        _ => panic!("expected a timed capture course"),
    }
}

fn step(scene: &mut PreparedScene, frame: u32, now: Duration) {
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, frame, now).unwrap();
}

fn advance_body(scene: &mut PreparedScene, id: BodyId, frame: u32) {
    let body = scene.simulation_mut().player_body_mut(id).unwrap();
    body.runtime
        .as_mut()
        .unwrap()
        .advance(
            Command {
                frame,
                ..Command::default()
            },
            &body.mover,
            BodyStep::UnposedTimer,
        )
        .unwrap();
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 timed objectives and native player body graphs"]
fn prepared_timed_capture_completion_notifies_only_the_capturing_bodies() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-point-completion-credit-v1.json"
    ))
    .unwrap();
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let _root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let hero = assets.heroes().get(SOLDIER).unwrap();
    let body_graph = guid(&fixture["body_graph"]) as u32;
    let description = fixture["description_variable"].as_u64().unwrap() as u32;
    let points = fixture["points_variable"].as_u64().unwrap() as u32;
    let award = guid(&fixture["award"]);
    let distinct = guid(&fixture["distinct_credit_award"]);
    let expected_points = fixture["points"].as_f64().unwrap();
    let read = |scene: &PreparedScene, id: BodyId| {
        let snapshot = scene
            .simulation()
            .player_body(id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap();
        let vars = &snapshot
            .instances
            .values()
            .find(|instance| instance.graph == body_graph)
            .expect("authored body credit graph must be mounted")
            .variables;
        let points = match vars.get(&points) {
            Some(ScriptValue::Float(n)) => Some(*n),
            Some(ScriptValue::Integer(n)) => Some(*n as f64),
            _ => None,
        };
        (points, vars.get(&description).cloned())
    };
    let expected = |label| (Some(expected_points), Some(ScriptValue::Asset(label)));
    let spawn = |scene: &mut PreparedScene, slot, team, feet, frame| {
        let controller = crate::world::player_entity(usize::from(slot));
        let id = BodyId {
            entity: controller | 1,
            generation: 1,
        };
        let mover = scene
            .player_spawn_mover_at(hero.body, team, feet, 0)
            .unwrap();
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
        assert!(runtime.is_some());
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                id, controller, slot, team, SOLDIER, mover, runtime, frame, None,
            ))
            .unwrap();
        id
    };
    for case in fixture["cases"].as_array().unwrap() {
        let map = catalog
            .game_map(
                guid(&case["map"]),
                guid(&case["mode"]),
                case["mode_name"].as_str().unwrap(),
                false,
                &[6, 6],
            )
            .unwrap();
        let mut points: Vec<_> = map
            .objectives
            .iter()
            .filter(|point| point.kind == "point")
            .collect();
        points.sort_by_key(|point| point.objective);
        let centres: Vec<[f64; 3]> = points
            .iter()
            .map(|point| point.capture_boxes[0][4..7].try_into().unwrap())
            .collect();
        assert_eq!(centres.len() as u64, case["points"].as_u64().unwrap());
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let mut frame = FIRST_TICK + 1;
        step(&mut scene, frame, Duration::ZERO);
        frame += 1;
        step(&mut scene, frame, crate::pvp_rules::ASSEMBLY_TIME);
        let mut now = Duration::from_secs_f64(capture(&scene).deadline);
        frame += 1;
        step(&mut scene, frame, now);
        assert_eq!(capture(&scene).phase, MatchPhase::Active);

        let mut far = centres[0];
        far[0] += fixture["unlisted_distance_metres"].as_f64().unwrap();
        let first = spawn(&mut scene, 0, 1, centres[0], frame);
        let second = spawn(&mut scene, 1, 1, centres[0], frame);
        let next = spawn(
            &mut scene,
            2,
            1,
            centres.get(1).copied().unwrap_or(far),
            frame,
        );
        let defender = spawn(&mut scene, 3, 0, far, frame);
        let initial = [first, second, next, defender].map(|id| read(&scene, id));
        assert!(initial.iter().all(|vars| *vars != expected(award)));

        now += Duration::from_secs_f64(capture(&scene).current().spec.capture_seconds + 1.0);
        frame += 1;
        step(&mut scene, frame, now);
        assert_eq!(capture(&scene).captured, 1);
        assert_eq!(
            [first, second, next, defender].map(|id| read(&scene, id)),
            initial
        );
        frame += 1;
        for id in [first, second, next, defender] {
            advance_body(&mut scene, id, frame);
        }
        assert_eq!(read(&scene, first), expected(award));
        assert_eq!(read(&scene, second), expected(award));
        assert_eq!(read(&scene, next), initial[2]);
        assert_eq!(read(&scene, defender), initial[3]);
        let late = spawn(&mut scene, 4, 1, far, frame);
        let late_initial = read(&scene, late);
        assert_ne!(late_initial, expected(award));

        let control = RoomMessage {
            id: guid(&fixture["distinct_credit_message"]),
            parameters: Variables::new(),
        };
        scene
            .simulation_mut()
            .player_body_mut(first)
            .unwrap()
            .runtime
            .as_mut()
            .unwrap()
            .receive_authored_room_message(GAME_MODE_ENTITY, control, None)
            .unwrap();
        frame += 1;
        advance_body(&mut scene, first, frame);
        assert_eq!(read(&scene, first), expected(distinct));
        if centres.len() == 2 {
            now += Duration::from_secs_f64(capture(&scene).current().spec.capture_seconds + 1.0);
        }
        frame += 1;
        step(&mut scene, frame, now);
        assert_eq!(capture(&scene).captured, centres.len());
        frame += 1;
        for id in [first, second, next, defender, late] {
            advance_body(&mut scene, id, frame);
        }
        assert_eq!(read(&scene, first), expected(distinct));
        assert_eq!(read(&scene, second), expected(award));
        assert_eq!(read(&scene, defender), initial[3]);
        assert_eq!(read(&scene, late), late_initial);
        assert_eq!(
            read(&scene, next),
            if centres.len() == 2 {
                expected(award)
            } else {
                initial[2].clone()
            }
        );
    }
}
