use super::*;

#[test]
fn spawn_room_visuals_deliver_placement_snapshot_and_team_retraction() {
    use crate::{
        bits::BitWriter, map_environment::EnvironmentCatalog, room_primitives::MAP_ENTITY_BIT,
        script_codecs::CodecTable,
    };
    use serde_json::json;
    use std::time::Duration;

    // A synthetic graph satisfying pvp_mode's room-sign shape:
    // sync 0x0877 + 0x0878, no 12961, and exactly five states.
    let node = |pos: usize, state: usize| {
        json!({
            "pos": pos,
            "uid": pos,
            "rid": pos,
            "remote": pos,
            "state": state,
            "client_only": false,
            "server_only": false,
            "class": "STUStatescriptState",
            "fields": { "m_2BBEEAB8": true }
        })
    };
    let sign_graph = 9001;
    let nodes: Vec<_> = (0..5).map(|index| node(index, index)).collect();
    let bundle = json!({
        "version": 1,
        "graphs": [json!({
            "index": sign_graph,
            "items": 5,
            "nodes": nodes,
            "entries": [],
            "states": [0, 1, 2, 3, 4],
            "remote": [0, 1, 2, 3, 4],
            "sync_vars": [[0x0877, 0, 1], [0x0878, 0, 1]],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 4,
                "m_statesBitCount": 4,
                "m_remoteSyncNodesBitCount": 4,
                "m_syncVarsBitCount": 4
            }
        })],
        "bodies": {},
        "missing": []
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());

    // `start()` builds the player board, which requires the full stats-backed
    // initial component provided by the owner-admission fixture.
    let mut scene =
        PreparedScene::fixture_for_owner_admission(crate::game_heroes::HeroCatalog::default());
    let map_guid = scene.map().map_guid;
    let mode_guid = scene.map().mode_guid;
    let environment = EnvironmentCatalog::from_json(
        &json!({
            "version": 1,
            "maps": {
                format!("0x{map_guid:016X}"): {
                    "lethal_volumes": [],
                    "spawn_room_visuals": [
                        { "placeable": 17, "graph": sign_graph, "hidden": [false, true] }
                    ]
                }
            }
        })
        .to_string(),
    )
    .unwrap()
    .for_map(map_guid);
    scene.simulation_mut().set_environment(environment);
    scene
        .simulation_mut()
        .set_script_graphs(Arc::clone(&graphs), mode_guid);
    // The snapshot encoder needs a verified layout for the mounted state class;
    // the shared fixture codecs provide one for STUStatescriptState.
    scene.simulation_mut().set_script_codecs(Arc::new(
        CodecTable::from_json(crate::script_snapshot_wire::FIXTURE_CODECS).unwrap(),
    ));

    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut world = WorldDelivery::new(OWNER);
    world.start(&scene, &viewer, FIRST_TICK).unwrap();
    let mode_chunk = world.mode.full(&BitWriter::new()).unwrap();
    assert!(world.mode.arrived(mode_chunk.last));
    assert!(world.mode_ready());

    let entity = MAP_ENTITY_BIT | 17;
    let snapshot_records = |world: &WorldDelivery| -> Vec<_> {
        world
            .ready()
            .iter()
            .map(|ready| ready.tracked())
            .filter(|record| {
                record.update.entity == entity
                    && matches!(record.delivery, Delivery::ObjectiveScript { .. })
            })
            .collect()
    };
    let placement_records = |world: &WorldDelivery, appearing: bool| -> Vec<_> {
        world
            .ready()
            .iter()
            .map(|ready| ready.tracked())
            .filter(|record| {
                matches!(
                    record.delivery,
                    Delivery::ObjectivePlacement { appearing: value } if value == appearing
                )
            })
            .collect()
    };

    // Nothing is snapshotted before the viewer confirms the placement.
    world
        .queue_custom_mode_presentation(&scene, FIRST_TICK, 0, Duration::ZERO)
        .unwrap();
    let placements = placement_records(&world, true);
    assert_eq!(placements.len(), 1, "one placement request for the visual");
    assert_eq!(
        placements[0].update.operation,
        Some(Operation::Placeable(17)),
        "first delivery must create the placeable"
    );
    assert!(
        world.objective_views.is_empty(),
        "no visibility view exists before the placement acknowledgment"
    );
    assert!(
        snapshot_records(&world).is_empty(),
        "no snapshot may be emitted before the placement acknowledgment"
    );
    world.sent(&eligible(&world));
    world.acknowledge(
        outcome(placements.into_iter().next().unwrap(), true),
        Duration::ZERO,
    );

    // Acknowledged placement: one view and one snapshot for the entity.
    world
        .queue_custom_mode_presentation(&scene, FIRST_TICK, 0, Duration::ZERO)
        .unwrap();
    assert!(world.objective_views.contains_key(&entity));
    assert_eq!(
        snapshot_records(&world).len(),
        1,
        "snapshot queued after placement ack"
    );

    world
        .queue_custom_mode_presentation(&scene, FIRST_TICK, 0, Duration::ZERO)
        .unwrap();
    assert_eq!(
        snapshot_records(&world).len(),
        1,
        "repeat presentation must not duplicate the snapshot"
    );

    // Hold the view aside: an objective barrier owns this placement, so the
    // static spawn-room path must never re-snapshot it.
    let barrier_owned_view = world
        .objective_views
        .remove(&entity)
        .expect("view installed by the acknowledged placement snapshot");

    // A team that cannot see the visual must retract the confirmed placement.
    world.change_viewer_team(1, scene.simulation_mut());
    world
        .queue_custom_mode_presentation(&scene, FIRST_TICK, 1, Duration::ZERO)
        .unwrap();
    let retractions = placement_records(&world, false);
    assert_eq!(
        retractions.len(),
        1,
        "team switch must retract the placement"
    );
    assert_eq!(
        retractions[0].update.operation,
        Some(Operation::Destroy),
        "retraction must destroy the placeable"
    );
    world.sent(&eligible(&world));
    world.acknowledge(
        outcome(retractions.into_iter().next().unwrap(), true),
        Duration::ZERO,
    );

    world.objective_views.insert(entity, barrier_owned_view);
    world.created.insert(entity);
    world.change_viewer_team(0, scene.simulation_mut());
    world
        .queue_custom_mode_presentation(&scene, FIRST_TICK, 0, Duration::ZERO)
        .unwrap();
    assert!(
        snapshot_records(&world).is_empty(),
        "barrier-owned placements keep their view but are never re-snapshotted by the static path"
    );
}

#[test]
fn death_spectate_component_and_hero_swap_notice_queue_rules() {
    let comp = crate::match_scene::Possession::death_spectate(101, 202);
    assert_eq!(comp.index, 44);
    assert_eq!(
        comp.fields,
        vec![
            Some(crate::world::ComponentValue::Entity(101)),
            Some(crate::world::ComponentValue::Entity(202)),
            Some(crate::world::ComponentValue::Entity(101)),
        ]
    );

    let mut world = WorldDelivery::new(100);
    // Skips FFA and initial picks (old_hero == 0) and same-hero swaps.
    world.queue_hero_swap_notice(101, 0, 0x02E0_0000_0000_0002, false);
    world.queue_hero_swap_notice(101, 0x02E0_0000_0000_0002, 0x02E0_0000_0000_0003, true);
    world.queue_hero_swap_notice(101, 0x02E0_0000_0000_0002, 0x02E0_0000_0000_0002, false);
    assert!(world.pending_swap_notices.is_empty());

    // Valid team hero swap is queued.
    world.queue_hero_swap_notice(101, 0x02E0_0000_0000_0002, 0x02E0_0000_0000_0003, false);
    assert_eq!(world.pending_swap_notices.len(), 1);
}

#[test]
fn ineligible_windows_pause_candidate_and_resume_restarts_history_from_the_current_pose() {
    use crate::game_replication::OwnerBodyRuntime as _;
    use std::sync::atomic::Ordering;

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-locomotion-reconciliation-v1.json"
    ))
    .unwrap();
    let phases = contract["input"]["phases"].as_array().unwrap().clone();
    let id = BodyId {
        entity: 72,
        generation: 1,
    };
    let failed = Arc::new(AtomicBool::new(false));
    let mut runtime = synthetic_owner(id.entity, 100, Arc::clone(&failed));
    let eligibility = Arc::clone(&runtime.eligibility);
    let window = Arc::clone(&runtime.server_motion_window);
    eligibility.store(false, Ordering::SeqCst);
    let mut script = BodyScript::new(body(id), 100, None, &runtime).unwrap();
    assert!(
        script.corrections.is_none(),
        "ineligible spawn starts untracked"
    );
    let mut mover = empty_mover();
    let mut frame = 100;
    let mut fields = Vec::new();
    let mut launches = Vec::new();
    let mut hitscan = Vec::new();
    let rays = TriangleIndex::new(Vec::new()).unwrap();
    for phase in &phases {
        let name = phase["name"].as_str().unwrap();
        let frame_number = phase["frame"].as_u64().unwrap() as u32;
        eligibility.store(phase["eligible"].as_bool().unwrap(), Ordering::SeqCst);
        window.store(
            phase["mandatory_window"].as_bool().unwrap(),
            Ordering::SeqCst,
        );
        let mut buffers = StepBuffers {
            frame: &mut frame,
            fields: &mut fields,
            launches: &mut launches,
            hitscan: &mut hitscan,
        };
        mover
            .step(
                &rays,
                Command {
                    frame: frame_number,
                    ..Command::default()
                },
                0.016,
                |mover, command| {
                    script
                        .advance_step(
                            &mut runtime,
                            mover,
                            &mut buffers,
                            command,
                            BodyStep::Posed,
                            16_000,
                            None,
                            &[],
                        )
                        .unwrap();
                },
            )
            .unwrap();
        assert_eq!(
            script.corrections.is_some(),
            phase["expect_history"].as_bool().unwrap(),
            "history presence in phase {name}"
        );
        match phase["candidate"].as_str() {
            Some("mandatory-survives") => assert!(
                script
                    .corrections
                    .as_ref()
                    .unwrap()
                    .candidate_with_mode(frame_number, true, false)
                    .is_some(),
                "a pending mandatory window must survive the ineligible span ({name})"
            ),
            Some("offered") => assert!(
                script
                    .corrections
                    .as_ref()
                    .unwrap()
                    .candidate_with_mode(frame_number + 1, true, true)
                    .is_some(),
                "a resumed history must offer a candidate from the recorded poses ({name})"
            ),
            _ => {}
        }
        if let Some(verdict) = phase["verdict"].as_str() {
            assert_eq!(
                runtime.continuous_corrections(),
                verdict == "eligible",
                "the eligibility verdict must reach the delivery gate ({name})"
            );
        }
    }
}

#[test]
fn mandatory_correction_survives_ack_floor_without_future_movement() {
    let body_id = BodyId {
        entity: 0x0400_0042,
        generation: 1,
    };
    let mut history = CorrectionHistory::new(body_id.entity, body_id.generation);
    history.swept_motion(10, 16_000);
    let pose = crate::world::Movement {
        frame: Some(10),
        position: [12.0, 1.0, 34.0],
        ..crate::world::Movement::default()
    };
    assert!(history.record(pose));

    let mut world = WorldDelivery::new(OWNER);
    world.body = Some(Body {
        id: body_id,
        hero: 0x02E0_0000_0000_0042,
        skin: SkinTheme::default(),
    });
    world.created.insert(body_id.entity);
    world.detached_motion = Some((body_id, history));
    // Simulate client input_lead far ahead of the server correction tick.
    world.last_command_ack = Some(25);

    let mut egress = GameEgress::default();
    let sent = world
        .send_frame(10, Vec::new(), false, None, &mut egress, |payload| {
            assert!(
                !payload.is_empty(),
                "mandatory owner correction payload must be encoded"
            );
            Ok::<_, ()>(1)
        })
        .expect("send_frame must not fail with WorldError::FutureMovement");
    assert_eq!(
        sent.records,
        vec![RecordSource::Movement(0)],
        "mandatory correction at frame<=tick must still be sent when last_command_ack > tick + ACK_LEAD"
    );
}
