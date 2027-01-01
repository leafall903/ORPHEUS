use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_combat::PlayerBodyState,
    mover_settings::SOLDIER_BODY,
    pvp_mode::{PvpObjectiveRuntime, START_IMMEDIATELY},
    room_primitives::MAP_ENTITY_BIT,
    script_snapshot_wire::SnapshotEncoder,
    script_wire::Value as ScriptValue,
};

#[test]
#[ignore = "tier:t3a-runtime: requires fresh 104319 route notification placement bindings"]
fn prepared_hybrid_route_replicates_authored_placement_effects() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/route-gate-effect-delivery-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let one_shot = &fixture["expected"]["short_effect"];
    let persistent = &fixture["expected"]["persistent_effect"];
    let id = |row: &serde_json::Value| row.as_u64().unwrap() as u32;
    let guid = |row: &serde_json::Value| orpheus_core::parse_guid(row.as_str().unwrap()).unwrap();
    let pulse = MAP_ENTITY_BIT | id(&one_shot["placeable"]);
    let control = MAP_ENTITY_BIT | id(&input["control_placement"]);
    let sustained: Vec<_> = persistent["placeables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| MAP_ENTITY_BIT | id(row))
        .collect();
    let state = id(&persistent["state"]) as u16;
    let expected_effect = ScriptValue::Asset(guid(&persistent["effect"]));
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
    let position = point.capture_boxes[0][4..7].try_into().unwrap();
    let capture_ms = (point.capture_seconds.unwrap() * 1000.0).ceil() as u64;
    let route = map.payload_route.as_ref().unwrap();
    let terminal = route.nodes.len() - 1;
    assert_eq!(
        route.waypoints[&terminal].placeable,
        id(&input["terminal_waypoint"])
    );
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let body = BodyId {
        entity: OWNER | 1,
        generation: 1,
    };
    let mover = scene
        .player_spawn_mover_at(SOLDIER_BODY, 1, position, 0)
        .unwrap();
    scene
        .simulation_mut()
        .spawn_player_body(PlayerBodyState::new(
            body, OWNER, 1, 1, SOLDIER, mover, None, FIRST_TICK, None,
        ))
        .unwrap();

    let mut frame = FIRST_TICK;
    let mut step = |scene: &mut PreparedScene, ms| {
        frame += 1;
        let now = Duration::from_millis(ms);
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, frame, now).unwrap();
        (frame, now)
    };
    for ms in [0, 30_000, 75_000] {
        step(&mut scene, ms);
    }
    let handoff = 75_000 + capture_ms + 16;
    step(&mut scene, handoff);
    assert!(scene.payload_round().unwrap().unlocked_objective());
    let mut before = step(&mut scene, handoff + 16);
    // Let the authored unlock finish and let the initial segment drive to its bound.
    while scene.payload_round().unwrap().mover.distance
        < scene.payload_round().unwrap().mover.auto_drive_end
    {
        let ms = before.1.as_millis() as u64 + 16;
        assert!(
            ms < handoff + 30_000,
            "initial automatic segment did not finish"
        );
        before = step(&mut scene, ms);
    }

    let enqueue = |world: &mut WorldDelivery, scene: &PreparedScene, team, (frame, now)| {
        world
            .queue_custom_mode_presentation(scene, frame, team, now)
            .unwrap();
    };
    let join = |scene: &PreparedScene, owner, team, (frame, now)| {
        let mut world = WorldDelivery::new(owner);
        world
            .start(
                scene,
                &PlayerAppearance {
                    entity: owner,
                    slot: team as i8,
                    team,
                    card: &PlayerCard::default(),
                },
                frame,
            )
            .unwrap();
        enqueue(&mut world, scene, team, (frame, now));
        assert!(!world.objective_views.contains_key(&pulse));
        for _ in 0..24 {
            flush(&mut world);
            enqueue(&mut world, scene, team, (frame, now));
        }
        flush(&mut world);
        world
    };
    let teams: Vec<_> = input["observer_teams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|team| id(team) as u8)
        .collect();
    let mut viewers: Vec<_> = teams
        .iter()
        .copied()
        .map(|team| {
            (
                team,
                join(&scene, OWNER + (u32::from(team) + 1) * 0x100, team, before),
            )
        })
        .collect();
    for (_, viewer) in &viewers {
        assert_eq!(viewer.objective_views[&pulse].stream.delivered(), 1);
        for entity in &sustained {
            assert!(
                viewer.objective_views[entity]
                    .snapshot
                    .state_payload(1, state)
                    .is_none()
            );
        }
    }

    // The automatic segment can already have played the control placement's effect.
    let control_before_terminal = scene
        .simulation()
        .route_gate_effect_snapshots()
        .find(|snapshot| snapshot.entity == control)
        .expect("control placement snapshot")
        .frame_actions
        .clone();
    assert!(!control_before_terminal.is_empty());

    let PvpObjectiveRuntime::Hybrid(round) = scene.simulation_mut().pvp_objective_mut().unwrap()
    else {
        panic!("expected Hybrid round");
    };
    let escort = &mut round.escort;
    escort.stage = escort.checkpoints.len() - 1;
    escort.mover.distance = escort.mover.track.node_distances[terminal] - 0.01;
    escort.mover.next_route_event = terminal;
    let [x, y, z] = escort.pose().position;
    let mover = scene
        .player_spawn_mover_at(SOLDIER_BODY, 1, [x, y + 1.0, z], 0)
        .unwrap();
    scene.simulation_mut().player_body_mut(body).unwrap().mover = mover;
    let arrival = before.1.as_millis() as u64 + 32;
    step(&mut scene, arrival);
    let at = step(&mut scene, arrival + 16);
    let room = scene.simulation();
    let snapshot = |entity| {
        let snapshot = room
            .route_gate_effect_snapshots()
            .find(|s| s.entity == entity)
            .unwrap();
        assert!(
            snapshot.initialization_complete(),
            "{:?}",
            snapshot.diagnostics
        );
        snapshot
    };
    let pulse_vm = snapshot(pulse);
    assert_eq!(pulse_vm.instances[&1].graph, id(&one_shot["graph"]));
    assert_eq!(pulse_vm.frame_actions.len(), 1);
    let action = &pulse_vm.frame_actions[0];
    let (graphs, codecs) = scene.payload_presentation().unwrap();
    let graph = graphs.graph(pulse_vm.instances[&1].graph).unwrap();
    assert_eq!(
        graph.node(action.callout.position).unwrap().remote,
        id(&one_shot["remote"]) as i32
    );
    assert_eq!(
        action.values[&(1, id(&one_shot["variable"]))],
        ScriptValue::Asset(guid(&one_shot["effect"])),
    );
    assert_eq!(snapshot(control).frame_actions, control_before_terminal);
    let encoder = SnapshotEncoder::new(graphs, codecs);
    for entity in &sustained {
        let vm = snapshot(*entity);
        assert_eq!(vm.instances[&1].graph, id(&persistent["graph"]));
        assert!(vm.instances[&1].states[&state].active);
    }
    for (team, world) in &mut viewers {
        let view = &world.objective_views[&pulse];
        let baseline = view.snapshot.clone();
        let first = view.stream.delivered() + 1;
        enqueue(world, &scene, *team, at);
        let last = world.objective_views[&pulse].stream.latest_data();
        let mut expected = encoder.project_next(pulse_vm, &baseline).unwrap();
        let frame = encoder
            .mounted_vm_delta(&baseline, &mut expected, last, &[])
            .unwrap()
            .unwrap();
        assert_eq!(expected.acknowledged_callout(), action.callout.serial);
        let chunk = crate::script_wire::chunk(&frame, first, last - first).unwrap();
        let sent = send(world, pulse);
        assert_eq!(sent.update.chunk.as_ref(), Some(&chunk));
        world.acknowledge(outcome(Arc::clone(&sent), false), at.1);
        enqueue(world, &scene, *team, at);
        let retry = send(world, pulse);
        assert!(Arc::ptr_eq(&sent, &retry));
        world.acknowledge(outcome(retry, true), at.1);
        for &entity in &sustained {
            let sent = send(world, entity);
            world.acknowledge(outcome(Arc::clone(&sent), false), at.1);
            let retry = send(world, entity);
            assert!(Arc::ptr_eq(&sent, &retry));
            world.acknowledge(outcome(retry, true), at.1);
            assert!(
                world.objective_views[&entity]
                    .snapshot
                    .state_payload(1, state)
                    .is_some()
            );
        }
        enqueue(world, &scene, *team, at);
        assert_eq!(world.objective_views[&pulse].stream.latest_data(), last);
    }
    let late = join(&scene, OWNER + 0x300, 2, at);
    let late_pulse = &late.objective_views[&pulse];
    assert_eq!(late_pulse.stream.delivered(), 1);
    assert_eq!(
        late_pulse.snapshot.acknowledged_callout(),
        action.callout.serial
    );
    for entity in sustained {
        let view = &late.objective_views[&entity];
        assert_eq!(view.stream.delivered(), 1);
        assert!(view.snapshot.state_payload(1, state).is_some());
        assert_eq!(
            view.snapshot.instance_variables(1).unwrap()[&id(&persistent["variable"])],
            expected_effect
        );
    }
}
