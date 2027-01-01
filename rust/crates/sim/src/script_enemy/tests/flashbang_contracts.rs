use super::*;

#[test]
fn shared_flashbang_velocity_action_contract() {
    use crate::mover::VelocityChange;

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/flashbang-horizontal-cap-v1.json"
    ))
    .unwrap();
    let source_frame = u32::try_from(fixture["source_frame"].as_u64().unwrap()).unwrap();
    let active_frame = u32::try_from(fixture["active_frame"].as_u64().unwrap()).unwrap();
    let original = (0x224e, 31);
    let relocated = (0xf402, 12);
    for ((index, position), low, high, selector, encounter, accepted) in [
        (original, 0.0, 3.0, 1, true, true),
        (relocated, 0.0, 1.5, 1, true, true),
        (relocated, 1.0, 3.0, 1, true, false),
        (relocated, 0.0, -1.0, 1, true, false),
        (relocated, 0.0, 3.0, 0, true, true),
        // The velocity admission is mode-independent: a non-Junkenstein scene
        // enemy (Practice Range training bot) accepts the authored cap too, so
        // played knockback status graphs cannot abort with UnsupportedAction.
        (relocated, 0.0, 3.0, 1, false, true),
    ] {
        let mut graph = fixture["graph"].clone();
        graph["index"] = Json::from(index);
        graph["nodes"][0]["fields"]["m_outPlug"]["links"][0][0] = Json::from(position);
        graph["nodes"][1]["pos"] = Json::from(position);
        let row = &mut graph["nodes"][1]["fields"]["m_BC5E91CF"][0];
        row["m_8AD739CE"]["m_value"] = serde_json::json!(low);
        row["m_8213EB22"]["m_value"] = serde_json::json!(high);
        row["m_A9561CA0"] = serde_json::json!(selector);
        let (graphs, _, definition, _) = fixture_with_graphs(false, &[graph]);
        let binding = EnemyBinding {
            body: 0xc000_1000,
            controller: 0xc000_1001,
            hero: definition.hero,
            pair: graphs.enemy_pair(definition.hero).unwrap(),
            mode: if encounter {
                crate::game_content::JUNKENSTEIN_REVENGE
            } else {
                TUTORIAL_MODE
            },
            mode_variables: Arc::default(),
            team: 1,
            skin: None,
            pose: Movement::default(),
            gate: None,
            spatial_frame: None,
            roster: None,
            retired_entities: Arc::default(),
            frame: source_frame,
            now_secs: 1.6,
            spawn_anchors: None,
            game_params: None,
            mode_voice_set: None,
        };
        let (mut ecs, subject) = build_npc_ecs_world(
            Arc::clone(&graphs),
            &binding,
            definition.pools.vitals(),
            TargetTagEffects::default(),
            AiControlRecords::default(),
            Default::default(),
            VecDeque::new(),
            false,
            Variables::new(),
            Variables::new(),
        );
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
        let site = Site {
            entity: binding.body,
            instance: 1,
            graph: index,
            node: Some(position),
        };
        assert_eq!(world.player_stats_available(site), Some(false));
        for entity in [binding.controller, 999] {
            assert_eq!(world.player_stats_available(Site { entity, ..site }), None);
        }
        let component = Component::start(
            Arc::clone(&graphs),
            binding.body,
            Variables::new(),
            vec![script_init::Root::new(1, index)],
            source_frame,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(
            snapshot.variables.get(&900),
            accepted.then_some(&Value::Bool(true))
        );
        assert_eq!(
            world
                .world
                .get::<crate::room_script_world::components::ScriptNpcPairComponent>(world.subject)
                .unwrap()
                .control_records
                .velocity_changes,
            if accepted {
                vec![(
                    active_frame,
                    if selector == 0 {
                        VelocityChange::ClampAxisSpeed {
                            axis: crate::script_init::VelocityAxis::All,
                            min: low,
                            max: high,
                        }
                    } else {
                        VelocityChange::HorizontalCap(high)
                    },
                )]
            } else {
                vec![]
            }
        );
        if accepted && (index, position) == relocated {
            for entity in [binding.controller, 999] {
                assert!(!world.cap_horizontal_velocity(
                    Site { entity, ..site },
                    source_frame,
                    high
                ));
            }
            for invalid in [-1.0, f64::INFINITY, f64::NAN, f64::MAX] {
                assert!(!world.cap_horizontal_velocity(site, source_frame, invalid));
            }
            // The scalar edit shape reaches the NPC pair host as a cap, and the
            // vertical impulse shape as the reset+impulse movement edit. Drop
            // the graph's own recording first so only these two remain.
            world
                .world
                .get_mut::<crate::room_script_world::components::ScriptNpcPairComponent>(
                    world.subject,
                )
                .unwrap()
                .control_records
                .velocity_changes
                .clear();
            assert!(world.edit_velocity(site, source_frame, Value::Float(high), true));
            assert!(world.apply_velocity_impulse(site, source_frame, 12.0, [1.0, 2.0, 3.0]));
            assert_eq!(
                world
                    .world
                    .get::<crate::room_script_world::components::ScriptNpcPairComponent>(
                        world.subject,
                    )
                    .unwrap()
                    .control_records
                    .velocity_changes,
                vec![
                    (active_frame, VelocityChange::HorizontalCap(high)),
                    (
                        active_frame,
                        VelocityChange::VerticalImpulse {
                            vertical: 12.0,
                            delta: [1.0, 2.0, 3.0],
                        }
                    ),
                ]
            );
            world
                .world
                .get_mut::<crate::room_script_world::components::ScriptNpcPairComponent>(
                    world.subject,
                )
                .unwrap()
                .control_records
                .velocity_changes
                .clear();
            world
                .world
                .get_mut::<crate::room_script_world::components::ScriptNpcPairComponent>(
                    world.subject,
                )
                .unwrap()
                .control_records
                .velocity_changes
                .resize(
                    MAX_INIT_WORK,
                    (active_frame, VelocityChange::HorizontalCap(high)),
                );
            assert!(!world.cap_horizontal_velocity(site, source_frame, high));
            assert!(!world.edit_velocity(site, source_frame, Value::Float(high), true));
            assert!(!world.apply_velocity_impulse(site, source_frame, 12.0, [1.0, 2.0, 3.0]));
            assert_eq!(
                world
                    .world
                    .get::<crate::room_script_world::components::ScriptNpcPairComponent>(
                        world.subject
                    )
                    .unwrap()
                    .control_records
                    .velocity_changes
                    .len(),
                MAX_INIT_WORK
            );
            world
                .world
                .get_mut::<crate::room_script_world::components::ScriptNpcPairComponent>(
                    world.subject,
                )
                .unwrap()
                .control_records
                .velocity_changes
                .clear();
            assert!(
                world
                    .world
                    .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(
                        world.subject,
                    )
                    .unwrap()
                    .vitals
                    .damage(
                        f64::MAX,
                        crate::vitals::Death {
                            time: binding.now_secs,
                            frame: source_frame,
                            killer: 999,
                        },
                    )
                    .killed
            );
            assert!(!world.cap_horizontal_velocity(site, source_frame, high));
            assert!(!world.edit_velocity(site, source_frame, Value::Float(high), true));
            assert!(!world.apply_velocity_impulse(site, source_frame, 12.0, [1.0, 2.0, 3.0]));
            assert!(
                world
                    .world
                    .get::<crate::room_script_world::components::ScriptNpcPairComponent>(
                        world.subject
                    )
                    .unwrap()
                    .control_records
                    .velocity_changes
                    .is_empty()
            );
        }
    }
}

#[test]
fn scene_enemy_status_velocity_actions_admit_in_every_mode() {
    use crate::mover::VelocityChange;
    use crate::room_script_world::components::ScriptNpcPairComponent;
    use crate::script_init::VelocityAxis;

    // Issue #217 follow-up: a played knockback status graph (Doomfist Uppercut
    // 0x0E7D) routes its STU_FF3471E9 velocity node through the generic
    // velocity-op arm. The NPC pair host must admit those operations for every
    // live scene enemy, not only in Junkenstein mode, or the strict scene-enemy
    // VM aborts the whole status attach with UnsupportedAction.
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/npc-status-velocity-admission-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["case_id"], "npc.status-velocity-admission.v1");
    let expected = &fixture["expected"];
    let source_frame = u32::try_from(fixture["source_frame"].as_u64().unwrap()).unwrap();
    let active_frame = u32::try_from(expected["active_frame"].as_u64().unwrap()).unwrap();
    let vertical = expected["vertical_reset"].as_f64().unwrap();
    let delta: [f64; 3] = serde_json::from_value(expected["impulse"].clone()).unwrap();
    let index = u32::try_from(fixture["graph"]["index"].as_u64().unwrap()).unwrap();
    let (graphs, _, definition, _) = fixture_with_graphs(false, &[fixture["graph"].clone()]);
    for mode in [
        crate::game_content::JUNKENSTEIN_REVENGE,
        crate::game_content::TUTORIAL_MODE,
    ] {
        let binding = EnemyBinding {
            body: 0xc000_1011,
            controller: 0xc000_1012,
            hero: definition.hero,
            pair: graphs.enemy_pair(definition.hero).unwrap(),
            mode,
            mode_variables: Arc::default(),
            team: 1,
            skin: None,
            pose: Movement::default(),
            gate: None,
            spatial_frame: None,
            roster: None,
            retired_entities: Arc::default(),
            frame: source_frame,
            now_secs: 1.6,
            spawn_anchors: None,
            game_params: None,
            mode_voice_set: None,
        };
        let (mut ecs, subject) = build_npc_ecs_world(
            Arc::clone(&graphs),
            &binding,
            definition.pools.vitals(),
            TargetTagEffects::default(),
            AiControlRecords::default(),
            Default::default(),
            VecDeque::new(),
            false,
            Variables::new(),
            Variables::new(),
        );
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
        let component = Component::start(
            Arc::clone(&graphs),
            binding.body,
            Variables::new(),
            vec![script_init::Root::new(1, index)],
            source_frame,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "mode {mode:08X}: {:?}",
            snapshot.diagnostics
        );
        assert_eq!(
            snapshot.variables.get(&900),
            Some(&Value::Bool(true)),
            "mode {mode:08X}: the velocity node's continuation must run"
        );
        assert_eq!(
            world
                .world
                .get::<ScriptNpcPairComponent>(world.subject)
                .unwrap()
                .control_records
                .velocity_changes,
            vec![
                (
                    active_frame,
                    VelocityChange::SetAxisSpeed {
                        axis: VelocityAxis::Vertical,
                        value: vertical,
                    }
                ),
                (active_frame, VelocityChange::Impulse(delta)),
            ],
            "mode {mode:08X}"
        );
    }
}

#[test]
fn shared_flashbang_targeted_message_contract() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/flashbang-targeted-message-v1.json"
    ))
    .unwrap();
    let (graphs, _, definition, _) = fixture_with_graphs(
        false,
        &[
            contract["sender_graph"].clone(),
            contract["receiver_graph"].clone(),
        ],
    );
    let source = contract["source"].as_u64().unwrap() as u32;
    let target = contract["target"].as_u64().unwrap() as u32;
    let other = contract["other"].as_u64().unwrap() as u32;
    let amount = Value::Float(contract["parameter"].as_f64().unwrap());
    let binding = EnemyBinding {
        body: source,
        controller: source + 1,
        hero: definition.hero,
        pair: graphs.enemy_pair(definition.hero).unwrap(),
        mode: crate::game_content::JUNKENSTEIN_REVENGE,
        mode_variables: Arc::default(),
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
        mode_voice_set: None,
    };
    let vitals = definition.pools.vitals();
    let control = AiControlRecords {
        defenders: Arc::from([target, other]),
        ..Default::default()
    };
    let (mut ecs, subject) = build_npc_ecs_world(
        Arc::clone(&graphs),
        &binding,
        vitals,
        TargetTagEffects::default(),
        control,
        Default::default(),
        VecDeque::new(),
        false,
        Variables::new(),
        Variables::new(),
    );
    let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
    let mut root = script_init::Root::new(1, 0x224e);
    root.variables
        .extend([(28714, Value::Entity(target)), (1903, amount.clone())]);
    let sender = Component::start(
        Arc::clone(&graphs),
        source,
        Variables::new(),
        vec![root],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert!(sender.snapshot().unwrap().initialization_complete());
    let site = Site {
        entity: source,
        instance: 1,
        graph: 0x224e,
        node: Some(22),
    };
    let params = Variables::from([(0x2b, amount.clone())]);
    for (invalid_site, invalid_target, invalid_params) in [
        (
            Site {
                entity: source + 1,
                ..site
            },
            target,
            params.clone(),
        ),
        (site, other + 2, params.clone()),
        (site, target, Variables::new()),
    ] {
        assert!(!world.send_message(
            invalid_site,
            invalid_target,
            crate::pve_encounter::messages::FLASHBANG_HIT,
            &invalid_params
        ));
    }
    world
        .world
        .get_mut::<crate::room_script_world::components::ScriptNpcPairComponent>(world.subject)
        .unwrap()
        .control_records
        .defender_messages
        .resize(
            MAX_INIT_WORK,
            DefenderMessage::flashbang(site, target, &params).unwrap(),
        );
    assert!(!world.send_message(
        site,
        target,
        crate::pve_encounter::messages::FLASHBANG_HIT,
        &params
    ));
    world
        .world
        .get_mut::<crate::room_script_world::components::ScriptNpcPairComponent>(world.subject)
        .unwrap()
        .control_records
        .defender_messages
        .truncate(1);
    let request = world
        .world
        .get_mut::<crate::room_script_world::components::ScriptNpcPairComponent>(world.subject)
        .unwrap()
        .control_records
        .defender_messages
        .pop()
        .unwrap();
    assert_eq!(request.source, source);
    assert_eq!(request.target, Some(target));
    assert_eq!(request.parameters, params);
    assert!(
        world
            .world
            .get::<crate::room_script_world::components::ScriptNpcPairComponent>(world.subject)
            .unwrap()
            .messages
            .is_empty()
    );
    for body in [target, other] {
        let mut receiver = Component::start(
            Arc::clone(&graphs),
            body,
            Variables::new(),
            vec![script_init::Root::listener(1, 0x01d8, None)],
            0,
            &mut script_init::EmptyWorld,
            MAX_INIT_WORK,
        )
        .unwrap();
        if request.accepts_body(body) {
            assert_eq!(
                receiver
                    .queue_entity_message_from(
                        request.source,
                        request.message,
                        request.parameters.clone()
                    )
                    .unwrap(),
                1
            );
            receiver.run_now(&mut script_init::EmptyWorld).unwrap();
        }
        let snapshot = receiver.snapshot().unwrap();
        assert!(snapshot.initialization_complete());
        assert_eq!(
            snapshot.instances[&1].variables.get(&215),
            (body == target).then_some(&amount)
        );
        assert_eq!(
            snapshot.instances[&1].variables.get(&40),
            (body == target).then_some(&Value::Entity(source))
        );
    }
    let broadcast = DefenderMessage::authored(
        Site {
            graph: 0x0ce0,
            node: Some(2),
            ..site
        },
        BOSS_INTRO_ENDED,
    )
    .unwrap();
    assert!(broadcast.accepts_body(target) && broadcast.accepts_body(other));
}

#[test]
fn shared_self_damage_clock_contract() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/enemy-self-damage-clock-v1.json"
    ))
    .unwrap();
    let (graphs, _, definition, _) = fixture(false);
    for case in contract["cases"].as_array().unwrap() {
        let frame = case["room_frame"].as_u64().unwrap() as u32;
        let time = case["now_secs"].as_f64().unwrap();
        let binding = EnemyBinding {
            mode_voice_set: None,
            body: 0xc000_1000,
            controller: 0xc000_1001,
            hero: definition.hero,
            pair: graphs.enemy_pair(definition.hero).unwrap(),
            mode: crate::game_content::JUNKENSTEIN_REVENGE,
            mode_variables: Arc::default(),
            team: 1,
            skin: None,
            pose: Movement {
                frame: case["wire_frame"].as_u64().map(|value| value as u32),
                ..Movement::default()
            },
            gate: None,
            spatial_frame: None,
            roster: None,
            retired_entities: Arc::default(),
            frame,
            now_secs: time,
            spawn_anchors: None,
            game_params: None,
        };
        let vitals = Vitals::new(contract["health"].as_f64().unwrap(), 0.0, 0.0);
        let (mut ecs, subject) = build_npc_ecs_world(
            Arc::clone(&graphs),
            &binding,
            vitals,
            TargetTagEffects::default(),
            AiControlRecords::default(),
            IndexMap::new(),
            VecDeque::new(),
            false,
            Variables::new(),
            Variables::new(),
        );
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
        let site = Site {
            entity: binding.body,
            instance: 1,
            graph: 0x0c89,
            node: Some(46),
        };
        assert!(!world.self_damage(
            Site {
                entity: binding.controller,
                ..site
            },
            10_000.0
        ));
        fn get_vitals<'a>(world: &'a crate::room_script_world::RoomScriptWorld<'_>) -> &'a Vitals {
            &world
                .world
                .get::<crate::room_script_world::components::ScriptVitalsComponent>(world.subject)
                .unwrap()
                .vitals
        }
        assert!(get_vitals(&world).death().is_none());
        assert!(world.self_damage(site, contract["damage"].as_f64().unwrap()));
        assert_eq!(get_vitals(&world).total(), 0.0);
        assert_eq!(
            get_vitals(&world).death(),
            Some(crate::vitals::Death {
                time,
                frame,
                killer: binding.body,
            })
        );
        for (key, expected) in [
            ("corpse_before_due_frames", false),
            ("corpse_due_frames", true),
        ] {
            assert_eq!(
                crate::pve_encounter::host::common_corpse_due(
                    0x02e0_0000_0000_0175,
                    get_vitals(&world).death().map(|death| death.frame),
                    frame + contract[key].as_u64().unwrap() as u32,
                ),
                expected,
                "{case}"
            );
        }
    }
}

#[test]
fn local_health_events_capture_ai_self_damage_only_when_enabled() {
    const SHIELD: u64 = 0x0d80_0000_0000_0791;
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-local-health-outcomes-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(
        contract["case_id"],
        "script-local-health-outcomes.synthetic.v1"
    );
    assert_eq!(contract["evidence"], "synthetic-rust");
    let input = &contract["input"]["ai"];
    let expected = &contract["expected"]["ai"];
    let body = u32::try_from(input["body"].as_u64().unwrap()).unwrap();
    let controller = u32::try_from(input["controller"].as_u64().unwrap()).unwrap();
    let attempts = input["attempts"].as_array().unwrap();
    let accepted = expected["accepted"].as_array().unwrap();
    let remaining = expected["remaining_health"].as_array().unwrap();
    assert_eq!(attempts.len(), accepted.len());
    assert_eq!(attempts.len(), remaining.len());
    let expected_changes: Vec<_> = expected["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| {
            (
                u32::try_from(change["source"].as_u64().unwrap()).unwrap(),
                change["delta"].as_f64().unwrap(),
                change["killed"].as_bool().unwrap(),
            )
        })
        .collect();

    for (enabled, shield_amount) in [(false, 0.0), (true, 0.0), (true, 4.0)] {
        let extra = enabled.then(|| input["listener_graph"].clone());
        let (graphs, _, definition, _) = fixture_with_graphs(false, extra.as_slice());
        assert_eq!(graphs.uses_host_health_events(), enabled);
        let binding = EnemyBinding {
            body,
            controller,
            hero: definition.hero,
            pair: graphs.enemy_pair(definition.hero).unwrap(),
            mode: 0,
            mode_variables: Arc::default(),
            team: 1,
            skin: None,
            pose: Movement::default(),
            gate: None,
            spatial_frame: None,
            roster: None,
            retired_entities: Arc::default(),
            frame: 3,
            now_secs: 0.048,
            spawn_anchors: None,
            game_params: None,
            mode_voice_set: None,
        };
        let mut vitals = Vitals::new(
            input["initial_health"].as_f64().unwrap() - shield_amount,
            0.0,
            0.0,
        );
        let mut scripts = EnemyScripts::start(
            Arc::clone(&graphs),
            &definition,
            &binding,
            binding.frame,
            &mut vitals,
        )
        .unwrap();
        if shield_amount > 0.0 {
            vitals
                .add_temporary_shield(SHIELD, shield_amount, false)
                .unwrap();
        }
        scripts.with_npc_ecs_world(
            &binding,
            &mut vitals,
            Variables::new(),
            Variables::new(),
            |_body, _controller, world| {
                for ((attempt, accepted), remaining) in attempts.iter().zip(accepted).zip(remaining)
                {
                    let site = Site {
                        entity: u32::try_from(attempt["actor"].as_u64().unwrap()).unwrap(),
                        instance: 1,
                        graph: 42,
                        node: None,
                    };
                    let damage = attempt["damage"].as_f64().unwrap();
                    assert_eq!(
                        world.self_damage(site, damage),
                        accepted.as_bool().unwrap(),
                        "{attempt}"
                    );
                    let total = world
                        .world
                        .get::<crate::room_script_world::components::ScriptVitalsComponent>(
                            world.subject,
                        )
                        .unwrap()
                        .vitals
                        .total();
                    assert_eq!(total, remaining.as_f64().unwrap(), "{attempt}");
                }
            },
        );
        let changes = scripts.take_local_health_changes();
        let actual: Vec<_> = changes
            .iter()
            .map(|change| (change.source, change.delta, change.killed))
            .collect();
        let expected = if enabled {
            expected_changes.as_slice()
        } else {
            &[]
        };
        assert_eq!(actual.as_slice(), expected);
        if enabled {
            let first = (shield_amount > 0.0).then_some(NamedPoolLoss {
                identifier: SHIELD,
                amount: shield_amount,
            });
            assert_eq!(
                changes[0].named_pool_losses.as_deref(),
                Some(first.as_slice())
            );
            assert_eq!(changes[1].named_pool_losses.as_deref(), Some(&[][..]));
        }
        assert!(scripts.take_local_health_changes().is_empty());
    }
}

#[test]
fn shared_flashbang_exclusion_guard_contract() {
    use serde_json::json;
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-filter-tag-clauses-v1.json"
    ))
    .unwrap();
    let mut checked = 0;
    for case in contract["cases"].as_array().unwrap() {
        if !case["name"].as_str().unwrap().starts_with("flashbang-") {
            continue;
        }
        let tags: Vec<_> = case["excluded"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tag| {
                    json!({"$":"STU_357DABBB", "m_resourceKey":null,
                        "m_7D7C86A1":format!("0x{:016X}", 0x0d60_0000_0000_0000 | tag.as_u64().unwrap())})
                })
                .collect();
        let filter = json!({"$":"STUConfigVarFilter",
                "m_8B2A4DF3":{"$":"STU_06610EBC", "m_configVars":tags}});
        let inventory: BTreeSet<_> = case["inventory"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tag| 0x0d60_0000_0000_0000 | tag.as_u64().unwrap())
            .collect();
        let mut effects = TargetTagEffects::default();
        let actual = crate::script_expr::excluded_tags_admit(&filter["m_8B2A4DF3"], |tag| {
            effects
                .presence(tag)
                .or_else(|| Some(inventory.contains(&tag)))
        })
        .unwrap()
        .unwrap();
        assert_eq!(actual, case["accepted"].as_bool().unwrap(), "{case}");
        assert_eq!(
            crate::script_expr::excluded_tags_admit(&filter["m_8B2A4DF3"], |_| None).unwrap(),
            None
        );
        let grant = TargetTagEffect {
            entity: 1,
            tag: 0x0d60_0000_0000_02cb,
            present: true,
        };
        assert!(effects.apply(grant, true));
        assert!(
            !crate::script_expr::excluded_tags_admit(&filter["m_8B2A4DF3"], |tag| {
                effects
                    .presence(tag)
                    .or_else(|| Some(inventory.contains(&tag)))
            })
            .unwrap()
            .unwrap()
        );
        assert!(effects.apply(grant, false));
        // A live suppression masks an immutable tag and releasing that
        // suppression restores the base immunity on the next query.
        for &tag in &inventory {
            assert!(effects.apply(
                TargetTagEffect {
                    entity: 1,
                    tag,
                    present: false
                },
                true
            ));
        }
        assert!(
            crate::script_expr::excluded_tags_admit(&filter["m_8B2A4DF3"], |tag| {
                effects
                    .presence(tag)
                    .or_else(|| Some(inventory.contains(&tag)))
            })
            .unwrap()
            .unwrap()
        );
        for &tag in &inventory {
            assert!(effects.apply(
                TargetTagEffect {
                    entity: 1,
                    tag,
                    present: false
                },
                false
            ));
        }
        assert_eq!(
            crate::script_expr::excluded_tags_admit(&filter["m_8B2A4DF3"], |tag| {
                effects
                    .presence(tag)
                    .or_else(|| Some(inventory.contains(&tag)))
            })
            .unwrap()
            .unwrap(),
            actual
        );
        checked += 1;
    }
    assert_eq!(checked, 8);
}

#[test]
fn shared_flashbang_entry_guard_contract() {
    use serde_json::json;
    struct Empty;
    impl World for Empty {
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
    }
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/flashbang-entry-guard-v1.json"
    ))
    .unwrap();
    let node = |pos, class, state, fields| {
        json!({
            "pos":pos,"class":class,"uid":pos,"rid":pos,"remote":-1,
            "state":state,"client_only":false,"server_only":false,"fields":fields
        })
    };
    let graph = |index, nodes: Vec<Json>, fields, states, entries| {
        json!({
            "index":index,"items":nodes.iter().map(|n| n["pos"].as_u64().unwrap()+1).max().unwrap_or(0),"nodes":nodes,"fields":fields,
            "states":states,"entries":entries,"remote":[],"sync_vars":[],
            "containers":{},"unknown_nodes":[],"header":{"m_nodesBitCount":4,
            "m_statesBitCount":4,"m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}
        })
    };
    for case in contract["cases"].as_array().unwrap() {
        let schema = json!({"m_publicSchema":{"$":"STUStatescriptSchema","m_entries":[{
            "m_0D09D2D9":"0x0D80000000007312",
            "m_value":{"$":"STUConfigVarBool","m_value":case["force_default"]}
        }]}});
        let overrides = if case["wrapper_override"] == true {
            json!([{
                "m_0D09D2D9":"0x0D80000000007312", "m_value":true
            }])
        } else {
            json!([])
        };
        let effect = graph(
            0x224e,
            vec![node(
                4,
                "STU_3387AB5D",
                Json::Null,
                json!({"m_condition":contract["condition"]}),
            )],
            schema,
            json!([]),
            json!([]),
        );
        let wrapper = graph(
            0x228,
            vec![node(
                7,
                "STUStatescriptActionPlayScript",
                Json::Null,
                json!({"m_69F4B52C":{"m_6525E98B":{"m_1EB5A024":overrides}}}),
            )],
            json!({}),
            json!([]),
            json!([]),
        );
        let linked = !case["stack_value"].is_null();
        let mut nodes = vec![node(
            0,
            "STUStatescriptEntry",
            Json::Null,
            json!({"m_outPlug":{"$":"Plug","links":if linked {json!([[1,"m_beginPlug"]])} else {json!([])}}}),
        )];
        if linked {
            nodes.push(node(
                1,
                "STUStatescriptStateStack",
                json!(0),
                json!({
                    "m_2BBEEAB8":true,
                    "m_out_Var":{"$":"STUConfigVarDynamic","m_60DB8F99":1,"m_identifier":2547},
                    "m_value":{"$":"STUConfigVarBool","m_value":case["stack_value"]},
                    "m_priority":{"$":"STUConfigVarFloat","m_value":0}
                }),
            ));
        }
        let body_graph = graph(
            9000,
            nodes,
            json!({}),
            if linked { json!([1]) } else { json!([]) },
            json!([0]),
        );
        let (graphs, _, _, _) = fixture_with_graphs(false, &[effect.clone(), wrapper, body_graph]);
        let base = case["base"].as_bool().map_or(Value::Null, Value::Bool);
        let component = Component::start(
            Arc::clone(&graphs),
            42,
            Variables::from([(2547, base)]),
            vec![script_init::Root::new(1, 9000)],
            0,
            &mut Empty,
            MAX_INIT_WORK,
        )
        .unwrap();
        assert!(component.snapshot().unwrap().initialization_complete());
        let condition = &contract["condition"];
        let variables = condition["m_expression"]["m_dynamicVars"]
            .as_array()
            .unwrap();
        let schema = effect["fields"]["m_publicSchema"]["m_entries"]
            .as_array()
            .unwrap();
        let ovs = overrides.as_array().unwrap();
        let mut eval_error = false;
        let mut resolved = Vec::new();
        for cfg in variables {
            let var = crate::script_expr::dynamic(cfg).unwrap().unwrap();
            let val = match var.scope {
                crate::script_expr::Scope::Entity => {
                    if case["unavailable"] == true {
                        eval_error = true;
                        Value::Null
                    } else {
                        component.resolved_variable(0, var).unwrap()
                    }
                }
                crate::script_expr::Scope::Instance => {
                    let ident = 0x0d80_0000_0000_0000 | u64::from(var.id);
                    if ovs
                        .iter()
                        .any(|r| r.get("m_0D09D2D9").and_then(asset_guid) == Some(ident))
                    {
                        eval_error = true;
                        Value::Null
                    } else {
                        let def = schema
                            .iter()
                            .find(|r| r.get("m_0D09D2D9").and_then(asset_guid) == Some(ident))
                            .and_then(|r| r.get("m_value"))
                            .unwrap();
                        crate::script_expr::evaluate(def, &mut crate::script_expr::EmptyContext)
                            .unwrap()
                    }
                }
            };
            resolved.push((var, val));
        }
        struct MapCtx(Vec<(crate::script_expr::Variable, Value)>);
        impl crate::script_expr::Context for MapCtx {
            fn variable(&mut self, v: crate::script_expr::Variable) -> Value {
                self.0
                    .iter()
                    .find(|(k, _)| *k == v)
                    .map_or(Value::Null, |(_, val)| val.clone())
            }
        }
        if case["error"] == true {
            assert!(eval_error, "{}", case["name"]);
        } else {
            let actual = crate::script_expr::evaluate(condition, &mut MapCtx(resolved))
                .map(|v| crate::script_expr::truthy(&v))
                .unwrap();
            assert_eq!(
                actual,
                case["accepted"].as_bool().unwrap(),
                "{}",
                case["name"]
            );
        }
    }
}

fn projectile_control_fixture(
    mode: u64,
    extra: &[Json],
) -> (Arc<GraphStore>, EnemyBinding, EnemyScripts, Vitals) {
    let mut all_extra = Vec::with_capacity(extra.len() + 1);
    all_extra.push(serde_json::json!({
        "index": 0x01e9,
        "items": 8,
        "header": {"m_nodesBitCount": 4, "m_statesBitCount": 4, "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4},
        "entries": [], "states": [], "remote": [], "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
        "nodes": [{
            "pos": 7, "uid": 7, "rid": 7, "remote": -1, "state": null,
            "client_only": false, "server_only": false,
            "class": "STUStatescriptStateWeaponVolley",
            "fields": {"m_projectileEntity": {"m_entityDef": {"m_entityDef": "0x040000000000037D"}}}
        }]
    }));
    all_extra.extend_from_slice(extra);
    let (graphs, _, definition, _) = fixture_with_graphs(false, &all_extra);
    let binding = EnemyBinding {
        body: 0xc0001000,
        controller: 0xc0001001,
        hero: definition.hero,
        pair: graphs.enemy_pair(definition.hero).unwrap(),
        mode,
        mode_variables: Arc::default(),
        team: 1,
        skin: None,
        pose: Default::default(),
        gate: None,
        spatial_frame: None,
        roster: None,
        retired_entities: Arc::default(),
        frame: 0,
        now_secs: 0.0,
        spawn_anchors: None,
        game_params: None,
        mode_voice_set: None,
    };
    let mut vitals = definition.pools.vitals();
    let scripts = EnemyScripts::start(
        Arc::clone(&graphs),
        &definition,
        &binding,
        1000,
        &mut vitals,
    )
    .unwrap();
    (graphs, binding, scripts, vitals)
}

#[test]
fn shared_flashbang_effect_dispatch_contract() {
    use serde_json::json;
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/flashbang-effect-dispatch-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["case_id"], "flashbang.effect-dispatch.v1");
    for case in contract["input"]["cases"].as_array().unwrap() {
        let mode = orpheus_core::parse_guid(case["mode"].as_str().unwrap()).unwrap();
        let (graphs, binding, mut scripts, mut vitals) =
            projectile_control_fixture(mode, &[contract["input"]["graph"].clone()]);
        let wrapper_graph = contract["input"]["graph"]["index"].as_u64().unwrap() as u32;
        let hit_msg = asset_guid(
            &contract["input"]["graph"]["nodes"][0]["fields"]["m_gameMessage"]["m_gameMessage"],
        )
        .unwrap();
        let caller = Site {
            entity: u32::try_from(case["source"].as_u64().unwrap()).unwrap(),
            instance: 1,
            graph: u32::try_from(case["graph"].as_u64().unwrap()).unwrap(),
            node: Some(u16::try_from(case["node"].as_u64().unwrap()).unwrap()),
        };
        if case["expected"]["wrappers"].as_u64().unwrap_or(0) > 0 {
            scripts.messages.push_back(PairDelivery {
                target: binding.body,
                input: PairInput::PlayScript {
                    caller,
                    request: PlayScript {
                        policy: 2,
                        overrides: vec![],
                        graph: wrapper_graph,
                        source: caller.entity,
                        parameters: vec![],
                        auto_retire: false,
                    },
                },
            });
            scripts.messages.push_back(PairDelivery {
                target: binding.body,
                input: PairInput::Message {
                    sender: caller.entity,
                    message: hit_msg,
                    parameters: Variables::new(),
                    required_graph: Some(wrapper_graph),
                },
            });
        }
        scripts
            .deliver_messages(&graphs, &binding, &mut vitals)
            .unwrap();
        let snapshot = scripts.body.snapshot().unwrap();
        let marker = snapshot.variables.get(&900).map(|value| match value {
            Value::Integer(value) => json!(value),
            other => panic!("{other:?}"),
        });
        let source = snapshot.variables.get(&901).map(|value| match value {
            Value::Entity(value) => json!(value),
            other => panic!("{other:?}"),
        });
        assert_eq!(
            json!({"marker":marker,"source":source,"wrappers":snapshot.instances.values().filter(|instance| instance.graph == 0x0228).count()}),
            case["expected"],
            "{}",
            case["name"]
        );
    }
}
