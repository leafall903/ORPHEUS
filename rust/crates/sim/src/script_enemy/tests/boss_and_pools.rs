use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Boss intro and controller graphs"]
fn authored_boss_intro_end_releases_the_paired_controller_facing() {
    use crate::{game_content::JUNKENSTEIN_REVENGE, script_init::Root};
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let hero = 0x02e0_0000_0000_0002;
    let binding = EnemyBinding {
        mode_voice_set: None,
        body: 0xc000_1000,
        controller: 0xc000_1001,
        hero,
        pair: graphs.enemy_pair(hero).unwrap(),
        mode: JUNKENSTEIN_REVENGE,
        mode_variables: Arc::new(Variables::new()),
        team: 1,
        skin: None,
        pose: Movement::default(),
        gate: None,
        spatial_frame: None,
        roster: None,
        retired_entities: Arc::default(),
        frame: 0,
        now_secs: 0.0,
        spawn_anchors: None,
        game_params: None,
    };
    let mut vitals = Vitals::new(250.0, 0.0, 0.0);
    let (mut ecs, subject) = build_npc_ecs_world(
        Arc::clone(&graphs),
        &binding,
        vitals.clone(),
        TargetTagEffects::default(),
        AiControlRecords::default(),
        IndexMap::new(),
        VecDeque::new(),
        false,
        Variables::new(),
        Variables::new(),
    );
    let (body, controller) = {
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
        let mut intro = Root::listener(1, 0x0ce0, Some(3));
        intro
            .variables
            .extend([(8190, Value::Float(0.05)), (8504, Value::Float(0.0))]);
        let body = Component::start(
            Arc::clone(&graphs),
            binding.body,
            Variables::new(),
            vec![intro],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let mut wave = Root::listener(1, 0x0c95, Some(1));
        wave.variables
            .insert(8370, Value::Array(vec![Value::Vector([74.0, 12.6, -99.0])]));
        let controller = Component::start(
            Arc::clone(&graphs),
            binding.controller,
            Variables::new(),
            vec![wave, Root::listener(2, 0x0ce2, None)],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        (body, controller)
    };
    vitals = std::mem::replace(
        &mut ecs
            .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(subject)
            .unwrap()
            .vitals,
        Vitals::empty(),
    );
    let target_tag_effects = std::mem::take(
        &mut ecs
            .get_mut::<crate::room_script_world::components::ScriptTagsAndModsComponent>(subject)
            .unwrap()
            .target_tag_effects,
    );
    let (control_records, behavior_records, messages) = {
        let mut npc = ecs
            .get_mut::<crate::room_script_world::components::ScriptNpcPairComponent>(subject)
            .unwrap();
        (
            std::mem::take(&mut npc.control_records),
            std::mem::take(&mut npc.behavior_records),
            std::mem::take(&mut npc.messages),
        )
    };
    let mut scripts = EnemyScripts {
        graphs: Arc::clone(&graphs),
        body,
        controller,
        control_records,
        behavior_records,
        target_tag_effects,
        messages,
        scene_messages: Vec::new(),
        retirement_requested: false,
        movement_modifiers: Default::default(),
        is_boss: true,
        has_ally_heal_beam: false,
        has_dual_beam_pursuit: false,
        has_grenade_volley: false,
        has_weapon_volley: false,
        weapon_graphs: Vec::new(),
    };
    assert!(scripts.facing_direction().is_some());
    let snapshot = scripts.controller.snapshot().unwrap();
    assert!(
        snapshot
            .instances
            .values()
            .any(|instance| instance.graph == 0x0cdc)
    );
    for frame in 1..=4 {
        scripts
            .advance(&graphs, &binding, &mut vitals, frame)
            .unwrap();
    }
    let snapshot = scripts.controller.snapshot().unwrap();
    assert!(
        !snapshot
            .instances
            .values()
            .any(|instance| instance.graph == 0x0cdc)
    );
    assert!(!snapshot.instances[&1].states[&1].active);
    assert_eq!(scripts.facing_direction(), None);
    assert_eq!(snapshot.instances[&2].variables[&699], Value::Bool(true));
    assert_eq!(
        scripts
            .take_defender_messages()
            .iter()
            .map(|message| (message.source, message.message))
            .collect::<Vec<_>>(),
        [
            (binding.body, BOSS_INTRO_ENDED),
            (
                binding.body,
                crate::pve_encounter::messages::RESET_HIGHLIGHTS
            )
        ],
    );
    scripts.advance(&graphs, &binding, &mut vitals, 5).unwrap();
    assert!(scripts.take_defender_messages().is_empty());
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Flashbang effect graphs"]
fn authored_flashbang_wrapper_sets_the_loaded_hit_effect_schema() {
    use crate::{game_heroes::HeroCatalog, npc_catalog::encounter_definition};
    use crate::{
        script_codecs::CodecTable,
        script_snapshot_wire::{SnapshotEncoder, View},
    };
    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let heroes = HeroCatalog::load(root.join("data/game_heroes_174.json")).unwrap();
    let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    for (hero, control_immune, entry_rejected) in [
        (REAPER, false, false),
        (ROADHOG, false, false),
        (SUMMONER, false, false),
        (JUNKRAT, false, false),
        (WITCH, false, false),
        (REAPER, true, false),
        (REAPER, false, true),
    ] {
        // Isolated body-adapter probe: declare Normal difficulty and an
        // explicitly empty combat/placement namespace. This does not run
        // the paired controller or establish the projectile-to-effect bridge.
        let definition = encounter_definition(None, &graphs, &heroes, hero).unwrap();
        let binding = EnemyBinding {
            mode_voice_set: None,
            body: 0xc000_1000,
            controller: 0xc000_1001,
            hero,
            pair: graphs.enemy_pair(hero).unwrap(),
            mode: crate::game_content::JUNKENSTEIN_REVENGE,
            mode_variables: Arc::new(Variables::from([(
                6751,
                Value::Asset(0x0d80_0000_0000_195e),
            )])),
            team: 1,
            skin: None,
            pose: Movement::default(),
            gate: None,
            spatial_frame: None,
            roster: Some(Arc::new(Vec::new())),
            retired_entities: Arc::default(),
            frame: 0,
            now_secs: 0.0,
            spawn_anchors: Some(Arc::default()),
            game_params: None,
        };
        let vitals = definition.pools.vitals();
        let record = graphs.enemy_body(binding.pair.body).unwrap();
        let initial =
            script_init::player_entity_variables(record, vitals.total(), vitals.maximum());
        let mut roots = script_init::player_roots(record, &graphs).unwrap();
        if control_immune {
            roots.push(script_init::Root::listener(100, 0x01c9, Some(20)));
        }
        let (mut ecs, subject) = build_npc_ecs_world(
            Arc::clone(&graphs),
            &binding,
            Vitals::empty(),
            TargetTagEffects::default(),
            AiControlRecords::default(),
            Default::default(),
            VecDeque::new(),
            false,
            initial.clone(),
            Variables::new(),
        );
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
        let mut component = Component::start_with_public_schema(
            Arc::clone(&graphs),
            binding.body,
            initial.clone(),
            roots,
            1000,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let exclusion_filter = graphs
            .graph(0x224e)
            .unwrap()
            .node(9)
            .unwrap()
            .field("m_condition.m_filter")
            .unwrap();
        let tag_site = Site {
            entity: binding.body,
            instance: 0,
            graph: 0x224e,
            node: Some(9),
        };
        assert!(
            crate::script_expr::excluded_tags_admit(&exclusion_filter["m_8B2A4DF3"], |tag| {
                world.has_target_tag(tag_site, binding.body, tag)
            })
            .unwrap()
            .unwrap()
        );
        let immunity = TargetTagEffect {
            entity: binding.body,
            tag: 0x0d60_0000_0000_02cb,
            present: true,
        };
        assert!(world.set_target_tag_effect(tag_site, immunity, true));
        assert!(
            !crate::script_expr::excluded_tags_admit(&exclusion_filter["m_8B2A4DF3"], |tag| {
                world.has_target_tag(tag_site, binding.body, tag)
            })
            .unwrap()
            .unwrap()
        );
        assert!(world.set_target_tag_effect(tag_site, immunity, false));
        assert!(
            crate::script_expr::excluded_tags_admit(&exclusion_filter["m_8B2A4DF3"], |tag| {
                world.has_target_tag(tag_site, binding.body, tag)
            })
            .unwrap()
            .unwrap()
        );
        if entry_rejected {
            component
                .set_entity_variable(2547, Value::Bool(true), &mut world)
                .unwrap();
            component.run_now(&mut world).unwrap();
        }
        let entry_guard = graphs
            .graph(0x224e)
            .unwrap()
            .node(4)
            .unwrap()
            .field("m_condition")
            .unwrap();
        let native_entry = component
            .evaluate_state_config(1, 0, entry_guard, &mut world)
            .unwrap();
        let admitted = crate::script_expr::truthy(&native_entry);
        if entry_rejected {
            assert!(!admitted);
        }
        let gate = graphs
            .graph(0x224e)
            .unwrap()
            .node(122)
            .unwrap()
            .field("m_condition")
            .unwrap();
        let stack_var = crate::script_expr::dynamic(&gate["m_E50CF556"])
            .unwrap()
            .unwrap();
        let stack_prio = crate::script_expr::stack_priority(&gate["m_012B7AF7"]).unwrap();
        assert_eq!(
            component.permits_entity_stack(stack_var.id, stack_prio),
            Some(!control_immune)
        );
        assert_eq!(
            component
                .evaluate_state_config(1, 0, gate, &mut world)
                .unwrap(),
            Value::Bool(!control_immune)
        );
        component
            .receive_play_script(
                Site {
                    entity: 0xa000_0101,
                    instance: 1,
                    graph: 0x01e9,
                    node: Some(7),
                },
                &PlayScript {
                    policy: 2,
                    overrides: vec![],
                    graph: 0x0228,
                    source: 0xa000_0101,
                    parameters: vec![],
                    auto_retire: false,
                },
                &mut world,
            )
            .unwrap();
        component
            .queue_entity_message_from(0xa000_0101, 0x0240_0000_0000_000f, Variables::new())
            .unwrap();
        component.run_now(&mut world).unwrap();
        let snapshot = component.snapshot().unwrap();
        let effects: Vec<_> = snapshot
            .instances
            .values()
            .filter(|instance| instance.graph == 0x224e)
            .collect();
        assert_eq!(effects.len(), 1);
        let effect = effects[0];
        assert_eq!(effect.variables[&215], Value::Float(f64::from(0.8f32)));
        assert_eq!(
            effect.variables[&27606],
            Value::Asset(0x0d80_0000_0000_4eb6)
        );
        assert_eq!(effect.variables[&9292], Value::Asset(0x0b90_0000_0000_0060));
        assert_eq!(
            effect.variables[&28383],
            Value::Asset(0x0300_0000_0000_05d9)
        );
        assert_eq!(effect.variables[&0x1b], Value::Entity(0xa000_0101));
        assert!(
            snapshot.initialization_complete(),
            "Boss {hero:X}: {:?}",
            snapshot.diagnostics
        );
        encoder
            .full(&encoder.project(snapshot, View::Observer).unwrap())
            .unwrap();
        assert!(!effect.states[&64].active, "deferred queue drain completed");
        assert!(
            effect.states[&71].active,
            "authored remote-schema state retained"
        );
        assert!(
            snapshot
                .variables
                .get(&31528)
                .is_none_or(|value| { *value == Value::Array(vec![]) })
        );
        for frame in 1001..=1100 {
            component.advance_frame(frame, &mut world).unwrap();
            let snapshot = component.snapshot().unwrap();
            assert!(
                snapshot.initialization_complete(),
                "Boss {hero:X}, frame {frame}: {:?}",
                snapshot.diagnostics
            );
            encoder
                .full(&encoder.project(snapshot, View::Observer).unwrap())
                .unwrap();
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Boss body/controller graphs"]
fn prepared_boss_pools_register_without_profile_duplication() {
    use crate::{game_heroes::HeroCatalog, npc_catalog::encounter_definition};
    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let heroes = HeroCatalog::load(root.join("data/game_heroes_174.json")).unwrap();
    for index in [2, 4, 0x16, 0x40, 0x65] {
        let hero = 0x02e0_0000_0000_0000 | index;
        let definition = encounter_definition(None, &graphs, &heroes, hero).unwrap();
        let binding = EnemyBinding {
            mode_voice_set: None,
            body: 0xc000_1000,
            controller: 0xc000_1001,
            hero,
            pair: graphs.enemy_pair(hero).unwrap(),
            mode: crate::game_content::JUNKENSTEIN_REVENGE,
            mode_variables: Arc::new(Variables::new()),
            team: 1,
            skin: None,
            pose: Movement::default(),
            gate: None,
            spatial_frame: None,
            roster: None,
            retired_entities: Arc::default(),
            frame: 0,
            now_secs: 0.0,
            spawn_anchors: None,
            game_params: None,
        };
        let mut vitals = definition.pools.vitals();
        let startup =
            EnemyScripts::start(Arc::clone(&graphs), &definition, &binding, 0, &mut vitals);
        assert_eq!(vitals.maximum(), definition.pools.total(), "Boss {hero:X}");
        for (kind, expected) in [
            (PoolKind::Health, definition.pools.health),
            (PoolKind::Armour, definition.pools.armour),
            (PoolKind::Shields, definition.pools.shields),
        ] {
            assert_eq!(
                vitals.amount(Some(kind), true),
                expected,
                "Boss {hero:X} {kind:?}"
            );
            assert_eq!(
                vitals.amount(Some(kind), false),
                expected,
                "Boss {hero:X} {kind:?}"
            );
        }
        // This isolates pool registration even while other Boss operations
        // remain unsupported. It must continue to pass after full startup works.
        if let Err(error) = startup {
            for issue in [
                "health pool registration",
                "health pool target",
                "health pool capacity",
                "health pool initial amount",
                "AI weapon control component",
            ] {
                assert!(!error.contains(issue), "Boss {hero:X}: {error}");
            }
            if matches!(index, 2 | 0x40) {
                assert!(error.starts_with("enemy controller startup:"), "{error}");
                for class in [
                    "STU_200B27C5",
                    "STU_AF1A4047",
                    "STU_55F72184",
                    "STU_E834E718",
                    "STU_632B74B9",
                    "STU_D52B9026",
                    "STU_E0D2F3AA",
                ] {
                    assert!(!error.contains(class), "Boss {hero:X}: {error}");
                }
            }
            eprintln!("Boss {hero:X} remaining startup diagnostics: {error}");
        }
    }
}

#[test]
fn common_enemy_pools_replace_bootstrap_and_follow_damage_abort_and_reentry() {
    use serde_json::json;
    let node = |pos, class, state: Option<u16>, mut fields: Json| {
        fields["m_2BBEEAB8"] = json!(state.is_some());
        fields["m_ADEB6E05"] = json!(class == "STUStatescriptActionSetVar");
        json!({"pos":pos,"class":class,"uid":pos,"rid":pos,"remote":-1,
                "state":state,"fields":fields,"client_only":false,"server_only":false})
    };
    let variable = |id| json!({"$":"STUConfigVarDynamic","m_identifier":id,"m_60DB8F99":true});
    let owner = json!({"$":"STU_B5A0CAF0"});
    let pool = |pos: u16, kind, amount, current, output| {
        node(
            pos,
            "STUStatescriptStateHealthPool",
            Some(pos - 1),
            json!({
                "m_FA3ECC43":owner,"m_7E8B666C":kind,"m_amount":{"$":"STUConfigVarInt","m_value":amount},
                "m_BCFDD2E9":current,"m_69A20070":{"$":"STU_FEDD683C","m_entity":owner},
                "m_4895B8B6":{"$":"STUConfigVarBool","m_value":true},
                "m_64839023":{"$":"STUConfigVarBool","m_value":false},
                "m_0E8A5C8E":{"$":"STUConfigVarBool","m_value":false},"m_CEAB19E8":output,
                "m_onEndPlug":{"$":"STUStatescriptOutputPlug","links":if kind==0 {json!([[6,"m_inPlug"]])}else{json!([])}}
            }),
        )
    };
    let nodes = vec![
        node(
            0,
            "STUStatescriptEntry",
            None,
            json!({"m_outPlug":{"$":"STUStatescriptOutputPlug","links":[[1,"m_beginPlug"],[2,"m_beginPlug"],[3,"m_beginPlug"]]}}),
        ),
        pool(
            1,
            0,
            200,
            json!({"$":"STUConfigVarInt","m_value":175}),
            variable(9001),
        ),
        pool(2, 1, 50, Json::Null, Json::Null),
        pool(3, 2, 25, Json::Null, Json::Null),
        node(
            4,
            "STUStatescriptEntryGameMessage",
            None,
            json!({"m_gameMessage":{"m_gameMessage":"0x0240000000000002"},"m_outPlug":{"$":"STUStatescriptOutputPlug","links":[[1,"m_F198FD3A"]]}}),
        ),
        node(
            5,
            "STUStatescriptEntryGameMessage",
            None,
            json!({"m_gameMessage":{"m_gameMessage":"0x0240000000000003"},"m_outPlug":{"$":"STUStatescriptOutputPlug","links":[[1,"m_beginPlug"]]}}),
        ),
        node(
            6,
            "STUStatescriptActionSetVar",
            None,
            json!({"m_out_Var":variable(9002),"m_value":variable(9001)}),
        ),
    ];
    let graph = |index, nodes: Vec<Json>, states, entries| {
        json!({"index":index,"items":nodes.len(),"nodes":nodes,
            "states":states,"entries":entries,"fields":{},"remote":[],"sync_vars":[],"containers":{},"unknown_nodes":[],
            "header":{"m_nodesBitCount":4,"m_statesBitCount":4,"m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}})
    };
    let body = |index| {
        json!({"hero":if index==51 {Some("0x02E0000000000175")}else{None},"name":"Fixture","manager":null,"weapons":[],"target_tags":[],
            "graphs":[{"graph":index,"m_1EB5A024":null,"m_75408640":0}]})
    };
    let data = json!({"version":1,"graphs":[graph(51,nodes,json!([1,2,3]),json!([0,4,5])),graph(43,vec![],json!([]),json!([]))],"bodies":{},"missing":[],
            "junkenstein":{"pairs":{"0x02E0000000000175":{"body":"0x04000000000016BE","controller":"0x04000000000016BF"}},
                "entities":{"0x04000000000016BE":body(51),"0x04000000000016BF":body(43)}}});
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&data).unwrap()).unwrap());
    let (_, _, definition, _) = fixture(false);
    let binding = EnemyBinding {
        mode_voice_set: None,
        body: 0xc000_1000,
        controller: 0xc000_1001,
        hero: definition.hero,
        pair: graphs.enemy_pair(definition.hero).unwrap(),
        mode: 0x0230_0000_0000_019f,
        mode_variables: Arc::new(Variables::new()),
        team: 1,
        skin: None,
        pose: Movement::default(),
        gate: None,
        spatial_frame: None,
        roster: None,
        retired_entities: Arc::default(),
        frame: 0,
        now_secs: 0.0,
        spawn_anchors: None,
        game_params: None,
    };
    let mut vitals = definition.pools.vitals();
    let mut scripts =
        EnemyScripts::start(Arc::clone(&graphs), &definition, &binding, 0, &mut vitals).unwrap();
    assert_eq!((vitals.total(), vitals.maximum()), (250.0, 275.0));
    let pool_id = match scripts.body.snapshot().unwrap().instances[&1].states[&0].kind {
        script_init::StateKind::HealthPool { pool: Some(id) } => id,
        _ => panic!("missing health state"),
    };
    let mut expected = Vitals::with_current_health(200.0, 50.0, 25.0, 175.0);
    let death = crate::vitals::Death {
        time: 0.0,
        frame: 0,
        killer: 99,
    };
    assert_eq!(vitals.damage(100.0, death), expected.damage(100.0, death));
    scripts.advance(&graphs, &binding, &mut vitals, 1).unwrap();
    let remaining = expected.amount(Some(PoolKind::Health), false);
    assert_eq!(
        scripts.body.snapshot().unwrap().variables[&9001],
        Value::Float(remaining)
    );
    scripts
        .body
        .queue_entity_message(0x0240_0000_0000_0002, Variables::new())
        .unwrap();
    scripts.advance(&graphs, &binding, &mut vitals, 2).unwrap();
    assert_eq!(
        scripts.body.snapshot().unwrap().variables[&9002],
        Value::Float(remaining)
    );
    assert_eq!(vitals.pool_current(pool_id), None);
    assert_eq!(vitals.maximum(), 75.0);
    scripts
        .body
        .queue_entity_message(0x0240_0000_0000_0003, Variables::new())
        .unwrap();
    scripts.advance(&graphs, &binding, &mut vitals, 3).unwrap();
    let next_id = match scripts.body.snapshot().unwrap().instances[&1].states[&0].kind {
        script_init::StateKind::HealthPool { pool: Some(id) } => id,
        _ => panic!("missing restarted health state"),
    };
    assert!(next_id > pool_id);
    assert_eq!(vitals.pool_current(next_id), Some(175.0));
    assert_eq!(vitals.maximum(), 275.0);
    assert_eq!(vitals.heal(25.0), 25.0);
    scripts.advance(&graphs, &binding, &mut vitals, 4).unwrap();
    assert_eq!(
        scripts.body.snapshot().unwrap().variables[&9001],
        Value::Float(200.0)
    );
    assert_eq!(
        scripts.body.snapshot().unwrap().variables[&1737],
        Value::Float(275.0)
    );
}

#[test]
fn shared_retired_entity_contract() {
    use crate::{
        script_entity_state::EntityScriptState,
        script_expr::{Context, Variable},
    };
    use serde_json::json;
    struct Host<'a, 'b> {
        world: &'a mut crate::room_script_world::RoomScriptWorld<'b>,
        target: u32,
    }
    impl Context for Host<'_, '_> {
        fn variable(&mut self, variable: Variable) -> Value {
            assert_eq!(variable.id, 1);
            Value::Entity(self.target)
        }
        fn entity_member(&mut self, entity: u32, id: u32) -> Option<Value> {
            self.world.entity_variable(entity, id)
        }
        fn entity_exists(&mut self, entity: u32) -> Option<bool> {
            self.world.entity_exists(entity)
        }
        fn entity_team(&mut self, entity: u32) -> Option<i8> {
            let body = self
                .world
                .world
                .get::<crate::room_script_world::components::ScriptSubjectComponent>(
                    self.world.subject,
                )
                .unwrap()
                .entity;
            self.world.entity_team(
                Site {
                    entity: body,
                    instance: 1,
                    graph: 0x7000,
                    node: Some(0),
                },
                entity,
            )
        }
    }
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-retired-entity-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["case_id"], "statescript.retired-entity.v1");
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["target_build"], 104319);
    let cases = contract["input"]["cases"].as_array().unwrap();
    let results = contract["expected"]["results"].as_array().unwrap();
    assert_eq!(cases.len(), results.len());
    for (case, expected) in cases.iter().zip(results) {
        assert_eq!(case["name"], expected["name"]);
        let (graphs, _, definition, _) = fixture(false);
        let target = u32::try_from(case["entity"].as_u64().unwrap()).unwrap();
        let state = case["state"].as_str().unwrap();
        let variables = case
            .get("value")
            .and_then(Json::as_bool)
            .map(|value| Variables::from([(6604, Value::Bool(value))]))
            .unwrap_or_default();
        let binding = EnemyBinding {
            mode_voice_set: None,
            body: 0xc000_1000,
            controller: 0xc000_1001,
            hero: definition.hero,
            pair: graphs.enemy_pair(definition.hero).unwrap(),
            mode: 0x0230_0000_0000_0003,
            mode_variables: Arc::default(),
            team: 1,
            skin: None,
            pose: Movement::default(),
            gate: None,
            frame: 0,
            now_secs: 0.0,
            spawn_anchors: None,
            game_params: None,
            retired_entities: Arc::new(if state == "retired" {
                BTreeSet::from([target])
            } else {
                BTreeSet::new()
            }),
            spatial_frame: None,
            roster: (!matches!(state, "retired" | "unavailable")).then(|| {
                Arc::new(vec![EnemyTarget {
                    hero: None,
                    filter_flags: None,
                    tags: Default::default(),
                    health: None,
                    velocity: None,
                    entity: target,
                    team: u8::try_from(case["team"].as_u64().unwrap()).unwrap(),
                    pose: TargetPose {
                        feet: [0.0; 3],
                        height: 1.8,
                        radius: 0.35,
                        eye: 1.55,
                    },
                    alive: true,
                    script_state: match state {
                        "running" => EntityScriptState::Running(Arc::new(variables)),
                        "absent" => EntityScriptState::Absent,
                        "faulted" => EntityScriptState::Unavailable,
                        _ => panic!("unknown state {state}"),
                    },
                }])
            }),
        };
        let (mut ecs, subject) = build_npc_ecs_world(
            Arc::clone(&graphs),
            &binding,
            definition.pools.vitals(),
            TargetTagEffects::default(),
            AiControlRecords::default(),
            IndexMap::new(),
            VecDeque::new(),
            false,
            Variables::new(),
            Variables::new(),
        );
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
        let mut host = Host {
            world: &mut world,
            target,
        };
        let mut actual = serde_json::Map::new();
        for (key, config) in contract["input"]["queries"].as_object().unwrap() {
            let result = crate::script_expr::evaluate(config, &mut host);
            let value = match result {
                Ok(Value::Null) => Json::Null,
                Ok(Value::Bool(value)) => json!(value),
                Ok(Value::Integer(value)) => json!(value),
                Err(
                    crate::script_expr::EvalError::UnavailableEntityVariable { .. }
                    | crate::script_expr::EvalError::UnsupportedConfig(_),
                ) => json!("unavailable"),
                other => panic!("{} {key}: {other:?}", case["name"]),
            };
            actual.insert(key.clone(), value);
        }
        assert_eq!(Json::Object(actual), expected["output"], "{}", case["name"]);
    }
}

#[test]
fn enemy_registries_validate_owners_and_preserve_priority_order() {
    let (graphs, _, definition, _) = fixture(false);
    let binding = EnemyBinding {
        mode_voice_set: None,
        body: 0xc000_1000,
        controller: 0xc000_1001,
        hero: definition.hero,
        pair: graphs.enemy_pair(definition.hero).unwrap(),
        mode: 0x0230_0000_0000_019f,
        mode_variables: Arc::new(Variables::new()),
        team: 1,
        skin: None,
        pose: Movement::default(),
        gate: None,
        spatial_frame: None,
        roster: None,
        retired_entities: Arc::default(),
        frame: 0,
        now_secs: 0.0,
        spawn_anchors: None,
        game_params: None,
    };
    let (mut ecs, subject) = build_npc_ecs_world(
        Arc::clone(&graphs),
        &binding,
        definition.pools.vitals(),
        TargetTagEffects::default(),
        AiControlRecords::default(),
        indexmap::IndexMap::new(),
        VecDeque::new(),
        false,
        Variables::new(),
        Variables::new(),
    );
    let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
    let site = |node| Site {
        entity: binding.controller,
        instance: 1,
        graph: 0x0cf3,
        node: Some(node),
    };
    let record = |priority, prefer_later| script_init::AiBehaviorRequest {
        class: "STU_B61E6681",
        priority,
        prefer_later,
        flag: false,
        shared: [0.0; 2],
        inputs: [0.0; 5],
    };
    for (node, priority, prefer_later) in [
        (1, 0.0, false),
        (2, 10.0, false),
        (3, 10.0, false),
        (4, 10.0, true),
    ] {
        assert_eq!(
            world.ai_behavior_request(site(node), record(priority, prefer_later), true),
            Some(true)
        );
    }
    fn npc_ref<'a>(
        world: &'a crate::room_script_world::RoomScriptWorld<'_>,
    ) -> &'a crate::room_script_world::components::ScriptNpcPairComponent {
        world
            .world
            .get::<crate::room_script_world::components::ScriptNpcPairComponent>(world.subject)
            .unwrap()
    }
    assert_eq!(
        npc_ref(&world)
            .behavior_records
            .keys()
            .map(|key| key.2)
            .collect::<Vec<_>>(),
        [4, 2, 3, 1]
    );
    let mut updated = record(0.0, false);
    updated.inputs[0] = 3.0;
    assert_eq!(
        world.ai_behavior_request(site(1), updated, true),
        Some(true)
    );
    assert_eq!(
        npc_ref(&world)
            .behavior_records
            .keys()
            .map(|key| key.2)
            .collect::<Vec<_>>(),
        [4, 2, 3, 1]
    );
    assert_eq!(
        npc_ref(&world).behavior_records[&(binding.controller, 1, 1)].inputs[0],
        3.0
    );
    assert_eq!(
        world.ai_behavior_request(site(2), record(10.0, false), false),
        Some(true)
    );
    assert_eq!(
        npc_ref(&world)
            .behavior_records
            .keys()
            .map(|key| key.2)
            .collect::<Vec<_>>(),
        [4, 3, 1]
    );
    let mut foreign = site(5);
    foreign.entity = binding.body;
    assert_eq!(
        world.ai_behavior_request(foreign, record(10.0, false), true),
        None
    );
    let weapon = AiWeaponOverride {
        target: binding.body,
        slot: 0,
        identifier: 0x0d80_0000_0000_023a,
        enabled: false,
        priority: 0.0,
        prefer_later: false,
    };
    let stronger = AiWeaponOverride {
        enabled: true,
        priority: 10.0,
        ..weapon
    };
    let replace_equal = AiWeaponOverride {
        prefer_later: true,
        ..stronger
    };
    for (node, record) in [
        (1, weapon),
        (2, stronger),
        (3, stronger),
        (4, replace_equal),
    ] {
        assert_eq!(
            world.ai_weapon_override(site(node), record, true),
            Some(true)
        );
    }
    let ordered = |world: &crate::room_script_world::RoomScriptWorld<'_>| {
        npc_ref(world)
            .control_records
            .weapons
            .keys()
            .map(|site| site.node.unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(ordered(&world), [4, 2, 3, 1]);
    assert_eq!(npc_ref(&world).control_records.weapons[&site(1)], weapon);
    assert_eq!(
        world.ai_weapon_override(site(5), AiWeaponOverride { slot: 1, ..weapon }, true),
        Some(false)
    );
    assert_eq!(
        world.ai_weapon_override(
            site(5),
            AiWeaponOverride {
                target: binding.controller,
                ..weapon
            },
            true
        ),
        None
    );
    assert_eq!(ordered(&world), [4, 2, 3, 1]);
    assert_eq!(
        world.ai_weapon_override(site(4), replace_equal, false),
        Some(true)
    );
    assert_eq!(ordered(&world), [2, 3, 1]);

    let source = site(1);
    let body_source = Site {
        entity: binding.body,
        ..source
    };
    let effect = TargetTagEffect {
        entity: binding.body,
        tag: 0x0d60_0000_0000_0422,
        present: true,
    };
    assert_eq!(
        world.has_target_tag(source, binding.body, effect.tag),
        Some(false)
    );
    assert!(!world.set_target_tag_effect(source, effect, true));
    assert!(world.set_target_tag_effect(body_source, effect, true));
    assert_eq!(
        world.has_target_tag(source, binding.body, effect.tag),
        Some(true)
    );
    assert_eq!(
        world.has_target_tag(source, binding.controller, effect.tag),
        Some(false)
    );
    assert!(world.set_target_tag_effect(body_source, effect, false));
    assert_eq!(
        world.has_target_tag(source, binding.body, effect.tag),
        Some(false)
    );

    for config in [
        serde_json::json!({"$":"STU_37F20D24"}),
        serde_json::json!({"$":"STU_37F20D24","m_EE729DCB":0,"m_resourceKey":null}),
    ] {
        assert_eq!(
            world.native(source, &config),
            Some(Value::Asset(binding.mode))
        );
    }
    for config in [
        serde_json::json!({"$":"STU_37F20D24","m_resourceKey":"0x0D80000000000001"}),
        serde_json::json!({"$":"STU_37F20D24","m_unknown":null}),
    ] {
        assert_eq!(world.native(source, &config), None);
    }
    let body_site = Site {
        entity: binding.body,
        ..source
    };
    let foreign_site = Site {
        entity: 999,
        ..source
    };
    assert_eq!(world.health_pool_current(body_site, 3), Some(200.0));
    for invalid in [source, foreign_site] {
        assert_eq!(
            world.add_health_pool(invalid, PoolKind::Health, 100.0, 100.0),
            None
        );
        assert_eq!(world.health_pool_current(invalid, 3), None);
        assert_eq!(world.remove_health_pool(invalid, 3), None);
    }
    fn vitals_ref<'a>(world: &'a crate::room_script_world::RoomScriptWorld<'_>) -> &'a Vitals {
        &world
            .world
            .get::<crate::room_script_world::components::ScriptVitalsComponent>(world.subject)
            .unwrap()
            .vitals
    }
    assert_eq!(vitals_ref(&world).total(), 275.0);
    let wave_site = Site {
        entity: binding.body,
        graph: 0x0cbc,
        ..source
    };
    let bonus = world.add_wave_health(wave_site, 750.0).unwrap().unwrap();
    assert_eq!(vitals_ref(&world).total(), 1025.0);
    assert_eq!(world.add_wave_health(wave_site, 750.0), None);
    assert_eq!(world.remove_health_pool(wave_site, bonus), Some(750.0));
    assert_eq!(vitals_ref(&world).total(), 275.0);
    assert_eq!(world.entity_hero(source, binding.body), Some(binding.hero));
    assert_eq!(world.entity_hero(source, binding.controller), None);
    assert_eq!(
        world.entity_definition(source, binding.body),
        Some(binding.pair.body)
    );
    assert_eq!(
        world.entity_definition(source, binding.controller),
        Some(binding.pair.controller)
    );
    assert_eq!(world.entity_definition(source, 999), None);
    assert_eq!(world.entity_definition(foreign_site, binding.body), None);
    assert_eq!(
        world.entity_hero(
            Site {
                entity: 999,
                ..source
            },
            binding.body
        ),
        None
    );
    assert_eq!(
        world.entity_health(source, binding.body, Some(PoolKind::Health), false),
        Some(200.0)
    );
    assert_eq!(
        world.entity_health(
            Site {
                entity: 999,
                ..source
            },
            binding.body,
            None,
            false
        ),
        None
    );
    assert_eq!(
        world.entity_filter_flags(source, binding.body),
        Some(0x1000001)
    );
    world
        .world
        .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(world.subject)
        .unwrap()
        .vitals
        .damage(
            1000.0,
            crate::vitals::Death {
                time: 0.0,
                frame: 1,
                killer: 999,
            },
        );
    assert_eq!(
        world.entity_filter_flags(source, binding.body),
        Some(0x1000011)
    );
    assert_eq!(
        world.entity_health(source, binding.body, None, false),
        Some(0.0)
    );
    assert_eq!(
        world.entity_health(source, binding.body, Some(PoolKind::Health), true),
        Some(200.0)
    );
    assert_eq!(world.add_wave_health(wave_site, 750.0), Some(None));
}
