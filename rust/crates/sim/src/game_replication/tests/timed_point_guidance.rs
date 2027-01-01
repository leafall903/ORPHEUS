use super::{
    payload::{flush, send},
    *,
};
use crate::{
    pvp_mode::{MatchPhase, START_IMMEDIATELY, presentation::POINT_GUIDANCE_INSTANCE},
    room_primitives::ActorSample,
    script_wire::Value as ScriptValue,
    world::GAME_MODE_ENTITY,
};

fn tick_at(now: Duration) -> u32 {
    FIRST_TICK + (now.as_millis() / u128::from(FRAME_MS)) as u32
}

fn step(scene: &mut PreparedScene, now: Duration, actors: &[ActorSample]) {
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    scene
        .simulation_mut()
        .pvp_objective_mut()
        .unwrap()
        .advance(now.as_secs_f64(), actors);
    scene
        .simulation_mut()
        .sync_timed_objective(tick_at(now), now)
        .unwrap();
    scene.advance_custom_mode(now, [1, 1]).unwrap();
}

fn queue(peer: &mut WorldDelivery, scene: &PreparedScene, team: u8, now: Duration) {
    peer.present(scene, tick_at(now)).unwrap();
    peer.queue_custom_mode_presentation(scene, tick_at(now), team, now)
        .unwrap();
}

fn settle(peer: &mut WorldDelivery, scene: &PreparedScene, team: u8, now: Duration) {
    for _ in 0..24 {
        queue(peer, scene, team, now);
        flush(peer);
    }
}

fn start_peer(scene: &PreparedScene, team: u8, entity: u32, now: Duration) -> WorldDelivery {
    let mut peer = WorldDelivery::new(entity);
    peer.start(
        scene,
        &PlayerAppearance {
            entity,
            slot: team as i8,
            team,
            card: &PlayerCard::default(),
        },
        tick_at(now),
    )
    .unwrap();
    flush(&mut peer);
    peer
}

fn join(scene: &PreparedScene, team: u8, entity: u32, now: Duration) -> WorldDelivery {
    let mut peer = start_peer(scene, team, entity, now);
    settle(&mut peer, scene, team, now);
    peer
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 timed mode and point placement graphs"]
fn prepared_timed_capture_rooms_run_authored_point_guidance() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-point-guidance-v1.json"
    ))
    .unwrap();
    let expected = &fixture["expected"];
    let parse =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let pulse = |point: &str| expected[point]["state"].as_u64().unwrap() as u16;
    let retired_lines: Vec<_> = expected["retired_lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(parse)
        .collect();
    let check_peer = |peer: &WorldDelivery, point, fresh| {
        let view = peer.payload_mode_view.as_ref().unwrap();
        let payload = view.state_payload(POINT_GUIDANCE_INSTANCE, pulse(point));
        if let Some(fresh) = fresh {
            let payload = payload.expect("received authored point guidance pulse");
            assert_eq!(payload.get("count"), Some(&ScriptValue::Integer(1)));
            assert_eq!(payload.get("fresh"), Some(&ScriptValue::Bool(fresh)));
        } else {
            assert!(payload.is_none());
        }
        assert!(
            peer.payload_cues
                .iter()
                .all(|cue| !retired_lines.contains(&u64::from(cue.line)))
        );
    };
    let check_vm = |scene: &PreparedScene, point, present| {
        let guidance = scene
            .simulation()
            .timed_objectives()
            .unwrap()
            .opening_guidance
            .as_ref()
            .unwrap();
        let state = guidance
            .pulses
            .iter()
            .find(|(state, _)| *state == pulse(point));
        assert_eq!(state.is_some(), present);
        if let Some((_, payload)) = state {
            assert_eq!(payload.get("count"), Some(&ScriptValue::Integer(1)));
        }
    };
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let wait = expected["wait_ms"].as_u64().unwrap();
    let before = Duration::from_millis((wait / FRAME_MS) * FRAME_MS);
    let due = Duration::from_millis(wait.div_ceil(FRAME_MS) * FRAME_MS);
    for room in fixture["input"]["rooms"].as_array().unwrap() {
        let map = catalog
            .game_map(
                parse(&room["map"]),
                parse(&room["mode"]),
                room["name"].as_str().unwrap(),
                false,
                &[6, 6],
            )
            .unwrap();
        let point = map
            .objectives
            .iter()
            .find(|row| row.kind == "point")
            .unwrap();
        let point_seconds = point.capture_seconds.unwrap();
        let actor = ActorSample::living(
            OWNER + 1,
            1,
            point.capture_boxes[0][4..7].try_into().unwrap(),
        );
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let guidance = scene
            .simulation()
            .timed_objectives()
            .unwrap()
            .opening_guidance
            .as_ref()
            .unwrap();
        let graph = assets.graphs().graph(guidance.graph).unwrap();
        let message = graph
            .nodes
            .iter()
            .find(|node| {
                node.class == "STUStatescriptEntryGameMessage"
                    && node.literal_game_message_id() == Some(parse(&expected["message"]))
            })
            .unwrap();
        assert_eq!(
            message
                .field("m_params[0].m_B5051BCE")
                .and_then(crate::script_graph::asset_guid),
            Some(parse(&expected["parameter_id"]))
        );
        for point in ["point_a", "point_b"] {
            let remote = expected[point]["remote"].as_u64().unwrap() as usize;
            assert_eq!(graph.remote_node(remote).unwrap().state, Some(pulse(point)));
        }
        step(&mut scene, Duration::ZERO, &[]);
        let setup = Duration::from_secs(30);
        step(&mut scene, setup, &[]);
        let mut attack = join(&scene, 1, OWNER, setup);
        let mut defense = join(&scene, 0, OWNER + 0x100, setup);
        let battle = Duration::from_secs(75);
        step(&mut scene, battle, &[]);
        assert_eq!(
            scene.simulation().pvp_objective().unwrap().phase(),
            MatchPhase::Active
        );

        let mut verify = |scene: &mut PreparedScene, selected, point| {
            step(scene, selected + before, &[]);
            check_vm(scene, point, false);
            for (peer, team) in [(&mut attack, 1), (&mut defense, 0)] {
                settle(peer, scene, team, selected + before);
                check_peer(peer, point, None);
            }
            step(scene, selected + due, &[]);
            check_vm(scene, point, true);
            for (peer, team) in [(&mut attack, 1), (&mut defense, 0)] {
                queue(peer, scene, team, selected + due);
                check_peer(peer, point, Some(true));
                let sent = send(peer, GAME_MODE_ENTITY);
                peer.acknowledge(outcome(Arc::clone(&sent), false), selected + due);
                let retry = send(peer, GAME_MODE_ENTITY);
                assert!(Arc::ptr_eq(&sent, &retry));
                peer.acknowledge(outcome(retry, true), selected + due);
                settle(peer, scene, team, selected + due);
            }
            let late = join(scene, 0, OWNER + 0x200, selected + due);
            check_peer(&late, point, Some(false));
        };
        verify(&mut scene, battle, "point_a");

        let entering = Duration::from_secs(76);
        step(&mut scene, entering, &[actor]);
        let captured = entering + Duration::from_secs_f64(point_seconds.ceil());
        step(&mut scene, captured, &[actor]);
        if room["has_point_b"].as_bool().unwrap() {
            verify(&mut scene, captured, "point_b");
        } else {
            let after_handoff = captured + due;
            step(&mut scene, after_handoff, &[]);
            check_vm(&scene, "point_b", false);
            for (peer, team) in [(&mut attack, 1), (&mut defense, 0)] {
                settle(peer, &scene, team, after_handoff);
                check_peer(peer, "point_b", None);
            }
            let late = join(&scene, 0, OWNER + 0x300, after_handoff);
            check_peer(&late, "point_b", None);
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 timed modes and the native mode announcer graphs"]
fn prepared_timed_rooms_run_authored_battle_opening() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/match-audio-v1.json"
    ))
    .unwrap();
    let expected = &fixture["expected"]["timed_battle_opening"];
    let parse =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let state = expected["state"].as_u64().unwrap() as u16;
    let remote = expected["remote"].as_u64().unwrap() as usize;
    let attack_team_input = expected["attack_team_input"].as_u64().unwrap() as u32;
    let retired_lines: Vec<_> = expected["retired_lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(parse)
        .collect();
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let tick_room = |scene: &mut PreparedScene, now| {
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, tick_at(now), now).unwrap();
    };
    let mode_record = |peer: &mut WorldDelivery, scene: &PreparedScene, team, now| {
        for _ in 0..24 {
            queue(peer, scene, team, now);
            if peer.ready().iter().any(|entry| {
                entry.record.update.entity == GAME_MODE_ENTITY
                    && entry.record.update.chunk.is_some()
            }) {
                return send(peer, GAME_MODE_ENTITY);
            }
            flush(peer);
        }
        panic!("battle opening mode frame did not become ready");
    };
    let check_peer = |peer: &WorldDelivery, fresh| {
        let view = peer.payload_mode_view.as_ref().unwrap();
        let payload = view.state_payload(POINT_GUIDANCE_INSTANCE, state);
        if let Some(fresh) = fresh {
            let payload = payload.expect("received authored battle opening pulse");
            assert_eq!(payload.get("count"), Some(&ScriptValue::Integer(1)));
            assert_eq!(payload.get("fresh"), Some(&ScriptValue::Bool(fresh)));
            assert_eq!(
                view.entity_variables().get(&attack_team_input),
                Some(&ScriptValue::Integer(i64::from(
                    crate::pvp_mode::FIRST_ATTACKING_TEAM
                )))
            );
        } else {
            assert!(payload.is_none());
        }
        assert!(
            peer.payload_cues
                .iter()
                .all(|cue| !retired_lines.contains(&u64::from(cue.line)))
        );
    };
    for case in expected["rooms"].as_array().unwrap() {
        let map = catalog
            .game_map(
                parse(&case["map"]),
                parse(&case["mode"]),
                case["name"].as_str().unwrap(),
                false,
                &[6, 6],
            )
            .unwrap();
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let battle_pulse = |scene: &PreparedScene| {
            scene
                .simulation()
                .timed_objectives()
                .unwrap()
                .opening_guidance
                .as_ref()
                .unwrap()
                .pulses
                .iter()
                .find(|(id, _)| *id == state)
                .map(|(_, pulse)| pulse.clone())
        };
        let graph_id = scene
            .simulation()
            .timed_objectives()
            .unwrap()
            .opening_guidance
            .as_ref()
            .unwrap()
            .graph;
        let graph = assets.graphs().graph(graph_id).unwrap();
        assert_eq!(graph.remote_node(remote).unwrap().state, Some(state));
        assert!(graph.nodes.iter().any(|node| {
            node.class == "STUStatescriptEntryGameMessage"
                && node.literal_game_message_id() == Some(parse(&expected["message"]))
        }));

        let setup = Duration::from_secs(30);
        let battle = Duration::from_secs(75);
        let before = battle - Duration::from_millis(FRAME_MS);
        tick_room(&mut scene, Duration::ZERO);
        tick_room(&mut scene, setup);
        let mut attack = join(&scene, 1, OWNER, setup);
        let mut defense = join(&scene, 0, OWNER + 0x100, setup);
        tick_room(&mut scene, before);
        assert_eq!(
            scene.simulation().pvp_objective().unwrap().phase(),
            MatchPhase::Setup
        );
        assert!(battle_pulse(&scene).is_none());
        for (peer, team) in [(&mut attack, 1), (&mut defense, 0)] {
            settle(peer, &scene, team, before);
            check_peer(peer, None);
        }

        tick_room(&mut scene, battle);
        assert_eq!(
            scene.simulation().pvp_objective().unwrap().phase(),
            MatchPhase::Active
        );
        let pulse = battle_pulse(&scene).expect("room VM emitted the opening pulse");
        assert_eq!(pulse.get("count"), Some(&ScriptValue::Integer(1)));
        for (peer, team) in [(&mut attack, 1), (&mut defense, 0)] {
            let delta = mode_record(peer, &scene, team, battle);
            check_peer(peer, Some(true));
            assert_ne!(
                BitReader::new(delta.update.chunk.as_ref().unwrap().as_bytes())
                    .w_u32()
                    .unwrap(),
                0
            );
            peer.acknowledge(outcome(Arc::clone(&delta), false), battle);
            let retry = send(peer, GAME_MODE_ENTITY);
            assert!(Arc::ptr_eq(&delta, &retry));
            peer.acknowledge(outcome(retry, true), battle);
        }
        let mut late = start_peer(&scene, 0, OWNER + 0x200, battle);
        let first = mode_record(&mut late, &scene, 0, battle);
        assert_eq!(
            BitReader::new(first.update.chunk.as_ref().unwrap().as_bytes())
                .w_u32()
                .unwrap(),
            0
        );
        check_peer(&late, Some(false));
        late.acknowledge(outcome(first, true), battle);
        let next = battle + Duration::from_millis(2 * FRAME_MS);
        tick_room(&mut scene, next);
        for (peer, team) in [(&mut attack, 1), (&mut defense, 0)] {
            settle(peer, &scene, team, next);
            check_peer(peer, Some(true));
        }
    }
}
