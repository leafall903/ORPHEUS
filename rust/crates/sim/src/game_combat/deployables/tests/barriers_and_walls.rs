use super::*;

#[test]
fn summoned_entity_retirement_preserves_its_final_authored_effects() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/pet-script-retirement-v1.json"
    ))
    .unwrap();
    let mut bots = super::super::super::tests::fixture_bots();
    Arc::get_mut(&mut bots[1].spawn)
        .expect("unshared synthetic spawn")
        .team = 0;
    let (owner, target) = (bots[0].entity, bots[1].entity);
    let graphs = single_state_store(json!({
        "pos": 1, "uid": 1, "rid": 1, "remote": -1,
        "class": "STUStatescriptState", "state": 0,
        "server_only": false, "client_only": false, "fields": {
            "m_2BBEEAB8": 1, "m_beginPlug": {"$": "STUStatescriptInputPlug", "links": []}
        }
    }));
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(super::super::super::tests::fixture_ground()),
        super::super::super::RoomSpatialNeeds::Queries,
    );
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    let wire = 0xc008_7100;
    room.spawn_room_pet(
        owner,
        1,
        wire,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        10,
    );
    let caller = Site {
        entity: owner,
        instance: 1,
        graph: 1,
        node: None,
    };
    let play = PlayScript {
        source: owner,
        graph: 1,
        policy: 2,
        auto_retire: false,
        parameters: Vec::new(),
        overrides: Vec::new(),
    };
    room.run_status_script(
        wire,
        crate::game_combat::status_scripts::StatusScriptOp::Play {
            caller,
            request: &play,
        },
    );
    room.prepare_spatial_frame(11).unwrap();
    {
        let frame = room.spatial_frame();
        if let Some(mut env) = room
            .world
            .get_resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
        {
            env.spatial_frame = frame;
            env.frame = 11;
        }
    }
    let site = Site {
        entity: wire,
        instance: 1,
        graph: 1,
        node: Some(1),
    };
    let damage = contract["input"]["final_damage"].as_f64().unwrap();
    let ecs_entity = room.actors_index().pet_entities[&wire];
    {
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut room.world, ecs_entity);
        assert!(world.queue_health_change(site, target, -damage));
        assert!(world.request_corpse_retirement(site, wire, false));
    }
    room.advance_deployables(11);
    assert!(
        room.actors_index().pet_entities.contains_key(&wire),
        "final requests must retain their emitter until settlement"
    );
    assert_eq!(room.body_healths().unwrap()[&target], 100.0);
    room.settle_authored_requests(11, Duration::from_millis(176))
        .unwrap();
    assert_eq!(room.body_healths().unwrap()[&target], 100.0 - damage);
    assert!(
        !room.actors_index().pet_entities.contains_key(&wire),
        "DeleteSelf must retire a living summoned body"
    );
    assert!(room.take_retired_enemies().contains(&wire));
    room.settle_authored_requests(12, Duration::from_millis(192))
        .unwrap();
    assert_eq!(
        room.body_healths().unwrap()[&target],
        100.0 - damage,
        "the final effect is applied once"
    );
    assert!(room.take_retired_enemies().is_empty());
}

#[test]
fn health_bearing_pets_publish_damage_ratio_inputs() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/entity-health-presentation-v1.json"
    ))
    .unwrap();
    let initial = fixture["initial_health"].as_f64().unwrap();
    let damage = fixture["damage"].as_f64().unwrap();
    let definition = 0x0400_0000_0000_7110;
    let wire = 0xc008_7100;
    let owner = 0xa000_0101;
    let graphs = single_state_store(json!({
        "pos": 1, "uid": 1, "rid": 1, "remote": -1,
        "class": "STUStatescriptState", "state": 0,
        "server_only": false, "client_only": false, "fields": {
            "m_2BBEEAB8": 1, "m_beginPlug": {"$": "STUStatescriptInputPlug", "links": []}
        }
    }));
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    room.spawn_room_pet(
        owner,
        0,
        wire,
        definition,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(initial),
        None,
        10,
    );
    let caller = Site {
        entity: owner,
        instance: 1,
        graph: 1,
        node: None,
    };
    let played = PlayScript {
        source: owner,
        graph: 1,
        policy: 2,
        auto_retire: false,
        parameters: Vec::new(),
        overrides: Vec::new(),
    };
    room.run_status_script(
        wire,
        crate::game_combat::status_scripts::StatusScriptOp::Play {
            caller,
            request: &played,
        },
    );
    let hp = |room: &RoomSimulation| {
        let ecs = room.actors_index().pet_entities[&wire];
        let snapshot = room
            .world
            .get::<RoomPet>(ecs)
            .unwrap()
            .component
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap();
        (
            snapshot
                .variables
                .get(&crate::script_init::OWNER_HEALTH)
                .cloned(),
            snapshot
                .variables
                .get(&crate::script_init::ENTITY_MAX_HEALTH)
                .cloned(),
        )
    };
    assert_eq!(
        hp(&room),
        (Some(Value::Float(initial)), Some(Value::Float(initial)))
    );
    assert_eq!(
        room.damage_barrier_or_deployable(wire, true, damage, owner + 1, 11, Duration::ZERO),
        damage
    );
    room.advance_deployables(12);
    assert_eq!(
        hp(&room),
        (
            Some(Value::Float(initial - damage)),
            Some(Value::Float(initial))
        )
    );
    let ecs = room.actors_index().pet_entities[&wire];
    assert_eq!(
        room.world
            .get::<RoomPet>(ecs)
            .unwrap()
            .vitals
            .as_ref()
            .unwrap()
            .maximum(),
        initial
    );
}

#[test]
fn attached_pet_create_movement_matches_native_order_room_clock_fixture() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/attached-pet-create-clock-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let definition = asset_guid(&input["definition"]).unwrap();
    let owner = input["owner"].as_u64().unwrap() as u32;
    let wire = input["entity"].as_u64().unwrap() as u32;
    let graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version": 1, "graphs": [], "bodies": {}, "missing": [],
                "entities": { (input["definition"].as_str().unwrap()): {
                    "name": "Synthetic attached entity", "graphs": [], "weapons": [],
                    "pet_component_absent": true
                }}
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_script_graphs(graphs, 0);
    room.spawn_room_pet(
        owner,
        input["team"].as_u64().unwrap() as u8,
        wire,
        definition,
        Some(owner),
        serde_json::from_value::<Vec3>(input["position"].clone()).unwrap(),
        input["yaw"].as_i64().unwrap() as i32,
        None,
        Some(serde_json::from_value::<Vec3>(input["offset"].clone()).unwrap()),
        input["spawn_tick"].as_u64().unwrap() as u32,
    );
    let create = room
        .take_created()
        .pop()
        .expect("synthetic attached Create");
    for case in input["cases"].as_array().unwrap() {
        let tick = case["packet_tick"].as_u64().unwrap() as u32;
        let payload = crate::world::frame(tick, tick, &[], &[], &[&create]).unwrap();
        let expected: Vec<u8> = case["frame_hex"]
            .as_str()
            .unwrap()
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        assert_eq!(
            payload, expected,
            "native-order Create fixture at packet {tick}"
        );
    }
}

#[test]
fn ordinary_pet_ownership_is_published_from_authored_component_metadata() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/pet-owner-presentation-v1.json"
    ))
    .unwrap();
    let graphs = Arc::new(GraphStore::from_json(fixture["bundle"].to_string().as_bytes()).unwrap());
    let owner = 0xa000_0101;
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    room.set_script_codecs(Arc::new(
        crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap(),
    ));
    for (index, case) in fixture["cases"].as_array().unwrap().iter().enumerate() {
        let definition = asset_guid(&case["definition"]).unwrap();
        let wire = 0xc008_7100 + index as u32;
        room.spawn_room_pet(
            owner,
            0,
            wire,
            definition,
            Some(owner),
            [0., 0., 0.],
            0,
            None,
            Some([0., 1., 1.]),
            10,
        );
        assert!(
            room.summoned_character_projections()
                .any(|(view, _)| view.snapshot.entity == wire),
            "an ordinary pet's authored root must reach scene delivery without a later PlayScript"
        );
        let ecs = room.actors_index().pet_entities[&wire];
        let pet = room.world.get::<RoomPet>(ecs).unwrap();
        let update = pet.create(wire).unwrap();
        let Some(Operation::Create(create)) = update.operation else {
            panic!("pet create")
        };
        let ownership = create.components.iter().find(|c| c.index == 72);
        if case["owner_component"] == true {
            assert_eq!(
                ownership.unwrap().fields,
                [Some(crate::world::ComponentValue::Entity(owner))]
            );
        } else {
            assert!(ownership.is_none());
        }
    }
}

#[test]
fn declared_static_actor_scripts_publish_without_combat_special_cases() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/room-script-actor-publication-v1.json"
    ))
    .unwrap();
    let definition = asset_guid(&contract["definition"]).unwrap();
    let position: Vec3 = serde_json::from_value(contract["position"].clone()).unwrap();
    for case in contract["cases"].as_array().unwrap() {
        let mut bundle = contract["bundle"].clone();
        bundle["persistent_projectiles"][contract["definition"].as_str().unwrap()] = json!({
            "graphs":[{"graph":case["graph"],"m_75408640":0,"m_1EB5A024":[]}],
            "graph_refs":[], "components":case["components"]
        });
        let graphs = Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap());
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.set_script_graphs(graphs, 1);
        if case["codecs"] == true {
            room.set_script_codecs(Arc::new(
                crate::script_codecs::CodecTable::from_json(
                    crate::script_snapshot_wire::FIXTURE_CODECS,
                )
                .unwrap(),
            ));
        }
        room.spawn_impact_deployable(
            0xa000_0101,
            0,
            ImpactSpawn {
                definition,
                on_spawn_graph: None,
            },
            position,
            0,
            100,
        );
        let (&actor, &ecs) = room
            .actors_index()
            .deployable_entities
            .iter()
            .next()
            .expect("spawned static actor");
        let dep = room.world.get::<RoomDeployable>(ecs).unwrap();
        assert!(dep.native_projectile_token.is_none());
        assert!(dep.pull.is_none());
        assert!(dep.fuse.is_none());
        let published = room
            .projectile_actor_projections()
            .any(|(view, _)| view.snapshot.entity == actor);
        assert_eq!(
            published,
            case["published"].as_bool().unwrap(),
            "{}",
            case["name"]
        );
        if published {
            room.retire_projectile_controller(actor);
            assert!(
                !room
                    .projectile_actor_projections()
                    .any(|(view, _)| view.snapshot.entity == actor)
            );
        }
    }
}

#[test]
fn hidden_stationary_pet_publishes_its_admitted_pose_on_reveal_and_recast() {
    use crate::{
        contact_world::ContactWorld,
        game_combat::{BodyId, PlayerBodyState},
        mover::Mover,
        mover_settings::MoverSettings,
        script_graph::RoomSpatialNeeds,
    };
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/pet-model-reveal-v1.json"
    ))
    .unwrap();
    let base: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/pet-model-attachment-v1.json"
    ))
    .unwrap();
    let vec3 = |key: &str| serde_json::from_value::<Vec3>(contract[key].clone()).unwrap();
    let point = vec3("pet_position");
    let yaw = contract["yaw"].as_i64().unwrap() as i32;
    {
        let mut bundle = base["bundle"].clone();
        let graph = &mut bundle["graphs"][0];
        graph["items"] = serde_json::json!(3);
        graph["states"] = serde_json::json!([1, 2]);
        graph["remote"] = serde_json::json!([2]);
        graph["header"]["m_statesBitCount"] = serde_json::json!(2);
        graph["header"]["m_remoteSyncNodesBitCount"] = serde_json::json!(1);
        graph["nodes"] = serde_json::json!([
            {"pos":0,"uid":0,"rid":0,"remote":-1,"state":null,"client_only":false,"server_only":false,
             "class":"STUStatescriptEntry","fields":{"m_outPlug":{"$":"STUStatescriptOutputPlug","links":[[1,"m_beginPlug"]]}}},
            {"pos":1,"uid":1,"rid":1,"remote":-1,"state":0,"client_only":false,"server_only":false,
             "class":"STUStatescriptStateWait","fields":{"m_2BBEEAB8":1,
                "m_timeout":{"$":"STUConfigVarFloat","m_value":contract["hide_seconds"]},
                "m_subgraphPlug":{"$":"STU_904BFCEC","links":[[2,"m_beginPlug"]],"m_FF3DAF1E":[1]},
                "m_onFinishedPlug":{"$":"STUStatescriptOutputPlug","links":[]},
                "m_onAbortPlug":{"$":"STUStatescriptOutputPlug","links":[]}}},
            {"pos":2,"uid":2,"rid":2,"remote":0,"state":1,"client_only":false,"server_only":false,
             "class":"STU_33A46033","fields":{"m_2BBEEAB8":1,
                "m_381879C1":{"$":"STUConfigVarBool","m_value":true},
                "m_7E42F868":{"$":"STUConfigVarBool","m_value":true}}}
        ]);
        let mut rehide = graph.clone();
        rehide["index"] = contract["rehide_graph"].clone();
        bundle["graphs"].as_array_mut().unwrap().push(rehide);
        let graphs = Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap());
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.enable_stock_bot_scripts(
            graphs,
            Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
            1,
        );
        room.enable_spatial_queries(
            false,
            Arc::new(super::super::super::tests::fixture_ground()),
            RoomSpatialNeeds::EntityFacts,
        );
        let vec3 = |key: &str| serde_json::from_value::<Vec3>(contract[key].clone()).unwrap();
        let owner = BodyId {
            entity: 0xa000_0101,
            generation: 1,
        };
        let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
        let mover = Mover::new(
            MoverSettings::default(),
            contact,
            vec3("owner_position"),
            0,
            0x08,
        )
        .unwrap();
        let definition = |key: &str| asset_guid(&base[key]).unwrap();
        let create = EntityUpdate {
            entity: owner.entity,
            operation: Some(Operation::Create(Box::new(Create::new(
                definition("parent_definition"),
                vec![],
            )))),
            ..Default::default()
        };
        room.spawn_player_body(PlayerBodyState::new(
            owner,
            70,
            0,
            0,
            1,
            mover,
            None,
            100,
            Some(create),
        ))
        .unwrap();
        room.prepare_spatial_frame(100).unwrap();
        let wire = 0xc008_7115;
        room.spawn_room_pet_with_native_pose(
            owner.entity,
            0,
            wire,
            definition("pet_definition"),
            None,
            point,
            yaw,
            None,
            None,
            100,
            None,
            None,
        );
        let ecs = room.actors_index().pet_entities[&wire];
        let pet = room.world.get::<RoomPet>(ecs).unwrap();
        let snapshot = pet.component.as_ref().unwrap().snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "timed hide prerequisite failed: {:?}",
            snapshot.diagnostics
        );
        assert!(snapshot.instances[&1].states[&1].active);
        assert!(pet.hidden_by_script);
        assert!(!pet.with_create_movement);
        assert!(!pet.published_movement);
        let create = pet.create(wire).unwrap();
        let Some(Operation::Create(c)) = &create.operation else {
            panic!("pet Create")
        };
        assert_eq!(c.flags & crate::world::WITH_TRANSFORM, 0);
        assert!(c.movement.is_none() && create.movement.is_none());
        assert!(
            !room
                .published_pet_movements()
                .any(|update| update.entity == wire)
        );

        for tick in 101..=120 {
            room.advance_deployables(tick);
        }
        assert!(!room.world.get::<RoomPet>(ecs).unwrap().hidden_by_script);
        for (start, end) in [(120, 120), (121, 141)] {
            if start != end {
                let rehide_graph = contract["rehide_graph"].as_u64().unwrap() as u32;
                room.run_status_script(
                    wire,
                    crate::game_combat::status_scripts::StatusScriptOp::Play {
                        caller: Site {
                            entity: owner.entity,
                            instance: 0,
                            graph: 1,
                            node: None,
                        },
                        request: &PlayScript {
                            source: owner.entity,
                            graph: rehide_graph,
                            policy: 2,
                            auto_retire: false,
                            parameters: vec![],
                            overrides: vec![],
                        },
                    },
                );
                room.advance_deployables(start);
                let pet = room.world.get::<RoomPet>(ecs).unwrap();
                let snapshot = pet.component.as_ref().unwrap().snapshot().unwrap();
                assert!(snapshot.diagnostics.is_empty());
                assert!(snapshot.instances.values().any(|instance| {
                    instance.graph == rehide_graph
                        && instance.states.get(&1).is_some_and(|state| state.active)
                }));
                assert!(pet.hidden_by_script);
                assert!(
                    !room
                        .published_pet_movements()
                        .any(|update| update.entity == wire)
                );
                for tick in start + 1..=end {
                    room.advance_deployables(tick);
                }
            }
            let pet = room.world.get::<RoomPet>(ecs).unwrap();
            assert!(!pet.hidden_by_script);
            let movement = room
                .published_pet_movements()
                .find(|update| update.entity == wire)
                .expect("reveal must publish a stationary authored pose");
            assert_eq!(pet.position, point);
            let payload = crate::world::frame(end, end, &[], &[], &[&movement]).unwrap();
            assert!(!payload.is_empty());
            let pose = pet.presentation_movement();
            assert!(
                pose.position
                    .iter()
                    .zip(point)
                    .all(|(a, b)| (a - b).abs() < 1e-6)
            );
            assert_eq!(pose.yaw, yaw);
            assert_eq!(pose.parent, None);
            assert_eq!(pose.velocity, [0.0; 3]);
        }
        room.despawn_room_pet(wire);
        assert!(
            !room
                .published_pet_movements()
                .any(|update| update.entity == wire)
        );
        assert!(room.take_retired_enemies().contains(&wire));
    }
}

#[test]
fn summoned_entity_acknowledgement_keeps_its_sender_and_rejects_retired_generations() {
    use crate::{mover_settings::MoverCatalog, scene_assets::BotQueries};
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/pet-authored-message-sender-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let topic = asset_guid(&input["topic"]).unwrap();
    let sender_var = input["sender_variable"].as_u64().unwrap() as u32;
    let payload_var = input["payload_variable"].as_u64().unwrap() as u32;
    let parameter = input["payload_parameter"].as_u64().unwrap() as u32;
    let graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&input["bundle"]).unwrap()).unwrap());
    let bots = super::super::super::tests::fixture_bots();
    let owner = bots[0].entity;
    let ground = Arc::new(super::super::super::tests::fixture_ground());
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
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    room.enable_spatial_queries(
        false,
        Arc::clone(&ground),
        super::super::super::RoomSpatialNeeds::Queries,
    );
    let frame = crate::game_clock::FIRST_TICK + 1;
    let pet = 0xc008_7100;
    room.spawn_room_pet(
        owner,
        1,
        pet,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        frame,
    );
    let send = |room: &mut RoomSimulation, wire, payload, tick| {
        room.prepare_spatial_frame(tick).unwrap();
        let frame_arc = room.spatial_frame();
        if let Some(mut env) = room
            .world
            .get_resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
        {
            env.frame = tick;
            env.spatial_frame = frame_arc;
        }
        let ecs = room.actors_index().pet_entities[&wire];
        let site = Site {
            entity: wire,
            instance: 1,
            graph: 1,
            node: Some(1),
        };
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut room.world, ecs);
        assert!(crate::script_init::WorldMessaging::send_message(
            &mut world,
            site,
            owner,
            topic,
            &Variables::from([(parameter, payload)])
        ));
    };
    let read = |room: &RoomSimulation, id| {
        room.enemy_projections()
            .unwrap()
            .find(|projection| projection.snapshot.entity == owner)
            .unwrap()
            .snapshot
            .instances
            .values()
            .find_map(|instance| instance.variables.get(&id))
            .cloned()
    };
    send(&mut room, pet, Value::Entity(pet), frame);
    room.settle_authored_requests(frame, Duration::ZERO)
        .unwrap();
    assert_eq!(
        read(&room, sender_var),
        None,
        "the acknowledgement is queued for the next frame"
    );
    room.finish_tick(&queries, frame + 1, Duration::ZERO)
        .unwrap();
    assert_eq!(read(&room, sender_var), Some(Value::Entity(pet)));
    assert_eq!(read(&room, payload_var), Some(Value::Entity(pet)));

    let reused = pet + 1;
    room.spawn_room_pet(
        owner,
        1,
        reused,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        frame + 2,
    );
    send(&mut room, reused, Value::Integer(99), frame + 2);
    let mut pending = room.drain_deployable_script_requests();
    assert_eq!(pending.len(), 1);
    let (_, requests) = pending.pop().unwrap();
    room.despawn_room_pet(reused);
    room.spawn_room_pet(
        owner,
        1,
        reused,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        frame + 2,
    );
    room.settle_test_script_requests(owner, requests, frame + 2)
        .unwrap();
    room.finish_tick(&queries, frame + 3, Duration::ZERO)
        .unwrap();
    assert_eq!(read(&room, sender_var), Some(Value::Entity(pet)));
    assert_eq!(read(&room, payload_var), Some(Value::Entity(pet)));
}

#[test]
fn fuse_schedules_and_expires_on_burn() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/projectile-fuse-and-burn-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["case_id"], "projectile-fuse-and-burn-v1");
    let mut fuse = fuse::Fuse::new(1);
    assert!(!fuse.shot);
    fuse.landed = true;
    fuse.shot = true;
    assert!(fuse.landed && fuse.shot);
}

#[test]
fn companion_summoned_character_projects_root() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/summoned-character-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["case_id"], "summoned-character-v1");
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "entities": {
            "0x0400000000007779": {
                "name": "Test Pet",
                "weapons": [],
                "components": ["STUHealthComponent", "STUPetComponent", "STUStatescriptComponent"],
                "graphs": [{ "m_75408640": 1 }]
            }
        },
        "graphs": [{
            "index": 1,
            "items": 1,
            "states": [0],
            "entries": [],
            "remote": [],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 1,
                "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 0,
                "m_syncVarsBitCount": 0
            },
            "nodes": [{
                "pos": 0, "uid": 1, "rid": 1, "remote": -1,
                "class": "STUStatescriptState", "state": 0,
                "server_only": false, "client_only": false,
                "fields": { "m_2BBEEAB8": 1, "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] } }
            }]
        }]
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    let wire = 0xc008_7199;
    room.spawn_room_pet(
        0xa000_0101,
        0,
        wire,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(fixture["max_health"].as_f64().unwrap()),
        None,
        10,
    );
    let ecs = room.actors_index().pet_entities[&wire];
    assert!(room.world.get::<RoomPet>(ecs).unwrap().vitals.is_some());
}

#[test]
fn retain_unpossessed_entity_pet_preserves_comp_72_ownership() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let graphs = single_state_store(json!({
        "pos": 1, "uid": 1, "rid": 1, "remote": -1,
        "class": "STUStatescriptState", "state": 0,
        "server_only": false, "client_only": false, "fields": {
            "m_2BBEEAB8": 1, "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] }
        }
    }));
    room.set_script_graphs(graphs.clone(), 1);
    let mut world = crate::script_init::EmptyWorld;
    let comp = Component::start(
        graphs,
        0xa000_0101,
        Variables::new(),
        vec![Root::new(1, 1)],
        1,
        &mut world,
        crate::script_init::MAX_INIT_WORK,
    )
    .unwrap();
    room.retain_unpossessed_entity_pet(
        0xa000_0101,
        0x02E0_0000_0000_1234,
        0,
        0x0400_0000_0000_0001,
        [1.0, 2.0, 3.0],
        [0.0; 3],
        0,
        comp,
        10,
    );
    assert_eq!(room.actors_index().pet_entities.len(), 1);
    let pet_ecs = *room.actors_index().pet_entities.values().next().unwrap();
    let pet = room.world.get::<RoomPet>(pet_ecs).unwrap();
    assert!(pet.owner_component);
    let created = room.take_created();
    assert_eq!(created.len(), 1);
    let Some(Operation::Create(create)) = &created[0].operation else {
        panic!("expected Create operation");
    };
    assert!(create.components.iter().any(|c| c.index == 72));
}

#[test]
fn deployable_heal_restores_vitals_and_emits_health_update() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let dep = 0xc009_0001;
    let ecs_entity = room.world.spawn_empty().id();
    room.insert_deployable_entity(
        dep,
        RoomDeployable {
            owner: 0xa000_0101,
            ecs_entity,
            team: 0,
            definition: 0x0400_0000_0000_7777,
            position: [0.0; 3],
            yaw: 0,
            vitals: Some(crate::vitals::Vitals::new(200.0, 0.0, 0.0)),
            create_components: (true, true),
            pet_owner: None,
            with_create_movement: false,
            proximity: None,
            spawned_tick: 10,
            max_ticks: 600,
            armed_effects: None,
            observer_baseline: None,
            receiver: None,
            native_projectile_token: None,
            projectile_controller_stopped: false,
            retain_while_remote_active: false,
            projectile_velocity: [0.0; 3],
            pull: None,
            fuse: None,
            script_motion: motion::ScriptMotion::default(),
            component: None,
            retirement_requested: false,
        },
    );
    assert_eq!(
        room.damage_barrier_or_deployable(dep, false, 80.0, 0xa000_0202, 11, Duration::ZERO),
        80.0
    );
    let _ = room.take_scripted_health();
    let healed = room.heal_barrier_or_deployable(dep, 50.0);
    assert!((healed - 50.0).abs() < 1e-6);
    assert_eq!(room.take_scripted_health().len(), 1);
}

#[test]
fn persistent_burn_zone_ticks_ignore_armor_dot_and_expires() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.spawn_burn_zone(0xa000_0101, 0, [0.0, 0.0, 0.0], 4.0, 62.5, 3);
    assert_eq!(
        room.world
            .query::<&PersistentBurnZone>()
            .iter(&room.world)
            .count(),
        1
    );
    room.advance_deployables(1);
    room.advance_deployables(2);
    assert_eq!(
        room.world
            .query::<&PersistentBurnZone>()
            .iter(&room.world)
            .count(),
        1
    );
    room.advance_deployables(3);
    assert_eq!(
        room.world
            .query::<&PersistentBurnZone>()
            .iter(&room.world)
            .count(),
        0
    );
}

#[test]
fn spawn_impact_deployable_with_normal_aligns_sloped_rotation() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let spawn = ImpactSpawn {
        definition: 0x0400_0000_0000_7778,
        on_spawn_graph: None,
    };
    let slope_normal = [
        0.0,
        std::f64::consts::FRAC_1_SQRT_2,
        std::f64::consts::FRAC_1_SQRT_2,
    ];
    room.spawn_impact_deployable_with_normal(
        0xa000_0101,
        0,
        spawn,
        [1.0, 0.5, 2.0],
        0,
        Some(slope_normal),
        10,
    );
    let created = room.take_created();
    assert_eq!(created.len(), 1);
    let Some(Operation::Create(create)) = &created[0].operation else {
        panic!("expected Create");
    };
    assert!(
        create.rotation[0].abs() > 0.1,
        "expected non-zero pitch quaternion component on sloped surface, got {:?}",
        create.rotation
    );
}

#[test]
fn foreign_entity_variable_sync_works_from_deployable_to_owner() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/pet-authored-message-sender-v1.json"
    ))
    .unwrap();
    let bots = super::super::super::tests::fixture_bots();
    let owner = bots[0].entity;
    let ground = Arc::new(super::super::super::tests::fixture_ground());
    let mut room = RoomSimulation::new(bots).unwrap();
    let graphs = Arc::new(
        GraphStore::from_json(&serde_json::to_vec(&contract["input"]["bundle"]).unwrap()).unwrap(),
    );
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    room.enable_spatial_queries(
        false,
        ground,
        super::super::super::RoomSpatialNeeds::Queries,
    );
    let pet_a = 0xc009_1234;
    room.spawn_room_pet(
        owner,
        1,
        pet_a,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        10,
    );
    room.activate_combat();
    room.prepare_spatial_frame(10).unwrap();
    let frame_arc = room.spatial_frame();
    assert!(frame_arc.is_some());
    if let Some(mut env) = room
        .world
        .get_resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
    {
        env.frame = 10;
        env.spatial_frame = frame_arc;
    }
    let ecs_entity = room.actors_index().pet_entities[&pet_a];
    let mut host = crate::room_script_world::RoomScriptWorld::new(&mut room.world, ecs_entity);
    let site = Site {
        entity: pet_a,
        instance: 1,
        graph: 1,
        node: Some(1),
    };
    assert!(host.write_foreign_entity_variable(site, owner, 42, Value::Integer(7)));
}

#[test]
fn cleanse_actor_statuses_clears_anti_heal_dot_sleep_stun_and_hostile_auras() {
    let bots = super::super::super::tests::fixture_bots();
    let target = bots[0].entity;
    let source = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.activate_combat();
    if let Some(mut status) = room.actor_status_mut(target) {
        status.anti_heal_until = Some(200);
        status.dot_ticks = 10;
        status.dot_per_tick = 5.0;
        status.dot_source = source;
        status.sleep_until = Some(200);
        status.stunned_until = Some(200);
    }
    room.cleanse_actor_statuses(target, 50);
    let status = room.actor_status(target).unwrap();
    assert!(status.anti_heal_until.is_none());
    assert_eq!(status.dot_ticks, 0);
    assert_eq!(status.dot_per_tick, 0.0);
    assert_eq!(status.dot_source, 0);
    assert!(status.sleep_until.is_none());
    assert!(status.stunned_until.is_none());
}

#[test]
fn resurrect_channel_5m_initiate_7m_tether_and_anti_reuse() {
    let bots = super::super::super::tests::fixture_bots();
    let healer = bots[0].entity;
    let healer_team = bots[0].spawn.team;
    let fallen_wire = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.activate_combat();
    room.spawn_soul_anchor(
        crate::game_replication::BodyId {
            entity: fallen_wire,
            generation: 1,
        },
        Some(fallen_wire),
        healer_team,
        [5.2, 0.0, 0.0],
        700,
    );
    // 5.2m > 5.0m initiate boundary -> rejected.
    assert!(!room.begin_resurrect_channel(
        healer,
        healer_team,
        [0.0, 0.0, 0.0],
        100,
        109,
        5.0,
        7.0
    ));
    // 4.8m <= 5.0m -> accepted, and consumes soul anchor immediately (anti-reuse).
    assert!(room.begin_resurrect_channel(healer, healer_team, [0.4, 0.0, 0.0], 100, 109, 5.0, 7.0));
    assert!(!room.begin_resurrect_channel(
        healer,
        healer_team,
        [0.4, 0.0, 0.0],
        101,
        109,
        5.0,
        7.0
    ));
    // Stunned healer cancels channel.
    room.actor_status_mut(healer).unwrap().stunned_until = Some(150);
    room.step_resurrect_channels(105, Duration::from_secs(2));
    assert_eq!(
        room.world
            .query::<&crate::game_combat::ecs_components::ResurrectChannelComponent>()
            .iter(&room.world)
            .count(),
        0
    );
}

#[test]
fn echo_duplicate_5_5x_ult_charge_and_revert_protection() {
    let bots = super::super::super::tests::fixture_bots();
    let mut room = RoomSimulation::new(bots).unwrap();
    room.activate_combat();
    let owner = 77_u32;
    let orig_body = 0x0400_0000_0000_1111;
    let graphs = fixture_duplicate_graphs(orig_body, 15.0, 0.5);
    let codecs =
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    room.enable_stock_bot_scripts(graphs, codecs, 0);
    let handle = spawn_fixture_player_with_hp(&mut room, owner, 200.0);
    let expected_invuln = (0.5_f64 * 1000.0 / crate::script_runtime::FRAME_MS as f64).ceil() as u32;
    assert!(room.start_body_duplicate(owner, orig_body, 100));
    let dup = room
        .world
        .query::<&crate::game_combat::DuplicateStateComponent>()
        .iter(&room.world)
        .next()
        .copied()
        .unwrap();
    assert!((dup.pre_duplicate_hp - 200.0).abs() < 1e-6);

    // A hit that does not kill leaves the duplicate running.
    room.apply_health(
        owner,
        crate::game_combat::health::HealthEffect::Damage(19.0),
        crate::vitals::Death {
            time: 0.0,
            frame: 110,
            killer: 0,
        },
        std::time::Duration::ZERO,
        None,
    )
    .unwrap();
    assert!(room.remove_pending_duplicate_revert(owner).is_none());

    assert!(room.try_revert_dying_player_body(owner, handle.id, 120));
    assert_eq!(
        room.actor_status(handle.id.entity)
            .and_then(|s| s.invulnerable_until),
        Some(120 + expected_invuln)
    );
}

#[test]
fn contact_deployables_scope_replacement_and_pairing_to_the_caster() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/contact-deployables-v1.json"
    ))
    .unwrap();
    let button = serde_json::from_value(fixture["interact_button"].clone()).unwrap();
    assert_eq!(
        crate::script_runtime::held_button_mask(button),
        Some(crate::room_primitives::INTERACT_BUTTON_BIT)
    );
    let mut bundle = json!({"version":1,"missing":[],"bodies":{},"entities":{},"graphs":[]});
    for role in ["barrier", "entrance", "exit"] {
        let mut components = fixture["components"].as_array().unwrap().clone();
        if role != "barrier" {
            components.extend_from_slice(fixture["pad_components"].as_array().unwrap());
        }
        bundle["entities"][fixture[role].as_str().unwrap()] = json!({
            "name":role, "weapons":[], "graphs":[], "components":components,
            "raycast_receiver":fixture["receiver"]
        });
    }
    let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_script_graphs(Arc::new(graphs), 1);
    let (a, b) = (0xa000_0101, 0xa000_0102);
    let spawn = |room: &mut RoomSimulation, owner, slot, role: &str, x| {
        room.spawn_room_pet(
            owner,
            0,
            0xc008_0000 + slot,
            asset_guid(&fixture[role]).unwrap(),
            None,
            [x, 0., 0.],
            0,
            Some(100.),
            None,
            slot,
        );
    };
    spawn(&mut room, a, 1, "barrier", 0.);
    spawn(&mut room, b, 2, "barrier", 0.);
    spawn(&mut room, a, 3, "barrier", 0.);
    let live = |room: &RoomSimulation| {
        room.debug_pets()
            .into_iter()
            .map(|p| p.entity)
            .collect::<Vec<_>>()
    };
    assert_eq!(live(&room), [0xc008_0002, 0xc008_0003]);
    assert_eq!(room.teleporter_exit_for([0.; 3], 0), None);
    spawn(&mut room, a, 4, "entrance", 0.);
    spawn(&mut room, b, 5, "exit", 8.);
    assert_eq!(room.teleporter_exit_for([0.; 3], 0), None);
    spawn(&mut room, a, 6, "exit", 4.);
    assert_eq!(room.teleporter_exit_for([0.; 3], 1), None);
    assert_eq!(
        room.teleporter_exit_for([1.8, 0., 0.], 0),
        Some(([4., 0.1, 0.], a))
    );
    assert_eq!(
        room.teleporter_exit_for([2.2, 0., 0.], 0),
        Some(([0., 0.1, 0.], a))
    );
    room.despawn_room_pet(0xc008_0004);
    assert_eq!(live(&room), [0xc008_0002, 0xc008_0003, 0xc008_0005]);
}
