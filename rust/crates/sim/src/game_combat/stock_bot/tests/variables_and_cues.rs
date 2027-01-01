use super::*;

#[test]
fn stock_bot_publishes_effective_entity_variables_to_room_frames() {
    use crate::{
        game_combat::{
            status_scripts::StatusScriptOp,
            tests::{fixture_bots, fixture_ground},
        },
        script_entity_state::EntityScriptState,
        script_graph::RoomSpatialNeeds,
    };

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/stock-bot-effective-variables-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let expected = &fixture["expected"];
    let root = input["root_graph"].as_u64().unwrap() as u32;
    let child = input["child_graph"].as_u64().unwrap() as u32;
    let variable = input["entity_variable"].as_u64().unwrap() as u32;
    let local = input["local_variable"].as_u64().unwrap() as u32;
    let base = Value::Float(input["base_value"].as_f64().unwrap());
    let bound = Value::Float(input["binding_value"].as_f64().unwrap());
    let var = |id, entity| json!({"$":"STUConfigVarDynamic","m_identifier":id,"m_60DB8F99":entity});
    let node = |pos, class, state, fields: Json| {
        json!({
            "pos":pos,"uid":pos,"rid":pos,"remote":-1,"state":state,
            "client_only":false,"server_only":false,"class":class,"fields":fields
        })
    };
    let graph = |index, nodes: Vec<Json>, entries: Json, states: Json| {
        json!({
            "index":index,"items":nodes.len(),"nodes":nodes,"entries":entries,"states":states,
            "remote":[],"sync_vars":[],"containers":{},"unknown_nodes":[],"fields":{},
            "header":{"m_nodesBitCount":4,"m_statesBitCount":4,"m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}
        })
    };
    let bundle = json!({
        "version":1,"bodies":{},"missing":[],
        "entities":{"0x02":{"name":"Synthetic bot","weapons":[],"graphs":[{"graph":root,"m_75408640":0}]}},
        "graphs":[
            graph(root, vec![], json!([]), json!([])),
            graph(child, vec![
                node(0, "STU_BB4AC733", None::<u16>, json!({
                    "m_B60ABDA4":var(40,false),
                    "m_params":[{"m_B5051BCE":input["parameter"],"m_out_Var":var(902,false)}],
                    "m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"],[2,"m_beginPlug"]],"m_FF3DAF1E":[]}
                })),
                node(1, "STUStatescriptStateStack", Some(0), json!({"m_2BBEEAB8":true,"m_out_Var":var(variable,true),"m_value":var(902,false)})),
                node(2, "STUStatescriptStateStack", Some(1), json!({"m_2BBEEAB8":true,"m_out_Var":var(local,false),"m_value":var(902,false)}))
            ], json!([0]), json!([1,2]))
        ]
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    let mut bots = fixture_bots();
    bots.truncate(1);
    let wire = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_stock_bot_scripts(graphs, codecs, 0);
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        RoomSpatialNeeds::EntityFacts,
    );
    let entity = room.actors_index().by_wire[&wire];
    {
        let mut state = room
            .world
            .get_mut::<super::super::super::BotState>(entity)
            .unwrap();
        state
            .stock_script
            .as_mut()
            .unwrap()
            .set_entity_variable(variable, base.clone())
            .unwrap();
    }
    let initial = room.capture_spatial_frame(1).unwrap().unwrap();
    assert_eq!(
        initial.actor_variable(wire, variable),
        Some(Value::Float(expected["base"].as_f64().unwrap()))
    );
    let instance = {
        let mut state = room
            .world
            .get_mut::<super::super::super::BotState>(entity)
            .unwrap();
        let script = state.stock_script.as_mut().unwrap();
        script
            .status_script(StatusScriptOp::AttachTarget {
                graph: child,
                source: wire + 1,
                parameters: &Variables::from([(0x70, bound.clone())]),
            })
            .unwrap()
            .unwrap()
    };
    let active = room.capture_spatial_frame(2).unwrap().unwrap();
    assert_eq!(
        active.actor_variable(wire, variable),
        Some(Value::Float(expected["bound"].as_f64().unwrap()))
    );
    assert_eq!(expected.get("local"), Some(&Json::Null));
    assert_eq!(active.actor_variable(wire, local), Some(Value::Null));
    assert_eq!(initial.actor_variable(wire, variable), Some(base.clone()));
    {
        let mut state = room
            .world
            .get_mut::<super::super::super::BotState>(entity)
            .unwrap();
        let script = state.stock_script.as_mut().unwrap();
        assert_eq!(
            script
                .component
                .snapshot()
                .unwrap()
                .variables
                .get(&variable),
            Some(&base)
        );
        assert_eq!(
            script
                .component
                .snapshot()
                .unwrap()
                .resolved_bindings
                .get(&(instance, local)),
            Some(&bound)
        );
        script
            .status_script(StatusScriptOp::Detach {
                graph: child,
                instance,
            })
            .unwrap();
    }
    let detached = room.capture_spatial_frame(3).unwrap().unwrap();
    assert_eq!(
        detached.actor_variable(wire, variable),
        Some(Value::Float(expected["detached"].as_f64().unwrap()))
    );
    assert_eq!(active.actor_variable(wire, variable), Some(bound));
    {
        let mut state = room
            .world
            .get_mut::<super::super::super::BotState>(entity)
            .unwrap();
        state.stock_script.as_mut().unwrap().faulted = true;
    }
    let unavailable = room.capture_spatial_frame(4).unwrap().unwrap();
    assert!(matches!(
        unavailable
            .actor_script_states()
            .find(|(id, _)| *id == wire)
            .unwrap()
            .1,
        EntityScriptState::Unavailable
    ));
    assert_eq!(
        unavailable
            .actor_script_states()
            .find(|(id, _)| *id == wire)
            .unwrap()
            .1
            .read(variable),
        None
    );
    assert_eq!(
        unavailable.actor_variable(wire, variable),
        Some(Value::Null)
    );
}

#[test]
fn stock_bot_criteria_uses_shared_cue_delivery_to_living_allies() {
    use std::time::Duration;

    use crate::{
        actor_voice::ActorVoiceCatalog,
        contact_world::ContactWorld,
        game_clock::FIRST_TICK,
        game_combat::{
            BotState, PlayerBodyState,
            tests::{fixture_bots, fixture_ground},
        },
        game_combat_messages::CombatNotice,
        game_replication::BodyId,
        mover::Mover,
        mover_settings::{MoverCatalog, MoverSettings},
        runtime::format::parse_guid,
        scene_assets::BotQueries,
        script_graph::RoomSpatialNeeds,
    };

    const TRIGGER: u64 = 0xf000_0000_0000_1350;
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/player-voice-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let criterion = &fixture["rust_selection"]["criterion"];
    let cue = &fixture["expected"]["wheel_friendly"][0];
    let mut data = input["fixtures"].clone();
    let skin = input["skin"].as_str().unwrap();
    let hero = input["hero"].as_str().unwrap();
    let base = data["heroes"][hero].as_str().unwrap().to_owned();
    data["heroes"]["0x01"] = data["skins"][skin][base].clone();
    let catalog = Arc::new(serde_json::from_value::<ActorVoiceCatalog>(data).unwrap());
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&json!({
        "version":1,"bodies":{},"missing":[],
        "entities":{"0x02":{"name":"Fixture speaker","weapons":[],"graphs":[{"graph":42,"m_75408640":0}]}},
        "graphs":[{
            "index":42,"items":2,"entries":[0],"states":[],"remote":[],"sync_vars":[],
            "containers":{},"unknown_nodes":[],"fields":{},
            "header":{"m_nodesBitCount":2,"m_statesBitCount":2,"m_remoteSyncNodesBitCount":2,"m_syncVarsBitCount":2},
            "nodes":[
                {"pos":0,"rid":0,"uid":0,"remote":-1,"state":null,"server_only":false,"client_only":false,
                 "class":"STUStatescriptEntryGameMessage","fields":{
                    "m_gameMessage":{"m_gameMessage":format!("0x{TRIGGER:016X}")},
                    "m_outPlug":{"$":"Plug","links":[[1,"m_inPlug"]]}
                 }},
                {"pos":1,"rid":1,"uid":1,"remote":-1,"state":null,"server_only":false,"client_only":false,
                 "class":"STUStatescriptActionCriteria","fields":{
                    "m_identifier":{"$":"STUConfigVarIdentifier","m_identifier":criterion},
                    "m_targets":{"$":"STU_B5A0CAF0"}
                 }}
            ]
        }]
    })).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    let ground = Arc::new(fixture_ground());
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
    for free_for_all in [false, true] {
        let mut bots = fixture_bots();
        bots.truncate(1);
        let speaker = bots[0].entity;
        let mut room = RoomSimulation::new(bots).unwrap();
        room.enable_stock_bot_scripts(Arc::clone(&graphs), Arc::clone(&codecs), 0);
        room.enable_spatial_queries(free_for_all, Arc::clone(&ground), RoomSpatialNeeds::Queries);
        room.enable_actor_voice(Arc::clone(&catalog));
        for (team, entity) in [(0, 30), (1, 31)] {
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
                    entity,
                    generation: 1,
                },
                entity - 10,
                team,
                team,
                0,
                mover,
                None,
                FIRST_TICK,
                None,
            ))
            .unwrap();
        }
        let mut state = room
            .world
            .get_mut::<BotState>(room.actors_index().by_wire[&speaker])
            .unwrap();
        assert_eq!(
            state
                .stock_script
                .as_mut()
                .unwrap()
                .component
                .queue_entity_message(TRIGGER, Variables::new())
                .unwrap(),
            1
        );
        let queries = BotQueries::new(free_for_all, &movers, &ground, None);
        room.finish_tick(&queries, FIRST_TICK + 1, Duration::ZERO)
            .unwrap();
        let notices = room.take_player_cues();
        if free_for_all {
            assert!(notices.is_empty());
        } else {
            let [notice] = notices.as_slice() else {
                panic!("expected exactly one allied listener");
            };
            assert_eq!(
                notice.notice,
                CombatNotice::Voice {
                    anchor: speaker,
                    speaker,
                    listener: 31,
                    stimulus: parse_guid(cue[0].as_str().unwrap()).unwrap(),
                    line: parse_guid(cue[1].as_str().unwrap()).unwrap(),
                }
            );
        }
    }
}

#[test]
fn stock_bot_room_messages_run_in_the_next_frame_and_expire_on_death() {
    use std::time::Duration;

    use crate::{
        game_clock::FIRST_TICK,
        game_combat::tests::{fixture_bots, fixture_ground},
        mover_settings::MoverCatalog,
        scene_assets::BotQueries,
    };

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/script-room-message-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let expected = &fixture["expected"];
    let mut bundle = input["bundle"].clone();
    bundle["entities"] = json!({
        "0x02": {"name":"Test bot","weapons":[],"graphs":[
            {"graph":input["source_graph"],"m_75408640":0},
            {"graph":input["target_graph"],"m_75408640":0}
        ]}
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    let bots = fixture_bots();
    let sender = bots[0].entity;
    let receiver = bots[1].entity;
    let fixture_vector: [f64; 3] = serde_json::from_value(input["vector"].clone()).unwrap();
    let admitted = input["integer"].as_i64().unwrap();
    let expired = fixture["stock_bot_lifecycle"]["payload_before_recipient_death"]
        .as_i64()
        .unwrap();
    let ground = Arc::new(fixture_ground());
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
    let queries = BotQueries::new(false, &movers, &ground, None);
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_stock_bot_scripts(Arc::clone(&graphs), codecs, 0);
    room.enable_spatial_queries(false, ground.clone(), graphs.room_spatial_needs());

    let send = |room: &mut RoomSimulation, value| {
        let mut state = room
            .world
            .get_mut::<super::super::super::BotState>(room.actors_index().by_wire[&sender])
            .unwrap();
        let script = state.stock_script.as_mut().unwrap();
        for (id, value) in [
            (1, Value::Entity(receiver)),
            (2, Value::Integer(value)),
            (3, Value::Vector(fixture_vector)),
        ] {
            let mut host =
                crate::room_script_world::RoomScriptWorld::new(&mut script.ecs, script.subject);
            script
                .component
                .set_entity_variable(id, value, &mut host)
                .unwrap();
        }
        assert_eq!(
            script
                .component
                .queue_entity_message(input["trigger"].as_u64().unwrap(), Variables::new())
                .unwrap(),
            1
        );
    };
    let received = |room: &RoomSimulation| {
        let state = room
            .world
            .get::<super::super::super::BotState>(room.actors_index().by_wire[&receiver])
            .unwrap();
        let script = state.stock_script.as_ref().unwrap();
        let snapshot = script.component.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "{:?}",
            snapshot.diagnostics
        );
        snapshot.instances[&2].variables.clone()
    };
    let variable = |name: &str| u32::try_from(expected[name].as_u64().unwrap()).unwrap();
    let integer = variable("integer_variable");

    send(&mut room, admitted);
    room.finish_tick(&queries, FIRST_TICK + 1, Duration::ZERO)
        .unwrap();
    assert!(!received(&room).contains_key(&integer));
    room.finish_tick(&queries, FIRST_TICK + 2, Duration::ZERO)
        .unwrap();
    let vars = received(&room);
    assert_eq!(vars.get(&integer), Some(&Value::Integer(admitted)));
    assert_eq!(
        vars.get(&variable("sender_variable")),
        Some(&Value::Entity(sender))
    );
    assert_eq!(
        vars.get(&variable("vector_variable")),
        Some(&Value::Vector(fixture_vector))
    );
    assert!(!vars.contains_key(&variable("ordinary_variable")));

    send(&mut room, expired);
    room.finish_tick(&queries, FIRST_TICK + 3, Duration::ZERO)
        .unwrap();
    room.kill_bot_for_test(receiver, FIRST_TICK + 4, Duration::ZERO);
    assert_eq!(
        received(&room).get(&integer),
        Some(&Value::Integer(admitted))
    );
}

#[test]
fn stock_bot_weapon_placement_uses_map_graphs_and_body_slot_bindings() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/stock-bot-weapon-placement-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let bot_catalog = BotCatalog::from_json(
        &json!({
            "heroes": {
                "0x01":{"name":"Fixture bot","body":"0x11","health":100},
                "0x02":{"name":"Fixture unarmed","body":"0x12","health":100}
            },
            "maps": {"0x03":{"hints":{},"spawners":[
                {"hero":"0x01","team":1,"position":[0,0,0],"rotation":[0,0,0,1],
                 "graphs":input["graphs"]},
                {"hero":"0x02","team":1,"position":[1,0,0],"rotation":[0,0,0,1],
                 "graphs":input["graphs"]}
            ]}}
        })
        .to_string(),
    )
    .unwrap();
    let bots = bot_catalog.make(3, |_| Default::default());
    let graph = |index, class, client_only| {
        json!({
            "index": index, "items": 2, "entries": [0], "states": [1], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {"m_nodesBitCount": 2, "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
            "nodes": [
                {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "class": "STUStatescriptEntry",
                 "state": null, "server_only": false, "client_only": false,
                 "fields": {"m_outPlug": {"$":"Plug", "links":[[1, "m_beginPlug"]]}}},
                {"pos": 1, "rid": 1, "uid": 1, "remote": -1, "class":class,
                 "state": 0, "server_only": false, "client_only":client_only,
                 "fields": {"m_2BBEEAB8":1,
                   "m_14EDDDA7":{"$":"STU_B5A0CAF0"},
                   "m_20BCEE62":{"$":"STUConfigVarBool","m_value":true},
                   "m_A60150E2":{"$":"STUConfigVarInt","m_value":input["slot"]}
                 }}
            ]
        })
    };
    let slot = input["slot"].as_u64().unwrap().to_string();
    let catalog = StockBotCatalog {
        graphs: Arc::new(
            GraphStore::from_json(
                &serde_json::to_vec(&json!({
                    "version": 1, "missing": [], "bodies": {},
                    "entities":{
                        "0x11":{"name":"Fixture bot","graphs":[],"weapons":[],
                            "ai_weapon_buttons":{(slot):input["logical_button"]}},
                        "0x12":{"name":"Fixture unarmed","graphs":[],"weapons":[]}
                    },
                    "graphs":[
                        graph(0x0611, "STU_D7F9E1C3", false),
                        graph(0x0612, "STUStatescriptState", false),
                        graph(0x0613, "STU_D7F9E1C3", false),
                        graph(0x0614, "STU_D7F9E1C3", true)
                    ]
                }))
                .unwrap(),
            )
            .unwrap(),
        ),
        codecs: Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        mode: 1,
        anim_timing: None,
    };
    assert_eq!(bots.len(), 2);
    let mut armed = StockBotScript::start(&catalog, &bots[0], 100, BodyEntry::Initial).unwrap();
    let roots: Vec<_> = armed
        .component
        .snapshot()
        .unwrap()
        .instances
        .values()
        .map(|root| {
            assert!(root.is_server_only());
            root.graph
        })
        .collect();
    assert_eq!(json!(roots), fixture["expected"]["server_roots"]);
    armed.advance(101, &bots[0]);
    assert_eq!(
        json!(armed.component.command_buttons()),
        fixture["expected"]["command_buttons"]
    );

    let unarmed = StockBotScript::start(&catalog, &bots[1], 100, BodyEntry::Initial).unwrap();
    assert!(unarmed.component.snapshot().unwrap().instances.is_empty());
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack with friendly bot graphs"]
fn prepared_friendly_bot_nameplate_uses_settled_damage_and_healing() {
    use crate::{
        game_combat::{HealingPulse, health::HealthEffect},
        game_content::GameMap,
    };
    use std::time::Duration;

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/npc-nameplate-staged-admission-v1.json"
    ))
    .unwrap();
    let values = &fixture["allied_health"];
    let damage = values["bot_damage"].as_f64().unwrap();
    let scripted = values["script_heal"].as_f64().unwrap();
    let field = values["field_heal"].as_f64().unwrap();
    let _path = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    let (room, queries) = scene.bot_simulation();
    let (wire, team, position, maximum, attacker) = {
        let bots: Vec<_> = room.bodies().unwrap().collect();
        let ally = bots.iter().find(|bot| bot.spawn.team == 0).unwrap();
        let enemy = bots
            .iter()
            .find(|bot| bot.spawn.team != ally.spawn.team)
            .unwrap();
        (
            ally.entity,
            ally.spawn.team,
            ally.position,
            ally.spawn.health,
            enemy.entity,
        )
    };
    let source = Death {
        time: 0.0,
        frame: crate::game_clock::FIRST_TICK,
        killer: attacker,
    };
    let check = |room: &mut RoomSimulation, expected| {
        let state = room.state_mut(wire).unwrap().unwrap();
        assert_eq!(state.vitals.total(), expected);
        let script = state.stock_script.as_ref().unwrap();
        assert_eq!(script.vitals().total(), expected);
        let snapshot = script.projection().unwrap().snapshot;
        let bot_graph = snapshot
            .instances
            .values()
            .find(|instance| instance.graph == 0x0c18)
            .unwrap();
        let pulses = match bot_graph.states.get(&8).map(|state| &state.kind) {
            Some(script_init::StateKind::ClientPulse { count, .. }) => u64::from(*count),
            None => 0,
            other => panic!("unexpected training bot kill-feed state {other:?}"),
        };
        assert_eq!(
            pulses,
            values["living_kill_feed_pulses"].as_u64().unwrap(),
            "healing a living bot announced its death at {expected} health"
        );
        assert!(
            snapshot
                .instances
                .values()
                .any(|instance| instance.graph == 0x0d24)
        );
        assert_eq!(
            snapshot.variables.get(&HUD_HEALTH),
            Some(&Value::Float(expected))
        );
    };
    room.settle_health(wire, HealthEffect::Damage(damage), source, Duration::ZERO)
        .unwrap();
    check(room, maximum - damage);
    room.settle_health(wire, HealthEffect::Heal(scripted), source, Duration::ZERO)
        .unwrap();
    check(room, maximum - damage + scripted);
    room.take_scripted_health();
    room.heal_allies(
        &queries,
        team,
        None,
        None,
        &[HealingPulse {
            centre: position,
            amount: field,
        }],
    )
    .unwrap();
    let updates = room.take_scripted_health();
    assert!(updates.iter().any(|update| update.entity == wire));
    check(room, maximum - damage + scripted + field);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack"]
fn prepared_bot_respawn_projects_its_authored_animation_in_the_first_frame() {
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let data = runtime.join("data");
    let catalog = StockBotCatalog {
        graphs: Arc::new(GraphStore::load(data.join("game_graphs_174.json.gz")).unwrap()),
        codecs: Arc::new(CodecTable::load(data.join("statescript_codecs_174.json")).unwrap()),
        mode: crate::game_content::PRACTICE_RANGE_MODE,
        anim_timing: None,
    };
    let bots = BotCatalog::load(data.join("ai_spawners_174.json"))
        .unwrap()
        .make(crate::game_content::PRACTICE_RANGE_MAP, |_| {
            Default::default()
        });
    let bot = bots
        .iter()
        .find(|bot| {
            bot.spawn
                .placement_graphs
                .iter()
                .copied()
                .filter_map(graph_asset_index)
                .any(|index| {
                    catalog
                        .graphs
                        .graph(index)
                        .is_some_and(|graph| graph.drives_ai_weapon_input())
                })
        })
        .unwrap();
    let replacement = bot.respawned(bot.entity + 100, 300);
    let script = StockBotScript::start(&catalog, &replacement, 292, BodyEntry::Respawn).unwrap();
    let snapshot = script.component.snapshot().unwrap();
    let projection = script
        .projection()
        .unwrap_or_else(|| panic!("{:?}", snapshot.diagnostics));
    assert_eq!(projection.snapshot.entity, replacement.entity);
    let (&instance_id, instance) = snapshot
        .instances
        .iter()
        .find(|(_, instance)| instance.graph == 0x0ba8)
        .unwrap();
    let active: Vec<_> = instance
        .states
        .iter()
        .filter_map(|(&slot, state)| {
            (state.active && state.kind == script_init::StateKind::Anim).then_some(slot)
        })
        .collect();
    assert_eq!(active.len(), 1, "{:?}", snapshot.diagnostics);
    let projected = projection
        .encoder
        .project(projection.snapshot, View::Observer)
        .unwrap();
    assert!(
        projected
            .instance_states(instance_id)
            .unwrap()
            .contains(&active[0])
    );
    projection.encoder.full(&projected).unwrap();
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack"]
fn prepared_stock_death_delivers_critical_and_normal_kills_with_the_pulse() {
    use std::time::Duration;

    use crate::{
        game_clock::{FIRST_TICK, TICK_PERIOD},
        game_combat::{ShotContext, tests::fixture_ground},
        game_combat_messages::CombatNotice,
        game_hitscan::{DamageTags, Impact},
        game_instance::RETAIL_QUANTA,
        mover_settings::MoverCatalog,
        scene_assets::BotQueries,
        script_stream::{BodyStream, ChangeKey, DeltaKind},
    };

    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let data = runtime.join("data");
    let bots = BotCatalog::load(data.join("ai_spawners_174.json"))
        .unwrap()
        .make(crate::game_content::PRACTICE_RANGE_MAP, |_| {
            Default::default()
        });
    let targets: Vec<_> = bots
        .iter()
        .filter(|bot| bot.spawn.team == 1)
        .take(2)
        .map(|bot| bot.entity)
        .collect();
    assert_eq!(targets.len(), 2);
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_stock_bot_scripts(
        Arc::new(GraphStore::load(data.join("game_graphs_174.json.gz")).unwrap()),
        Arc::new(CodecTable::load(data.join("statescript_codecs_174.json")).unwrap()),
        crate::game_content::PRACTICE_RANGE_MODE,
    );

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
    let queries = BotQueries::new(false, &movers, &ground, None);
    let killer = 0xa000_0100;
    let loadout = 0x0b90_0000_0000_008d;
    let mut tick = FIRST_TICK + 1;
    let mut now = Duration::from_secs(1);
    for (target, critical) in targets.into_iter().zip([false, true]) {
        let mut stream = BodyStream::new(target);
        stream.create_arrived();
        let projection = room
            .enemy_projections()
            .unwrap()
            .find(|p| p.snapshot.entity == target)
            .unwrap();
        let before = projection
            .encoder
            .project(projection.snapshot, View::Observer)
            .unwrap();
        let full = projection.encoder.queue_full(&mut stream, &before).unwrap();
        assert!(stream.arrived(full.last).advanced);
        let hit = room
            .apply_bot_impact(
                killer,
                tick,
                ShotContext {
                    team: 0,
                    quanta: RETAIL_QUANTA,
                    tick,
                    now,
                },
                &Impact {
                    boost_sources: Default::default(),
                    tags: DamageTags::EMPTY,
                    entity: target,
                    distance: 1.0,
                    damage: 10000.0,
                    critical,
                    loadout: Some(loadout),
                    impulse: None,
                    geometry: None,
                },
            )
            .unwrap()
            .unwrap();
        assert!(
            matches!(hit.notices[0], Some(CombatNotice::Hit { critical: flag, killed: true, .. }) if flag == critical)
        );

        for _ in 0..8 {
            tick += 1;
            now += TICK_PERIOD;
            assert!(room.finish_tick(&queries, tick, now).unwrap().is_empty());
        }
        let projection = room
            .enemy_projections()
            .unwrap()
            .find(|p| p.snapshot.entity == target)
            .unwrap();
        let (&instance, graph) = projection
            .snapshot
            .instances
            .iter()
            .find(|(_, graph)| graph.graph == 0x0c18)
            .unwrap();
        assert!(matches!(
            graph.states[&8].kind,
            script_init::StateKind::ClientPulse { count: 1, .. }
        ));
        let after = projection
            .encoder
            .project_next(projection.snapshot, stream.base().unwrap().1)
            .unwrap();
        let fields = after.instance_variables(instance).unwrap();
        assert_eq!(fields.get(&392), Some(&Value::Entity(killer)));
        assert_eq!(fields.get(&1821), Some(&Value::Bool(critical)));
        assert_eq!(fields.get(&9300), Some(&Value::Asset(loadout)));
        let delta = projection
            .encoder
            .queue_delta(
                &mut stream,
                &after,
                DeltaKind::Observer { resend: true },
                FRAME_MS as u32,
            )
            .unwrap()
            .unwrap();
        let changed = stream.touched();
        assert!(changed.contains(&ChangeKey::State(instance, 8)));
        let previously_sent = before
            .instance_variables(instance)
            .and_then(|values| values.get(&1821));
        assert_eq!(
            changed.contains(&ChangeKey::Variable(instance, 1821)),
            previously_sent != Some(&Value::Bool(critical)),
        );
        assert!(stream.arrived(delta.last).advanced);
        assert_eq!(
            stream
                .base()
                .unwrap()
                .1
                .instance_variables(instance)
                .unwrap()
                .get(&1821),
            Some(&Value::Bool(critical)),
        );
    }
}
