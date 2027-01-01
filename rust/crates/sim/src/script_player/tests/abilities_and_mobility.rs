use super::*;

#[test]
fn authored_body_activity_reads_room_bootstrap_and_current_generation() {
    use crate::{
        game_combat::{PlayerBodyState, RoomSimulation},
        game_replication::{BodyId, OwnerRoomActivity},
        scene_assets::PreparedScene,
        script_expr::EvalError,
        script_init::{Diagnostic, Issue},
        vitals::Death,
    };
    use serde_json::json;

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-owner-room-activity-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["evidence"], "synthetic-rust");
    let graph = contract["input"]["graph"].as_u64().unwrap() as u32;
    let variable = contract["input"]["variable"].as_u64().unwrap() as u32;
    let expected = &contract["expected"];
    let bundle = json!({
        "version": 1, "missing": [], "bodies": {},
        "authored_classes": [{"class": "authored.activity_probe", "behavior": "interval_state"}],
        "graphs": [{
            "index": graph, "items": 3, "entries": [0], "states": [2], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {"m_nodesBitCount": 2, "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
            "nodes": [
                {"pos": 0, "uid": 0, "rid": 0, "remote": -1, "class": "STUStatescriptEntry",
                    "state": null, "server_only": true, "client_only": false,
                    "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_inPlug"], [2, "m_inPlug"]]}}},
                {"pos": 1, "uid": 1, "rid": 1, "remote": -1, "class": "STUStatescriptActionSetVar",
                    "state": null, "server_only": true, "client_only": false,
                    "fields": {"m_ADEB6E05": true,
                        "m_out_Var": {"$": "STUConfigVarDynamic", "m_identifier": variable,
                            "m_60DB8F99": true},
                        "m_value": {"$": "BodyActive"}}},
                {"pos": 2, "uid": 2, "rid": 2, "remote": -1, "class": "authored.activity_probe",
                    "state": 0, "server_only": true, "client_only": false,
                    "fields": {"interval_frames": 1,
                        "on_interval": {"$": "Plug", "links": [[1, "m_inPlug"]]}}}
            ]
        }]
    });
    let (mut factory, spawn) = fixture_body_factory();
    factory.graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    factory.roots = vec![Root::new(1, graph)];
    let assert_activity = |runtime: &dyn OwnerBodyRuntime, expected: &Json| {
        let snapshot = runtime.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(
            snapshot.variables[&variable],
            Value::Bool(expected.as_bool().unwrap())
        );
    };

    let detached = factory.start(spawn).unwrap();
    let snapshot = detached.snapshot().unwrap();
    assert!(matches!(
        snapshot.diagnostics.as_slice(),
        [Diagnostic {
            issue: Issue::Expression(EvalError::UnavailableBodyActivity),
            ..
        }]
    ));
    assert!(!snapshot.variables.contains_key(&variable));

    let inactive = factory
        .start_with_setup(
            spawn,
            OwnerBodySetup {
                room_activity: Some(OwnerRoomActivity::Encounter { active: false }),
                ..OwnerBodySetup::default()
            },
        )
        .unwrap();
    assert_activity(&inactive, &expected["inactive_at_startup"]);

    let mut scene = PreparedScene::fixture_for_bots(vec![]);
    scene.fixture_set_movers(crate::mover_settings::MoverCatalog::with_entries([
        (
            0x0400_0000_0000_F823,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_F872,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]));
    let hero = Hero {
        guid: factory.hero,
        name: "Activity probe".into(),
        en_name: None,
        role: "Damage".into(),
        body: 0x0400_0000_0000_F823,
    };
    scene.owner_body_factory = Some(Arc::new(move |_, spawn, setup| {
        Ok(Some(Box::new(factory.start_with_setup(spawn, setup)?)))
    }));
    let contacts = Arc::new(ContactWorld::new(vec![]).unwrap());
    let state = |id, runtime: Box<dyn OwnerBodyRuntime>| {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::clone(&contacts),
            spawn.pose.position,
            0,
            MOVER_CATEGORY,
        )
        .unwrap();
        PlayerBodyState::new(
            id,
            spawn.controller,
            spawn.slot,
            0,
            hero.guid,
            mover,
            Some(runtime),
            spawn.frame,
            None,
        )
    };
    let sample_next_frame = |room: &mut RoomSimulation, id, frame, expected: &Json| {
        let state = room.player_body_mut(id).unwrap();
        let runtime = state.runtime.as_mut().unwrap();
        runtime
            .advance(
                Command {
                    frame,
                    ..Command::default()
                },
                &state.mover,
                BodyStep::UnposedTimer,
            )
            .unwrap();
        assert_activity(runtime.as_ref(), expected);
    };

    let first = BodyId {
        entity: spawn.entity,
        generation: 1,
    };
    let runtime = scene.owner_body_runtime(&hero, spawn).unwrap().unwrap();
    assert_activity(runtime.as_ref(), &expected["regular_at_startup"]);
    let room = scene.simulation_mut();
    room.spawn_player_body(state(first, runtime)).unwrap();
    let mut frame = spawn.frame;
    for (active, sample) in [false, true]
        .into_iter()
        .zip(expected["during_encounter"].as_array().unwrap())
    {
        room.set_player_activity(first, OwnerRoomActivity::Encounter { active });
        frame += 1;
        sample_next_frame(room, first, frame, sample);
    }
    let (_, outcome, _) = room
        .damage_player_body_by_wire(
            first,
            contract["input"]["lethal_damage"].as_f64().unwrap(),
            Death {
                time: 2.0,
                frame,
                killer: 42,
            },
            None,
        )
        .unwrap();
    assert!(outcome.killed);
    sample_next_frame(room, first, frame + 1, &expected["after_death"]);

    let replacement = BodyId {
        generation: 2,
        ..first
    };
    let fresh = scene.owner_body_runtime(&hero, spawn).unwrap().unwrap();
    assert_activity(fresh.as_ref(), &expected["after_replacement"]);
    let room = scene.simulation_mut();
    room.spawn_player_body(state(replacement, fresh)).unwrap();
    room.set_player_activity(first, OwnerRoomActivity::Encounter { active: false });
    assert!(room.player_body(first).is_none());
    sample_next_frame(
        room,
        replacement,
        spawn.frame + 1,
        &expected["after_replacement"],
    );
}

#[test]
fn owner_startup_reads_the_frozen_room_frame_before_body_attachment() {
    use crate::{
        collision_cache::CollisionCache,
        contact_world::ContactWorld,
        game_combat::PlayerBodyState,
        game_replication::BodyId,
        mover_settings::MoverSettings,
        scene_assets::PreparedScene,
        script_expr::EvalError,
        script_init::{Diagnostic, Issue},
    };
    use serde_json::json;

    #[derive(serde::Deserialize)]
    struct Input {
        graph: u32,
        variable: u32,
        owner_frame: u32,
        room_frame: u32,
        owner_position: Vec3,
        other_entity: u32,
        other_position: Vec3,
        moved_position: Vec3,
        radius: f64,
    }

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-owner-startup-spatial-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["evidence"], "synthetic-rust");
    let input: Input = serde_json::from_value(contract["input"].clone()).unwrap();
    let bundle = json!({
        "version": 1, "missing": [], "bodies": {},
        "graphs": [{
            "index": input.graph, "items": 2, "entries": [0], "states": [], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {"m_nodesBitCount": 2, "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
            "nodes": [
                {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "class": "STUStatescriptEntry",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_inPlug"]]}}},
                {"pos": 1, "rid": 1, "uid": 1, "remote": -1, "class": "STUStatescriptActionSetVar",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {"m_ADEB6E05": true,
                        "m_out_Var": {"$": "STUConfigVarDynamic", "m_identifier": input.variable,
                            "m_60DB8F99": true},
                        "m_value": {"$": "EntitiesInRadius", "radius": input.radius,
                            "center": {"$": "EntityPosition", "entity": {"$": "STU_B5A0CAF0"}}}}}
            ]
        }]
    });
    let (mut factory, mut spawn) = fixture_body_factory();
    factory.graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    factory.roots = vec![Root::new(1, input.graph)];
    spawn.frame = input.owner_frame;
    spawn.pose.position = input.owner_position;

    let detached = factory.start(spawn).unwrap();
    let snapshot = detached.snapshot().unwrap();
    assert!(matches!(
        snapshot.diagnostics.as_slice(),
        [Diagnostic {
            issue: Issue::Expression(EvalError::UnavailableSpatialCandidates),
            ..
        }]
    ));
    assert!(!snapshot.variables.contains_key(&input.variable));

    let scene_cache = CollisionCache {
        header: serde_json::from_value(json!({
            "meshes": [], "hulls": 0, "models": 0, "placements": 0, "identifiers": []
        }))
        .unwrap(),
        meshes: vec![],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let ground = Arc::new(CollisionScene::movement_probe(&scene_cache, &BTreeSet::new()).unwrap());
    let hero = Hero {
        guid: factory.hero,
        name: "Startup fixture".into(),
        en_name: None,
        role: "Damage".into(),
        body: 0x0400_0000_0000_F872,
    };
    let mut scene = PreparedScene::fixture_for_bots(vec![]);
    scene.fixture_set_movers(crate::mover_settings::MoverCatalog::with_entries([
        (
            0x0400_0000_0000_F823,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_F872,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]));
    scene.simulation_mut().enable_spatial_queries(
        false,
        ground,
        factory.graphs.room_spatial_needs(),
    );
    scene.owner_body_factory = Some(Arc::new(move |_, spawn, setup| {
        let runtime: Box<dyn OwnerBodyRuntime> = Box::new(factory.start_with_setup(spawn, setup)?);
        Ok(Some(runtime))
    }));

    scene
        .simulation_mut()
        .prepare_spatial_frame(input.room_frame)
        .unwrap();
    let empty = scene.owner_body_runtime(&hero, spawn).unwrap().unwrap();
    let snapshot = empty.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    assert_eq!(
        snapshot.variables[&input.variable],
        Value::Array(Vec::new())
    );

    let contacts = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let mover = |position| {
        Mover::new(
            MoverSettings::default(),
            Arc::clone(&contacts),
            position,
            0,
            MOVER_CATEGORY,
        )
        .unwrap()
    };
    let other = BodyId {
        entity: input.other_entity,
        generation: 1,
    };
    let room = scene.simulation_mut();
    room.spawn_player_body(PlayerBodyState::new(
        other,
        input.other_entity - 1,
        1,
        1,
        hero.guid,
        mover(input.other_position),
        None,
        input.room_frame + 1,
        None,
    ))
    .unwrap();
    room.prepare_spatial_frame(input.room_frame + 1).unwrap();
    room.player_body_mut(other).unwrap().mover = mover(input.moved_position);

    let ready = scene.owner_body_runtime(&hero, spawn).unwrap().unwrap();
    let snapshot = ready.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    let expected: Vec<u32> =
        serde_json::from_value(contract["expected"]["selected"].clone()).unwrap();
    assert_eq!(
        snapshot.variables[&input.variable],
        Value::Array(expected.into_iter().map(Value::Entity).collect())
    );
    assert!(
        scene
            .simulation()
            .player_handle_for_wire(spawn.entity)
            .is_none()
    );
}

#[test]
fn player_host_facts_use_the_bound_body_and_canonical_team() {
    use crate::{match_scene::team_bit, script_expr::EntityRelation};

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-player-host-facts-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["case_id"], "script-player-host-facts.synthetic.v1");
    assert_eq!(fixture["evidence"], "synthetic-rust");
    let foreign = u32::try_from(fixture["input"]["foreign_entity"].as_u64().unwrap()).unwrap();
    let teams: Vec<(u8, i8)> = serde_json::from_value(fixture["input"]["teams"].clone()).unwrap();
    let invalid_filters: Vec<u64> =
        serde_json::from_value(fixture["input"]["invalid_filters"].clone()).unwrap();
    let presence = &fixture["expected"]["entity_exists"];

    let (factory, spawn) = fixture_body_factory();
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: None,
    };
    let wrong_site = Site {
        entity: foreign,
        ..site
    };
    let mut runtime_tmp = factory.start(spawn).unwrap();
    let mut world = runtime_tmp.script_world();
    assert_eq!(
        world.related_entity(site, EntityRelation::CurrentPossessor, spawn.entity),
        Some(spawn.controller)
    );
    for (entity, role) in [
        (spawn.entity, "body"),
        (spawn.controller, "controller"),
        (0, "zero"),
        (foreign, "foreign"),
    ] {
        assert_eq!(
            world.entity_exists(entity),
            presence[role].as_bool(),
            "{role}"
        );
    }

    let mut composite = 0;
    for (team, expected) in teams {
        let body_filter = team_bit(team).unwrap();
        composite |= body_filter;
        let mut runtime_tmp = factory
            .start(OwnerBodySpawn {
                body_filter,
                ..spawn
            })
            .unwrap();
        let world = runtime_tmp.script_world();
        assert_eq!(world.entity_team(site, spawn.entity), Some(expected));
        assert_eq!(world.entity_team(site, spawn.controller), None);
        assert_eq!(world.entity_team(site, foreign), None);
        assert_eq!(world.entity_team(wrong_site, spawn.entity), None);
    }
    for body_filter in invalid_filters.into_iter().chain([composite]) {
        let mut runtime_tmp = factory
            .start(OwnerBodySpawn {
                body_filter,
                ..spawn
            })
            .unwrap();
        let world = runtime_tmp.script_world();
        assert_eq!(world.entity_team(site, spawn.entity), None);
    }
}

#[test]
fn verified_body_starts_fresh_instances_and_advances_only_its_own_retail_clock() {
    let (factory, spawn) = fixture_body_factory();
    assert!(
        factory
            .start(OwnerBodySpawn {
                quanta: TOURNAMENT_QUANTA,
                ..spawn
            })
            .is_err()
    );
    let mut first = factory.start(spawn).unwrap();
    let mut second = factory
        .start(OwnerBodySpawn {
            entity: spawn.entity + 1,
            ..spawn
        })
        .unwrap();
    let snapshot = first.snapshot().unwrap();
    assert_eq!(
        snapshot.instances.keys().copied().collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!(snapshot.instances[&3].variables[&28], Value::Integer(1));
    assert_eq!(snapshot.variables[&1732], Value::Float(200.0));
    assert_eq!(first.movement_modifiers().map(BTreeMap::len), Some(0));
    assert_eq!(
        first.script_world().position(spawn.entity),
        Some(spawn.pose.position)
    );
    assert_eq!(first.pose().movement, spawn.pose);
    assert_eq!(second.snapshot().unwrap().entity, spawn.entity + 1);

    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: None,
    };
    assert_eq!(
        first.script_world().movement_sample(site),
        Some(crate::script_init::MovementSample {
            flags: 2,
            air_ticks: spawn.pose.air_ticks,
            pose_frame: spawn.pose.frame,
        })
    );
    assert_eq!(second.script_world().movement_sample(site), None);
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let command = Command {
        frame: 101,
        right: -63,
        forward: 64,
        ..Command::default()
    };
    mover
        .step(
            &TriangleIndex::new([]).unwrap(),
            command,
            0.016,
            |mover, command| first.advance(command, mover, BodyStep::Posed).unwrap(),
        )
        .unwrap();
    assert_eq!(
        first.script_world().position(spawn.entity),
        Some(mover.pose().position)
    );
    let posed = mover.pose();
    let sample = sample_movement_flags(&posed).expect("a regular posed movement record");
    assert_eq!(first.pose().movement, posed);
    assert_eq!(
        first.script_world().movement_sample(site),
        Some(crate::script_init::MovementSample {
            flags: sample,
            air_ticks: posed.air_ticks,
            pose_frame: posed.frame,
        })
    );
    assert_eq!(first.component.now_ms(), 102 * FRAME_MS - 1);
    assert_eq!(second.component.now_ms(), 101 * FRAME_MS - 1);
    let gap = Command {
        frame: 104,
        ..command
    };
    assert!(first.advance(gap, &mover, BodyStep::Posed).is_err());
    assert_eq!(first.component.now_ms(), 102 * FRAME_MS - 1);
    let unposed_mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [4.0, 5.0, 6.0],
        0,
        0x18,
    )
    .unwrap();
    first
        .advance(
            Command {
                frame: 102,
                ..Command::default()
            },
            &unposed_mover,
            BodyStep::UnposedBoundary,
        )
        .unwrap();
    assert_eq!(first.pose().movement, posed);
    first
        .advance(
            Command {
                frame: 200,
                ..Command::default()
            },
            &unposed_mover,
            BodyStep::UnposedTimer,
        )
        .unwrap();
    assert_eq!(first.pose().movement, posed);
    first
        .advance(
            Command {
                frame: 201,
                ..Command::default()
            },
            &mover,
            BodyStep::UnposedBoundary,
        )
        .unwrap();
    assert_eq!(first.pose().throttles, [0, 0]);
    assert_eq!(first.component.now_ms(), 202 * FRAME_MS - 1);
}

#[test]
fn placement_area_reads_the_subject_attachment_without_eye_fallback() {
    use crate::{
        game_content::AreaScriptPlacement,
        room_primitives::MAP_ENTITY_BIT,
        room_script_world::components::{PlacementAreas, ScriptEnvResource},
        script_init::{Component, MAX_INIT_WORK, Root},
        script_wire::Variables,
    };
    use serde_json::json;
    use std::sync::Arc;
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-model-hardpoints-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let body: crate::script_graph::Body = serde_json::from_value(serde_json::json!({
        "name": "Synthetic model", "graphs": [], "weapons": [],
        "model_hardpoints": input["model_hardpoints"],
    }))
    .unwrap();
    let (factory, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();

    let cases: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-placement-area-v1.json"
    ))
    .unwrap();
    let probe = &cases["input"]["body_probe"];
    let placement: AreaScriptPlacement = serde_json::from_value(probe["area"].clone()).unwrap();
    let area = MAP_ENTITY_BIT | placement.placeable;
    runtime.pose_mut().position = [3.0, 4.0, 5.0];
    runtime.pose_mut().eye_position = Some([3.25, 4.75, 4.5]);
    runtime
        .ecs
        .insert_resource(PlacementAreas::new(&[placement]));
    let bundle = json!({
        "version": 1, "bodies": {}, "missing": [],
        "graphs": [{
            "index": 1, "items": 2, "states": [], "entries": [0], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {
                "m_nodesBitCount": 4, "m_statesBitCount": 4,
                "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4
            },
            "nodes": [
                {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "class": "STUStatescriptEntry",
                 "client_only": false, "server_only": false,
                 "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_inPlug"]]}}},
                {"pos": 1, "rid": 1, "uid": 1, "remote": -1,
                 "client_only": false, "server_only": false,
                 "class": "STUStatescriptActionSetVar", "fields": {
                     "m_ADEB6E05": true,
                     "m_out_Var": {"$": "STUConfigVarDynamic", "m_identifier": 60, "m_60DB8F99": true},
                     "m_value": {
                         "$": "STU_73E1C5F0",
                         "m_entity": {"$": "STU_B5A0CAF0"},
                         "m_A8D12F28": {
                             "$": "STU_FC99C77E",
                             "m_entity": {"$": "STUConfigVarDynamic", "m_identifier": 61, "m_60DB8F99": true},
                             "m_hardPoint": {"$": "STUConfigVarHardPoint", "m_hardPoint": input["hardpoint"]}
                         }
                     }
                 }}
            ]
        }]
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());

    runtime
        .ecs
        .insert_resource(ScriptEnvResource::new(Arc::clone(&graphs), 0));
    for case in probe["samples"].as_array().unwrap() {
        runtime.pose_mut().movement.yaw = serde_json::from_value(case["yaw"].clone()).unwrap();
        runtime.pose_mut().model_hardpoints = if case["model"].as_bool().unwrap() {
            body.model_geometry(0)
        } else {
            assert_eq!(
                runtime.script_world().body_eye_position(spawn.entity),
                Some([3.25, 4.75, 4.5])
            );
            None
        };
        let component = Component::start(
            Arc::clone(&graphs),
            area,
            Variables::from([(61, Value::Entity(spawn.entity))]),
            vec![Root::new(1, 1)],
            0,
            &mut runtime.script_world(),
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(
            snapshot.variables.get(&60),
            Some(&Value::Bool(case["inside"].as_bool().unwrap())),
            "{case}"
        );
    }
}

#[test]
fn model_hardpoint_query_uses_selected_skin_and_current_owner_pose() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-model-hardpoints-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let body: crate::script_graph::Body = serde_json::from_value(serde_json::json!({
        "name": "Synthetic model", "graphs": [], "weapons": [],
        "model_hardpoints": input["model_hardpoints"],
    }))
    .unwrap();
    let (factory, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    let key = orpheus_core::parse_guid(input["hardpoint"].as_str().unwrap()).unwrap();
    let bone = orpheus_core::parse_guid(input["bone"].as_str().unwrap()).unwrap();
    let local = serde_json::from_value(input["bone_local_point"].clone()).unwrap();
    runtime.pose_mut().position = [3.0, 4.0, 5.0];
    runtime.pose_mut().model_hardpoints = body.model_geometry(0);
    for (yaw, expected) in [(0, [3.25, 4.75, 4.5]), (16384, [2.5, 4.75, 4.75])] {
        runtime.pose_mut().movement.yaw = yaw;
        let point = runtime
            .script_world()
            .body_hardpoint_position(spawn.entity, key)
            .unwrap();
        assert!(
            point
                .iter()
                .zip(expected)
                .all(|(value, target)| (value - target).abs() < 1e-6)
        );
    }
    assert_eq!(
        runtime
            .script_world()
            .body_hardpoint_position(spawn.entity, key + 1),
        None
    );
    assert_eq!(
        runtime
            .script_world()
            .body_hardpoint_position(spawn.entity + 1, key),
        None
    );
    for (yaw, expected) in [(0, [7.0, 12.0, 19.0]), (16384, [17.0, 12.0, 1.0])] {
        runtime.pose_mut().movement.yaw = yaw;
        let point = runtime
            .script_world()
            .body_bone_point(spawn.entity, bone, local)
            .unwrap();
        assert!(
            point
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
    }
    assert_eq!(
        runtime
            .script_world()
            .body_bone_point(spawn.entity, bone + 1, local),
        None
    );
    assert_eq!(
        runtime
            .script_world()
            .body_bone_point(spawn.entity + 1, bone, local),
        None
    );
    let skin = orpheus_core::parse_guid(input["selections"][1].as_str().unwrap()).unwrap();
    runtime.pose_mut().model_hardpoints = body.model_geometry(skin);
    assert_eq!(
        runtime
            .script_world()
            .body_hardpoint_position(spawn.entity, key),
        None
    );
    assert_eq!(
        runtime
            .script_world()
            .body_bone_point(spawn.entity, bone, local),
        None
    );
    runtime.pose_mut().movement.yaw = 0;
    assert_eq!(
        runtime
            .script_world()
            .body_bone_point(spawn.entity, 0, local),
        Some([4.0, 6.0, 8.0])
    );
}

#[test]
fn owner_eye_query_reads_spawn_anchor_then_updates_with_live_crouch_and_spring() {
    use crate::{
        collision_index::SceneTriangle, commands::CROUCH, game_combat::script_eye_position,
        vitals::Death,
    };

    let (factory, spawn) = fixture_body_factory();
    let [x, y, z] = spawn.pose.position;
    let rays = TriangleIndex::new([SceneTriangle {
        vertices: [[0.0, y, 0.0], [0.0, y, 8.0], [8.0, y, 8.0]],
        mask: MOVER_CATEGORY,
        surface: 0,
    }])
    .unwrap();
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        MOVER_CATEGORY,
    )
    .unwrap();
    let standing = [x, y + eye_height(factory.hero, false), z];
    let eye_position = script_eye_position(factory.hero, &mover);
    assert_eq!(eye_position, Some(standing));
    let mut runtime = factory
        .start(OwnerBodySpawn {
            eye_position,
            ..spawn
        })
        .unwrap();
    assert_eq!(
        runtime.script_world().body_eye_position(spawn.entity),
        Some(standing)
    );

    let command = Command {
        frame: spawn.frame + 1,
        buttons: CROUCH,
        ..Command::default()
    };
    mover
        .step(&rays, command, 0.016, |mover, command| {
            runtime.advance(command, mover, BodyStep::Posed).unwrap();
        })
        .unwrap();
    assert!(mover.crouched());
    let spring = f64::from(mover.spring_offset());
    assert_ne!(spring, 0.0);
    let [x, y, z] = mover.pose().position;
    let crouched = [x, y + (eye_height(factory.hero, true) + spring), z];
    assert_ne!(crouched, mover.pose().position);
    assert_ne!(crouched, standing);
    assert_eq!(
        runtime.script_world().body_eye_position(spawn.entity),
        Some(crouched)
    );

    assert!(
        runtime
            .receive_damage(
                1_000.0,
                Death {
                    time: 0.0,
                    frame: command.frame,
                    killer: 0,
                },
                &crate::script_init::HitTags::EMPTY
            )
            .killed
    );
    assert_eq!(runtime.script_world().body_eye_position(spawn.entity), None);
}

#[test]
fn authored_player_facing_claims_seed_the_mover_and_release_with_runtime() {
    use crate::{
        contact_world::ContactWorld,
        game_combat::{PlayerBodyState, RoomSimulation},
        game_replication::BodyId,
        mover_settings::MoverSettings,
        script_expr::StackPriority,
        script_init::AiFacing,
    };
    use serde_json::json;

    let (mut factory, spawn) = fixture_body_factory();
    let bundle = json!({
        "version": 1, "missing": [], "bodies": {},
        "graphs": [{
            "index": 87, "items": 2, "entries": [0], "states": [1], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {"m_nodesBitCount": 2, "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
            "nodes": [
                {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "class": "STUStatescriptEntry",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_inPlug"]]}}},
                {"pos": 1, "rid": 1, "uid": 1, "remote": -1, "class": "authored.native_facing",
                    "state": 0, "server_only": true, "client_only": false,
                    "state_behavior": "facing_claim", "fields": {
                        "direction": {"$": "STUConfigVarDynamic", "m_identifier": 42,
                            "m_60DB8F99": true},
                        "priority": {"level": 17, "above_equals": false}}}
            ]
        }]
    });
    factory.graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    factory.roots = vec![Root::new(1, 87)];
    factory.variables.insert(42, Value::Vector([1.0, 0.0, 0.0]));
    let mut runtime = factory.start(spawn).unwrap();
    assert!(runtime.snapshot().unwrap().initialization_complete());
    assert_eq!(runtime.authored_facing(), Some([16_384, 0]));
    let first = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 87,
        node: Some(1),
    };
    let second = Site {
        node: Some(2),
        ..first
    };
    let record = AiFacing {
        target: spawn.entity,
        direction: [-1.0, 0.0, 0.0],
        priority: StackPriority {
            level: 17,
            above_equals: false,
        },
    };
    assert_eq!(
        runtime
            .script_world()
            .set_facing_claim(second, record, true),
        Some(true)
    );
    assert_eq!(runtime.authored_facing(), Some([16_384, 0]));
    assert_eq!(
        runtime.script_world().set_facing_claim(first, record, true),
        Some(true)
    );
    assert_eq!(runtime.authored_facing(), Some([-16_384, 0]));
    let later = AiFacing {
        direction: [0.0, 1.0, 0.0],
        priority: StackPriority {
            above_equals: true,
            ..record.priority
        },
        ..record
    };
    assert_eq!(
        runtime.script_world().set_facing_claim(second, later, true),
        Some(true)
    );
    assert_eq!(runtime.authored_facing(), Some([0, -16_384]));
    assert_eq!(
        runtime
            .script_world()
            .set_facing_claim(second, later, false),
        Some(true)
    );
    assert_eq!(runtime.authored_facing(), Some([-16_384, 0]));
    assert_eq!(
        runtime.script_world().set_facing_claim(
            Site {
                entity: spawn.controller,
                ..first
            },
            record,
            true
        ),
        None
    );
    assert_eq!(
        runtime.script_world().set_facing_claim(
            second,
            AiFacing {
                target: spawn.controller,
                ..record
            },
            true
        ),
        Some(false)
    );
    assert_eq!(
        runtime.script_world().set_facing_claim(
            second,
            AiFacing {
                direction: [0.0; 3],
                ..record
            },
            true
        ),
        Some(false)
    );
    let east = AiFacing {
        direction: [1.0, 0.0, 0.0],
        ..record
    };
    assert_eq!(
        runtime.script_world().set_facing_claim(first, east, true),
        Some(true)
    );

    let ground = crate::collision_index::TriangleIndex::new(Vec::new()).unwrap();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        MOVER_CATEGORY,
    )
    .unwrap();
    let id = BodyId {
        entity: spawn.entity,
        generation: 1,
    };
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        id,
        spawn.controller,
        0,
        0,
        factory.hero,
        mover,
        Some(Box::new(runtime)),
        spawn.frame,
        None,
    ))
    .unwrap();
    let body = room.player_body_mut(id).unwrap();
    body.mover
        .step(
            &ground,
            Command {
                frame: spawn.frame + 1,
                yaw: 1234,
                pitch: 5678,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(
        [body.mover.pose().yaw, body.mover.pose().pitch],
        [16_384, 0]
    );
    body.mover.set_cinematic_aim(Some([-1234, -5678]));
    body.mover
        .step(
            &ground,
            Command {
                frame: spawn.frame + 2,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(
        [body.mover.pose().yaw, body.mover.pose().pitch],
        [-1234, -5678]
    );
    factory
        .variables
        .insert(42, Value::Vector([-1.0, 0.0, 0.0]));
    let replacement = BodyId {
        generation: 2,
        ..id
    };
    let replacement_runtime = factory.start(spawn).unwrap();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        MOVER_CATEGORY,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        replacement,
        spawn.controller,
        0,
        0,
        factory.hero,
        mover,
        Some(Box::new(replacement_runtime)),
        spawn.frame,
        None,
    ))
    .unwrap();
    assert!(room.player_body(id).is_none());
    let body = room.player_body_mut(replacement).unwrap();
    body.mover
        .step(
            &ground,
            Command {
                frame: spawn.frame + 3,
                yaw: 4321,
                pitch: -1234,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(
        [body.mover.pose().yaw, body.mover.pose().pitch],
        [-16_384, 0]
    );
    assert!(room.clear_player_runtime(replacement));
    let body = room.player_body_mut(replacement).unwrap();
    body.mover
        .step(
            &ground,
            Command {
                frame: spawn.frame + 4,
                yaw: 4321,
                pitch: -1234,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(
        [body.mover.pose().yaw, body.mover.pose().pitch],
        [4321, -1234]
    );

    let mut dead = factory.start(spawn).unwrap();
    dead.receive_damage(
        10_000.0,
        crate::vitals::Death {
            frame: spawn.frame,
            time: 0.0,
            killer: 0,
        },
        &crate::script_init::HitTags::EMPTY,
    );
    assert_eq!(dead.authored_facing(), None);
    assert_eq!(
        dead.script_world().set_facing_claim(second, east, true),
        Some(false)
    );
    assert_eq!(
        dead.script_world().set_facing_claim(first, east, false),
        Some(true)
    );
    assert!(dead.motion_outbox().facing_claims.is_empty());
}
