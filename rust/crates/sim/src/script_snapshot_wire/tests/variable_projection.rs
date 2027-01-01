use super::*;

#[test]
fn initial_owner_delta_matches_python_stack_bindings_and_payloads() {
    let entry = |targets: &[u16]| {
        let links: Vec<_> = targets.iter().map(|&id| (id, "m_beginPlug")).collect();
        node(
            0,
            "STUStatescriptEntry",
            None,
            json!({"m_outPlug":{"$":"Plug","links":links}}),
        )
    };
    let stack = |position, raw, variable, entity, value, priority: Option<&str>| {
        node(
            position,
            "STUStatescriptStateStack",
            Some(raw),
            json!({
                "m_out_Var":{"$":"STUConfigVarDynamic","m_identifier":variable,"m_60DB8F99":entity},
                "m_value":value,
                "m_priority":{"m_priority":priority},
            }),
        )
    };
    let mut root = Root::new(1, 42);
    root.variables.insert(100, Value::Integer(9));
    let main = graph(
        42,
        vec![
            entry(&[1, 2, 3, 4]),
            stack(1, 0, 100, false, 17, Some("0x0C40000000000001")),
            stack(2, 1, 7, true, 31, None),
            node(
                3,
                "STUStatescriptStateLogicalButton",
                Some(2),
                json!({"m_logicalButton":{"$":"STUConfigVarLogicalButton","m_logicalButton":20}}),
            ),
            node(
                4,
                "STUStatescriptStateAbility",
                Some(3),
                json!({"m_A5F1A77B":{"$":"STUConfigVarLogicalButton","m_logicalButton":35}}),
            ),
        ],
        json!([1, 2, 3, 4]),
        json!([0]),
        json!([1, 3, 4]),
        json!([[100, 0, 1]]),
    );
    let mut other = graph(
        43,
        vec![
            entry(&[1]),
            stack(1, 0, 7, true, 24, Some("0x0C40000000000002")),
        ],
        json!([1]),
        json!([0]),
        json!([1]),
        json!([]),
    );
    other["header"]["m_statesBitCount"] = json!(6);
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version":1, "graphs":[main,other], "bodies":{}, "missing":[]
        }))
        .unwrap(),
    )
    .unwrap();
    let snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::from([(7, Value::Integer(4))]),
        vec![root, Root::new(2, 43)],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let owner = encoder.project(&snapshot, View::Owner).unwrap();
    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    assert_eq!(snapshot.variables[&7], Value::Integer(4));
    assert_eq!(owner.variables.values[&7], Value::Integer(31));
    assert_eq!(
        owner.instances[&1].variables.values[&100],
        Value::Integer(17)
    );
    assert_eq!(owner.variables.bindings[&7].len(), 2);
    assert!(observer.variables.bindings.is_empty());
    assert!(observer.instances[&1].variables.bindings.is_empty());
    // Python body_full_frame, remote_full_frame, then owner_delta at CmFD 1001.
    check(
        &encoder.full(&owner).unwrap(),
        111,
        "081500102b00003a900f004a0400",
    );
    check(
        &encoder.full(&observer).unwrap(),
        126,
        "081500102b00003a900f004a047f000c",
    );
    let mut stream = BodyStream::new(ENTITY);
    let full = encoder.queue_full(&mut stream, &owner).unwrap();
    stream.create_arrived();
    assert!(stream.arrived(full.last).advanced);
    let (_, baseline) = stream.base().unwrap();
    assert!(baseline.variables.bindings.is_empty());
    assert!(baseline.instances[&1].variables.bindings.is_empty());
    let kind = DeltaKind::InitialOwner(1001);
    let delta = encoder
        .differences(baseline, &owner, &BTreeSet::new(), &BTreeSet::new())
        .unwrap();
    assert_eq!(delta.variables.values[&7], Value::Integer(31));
    assert_eq!(
        delta.instances[&1].variables.values[&100],
        Value::Integer(17)
    );
    check(
        &encoder.delta_frame(&owner, &delta, kind, 16).unwrap(),
        222,
        "2a7d40af40003a908f89004e0189008012116000f0db11009b981800",
    );
    let mut unbound = owner.clone();
    unbound.variables.bindings.clear();
    std::sync::Arc::make_mut(unbound.instances.get_mut(&1).unwrap())
        .variables
        .bindings
        .clear();
    let delta = encoder
        .differences(&owner, &unbound, &BTreeSet::new(), &BTreeSet::new())
        .unwrap();
    assert_eq!(delta.variables.values[&7], Value::Integer(31));
    assert_eq!(
        delta.instances[&1].variables.values[&100],
        Value::Integer(17)
    );
    assert!(delta.variables.bindings.is_empty());
    assert!(delta.instances[&1].variables.bindings.is_empty());
}

#[test]
fn ability_cooldown_and_push_binding_match_python_bytes() {
    use crate::script_expr::StackPriority;
    use crate::script_init::AbilityCooldown;

    let definition = graph(
        42,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"]]}}),
            ),
            node(
                1,
                "STUStatescriptStateAbility",
                Some(0),
                json!({"m_A5F1A77B":{"$":"STUConfigVarLogicalButton","m_logicalButton":35}}),
            ),
        ],
        json!([1]),
        json!([0]),
        json!([1]),
        json!([]),
    );
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version":1,"graphs":[definition],"bodies":{},"missing":[]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::from([(7, Value::Bool(false))]),
        vec![Root::new(1, 42)],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let state = &mut snapshot.instances[&1].states[&0];
    state.kind = StateKind::Ability { flags: 3 };
    state.ability_cooldown = Some(AbilityCooldown {
        current: 1.25,
        rate: 0.5,
        last_ms: 15_990,
    });
    snapshot.resolved_bindings.insert((0, 7), Value::Bool(true));
    snapshot.bindings.insert(
        (0, 7),
        vec![StackBinding {
            instance: 1,
            raw_state: 0,
            slot: 1,
            priority: StackPriority {
                level: 20,
                above_equals: false,
            },
        }],
    );
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let owner = encoder.project(&snapshot, View::Owner).unwrap();
    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    let mut stream = BodyStream::new(ENTITY);
    stream.create_arrived();
    let full = encoder.queue_full(&mut stream, &owner).unwrap();
    stream.arrived(full.last);
    let initial = encoder
        .queue_delta(&mut stream, &owner, DeltaKind::InitialOwner(1001), 16)
        .unwrap()
        .unwrap();
    // Python owner_delta and remote_full_frame; the observer has neither
    // a pushed binding nor the owner's cooldown timestamp.
    let marker_contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/native-owner-marker-inputs-v1.json"
    ))
    .unwrap();
    let golden = &marker_contract["golden"];
    check(
        initial.update.chunk.as_ref().unwrap(),
        golden["bits"].as_u64().unwrap() as usize,
        golden["hex"].as_str().unwrap(),
    );
    check(
        &encoder.full(&observer).unwrap(),
        146,
        "081500001d40003c200000e84f0000801f0000",
    );

    snapshot.bindings[&(0, 7)][0].slot = 0;
    assert!(matches!(
        encoder.project(&snapshot, View::Owner),
        Err(SnapshotError::InvalidBinding {
            owner: 0,
            variable: 7,
            ..
        })
    ));
}

#[test]
fn delayed_switch_projects_reference_bits_and_owner_timer() {
    use crate::script_init::PendingTimer;

    let mut delayed = node(
        1,
        "STU_B591EBFE",
        Some(0),
        json!({"m_BD83C8E6": {"$": "STUConfigVarBool", "m_value": false}}),
    );
    delayed["remote"] = json!(0);
    let graph = graph(
        42,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug": {"$": "Plug", "links": [[1, "m_beginPlug"]]}}),
            ),
            delayed,
        ],
        json!([1]),
        json!([0]),
        json!([1]),
        json!([]),
    );
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version": 1, "graphs": [graph], "bodies": {}, "missing": []
        }))
        .unwrap(),
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let codec = codecs.codec("STU_B591EBFE").unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::new(),
        vec![Root::new(1, 42)],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();

    // The authorized 104319 layout gives identical state bits in owner and
    // observer records. Only the owner receives the pending branch timer.
    for (current, undecided, width, byte) in [
        (false, false, 2, 0),
        (false, true, 2, 2),
        (true, false, 1, 1),
    ] {
        snapshot.instances[&1].states[&0].kind = StateKind::DelayedSwitch { current, undecided };
        snapshot.pending_timers.clear();
        if undecided {
            snapshot.pending_timers.insert(
                1,
                vec![PendingTimer {
                    due_ms: 16_064,
                    raw_state: 0,
                    finish: false,
                    parameter: 1,
                }],
            );
        }
        let owner = encoder.project(&snapshot, View::Owner).unwrap();
        let observer = encoder.project(&snapshot, View::Observer).unwrap();
        let owner = &owner.instances[&1];
        let observer = &observer.instances[&1];
        assert_eq!(owner.events.len(), usize::from(undecided));
        if undecided {
            assert_eq!(owner.events[0].parameter, 1);
            assert_eq!(owner.events[0].due_ms, 16_064);
        }
        assert!(observer.events.is_empty());
        for (state, mode) in [
            (
                &owner.states[&0],
                PayloadMode::Owner {
                    full: false,
                    frame_time: 16_000,
                    frame_ms: 16,
                },
            ),
            (&observer.states[&0], PayloadMode::Remote { full: false }),
            (&observer.states[&0], PayloadMode::Remote { full: true }),
        ] {
            let bits = codec.payload(&state.payload, mode).unwrap();
            assert_eq!(
                (bits.bit_len(), bits.as_bytes()),
                (width, [byte].as_slice())
            );
        }
    }
}

#[test]
fn cinematic_boundary_projects_on_enter_and_release_for_relocated_state() {
    use crate::script_init::Component;
    use std::sync::Arc;

    const CLASS: &str = "STU_2F07848F";
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-cinematic-boundary-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let graph_index = u32::try_from(input["graph"].as_u64().unwrap()).unwrap();
    let release_frame = u32::try_from(input["release_frame"].as_u64().unwrap()).unwrap();
    let mut registry: Json = serde_json::from_str(CODECS).unwrap();
    registry["classes"]["2F07848F"] = json!({
        "name": CLASS, "codec": "value_slot", "stec": true, "status": "VERIFIED",
        "layout": [{"op": "bits", "f": "which", "n": 1},
                   {"op": "bits", "f": "value", "n": 32}]
    });
    let codecs = CodecTable::from_json(&registry.to_string()).unwrap();
    let codec = codecs.codec(CLASS).unwrap();

    for case in input["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let mut cinematic = node(
            1,
            CLASS,
            Some(0),
            json!({
                "m_17D12F6B": case["delay"],
                "m_D8989B37": {"$": "STUConfigVarInt", "m_value": 9},
                "m_89C63AB3": {"$": "STUConfigVarInt", "m_value": 5},
                "m_E75DF5AC": case["scale"],
            }),
        );
        let remote = if case["remote"] == true {
            cinematic["remote"] = json!(0);
            json!([1])
        } else {
            json!([])
        };
        let fixture = graph(
            graph_index,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug": {"$": "Plug", "links": [[1, "m_beginPlug"]]}}),
                ),
                cinematic,
            ],
            json!([1]),
            json!([0]),
            remote,
            json!([]),
        );
        let graphs = Arc::new(
            GraphStore::from_json(
                &serde_json::to_vec(&json!({
                    "version": 1, "graphs": [fixture], "bodies": {}, "missing": []
                }))
                .unwrap(),
            )
            .unwrap(),
        );
        let mut world = EmptyWorld;
        let mut component = Component::start(
            Arc::clone(&graphs),
            ENTITY,
            Variables::new(),
            vec![Root::new(1, graph_index)],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let Some(boundaries) = case["boundaries"].as_array() else {
            let snapshot = component.snapshot().unwrap();
            assert!(
                matches!(snapshot.diagnostics.as_slice(),
                         [Diagnostic { issue: Issue::UnsupportedState(class), .. }] if class == CLASS),
                "{name}: {:?}",
                snapshot.diagnostics
            );
            assert!(!snapshot.instances[&1].states.contains_key(&0), "{name}");
            continue;
        };
        let encoder = SnapshotEncoder::new(&graphs, &codecs);
        for (active, expected) in [true, false].into_iter().zip(boundaries) {
            let boundary = expected.as_u64().unwrap();
            if !active {
                component.advance_frame(release_frame, &mut world).unwrap();
                component.debug_end_state(1, 0, &mut world).unwrap();
            }
            let snapshot = component.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{name}: {:?}",
                snapshot.diagnostics
            );
            for (view, mode) in [
                (
                    View::Owner,
                    PayloadMode::Owner {
                        full: true,
                        frame_time: 0,
                        frame_ms: 16,
                    },
                ),
                (View::Observer, PayloadMode::Remote { full: true }),
            ] {
                let projected = encoder.project(snapshot, view).unwrap();
                let state = &projected.instances[&1].states[&0];
                assert_eq!(state.active, active, "{name}");
                let bits = codec.payload(&state.payload, mode).unwrap();
                assert_eq!(bits.bit_len(), 33, "{name}");
                let mut reader = crate::bits::BitReader::new(bits.as_bytes());
                assert_eq!(reader.bit().unwrap(), active, "{name}");
                assert_eq!(reader.bits(32).unwrap(), boundary, "{name}");
            }
        }
    }
}

#[test]
fn movement_sample_uses_the_owner_flags_codec() {
    struct Sample;
    impl crate::script_init::World for Sample {
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn movement(&self) -> Option<&dyn crate::script_init::WorldMovement> {
            Some(self)
        }
        fn movement_mut(&mut self) -> Option<&mut dyn crate::script_init::WorldMovement> {
            Some(self)
        }
    }
    impl crate::script_init::WorldMovement for Sample {
        fn movement_sample(&self, _: Site) -> Option<MovementSample> {
            Some(MovementSample {
                flags: 0x842,
                air_ticks: 1,
                pose_frame: None,
            })
        }
        fn apply_velocity_ops(&mut self, _site: Site, _frame: u32, _ops: &[VelocityOp]) -> bool {
            false
        }
        fn queue_blink(&mut self, _site: Site, _frame: u32, _distance: f64, _dur: f64) -> bool {
            false
        }
        fn record_recall_sample(&mut self, _site: Site, _window_secs: f64) -> bool {
            false
        }
        fn execute_recall(
            &mut self,
            _site: Site,
            _frame: u32,
            _lookback: f64,
            _dur: f64,
        ) -> Option<[f64; 3]> {
            None
        }
        fn apply_rigid_teleport(&mut self, _site: Site, _relocation: Relocation) -> bool {
            false
        }
        fn apply_physics_explosion(&mut self, _site: Site, _request: PhysicsExplosion) -> bool {
            false
        }
        fn known_position(&self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn queue_scripted_motion(
            &mut self,
            _site: Site,
            _frame: u32,
            _motion: ScriptedMotion,
        ) -> Option<bool> {
            None
        }
        fn set_surface_target_mode(
            &mut self,
            _site: Site,
            _mode: Option<SurfaceTargetMode>,
        ) -> bool {
            false
        }
        fn creation_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn forward(&self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn authored_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn authored_forward(&self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn set_wall_contact_state(
            &mut self,
            _site: Site,
            _contact: bool,
        ) -> Option<WallContactState> {
            None
        }
        fn reset_movement_state(&mut self, _site: Site, _frame: u32, _mode: u8) -> bool {
            false
        }
        fn set_rail_speed(&mut self, _site: Site, _now_ms: u64, _speed: Option<f64>) -> bool {
            false
        }
        fn edit_velocity(
            &mut self,
            _site: Site,
            _frame: u32,
            _value: orpheus_statescript::script_wire::Value,
            _cap: bool,
        ) -> bool {
            false
        }
        fn cap_horizontal_velocity(&mut self, _site: Site, _frame: u32, _cap: f64) -> bool {
            false
        }
        fn apply_velocity_impulse(
            &mut self,
            _site: Site,
            _frame: u32,
            _vertical: f64,
            _delta: [f64; 3],
        ) -> bool {
            false
        }
        fn set_cinematic_aim_lock(&mut self, _site: Site, _active: bool) -> bool {
            false
        }
        fn set_captured_aim_lock(&mut self, _site: Site, _degrees: Option<[f64; 2]>) -> bool {
            false
        }
        fn set_pitch_lock(&mut self, _site: Site, _degrees: Option<f64>) -> bool {
            false
        }
    }

    let fixture = graph(
        42,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"]]}
                }),
            ),
            node(1, "STU_96F1DBCF", Some(0), json!({})),
        ],
        json!([1]),
        json!([0]),
        json!([]),
        json!([]),
    );
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({"version":1,"graphs":[fixture],"bodies":{},"missing":[]}))
            .unwrap(),
    )
    .unwrap();
    let snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::new(),
        vec![Root::new(1, 42)],
        &mut Sample,
        MAX_INIT_WORK,
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let owner = encoder.project(&snapshot, View::Owner).unwrap();
    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    assert!(observer.instances[&1].states.is_empty());
    let payload = codecs
        .codec("STU_96F1DBCF")
        .unwrap()
        .payload(
            &owner.instances[&1].states[&0].payload,
            PayloadMode::Owner {
                full: true,
                frame_time: 0,
                frame_ms: 16,
            },
        )
        .unwrap();
    assert_eq!(
        (payload.bit_len(), payload.as_bytes()),
        (14, [0xc2, 0x10].as_slice())
    );
}

#[test]
fn initial_owner_and_corrections_match_python_bytes_in_both_views() {
    let (graphs, snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let owner = encoder.project(&snapshot, View::Owner).unwrap();
    let mut stream = BodyStream::new(ENTITY);
    let baseline = encoder.queue_full(&mut stream, &owner).unwrap();
    stream.create_arrived();
    stream.arrived(baseline.last);
    let initial = encoder
        .queue_delta(&mut stream, &owner, DeltaKind::InitialOwner(1000), 16)
        .unwrap()
        .unwrap();
    check(
        initial.update.chunk.as_ref().unwrap(),
        127,
        "040000b0a5d007e80800f02726313100",
    );
    stream.sent(initial.last);
    stream.arrived(initial.last);
    let owner = after_body_change(owner);
    let correction = encoder
        .queue_delta(&mut stream, &owner, DeltaKind::Correction(1016), 16)
        .unwrap()
        .unwrap();
    check(
        correction.update.chunk.as_ref().unwrap(),
        181,
        "06000010e9f007c00944d0cd0f80903121ff00b8480c00",
    );
    assert!(stream.touched().contains(&ChangeKey::Instance(2)));
    assert!(stream.touched().contains(&ChangeKey::Variable(1, 200)));

    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    let mut stream = BodyStream::new(ENTITY);
    let baseline = encoder.queue_full(&mut stream, &observer).unwrap();
    stream.create_arrived();
    stream.arrived(baseline.last);
    let kind = DeltaKind::Observer { resend: false };
    assert!(
        encoder
            .queue_delta(&mut stream, &observer, kind, 16)
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        encoder.queue_delta(&mut stream, &owner, kind, 16),
        Err(SnapshotError::DifferentStream)
    ));
    let observer = after_body_change(observer);
    let delta = encoder
        .queue_delta(&mut stream, &observer, kind, 16)
        .unwrap()
        .unwrap();
    check(
        delta.update.chunk.as_ref().unwrap(),
        140,
        "04000080864004ddfc00081913f20f003601",
    );
}

#[test]
fn chased_values_and_watch_match_python_owner_and_observer_frames() {
    use crate::script_init::Component;
    use std::sync::Arc;

    let var = |id, entity| json!({"$":"STUConfigVarDynamic","m_identifier":id,"m_60DB8F99":entity});
    let vector = json!({"$":"STUConfigVarVec3","m_value":{"X":1.0,"Y":2.0,"Z":3.0}});
    let definition = graph(
        42,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":{"$":"Plug","links":[
                    [1,"m_beginPlug"],[2,"m_beginPlug"],[3,"m_beginPlug"]
                ]}}),
            ),
            node(
                1,
                "STUStatescriptStateChaseVar",
                Some(0),
                json!({"m_out_Var":var(100,false),"m_EB0FC261":0.5,"m_destination":3.0,
                       "m_5BEFF040":0.125}),
            ),
            node(
                2,
                "STUStatescriptStateChaseVar",
                Some(1),
                json!({"m_out_Var":var(7,true),"m_EB0FC261":vector,"m_destination":vector,
                       "m_5BEFF040":70.0}),
            ),
            node(
                3,
                "STU_2F4E2E3F",
                Some(2),
                json!({"m_B7A3CF78":var(7,true)}),
            ),
        ],
        json!([1, 2, 3]),
        json!([0]),
        json!([1, 2, 3]),
        json!([[100, 0, 1]]),
    );
    let graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version":1,"graphs":[definition],"bodies":{},"missing":[]
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut world = EmptyWorld;
    let mut component = Component::start(
        Arc::clone(&graphs),
        ENTITY,
        Variables::new(),
        vec![Root::new(1, 42)],
        1000,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let owner = encoder
        .project(component.snapshot().unwrap(), View::Owner)
        .unwrap();
    // The same graph run by the Python VM, then written by body_full_frame,
    // owner_delta and remote_full_frame. The two durations use distinct widths.
    check(
        &encoder.full(&owner).unwrap(),
        199,
        "081500001df00100007f000000800000808000880000003f00",
    );
    let mut stream = BodyStream::new(ENTITY);
    stream.create_arrived();
    let baseline = encoder.queue_full(&mut stream, &owner).unwrap();
    stream.arrived(baseline.last);
    component.advance_frame(1001, &mut world).unwrap();
    let snapshot = component.snapshot().unwrap();
    let owner = encoder.project(snapshot, View::Owner).unwrap();
    let delta = encoder
        .queue_delta(&mut stream, &owner, DeltaKind::InitialOwner(1001), 16)
        .unwrap()
        .unwrap();
    check(
        delta.update.chunk.as_ref().unwrap(),
        364,
        "040000e82740a50f54112000620ad7e30faf14aec71f5e00051c0000e00f00000010000010d0a888008002260600",
    );
    let observer = encoder.project(snapshot, View::Observer).unwrap();
    check(
        &encoder.full(&observer).unwrap(),
        388,
        "081500001df00100007f00000080000080800088295c8f3fac14aec71f5e001e0000e00f00000010000010d0a888000003",
    );
}

#[test]
fn a_new_volley_reseeds_ammo_after_an_unacknowledged_stop() {
    const RIFLE: u16 = 11;
    const VOLLEY: u16 = 10;
    const AMMO: u32 = 53;
    let definition = graph(
        0x0254,
        vec![node(
            0,
            "STUStatescriptStateWeaponVolley",
            Some(VOLLEY),
            json!({}),
        )],
        json!([
            null, null, null, null, null, null, null, null, null, null, 0
        ]),
        json!([]),
        json!([0]),
        json!([[AMMO, 0, 1]]),
    );
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version":1, "graphs":[definition], "bodies":{}, "missing":[]
        }))
        .unwrap(),
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut root = Root::new(RIFLE, 0x0254);
    root.variables.insert(AMMO, Value::Integer(30));
    let mut snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::new(),
        vec![root],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let idle = encoder.project(&snapshot, View::Owner).unwrap();
    let observer_idle = encoder.project(&snapshot, View::Observer).unwrap();
    let (_, fixture) = fixture();
    let mut state = fixture.instances[&1].states[&0].clone();
    let mut volley = |active, activation, start_frame, ammo0, ammo| {
        state.active = active;
        state.activation = activation;
        state.start_ms = u64::from(start_frame) * 16;
        state.kind = StateKind::WeaponVolley {
            volleys: 1,
            offset_ms: 0,
            ammo0,
            ammo_var: Some(Variable {
                scope: Scope::Instance,
                id: AMMO,
            }),
        };
        snapshot.instances[&RIFLE]
            .states
            .insert(VOLLEY, state.clone());
        snapshot
            .resolved_bindings
            .insert((RIFLE, AMMO), Value::Integer(ammo));
        encoder.project(&snapshot, View::Owner).unwrap()
    };
    let first = volley(true, 1, 1031_u32, 30, 29);
    let stopped = volley(false, 1, 1031_u32, 30, 29);
    let ended = volley(false, 3, 1050_u32, 28, 27);
    let refilled = volley(false, 1, 1031_u32, 30, 30);
    let second = volley(true, 2, 1042_u32, 29, 28);
    let observer_second = encoder.project(&snapshot, View::Observer).unwrap();
    let mut stream = BodyStream::new(ENTITY);
    stream.create_arrived();
    let baseline = encoder.queue_full(&mut stream, &idle).unwrap();
    stream.arrived(baseline.last);
    let initial = encoder
        .queue_delta(&mut stream, &idle, DeltaKind::InitialOwner(1001), 16)
        .unwrap()
        .unwrap();
    stream.sent(initial.last);
    stream.arrived(initial.last);

    // Python owner_delta and chunk vectors from the same minimal 0254 layout.
    let intro = ChangeKey::VolleyIntroduction(RIFLE, VOLLEY);
    let key = ChangeKey::Variable(RIFLE, AMMO);
    for (frame, state, bits, bytes, ammo, introduced, dropped) in [
        (
            1031,
            &first,
            137,
            "06000050e60e08105980e2811c0082ec0000",
            30,
            true,
            false,
        ),
        (
            1032,
            &stopped,
            137,
            "08000050e61008105980d2810c0882ec0000",
            29,
            false,
            true,
        ),
        (
            1042,
            &second,
            137,
            "08000450e62408105980d2811c0084ec0000",
            29,
            true,
            true,
        ),
        (
            1043,
            &second,
            137,
            "08000850e62608105980d2811c0884ec0000",
            29,
            true,
            false,
        ),
        (
            1044,
            &second,
            114,
            "0e0000e0e42808b45880c201d90100",
            28,
            false,
            false,
        ),
        (
            1050,
            &ended,
            137,
            "10000050e63408105980b2810c0086ec0000",
            27,
            true,
            false,
        ),
    ] {
        let chunk = encoder
            .queue_delta(&mut stream, state, DeltaKind::Correction(frame), 16)
            .unwrap()
            .unwrap();
        check(chunk.update.chunk.as_ref().unwrap(), bits, bytes);
        let sent = stream.sent(chunk.last).unwrap();
        assert_eq!(sent.changes.contains(&intro), introduced);
        assert!(sent.changes.contains(&key));
        assert_eq!(
            sent.snapshot.instances[&RIFLE].variables.values[&AMMO],
            Value::Integer(ammo)
        );
        assert!(stream.sent(chunk.last).is_none());
        if dropped {
            let lost = stream.lost(chunk.last);
            assert!(!lost.retry);
            assert_eq!(lost.owner_report, Some(false));
        } else {
            assert!(stream.arrived(chunk.last).advanced);
        }
        assert!(!stream.touched().contains(&intro));
    }

    // A clip refilled during the volley ends on the count it started from. The client
    // counted down by itself, so that count still has to be written.
    let mut stream = BodyStream::new(ENTITY);
    stream.create_arrived();
    let baseline = encoder.queue_full(&mut stream, &idle).unwrap();
    stream.arrived(baseline.last);
    let initial = encoder
        .queue_delta(&mut stream, &idle, DeltaKind::InitialOwner(1001), 16)
        .unwrap()
        .unwrap();
    stream.sent(initial.last);
    stream.arrived(initial.last);
    for (frame, state) in [(1031, &first), (1032, &refilled)] {
        let chunk = encoder
            .queue_delta(&mut stream, state, DeltaKind::Correction(frame), 16)
            .unwrap()
            .unwrap();
        let sent = stream.sent(chunk.last).unwrap();
        assert!(sent.changes.contains(&key), "frame {frame}");
        assert_eq!(
            sent.snapshot.instances[&RIFLE].variables.values[&AMMO],
            Value::Integer(30)
        );
        stream.arrived(chunk.last);
    }

    let mut stream = BodyStream::new(ENTITY);
    stream.create_arrived();
    let baseline = encoder.queue_full(&mut stream, &observer_idle).unwrap();
    stream.arrived(baseline.last);
    let delta = encoder
        .queue_delta(
            &mut stream,
            &observer_second,
            DeltaKind::Observer { resend: false },
            16,
        )
        .unwrap()
        .unwrap();
    check(
        delta.update.chunk.as_ref().unwrap(),
        78,
        "040000a08205281c9c00",
    );
}

#[test]
fn observer_delta_removes_an_instance_introduced_by_an_unacknowledged_chunk() {
    use super::identity_test_reader::IdentityReader;
    let (graphs, snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    let mut stream = BodyStream::new(ENTITY);
    let baseline = encoder.queue_full(&mut stream, &observer).unwrap();
    let mut reader = IdentityReader::default();
    reader
        .apply(baseline.update.chunk.as_ref().unwrap(), true, false)
        .unwrap();
    stream.create_arrived();
    stream.arrived(baseline.last);
    let mut temporary = observer.clone();
    temporary
        .instances
        .insert(3, temporary.instances[&2].clone());
    let kind = DeltaKind::Observer { resend: false };
    let created = encoder
        .queue_delta(&mut stream, &temporary, kind, 16)
        .unwrap()
        .unwrap();
    check(
        created.update.chunk.as_ref().unwrap(),
        92,
        "040000808371058002040000",
    );
    stream.sent(created.last);
    stream.lost(created.last);
    let removed = encoder
        .queue_delta(&mut stream, &observer, kind, 16)
        .unwrap()
        .unwrap();
    check(removed.update.chunk.as_ref().unwrap(), 52, "04000400810900");
    reader
        .apply(removed.update.chunk.as_ref().unwrap(), false, false)
        .unwrap();
    assert!(reader.was_removed(3));
    reader.verify(&snapshot, &graphs);
    stream.arrived(removed.last);
    assert!(
        encoder
            .queue_delta(&mut stream, &observer, kind, 16)
            .unwrap()
            .is_none()
    );
}

#[test]
fn wire_identity_accepts_cumulative_descriptor_repetition_and_rejects_conflict() {
    use super::identity_test_reader::{IdentityError, IdentityReader};
    let (graphs, snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    let mut stream = BodyStream::new(ENTITY);
    let baseline = encoder.queue_full(&mut stream, &observer).unwrap();
    stream.create_arrived();
    let mut reader = IdentityReader::default();
    reader
        .apply(baseline.update.chunk.as_ref().unwrap(), true, false)
        .unwrap();
    let mut fresh_after_baseline = reader.clone();
    stream.arrived(baseline.last);
    let mut with_child = observer.clone();
    with_child
        .instances
        .insert(3, with_child.instances[&2].clone());
    let kind = DeltaKind::Observer { resend: false };
    let first = encoder
        .queue_delta(&mut stream, &with_child, kind, 16)
        .unwrap()
        .unwrap();
    stream.sent(first.last);
    // The packet arrives but its acknowledgement is lost.
    reader
        .apply(first.update.chunk.as_ref().unwrap(), false, false)
        .unwrap();
    assert!(!stream.lost(first.last).retry);
    let repeated = encoder
        .queue_delta(&mut stream, &with_child, kind, 16)
        .unwrap()
        .unwrap();
    reader
        .apply(repeated.update.chunk.as_ref().unwrap(), false, false)
        .unwrap();
    fresh_after_baseline
        .apply(repeated.update.chunk.as_ref().unwrap(), false, false)
        .unwrap();
    let mut expected = snapshot.clone();
    expected.instances.insert(3, expected.instances[&2].clone());
    reader.verify(&expected, &graphs);
    fresh_after_baseline.verify(&expected, &graphs);

    let mut conflicting = with_child.clone();
    std::sync::Arc::make_mut(conflicting.instances.get_mut(&3).unwrap()).graph = 42;
    let conflict = encoder
        .queue_delta(&mut stream, &conflicting, kind, 16)
        .unwrap()
        .unwrap();
    assert_eq!(
        reader.apply(conflict.update.chunk.as_ref().unwrap(), false, false),
        Err(IdentityError::ConflictingDescriptor(3))
    );
}

#[test]
fn wire_identity_rejects_gapped_delta_before_mutating_and_accepts_covering_delta() {
    use super::identity_test_reader::{IdentityError, IdentityReader};
    let (graphs, snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    let kind = DeltaKind::Observer { resend: false };

    let mut gapped_stream = BodyStream::new(ENTITY);
    let baseline = encoder.queue_full(&mut gapped_stream, &observer).unwrap();
    gapped_stream.create_arrived();
    gapped_stream.arrived(baseline.last);

    let mut reader = IdentityReader::default();
    reader
        .apply(baseline.update.chunk.as_ref().unwrap(), true, false)
        .unwrap();
    let baseline_state = reader.clone();

    let mut with_three = observer.clone();
    with_three
        .instances
        .insert(3, with_three.instances[&2].clone());
    let first = encoder
        .queue_delta(&mut gapped_stream, &with_three, kind, 16)
        .unwrap()
        .unwrap();
    gapped_stream.arrived(first.last);

    let mut with_four = with_three.clone();
    with_four
        .instances
        .insert(4, with_four.instances[&2].clone());
    let gapped = encoder
        .queue_delta(&mut gapped_stream, &with_four, kind, 16)
        .unwrap()
        .unwrap();
    assert_eq!(
        reader.apply(gapped.update.chunk.as_ref().unwrap(), false, false),
        Err(IdentityError::OutOfSequence {
            first: 3,
            applied: 1,
        })
    );
    assert_eq!(reader, baseline_state);

    let mut covering_stream = BodyStream::new(ENTITY);
    let covering_baseline = encoder.queue_full(&mut covering_stream, &observer).unwrap();
    covering_stream.create_arrived();
    covering_stream.arrived(covering_baseline.last);
    let lost_first = encoder
        .queue_delta(&mut covering_stream, &with_three, kind, 16)
        .unwrap()
        .unwrap();
    covering_stream.sent(lost_first.last);
    covering_stream.lost(lost_first.last);
    let covering = encoder
        .queue_delta(&mut covering_stream, &with_four, kind, 16)
        .unwrap()
        .unwrap();
    reader
        .apply(covering.update.chunk.as_ref().unwrap(), false, false)
        .unwrap();

    let mut expected = snapshot.clone();
    expected.instances.insert(3, expected.instances[&2].clone());
    expected.instances.insert(4, expected.instances[&2].clone());
    reader.verify(&expected, &graphs);
}

#[test]
fn owner_timer_replacement_preserves_signed_time_steps_and_fifo_ties() {
    let (graphs, snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut owner = encoder.project(&snapshot, View::Owner).unwrap();
    std::sync::Arc::make_mut(owner.instances.get_mut(&1).unwrap())
        .states
        .clear();
    let mut stream = BodyStream::new(ENTITY);
    let baseline = encoder.queue_full(&mut stream, &owner).unwrap();
    stream.create_arrived();
    stream.arrived(baseline.last);
    std::sync::Arc::make_mut(owner.instances.get_mut(&1).unwrap()).events = vec![
        ProjectedEvent {
            due_ms: 16000,
            raw_state: 0,
            finish: false,
            parameter: 1,
        },
        ProjectedEvent {
            due_ms: 16004,
            raw_state: 1,
            finish: false,
            parameter: 0,
        },
        ProjectedEvent {
            due_ms: 16004,
            raw_state: 2,
            finish: true,
            parameter: 1,
        },
        ProjectedEvent {
            due_ms: 15992,
            raw_state: 3,
            finish: false,
            parameter: 7,
        },
    ];
    let delta = encoder
        .queue_delta(&mut stream, &owner, DeltaKind::InitialOwner(1000), 16)
        .unwrap()
        .unwrap();
    check(
        delta.update.chunk.as_ref().unwrap(),
        163,
        "040000f0a7d007780189b801022084860894130300",
    );
}
