use super::*;

#[test]
fn gate_and_encounter_hosts_read_the_selected_mode_engine_table() {
    use crate::{script_expr::EngineSetting, script_init::Site};

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/script-mode-rulesets-v1.json"
    ))
    .unwrap();
    let graphs = Arc::new(
        GraphStore::from_json(&serde_json::to_vec(&contract["input"]["bundle"]).unwrap()).unwrap(),
    );
    let gate = synthetic_gate();
    let anchors = Arc::new(SpawnAnchors::default());
    let variables = Variables::new();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let gate_site = Site {
        entity: gate.entity,
        instance: 1,
        graph: gate.graph,
        node: None,
    };
    let mode_site = Site {
        entity: GAME_MODE_ENTITY,
        instance: ENCOUNTER_INSTANCE,
        graph: 911,
        node: None,
    };
    for (mode, expected) in [(0xa1, false), (0xa4, true)] {
        let mut gate_state = GateState::default();
        let expected = EngineSetting::Present(Value::Bool(expected));
        room.with_gate_script_world(
            Arc::clone(&graphs),
            mode,
            gate.entity,
            &mut gate_state,
            Arc::new(variables.clone()),
            |gate_world| {
                assert_eq!(gate_world.engine_setting(gate_site, 101), expected);
            },
        );

        let mut result_action = None;
        let mut screens_complete = false;
        room.with_encounter_script_world(
            Arc::clone(&graphs),
            mode,
            gate.clone(),
            Arc::clone(&anchors),
            variables.clone(),
            0,
            0,
            None,
            &mut result_action,
            &mut screens_complete,
            |encounter| {
                assert_eq!(encounter.engine_setting(mode_site, 101), expected);
            },
        );
    }
}

#[test]
fn gate_damage_stages_and_observer_projections_transition_in_ecs() {
    let (mut room, _graphs, _codecs) = setup_registered_room();
    room.set_gate_capacity(1000.0).unwrap();

    let initial = room.gate_health().expect("initial ECS gate health");
    assert_eq!(initial.remaining, 1.0);
    assert_eq!(initial.consumed, 0.0);
    assert_eq!(initial.capacity, Some(1000.0));
    assert_eq!(initial.stage, GateDamageStage::Intact);
    assert_eq!(room.gate_damage_stage(), Some(GateDamageStage::Intact));

    let collision = super::super::fixture_ground();
    let mover = MoverSettings::default();
    let mut stream = BodyStream::new(GATE_ENTITY);
    stream.create_arrived();
    let initial_proj = room.gate_projection().unwrap();
    let initial_obs = initial_proj
        .encoder
        .project(
            initial_proj.snapshot,
            crate::script_snapshot_wire::View::Observer,
        )
        .unwrap();
    initial_proj.encoder.full(&initial_obs).unwrap();
    let full_chunk = initial_proj
        .encoder
        .queue_full(&mut stream, &initial_obs)
        .unwrap();
    stream.arrived(full_chunk.last);

    let mut previous_obs = initial_obs;
    for (tick, expected_remaining, expected_consumed, expected_stage, alive) in [
        (1, 0.75, 250.0, GateDamageStage::Stage1, true),
        (2, 0.50, 500.0, GateDamageStage::Stage2, true),
        (3, 0.25, 750.0, GateDamageStage::Stage3, true),
        (4, 0.0, 1000.0, GateDamageStage::Destroyed, false),
    ] {
        room.queue_scene_message(SceneMessage {
            target: GATE_ENTITY,
            message: GATE_DAMAGE_MSG,
            parameters: Variables::from([(0x03ac, Value::Float(250.0))]),
        });
        room.step_encounter(&collision, &mover, tick, None).unwrap();

        let health = room.gate_health().unwrap();
        assert_eq!(health.remaining, expected_remaining);
        assert_eq!(health.consumed, expected_consumed);
        assert_eq!(health.capacity, Some(1000.0));
        assert_eq!(health.stage, expected_stage);
        assert_eq!(room.gate_damage_stage(), Some(expected_stage));

        let snapshot = room.gate_snapshot().unwrap();
        assert_eq!(
            snapshot.instances[&1].states[&2].kind,
            StateKind::BooleanSwitch(alive)
        );

        let proj = room.gate_projection().unwrap();
        let next_obs = proj
            .encoder
            .project_next(proj.snapshot, &previous_obs)
            .unwrap();
        assert_ne!(
            next_obs, previous_obs,
            "stage {expected_stage:?} must change observer state"
        );
        let delta = proj
            .encoder
            .queue_delta(
                &mut stream,
                &next_obs,
                DeltaKind::Observer { resend: true },
                16,
            )
            .unwrap()
            .expect("observer delta emitted on stage transition");
        stream.arrived(delta.last);
        previous_obs = next_obs;
    }
}

#[test]
fn encounter_phases_and_vm_event_order_preserve_step_sequence() {
    let (mut room, graphs, codecs) = setup_registered_room();
    let collision = super::super::fixture_ground();
    let mover = MoverSettings::default();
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
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let queries = BotQueries::new(false, &movers, &collision, None);

    let definition = NpcDefinition {
        hero: 0x02e0_0000_0000_0175,
        body: 0x0400_0000_0000_16be,
        name: "Synthetic Zomnic".into(),
        pools: crate::game_pools::HealthPools {
            health: 200.0,
            armour: 0.0,
            shields: 0.0,
        },
    };
    let request = script_init::EntityCreation {
        position: [1.0, 0.0, 1.0],
        kind: script_init::CreationKind::Hero {
            hero: definition.hero,
            team: 1,
            yaw: 0.0,
            flags: [Value::Bool(false), Value::Bool(false)],
            controller: None,
            skin: None,
        },
    };
    let enemy_wire = room
        .create_enemy(crate::script_enemy::EnemySpawn {
            graphs: Arc::clone(&graphs),
            codecs: Arc::clone(&codecs),
            definition: &definition,
            request: &request,
            mode: FIXTURE_MODE,
            mode_variables: Arc::new(Variables::new()),
            tick: 1,
            walk: BotWalk::default(),
            gate: None,
        })
        .unwrap();

    assert_eq!(room.encounter_phase(), Some(EncounterPhase::PendingStart));

    // Tick 1: Countdown active.
    room.step_encounter(&collision, &mover, 1, None).unwrap();
    assert_eq!(room.encounter_phase(), Some(EncounterPhase::Countdown));
    assert!(room.encounter_countdown().is_some());
    assert!(room.encounter_active());

    // Tick 2: Clear countdown, damage gate, verify E2 -> E5 -> E6 & E7 arrive before E9.
    room.queue_scene_message(SceneMessage {
        target: GAME_MODE_ENTITY,
        message: CLEAR_COUNTDOWN_MSG,
        parameters: Variables::new(),
    });
    room.queue_scene_message(SceneMessage {
        target: GATE_ENTITY,
        message: GATE_DAMAGE_MSG,
        parameters: Variables::from([(0x03ac, Value::Float(250.0))]),
    });
    room.step_encounter(&collision, &mover, 2, None).unwrap();
    assert_eq!(room.encounter_phase(), Some(EncounterPhase::Active));
    let mode_snapshot = room.encounter_snapshot().unwrap();
    assert_eq!(
        mode_snapshot.variables.get(&9001),
        Some(&Value::Integer(1)),
        "E6 foreign variable change from gate 8571 must reach mode before E9"
    );
    assert_eq!(
        mode_snapshot.variables.get(&9002),
        Some(&Value::Integer(1)),
        "E7 gate->mode message must reach mode before E9"
    );

    // Tick 3: Trigger BOSS_PAUSE, result_action, and ENCOUNTER_RESULT -> PostMatch.
    room.queue_scene_message(SceneMessage {
        target: GAME_MODE_ENTITY,
        message: TRIGGER_END_MSG,
        parameters: Variables::new(),
    });
    room.step_encounter(&collision, &mover, 3, None).unwrap();
    let diag = &room.encounter_snapshot().unwrap().diagnostics;
    assert!(
        diag.is_empty(),
        "unexpected encounter diagnostics: {diag:?}"
    );
    assert!(room.encounter_boss_pause(), "E10 must publish BOSS_PAUSE");
    assert_eq!(room.encounter_phase(), Some(EncounterPhase::PostMatch));
    assert!(!room.encounter_active());
    assert!(!room.encounter_screens_complete());
    assert!(!room.take_defender_messages().is_empty());

    // Tick 4 + finish_tick: E2->E5 delivers ENCOUNTER_RESULT to gate_script; 0x0cbc enemy retires; 0x180a completes screens.
    room.queue_scene_message(SceneMessage {
        target: GAME_MODE_ENTITY,
        message: TRIGGER_COMPLETE_MSG,
        parameters: Variables::new(),
    });
    room.step_encounter(&collision, &mover, 4, None).unwrap();
    let gate_snap = room.gate_snapshot().unwrap();
    assert_eq!(
        gate_snap.instances[&1].variables.get(&1303),
        Some(&Value::Integer(3))
    );
    assert_eq!(room.encounter_phase(), Some(EncounterPhase::Complete));
    assert!(room.encounter_screens_complete());
    room.finish_tick(&queries, 4, Duration::from_millis(48))
        .unwrap();
    assert_eq!(room.take_retired_enemies(), vec![enemy_wire]);
}

#[test]
fn encounter_init_fault_retires_encounter_and_clears_boss_pause() {
    let (mut room, _graphs, _codecs) = setup_registered_room();
    let collision = super::super::fixture_ground();
    let mover = MoverSettings::default();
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
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let queries = BotQueries::new(false, &movers, &collision, None);

    // Enter BOSS_PAUSE first.
    room.queue_scene_message(SceneMessage {
        target: GAME_MODE_ENTITY,
        message: TRIGGER_END_MSG,
        parameters: Variables::new(),
    });
    room.step_encounter(&collision, &mover, 1, None).unwrap();
    assert!(room.encounter_boss_pause());

    // Trigger an infinite plug cycle to force an InitFault during encounter advance_frame.
    room.queue_scene_message(SceneMessage {
        target: GAME_MODE_ENTITY,
        message: TRIGGER_FAULT_MSG,
        parameters: Variables::new(),
    });
    room.step_encounter(&collision, &mover, 2, None).unwrap();

    assert!(room.encounter_snapshot().is_none());
    assert!(room.encounter_phase().is_none());
    assert!(!room.encounter_boss_pause());
    assert!(room.junkenstein_gate().is_some());
    assert!(room.gate_snapshot().is_none());
    room.finish_tick(&queries, 2, Duration::from_millis(16))
        .unwrap();
}

#[test]
fn gate_and_encounter_registration_roll_back_cleanly_on_invalid_inputs() {
    let (graphs, codecs) = synthetic_bundle();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let initial_entities = room.world.entities().len();

    // Missing gate before encounter registration.
    let reg_without_gate = build_registration(&mut room, Arc::clone(&graphs), Arc::clone(&codecs));
    assert!(matches!(
        room.register_junkenstein_encounter(reg_without_gate),
        Err(CombatError::MissingEncounterGate)
    ));
    assert_eq!(room.world.entities().len(), initial_entities);
    assert!(room.config().mode_voice_set.is_none());

    // Invalid gate entity == 0 and NaN position.
    let bad_entity = JunkensteinGate {
        entity: 0,
        position: [0.0; 3],
        graph: 0x0ca7,
    };
    assert!(matches!(
        room.register_junkenstein_gate(bad_entity, Arc::new(SpawnAnchors::default())),
        Err(CombatError::InvalidGate(_))
    ));
    assert_eq!(room.world.entities().len(), initial_entities);
    assert!(room.spawn_anchors().is_none());

    let bad_pos = JunkensteinGate {
        entity: GATE_ENTITY,
        position: [f64::NAN, 0.0, 0.0],
        graph: 0x0ca7,
    };
    assert!(matches!(
        room.register_junkenstein_gate(bad_pos, Arc::new(SpawnAnchors::default())),
        Err(CombatError::InvalidGate(_))
    ));
    assert_eq!(room.world.entities().len(), initial_entities);
    assert!(room.spawn_anchors().is_none());

    // Register valid gate, then reject duplicate gate registration.
    room.register_junkenstein_gate(synthetic_gate(), Arc::new(SpawnAnchors::default()))
        .unwrap();
    let after_gate_entities = room.world.entities().len();
    assert!(matches!(
        room.register_junkenstein_gate(synthetic_gate(), Arc::new(SpawnAnchors::default())),
        Err(CombatError::GateAlreadyRegistered(GATE_ENTITY))
    ));
    assert_eq!(room.world.entities().len(), after_gate_entities);

    // Reject encounter with invalid gate team != Some(2) without leaking entities or voice_set.
    let mut bad_reg = build_registration(&mut room, Arc::clone(&graphs), Arc::clone(&codecs));
    bad_reg.gate_state.team = Some(1);
    assert!(matches!(
        room.register_junkenstein_encounter(bad_reg),
        Err(CombatError::InvalidEncounter(_))
    ));
    assert_eq!(room.world.entities().len(), after_gate_entities);
    assert!(room.encounter_snapshot().is_none());
    assert!(room.config().mode_voice_set.is_none());

    // Register valid encounter, then reject duplicate registration.
    let valid_reg = build_registration(&mut room, Arc::clone(&graphs), Arc::clone(&codecs));
    room.register_junkenstein_encounter(valid_reg).unwrap();
    let after_enc_entities = room.world.entities().len();
    let dup_reg = build_registration(&mut room, Arc::clone(&graphs), Arc::clone(&codecs));
    assert!(matches!(
        room.register_junkenstein_encounter(dup_reg),
        Err(CombatError::EncounterAlreadyRegistered)
    ));
    assert_eq!(room.world.entities().len(), after_enc_entities);
}

#[test]
fn set_gate_capacity_rejects_invalid_values_without_mutating_ecs_state() {
    let (mut room, _graphs, _codecs) = setup_registered_room();
    room.set_gate_capacity(1000.0).unwrap();

    for invalid_capacity in [0.0, -100.0, f64::NAN, f64::INFINITY] {
        assert!(
            room.set_gate_capacity(invalid_capacity).is_err(),
            "capacity {invalid_capacity} must fail"
        );
        assert_eq!(room.gate_health().unwrap().capacity, Some(1000.0));
        assert_eq!(
            room.gate_snapshot()
                .unwrap()
                .resolved_bindings
                .get(&(0, 7786)),
            Some(&Value::Float(1000.0))
        );
    }
}

#[test]
fn finish_tick_catches_corrupted_ecs_gate_and_encounter_components_as_combat_error() {
    let collision = super::super::fixture_ground();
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
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let queries = BotQueries::new(false, &movers, &collision, None);

    let (mut missing_gate_room, _graphs, _codecs) = setup_registered_room();
    assert!(missing_gate_room.invalidate_gate_component());
    assert!(matches!(
        missing_gate_room.finish_tick(&queries, 1, Duration::ZERO),
        Err(CombatError::MissingGate {
            wire: GATE_ENTITY,
            ..
        })
    ));

    let (mut bad_identity_room, _graphs, _codecs) = setup_registered_room();
    assert!(bad_identity_room.corrupt_gate_identity(GATE_ENTITY + 1));
    assert!(matches!(
        bad_identity_room.finish_tick(&queries, 1, Duration::ZERO),
        Err(CombatError::GateIdentity {
            wire: GATE_ENTITY,
            actual,
        }) if actual == GATE_ENTITY + 1
    ));

    let (mut missing_encounter_room, _graphs, _codecs) = setup_registered_room();
    assert!(missing_encounter_room.invalidate_encounter_component());
    assert!(matches!(
        missing_encounter_room.finish_tick(&queries, 1, Duration::ZERO),
        Err(CombatError::MissingEncounter { .. })
    ));
}

#[test]
fn set_gate_capacity_rolls_back_on_vm_init_fault_and_binding_failure() {
    let collision = super::super::fixture_ground();
    let mover = MoverSettings::default();

    // Part 1: VM InitFault triggered by watching instance variable 8567 >= 1200.0.
    let mut fault_gate = gate_graph_json();
    fault_gate["items"] = json!(27);
    fault_gate["nodes"].as_array_mut().unwrap().extend([
        node(
            23,
            "STUStatescriptStateBooleanSwitch",
            Some(11),
            json!({
                "m_condition": {
                    "$": "STU_919FD47C",
                    "m_expression": {
                        "m_opcodes": [8, 0, 6, 0, 36, 0],
                        "m_dynamicVars": [var(8567, false)],
                        "m_D99EF254": [1200.0]
                    }
                },
                "m_trueSubgraphPlug": plug(&[(24, "m_beginPlug")], &[12])
            }),
        ),
        node(
            24,
            "STUStatescriptState",
            Some(12),
            json!({
                "m_onBeginPlug": plug(&[(25, "m_inPlug")], &[])
            }),
        ),
        node(
            25,
            "STUStatescriptEntry",
            None,
            json!({
                "m_outPlug": plug(&[(25, "m_inPlug")], &[])
            }),
        ),
    ]);
    fault_gate["states"]
        .as_array_mut()
        .unwrap()
        .extend([json!(23), json!(24)]);
    fault_gate["nodes"][0]["fields"]["m_outPlug"]["links"]
        .as_array_mut()
        .unwrap()
        .push(json!([23, "m_beginPlug"]));

    let (mut fault_room, _graphs, _codecs) = setup_room_with_gate_graph(fault_gate);
    fault_room.set_gate_capacity(1000.0).unwrap();
    let before_health = fault_room.gate_health().unwrap();

    assert!(
        fault_room.set_gate_capacity(1500.0).is_err(),
        "capacity crossing fault threshold must fail"
    );
    assert!(
        fault_room.gate_snapshot().is_some(),
        "failed set_gate_capacity must roll back without leaving gate script halted"
    );
    assert_eq!(fault_room.gate_health(), Some(before_health));
    assert_eq!(
        fault_room.gate_resolved_variable(
            1,
            Variable {
                scope: Scope::Instance,
                id: 8567,
            },
        ),
        Some(Value::Float(1000.0))
    );
    assert_eq!(
        fault_room.gate_resolved_variable(
            0,
            Variable {
                scope: Scope::Entity,
                id: 7786,
            },
        ),
        Some(Value::Float(1000.0))
    );
    assert!(fault_room.encounter_snapshot().is_some());
    fault_room
        .step_encounter(&collision, &mover, 1, None)
        .unwrap();
    assert!(fault_room.gate_snapshot().is_some());
    assert!(fault_room.encounter_snapshot().is_some());

    // Part 2: binding check failure when stack node 5 is disconnected from entry 0.
    let mut unbound_gate = gate_graph_json();
    unbound_gate["nodes"][0]["fields"]["m_outPlug"]["links"]
        .as_array_mut()
        .unwrap()
        .retain(|edge| edge[0] != 5);

    let (mut unbound_room, _graphs, _codecs) = setup_room_with_gate_graph(unbound_gate);
    let before_unbound_health = unbound_room.gate_health().unwrap();
    assert_eq!(
        unbound_room.gate_resolved_variable(
            1,
            Variable {
                scope: Scope::Instance,
                id: 8567,
            },
        ),
        Some(Value::Null)
    );

    assert!(
        unbound_room.set_gate_capacity(500.0).is_err(),
        "missing stack binding for Entity:7786 must fail"
    );
    assert!(unbound_room.gate_snapshot().is_some());
    assert_eq!(unbound_room.gate_health(), Some(before_unbound_health));
    assert_eq!(
        unbound_room.gate_resolved_variable(
            1,
            Variable {
                scope: Scope::Instance,
                id: 8567,
            },
        ),
        Some(Value::Null)
    );
    assert_eq!(
        unbound_room.gate_resolved_variable(
            0,
            Variable {
                scope: Scope::Entity,
                id: 7786,
            },
        ),
        Some(Value::Float(1000.0))
    );
    unbound_room
        .step_encounter(&collision, &mover, 1, None)
        .unwrap();
}

#[test]
fn step_encounter_retires_halted_gate_script_without_panicking() {
    let collision = super::super::fixture_ground();
    let mover = MoverSettings::default();

    let mut fault_gate = gate_graph_json();
    fault_gate["items"] = json!(25);
    fault_gate["nodes"].as_array_mut().unwrap().extend([
        node(
            23,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{TRIGGER_FAULT_MSG:016X}")},
                "m_outPlug": plug(&[(24, "m_inPlug")], &[])
            }),
        ),
        node(
            24,
            "STUStatescriptEntry",
            None,
            json!({
                "m_outPlug": plug(&[(24, "m_inPlug")], &[])
            }),
        ),
    ]);
    fault_gate["entries"]
        .as_array_mut()
        .unwrap()
        .push(json!(23));

    let (mut room, _graphs, _codecs) = setup_room_with_gate_graph(fault_gate);
    assert_eq!(
        room.step_test_gate_frame(1, TRIGGER_FAULT_MSG, Variables::new()),
        Err(InitFault::PlugDepth)
    );
    assert!(room.gate_snapshot().is_none());
    assert!(room.encounter_snapshot().is_some());

    room.step_encounter(&collision, &mover, 2, None).unwrap();
    assert!(room.encounter_snapshot().is_none());
    assert!(room.encounter_phase().is_none());
    assert!(!room.encounter_boss_pause());
    assert!(room.junkenstein_gate().is_some());
    assert!(room.gate_snapshot().is_none());
}

#[test]
fn gate_health_from_snapshot_ignores_inactive_switch_and_treats_nan_as_destroyed() {
    let (room, graphs, _codecs) = setup_registered_room();
    let base_snapshot = room.gate_snapshot().unwrap().clone();

    // Inactive BooleanSwitch(false) on state 2 with remaining == 1.0 must stay Intact.
    let mut inactive_switch_snapshot = base_snapshot.clone();
    inactive_switch_snapshot
        .variables
        .insert(8571, Value::Float(1.0));
    {
        let inst = inactive_switch_snapshot.instances.get_mut(&1).unwrap();
        let state2 = inst.states.get_mut(&2).unwrap();
        state2.active = false;
        state2.kind = StateKind::BooleanSwitch(false);
        for raw in [3u16, 4, 5, 6] {
            if let Some(state) = inst.states.get_mut(&raw) {
                state.active = false;
            }
        }
    }
    let inactive_health = GateHealth::from_snapshot(&inactive_switch_snapshot, &graphs, 0x0ca7);
    assert_eq!(inactive_health.stage, GateDamageStage::Intact);

    // Active BooleanSwitch(false) on state 2 must report Destroyed.
    let mut active_switch_snapshot = inactive_switch_snapshot.clone();
    active_switch_snapshot
        .instances
        .get_mut(&1)
        .unwrap()
        .states
        .get_mut(&2)
        .unwrap()
        .active = true;
    let active_health = GateHealth::from_snapshot(&active_switch_snapshot, &graphs, 0x0ca7);
    assert_eq!(active_health.stage, GateDamageStage::Destroyed);

    // NaN remaining without active stage nodes must report Destroyed, never Stage3.
    let mut nan_snapshot = inactive_switch_snapshot;
    nan_snapshot.variables.insert(8571, Value::Float(f64::NAN));
    let nan_health = GateHealth::from_snapshot(&nan_snapshot, &graphs, 0x0ca7);
    assert_eq!(nan_health.stage, GateDamageStage::Destroyed);
}
