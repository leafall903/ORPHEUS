use super::*;

#[test]
fn larger_masks_preserve_group_presence_before_slot_bits() {
    let mut bits = BitWriter::new();
    write_mask(&mut bits, 22, &BTreeSet::from([0, 8, 17]));
    check(&bits, 25, "0f081000");
}

#[test]
fn later_snapshots_keep_initial_entity_scope_exclusions_after_graph_removal() {
    let (graphs, mut snapshot) = fixture();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let initial = encoder.project(&snapshot, View::Observer).unwrap();
    snapshot.instances.clear();
    let next = encoder.project_next(&snapshot, &initial).unwrap();
    assert!(!next.variables.values.contains_key(&420));
    assert!(!next.variables.values.contains_key(&OWNER_HEALTH));
    assert!(
        encoder
            .project(&snapshot, View::Observer)
            .unwrap()
            .variables
            .values
            .contains_key(&420)
    );
}

#[test]
fn initialized_waits_supply_owner_timers_and_remote_frame_targets() {
    let timed = graph(
        44,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"],[2,"m_beginPlug"]],
                        "m_FF3DAF1E":[]}
                }),
            ),
            node(
                1,
                "STUStatescriptStateWait",
                Some(0),
                json!({
                    "m_timeout":{"$":"STUConfigVarFloat","m_value":1.0}
                }),
            ),
            node(
                2,
                "STU_D74D4F47",
                Some(1),
                json!({
                    "m_3016B9A1":{"$":"STUConfigVarInt","m_value":3}
                }),
            ),
        ],
        json!([1, 2]),
        json!([0]),
        json!([1, 2]),
        json!([]),
    );
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version":1, "graphs":[timed], "bodies":{}, "missing":[]
        }))
        .unwrap(),
    )
    .unwrap();
    let snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::new(),
        vec![Root::new(1, 44)],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    assert_eq!(snapshot.pending_timers[&1].len(), 1);
    assert_eq!(snapshot.pending_timers[&1][0].due_ms, 1000);
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let owner = encoder.project(&snapshot, View::Owner).unwrap();
    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    assert!(observer.instances[&1].events.is_empty());
    check(&encoder.full(&observer).unwrap(), 72, "08160000fc00000000");
    let mut stream = BodyStream::new(ENTITY);
    let baseline = encoder.queue_full(&mut stream, &owner).unwrap();
    stream.create_arrived();
    stream.arrived(baseline.last);
    assert!(stream.base().unwrap().1.instances[&1].events.is_empty());
    let update = encoder
        .queue_delta(&mut stream, &owner, DeltaKind::InitialOwner(1), 16)
        .unwrap()
        .unwrap();
    check(
        update.update.chunk.as_ref().unwrap(),
        151,
        "040000302701b604801f0000004800863d3000",
    );
}

#[test]
fn tracked_entity_children_and_descendants_stay_out_of_both_wire_views() {
    use std::sync::Arc;

    use crate::script_init::Component;

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-target-children-v1.json"
    ))
    .unwrap();
    let mut bundle = contract["input"]["bundle"].clone();
    let child = &mut bundle["graphs"][1];
    child["items"] = json!(5);
    child["states"].as_array_mut().unwrap().push(json!(4));
    child["nodes"][0]["fields"]["m_outPlug"]["links"]
        .as_array_mut()
        .unwrap()
        .push(json!([4, "m_beginPlug"]));
    child["nodes"].as_array_mut().unwrap().push(node(
        4,
        "STU_37D754C8",
        Some(1),
        json!({"m_36F7B64C":{"m_36F7B64C":{"m_C974E369":{"m_graph":"0x0580000000000075"}}}}),
    ));
    bundle["graphs"].as_array_mut().unwrap().push(graph(
        117,
        Vec::new(),
        json!([]),
        json!([]),
        json!([]),
        json!([]),
    ));
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut component = Component::start(
        Arc::clone(&graphs),
        ENTITY,
        Variables::from([(1, Value::Array(vec![Value::Entity(19)]))]),
        vec![Root::listener(1, 115, None), Root::listener(2, 116, None)],
        0,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.begin_state(1, 0, &mut EmptyWorld).unwrap();
    let before = component.snapshot().unwrap().clone();
    assert!(!before.instances[&2].is_server_only());
    component.advance_frame(1, &mut EmptyWorld).unwrap();
    let mut after = component.snapshot().unwrap().clone();
    assert!(after.initialization_complete(), "{:?}", after.diagnostics);

    let (&child, instance) = after
        .instances
        .iter()
        .find(|(id, instance)| **id != 2 && instance.graph == 116)
        .unwrap();
    assert!(instance.is_server_only());
    assert!(instance.parent.is_none());
    assert_eq!(instance.variables[&7], Value::Entity(19));
    assert!(!after.pending_timers[&child].is_empty());
    let descendant = after
        .instances
        .values()
        .find(|instance| instance.graph == 117)
        .unwrap();
    assert!(descendant.is_server_only());
    assert_eq!(descendant.parent, Some((child, 1)));

    let hidden_diagnostic = Diagnostic {
        site: Site {
            entity: ENTITY,
            instance: child,
            graph: 116,
            node: None,
        },
        issue: Issue::UnsupportedField("synthetic private diagnostic"),
        registration_rejected: false,
        server_only: true,
    };
    after.diagnostics.push(hidden_diagnostic.clone());
    for view in [View::Owner, View::Observer] {
        let baseline = encoder.project(&before, view).unwrap();
        let full = encoder.project(&after, view).unwrap();
        let next = encoder.project_next(&after, &baseline).unwrap();
        for projected in [&baseline, &full, &next] {
            assert_eq!(
                projected.instances.keys().copied().collect::<Vec<_>>(),
                [1, 2]
            );
            encoder.full(projected).unwrap();
        }
    }

    // Diagnostics survive child removal, but remain private to the server.
    component.queue_message(1, 49, Variables::new()).unwrap();
    component.run_now(&mut EmptyWorld).unwrap();
    let mut after = component.snapshot().unwrap().clone();
    assert!(!after.instances.contains_key(&child));
    after.diagnostics.push(hidden_diagnostic);
    assert!(encoder.project(&after, View::Owner).is_ok());
}

#[test]
fn authored_server_meter_leaves_both_wire_views_and_public_child_identity_unchanged() {
    use std::sync::Arc;

    use crate::script_init::{Component, PlayScript, player_roots};

    const BODY: u64 = 0x0400_0000_0000_0a01;
    const PUBLIC: u32 = 445;
    const PUBLIC_CHILD: u32 = 446;
    const PRIVATE_CHILD: u32 = 447;
    const METER: u32 = 444;

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-authored-meter-v1.json"
    ))
    .unwrap();
    let mut bundle = contract["input"]["bundle"].clone();
    let body = &mut bundle["bodies"][format!("0x{BODY:016X}")];
    body["server_graphs"] = std::mem::take(&mut body["graphs"]);
    body["graphs"] = json!([{"graph": PUBLIC, "m_75408640": 0}]);

    let child_graph = format!("0x{:016X}", 0x0580_0000_0000_0000 | u64::from(PUBLIC_CHILD));
    bundle["graphs"].as_array_mut().unwrap().extend([
        graph(
            PUBLIC,
            vec![node(
                0,
                "STU_37D754C8",
                Some(0),
                json!({"m_36F7B64C":{"m_36F7B64C":{"m_C974E369":{"m_graph":child_graph}}}}),
            )],
            json!([0]),
            json!([]),
            json!([0]),
            json!([]),
        ),
        graph(
            PUBLIC_CHILD,
            vec![],
            json!([]),
            json!([]),
            json!([]),
            json!([]),
        ),
        graph(
            PRIVATE_CHILD,
            vec![],
            json!([]),
            json!([]),
            json!([]),
            json!([]),
        ),
    ]);
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let start = |roots| {
        Component::start(
            Arc::clone(&graphs),
            ENTITY,
            Variables::from([(55, Value::Integer(-12))]),
            roots,
            0,
            &mut EmptyWorld,
            MAX_INIT_WORK,
        )
        .unwrap()
    };
    let mut control = start(vec![Root::new(1, PUBLIC)]);
    let mut with_meter = start(player_roots(&graphs.bodies()[&BODY], &graphs).unwrap());
    let control_start = control.snapshot().unwrap().clone();
    let meter_start = with_meter.snapshot().unwrap().clone();
    let (&meter_id, meter) = meter_start
        .instances
        .iter()
        .find(|(_, instance)| instance.graph == METER)
        .unwrap();
    assert!(meter.is_server_only());
    assert_eq!(meter.variables[&71], Value::Float(0.0));
    assert_eq!(meter.variables[&75], Value::Float(12.0));
    assert!(!meter_start.pending_timers[&meter_id].is_empty());

    with_meter
        .receive_play_script(
            Site {
                entity: ENTITY,
                graph: METER,
                instance: meter_id,
                node: None,
            },
            &PlayScript {
                policy: 1,
                overrides: vec![],
                graph: PRIVATE_CHILD,
                source: ENTITY,
                parameters: vec![],
                auto_retire: false,
            },
            &mut EmptyWorld,
        )
        .unwrap();

    for component in [&mut control, &mut with_meter] {
        component.advance_frame(3, &mut EmptyWorld).unwrap();
        component.begin_state(1, 0, &mut EmptyWorld).unwrap();
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(snapshot.instances[&1].graph, PUBLIC);
        assert_eq!(snapshot.instances[&2].graph, PUBLIC_CHILD);
        assert_eq!(snapshot.instances[&2].parent, Some((1, 0)));
    }
    let control_end = control.snapshot().unwrap();
    let meter_end = with_meter.snapshot().unwrap();
    assert_eq!(
        meter_end.instances[&meter_id].variables[&71],
        Value::Float(1.0)
    );
    assert!(
        meter_end
            .instances
            .values()
            .any(|instance| { instance.graph == PRIVATE_CHILD && instance.is_server_only() })
    );

    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    for view in [View::Owner, View::Observer] {
        let encode = |start: &Snapshot, end: &Snapshot| {
            let initial = encoder.project(start, view).unwrap();
            assert_eq!(initial.instances.keys().copied().collect::<Vec<_>>(), [1]);
            let next = encoder.project_next(end, &initial).unwrap();
            assert_eq!(next.instances.keys().copied().collect::<Vec<_>>(), [1, 2]);
            let full = encoder.full(&initial).unwrap();
            let mut stream = BodyStream::new(ENTITY);
            let baseline = encoder.queue_full(&mut stream, &initial).unwrap();
            stream.create_arrived();
            assert!(stream.arrived(baseline.last).advanced);
            let kind = match view {
                View::Owner => DeltaKind::InitialOwner(3),
                View::Observer => DeltaKind::Observer { resend: true },
            };
            let update = encoder
                .queue_delta(&mut stream, &next, kind, 16)
                .unwrap()
                .unwrap()
                .update
                .chunk
                .unwrap();
            (initial, next, full, update)
        };
        let (control_initial, control_next, control_full, control_update) =
            encode(&control_start, control_end);
        let (meter_initial, meter_next, meter_full, meter_update) = encode(&meter_start, meter_end);
        assert_eq!(meter_initial, control_initial);
        assert_eq!(meter_next, control_next);
        for (expected, actual) in [(control_full, meter_full), (control_update, meter_update)] {
            assert_eq!(actual.bit_len(), expected.bit_len(), "{view:?}");
            assert_eq!(actual.as_bytes(), expected.as_bytes(), "{view:?}");
        }
    }
}

#[test]
fn view_tracker_encodes_the_current_owner_target_list() {
    use crate::script_init::{Component, ViewTargetQuery};

    struct Targets(Vec<u32>);
    impl crate::script_init::World for Targets {
        fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, _: u32) -> Option<[f64; 3]> {
            None
        }
        fn spatial(&self) -> Option<&dyn crate::script_init::WorldSpatial> {
            Some(self)
        }
        fn spatial_mut(&mut self) -> Option<&mut dyn crate::script_init::WorldSpatial> {
            Some(self)
        }
    }
    impl crate::script_init::WorldSpatial for Targets {
        fn view_targets(&self, _: Site, _: &ViewTargetQuery<'_>) -> Option<Vec<u32>> {
            Some(self.0.clone())
        }
        fn body_eye_position(&self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn body_hardpoint_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
            None
        }
        fn body_hardpoint_frame(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 16]> {
            None
        }
        fn body_hardpoint_fallback_position(
            &self,
            _entity: u32,
            _hardpoint: u64,
        ) -> Option<[f64; 3]> {
            None
        }
        fn placement_hardpoint_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
            None
        }
        fn body_bone_point(
            &mut self,
            _entity: u32,
            _bone: u64,
            _local: [f64; 3],
        ) -> Option<[f64; 3]> {
            None
        }
        fn capsule_placement(
            &self,
            _site: Site,
            _request: CapsulePlacement,
        ) -> Option<Option<[f64; 3]>> {
            None
        }
    }

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-view-targets-v1.json"
    ))
    .unwrap();
    let mut tracker = node(1, "STUStatescriptStateTrackTargets", Some(0), json!({}));
    tracker["fields"] = fixture["input"]["field_shape"].clone();
    let index = 607;
    let graphs = std::sync::Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version":1,"bodies":{},"missing":[],
                "graphs":[graph(
                    index,
                    vec![
                        node(0, "STUStatescriptEntry", None,
                             json!({"m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"]]}})),
                        tracker,
                    ],
                    json!([1]), json!([0]), json!([]), json!([]),
                )]
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let mut world = Targets(serde_json::from_value(fixture["input"]["targets"].clone()).unwrap());
    let owner = serde_json::from_value(fixture["input"]["owner"].clone()).unwrap();
    let period: u32 = serde_json::from_value(fixture["expected"]["period_frames"].clone()).unwrap();
    let mut component = Component::start(
        std::sync::Arc::clone(&graphs),
        owner,
        Variables::new(),
        vec![Root::new(1, index)],
        10,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let before = component.snapshot().unwrap().clone();
    world.0.clear();
    component.advance_frame(10 + period, &mut world).unwrap();
    let expected: Vec<(u32, i64)> =
        serde_json::from_value(fixture["expected"]["wire_targets"].clone()).unwrap();
    let expected = Value::Array(
        expected
            .into_iter()
            .map(|(entity, age)| Value::Array(vec![Value::Entity(entity), Value::Integer(age)]))
            .collect(),
    );
    let base = encoder.project(&before, View::Owner).unwrap();
    assert_eq!(
        base.instances[&1].states[&0].payload.get("targets"),
        Some(&expected)
    );
    let next = encoder
        .project_next(component.snapshot().unwrap(), &base)
        .unwrap();
    assert_eq!(
        next.instances[&1].states[&0].payload.get("targets"),
        Some(&Value::Array(Vec::new()))
    );
    assert_ne!(
        encoder.full(&base).unwrap().as_bytes(),
        encoder.full(&next).unwrap().as_bytes()
    );
    let observer = encoder.project(&before, View::Observer).unwrap();
    assert!(observer.instances[&1].states.is_empty());
}

#[test]
fn quick_melee_hit_list_projects_empty_hits_payload() {
    let mut melee = graph(
        0x0043,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug":{"$":"Plug","links":[[1,"m_inPlug"]],"m_FF3DAF1E":[]}
                }),
            ),
            {
                let mut stat = node(
                    1,
                    "STU_CEBDAF17",
                    None,
                    json!({
                        "m_targets":{"$":"STU_B5A0CAF0","m_EE729DCB":0},
                        "m_stat":"0x0860000000000001",
                        "m_amount":{"$":"STUConfigVarInt","m_value":1},
                        "m_outPlug":{"$":"Plug","links":[[11,"m_beginPlug"]],"m_FF3DAF1E":[]}
                    }),
                );
                stat["fields"]["m_ADEB6E05"] = json!(true);
                stat
            },
            node(
                11,
                "STUStatescriptStateTrackTargets",
                Some(0),
                json!({
                    "m_95FFC3C5":1,
                    "m_8DCA77B6":{"$":"STU_B5A0CAF0"},
                    "m_05BE62DD":{"$":"STUConfigVarVec3","m_value":{"X":0,"Y":1,"Z":1}},
                    "m_D59188D5":{"$":"STU_21A13145","m_entity":{"$":"STU_B5A0CAF0"}},
                    "m_radius":1,
                    "m_8A2905A0":{"$":"STUConfigVarDynamic","m_identifier":30,"m_60DB8F99":0},
                    "m_24A4AB8A":{"$":"STUConfigVarDynamic","m_identifier":31,"m_60DB8F99":0},
                    "m_filter":{"$":"STUConfigVarFilter","m_84065FD1":64,"m_4EA686DB":20,"m_89831602":1},
                    "m_3D667CE3":{"$":"STUConfigVarFilter","m_C1903771":{
                        "$":"STU_20DB8AB5","m_C1903771":"0x06900000000000AA"
                    }},
                    "m_subgraphPlug":{"$":"Plug","links":[[60,"m_beginPlug"]],"m_FF3DAF1E":[1]}
                }),
            ),
            {
                let mut hits = node(
                    60,
                    "STU_77E13026",
                    Some(1),
                    json!({
                        "m_814F8EC3":{"$":"STUConfigVarDynamic","m_identifier":32,"m_60DB8F99":0},
                        "m_3DC6FAAA":{"$":"STUConfigVarDynamic","m_identifier":33,"m_60DB8F99":0},
                    }),
                );
                hits["remote"] = json!(0);
                hits
            },
        ],
        json!([11, 60]),
        json!([0]),
        json!([60]),
        json!([]),
    );
    melee["items"] = json!(61);
    melee["header"]["m_nodesBitCount"] = json!(6);
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version":1, "graphs":[melee], "bodies":{}, "missing":[]
        }))
        .unwrap(),
    )
    .unwrap();
    struct NoStatsWorld;
    impl crate::script_init::World for NoStatsWorld {
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<crate::script_wire::Value> {
            None
        }
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn presentation(&self) -> Option<&dyn crate::script_init::WorldPresentation> {
            Some(self)
        }
        fn presentation_mut(&mut self) -> Option<&mut dyn crate::script_init::WorldPresentation> {
            Some(self)
        }
    }
    impl crate::script_init::WorldPresentation for NoStatsWorld {
        fn player_stats_available(&self, _site: Site) -> Option<bool> {
            Some(false)
        }
        fn record_player_stat(
            &mut self,
            _site: Site,
            _target: u32,
            _stat: u64,
            _amount: f64,
        ) -> bool {
            false
        }
    }
    let snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::new(),
        vec![Root::new(1, 0x0043)],
        &mut NoStatsWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    assert_eq!(
        snapshot.instances[&1].states[&0].kind,
        StateKind::EmptyTargets
    );
    assert_eq!(snapshot.instances[&1].states[&1].kind, StateKind::Plain);
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    for (view, expected) in [
        (View::Owner, BTreeSet::from([0, 1])),
        (View::Observer, BTreeSet::from([1])),
    ] {
        let projected = encoder.project(&snapshot, view).unwrap();
        assert_eq!(projected.instance_states(1).unwrap(), expected);
        let frame = encoder.full(&projected).unwrap();
        assert!(frame.bit_len() > 0);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Junkenstein boss intro graphs"]
fn authored_boss_intro_receiver_publishes_one_active_camera() {
    use crate::script_init::Component;
    use std::sync::Arc;

    const BOSS: u32 = 0xc000_1000;
    const BONE: u64 = 0x0880_0000_0000_0010;
    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut component = Component::start(
        Arc::clone(&graphs),
        ENTITY,
        Variables::new(),
        vec![Root::listener(1, 0x0ca5, Some(11))],
        0,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let owner = encoder
        .project(component.snapshot().unwrap(), View::Owner)
        .unwrap();
    let mut stream = BodyStream::new(ENTITY);
    let baseline = encoder.queue_full(&mut stream, &owner).unwrap();
    stream.create_arrived();
    stream.arrived(baseline.last);
    let (_, base) = stream.base().unwrap();
    for _ in 0..2 {
        component
            .queue_entity_message_from(
                BOSS,
                0x0240_0000_0000_06ab,
                Variables::from([(8, Value::Entity(BOSS)), (0x3b6, Value::Asset(BONE))]),
            )
            .unwrap();
        component.run_now(&mut EmptyWorld).unwrap();
        let snapshot = component.snapshot().unwrap();
        let instance = &snapshot.instances[&1];
        assert!(instance.states[&17].active);
        assert_eq!(instance.states[&17].activation, 1);
        assert_eq!(instance.variables[&38], Value::Entity(BOSS));
        assert_eq!(instance.variables[&8695], Value::Asset(BONE));
        let owner = encoder.project_next(snapshot, &owner).unwrap();
        let delta = encoder
            .differences(base, &owner, &BTreeSet::new(), &BTreeSet::new())
            .unwrap();
        encoder
            .delta_frame(&owner, &delta, DeltaKind::InitialOwner(1000), 16)
            .unwrap();
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the separately prepared 104319 graph and codec tables"]
fn actual_shared_ui_graph_baselines_match_python() {
    use sha2::{Digest, Sha256};

    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = GraphStore::load(root.join("data/game_graphs_174.json.gz")).unwrap();
    let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    for (graph, expected_owner, expected_observer, delta_bits, expected_delta) in [
        (
            0x20e4,
            "8b5be8f21a99210445094b65c6ba62621a489da48170c97ef9062a99127ec0f6",
            "7e3658bf64c37a631561b21b33fff4f68119e038896d153ee84d7f4cb6e29649",
            73,
            "3fee631d2eede1aa07fd6b2505734ac71f1f6c0e015524a62d04419db413a3ee",
        ),
        (
            0x0cb6,
            "6de347e8a7097efa974f5fc61cce965c69998e849c11c11a3c96165dd8408f48",
            "e62bc520a0acf2f9064de7de9b053ba46c3861c4b4c481f606e357560eca6eea",
            76,
            "3a927d71037d9d56bb2e3d0ef1a532f252df632e590875823dca787120dd5153",
        ),
    ] {
        let snapshot = initialize(
            &graphs,
            ENTITY,
            Variables::new(),
            vec![Root::new(1, graph)],
            &mut EmptyWorld,
            MAX_INIT_WORK,
        )
        .unwrap();
        assert!(
            snapshot.initialization_complete(),
            "{:?}",
            snapshot.diagnostics
        );
        for (view, expected_bits, expected) in [
            (View::Owner, 37, expected_owner),
            (View::Observer, 38, expected_observer),
        ] {
            let projection = encoder.project(&snapshot, view).unwrap();
            let frame = encoder.full(&projection).unwrap();
            assert_eq!(frame.bit_len(), expected_bits);
            assert_eq!(format!("{:x}", Sha256::digest(frame.as_bytes())), expected);
        }
        let owner = encoder.project(&snapshot, View::Owner).unwrap();
        let mut stream = BodyStream::new(ENTITY);
        let baseline = encoder.queue_full(&mut stream, &owner).unwrap();
        stream.create_arrived();
        stream.arrived(baseline.last);
        let (_, base) = stream.base().unwrap();
        let delta = encoder
            .differences(base, &owner, &BTreeSet::new(), &BTreeSet::new())
            .unwrap();
        let frame = encoder
            .delta_frame(&owner, &delta, DeltaKind::InitialOwner(1000), 16)
            .unwrap();
        assert_eq!(frame.bit_len(), delta_bits);
        assert_eq!(
            format!("{:x}", Sha256::digest(frame.as_bytes())),
            expected_delta
        );
    }
}

#[test]
fn emote_presentation_projects_activation_and_removal_using_authored_scope() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/wheel-emote-presentation-v1.json"
    ))
    .unwrap();
    check_emote_presentation_projection(&fixture["rust_animation_mode"], false, true);
    let mut resource = fixture["rust_cosmetic_resource"].clone();
    check_emote_presentation_projection(&resource, true, true);
    resource["ready_plug"]["links"] = json!([[1, "m_abortPlug"]]);
    check_emote_presentation_projection(&resource, true, false);
}

#[test]
fn synthetic_two_instance_registered_state_link_encodes_for_owner_and_observer() {
    let registered_graph = |index,
                            items,
                            state_pos,
                            state_idx,
                            kind,
                            remote_idx: Option<usize>,
                            remote_bits| {
        let mut state_node = node(
            state_pos,
            "STU_9028E035",
            Some(state_idx),
            json!({"m_type": kind}),
        );
        let entry_node = node(
            0,
            "STUStatescriptEntry",
            None,
            json!({
                "m_outPlug": {"$": "Plug", "links": [[state_pos, "m_beginPlug"]], "m_FF3DAF1E": []}
            }),
        );
        let mut states = vec![Json::Null; usize::from(state_idx) + 1];
        states[usize::from(state_idx)] = json!(state_pos);
        let mut remote = Vec::new();
        if let Some(index) = remote_idx {
            state_node["remote"] = json!(index);
            remote.resize(index + 1, Json::Null);
            remote[index] = json!(state_pos);
        }
        let mut built = graph(
            index,
            vec![entry_node, state_node],
            Json::Array(states),
            json!([0]),
            Json::Array(remote),
            json!([]),
        );
        built["items"] = json!(items);
        built["header"]["m_statesBitCount"] = json!(4);
        built["header"]["m_remoteSyncNodesBitCount"] = json!(remote_bits);
        built
    };

    let load_graphs = |observer_slots: bool| {
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version": 1,
                "graphs": [
                    registered_graph(0x0ce0, 39, 38, 10, 0, observer_slots.then_some(0), 1),
                    registered_graph(0x0d03, 2, 1, 1, 1, observer_slots.then_some(2), 3),
                ],
                "bodies": {},
                "missing": []
            }))
            .unwrap(),
        )
        .unwrap()
    };

    let graphs = load_graphs(false);
    let snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::new(),
        vec![Root::new(1, 0x0ce0), Root::new(2, 0x0d03)],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    assert!(snapshot.instances[&1].states[&10].active);
    assert_eq!(
        snapshot.instances[&1].states[&10].kind,
        StateKind::Registered { next: Some((2, 1)) }
    );
    assert!(snapshot.instances[&2].states[&1].active);
    assert_eq!(
        snapshot.instances[&2].states[&1].kind,
        StateKind::Registered { next: None }
    );

    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let owner = encoder.project(&snapshot, View::Owner).unwrap();
    let native_observer = encoder.project(&snapshot, View::Observer).unwrap();
    assert!(native_observer.instances[&1].states.is_empty());
    assert!(native_observer.instances[&2].states.is_empty());

    // These invented remote slots exercise observer link encoding independently
    // of the native state registration, which requires local state slots.
    let observer_graphs = load_graphs(true);
    let observer_encoder = SnapshotEncoder::new(&observer_graphs, &codecs);
    let observer = observer_encoder.project(&snapshot, View::Observer).unwrap();
    assert_eq!(
        observer.instances[&1].states[&10].link,
        Some(ProjectedStateLink {
            instance: 2,
            index: 2,
            width: 3,
        })
    );
    assert_eq!(observer.instances[&2].states[&1].link, None);
    assert_eq!(
        owner.instances[&1].states[&10].link,
        Some(ProjectedStateLink {
            instance: 2,
            index: 1,
            width: 4,
        })
    );
    assert_eq!(owner.instances[&2].states[&1].link, None);

    let mut obs_stream = BodyStream::new(ENTITY);
    let obs_full = observer_encoder
        .queue_full(&mut obs_stream, &observer)
        .unwrap();
    let obs_bits = obs_full.update.chunk.as_ref().unwrap();
    assert!(obs_bits.bit_len() > 0 && !obs_bits.as_bytes().is_empty());

    let mut own_stream = BodyStream::new(ENTITY);
    let own_full = encoder.queue_full(&mut own_stream, &owner).unwrap();
    own_stream.create_arrived();
    own_stream.arrived(own_full.last);
    let own_delta = encoder
        .queue_delta(&mut own_stream, &owner, DeltaKind::InitialOwner(1), 16)
        .unwrap()
        .unwrap();
    let own_full_bits = own_full.update.chunk.as_ref().unwrap();
    let own_delta_bits = own_delta.update.chunk.as_ref().unwrap();
    assert!(own_full_bits.bit_len() > 0 && !own_full_bits.as_bytes().is_empty());
    assert!(own_delta_bits.bit_len() > 0 && !own_delta_bits.as_bytes().is_empty());

    if let Some(path) = std::env::var_os("ORPHEUS_STATE_LINK_WIRE_PROBE") {
        let chunk = |bits: &BitWriter| json!({"data": bits.as_bytes(), "bits": bits.bit_len()});
        std::fs::write(
            path,
            serde_json::to_vec(&json!({
                "observer_full": chunk(obs_bits),
                "owner_full": chunk(own_full_bits),
                "owner_delta": chunk(own_delta_bits),
            }))
            .unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn project_next_reuses_arc_for_unchanged_instances_and_reprojects_on_mutation() {
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version": 1,
            "graphs": [graph(
                0x0001,
                vec![
                    node(0, "STUStatescriptEntry", None, json!({
                        "m_outPlug": {"m_links": [{"m_node": 1, "m_plug": "m_beginPlug"}]}
                    })),
                    node(1, "STUStatescriptState", Some(0), json!({})),
                ],
                json!([1]),
                json!([0]),
                json!([1]),
                json!([]),
            )],
            "bodies": {},
            "missing": []
        }))
        .unwrap(),
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::new(),
        vec![Root::new(1, 0x0001)],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let p1 = encoder.project(&snapshot, View::Observer).unwrap();
    let p2 = encoder.project_next(&snapshot, &p1).unwrap();
    assert!(
        std::sync::Arc::ptr_eq(&p1.instances[&1], &p2.instances[&1]),
        "unchanged instance must reuse Arc<ProjectedInstance> in O(1)"
    );
    snapshot.instances.get_mut(&1).unwrap().revision += 1;
    let p3 = encoder.project_next(&snapshot, &p2).unwrap();
    assert!(
        !std::sync::Arc::ptr_eq(&p2.instances[&1], &p3.instances[&1]),
        "mutated instance revision must allocate a fresh ProjectedInstance"
    );
}

#[test]
fn mapped_projection_reprojects_when_viewer_identity_changes() {
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version": 1, "graphs": [graph(1, vec![], json!([]), json!([]), json!([]), json!([]))],
            "bodies": {}, "missing": []
        }))
        .unwrap(),
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let actor = 0xc018_0001;
    let viewer = 0xa000_0303;
    let mut root = Root::new(1, 1);
    root.variables.insert(41, Value::Entity(actor));
    let snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::new(),
        vec![root],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let mut before = encoder.project(&snapshot, View::Observer).unwrap();
    before.resolve_entity_values(&|wire| if wire == actor { 0 } else { wire });
    let mut after = encoder.project_next(&snapshot, &before).unwrap();
    after.resolve_entity_values(&|wire| if wire == actor { viewer } else { wire });
    assert_eq!(
        after.instance_variables(1).unwrap().get(&41),
        Some(&Value::Entity(viewer))
    );
}

#[test]
fn owner_self_referential_stack_projects_base_value_to_avoid_double_apply() {
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version": 1,
            "missing": [],
            "bodies": {},
            "entities": {},
            "graphs": [graph(
                1,
                vec![
                    node(
                        0,
                        "STUStatescriptEntry",
                        None,
                        json!({
                            "m_outPlug": { "$": "Plug", "links": [[1, "m_beginPlug"]], "m_FF3DAF1E": [] }
                        }),
                    ),
                    node(
                        1,
                        "STUStatescriptStateStack",
                        Some(0),
                        json!({
                            "m_value": {
                                "$": "STUConfigVarFloat",
                                "m_operands": [{
                                    "$": "STUConfigVarDynamic",
                                    "m_identifier": 23184
                                }]
                            }
                        }),
                    ),
                ],
                json!([1]),
                json!([0]),
                json!([1]),
                json!([]),
            )]
        }))
        .unwrap(),
    )
    .unwrap();
    let codecs = CodecTable::from_json(CODECS).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut snapshot = initialize(
        &graphs,
        ENTITY,
        Variables::from([(23184, Value::Null)]),
        vec![Root::new(1, 1)],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let (&instance_id, inst) = snapshot.instances.iter_mut().next().unwrap();
    let state = inst.states.get_mut(&0).unwrap();
    state.active = true;
    state.kind = StateKind::Stack {
        top: false,
        under: false,
    };
    snapshot
        .resolved_bindings
        .insert((0, 23184), Value::Float(0.7));
    snapshot.bindings.insert(
        (0, 23184),
        vec![StackBinding {
            instance: instance_id,
            raw_state: 0,
            slot: 0,
            priority: crate::script_expr::StackPriority {
                level: 1,
                above_equals: false,
            },
        }],
    );

    let owner = encoder.project(&snapshot, View::Owner).unwrap();
    assert_eq!(owner.entity_variables().get(&23184), Some(&Value::Null));
    assert!(owner.variables.bindings.contains_key(&23184));

    let observer = encoder.project(&snapshot, View::Observer).unwrap();
    assert_eq!(
        observer.entity_variables().get(&23184),
        Some(&Value::Float(0.7))
    );
}
