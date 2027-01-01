use super::*;

#[test]
fn recipient_scripts_resolve_foreign_instigators_from_the_frozen_controller_map() {
    use crate::{
        contact_world::ContactWorld,
        game_clock::FIRST_TICK,
        game_combat::{
            PlayerBodyState,
            tests::{fixture_bots, fixture_ground},
        },
        game_replication::BodyId,
        mover::Mover,
        mover_settings::MoverSettings,
        script_expr::EntityRelation,
        script_graph::RoomSpatialNeeds,
        script_init::Site,
    };
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/foreign-controller-body-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let player = input["player_body"].as_u64().unwrap() as u32;
    let controller = input["controller"].as_u64().unwrap() as u32;
    let unknown = input["unknown_controller"].as_u64().unwrap() as u32;
    let graph = input["graph"].as_u64().unwrap() as u32;
    let graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version": 1, "bodies": {}, "missing": [],
                "entities": {"0x02": {"name": "Fixture recipient", "weapons": [], "graphs": [{"graph": graph, "m_75408640": 0}]}},
                "graphs": [{
                    "index": graph, "items": 2, "entries": [0], "states": [1], "remote": [], "sync_vars": [],
                    "containers": {}, "unknown_nodes": [], "fields": {},
                    "header": {"m_nodesBitCount": 2, "m_statesBitCount": 2, "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
                    "nodes": [
                        {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "state": null,
                            "server_only": false, "client_only": false, "class": "STUStatescriptEntry",
                            "fields": {"m_outPlug": {"$": "STUStatescriptOutputPlug", "links": [[1, "m_beginPlug"]]}}},
                        {"pos": 1, "rid": 1, "uid": 1, "remote": -1, "state": 0,
                            "server_only": false, "client_only": false, "class": "STUStatescriptStateWait",
                            "fields": {"m_2BBEEAB8": 1,
                                "m_timeout": {"$": "STUConfigVarFloat", "m_value": 3600.0},
                                "m_beginPlug": {"$": "STUStatescriptInputPlug", "links": []}}}
                    ]
                }]
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let mut bots = fixture_bots();
    bots.truncate(1);
    let recipient = bots[0].entity;
    assert_ne!(recipient, player);
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        0,
    );
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [3.0, 0.0, 0.0],
        0,
        0x18,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        BodyId {
            entity: player,
            generation: 1,
        },
        controller,
        0,
        0,
        0,
        mover,
        None,
        FIRST_TICK,
        None,
    ))
    .unwrap();
    room.prepare_spatial_frame(FIRST_TICK).unwrap();
    let frame = room.spatial_frame().unwrap();
    let mut state = room
        .world
        .get_mut::<crate::game_combat::BotState>(room.actors_index().by_wire[&recipient])
        .unwrap();
    let script = state.stock_script.as_mut().unwrap();
    script.set_spatial_frame(frame);
    assert!(
        script.component.snapshot().unwrap().instances[&1]
            .states
            .get(&0)
            .is_some_and(|state| state.active),
        "the fixture must provide a live source state"
    );
    let read = |script: &mut StockBotScript, entity| {
        let mut host =
            crate::room_script_world::RoomScriptWorld::new(&mut script.ecs, script.subject);
        script
            .component
            .set_entity_variable(400, Value::Entity(entity), &mut host)
            .unwrap();
        script.component.evaluate_state_config(
            1,
            0,
            &json!({"$": "STU_0AC15F78", "m_entity": {
                "$": "STUConfigVarDynamic", "m_identifier": 400, "m_60DB8F99": 1
            }}),
            &mut host,
        )
    };
    {
        // The shared hero body graph reads this entity's variables on a weapon kill.
        let mut host =
            crate::room_script_world::RoomScriptWorld::new(&mut script.ecs, script.subject);
        let mode_entity = json!({"$": "STU_9622CAD6", "m_EE729DCB": 0});
        assert_eq!(
            script
                .component
                .evaluate_state_config(1, 0, &mode_entity, &mut host),
            Ok(Value::Entity(0))
        );
    }
    assert_eq!(read(script, controller), Ok(Value::Entity(player)));
    assert_eq!(read(script, 0), Ok(Value::Entity(0)));
    assert!(read(script, unknown).is_err());
    assert!(read(script, recipient).is_err());
    let site = Site {
        entity: recipient,
        instance: 1,
        graph,
        node: Some(1),
    };
    {
        let mut host =
            crate::room_script_world::RoomScriptWorld::new(&mut script.ecs, script.subject);
        assert_eq!(host.creation_primary_possessor(site, recipient), Some(0));
        assert_eq!(
            host.creation_primary_possessor(site, player),
            Some(controller)
        );
        assert_eq!(
            host.creation_primary_possessor(site, controller),
            Some(controller)
        );
        assert_eq!(host.creation_primary_possessor(site, 0), Some(0));
        assert_eq!(host.creation_primary_possessor(site, unknown), None);
        assert_eq!(
            host.creation_primary_possessor(
                Site {
                    entity: player,
                    ..site
                },
                player
            ),
            None
        );
    }
    if let Some(mut sub) = script
        .ecs
        .get_mut::<crate::room_script_world::components::ScriptSubjectComponent>(script.subject)
    {
        sub.controller = unknown;
    }
    let mut host = crate::room_script_world::RoomScriptWorld::new(&mut script.ecs, script.subject);
    assert_eq!(
        host.creation_primary_possessor(site, recipient),
        Some(unknown)
    );
    assert_eq!(
        host.creation_primary_possessor(site, unknown),
        Some(unknown)
    );
    assert_eq!(
        host.related_entity(site, EntityRelation::AiControlEntity, recipient),
        Some(0)
    );
}

#[test]
fn stock_recipient_hostility_uses_the_applying_actor_and_captured_room_rules() {
    use crate::script_init::Site;
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/support-status-hostility-v1.json"
    ))
    .unwrap();
    let graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version": 1, "missing": [], "bodies": {}, "graphs": [],
                "entities": {"0x02": {"name": "Synthetic recipient", "graphs": [], "weapons": []}}
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let catalog = StockBotCatalog {
        graphs,
        codecs: Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        mode: 1,
        anim_timing: None,
    };
    for case in contract["cases"].as_array().unwrap() {
        let bots = BotCatalog::from_json(
            &json!({
                "heroes": {"0x01": {"name": "Synthetic recipient", "body": "0x02", "health": 100}},
                "maps": {"0x03": {"hints": {}, "spawners": [
                    {"hero": "0x01", "team": case["recipient_team"], "position": [1, 0, 0],
                        "rotation": [0, 0, 0, 1], "graphs": []},
                    {"hero": "0x01", "team": case["source_team"], "position": [2, 0, 0],
                        "rotation": [0, 0, 0, 1], "graphs": []}
                ]}}
            })
            .to_string(),
        )
        .unwrap()
        .make(3, |_| Default::default());
        let recipient = bots[0].entity;
        let source = bots[1].entity;
        let mut room = RoomSimulation::new(bots).unwrap();
        room.enable_spatial_queries(
            case["free_for_all"].as_bool().unwrap(),
            Arc::new(super::super::super::tests::fixture_ground()),
            crate::script_graph::RoomSpatialNeeds::Queries,
        );
        room.prepare_spatial_frame(10).unwrap();
        let mut script = StockBotScript::start(
            &catalog,
            &room.state_mut(recipient).unwrap().unwrap().bot,
            10,
            BodyEntry::Initial,
        )
        .unwrap();
        {
            let mut env = script
                .ecs
                .resource_mut::<crate::room_script_world::components::ScriptEnvResource>();
            env.spatial_frame = room.spatial_frame();
            env.free_for_all = case["free_for_all"].as_bool().unwrap();
        }
        let host = crate::room_script_world::RoomScriptWorld::new(&mut script.ecs, script.subject);
        let site = Site {
            entity: recipient,
            instance: 1,
            graph: 1,
            node: Some(1),
        };
        let expected = Some(case["hostile"].as_bool().unwrap());
        assert_eq!(
            host.entities_hostile(site, source, recipient, false),
            expected,
            "{case}"
        );
        assert_eq!(
            host.entities_friendly(site, source, recipient, false),
            expected.map(|hostile| !hostile)
        );
        assert_eq!(host.entities_friendly(site, source, 0, false), None);
        assert_eq!(
            host.entities_friendly(site, source, 0xa000_ffff, false),
            None
        );
        assert_eq!(host.entities_friendly(site, source, recipient, true), None);
        assert_eq!(
            host.entities_hostile(site, recipient, source, false),
            expected,
            "{case}"
        );
        assert_eq!(
            host.entities_hostile(site, recipient, recipient, false),
            Some(false)
        );
        assert_eq!(host.entities_hostile(site, source, 0, false), Some(false));
        assert_eq!(
            host.entities_hostile(site, source, 0xa000_ffff, false),
            None
        );
        assert_eq!(
            host.entities_hostile(
                Site {
                    entity: recipient + 77,
                    ..site
                },
                source,
                recipient,
                false
            ),
            None
        );
    }
}

#[test]
fn npc_recipient_move_to_uses_native_scale_and_finishes_under_stun() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        contact_mesh::ContactMesh,
        contact_world::{ContactWorld, StaticGeometry, StaticShape},
        game_combat::tests::{fixture_bots, fixture_ground},
        mover_settings::MoverCatalog,
        scene_assets::BotQueries,
        script_codecs::CodecTable,
    };
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/npc-recipient-move-to-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&input["bundle"]).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    let ground = fixture_ground();
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_1403,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let destination: [f64; 3] = serde_json::from_value(input["destination"].clone()).unwrap();
    for blocked in [false, true] {
        let shapes = if blocked {
            let wall = &input["wall"];
            let mesh = Mesh {
                vertices: serde_json::from_value(wall["vertices"].clone()).unwrap(),
                triangles: wall["triangles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|corners| Triangle {
                        corners: serde_json::from_value(corners.clone()).unwrap(),
                        wings: [-1; 3],
                        mask: 0x18,
                        surface: 0,
                    })
                    .collect(),
            };
            vec![
                StaticShape::new(
                    StaticGeometry::Mesh(Arc::new(
                        ContactMesh::new(mesh, [1.0; 3], u16::MAX).unwrap(),
                    )),
                    None,
                )
                .unwrap(),
            ]
        } else {
            Vec::new()
        };
        let contacts = Arc::new(ContactWorld::new(shapes).unwrap());
        let queries = BotQueries::new(false, &movers, &ground, Some(&contacts));
        let mut bots = fixture_bots();
        bots.truncate(1);
        let wire = bots[0].entity;
        bots[0].stun_for(1000, 500);
        let start = bots[0].position;
        let yaw = bots[0].yaw;
        let mut room = RoomSimulation::new(bots).unwrap();
        room.enable_stock_bot_scripts(Arc::clone(&graphs), Arc::clone(&codecs), 0);
        {
            let state = room.state_mut(wire).unwrap().unwrap();
            let script = state.stock_script.as_mut().unwrap();
            let instance = *script
                .component
                .snapshot()
                .unwrap()
                .instances
                .iter()
                .find(|(_, instance)| instance.graph == input["graph"].as_u64().unwrap() as u32)
                .unwrap()
                .0;
            {
                let mut host =
                    crate::room_script_world::RoomScriptWorld::new(&mut script.ecs, script.subject);
                script
                    .component
                    .begin_state(instance, 0, &mut host)
                    .unwrap();
            }
            let request = script
                .owner_move()
                .expect("ordinary NPC admits recipient MoveTo");
            assert_eq!((request.1, request.2), (destination, 1.0));
            let site = crate::script_init::Site {
                entity: wire,
                instance: request.0.instance,
                graph: input["graph"].as_u64().unwrap() as u32,
                node: Some(0),
            };
            let mut host =
                crate::room_script_world::RoomScriptWorld::new(&mut script.ecs, script.subject);
            assert_eq!(
                crate::script_init::WorldEntities::body_scale(&mut host, site, wire, &Value::Null),
                Some(1.0)
            );
            assert_eq!(
                crate::script_init::WorldEntities::body_scale(
                    &mut host,
                    site,
                    wire,
                    &Value::Float(2.0)
                ),
                None
            );
            assert_eq!(
                crate::script_init::WorldEntities::body_scale(
                    &mut host,
                    site,
                    wire + 7,
                    &Value::Null
                ),
                None
            );
        }
        let mut completed = false;
        for tick in 1001..1001 + input["ticks"].as_u64().unwrap() as u32 {
            room.advance_stock_bots(&queries, tick);
            let state = room.state_mut(wire).unwrap().unwrap();
            let script = state.stock_script.as_ref().unwrap();
            assert!(
                !script.faulted,
                "{:?}",
                script.component.snapshot().map(|s| &s.diagnostics)
            );
            let expected = if blocked {
                input["blocked_value"].as_i64().unwrap()
            } else {
                input["arrival_value"].as_i64().unwrap()
            };
            if script
                .component
                .snapshot()
                .unwrap()
                .variables
                .get(&(input["done_variable"].as_u64().unwrap() as u32))
                == Some(&Value::Integer(expected))
            {
                assert!(script.owner_move().is_none());
                assert_eq!(state.bot.yaw, yaw, "a forced drive preserves facing");
                assert_eq!(
                    state.bot.velocity,
                    serde_json::from_value::<[f64; 3]>(
                        contract["expected"]["velocity_after_completion"].clone()
                    )
                    .unwrap()
                );
                let travelled = (state.bot.position[2] - start[2]).abs();
                assert!(travelled > contract["expected"]["minimum_travel_m"].as_f64().unwrap());
                if blocked {
                    assert!(
                        state.bot.position[2]
                            < contract["expected"]["blocked_max_z"].as_f64().unwrap()
                    );
                } else {
                    assert!(
                        (state.bot.position[2] - destination[2]).abs()
                            < contract["expected"]["arrival_distance_max"]
                                .as_f64()
                                .unwrap()
                    );
                }
                completed = true;
                break;
            }
        }
        let state = room.state_mut(wire).unwrap().unwrap();
        let script = state.stock_script.as_ref().unwrap();
        assert!(
            completed,
            "blocked={blocked}, at={:?}, drive={:?}, vars={:?}",
            state.bot.position,
            script.owner_move(),
            script.component.snapshot().map(|s| &s.variables)
        );
    }
}

#[test]
fn practice_target_hero_body_mounts_weapon_manager_and_slots() {
    let empty_graph = |index| {
        json!({
            "index": index, "items": 0, "nodes": [], "entries": [], "states": [],
            "remote": [], "sync_vars": [], "containers": {}, "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 1, "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 1, "m_syncVarsBitCount": 1
            }
        })
    };
    let shared_base = 0x0041;
    let hero_only = 0x0042;
    let weapon_manager = 0x0043;
    let primary_weapon = 0x0044;
    let bundle = json!({
        "version": 1, "missing": [], "entities": {},
        "bodies": {
            "0x0400000000000101": {
                "hero": "0x02E0000000000001",
                "name": "Hero A",
                "graphs": [
                    {"graph": shared_base, "m_75408640": 0},
                    {"graph": hero_only, "m_75408640": 0}
                ],
                "manager": weapon_manager,
                "weapons": [null, primary_weapon]
            },
            "0x0400000000000102": {
                "hero": "0x02E0000000000002",
                "name": "Hero B",
                "graphs": [{"graph": shared_base, "m_75408640": 0}],
                "manager": weapon_manager,
                "weapons": [primary_weapon]
            }
        },
        "graphs": [
            empty_graph(shared_base),
            empty_graph(hero_only),
            empty_graph(weapon_manager),
            empty_graph(primary_weapon)
        ]
    });
    let catalog = StockBotCatalog {
        graphs: Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap()),
        codecs: Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        mode: 1,
        anim_timing: None,
    };
    let mut bot = Bot::practice_target(
        crate::game_bots::BOT_ENTITY,
        0x02e0_0000_0000_0001,
        0x0400_0000_0000_0101,
        "Hero A".into(),
        250.0,
        [0.0, 0.0, 0.0],
        0.0,
        Default::default(),
        10,
    );
    bot.slot = Some(3);
    let script = StockBotScript::start(&catalog, &bot, 10, BodyEntry::Initial).unwrap();
    let snapshot = script.component.snapshot().unwrap();
    let mounted: Vec<(u16, u32)> = snapshot
        .instances
        .iter()
        .map(|(&id, inst)| (id, inst.graph))
        .collect();
    // Preserves authored player_roots instance IDs: shared base (1), skips hero_only (2),
    // mounts weapon manager (3) and weapon slot 1 (4) with slot variable 28 = 1.
    assert_eq!(
        mounted,
        vec![(1, shared_base), (3, weapon_manager), (4, primary_weapon)]
    );
    assert_eq!(
        snapshot.instances[&4].variables.get(&28),
        Some(&Value::Integer(1))
    );
    assert_eq!(
        snapshot.variables.get(&29),
        Some(&Value::Array(vec![Value::Bool(false), Value::Bool(true)]))
    );
    assert_eq!(snapshot.variables.get(&16_515), Some(&Value::Integer(1)));
    assert_eq!(script.subject_comp().controller, bot.controller().unwrap());
    assert_eq!(
        script.subject_comp().body_filter,
        crate::match_scene::HERO_BIT | crate::match_scene::team_bit(1).unwrap()
    );
    let projection = script.projection().unwrap();
    assert!(
        projection
            .encoder
            .project(projection.snapshot, View::Observer)
            .is_ok()
    );
}
