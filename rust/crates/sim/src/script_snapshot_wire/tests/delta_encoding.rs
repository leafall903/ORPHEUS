use super::*;

#[test]
fn persistent_receive_projects_sender_for_owner_and_observer() {
    use crate::bits::BitReader;

    let (graphs, mut snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let codec = codecs.codec("STUStatescriptStateGameMessageEntry").unwrap();
    for sender in [
        0,
        0x1000_0101,
        0x8000_0101,
        0xa000_0101,
        0xa000_0303,
        0xffff_ffff,
    ] {
        snapshot
            .instances
            .get_mut(&1)
            .unwrap()
            .states
            .get_mut(&3)
            .unwrap()
            .kind = StateKind::PersistentReceive { sender };
        for view in [View::Owner, View::Observer] {
            let mut projected = encoder.project(&snapshot, view).unwrap();
            std::sync::Arc::make_mut(projected.instances.get_mut(&1).unwrap()).source_entity =
                Some(0xa000_0101);
            projected.map_entity_references(|id| (id == 0xa000_0101).then_some(0x8000_0202));
            assert_eq!(projected.instances[&1].source_entity, Some(0x8000_0202));
            let state = &projected.instances[&1].states[&3];
            let mode = match view {
                View::Owner => PayloadMode::Owner {
                    full: true,
                    frame_time: 0,
                    frame_ms: 16,
                },
                View::Observer => PayloadMode::Remote { full: true },
            };
            let bytes = state.encode_payload(codec, mode).unwrap();
            let mut bits = BitReader::new(bytes.as_bytes());
            if view == View::Owner {
                let mapped = if sender == 0xa000_0101 {
                    0x8000_0202
                } else {
                    sender
                };
                let valid = crate::script_expr::valid_entity(mapped) && mapped & 0x8000_0000 != 0;
                assert_eq!(bits.bit().unwrap(), valid);
                if valid {
                    assert_eq!(bits.bit().unwrap(), mapped & 0x2000_0000 != 0);
                    assert_eq!(bits.var_b().unwrap(), mapped & 0x1fff_ffff);
                }
            }
            assert!(!bits.bit().unwrap());
        }
    }
}

#[test]
fn projected_self_send_matches_ordinary_send_wire_lifecycle() {
    use crate::script_init::{ABORT_PLUG, Component};
    use std::sync::Arc;

    const SEND_CLASS: &str = "STU_38EE1100";
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-projected-message-topics-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let topic = &input["topic"];
    let abort = &input["abort_message"];
    let abort_id = crate::script_graph::asset_guid(abort).unwrap();
    let sender_graph = u32::try_from(input["sender_graph"].as_u64().unwrap()).unwrap();
    let receiver_graph = u32::try_from(input["receiver_graph"].as_u64().unwrap()).unwrap();
    let parameter = &input["parameters"][0];
    let parameter_id = parameter["id"].as_str().unwrap();
    let parameter_variable = parameter["variable"].as_u64().unwrap();

    let mut registry: Json = serde_json::from_str(CODECS).unwrap();
    registry["classes"]["38EE1100"] = json!({
        "name":SEND_CLASS,"codec":"send","stec":false,"status":"VERIFIED","layout":[]
    });
    let codecs = CodecTable::from_json(&registry.to_string()).unwrap();

    let capture = |projected| {
        let fields = if projected {
            json!({
                "m_gameMessage":{"m_gameMessage":topic},
                "m_target":{"$":"STU_9B213168","m_targets":{"$":"STU_B5A0CAF0"}},
                "m_67FD6A60":1,
                "m_params":[{"m_B5051BCE":parameter_id,"m_value":{"$":"UnevaluatedWireOperand"}}]
            })
        } else {
            json!({})
        };
        let mut send = node(1, SEND_CLASS, Some(0), fields);
        send["remote"] = json!(0);
        let sender = graph(
            sender_graph,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({
                        "m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"]]}
                    }),
                ),
                send,
                node(
                    2,
                    "STUStatescriptEntryGameMessage",
                    None,
                    json!({
                        "m_gameMessage":{"m_gameMessage":abort},
                        "m_outPlug":{"$":"Plug","links":[[1,ABORT_PLUG]]}
                    }),
                ),
            ],
            json!([1]),
            json!([0, 2]),
            json!([1]),
            json!([]),
        );
        let mut receiver = node(
            0,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage":{"m_gameMessage":topic},
                "m_outPlug":{"$":"Plug","links":[]},
                "m_params":[{"m_B5051BCE":parameter_id,"m_out_Var":{
                    "$":"STUConfigVarDynamic","m_identifier":parameter_variable,"m_60DB8F99":true
                }}]
            }),
        );
        receiver["client_only"] = json!(true);
        let receiver = graph(
            receiver_graph,
            vec![receiver],
            json!([]),
            json!([0]),
            json!([]),
            json!([]),
        );
        let mut bundle = json!({"version":1,"graphs":[sender,receiver],"bodies":{},"missing":[]});
        if projected {
            bundle["runtime_state_metadata"] = json!({"projected_message_topics":[topic]});
        }
        let graphs =
            Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
        let mut component = Component::start(
            Arc::clone(&graphs),
            ENTITY,
            Variables::new(),
            vec![Root::new(1, sender_graph)],
            0,
            &mut EmptyWorld,
            MAX_INIT_WORK,
        )
        .unwrap();
        let active = component.snapshot().unwrap().clone();
        assert!(active.initialization_complete(), "{:?}", active.diagnostics);
        let state = &active.instances[&1].states[&0];
        assert!(state.active);
        assert_eq!(
            state.kind,
            if projected {
                StateKind::ProjectedSelfSend
            } else {
                StateKind::SendMessage
            }
        );
        assert_eq!(
            component
                .queue_message(1, abort_id, Variables::new())
                .unwrap(),
            1
        );
        component.run_now(&mut EmptyWorld).unwrap();
        let retired = component.snapshot().unwrap();
        assert!(
            retired.initialization_complete(),
            "{:?}",
            retired.diagnostics
        );
        let encoder = SnapshotEncoder::new(&graphs, &codecs);
        [
            (View::Owner, DeltaKind::Correction(1)),
            (View::Observer, DeltaKind::Observer { resend: false }),
        ]
        .map(|(view, kind)| {
            let before = encoder.project(&active, view).unwrap();
            assert!(before.instances[&1].states[&0].payload.is_empty());
            let after = encoder.project_next(retired, &before).unwrap();
            assert!(after.instances[&1].states.is_empty());
            let delta = encoder
                .differences(&before, &after, &BTreeSet::new(), &BTreeSet::from([1]))
                .unwrap();
            assert!(delta.keys.contains(&ChangeKey::State(1, 0)));
            (
                encoder.full(&before).unwrap(),
                encoder.delta_frame(&after, &delta, kind, 16).unwrap(),
            )
        })
    };

    for ((on, off), (control_on, control_off)) in capture(true).into_iter().zip(capture(false)) {
        for (actual, control) in [(on, control_on), (off, control_off)] {
            assert_eq!(actual.bit_len(), control.bit_len());
            assert_eq!(actual.as_bytes(), control.as_bytes());
        }
    }
}

#[test]
fn runtime_class_metadata_preserves_owner_and_observer_wire_format() {
    const PLAIN: &str = "SyntheticRuntimePlain";
    const CLIENT: &str = "SyntheticClientState";

    let bundle = |mapped| {
        let mut starts = vec![json!([1, "m_beginPlug"])];
        if mapped {
            starts.push(json!([2, "m_beginPlug"]));
        }
        let mut root = graph(
            42,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({
                        "m_outPlug":{"$":"Plug","links":starts}
                    }),
                ),
                node(
                    1,
                    if mapped { PLAIN } else { "STUStatescriptState" },
                    Some(0),
                    json!({}),
                ),
                node(2, CLIENT, Some(1), json!({})),
            ],
            json!([1, 2]),
            json!([0]),
            json!([1, 2]),
            json!([]),
        );
        root["nodes"][1]["remote"] = json!(0);
        root["nodes"][2]["remote"] = json!(1);
        let mut data = json!({"version":1,"graphs":[root],"bodies":{},"missing":[]});
        if mapped {
            data["runtime_state_metadata"] = json!({
                "plain_classes":[PLAIN],
                "client_states":[{"graph":42,"state":1,"rid":2,"class":CLIENT}]
            });
        }
        GraphStore::from_json(&serde_json::to_vec(&data).unwrap()).unwrap()
    };
    let builtin = bundle(false);
    let mapped = bundle(true);
    let start = |graphs| {
        initialize(
            graphs,
            ENTITY,
            Variables::new(),
            vec![Root::new(1, 42)],
            &mut EmptyWorld,
            MAX_INIT_WORK,
        )
        .unwrap()
    };
    let builtin_snapshot = start(&builtin);
    let mapped_snapshot = start(&mapped);
    assert!(
        mapped_snapshot.initialization_complete(),
        "{:?}",
        mapped_snapshot.diagnostics
    );
    assert!(mapped_snapshot.instances[&1].states[&0].active);
    assert!(!mapped_snapshot.instances[&1].states.contains_key(&1));

    let mapped_graph = mapped.graph(42).unwrap();
    let builtin_graph = builtin.graph(42).unwrap();
    assert_eq!(
        mapped_graph.owner_positions(),
        builtin_graph.owner_positions()
    );
    assert_eq!(
        mapped_graph.remote_positions(),
        builtin_graph.remote_positions()
    );
    assert_eq!(mapped_graph.owner_positions(), [1, 2]);
    assert_eq!(mapped_graph.remote_positions(), [1, 2]);
    assert_eq!(mapped_graph.state(0).unwrap().class, PLAIN);
    assert_eq!(mapped_graph.state(1).unwrap().class, CLIENT);

    let mut registry: Json = serde_json::from_str(CODECS).unwrap();
    registry["classes"]["F3410001"] = json!({
        "name":PLAIN,"codec":"none","stec":false,"status":"VERIFIED","layout":[]
    });
    let codecs = CodecTable::from_json(&registry.to_string()).unwrap();
    let builtin_encoder = SnapshotEncoder::new(&builtin, &codecs);
    let mapped_encoder = SnapshotEncoder::new(&mapped, &codecs);
    let original_codecs = CodecTable::from_json(CODECS).unwrap();
    let unmapped_encoder = SnapshotEncoder::new(&mapped, &original_codecs);
    for view in [View::Owner, View::Observer] {
        let baseline = builtin_encoder
            .full(&builtin_encoder.project(&builtin_snapshot, view).unwrap())
            .unwrap();
        let projected = mapped_encoder.project(&mapped_snapshot, view).unwrap();
        assert_eq!(
            projected.instances[&1]
                .states
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [0]
        );
        let encoded = mapped_encoder.full(&projected).unwrap();
        assert_eq!(encoded.bit_len(), baseline.bit_len());
        assert_eq!(encoded.as_bytes(), baseline.as_bytes());
        assert!(matches!(
            unmapped_encoder.project(&mapped_snapshot, view),
            Err(SnapshotError::UnsupportedState { class, .. }) if class == PLAIN
        ));
        // A normal-policy (reference production) snapshot omits the
        // writerless state and still projects the instance; it must never
        // serialize an unverified payload for it. In this fixture the
        // writerless state is the only projected entry, so the state table
        // comes back empty while the instance itself survives.
        let mut relaxed = mapped_snapshot.clone();
        relaxed.strict = false;
        let projected = unmapped_encoder.project(&relaxed, view).unwrap();
        assert!(
            projected.instances.contains_key(&1),
            "the instance must still project"
        );
        assert!(
            projected.instances[&1].states.is_empty(),
            "the writerless state must be omitted, not projected with an unverified payload: {:?}",
            projected.instances[&1].states.keys().collect::<Vec<_>>()
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the separately prepared 104319 Junkenstein runtime"]
fn mission_notifications_include_authored_entity_inputs() {
    use crate::game_content::{JUNKENSTEIN_MAP, JunkensteinCard};
    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let card = JunkensteinCard::from_index(0x3c).unwrap();
    let map = maps
        .game_map(
            JUNKENSTEIN_MAP,
            card.mode,
            "Junkenstein's Revenge",
            false,
            &[4, 0],
        )
        .unwrap();
    let scene = assets.prepare_junkenstein(map, card, 0).unwrap();
    let snapshot = scene.encounter_snapshot().unwrap();
    let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
    let encoder = SnapshotEncoder::new(assets.graphs(), &codecs);
    let projected = encoder.mission_notifications(snapshot).unwrap().unwrap();
    for variable in [6751, 8439] {
        assert_eq!(
            projected.variables.values.get(&variable),
            snapshot.variables.get(&variable)
        );
        assert!(projected.variables.values.contains_key(&variable));
    }
    let graph = assets.graphs().graph(0x1188).unwrap();
    for variable in projected.variables.values.keys() {
        assert!(
            graph
                .sync_vars
                .iter()
                .any(|var| var.0 == Some(*variable) && var.1 == 1)
        );
    }
    let mut states_only = projected.clone();
    states_only.variables = ProjectedVariables::default();
    let initial = encoder.mounted_delta(None, &projected).unwrap().unwrap();
    let without_inputs = encoder.mounted_delta(None, &states_only).unwrap().unwrap();
    assert_ne!(
        (initial.bit_len(), initial.as_bytes()),
        (without_inputs.bit_len(), without_inputs.as_bytes())
    );
    assert!(
        encoder
            .mounted_delta(Some(&projected), &projected)
            .unwrap()
            .is_none()
    );
    let mut changed = projected.clone();
    changed.variables.values.insert(6751, Value::Asset(1));
    assert!(
        encoder
            .mounted_delta(Some(&projected), &changed)
            .unwrap()
            .is_some()
    );
}

#[test]
fn baseline_matches_python_for_both_views_and_enters_the_acknowledged_stream() {
    let (graphs, snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let owner = encoder.project(&snapshot, View::Owner).unwrap();
    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    assert_eq!(owner.entity(), ENTITY);
    assert_eq!(owner.instance_count(), 2);
    assert_eq!(owner.instances[&2].parent, Some((1, 1)));
    assert_eq!(
        owner.variables.values.keys().copied().collect::<Vec<_>>(),
        [7, 55]
    );
    assert_eq!(
        owner.instances[&1]
            .variables
            .values
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [100, 200, 300]
    );
    assert!(owner.instances[&1].states.contains_key(&2));
    assert!(!observer.instances[&1].states.contains_key(&2));

    check(
        &encoder.full(&owner).unwrap(),
        250,
        "081500102b00142000e820031610e246e8012811840cc5128000006040000000",
    );
    check(
        &encoder.full(&observer).unwrap(),
        257,
        "081500102b00142000e820031610e246e8012811840cc512800000604000f83b00",
    );
    let mut stream = BodyStream::new(ENTITY);
    let chunk = encoder.queue_full(&mut stream, &owner).unwrap();
    assert_eq!(chunk.update.entity, ENTITY);
    assert!(chunk.resend);
    assert!(!stream.ready_to_send(chunk.last));
    assert!(stream.base().is_none());
    check(
        chunk.update.chunk.as_ref().unwrap(),
        286,
        "000004a08f500100b102400102800e326001216e841e801241c8502c0108000006040000",
    );
    stream.create_arrived();
    assert!(stream.ready_to_send(chunk.last));
    assert!(stream.arrived(chunk.last).advanced);
    let (_, base) = stream.base().unwrap();
    assert_eq!(base.view(), View::Owner);
    assert!(base.instances.values().all(|item| item.states.is_empty()));
    assert!(!owner.instances[&1].states.is_empty());
}

#[test]
fn wire_identity_tracks_child_replacement_and_retirement_in_both_views() {
    use super::identity_test_reader::{IdentityError, IdentityReader};
    let (graphs, mut snapshot) = fixture();
    snapshot.variables.clear();
    snapshot.bindings.clear();
    snapshot.resolved_bindings.clear();
    for instance in snapshot.instances.values_mut() {
        instance.states.clear();
        instance.variables.clear();
    }
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    for view in [View::Owner, View::Observer] {
        let mut current = snapshot.clone();
        let projected = encoder.project(&current, view).unwrap().without_events();
        let mut stream = BodyStream::new(ENTITY);
        let baseline = encoder.queue_full(&mut stream, &projected).unwrap();
        stream.create_arrived();
        let mut reader = IdentityReader::default();
        reader
            .apply(
                baseline.update.chunk.as_ref().unwrap(),
                true,
                view == View::Owner,
            )
            .unwrap();
        reader.verify(&current, &graphs);
        assert!(stream.arrived(baseline.last).advanced);

        let child = current.instances.shift_remove(&2).unwrap();
        current.instances.insert(3, child.clone());
        let next = encoder
            .project_next(&current, &projected)
            .unwrap()
            .without_events();
        let kind = match view {
            View::Owner => DeltaKind::InitialOwner(100),
            View::Observer => DeltaKind::Observer { resend: true },
        };
        let chunk = encoder
            .queue_delta(&mut stream, &next, kind, 16)
            .unwrap()
            .unwrap();
        stream.sent(chunk.last);
        assert!(stream.lost(chunk.last).retry);
        reader
            .apply(
                chunk.update.chunk.as_ref().unwrap(),
                false,
                view == View::Owner,
            )
            .unwrap();
        reader.verify(&current, &graphs);
        assert!(reader.was_removed(2));
        assert!(stream.arrived(chunk.last).advanced);

        current.instances.shift_remove(&3).unwrap();
        let next = encoder
            .project_next(&current, &projected)
            .unwrap()
            .without_events();
        let kind = match view {
            View::Owner => DeltaKind::Correction(116),
            View::Observer => DeltaKind::Observer { resend: true },
        };
        let chunk = encoder
            .queue_delta(&mut stream, &next, kind, 16)
            .unwrap()
            .unwrap();
        reader
            .apply(
                chunk.update.chunk.as_ref().unwrap(),
                false,
                view == View::Owner,
            )
            .unwrap();
        reader.verify(&current, &graphs);
        assert!(reader.was_removed(3));
        assert!(stream.arrived(chunk.last).advanced);

        // A forged snapshot reusing a retired ID must not be accepted by the reader.
        current.instances.insert(2, child);
        let next = encoder
            .project_next(&current, &projected)
            .unwrap()
            .without_events();
        let kind = match view {
            View::Owner => DeltaKind::Correction(132),
            View::Observer => DeltaKind::Observer { resend: true },
        };
        let chunk = encoder
            .queue_delta(&mut stream, &next, kind, 16)
            .unwrap()
            .unwrap();
        assert_eq!(
            reader.apply(
                chunk.update.chunk.as_ref().unwrap(),
                false,
                view == View::Owner,
            ),
            Err(IdentityError::ReintroducedRemoved(2))
        );
    }
}

#[test]
fn owner_frames_withhold_switches_polled_on_natives_the_client_may_answer_differently() {
    let untrusted = json!({"$":"STU_E95A9C77","m_EE729DCB":0});
    let fixture = graph(
        42,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"],[2,"m_beginPlug"],
                        [3,"m_beginPlug"],[4,"m_beginPlug"]],"m_FF3DAF1E":[]}
                }),
            ),
            node(
                1,
                "STUStatescriptStateBooleanSwitch",
                Some(0),
                json!({
                    "m_condition":untrusted,
                    "m_falseSubgraphPlug":{"$":"Plug","links":[[5,"m_beginPlug"]],
                        "m_FF3DAF1E":[4]}
                }),
            ),
            node(
                2,
                "STUStatescriptStateBooleanSwitch",
                Some(1),
                json!({"m_condition":{"$":"STU_4A101787","m_EE729DCB":0}}),
            ),
            node(
                3,
                "STUStatescriptStateBooleanSwitch",
                Some(2),
                json!({
                    "m_condition":{"$":"STUConfigVarDynamic","m_identifier":100,
                        "m_60DB8F99":false}
                }),
            ),
            node(4, "STU_DEBD057B", Some(3), json!({"m_262AE982":untrusted})),
            node(5, "STUStatescriptState", Some(4), json!({})),
        ],
        json!([1, 2, 3, 4, 5]),
        json!([0]),
        json!([1]),
        json!([]),
    );
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version":1, "graphs":[fixture], "bodies":{}, "missing":[]
        }))
        .unwrap(),
    )
    .unwrap();
    let snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::new(),
        vec![Root::new(1, 42)],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    let states = &snapshot.instances[&1].states;
    assert!(states.values().all(|state| state.active));
    let flagged: Vec<_> = (0..5)
        .map(|raw| states[&raw].reads_untrusted_native())
        .collect();
    assert_eq!(flagged, [true, false, false, true, false]);
    let mut raw: Json = serde_json::from_str(CODECS).unwrap();
    raw["classes"]["DEBD057B"] = json!({
        "name":"STU_DEBD057B","codec":"none","stec":false,"status":"VERIFIED","layout":[]
    });
    let codecs = CodecTable::from_json(&raw.to_string()).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    // The live subgraph of a withheld switch is still sent.
    let owner = encoder.project(&snapshot, View::Owner).unwrap();
    assert_eq!(owner.instance_states(1), Some(BTreeSet::from([1, 2, 4])));
    // Observer frames carry every remote state that is on.
    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    assert_eq!(observer.instance_states(1), Some(BTreeSet::from([0])));
}

#[test]
fn a_switch_withheld_once_stays_off_owner_frames_after_it_begins_again() {
    use crate::script_init::Component;
    use std::sync::Arc;

    let variable = json!({"$":"STUConfigVarDynamic","m_identifier":100,"m_60DB8F99":false});
    let message = |position, message: &str, input, params: Json| {
        node(
            position,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage":{"m_gameMessage":message},
                "m_params":params,
                "m_outPlug":{"$":"Plug","links":[[1,input]],"m_FF3DAF1E":[]}
            }),
        )
    };
    // The native answers only while the variable is unset.
    let fixture = graph(
        42,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"]],"m_FF3DAF1E":[]}}),
            ),
            node(
                1,
                "STUStatescriptStateBooleanSwitch",
                Some(0),
                json!({
                    "m_condition":{
                        "$":"STU_91EFD5B1",
                        "m_value":variable,
                        "m_default":{"$":"STU_E95A9C77","m_EE729DCB":0},
                    }
                }),
            ),
            message(2, "0x0240000000000001", "m_F198FD3A", json!([])),
            message(
                3,
                "0x0240000000000002",
                "m_beginPlug",
                json!([{"m_B5051BCE":"0x0A40000000000004","m_out_Var":variable}]),
            ),
        ],
        json!([1]),
        json!([0, 2, 3]),
        json!([1]),
        json!([]),
    );
    let graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version":1, "graphs":[fixture], "bodies":{}, "missing":[]
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let mut component = Component::start(
        Arc::clone(&graphs),
        ENTITY,
        Variables::new(),
        vec![Root::new(1, 42)],
        0,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let switch = |component: &Component| {
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "{:?}",
            snapshot.diagnostics
        );
        let state = &snapshot.instances[&1].states[&0];
        let owner = encoder.project(snapshot, View::Owner).unwrap();
        (
            state.active,
            state.activation,
            state.kind,
            state.reads_untrusted_native(),
            owner.instance_states(1).unwrap().contains(&0),
        )
    };
    assert_eq!(
        switch(&component),
        (true, 1, StateKind::BooleanSwitch(false), true, false)
    );
    for (guid, expected) in [
        (
            0x0240_0000_0000_0001,
            (false, 1, StateKind::BooleanSwitch(false), true, false),
        ),
        // Like the reference's per-instance record, the flag survives
        // the end, although this activation reads only the variable.
        (
            0x0240_0000_0000_0002,
            (true, 2, StateKind::BooleanSwitch(true), true, false),
        ),
    ] {
        let parameter = Variables::from([(4, Value::Bool(true))]);
        assert_eq!(component.queue_message(1, guid, parameter).unwrap(), 1);
        component.run_now(&mut EmptyWorld).unwrap();
        assert_eq!(switch(&component), expected);
    }
}

#[test]
fn unavailable_authored_observation_does_not_block_snapshot_projection() {
    use crate::script_init::{Component, World};
    use std::sync::Arc;

    const GRAPH: u32 = 123;
    const TARGET: u32 = 91;
    const TARGET_VARIABLE: u32 = 17;
    const OUTPUT: u32 = 18;
    const POSITION: [f64; 3] = [3.0, 2.0, 1.0];

    struct PositionWorld(Option<[f64; 3]>);

    impl World for PositionWorld {
        fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
            assert_eq!(entity, TARGET);
            self.0
        }
    }

    let variable = |id| json!({"$":"STUConfigVarDynamic","m_identifier":id,"m_60DB8F99":true});
    let mut observe = node(
        1,
        "SyntheticObservePosition",
        Some(0),
        json!({
            "value":{"$":"EntityPosition","entity":variable(TARGET_VARIABLE)},
            "output":variable(OUTPUT)
        }),
    );
    observe["server_only"] = json!(true);
    observe["state_behavior"] = json!("observe");
    let body = graph(
        GRAPH,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"],[2,"m_beginPlug"]]}}),
            ),
            observe,
            node(2, "STUStatescriptState", Some(1), json!({})),
        ],
        json!([1, 2]),
        json!([0]),
        json!([2]),
        json!([]),
    );
    let graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version":1, "graphs":[body], "bodies":{}, "missing":[]
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let mut world = PositionWorld(None);
    let mut component = Component::start(
        Arc::clone(&graphs),
        ENTITY,
        Variables::from([
            (TARGET_VARIABLE, Value::Entity(TARGET)),
            (OUTPUT, Value::Vector([0.0; 3])),
        ]),
        vec![Root::new(1, GRAPH)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);

    for (frame, available, expected) in [(1, None, [0.0; 3]), (2, Some(POSITION), POSITION)] {
        world.0 = available;
        component.advance_frame(frame, &mut world).unwrap();
        let snapshot = component.snapshot().unwrap();
        assert_eq!(snapshot.diagnostics.len(), 1);
        let diagnostic = &snapshot.diagnostics[0];
        assert_eq!(diagnostic.site.node, Some(1));
        assert_eq!(diagnostic.issue, Issue::ObservationUnavailable);
        assert!(snapshot.initialization_complete());

        for view in [View::Owner, View::Observer] {
            let projected = encoder
                .project(snapshot, view)
                .expect("transient authored observation should not block projection");
            assert_eq!(projected.variables.values[&OUTPUT], Value::Vector(expected));
            assert!(projected.instances[&1].states.contains_key(&1));
            assert!(!projected.instances[&1].states.contains_key(&0));
        }
    }
}

#[test]
fn unsupported_active_states_and_initialization_diagnostics_are_explicit() {
    let (graphs, mut snapshot) = fixture();
    let mut raw: Json = serde_json::from_str(CODECS).unwrap();
    raw["classes"].as_object_mut().unwrap().remove("12340001");
    let codecs = CodecTable::from_json(&raw.to_string()).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    assert!(matches!(
        encoder.project(&snapshot, View::Owner),
        Err(SnapshotError::UnsupportedState {
            site: StateSite {
                instance: 1,
                graph: 42,
                state: 2
            },
            ..
        })
    ));
    assert!(encoder.project(&snapshot, View::Observer).is_ok());
    let first = Diagnostic {
        site: Site {
            entity: ENTITY,
            instance: 1,
            graph: 42,
            node: None,
        },
        issue: Issue::UnsupportedAction("fixture".into()),
        registration_rejected: false,
        server_only: false,
    };
    let last = Diagnostic {
        site: Site {
            entity: ENTITY,
            instance: 1,
            graph: 42,
            node: Some(7),
        },
        issue: Issue::UnsupportedState("later".into()),
        registration_rejected: true,
        server_only: false,
    };
    snapshot.diagnostics.extend([
        first.clone(),
        Diagnostic {
            server_only: true,
            ..first.clone()
        },
        Diagnostic {
            issue: Issue::ObservationUnavailable,
            ..first.clone()
        },
        last.clone(),
    ]);
    let error = encoder.project(&snapshot, View::Observer).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "body {ENTITY:08X} has 2 initialization diagnostics: \
             002A:-:UnsupportedAction(\"fixture\"), 002A:7:UnsupportedState(\"later\")"
        )
    );
    let SnapshotError::Incomplete {
        entity,
        diagnostics,
    } = error
    else {
        panic!("expected initialization diagnostics");
    };
    assert_eq!(entity, ENTITY);
    assert_eq!(diagnostics, [first, last]);
}

#[test]
fn stack_projection_rejects_missing_values_and_invalid_owner_binding_sources() {
    let (graphs, mut snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let baseline = encoder.project(&snapshot, View::Owner).unwrap();
    snapshot.bindings.insert((0, 55), vec![invalid_binding()]);
    for view in [View::Owner, View::Observer] {
        assert!(matches!(
            encoder.project(&snapshot, view),
            Err(SnapshotError::MissingBoundValue {
                owner: 0,
                variable: 55,
            })
        ));
    }
    snapshot
        .resolved_bindings
        .insert((0, 55), Value::Bool(true));
    assert!(matches!(
        encoder.project_next(&snapshot, &baseline),
        Err(SnapshotError::InvalidBinding {
            owner: 0,
            variable: 55,
            ..
        })
    ));
}

#[test]
fn unbound_maps_are_omitted_like_null_in_both_scopes_and_views() {
    let (graphs, mut snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    for owner in [0, 1] {
        for view in [View::Owner, View::Observer] {
            let mut full = |value| {
                set_variable(&mut snapshot, owner, 77, value);
                let projected = encoder.project(&snapshot, view).unwrap();
                let values = match owner {
                    0 => &projected.variables.values,
                    id => &projected.instances[&id].variables.values,
                };
                assert!(!values.contains_key(&77));
                let bits = encoder.full(&projected).unwrap();
                (bits.bit_len(), bits.as_bytes().to_vec())
            };
            let omitted = full(None);
            assert_eq!(full(Some(table())), omitted);
            assert_eq!(full(Some(Value::Null)), omitted);
        }
    }
}

#[test]
fn bound_maps_are_refused_before_their_bindings_are_checked() {
    let (graphs, mut snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    snapshot.bindings.insert((1, 77), vec![invalid_binding()]);
    set_variable(&mut snapshot, 1, 77, Some(Value::Null));
    snapshot.resolved_bindings.insert((1, 77), table());
    for view in [View::Owner, View::Observer] {
        let error = encoder.project(&snapshot, view).unwrap_err();
        assert!(matches!(
            error,
            SnapshotError::UnsupportedMap {
                owner: 1,
                variable: 77,
            }
        ));
        assert_eq!(
            error.to_string(),
            "variable 1:77 holds a map without a verified wire form"
        );
    }
}

#[test]
fn deltas_preserve_typed_variables_with_the_same_expression_truthiness() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-typed-delta-v1.json"
    ))
    .unwrap();
    let variable = contract["input"]["variable"].as_u64().unwrap() as u32;
    let (graphs, mut snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let parse = |raw: &Json| match raw {
        Json::Null => None,
        Json::Bool(value) => Some(Value::Bool(*value)),
        Json::Number(value) => Some(Value::Integer(value.as_i64().unwrap())),
        _ => panic!("unexpected fixture value: {raw}"),
    };
    for (view, kind) in [
        (View::Owner, DeltaKind::InitialOwner(1000)),
        (View::Observer, DeltaKind::Observer { resend: true }),
    ] {
        for transition in contract["input"]["transitions"].as_array().unwrap() {
            let before = parse(&transition["from"]);
            let after = parse(&transition["to"]);
            assert!(crate::script_expr::equal(
                before.as_ref().unwrap_or(&Value::Null),
                after.as_ref().unwrap_or(&Value::Null),
            ));
            set_variable(&mut snapshot, 1, variable, before);
            let mut stream = BodyStream::new(ENTITY);
            stream.create_arrived();
            let base = encoder
                .queue_full(&mut stream, &encoder.project(&snapshot, view).unwrap())
                .unwrap();
            assert!(stream.arrived(base.last).advanced);
            set_variable(&mut snapshot, 1, variable, after.clone());
            let next = encoder
                .project_next(&snapshot, stream.base().unwrap().1)
                .unwrap();
            let delta = encoder
                .queue_delta(&mut stream, &next, kind, 16)
                .unwrap()
                .unwrap();
            assert!(
                stream.touched().contains(&ChangeKey::Variable(1, variable)),
                "{transition}"
            );
            assert!(stream.arrived(delta.last).advanced);
            assert_eq!(
                stream
                    .base()
                    .unwrap()
                    .1
                    .instance_variables(1)
                    .unwrap()
                    .get(&variable),
                after.as_ref(),
            );
        }
    }
}

#[test]
fn a_variable_becoming_a_map_deltas_like_it_becoming_null() {
    let (graphs, mut snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut deltas = |view, kind, value| {
        set_variable(&mut snapshot, 1, 77, Some(Value::Integer(5)));
        let mut stream = BodyStream::new(ENTITY);
        let baseline = encoder
            .queue_full(&mut stream, &encoder.project(&snapshot, view).unwrap())
            .unwrap();
        stream.create_arrived();
        stream.arrived(baseline.last);
        set_variable(&mut snapshot, 1, 77, Some(value));
        let next = encoder.project(&snapshot, view).unwrap();
        let chunk = encoder
            .queue_delta(&mut stream, &next, kind, 16)
            .unwrap()
            .unwrap();
        let keys: Vec<_> = stream.pending().map(|(_, _, keys)| keys.clone()).collect();
        let bits = chunk.update.chunk.unwrap();
        (bits.bit_len(), bits.as_bytes().to_vec(), keys)
    };
    for (view, kind) in [
        (View::Owner, DeltaKind::InitialOwner(1000)),
        (View::Observer, DeltaKind::Observer { resend: false }),
    ] {
        let map = deltas(view, kind, table());
        assert!(map.2[0].contains(&ChangeKey::Variable(1, 77)));
        assert_eq!(map, deltas(view, kind, Value::Null));
    }
}
