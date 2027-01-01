use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_combat::PlayerBodyState,
    game_content::MapCatalog,
    mover_settings::SOLDIER_BODY,
    pvp_mode::{PvpObjectiveRuntime, START_IMMEDIATELY},
    room_primitives::MAP_ENTITY_BIT,
    script_snapshot_wire::SnapshotEncoder,
};

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 route placements and collision at ORPHEUS_RUNTIME_DIR"]
fn prepared_escort_door_uses_authored_pose_for_collision_and_reliable_delivery() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/route-gate-door-v1.json"
    ))
    .unwrap();
    let case = &contract["prepared_replay"];
    let guid = |key: &str| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
    let number = |key: &str| case[key].as_u64().unwrap() as u32;
    let node = number("rail_node") as usize;
    let placeable = number("door");
    let door = MAP_ENTITY_BIT | placeable;
    let opened = number("open_pose_state") as u16;
    let closed = number("closed_pose_state") as u16;
    let anim = number("open_anim_state") as u16;
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(guid("map"), guid("mode"), "Escort", false, &[6, 6])
        .unwrap();
    let route = map.payload_route.as_ref().unwrap();
    assert_eq!(route.waypoints[&node].placeable, number("waypoint"));
    let geometry = &route.room_models[&placeable];
    let translation = geometry.position;
    let rotation = geometry.rotation;
    let shapes = geometry.shapes.len();
    assert!(shapes > 0);
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let count_door_shapes = |scene: &PreparedScene| {
        let world = scene.simulation().payload_contacts().unwrap().rider_world();
        (world.layer_start() as u32..)
            .map_while(|id| world.shape(id))
            .filter(|shape| {
                shape.frame().is_some_and(|frame| {
                    frame.translation == translation && frame.rotation == rotation
                })
            })
            .count()
    };
    let snapshot = |scene: &PreparedScene| {
        scene
            .simulation()
            .route_gate_door_snapshots()
            .find(|snapshot| snapshot.entity == door)
            .expect("authored door VM")
            .clone()
    };
    let mut frame = FIRST_TICK;
    let mut step = |scene: &mut PreparedScene, ms| {
        frame += 1;
        let now = Duration::from_millis(ms);
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, frame, now).unwrap();
        (frame, now)
    };
    step(&mut scene, 0);
    step(&mut scene, 30_000);
    let before = step(&mut scene, 75_000);
    let initial = snapshot(&scene);
    assert_eq!(initial.instances[&1].graph, number("graph"));
    assert!(initial.instances[&1].states[&closed].active);
    assert_eq!(count_door_shapes(&scene), shapes);

    let enqueue = |world: &mut WorldDelivery, scene: &PreparedScene, team, (frame, now)| {
        world
            .queue_custom_mode_presentation(scene, frame, team, now)
            .unwrap();
    };
    let join = |scene: &PreparedScene, team, (frame, now)| {
        let owner = OWNER + (u32::from(team) + 1) * 0x100;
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
        assert!(!world.objective_views.contains_key(&door));
        for _ in 0..24 {
            flush(&mut world);
            enqueue(&mut world, scene, team, (frame, now));
        }
        flush(&mut world);
        assert_eq!(world.objective_views[&door].stream.delivered(), 1);
        world
    };
    let mut viewers = [join(&scene, 0, before), join(&scene, 1, before)];
    for viewer in &viewers {
        assert!(
            viewer.objective_views[&door]
                .snapshot
                .state_payload(1, closed)
                .is_some()
        );
    }

    let PvpObjectiveRuntime::Escort(round) = scene.simulation_mut().pvp_objective_mut().unwrap()
    else {
        panic!("expected Escort round");
    };
    let marker = round.mover.track.node_distances[node];
    round.mover.distance = marker - 0.01;
    round.mover.next_route_event = node;
    let [x, y, z] = round.pose().position;
    let mover = scene
        .player_spawn_mover_at(SOLDIER_BODY, 1, [x, y + 1.0, z], 0)
        .unwrap();
    scene
        .simulation_mut()
        .spawn_player_body(PlayerBodyState::new(
            BodyId {
                entity: OWNER | 1,
                generation: 1,
            },
            OWNER,
            1,
            1,
            SOLDIER,
            mover,
            None,
            FIRST_TICK,
            None,
        ))
        .unwrap();
    let at = step(&mut scene, 75_016);
    assert!(scene.payload_round().unwrap().mover.distance >= marker);
    assert!(
        !scene
            .payload_round()
            .unwrap()
            .barriers
            .gate_commands
            .contains_key(&door)
    );
    let moving = snapshot(&scene);
    assert!(moving.diagnostics.is_empty(), "{:?}", moving.diagnostics);
    assert!(moving.instances[&1].states[&anim].active);
    assert!(
        !moving.instances[&1]
            .states
            .get(&opened)
            .is_some_and(|state| state.active)
    );
    let due = moving.pending_timers[&1]
        .iter()
        .find(|timer| timer.raw_state == number("open_pose_wait_state") as u16)
        .unwrap()
        .due_ms;
    assert_eq!(
        due - at.1.as_millis() as u64,
        u64::from(number("open_collision_delay_ms"))
    );
    assert_eq!(count_door_shapes(&scene), shapes);
    let (graphs, codecs) = scene.payload_presentation().unwrap();
    let encoder = SnapshotEncoder::new(graphs, codecs);
    for (team, viewer) in (0..2).zip(&mut viewers) {
        let baseline = viewer.objective_views[&door].snapshot.clone();
        let first = viewer.objective_views[&door].stream.delivered() + 1;
        enqueue(viewer, &scene, team, at);
        let last = viewer.objective_views[&door].stream.latest_data();
        let mut projected = encoder.project_next(&moving, &baseline).unwrap();
        let delta = encoder
            .mounted_vm_delta(&baseline, &mut projected, last, &[])
            .unwrap()
            .unwrap();
        let chunk = crate::script_wire::chunk(&delta, first, last - first).unwrap();
        let sent = send(viewer, door);
        assert_eq!(sent.update.chunk.as_ref(), Some(&chunk));
        viewer.acknowledge(outcome(Arc::clone(&sent), false), at.1);
        let retry = send(viewer, door);
        assert!(Arc::ptr_eq(&sent, &retry));
        viewer.acknowledge(outcome(retry, true), at.1);
    }
    step(&mut scene, due - 1);
    assert_eq!(count_door_shapes(&scene), shapes);
    let settled = step(&mut scene, due);
    assert!(snapshot(&scene).instances[&1].states[&opened].active);
    assert_eq!(count_door_shapes(&scene), 0);
    for (team, viewer) in (0..2).zip(&mut viewers) {
        enqueue(viewer, &scene, team, settled);
        let sent = send(viewer, door);
        viewer.acknowledge(outcome(sent, true), settled.1);
        assert!(
            viewer.objective_views[&door]
                .snapshot
                .state_payload(1, opened)
                .is_some()
        );
    }
    let late = join(&scene, 2, settled);
    assert!(
        late.objective_views[&door]
            .snapshot
            .state_payload(1, opened)
            .is_some()
    );
}
