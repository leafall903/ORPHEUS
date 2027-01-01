use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires a tagged separately prepared 104319 statescript catalog"]
fn prepared_soldier_starts_the_tagged_body_and_weapon_tree() {
    use crate::{game_clock::FIRST_TICK, script_codecs::PayloadMode, script_init::StateKind};

    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let pools = crate::game_pools::PoolCatalog::from_graphs(&graphs)
        .unwrap()
        .hero_pools(SOLDIER)
        .unwrap();
    let (mut component, mut ecs, subject) = prepared_soldier_component(graphs, true);
    let snapshot = component.snapshot().unwrap();
    for diagnostic in &snapshot.diagnostics {
        eprintln!(
            "{:04X}:{:?} {:?}",
            diagnostic.site.graph, diagnostic.site.node, diagnostic.issue
        );
    }
    // The tagged tree includes 01CB, shifting subsequent IDs from the
    // frozen BodyScript replay. IDs 9 and 26 are absent after startup.
    let expected = [
        (1, 0x0033, None),
        (2, 0x004b, None),
        (3, 0x0043, None),
        (4, 0x0251, None),
        (5, 0x0255, None),
        (6, 0x0257, None),
        (7, 0x0259, None),
        (8, 0x091b, None),
        (10, 0x0015, None),
        (11, 0x0254, None),
        (12, 0x01c7, Some((2, 0))),
        (13, 0x01cf, Some((2, 3))),
        (14, 0x02c5, Some((2, 5))),
        (15, 0x0b8b, Some((2, 10))),
        (16, 0x0c7d, Some((2, 18))),
        (17, 0x01ca, Some((2, 1))),
        (18, 0x01cb, Some((2, 2))),
        (19, 0x0ba4, Some((2, 11))),
        (20, 0x05ac, Some((2, 8))),
        (21, 0x02cf, Some((2, 6))),
        (22, 0x0b3b, Some((2, 9))),
        (23, 0x01d8, Some((2, 4))),
        (24, 0x0f82, Some((2, 21))),
        (25, 0x05ad, Some((2, 7))),
        (27, 0x0e8f, Some((13, 32))),
    ];
    let instances: Vec<_> = snapshot
        .instances
        .iter()
        .map(|(&id, instance)| (id, instance.graph, instance.parent))
        .collect();
    assert_eq!(instances, expected);
    let movement_graph = &snapshot.instances[&12];
    let movement = &movement_graph.states[&4];
    assert!(movement.active);
    assert!(matches!(
        movement.kind,
        StateKind::MovementSample { flags: 2, .. }
    ));
    assert_eq!(snapshot.variables[&545], Value::Bool(true));
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|item| item.site.graph == 0x01c7 && item.site.node == Some(7))
    );
    let body_pools = &snapshot.instances[&1];
    assert!(body_pools.states[&0].active);
    assert_eq!(
        body_pools.states[&0].kind,
        StateKind::HealthPool { pool: Some(1) }
    );
    assert_eq!(body_pools.variables[&520], Value::Float(200.0));
    let body_entity = ecs
        .get::<crate::room_script_world::components::ScriptSubjectComponent>(subject)
        .unwrap()
        .entity;
    assert_eq!(
        ecs.get::<crate::room_script_world::components::ScriptVitalsComponent>(subject)
            .unwrap()
            .vitals
            .component(),
        pools.vitals().component()
    );
    let target_tag = &snapshot.instances[&12].states[&31];
    let effect = TargetTagEffect {
        entity: body_entity,
        tag: 0x0d60_0000_0000_0422,
        present: true,
    };
    assert!(target_tag.active);
    assert_eq!(
        target_tag.kind,
        StateKind::TargetTag {
            effect: Some(effect),
            target_generation: None,
        }
    );
    let site = Site {
        entity: body_entity,
        instance: 12,
        graph: 0x01c7,
        node: Some(96),
    };
    assert_eq!(
        crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject).has_target_tag(
            site,
            body_entity,
            effect.tag
        ),
        Some(true)
    );
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.site == site)
    );
    let Value::Map(messages) = &snapshot.instances[&25].variables[&29859] else {
        panic!("the authored message table must be a map");
    };
    assert_eq!(messages.len(), 20);
    assert_eq!(
        messages[0],
        (
            Value::Asset(0x0a90_0000_0000_0171),
            Value::Asset(0x0240_0000_0000_05ad)
        )
    );
    assert_eq!(
        snapshot.instances[&1].variables[&9737],
        Value::Entity(body_entity)
    );
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|item| item.site.graph == 0x0033 && item.site.node == Some(51))
    );
    let watch = &snapshot.instances[&13].states[&21];
    assert!(watch.active);
    assert_eq!(watch.kind, crate::script_init::StateKind::Watch);
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|item| item.site.graph == 0x01cf && item.site.node == Some(41))
    );
    assert_eq!(snapshot.instances[&11].variables[&28], Value::Integer(1));
    for (instance, state) in [(10, 42), (10, 43), (11, 83), (13, 138), (13, 139), (14, 30)] {
        let controller = &snapshot.instances[&instance].states[&state];
        assert!(controller.active);
        assert_eq!(controller.kind, crate::script_init::StateKind::Plain);
    }
    let tips = &snapshot.instances[&4].states[&0];
    assert!(tips.active);
    assert_eq!(tips.kind, StateKind::Plain);
    let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
    for mode in [
        PayloadMode::Remote { full: true },
        PayloadMode::Owner {
            full: true,
            frame_time: i64::from(FIRST_TICK) * FRAME_MS as i64,
            frame_ms: FRAME_MS as u32,
        },
    ] {
        for class in [
            "STU_CD46AF93",
            "STU_F5A99B2A",
            "STU_D9843704",
            "STU_E56BA8D8",
        ] {
            let codec = codecs.codec(class).unwrap();
            assert_eq!(codec.payload(&BTreeMap::new(), mode).unwrap().bit_len(), 0);
        }
    }
    for (instance, raw, position) in [(1, 13, 39), (2, 22, 32), (2, 23, 33), (10, 39, 73)] {
        let instance = &snapshot.instances[&instance];
        let node = ecs
            .resource::<crate::room_script_world::components::ScriptEnvResource>()
            .graphs
            .graph(instance.graph)
            .unwrap()
            .state(usize::from(raw))
            .unwrap();
        assert_eq!((node.pos, node.class.as_str()), (position, "STU_CD46AF93"));
        let state = &instance.states[&raw];
        assert!(state.active);
        assert_eq!(state.kind, StateKind::ForCode);
    }
    for (instance, raw) in [(1, 4), (10, 41)] {
        let child = &snapshot.instances[&instance].states[&raw];
        assert!(child.active);
        assert_eq!(child.kind, StateKind::BooleanSwitch(false));
    }
    let selection = &snapshot.instances[&19].states[&0];
    assert!(selection.active);
    assert_eq!(selection.kind, StateKind::BooleanSwitch(false));
    assert!(!snapshot.instances[&19].states.contains_key(&1));
    let on_fire = &snapshot.instances[&13].states[&17];
    assert!(on_fire.active);
    assert_eq!(on_fire.kind, StateKind::BooleanSwitch(false));
    assert!(
        !snapshot.diagnostics.iter().any(|diagnostic| {
            diagnostic.site.graph == 0x01cf && diagnostic.site.node == Some(31)
        })
    );
    for (graph, node) in [
        (0x0033, 1),
        (0x0033, 66),
        (0x004b, 19),
        (0x004b, 20),
        (0x08b6, 3),
        (0x08b6, 11),
        (0x0ba4, 10),
    ] {
        assert!(!snapshot.diagnostics.iter().any(|diagnostic| {
            diagnostic.site.graph == graph && diagnostic.site.node == Some(node)
        }));
    }
    let filter_diagnostic = snapshot
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.site.graph == 0x004b && diagnostic.site.node == Some(21));
    let has_tags = ecs
        .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(subject)
        .unwrap()
        .base_target_tags
        .is_some();
    assert_eq!(filter_diagnostic, !has_tags);
    // With tags, startup continues past the effect action at 01C7 node 74.
    assert_eq!(snapshot.initialization_complete(), has_tags);
    for raw in [12, 13] {
        let filter = &snapshot.instances[&2].states[&raw];
        assert!(filter.active);
        assert_eq!(filter.kind, StateKind::BooleanSwitch(true));
    }
    if has_tags {
        let filter = &snapshot.instances[&2].states[&14];
        assert!(filter.active);
        assert_eq!(filter.kind, StateKind::BooleanSwitch(true));
    }

    let authored_graphs = Arc::clone(
        &ecs.resource::<crate::room_script_world::components::ScriptEnvResource>()
            .graphs,
    );
    let authored_field = |graph, position, field: &str| {
        authored_graphs
            .graph(graph)
            .unwrap()
            .node(position)
            .unwrap()
            .field(field)
            .unwrap()
            .clone()
    };
    let sprint_condition = authored_field(0x0255, 6, "m_condition");
    let watch_possessor = authored_field(0x01cf, 41, "m_B7A3CF78");
    let shield_refill = authored_field(0x0033, 66, "m_BD83C8E6");
    let health_present = authored_field(0x08b6, 2, "m_condition");
    let filter = authored_field(0x004b, 20, "m_condition");
    let mask = ecs
        .get::<crate::room_script_world::components::ScriptSubjectComponent>(subject)
        .unwrap()
        .body_filter;
    for (flags, passes) in [(mask, true), (mask | 2, false)] {
        ecs.get_mut::<crate::room_script_world::components::ScriptSubjectComponent>(subject)
            .unwrap()
            .body_filter = flags;
        assert_eq!(
            component.evaluate_state_config(
                2,
                13,
                &filter,
                &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
            ),
            Ok(Value::Bool(passes))
        );
    }
    ecs.get_mut::<crate::room_script_world::components::ScriptSubjectComponent>(subject)
        .unwrap()
        .body_filter = mask;
    let on_fire = authored_field(0x01cf, 31, "m_condition");
    for value in [false, true] {
        ecs.get_mut::<crate::room_script_world::components::ScriptSubjectComponent>(subject)
            .unwrap()
            .controller_on_fire = value;
        assert_eq!(
            component.evaluate_state_config(
                13,
                17,
                &on_fire,
                &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
            ),
            Ok(Value::Bool(value))
        );
    }
    ecs.get_mut::<crate::room_script_world::components::ScriptSubjectComponent>(subject)
        .unwrap()
        .controller_on_fire = false;
    let entries = authored_field(0x05ad, 240, "m_value");
    let mut message = authored_field(0x05ad, 183, "m_gameMessage");
    // Supply one authored key as a literal rather than simulating its UI input.
    message["m_configVars"] = serde_json::json!([entries["m_configVars"][0]["m_key"].clone()]);
    message["m_expression"]["m_opcodes"] = serde_json::json!([8, 0, 14, 0, 17, 0]);
    assert_eq!(
        component.evaluate_state_config(
            25,
            0,
            &message,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        ),
        Ok(Value::Asset(0x0240_0000_0000_05ad))
    );
    let orig_tags = ecs
        .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(subject)
        .unwrap()
        .base_target_tags
        .clone();
    if let Some(original_tags) = orig_tags {
        let filter = authored_field(0x004b, 21, "m_condition");
        let tag_query = authored_field(0x0043, 45, "m_condition");
        let required = crate::script_graph::target_tag_guid(&tag_query["m_88B0050A"]).unwrap();
        assert!(!original_tags.contains(&required));
        for present in [false, true] {
            if present {
                ecs.get_mut::<crate::room_script_world::components::ScriptTagsAndModsComponent>(
                    subject,
                )
                .unwrap()
                .base_target_tags
                .as_mut()
                .unwrap()
                .insert(required);
            }
            assert_eq!(
                component.evaluate_state_config(
                    2,
                    14,
                    &filter,
                    &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
                ),
                Ok(Value::Bool(!present))
            );
            assert_eq!(
                component.evaluate_state_config(
                    3,
                    0,
                    &tag_query,
                    &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
                ),
                Ok(Value::Bool(present))
            );
        }
        ecs.get_mut::<crate::room_script_world::components::ScriptTagsAndModsComponent>(subject)
            .unwrap()
            .base_target_tags = Some(original_tags);
    }
    let rifle_conditions = [81, 83].map(|position| authored_field(0x0254, position, "m_condition"));
    // 01C7 st48 reads the same current and maximum health as the
    // health-ratio branches in 01CF st7/st9.
    let full_health = authored_field(0x01c7, 145, "m_condition");
    let ctrl_entity = ecs
        .get::<crate::room_script_world::components::ScriptSubjectComponent>(subject)
        .unwrap()
        .controller;
    assert_eq!(
        component.evaluate_state_config(
            13,
            21,
            &watch_possessor,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        ),
        Ok(Value::Entity(ctrl_entity))
    );
    assert_eq!(
        component.evaluate_state_config(
            1,
            27,
            &shield_refill,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        ),
        Ok(Value::Bool(false))
    );
    assert_eq!(
        component.evaluate_state_config(
            12,
            48,
            &health_present,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        ),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        component.evaluate_state_config(
            12,
            48,
            &full_health,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        ),
        Ok(Value::Bool(true))
    );
    // 0255 st2 follows the throttle comparison for a human player.
    for (forward, enabled) in [(63, false), (64, true)] {
        ecs.get_mut::<crate::room_script_world::components::ScriptPoseComponent>(subject)
            .unwrap()
            .throttles = [0, forward];
        assert_eq!(
            component.evaluate_state_config(
                5,
                2,
                &sprint_condition,
                &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
            ),
            Ok(Value::Bool(enabled))
        );
    }
    // Both 0254 rifle branches have the same parameterless human condition.
    for condition in rifle_conditions {
        assert_eq!(
            component.evaluate_state_config(
                11,
                10,
                &condition,
                &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
            ),
            Ok(Value::Bool(false))
        );
    }
    ecs.get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(subject)
        .unwrap()
        .vitals
        .damage(
            75.0,
            crate::vitals::Death {
                time: 0.0,
                frame: FIRST_TICK + 1,
                killer: body_entity + 1,
            },
        );
    component
        .advance_frame(
            FIRST_TICK + 1,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject),
        )
        .unwrap();
    let damaged = component.snapshot().unwrap();
    assert_eq!(damaged.variables[&253], Value::Float(125.0));
    assert_eq!(damaged.variables[&1732], Value::Float(125.0));
    assert_eq!(damaged.variables[&1737], Value::Float(200.0));
    assert_eq!(damaged.instances[&1].variables[&520], Value::Float(125.0));
    assert_eq!(
        component.evaluate_state_config(
            12,
            48,
            &full_health,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        ),
        Ok(Value::Bool(false))
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the separately prepared 104319 hero and graph catalogs"]
fn authored_armour_and_shield_roots_reproduce_the_reference_body_pools() {
    use crate::game_clock::FIRST_TICK;

    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let heroes =
        crate::game_heroes::HeroCatalog::load(root.join("data/game_heroes_174.json")).unwrap();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let catalog = crate::game_pools::PoolCatalog::from_graphs(&graphs).unwrap();
    for (hero, secondary_state) in [(0x02e0_0000_0000_0007, 3), (0x02e0_0000_0000_0068, 1)] {
        let body = &graphs.bodies()[&heroes.get(hero).unwrap().body];
        let pools = catalog.hero_pools(hero).unwrap();
        let roots = crate::script_init::player_roots(body, &graphs)
            .unwrap()
            .into_iter()
            .filter(|root| root.graph == 0x0033)
            .collect();
        let health = pools.total();
        let (mut ecs, subject) = spawn_test_ecs(
            Arc::clone(&graphs),
            PRACTICE_RANGE_MODE,
            hero,
            0xa000_0100,
            0xa000_0101,
            crate::match_scene::team_bit(0).unwrap(),
            [0.0; 3],
            body.target_tags.clone(),
            None,
        );
        let component = Component::start(
            Arc::clone(&graphs),
            0xa000_0101,
            crate::script_init::player_entity_variables(body, health, health),
            roots,
            FIRST_TICK,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject),
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        assert!(!snapshot.diagnostics.iter().any(|item| {
            matches!(item.issue, crate::script_init::Issue::UnsupportedField(field) if field.starts_with("health pool"))
        }));
        let states = &snapshot.instances[&1].states;
        assert_eq!(
            states[&secondary_state].kind,
            crate::script_init::StateKind::HealthPool { pool: Some(1) }
        );
        assert_eq!(
            states[&0].kind,
            crate::script_init::StateKind::HealthPool { pool: Some(2) }
        );
        assert_eq!(
            ecs.get::<crate::room_script_world::components::ScriptVitalsComponent>(subject)
                .unwrap()
                .vitals
                .component(),
            pools.vitals().component()
        );
    }
}

#[test]
fn voice_stimulus_state_and_array_criteria_emit_room_cues() {
    use crate::{
        actor_voice::ActorVoiceCatalog,
        game_clock::FIRST_TICK,
        game_combat::{CombatError, RoomSimulation},
        game_combat_messages::CombatNotice,
        game_replication::BodyId,
        script_graph::RoomSpatialNeeds,
    };
    use serde_json::json;
    use std::collections::BTreeSet;

    let graphs = Arc::new(
            GraphStore::from_json(
                json!({
                    "version": 1,
                    "bodies": {},
                    "entities": {},
                    "roots": {},
                    "missing": [],
                    "graphs": [{
                        "index": 0x0999,
                        "items": 3,
                        "states": [2],
                        "entries": [0],
                        "remote": [],
                        "sync_vars": [],
                        "containers": {},
                        "unknown_nodes": [],
                        "fields": {},
                        "header": {
                            "m_nodesBitCount": 4,
                            "m_statesBitCount": 4,
                            "m_remoteSyncNodesBitCount": 4,
                            "m_syncVarsBitCount": 4
                        },
                        "nodes": [
                            {
                                "pos": 0, "uid": 0, "rid": 0, "remote": -1,
                                "class": "STUStatescriptEntry",
                                "state": null, "server_only": false, "client_only": false,
                                "fields": {
                                    "m_outPlug": { "$": "STUStatescriptOutputPlug", "links": [[1, "m_inPlug"]] }
                                }
                            },
                            {
                                "pos": 1, "uid": 1, "rid": 1, "remote": -1,
                                "class": "STUStatescriptActionCriteria",
                                "state": null, "server_only": true, "client_only": false,
                                "fields": {
                                    "m_identifier": {
                                        "$": "STUConfigVarIdentifier",
                                        "m_identifier": "0x0D80000000000720"
                                    },
                                    "m_targets": {
                                        "$": "STU_06610EBC",
                                        "m_configVars": [{ "$": "STU_B5A0CAF0" }]
                                    },
                                    "m_297E0B63": { "$": "STU_B5A0CAF0" },
                                    "m_outPlug": { "$": "STUStatescriptOutputPlug", "links": [[2, "m_beginPlug"]] }
                                }
                            },
                            {
                                "pos": 2, "uid": 2, "rid": 2, "remote": -1,
                                "class": "STU_40E05F6B",
                                "state": 0, "server_only": false, "client_only": false,
                                "fields": {
                                    "m_2BBEEAB8": 1,
                                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                                    "m_stimulus": {
                                        "$": "STUConfigVarVoiceStimulus",
                                        "m_voiceStimulus": "0x0EE0000000000042"
                                    },
                                    "m_targets": { "$": "STU_B5A0CAF0" }
                                }
                            }
                        ]
                    }]
                })
                .to_string()
                .as_bytes(),
            )
            .unwrap(),
        );
    let catalog = Arc::new(
        serde_json::from_value::<ActorVoiceCatalog>(json!({
            "criteria": {
                "0x0D80000000000720": ["0x0EE0000000000040"]
            },
            "heroes": {
                "0x02E000000000006E": "0x05F0000000000001",
                "0x02E0000000000042": "0x05F0000000000002"
            },
            "skins": {},
            "sets": {
                "0x05F0000000000001": {
                    "0x0EE0000000000040": ["0x0760000000001001"],
                    "0x0EE0000000000042": ["0x0760000000001002"]
                },
                "0x05F0000000000002": {
                    "0x0EE0000000000040": [{
                        "guid":"0x0760000000002001",
                        "conditions":{"target_hero":0x02E000000000006E_u64}
                    }]
                }
            },
            "equipped": {}
        }))
        .unwrap(),
    );

    let cache = crate::collision_cache::CollisionCache {
        header: serde_json::from_value(json!({
            "meshes": [[3, 1]], "hulls": 0, "models": 0, "placements": 0, "identifiers": []
        }))
        .unwrap(),
        meshes: vec![crate::collision_cache::Mesh {
            vertices: vec![[-1.0, 0.0, 0.0], [-1.0, 2.0, 0.0], [-1.0, 0.0, 1.0]],
            triangles: vec![crate::collision_cache::Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: 0x18,
                surface: 0,
            }],
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let ground = Arc::new(
        crate::collision_scene::CollisionScene::movement_probe(&cache, &BTreeSet::new()).unwrap(),
    );
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let owner = BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    let mover = crate::mover::Mover::new(
        crate::mover_settings::MoverSettings::default(),
        Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    room.spawn_player_body(crate::game_combat::PlayerBodyState::new(
        owner, 1, 0, 0, SOLDIER, mover, None, 1, None,
    ))
    .unwrap();
    let other = BodyId {
        entity: 0xa000_0201,
        generation: 1,
    };
    let other_hero = 0x02e0_0000_0000_0042;
    let make_other = |id| {
        let mover = crate::mover::Mover::new(
            crate::mover_settings::MoverSettings::default(),
            Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
            [5.0, 0.0, 0.0],
            0,
            0x18,
        )
        .unwrap();
        crate::game_combat::PlayerBodyState::new(id, 2, 1, 1, other_hero, mover, None, 1, None)
    };
    room.spawn_player_body(make_other(other)).unwrap();
    room.enable_spatial_queries(false, ground, RoomSpatialNeeds::Queries);
    room.enable_actor_voice(catalog);
    room.prepare_spatial_frame(1).unwrap();
    let frame = room.spatial_frame();

    let (mut ecs, subject) = spawn_test_ecs(
        Arc::clone(&graphs),
        PRACTICE_RANGE_MODE,
        SOLDIER,
        1,
        owner.entity,
        crate::match_scene::team_bit(0).unwrap(),
        [0.0; 3],
        None,
        frame,
    );
    let mut component = Component::start(
        Arc::clone(&graphs),
        owner.entity,
        Variables::default(),
        vec![crate::script_init::Root::new(1, 0x0999)],
        FIRST_TICK,
        &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject),
        MAX_INIT_WORK,
    )
    .unwrap();
    component
        .advance_frame(
            FIRST_TICK + 1,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject),
        )
        .unwrap();
    component
        .poll_voice(&mut crate::room_script_world::RoomScriptWorld::new(
            &mut ecs, subject,
        ))
        .unwrap();
    let take_requests = |ecs: &mut bevy_ecs::world::World| {
        ecs.get_mut::<crate::room_script_world::components::ScriptRequestsOutboxComponent>(subject)
            .unwrap()
            .script_requests
            .take()
    };
    let requests = take_requests(&mut ecs);
    room.settle_test_script_requests(owner.entity, requests, FIRST_TICK + 1)
        .map_err(|e: CombatError| e)
        .unwrap();
    let cues: Vec<_> = room
        .take_player_cues()
        .into_iter()
        .filter(|cue| cue.listener == owner)
        .filter_map(|cue| match cue.notice {
            CombatNotice::Voice { stimulus, line, .. } => Some((stimulus, line)),
            _ => None,
        })
        .collect();
    let diag = component.snapshot().unwrap().diagnostics.clone();
    assert_eq!(
        cues,
        vec![
            (0x0EE0_0000_0000_0040, 0x0760_0000_0000_1001),
            (0x0EE0_0000_0000_0042, 0x0760_0000_0000_1002),
        ],
        "diagnostics: {diag:?}"
    );
    // The control graph can name a different speaker and a separate subject.
    // A target-specific line is only eligible for that speaker's own VoiceSet.
    let site = crate::script_init::Site {
        entity: owner.entity,
        instance: 1,
        graph: 0x999,
        node: Some(1),
    };
    let criterion = 0x0d80_0000_0000_0720;
    crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        .queue_actor_voice_with_audience(
            site,
            criterion,
            other.entity,
            None,
            Some(&[owner.entity]),
            &mut |_| 0,
        );
    assert!(take_requests(&mut ecs).is_empty());
    crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        .queue_actor_voice_with_audience(
            site,
            criterion,
            other.entity,
            Some(owner.entity),
            Some(&[]),
            &mut |_| 0,
        );
    assert!(take_requests(&mut ecs).is_empty());
    crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        .queue_actor_voice_with_audience(
            site,
            criterion,
            other.entity,
            Some(owner.entity),
            Some(&[owner.entity]),
            &mut |_| 0,
        );
    let reqs = take_requests(&mut ecs);
    room.settle_test_script_requests(owner.entity, reqs, FIRST_TICK + 2)
        .unwrap();
    let cues = room.take_player_cues();
    assert_eq!(cues.len(), 1);
    assert_eq!(cues[0].source.wire, other.entity);
    assert_eq!(cues[0].listener, owner);
    assert!(
        matches!(cues[0].notice,CombatNotice::Voice{speaker, listener, line:0x0760_0000_0000_2001,..} if speaker==other.entity && listener==owner.entity)
    );
    // Same wire id, different speaker generation before settlement.
    crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject)
        .queue_actor_voice_with_audience(
            site,
            criterion,
            other.entity,
            Some(owner.entity),
            Some(&[owner.entity]),
            &mut |_| 0,
        );
    let delayed = take_requests(&mut ecs);
    assert_eq!(delayed.len(), 1);
    room.spawn_player_body(make_other(BodyId {
        generation: 2,
        ..other
    }))
    .unwrap();
    room.settle_test_script_requests(owner.entity, delayed, FIRST_TICK + 3)
        .unwrap();
    assert!(room.take_player_cues().is_empty());
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 runtime"]
fn prepared_soldier_emote_and_need_healing_close_cleanly() {
    use crate::{
        commands::Command, game_clock::FIRST_TICK, game_combat::RoomSimulation,
        game_combat_messages::CombatNotice, game_content::GameMap,
        game_parameters::ClientWheelAction, game_replication::BodyId,
        script_graph::RoomSpatialNeeds,
    };

    let _runtime_dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = GameMap::practice_range();
    let scene = assets.prepare(map).unwrap();
    let hero = assets.heroes().find_hero("Soldier: 76").unwrap().clone();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let owner = BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    let mover = scene.player_spawn_mover(hero.body, 0).unwrap();
    room.spawn_player_body(crate::game_combat::PlayerBodyState::new(
        owner, 1, 0, 0, hero.guid, mover, None, 1, None,
    ))
    .unwrap();
    room.enable_spatial_queries(false, scene.test_combat_rays(), RoomSpatialNeeds::Queries);
    if let Some(voice) = assets.test_actor_voice() {
        room.enable_actor_voice(voice);
    }
    room.prepare_spatial_frame(FIRST_TICK).unwrap();

    let mut player = assets
        .compile_owner_factory(&scene, &hero)
        .unwrap()
        .start_with_setup(
            OwnerBodySpawn {
                controller: 0xa000_0100,
                entity: owner.entity,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                slot: 0,
                frame: FIRST_TICK,
                pose: Movement::default(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            },
            OwnerBodySetup {
                spatial_frame: room.spatial_frame(),
                ..OwnerBodySetup::default()
            },
        )
        .unwrap();

    // 1. Verify 004B m_publicSchema camera defaults (2286 = 3.0, 2296 = 0x0880000000000003)
    let snap0 = player.component.snapshot().unwrap();
    let body_inst = snap0
        .instances
        .values()
        .find(|inst| inst.graph == 0x004b)
        .expect("004B body graph");
    assert_eq!(body_inst.variables.get(&2286), Some(&Value::Float(3.0)));
    assert_eq!(
        body_inst.variables.get(&2296),
        Some(&Value::Asset(0x0880_0000_0000_0003))
    );

    // 2. Equip a non-looping emote (0x0C8000000000045C, blend 0x0040000000000644, 4.5s) and trigger it
    player.set_wheel_cosmetics(crate::match_scene::WheelCosmetics {
        emote_aliases: [0x0c80_0000_0000_045c, 0, 0, 0],
        emote_blend_trees: [0x0040_0000_0000_0644, 0, 0, 0],
        ..Default::default()
    });
    let step_mover = scene.player_spawn_mover(hero.body, 0).unwrap();
    let mut frame = FIRST_TICK + 20;
    for f in FIRST_TICK + 1..=frame {
        player
            .advance(
                Command {
                    frame: f,
                    ..Command::default()
                },
                &step_mover,
                BodyStep::Posed,
            )
            .unwrap();
    }
    let wheel_req = |action: u64| {
        ClientWheelAction::read(&crate::game_messages::Message {
            id: crate::game_parameters::CLIENT_WHEEL_ACTION,
            fields: BTreeMap::from([
                (0x78, crate::jam_codec::Value::Unsigned(action)),
                (0x80, crate::jam_codec::Value::Bool(true)),
            ]),
        })
        .unwrap()
    };
    let emote_req = wheel_req(0x0a90_0000_0000_0172);
    assert_eq!(player.queue_wheel_selection(emote_req, None).unwrap(), 2);
    assert!(
        player.cinematic_aim().is_some(),
        "emote must engage cinematic aim"
    );

    // Advance enough frames for 023A emote to finish naturally via AnimationTiming
    for _ in 0..400 {
        frame += 1;
        player
            .advance(
                Command {
                    frame,
                    ..Command::default()
                },
                &step_mover,
                BodyStep::Posed,
            )
            .unwrap();
    }
    let after_emote = player.component.snapshot().unwrap();
    assert!(
        !after_emote
            .instances
            .values()
            .any(|inst| inst.graph == 0x023a),
        "emote graph 023A should exit after duration/cancel"
    );
    assert_eq!(
        player.cinematic_aim(),
        None,
        "cinematic aim must clear when returning to first-person"
    );

    // 3. Trigger Need Healing (0x0A90_0000_0000_016C) and verify both 0686:40 action + Voice cue
    let before_actions = after_emote
        .frame_actions
        .back()
        .map_or(0, |a| a.callout.serial);
    let _ = player.take_script_requests();
    let heal_req = wheel_req(0x0a90_0000_0000_016c);
    assert!(player.queue_wheel_selection(heal_req, None).unwrap() > 0);
    for _ in 0..5 {
        frame += 1;
        player
            .advance(
                Command {
                    frame,
                    ..Command::default()
                },
                &step_mover,
                BodyStep::Posed,
            )
            .unwrap();
    }
    let after_heal = player.component.snapshot().unwrap();
    assert!(
        after_heal
            .frame_actions
            .iter()
            .any(|a| a.callout.serial > before_actions),
        "Need Healing must capture a replicated frame action (0686:40 / 05AD:166)"
    );
    let requests = player.take_script_requests();
    room.settle_test_script_requests(owner.entity, requests, frame)
        .unwrap();
    let cues: Vec<_> = room
        .take_player_cues()
        .into_iter()
        .filter(|cue| {
            matches!(
                cue.notice,
                CombatNotice::Voice {
                    stimulus: 0x0ee0_0000_0000_0045,
                    ..
                }
            )
        })
        .collect();
    assert!(
        !cues.is_empty(),
        "Need Healing must emit a CombatNotice::Voice cue with stimulus 0x0ee0_0000_0000_0045"
    );
}
