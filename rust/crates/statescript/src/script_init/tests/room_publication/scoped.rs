use super::*;

#[test]
fn scoped_room_topics_preserve_unlisted_subscriptions() {
    check_publication_scope("topics");
}

#[test]
fn scoped_room_receiver_preserves_same_topic_neighbors() {
    check_publication_scope("receiver");
}

fn check_publication_scope(case: &str) {
    #[derive(Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Scope {
        All,
        Topics(Vec<u64>),
        Receiver((u16, u16)),
    }
    #[derive(Deserialize)]
    struct Sample {
        scope: Scope,
        sources: Vec<(u64, i64)>,
    }
    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-publication-scope-v1.json"
    )))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["case_id"], "statescript-publication-scope-v1");
    let input = &fixture["input"];
    let samples: Vec<Sample> = serde_json::from_value(input[case].clone()).unwrap();
    let expected: Vec<[i64; 4]> =
        serde_json::from_value(fixture["expected"][case].clone()).unwrap();
    assert!(!samples.is_empty());
    assert_eq!(samples.len(), expected.len());
    let recipient: u32 = serde_json::from_value(input["recipient"].clone()).unwrap();
    let sender: u32 = serde_json::from_value(input["sender"].clone()).unwrap();
    let default = input["default"].as_i64().unwrap();
    let topic = |index: u64| 0x0240_0000_0000_0000_u64 | index;
    let receiver = |index: u32| {
        let subscription = |raw: u16, slot: u32| {
            node(
                raw + 1,
                "STUStatescriptStateGameMessageEntry",
                Some(raw),
                json!({
                    "m_gameMessage":{"m_gameMessage":format!("0x{:016X}",topic(u64::from(index)))},
                    "m_params":[{"m_B5051BCE":"0x0A40000000000009","m_out_Var":var(slot,false)}],
                    "m_452862E6":plug(&[(raw+2,"m_beginPlug")],&[raw+1]),
                    "m_33DA5163":plug(&[(raw+3,"m_beginPlug")],&[raw+2])
                }),
            )
        };
        graph(
            index,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug":plug(&[(1,"m_beginPlug"),(4,"m_beginPlug")],&[])}),
                ),
                subscription(0, 40),
                node(2, "STUStatescriptState", Some(1), json!({})),
                node(3, "STUStatescriptState", Some(2), json!({})),
                subscription(3, 41),
                node(5, "STUStatescriptState", Some(4), json!({})),
                node(6, "STUStatescriptState", Some(5), json!({})),
            ],
            json!([1, 2, 3, 4, 5, 6]),
            json!([0]),
        )
    };
    let roots = [1, 2]
        .into_iter()
        .map(|instance| {
            let mut root = Root::new(instance, u32::from(instance));
            for slot in [40, 41] {
                root.variables.insert(slot, Value::Integer(default));
            }
            root
        })
        .collect();
    let mut world = PublicationWorld;
    let mut vm = Component::start(
        Arc::new(store(vec![receiver(1), receiver(2)])),
        recipient,
        Variables::new(),
        roots,
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    for (step, (sample, values)) in samples.into_iter().zip(expected).enumerate() {
        let publications: Vec<_> = sample
            .sources
            .into_iter()
            .map(|(index, value)| RoomPublication {
                source: Site {
                    entity: sender,
                    graph: 10,
                    instance: 1,
                    node: Some(7),
                },
                started_ms: 0,
                recipients: Some(vec![recipient]),
                message: RoomMessage {
                    id: topic(index),
                    parameters: Variables::from([(9, Value::Integer(value))]),
                },
            })
            .collect();
        match sample.scope {
            Scope::All => vm.reconcile_room_publications(&publications, &mut world),
            Scope::Topics(indices) => {
                let topics: Vec<_> = indices.into_iter().map(topic).collect();
                vm.reconcile_room_topics(&topics, &publications, &mut world)
            }
            Scope::Receiver((instance, raw)) => {
                let matched = vm
                    .reconcile_room_receiver(instance, raw, &publications, &mut world)
                    .unwrap();
                assert_eq!(matched, matches!((instance, raw), (1 | 2, 0 | 3)));
                if step == 1 {
                    assert_eq!((instance, raw), (1, 3));
                    let root = &vm.snapshot().unwrap().instances[&instance];
                    assert_eq!(root.variables.get(&41), Some(&Value::Integer(values[1])));
                    assert!(!root.states.get(&4).is_some_and(|state| state.active));
                }
                vm.run_now(&mut world)
            }
        }
        .unwrap();
        let snapshot = vm.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{case} {step}: {:?}",
            snapshot.diagnostics
        );
        for ((instance, raw, slot), value) in [(1, 0, 40), (1, 3, 41), (2, 0, 40), (2, 3, 41)]
            .into_iter()
            .zip(values)
        {
            let root = &snapshot.instances[&instance];
            let active = |id| root.states.get(&id).is_some_and(|s| s.active);
            assert_eq!(
                root.variables.get(&slot),
                Some(&Value::Integer(value)),
                "{case} {step} {instance}/{raw}"
            );
            assert!(active(raw));
            assert_eq!(
                active(raw + 1),
                value != default,
                "{case} {step} {instance}/{raw}"
            );
            assert_eq!(
                active(raw + 2),
                value == default,
                "{case} {step} {instance}/{raw}"
            );
        }
    }
}

#[derive(Deserialize)]
struct RefreshContract {
    input: RefreshInput,
    expected: RefreshExpected,
}

#[derive(Deserialize)]
struct RefreshInput {
    entity: u32,
    defaults: [i64; 2],
    initial: [i64; 2],
    changed: [i64; 2],
}

#[derive(Deserialize)]
struct RefreshExpected {
    refresh: [[i64; 2]; 3],
    nested: [[i64; 2]; 3],
}

const REFRESH_TOPICS: [u64; 2] = [0x0240_0000_0000_0031, 0x0240_0000_0000_0032];

fn refresh_fixture(nested: bool, world: &mut PublicationWorld) -> (Component, RefreshContract) {
    let contract: RefreshContract = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-publication-refresh-v1.json"
    )))
    .unwrap();
    let input = &contract.input;
    let [first, second] = REFRESH_TOPICS;
    let publish = |pos: u16, topic: u64, slot| {
        node(
            pos,
            "STU_38EE1100",
            Some(pos - 1),
            json!({
                "m_gameMessage":{"m_gameMessage":format!("0x{topic:016X}")},
                "m_67FD6A60":0,
                "m_target":{"$":"STU_1D719351","m_111E4A0E":0,"m_1199BFE0":0,"m_6A8DB059":1},
                "m_params":[{"m_B5051BCE":"0x0A40000000000009","m_value":var(slot,true)}]
            }),
        )
    };
    let listen = |pos: u16, topic: u64, slot, present: Json| {
        node(
            pos,
            "STUStatescriptStateGameMessageEntry",
            Some(pos - 1),
            json!({
                "m_gameMessage":{"m_gameMessage":format!("0x{topic:016X}")},
                "m_params":[{"m_B5051BCE":"0x0A40000000000009","m_out_Var":var(slot,false)}],
                "m_452862E6":present
            }),
        )
    };
    let mut links = vec![(1, "m_beginPlug"), (2, "m_beginPlug"), (3, "m_beginPlug")];
    let on_first = if nested {
        plug(&[(4, "m_beginPlug")], &[3])
    } else {
        links.push((4, "m_beginPlug"));
        plug(&[], &[])
    };
    let fixture = graph(
        1,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":plug(&links,&[])}),
            ),
            publish(1, first, 40),
            publish(2, second, 41),
            listen(3, first, 50, on_first),
            listen(4, second, 51, plug(&[(5, "m_beginPlug")], &[4])),
            node(5, "STUStatescriptState", Some(4), json!({})),
        ],
        json!([1, 2, 3, 4, 5]),
        json!([0]),
    );
    let mut root = Root::new(1, 1);
    root.variables.insert(50, Value::Integer(input.defaults[0]));
    root.variables.insert(51, Value::Integer(input.defaults[1]));
    let vm = Component::start(
        Arc::new(store(vec![fixture])),
        input.entity,
        Variables::from([
            (40, Value::Integer(input.initial[0])),
            (41, Value::Integer(input.initial[1])),
        ]),
        vec![root],
        0,
        world,
        MAX_INIT_WORK,
    )
    .unwrap();
    (vm, contract)
}

fn assert_refresh(vm: &Component, values: [i64; 2], second_present: bool) {
    let snapshot = vm.snapshot().unwrap();
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    let root = &snapshot.instances[&1];
    assert_eq!(root.variables[&50], Value::Integer(values[0]));
    assert_eq!(root.variables[&51], Value::Integer(values[1]));
    assert!(root.states.get(&3).is_some_and(|state| state.active));
    assert_eq!(
        root.states.get(&4).is_some_and(|state| state.active),
        second_present
    );
    if second_present {
        assert_eq!(root.states[&4].activation, 1);
    }
}

#[test]
fn scoped_refresh_keeps_unrelated_room_subscriptions() {
    let mut world = PublicationWorld;
    let (mut vm, contract) = refresh_fixture(false, &mut world);
    let [both, changed, withdrawn] = contract.expected.refresh;
    vm.refresh_room_topics(&REFRESH_TOPICS, &mut world).unwrap();
    assert_refresh(&vm, both, true);
    for (slot, value) in [40, 41].into_iter().zip(contract.input.changed) {
        vm.set_entity_variable(slot, Value::Integer(value), &mut world)
            .unwrap();
    }
    let first = &REFRESH_TOPICS[..1];
    vm.refresh_room_topics(first, &mut world).unwrap();
    assert_refresh(&vm, changed, true);
    vm.set_host_state_active(1, 0, false, &mut world).unwrap();
    vm.refresh_room_topics(first, &mut world).unwrap();
    assert_refresh(&vm, withdrawn, true);
}

#[test]
fn scoped_updates_reach_nested_room_subscriptions() {
    let mut world = PublicationWorld;
    let (mut vm, contract) = refresh_fixture(true, &mut world);
    let [parent, child, withdrawn] = contract.expected.nested;
    let sources = vm.room_publications(&mut world).unwrap();
    assert_eq!(sources.len(), 2);
    assert!(
        vm.snapshot().unwrap().instances[&1]
            .states
            .get(&3)
            .is_none_or(|state| !state.active)
    );
    vm.reconcile_room_topics(&REFRESH_TOPICS[..1], &sources, &mut world)
        .unwrap();
    assert_refresh(&vm, parent, false);
    let second = &REFRESH_TOPICS[1..];
    vm.reconcile_room_topics(second, &sources, &mut world)
        .unwrap();
    assert_refresh(&vm, child, true);
    vm.reconcile_room_topics(second, &[], &mut world).unwrap();
    assert_refresh(&vm, withdrawn, false);
}

#[derive(Deserialize)]
struct QueryInput {
    source: u32,
    recipient: u32,
    other: u32,
    parameter: i64,
}

fn query_fixture(world: &mut PublicationWorld) -> (Component, QueryInput, Json) {
    let contract: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-publication-query-v1.json"
    )))
    .unwrap();
    let input: QueryInput = serde_json::from_value(contract["input"].clone()).unwrap();
    let publisher = |pos: u16, target: Json| {
        node(
            pos,
            "STU_38EE1100",
            Some(pos - 1),
            json!({
                "m_gameMessage":{"m_gameMessage":format!("0x{:016X}",REFRESH_TOPICS[usize::from(pos-1)])},
                "m_67FD6A60":0,
                "m_target":target,
                "m_params":[{"m_B5051BCE":"0x0A40000000000009","m_value":var(41,true)}]
            }),
        )
    };
    let fixture = graph(
        1,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":plug(&[(1,"m_beginPlug"),(2,"m_beginPlug")],&[])}),
            ),
            publisher(1, json!({"$":"STU_9B213168","m_targets":var(40,true)})),
            publisher(
                2,
                json!({"$":"STU_1D719351","m_111E4A0E":0,"m_1199BFE0":0,"m_6A8DB059":1}),
            ),
        ],
        json!([1, 2]),
        json!([0]),
    );
    let vm = Component::start(
        Arc::new(store(vec![fixture])),
        input.source,
        Variables::from([
            (40, Value::Entity(input.recipient)),
            (41, Value::Integer(input.parameter)),
        ]),
        vec![Root::new(1, 1)],
        0,
        world,
        MAX_INIT_WORK,
    )
    .unwrap();
    (vm, input, contract["expected"].clone())
}

fn query_nodes(rows: Vec<RoomPublication>, input: &QueryInput) -> Json {
    json!(
        rows.into_iter()
            .map(|row| {
                assert_eq!(row.source.entity, input.source);
                assert_eq!(row.message.parameters[&9], Value::Integer(input.parameter));
                row.source.node.unwrap()
            })
            .collect::<Vec<_>>()
    )
}

#[test]
fn topic_query_skips_unselected_targets_before_evaluation() {
    let mut world = PublicationWorld;
    let (mut vm, input, expected) = query_fixture(&mut world);
    assert_eq!(
        query_nodes(vm.room_publications(&mut world).unwrap(), &input),
        expected["all"]
    );
    vm.set_entity_variable(40, Value::Integer(-1), &mut world)
        .unwrap();
    let second = REFRESH_TOPICS[1];
    assert_eq!(
        query_nodes(
            vm.room_publications_for_topics(&[second, second], &mut world)
                .unwrap(),
            &input
        ),
        expected["topic"]
    );
    assert_eq!(
        query_nodes(
            vm.room_publications_for_topics(&[], &mut world).unwrap(),
            &input
        ),
        expected["unmatched"]
    );
    assert!(vm.snapshot().unwrap().diagnostics.is_empty());
    vm.room_publications(&mut world).unwrap();
    assert!(!vm.snapshot().unwrap().diagnostics.is_empty());
}

#[test]
fn recipient_query_only_includes_scalar_directed_providers() {
    let mut world = PublicationWorld;
    let (mut vm, input, expected) = query_fixture(&mut world);
    for (recipient, key) in [(input.recipient, "directed"), (input.other, "unmatched")] {
        assert_eq!(
            query_nodes(
                vm.room_publications_to(recipient, &mut world).unwrap(),
                &input
            ),
            expected[key]
        );
    }
    vm.set_entity_variable(
        40,
        Value::Array(vec![Value::Entity(input.recipient)]),
        &mut world,
    )
    .unwrap();
    assert_eq!(
        query_nodes(
            vm.room_publications_to(input.recipient, &mut world)
                .unwrap(),
            &input
        ),
        expected["unmatched"]
    );
    assert_eq!(
        query_nodes(vm.room_publications(&mut world).unwrap(), &input),
        expected["all"]
    );
    assert!(vm.snapshot().unwrap().diagnostics.is_empty());
}
