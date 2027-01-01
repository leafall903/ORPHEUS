use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein runtime"]
fn castle_summoner_deadeye_sightlines_follow_real_collision() {
    use crate::game_bots::{BotCatalog, BotWalk};
    use crate::game_content::{JUNKENSTEIN_MAP, JunkensteinCard, MapCatalog};
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::scene_assets::SceneAssets::load(&runtime).unwrap();
    let card = JunkensteinCard::from_index(0x3c).unwrap();
    let map = MapCatalog::load(runtime.join("data/game_maps_174.json"))
        .unwrap()
        .game_map(
            JUNKENSTEIN_MAP,
            card.mode,
            "Junkenstein's Revenge",
            false,
            &[4, 0],
        )
        .unwrap();
    let mut scene = assets.prepare_junkenstein(map, card, 0).unwrap();
    let hero = scene.heroes().find_hero("Symmetra").unwrap();
    let catalog=BotCatalog::from_json(&serde_json::json!({
        "heroes":{"0x02E0000000000016":{"name":"Sightline target","body":format!("0x{:016X}",hero.body),"health":1000}},
        "maps":{"0x03":{"hints":{},"spawners":[{"hero":"0x02E0000000000016","team":1,
            "position":[61.984676361083984,18.126224517822266,-103.21149444580078],
            "rotation":[0,0,0,1],"graphs":[]}]}}
    }).to_string()).unwrap();
    let bots = catalog.make(3, |_| BotWalk::default());
    let pose = scene.bot_simulation().1.target(&bots[0]);
    let mut selection = scene.deadeye_scene(0).unwrap();
    selection.targets.push(DeadeyeTarget {
        velocity: Some([0.0; 3]),
        script_state: Default::default(),
        entity: bots[0].entity,
        pose,
        health: 1000.0,
    });
    for [x, y, z] in [
        [87.013671875, 12.6474609375, -64.34765625],
        [79.775390625, 13.0693359375, -78.779296875],
    ] {
        let origin = [x, y + eye_height(CASSIDY, false), z];
        let direction = selection
            .shot_direction(origin, bots[0].entity)
            .expect("the actual auto-aim point is exposed above the balcony");
        let [a, b] = pose.segment();
        let reach = capsule_entry_distance(
            origin,
            direction,
            norm(target_delta(origin, pose)),
            a,
            b,
            pose.radius,
        )
        .unwrap();
        assert!(
            selection
                .collision
                .as_ref()
                .unwrap()
                .cast_ray(origin, direction, reach, MOVER_CATEGORY)
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn shared_deadeye_aim_ray_visibility_contract() {
    use crate::collision_cache::{CollisionCache, Mesh, Triangle};
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/deadeye-aim-ray-visibility-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["case_id"], "deadeye.aim-ray-visibility.v1");
    assert_eq!(contract["target_build"], 104319);
    let origin: Vec3 = serde_json::from_value(contract["input"]["origin"].clone()).unwrap();
    let raw = &contract["input"]["target"];
    let pose = TargetPose {
        feet: serde_json::from_value(raw["feet"].clone()).unwrap(),
        height: raw["height"].as_f64().unwrap(),
        radius: raw["radius"].as_f64().unwrap(),
        eye: raw["eye"].as_f64().unwrap(),
    };
    for case in contract["input"]["cases"].as_array().unwrap() {
        let triangles: Vec<[[f32; 3]; 3]> =
            serde_json::from_value(case["triangles"].clone()).unwrap();
        let cache=CollisionCache {
            header:serde_json::from_value(serde_json::json!({"meshes":[[triangles.len()*3,triangles.len()]],"hulls":0,"models":0,"placements":0,"identifiers":[]})).unwrap(),
            meshes:vec![Mesh {vertices:triangles.iter().flatten().copied().collect(),
                triangles:(0..triangles.len()).map(|index|Triangle {corners:[index as i32*3,index as i32*3+1,index as i32*3+2],wings:[-1;3],mask:MOVER_CATEGORY,surface:0}).collect()}],
            hulls:vec![],models:vec![],placements:vec![],
        };
        let selection = DeadeyeScene {
            health: None,
            collision: Some(Arc::new(
                CollisionScene::movement_probe(&cache, &BTreeSet::new()).unwrap(),
            )),
            targets: vec![DeadeyeTarget {
                entity: 0xc000_1000,
                pose,
                health: 1000.0,
                velocity: None,
                script_state: Default::default(),
            }],
            view_subjects: BTreeMap::new(),
        };
        let expected = case["expected"]["visible"].as_bool().unwrap();
        assert_eq!(
            selection.aim_point_visible(origin, pose),
            expected,
            "{}",
            case["name"]
        );
        assert_eq!(
            selection.shot_direction(origin, 0xc000_1000).is_some(),
            expected,
            "{}",
            case["name"]
        );
        assert_eq!(
            selection.select(origin, [0.0, 0.0, 1.0], 200.0, 180.0, true),
            if expected { vec![0xc000_1000] } else { vec![] },
            "{}",
            case["name"]
        );
    }
}

#[test]
fn legacy_engine_table_is_available_only_in_encounter_modes() {
    use crate::script_expr::EngineSetting;
    let (factory, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: Some(0),
    };
    assert_eq!(
        crate::script_init::WorldEntities::engine_setting(
            &crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
            site,
            0xe1c1_e402
        ),
        EngineSetting::Unavailable
    );
    for mode in [
        crate::game_content::JUNKENSTEIN_REVENGE,
        crate::game_content::JUNKENSTEIN_ENDLESS,
    ] {
        let bundle = serde_json::json!({
            "version": 1, "graphs": [], "bodies": {}, "missing": [],
            "mode_rulesets": [{
                "mode": format!("0x{mode:016X}"),
                "engine_settings": [{"id": 0xe1c1_e402u32, "value": 128}],
            }],
        });
        runtime.env_mut().graphs =
            Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
        runtime.env_mut().mode = mode;
        assert_eq!(
            crate::script_init::WorldEntities::engine_setting(
                &crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
                site,
                0xe1c1_e402
            ),
            EngineSetting::Present(Value::Integer(128))
        );
        assert_eq!(
            crate::script_init::WorldEntities::engine_setting(
                &crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
                site,
                0
            ),
            EngineSetting::Missing
        );
    }
    runtime.env_mut().mode = TUTORIAL_MODE;
    assert_eq!(
        crate::script_init::WorldEntities::engine_setting(
            &crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
            site,
            0xe1c1_e402
        ),
        EngineSetting::Unavailable
    );
}

#[test]
fn owner_engine_settings_follow_the_authored_mode_table() {
    use crate::script_expr::EngineSetting;

    let (factory, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-mode-rulesets-v1.json"
    ))
    .unwrap();
    runtime.env_mut().graphs = Arc::new(
        GraphStore::from_json(&serde_json::to_vec(&contract["input"]["bundle"]).unwrap()).unwrap(),
    );
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: Some(0),
    };

    runtime.env_mut().mode = 0xa1;
    for hero in [SOLDIER, CASSIDY] {
        runtime.subject_comp_mut().hero = hero;
        assert_eq!(
            crate::script_init::WorldEntities::engine_setting(
                &crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
                site,
                101
            ),
            EngineSetting::Present(Value::Bool(false))
        );
        assert_eq!(
            crate::script_init::WorldEntities::engine_setting(
                &crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
                site,
                104
            ),
            EngineSetting::Present(Value::Null)
        );
    }
    assert_eq!(
        crate::script_init::WorldEntities::engine_setting(
            &crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
            site,
            105
        ),
        EngineSetting::Missing
    );

    for (mode, expected) in [
        (0xa2, EngineSetting::Unavailable),
        (0xa3, EngineSetting::Missing),
        (0xa4, EngineSetting::Present(Value::Bool(true))),
    ] {
        runtime.env_mut().mode = mode;
        assert_eq!(
            crate::script_init::WorldEntities::engine_setting(
                &crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
                site,
                101
            ),
            expected
        );
    }
}

#[test]
fn owner_reports_absent_host_contexts_only_for_valid_own_body() {
    let (factory, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    let mut world = runtime.script_world();
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: Some(7),
    };
    for mode in [
        PRACTICE_RANGE_MODE,
        crate::game_content::JUNKENSTEIN_REVENGE,
    ] {
        world
            .world
            .resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
            .mode = mode;
        for (entity, expected) in [
            (spawn.entity, Some(false)),
            (spawn.controller, None),
            (spawn.entity + 1, None),
            (0, None),
        ] {
            let site = Site { entity, ..site };
            assert_eq!(world.local_combat_context_available(site), expected);
            assert_eq!(world.spatial_binding_owner_available(site), expected);
            assert_eq!(world.outline_context_available(site), expected);
            assert_eq!(world.voice_context(site), expected);
        }
    }

    runtime.subject_comp_mut().entity = 0;
    let invalid = Site { entity: 0, ..site };
    let mut world = runtime.script_world();
    assert_eq!(world.local_combat_context_available(invalid), None);
    assert_eq!(world.spatial_binding_owner_available(invalid), None);
    assert_eq!(world.outline_context_available(invalid), None);
    assert_eq!(world.voice_context(invalid), None);
}

#[test]
fn cassidy_fan_rules_read_strictly_from_authored_mode_rulesets() {
    let (factory, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    let bundle = serde_json::json!({
        "version": 1, "graphs": [], "bodies": {}, "missing": [],
        "mode_rulesets": [
            {
                "mode": format!("0x{:016X}", crate::game_content::JUNKENSTEIN_REVENGE),
                "rules": [
                    {"id": 0x2819, "value": 1.0},
                    {"id": 0x290c, "value": true},
                ],
            },
            {
                "mode": format!("0x{:016X}", PRACTICE_RANGE_MODE),
                "rules": [
                    {"id": 0x290c, "value": true},
                ],
            },
        ],
    });
    runtime.env_mut().graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    runtime.subject_comp_mut().hero = CASSIDY;
    runtime.env_mut().mode = crate::game_content::JUNKENSTEIN_REVENGE;
    assert_eq!(
        runtime.script_world().ruleset(0x2819),
        Some(Value::Float(1.0))
    );
    assert_eq!(
        runtime.script_world().ruleset(0x290c),
        Some(Value::Bool(true))
    );
    assert_eq!(runtime.script_world().ruleset(0x290b), None);
    runtime.subject_comp_mut().hero = SOLDIER;
    assert_eq!(
        runtime.script_world().ruleset(0x290c),
        Some(Value::Bool(true))
    );
    runtime.subject_comp_mut().hero = CASSIDY;
    runtime.env_mut().mode = PRACTICE_RANGE_MODE;
    assert_eq!(
        runtime.script_world().ruleset(0x290c),
        Some(Value::Bool(true))
    );
    assert_eq!(runtime.script_world().ruleset(0x290b), None);
    // Unconfigured mode must return None (no static fallback table).
    runtime.env_mut().mode = 0x0230_0000_0000_9999;
    assert_eq!(runtime.script_world().ruleset(0x290c), None);
}

#[test]
fn declared_compatibility_charge_uses_its_mode_root_and_room_activity() {
    use crate::{
        game_combat::AppliedDamage, game_hitscan::DamageTags,
        script_entity_state::EntityScriptState, script_init::HealthTargetFacts, vitals::Death,
    };

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-charge-compatibility-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let codecs = Arc::new(
        CodecTable::from_json(
            r#"{"classes":{"ABCDEF01":{"name":"STUStatescriptStateSubScript",
                "codec":"subscript","stec":true,"status":"VERIFIED","layout":[
                    {"op":"if","c":"H","then":[{"op":"w_u16","f":"child"}],"else":[]}
                ]}}}"#,
        )
        .unwrap(),
    );
    let hero = Hero {
        guid: 0x02e0_0000_0000_af12,
        name: "Fixture".into(),
        en_name: None,
        role: "Damage".into(),
        body: 0x0400_0000_0000_af12,
    };
    let (_, spawn) = fixture_body_factory();
    let start = |bundle: &Json, mode, room_activity| {
        let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(bundle).unwrap()).unwrap());
        let setup = OwnerBodySetup {
            room_activity: Some(room_activity),
            ..OwnerBodySetup::default()
        };
        PlayerBodyFactory::prepare(
            Arc::clone(&graphs),
            Arc::clone(&codecs),
            mode,
            &hero,
            Some(crate::game_pools::HealthPools {
                health: 200.0,
                armour: 0.0,
                shields: 0.0,
            }),
            false,
            (spawn, setup.clone()),
        )
        .unwrap()
        .start_runtime(spawn, setup)
        .unwrap()
    };
    let current = |runtime: &PlayerBodyRuntime, variable| {
        runtime
            .snapshot()
            .unwrap()
            .variables
            .get(&variable)
            .cloned()
    };
    let marker = |runtime: &PlayerBodyRuntime| current(runtime, 714);
    let admission = |runtime: &PlayerBodyRuntime| current(runtime, 713);
    let phase = |runtime: &mut PlayerBodyRuntime, activity: OwnerRoomActivity| {
        runtime.set_room_activity(activity);
        runtime
            .set_encounter_active(activity.encounter_active())
            .unwrap();
    };
    let damage = AppliedDamage {
        source: spawn.entity,
        amount: input["damage"].as_f64().unwrap(),
        named_pool_losses: Vec::new(),
        tags: DamageTags::EMPTY,
        target_facts: HealthTargetFacts {
            target: spawn.entity + 1,
            room_status: None,
            filter_flags: None,
            tags: Default::default(),
            script_state: EntityScriptState::Unavailable,
        },
    };
    let opened = contract["expected"]["open_marker"]
        .as_f64()
        .map(Value::Float);
    let closed = contract["expected"]["closed_marker"]
        .as_f64()
        .map(Value::Float);
    let inactive = OwnerRoomActivity::Encounter { active: false };
    let configured = 0x0230_0000_0000_af10;
    let mut runtime = start(&input["bundle"], configured, inactive);
    assert_eq!(admission(&runtime), Some(Value::Bool(false)));
    runtime.receive_applied_damage(damage.clone()).unwrap();
    assert_eq!(marker(&runtime), closed);

    phase(&mut runtime, OwnerRoomActivity::Regular);
    assert_eq!(admission(&runtime), Some(Value::Bool(true)));
    runtime.receive_applied_damage(damage.clone()).unwrap();
    assert_eq!(marker(&runtime), opened);

    phase(&mut runtime, inactive);
    assert_eq!(admission(&runtime), Some(Value::Bool(false)));
    let mut larger = damage.clone();
    larger.amount = 5.5;
    runtime.receive_applied_damage(larger.clone()).unwrap();
    assert_eq!(marker(&runtime), opened);

    phase(&mut runtime, OwnerRoomActivity::Encounter { active: true });
    runtime.receive_applied_damage(larger).unwrap();
    assert_eq!(marker(&runtime), Some(Value::Float(5.5)));
    assert!(runtime.snapshot().unwrap().diagnostics.is_empty());
    assert!(
        runtime
            .receive_damage(
                10_000.0,
                Death {
                    time: 0.0,
                    frame: spawn.frame,
                    killer: damage.target_facts.target,
                },
                &crate::script_init::HitTags::EMPTY
            )
            .killed
    );
    assert_eq!(admission(&runtime), Some(Value::Bool(false)));

    let mut other_mode = start(
        &input["bundle"],
        0x0230_0000_0000_af12,
        OwnerRoomActivity::Regular,
    );
    assert!(admission(&other_mode).is_none());
    other_mode.receive_applied_damage(damage.clone()).unwrap();
    assert_eq!(marker(&other_mode), closed);

    let mount = &input["nested_mount"];
    let mut nested = input["bundle"].clone();
    nested["graphs"]
        .as_array_mut()
        .unwrap()
        .push(mount["graph"].clone());
    let body = &mut nested["bodies"]["0x040000000000AF12"];
    body["graphs"][0]["graph"] = mount["graph"]["index"].clone();
    body["charge_compatibility"]["parent"] = mount["parent"].clone();
    let mut runtime = start(&nested, configured, OwnerRoomActivity::Regular);
    let child_binding = |runtime: &PlayerBodyRuntime| {
        runtime
            .snapshot()
            .unwrap()
            .instances
            .iter()
            .find_map(|(&id, instance)| (instance.parent == Some((1, 0))).then_some(id))
    };
    let original_child = child_binding(&runtime).unwrap();
    runtime.receive_applied_damage(damage.clone()).unwrap();
    assert_eq!(marker(&runtime), opened);
    runtime
        .component
        .debug_end_state(
            1,
            0,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
        )
        .unwrap();
    assert!(child_binding(&runtime).is_none());
    let mut after_remount = damage;
    after_remount.amount = 7.5;
    runtime
        .receive_applied_damage(after_remount.clone())
        .unwrap();
    assert_eq!(marker(&runtime), opened);

    runtime
        .component
        .begin_state(
            1,
            0,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
        )
        .unwrap();
    assert_ne!(child_binding(&runtime).unwrap(), original_child);
    runtime.receive_applied_damage(after_remount).unwrap();
    assert_eq!(marker(&runtime), Some(Value::Float(7.5)));
    assert!(runtime.snapshot().unwrap().diagnostics.is_empty());
}

#[test]
fn charge_admission_preserves_profile_scope_and_requires_a_live_instance_for_credit() {
    use crate::{
        game_combat::AppliedDamage,
        game_content::{JUNKENSTEIN_ENDLESS, JUNKENSTEIN_REVENGE},
        game_hitscan::DamageTags,
        script_entity_state::EntityScriptState,
        vitals::Death,
    };

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-owner-room-activity-v1.json"
    ))
    .unwrap();
    let projected = |key: &str| {
        Value::Bool(
            contract["expected"]["legacy_charge_admission"][key]
                .as_bool()
                .unwrap(),
        )
    };
    let (_, spawn) = fixture_body_factory();
    let damage = AppliedDamage {
        source: spawn.entity,
        amount: 1.0,
        named_pool_losses: Vec::new(),
        tags: DamageTags::EMPTY,
        target_facts: crate::script_init::HealthTargetFacts {
            target: spawn.entity + 1,
            room_status: None,
            filter_flags: None,
            tags: Default::default(),
            script_state: EntityScriptState::Unavailable,
        },
    };
    let admission =
        |runtime: &PlayerBodyRuntime| runtime.snapshot().unwrap().variables.get(&2426).cloned();

    // A body without a mounted 0x004B/0x0B8B common charge root does not bind charge.
    let (plain_factory, _) = fixture_body_factory();
    let mut plain = plain_factory.start(spawn).unwrap();
    assert_eq!(admission(&plain), None);
    plain.receive_applied_damage(damage.clone()).unwrap();

    // A body mounting the retail common charge root (0x004B) binds data-driven charge
    // for every hero and mode (encounter-gated in Junkenstein, regular-admitted elsewhere).
    let make_common_factory = |mode: u64, hero_guid: u64| {
        let body = 0x0400_0000_0000_0002;
        let hero = Hero {
            guid: hero_guid,
            name: "CommonChargeFixture".into(),
            en_name: None,
            role: "Damage".into(),
            body,
        };
        let empty_graph = |index: u32| {
            serde_json::json!({
                "index": index, "items": 0, "nodes": [], "states": [], "entries": [], "remote": [],
                "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
                "header": {"m_nodesBitCount":4, "m_statesBitCount":4,
                    "m_remoteSyncNodesBitCount":4, "m_syncVarsBitCount":4}
            })
        };
        let charge_graph = serde_json::json!({
            "index": 0x004b, "items": 2, "states": [], "entries": [0, 1], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {"m_nodesBitCount":4, "m_statesBitCount":4,
                "m_remoteSyncNodesBitCount":4, "m_syncVarsBitCount":4},
            "nodes": [
                {"pos": 0, "uid": 0, "rid": 0, "remote": -1, "state": null, "client_only": false, "server_only": false,
                 "class": "STUStatescriptEntryGameMessage",
                 "fields": {"m_gameMessage": {"m_gameMessage": "0x0240000000000012"}}},
                {"pos": 1, "uid": 1, "rid": 1, "remote": -1, "state": null, "client_only": false, "server_only": false,
                 "class": "STUStatescriptEntryGameMessage",
                 "fields": {"m_gameMessage": {"m_gameMessage": "0x0240000000000044"}}}
            ]
        });
        let bundle = serde_json::json!({
            "version": 1, "missing": [],
            "mode_scripts": {
                format!("0x{mode:016X}"): {
                    "pve": matches!(mode, crate::game_content::JUNKENSTEIN_REVENGE | crate::game_content::JUNKENSTEIN_ENDLESS),
                    "scripted_loading": false,
                    "teams": { "0": { "body": "0x0580000000000CA5" } }
                }
            },
            "graphs": [empty_graph(42), charge_graph, empty_graph(0x0ca5)],
            "bodies": {
                format!("0x{body:016X}"): {
                    "hero": format!("0x{hero_guid:016X}"),
                    "name": "CommonChargeFixture",
                    "graphs": [{"graph": 0x004b, "m_75408640": 0}],
                    "manager": 42,
                    "weapons": [null, 42]
                }
            }
        });
        let graphs =
            Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
        let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
        PlayerBodyFactory::prepare(
            graphs,
            codecs,
            mode,
            &hero,
            Some(crate::game_pools::HealthPools {
                health: 200.0,
                armour: 0.0,
                shields: 0.0,
            }),
            false,
            (spawn, OwnerBodySetup::default()),
        )
        .unwrap()
    };

    for (mode, hero, require_encounter) in [
        (JUNKENSTEIN_REVENGE, CASSIDY, true),
        (JUNKENSTEIN_ENDLESS, CASSIDY, true),
        (JUNKENSTEIN_REVENGE, SOLDIER, true),
        (PRACTICE_RANGE_MODE, CASSIDY, false),
        (PRACTICE_RANGE_MODE, SOLDIER, false),
    ] {
        let factory = make_common_factory(mode, hero);
        let mut runtime = factory.start(spawn).unwrap();
        assert_eq!(runtime.env().room_activity, None);
        assert_eq!(admission(&runtime), Some(projected("bootstrap")));
        runtime.receive_applied_damage(damage.clone()).unwrap();

        let mut inactive = factory
            .start_with_setup(
                spawn,
                OwnerBodySetup {
                    room_activity: Some(OwnerRoomActivity::Encounter { active: false }),
                    ..OwnerBodySetup::default()
                },
            )
            .unwrap();
        let expected_inactive = if require_encounter {
            projected("bootstrap")
        } else {
            projected("inactive_room")
        };
        assert_eq!(admission(&inactive), Some(expected_inactive));
        inactive.receive_applied_damage(damage.clone()).unwrap();

        runtime.set_encounter_active(true).unwrap();
        assert_eq!(
            runtime.env().room_activity,
            Some(OwnerRoomActivity::Encounter { active: true })
        );
        runtime.set_room_activity(OwnerRoomActivity::Encounter { active: false });
        assert_eq!(admission(&runtime), Some(projected("bootstrap")));
        runtime.receive_applied_damage(damage.clone()).unwrap();
        runtime.set_encounter_active(false).unwrap();
        assert_eq!(admission(&runtime), Some(projected("inactive_room")));

        runtime.set_room_activity(OwnerRoomActivity::Regular);
        runtime.set_encounter_active(false).unwrap();
        assert_eq!(
            runtime.env().room_activity,
            Some(OwnerRoomActivity::Regular)
        );
        assert_eq!(admission(&runtime), Some(Value::Bool(!require_encounter)));
        runtime.receive_applied_damage(damage.clone()).unwrap();

        runtime.set_encounter_active(true).unwrap();
        let outcome = runtime.receive_damage(
            contract["input"]["lethal_damage"].as_f64().unwrap(),
            Death {
                time: 0.0,
                frame: spawn.frame,
                killer: damage.target_facts.target,
            },
            &crate::script_init::HitTags::EMPTY,
        );
        assert!(outcome.killed);
        assert_eq!(admission(&runtime), Some(projected("after_death")));
        let expected_activity = if require_encounter {
            Some(OwnerRoomActivity::Encounter { active: true })
        } else {
            Some(OwnerRoomActivity::Regular)
        };
        assert_eq!(runtime.env().room_activity, expected_activity);
        runtime.receive_applied_damage(damage.clone()).unwrap();
    }
}

#[test]
fn declared_charge_root_uses_settled_health_events_without_legacy_credit() {
    use crate::{
        game_combat::AppliedDamage,
        game_content::JUNKENSTEIN_REVENGE,
        game_hitscan::DamageTags,
        script_entity_state::EntityScriptState,
        script_init::{HealthTargetFacts, HostEvent, HostHealthContext},
    };
    use serde_json::json;

    const BODY: &str = "0x040000000000B013";
    const METER: u32 = 612;
    const DELTA_SLOT: u32 = 607;
    const HIT_TAG_SLOT: u32 = 608;
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-authored-charge-route-v1.json"
    ))
    .unwrap();
    let mut bundle = contract["input"]["bundle"].clone();
    let hits: Vec<u64> = serde_json::from_value(contract["input"]["hit_tags"].clone()).unwrap();
    let mut hit_tags = DamageTags::EMPTY;
    for &tag in &hits {
        assert!(hit_tags.push(tag));
    }
    let probe = &mut bundle["graphs"][0];
    probe["nodes"][0]["fields"]["m_params"] = json!([
        {
            "m_B5051BCE": "0x0000000000000003",
            "m_out_Var": {"$":"STUConfigVarDynamic","m_identifier":DELTA_SLOT,"m_60DB8F99":false}
        },
        {
            "m_B5051BCE": "0x0000000000000005",
            "m_out_Var": {"$":"STUConfigVarDynamic","m_identifier":HIT_TAG_SLOT,"m_60DB8F99":false}
        }
    ]);
    bundle["graphs"].as_array_mut().unwrap().push(json!({
        "index": 0x0ca5, "items": 0, "nodes": [], "states": [], "entries": [], "remote": [],
        "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
        "header": {
            "m_nodesBitCount":4, "m_statesBitCount":4, "m_remoteSyncNodesBitCount":4, "m_syncVarsBitCount":4
        }
    }));
    bundle["mode_scripts"] = json!({
        format!("0x{JUNKENSTEIN_REVENGE:016X}"): {
            "pve": true,
            "scripted_loading": false,
            "teams": { "0": { "body": "0x0580000000000CA5" } }
        }
    });
    bundle["bodies"][BODY]["hero"] = json!(format!("0x{CASSIDY:016X}"));
    let hero = Hero {
        guid: CASSIDY,
        name: "Configured charge fixture".into(),
        en_name: None,
        role: "Damage".into(),
        body: parse_guid(BODY).unwrap(),
    };
    let (_, spawn) = fixture_body_factory();
    let setup = OwnerBodySetup {
        room_activity: Some(OwnerRoomActivity::Encounter { active: true }),
        ..OwnerBodySetup::default()
    };
    let build = |bundle: &Json| {
        let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(bundle).unwrap()).unwrap());
        let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
        PlayerBodyFactory::prepare(
            graphs,
            codecs,
            JUNKENSTEIN_REVENGE,
            &hero,
            Some(crate::game_pools::HealthPools {
                health: 200.0,
                armour: 0.0,
                shields: 0.0,
            }),
            false,
            (spawn, setup.clone()),
        )
        .unwrap()
        .start_runtime(spawn, setup.clone())
        .unwrap()
    };
    let mut authored = build(&bundle);

    let mut conflicting = bundle.clone();
    conflicting["graphs"].as_array_mut().unwrap().pop();
    conflicting["graphs"][0]["index"] = json!(0x0ca5);
    conflicting["bodies"][BODY]["server_graphs"][0]["graph"] = json!(0x0ca5);
    conflicting["bodies"][BODY]["authored_charge_graph"] = json!("0x0580000000000CA5");
    let graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&conflicting).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    assert!(matches!(
        PlayerBodyFactory::prepare(
            graphs,
            codecs,
            JUNKENSTEIN_REVENGE,
            &hero,
            Some(crate::game_pools::HealthPools {
                health: 200.0,
                armour: 0.0,
                shields: 0.0,
            }),
            false,
            (spawn, setup.clone()),
        ),
        Err(OwnerBodyPreparationError::AuthoredChargeRoot(0x0ca5))
    ));

    bundle["graphs"].as_array_mut().unwrap().push(json!({
        "index": 0x004b, "items": 2, "states": [], "entries": [0, 1], "remote": [],
        "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
        "header": {
            "m_nodesBitCount":4, "m_statesBitCount":4, "m_remoteSyncNodesBitCount":4, "m_syncVarsBitCount":4
        },
        "nodes": [
            {"pos": 0, "uid": 0, "rid": 0, "remote": -1, "state": null, "client_only": false, "server_only": false,
             "class": "STUStatescriptEntryGameMessage",
             "fields": {"m_gameMessage": {"m_gameMessage": "0x0240000000000012"}}},
            {"pos": 1, "uid": 1, "rid": 1, "remote": -1, "state": null, "client_only": false, "server_only": false,
             "class": "STUStatescriptEntryGameMessage",
             "fields": {"m_gameMessage": {"m_gameMessage": "0x0240000000000044"}}}
        ]
    }));
    bundle["bodies"][BODY]["graphs"]
        .as_array_mut()
        .unwrap()
        .push(json!({"graph": 0x004b, "m_75408640": 0}));
    bundle["bodies"][BODY]
        .as_object_mut()
        .unwrap()
        .remove("authored_charge_graph");
    let mut compatibility = build(&bundle);
    let damage = AppliedDamage {
        source: spawn.entity,
        amount: 3.0,
        named_pool_losses: Vec::new(),
        tags: DamageTags::EMPTY,
        target_facts: crate::script_init::HealthTargetFacts {
            target: spawn.entity + 1,
            room_status: None,
            filter_flags: None,
            tags: Default::default(),
            script_state: EntityScriptState::Unavailable,
        },
    };
    assert!(!authored.snapshot().unwrap().variables.contains_key(&2426));
    assert_eq!(
        compatibility.snapshot().unwrap().variables[&2426],
        Value::Bool(true)
    );
    authored.receive_applied_damage(damage.clone()).unwrap();
    compatibility.receive_applied_damage(damage).unwrap();
    assert_eq!(
        authored
            .receive_host_event(
                HostEvent::HealthApplied {
                    source: Some(spawn.entity),
                    target: spawn.entity + 1,
                    delta: -3.0,
                    killed: false,
                    hit_tags: Some(hit_tags),
                },
                HostHealthContext {
                    named_pool_losses: None,
                    critical_hit: None,
                    damage_frame: None,
                    source_body: None,
                    target_body: None,
                    target_facts: Some(Arc::new(HealthTargetFacts {
                        target: spawn.entity + 1,
                        room_status: None,
                        filter_flags: None,
                        tags: Default::default(),
                        script_state: EntityScriptState::Unavailable,
                    })),
                },
            )
            .unwrap(),
        1
    );
    authored
        .component
        .advance_frame(
            spawn.frame + 1,
            &mut crate::room_script_world::RoomScriptWorld::new(
                &mut authored.ecs,
                authored.subject,
            ),
        )
        .unwrap();
    let snapshot = authored.snapshot().unwrap();
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    let meter = snapshot
        .instances
        .values()
        .find(|instance| instance.graph == METER)
        .unwrap();
    assert!(meter.is_server_only());
    assert_eq!(meter.variables[&DELTA_SLOT], Value::Float(-3.0));
    assert_eq!(
        meter.variables[&HIT_TAG_SLOT],
        Value::Array(hits.into_iter().map(Value::Asset).collect())
    );
    let encoder = authored.encoder();
    for view in [View::Owner, View::Observer] {
        let projected = encoder.project(snapshot, view).unwrap();
        assert_eq!(projected.instance_count(), 1);
        encoder.full(&projected).unwrap();
    }
}

#[test]
fn player_bound_body_angles_follow_the_live_pose_in_each_mode() {
    use crate::script_expr::{AngleQuery, BodyAngle};
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-bound-body-angle-v1.json"
    ))
    .unwrap();
    let poses = contract["input"]["poses"].as_array().unwrap();
    let expected = contract["expected"].as_array().unwrap();
    assert_eq!(poses.len(), expected.len());
    let (factory, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    let world = runtime.script_world();
    for mode in [
        crate::game_content::JUNKENSTEIN_REVENGE,
        PRACTICE_RANGE_MODE,
        TUTORIAL_MODE,
    ] {
        world
            .world
            .resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
            .mode = mode;
        assert_eq!(world.body_angle(0, BodyAngle::Yaw), AngleQuery::Unbound);
        for (pose, angles) in poses.iter().zip(expected) {
            {
                let mut p = world
                    .world
                    .get_mut::<crate::room_script_world::components::ScriptPoseComponent>(
                        world.subject,
                    )
                    .unwrap();
                p.movement.yaw = i32::try_from(pose["yaw"].as_i64().unwrap()).unwrap();
                p.movement.pitch = i32::try_from(pose["pitch"].as_i64().unwrap()).unwrap();
            }
            for (axis, key) in [(BodyAngle::Yaw, "yaw"), (BodyAngle::Pitch, "pitch")] {
                assert_eq!(
                    world.body_angle(spawn.entity, axis),
                    angles[key]
                        .as_f64()
                        .map_or(AngleQuery::Unavailable, AngleQuery::Present)
                );
                assert_eq!(
                    world.body_angle(spawn.controller, axis),
                    AngleQuery::Unavailable
                );
                assert_eq!(
                    world.body_angle(spawn.entity + 1, axis),
                    AngleQuery::Unavailable
                );
            }
        }
    }
}

#[test]
fn roll_velocity_bridge_preserves_sampled_delta_and_rejects_foreign_owners() {
    use crate::mover::VelocityChange;
    let (factory, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    runtime.subject_comp_mut().hero = CASSIDY;
    runtime.pose_mut().movement.velocity = [3.0, 2.0, 4.0];
    let site = Site {
        entity: spawn.entity,
        instance: 6,
        graph: 0x01f0,
        node: Some(8),
    };
    assert!(
        runtime
            .script_world()
            .edit_velocity(site, 10, Value::Vector([0.0, 2.0, 15.0]), false)
    );
    assert_eq!(
        runtime.take_velocity_changes(),
        vec![(11, VelocityChange::Delta([-3.0, 0.0, 11.0]), false)]
    );
    assert!(runtime.take_velocity_changes().is_empty());
    assert!(!runtime.script_world().edit_velocity(
        Site {
            entity: spawn.entity + 1,
            ..site
        },
        10,
        Value::Vector([0.0; 3]),
        false
    ));
    assert!(!runtime.script_world().edit_velocity(
        site,
        10,
        Value::Vector([f64::INFINITY; 3]),
        false
    ));
    assert!(
        !runtime
            .script_world()
            .edit_velocity(site, 10, Value::Float(-1.0), true)
    );
    let cap = Site {
        node: Some(17),
        ..site
    };
    assert!(
        runtime
            .script_world()
            .edit_velocity(cap, 11, Value::Float(5.5), true)
    );
    assert_eq!(
        runtime.take_velocity_changes(),
        vec![(12, VelocityChange::HorizontalCap(5.5), false)]
    );
}

#[test]
fn shared_horizontal_cap_queues_on_a_live_player_without_a_roll_profile() {
    use crate::mover::VelocityChange;

    let spawn = fixture_body_factory().1;
    let mut body = fixture_hitscan_factory(20.0).start(spawn).unwrap();
    let site = Site {
        entity: spawn.entity,
        instance: 2,
        graph: 61061,
        node: Some(8),
    };
    let foreign_site = Site {
        entity: spawn.entity + 1,
        ..site
    };
    assert!(
        !body
            .script_world()
            .cap_horizontal_velocity(foreign_site, 12, 4.0)
    );
    assert!(
        !body
            .script_world()
            .cap_horizontal_velocity(site, 12, f64::INFINITY)
    );
    assert!(!body.script_world().cap_horizontal_velocity(site, 12, -1.0));
    assert!(body.script_world().cap_horizontal_velocity(site, 12, 4.0));
    assert_eq!(
        body.take_velocity_changes(),
        [(13, VelocityChange::HorizontalCap(4.0), false)]
    );
    assert!(body.take_velocity_changes().is_empty());
    body.vitals_comp_mut().vitals.damage(
        10_000.0,
        crate::vitals::Death {
            time: 1.0,
            frame: 13,
            killer: foreign_site.entity,
        },
    );
    assert!(!body.script_world().cap_horizontal_velocity(site, 13, 4.0));
}

#[test]
fn authored_impulse_queues_only_for_its_live_body() {
    use crate::mover::VelocityChange;

    let spawn = fixture_body_factory().1;
    let mut body = fixture_hitscan_factory(20.0).start(spawn).unwrap();
    let site = Site {
        entity: spawn.entity,
        instance: 2,
        graph: 61061,
        node: Some(9),
    };
    let foreign = Site {
        entity: spawn.entity + 1,
        ..site
    };
    let delta = [2.0, 7.0, -0.5];
    assert!(
        !body
            .script_world()
            .apply_velocity_impulse(foreign, 12, 1.0, delta)
    );
    assert!(
        !body
            .script_world()
            .apply_velocity_impulse(site, 12, f64::MAX, delta)
    );
    assert!(
        body.script_world()
            .apply_velocity_impulse(site, 12, 1.0, delta)
    );
    assert_eq!(
        body.take_velocity_changes(),
        [(
            13,
            VelocityChange::VerticalImpulse {
                vertical: 1.0,
                delta,
            },
            false,
        )]
    );
    assert!(body.take_velocity_changes().is_empty());
}
