use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
struct Contract {
    schema_version: u8,
    case_id: String,
    evidence: String,
    input: Json,
    expected: [ExpectedInstance; 2],
}

#[derive(Deserialize)]
struct ExpectedInstance {
    graph: u32,
    instance: u16,
    variables: BTreeMap<u32, i64>,
}

struct LocalOnlyWorld;

impl World for LocalOnlyWorld {
    fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
        None
    }
    fn messaging(&self) -> Option<&dyn WorldMessaging> {
        Some(self)
    }
    fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
        Some(self)
    }
}
impl WorldMessaging for LocalOnlyWorld {
    fn send_message(
        &mut self,
        _site: Site,
        _target: u32,
        _message: u64,
        _parameters: &Variables,
    ) -> bool {
        panic!("local messages must not send through the World")
    }
    fn route_game_message(&mut self, _site: Site, _message: u64, _parameters: &Variables) -> bool {
        panic!("local messages must not route through the World")
    }
    fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
        false
    }
    fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
        false
    }
}

fn local_message_contract() -> Contract {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-local-message-v1.json"
    )))
    .unwrap()
}

#[test]
fn authored_local_message_snapshots_parameters_and_uses_declared_receiver_order() {
    let contract = local_message_contract();
    assert_eq!(contract.schema_version, 1);
    assert_eq!(contract.case_id, "script-local-message.synthetic.v1");
    assert_eq!(contract.evidence, "synthetic-rust");

    let bundle = serde_json::to_vec(&contract.input).unwrap();
    let graphs = GraphStore::from_json(&bundle).unwrap();
    let roots = contract
        .expected
        .iter()
        .map(|expected| Root::new(expected.instance, expected.graph))
        .collect();
    let snapshot = initialize(
        &graphs,
        4242,
        Variables::new(),
        roots,
        &mut LocalOnlyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();

    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    assert!(snapshot.variables.is_empty());

    // The sender overwrites its source variable in the continuation. Both
    // receivers must get the earlier value. The second receiver also reads
    // the first receiver's write, even though it has a smaller node position.
    for expected in contract.expected {
        let instance = &snapshot.instances[&expected.instance];
        assert_eq!(instance.graph, expected.graph);
        for (variable, value) in &expected.variables {
            assert_eq!(
                instance.variables.get(variable),
                Some(&Value::Integer(*value))
            );
        }
        assert_eq!(
            instance.variables.len(),
            expected.variables.len(),
            "unexpected writes in graph {}: {:?}",
            expected.graph,
            instance.variables
        );
    }
}

#[test]
fn local_message_handoff_observes_before_routing_and_queues_only_on_decline() {
    #[derive(Deserialize)]
    struct Handoff {
        schema_version: u8,
        case_id: String,
        evidence: String,
        entity: u32,
        sender_node: u16,
        extra_parameter: Json,
        topic: String,
        parameters: BTreeMap<u32, i64>,
        cases: [HandoffCase; 2],
    }

    #[derive(Deserialize)]
    struct HandoffCase {
        accept: bool,
        receiver_variables: BTreeMap<u32, i64>,
    }

    struct Host {
        accept: bool,
        observed: Option<(Site, u64)>,
        routed: Option<Variables>,
    }

    impl World for Host {
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn messaging(&self) -> Option<&dyn WorldMessaging> {
            Some(self)
        }
        fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
            Some(self)
        }
    }
    impl WorldMessaging for Host {
        fn observe_local_game_message(&mut self, site: Site, topic: u64) -> bool {
            assert!(self.observed.replace((site, topic)).is_none());
            true
        }
        fn route_local_game_message(&mut self, site: Site, topic: u64, params: &Variables) -> bool {
            assert_eq!(self.observed, Some((site, topic)));
            assert!(self.routed.replace(params.clone()).is_none());
            self.accept
        }
        fn route_game_message(
            &mut self,
            _site: Site,
            _message: u64,
            _parameters: &Variables,
        ) -> bool {
            false
        }
        fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
            false
        }
    }

    let fixture: Handoff = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-local-handoff-v1.json"
    )))
    .unwrap();
    assert_eq!(fixture.schema_version, 1);
    assert_eq!(fixture.case_id, "statescript-local-handoff.synthetic.v1");
    assert_eq!(fixture.evidence, "synthetic-rust");
    assert_ne!(fixture.cases[0].accept, fixture.cases[1].accept);
    let mut contract = local_message_contract();
    let [sender, receiver] = contract.expected;
    let site = Site {
        entity: fixture.entity,
        instance: sender.instance,
        graph: sender.graph,
        node: Some(fixture.sender_node),
    };
    let topic = u64::from_str_radix(fixture.topic.strip_prefix("0x").unwrap(), 16).unwrap();
    contract.input["graphs"][0]["nodes"][usize::from(fixture.sender_node)]["fields"]["m_params"]
        .as_array_mut()
        .unwrap()
        .push(fixture.extra_parameter);
    let graphs = GraphStore::from_json(&serde_json::to_vec(&contract.input).unwrap()).unwrap();
    let variables = |values: &BTreeMap<u32, i64>| -> Variables {
        values
            .iter()
            .map(|(&id, &value)| (id, Value::Integer(value)))
            .collect()
    };
    for case in fixture.cases {
        let mut host = Host {
            accept: case.accept,
            observed: None,
            routed: None,
        };
        let snapshot = initialize(
            &graphs,
            site.entity,
            Variables::new(),
            vec![
                Root::new(sender.instance, sender.graph),
                Root::new(receiver.instance, receiver.graph),
            ],
            &mut host,
            MAX_INIT_WORK,
        )
        .unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(host.observed, Some((site, topic)));
        assert_eq!(host.routed, Some(variables(&fixture.parameters)));
        assert_eq!(
            snapshot.instances[&sender.instance].variables,
            variables(&sender.variables)
        );
        assert_eq!(
            snapshot.instances[&receiver.instance].variables,
            variables(&case.receiver_variables)
        );
    }
}

#[test]
fn message_receiver_resolves_all_bindings_before_writes_or_state_exit() {
    #[derive(Deserialize)]
    struct BindingFixture {
        entity: u32,
        sender: u32,
        message: u64,
        parameters: BTreeMap<u32, i64>,
        initial: BTreeMap<u32, i64>,
        outputs: Vec<(String, u32)>,
        child_abort_write: i64,
        malformed_issue: String,
        cases: Vec<BindingCase>,
        accepted: BTreeMap<u32, Option<i64>>,
    }

    #[derive(Deserialize)]
    struct BindingCase {
        name: String,
        stateful: bool,
        malformed: Option<Malformed>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Malformed {
        Parameter,
        Sender,
    }

    const GRAPH: u32 = 913;
    const ROOT: u16 = 1;
    const CONTINUED: u32 = 23;
    const SENDER_OUTPUT: u32 = 28;
    const SECOND_SENDER_OUTPUT: u32 = 29;

    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-local-message-v1.json"
    )))
    .unwrap();
    let fixture: BindingFixture =
        serde_json::from_value(fixture["receiver_bindings"].clone()).unwrap();
    let parameters: Variables = fixture
        .parameters
        .into_iter()
        .map(|(key, value)| (key, Value::Integer(value)))
        .collect();

    for case in fixture.cases {
        let mut fields = json!({
            "m_gameMessage": {"m_gameMessage": format!("0x{:016X}", fixture.message)},
            "m_params": fixture.outputs.iter().map(|(key, variable)| json!({
                "m_B5051BCE": key, "m_out_Var": var(*variable, false)
            })).collect::<Vec<_>>(),
        });
        if case.stateful {
            fields["m_33DA5163"] = plug(&[(2, "m_beginPlug")], &[1]);
            fields["m_452862E6"] = plug(&[(1, "m_inPlug")], &[]);
        } else {
            fields["m_outPlug"] = plug(&[(1, "m_inPlug")], &[]);
            fields["m_B60ABDA4"] = var(SENDER_OUTPUT, false);
            fields["m_FF703F20"] = var(SECOND_SENDER_OUTPUT, false);
        }
        match case.malformed {
            Some(Malformed::Parameter) => {
                fields["m_params"][1]["m_out_Var"]["m_identifier"] = json!(-1)
            }
            Some(Malformed::Sender) => fields["m_FF703F20"]["m_identifier"] = json!(-1),
            None => (),
        }
        let class = if case.stateful {
            "STUStatescriptStateGameMessageEntry"
        } else {
            "STUStatescriptEntryGameMessage"
        };
        let continuation = node(
            1,
            "STUStatescriptActionSetVar",
            None,
            json!({"m_out_Var": var(CONTINUED, false), "m_value": true}),
        );
        let mut nodes = vec![
            node(0, class, case.stateful.then_some(0), fields),
            continuation,
        ];
        let (states, entries) = if case.stateful {
            nodes.extend([
                node(
                    2,
                    "STUStatescriptState",
                    Some(1),
                    json!({"m_onAbortPlug": plug(&[(3, "m_inPlug")], &[])}),
                ),
                node(
                    3,
                    "STUStatescriptActionSetVar",
                    None,
                    json!({"m_out_Var": var(21, false), "m_value": fixture.child_abort_write}),
                ),
            ]);
            (json!([0, 2]), json!([]))
        } else {
            (json!([]), json!([0]))
        };
        let graph = graph(GRAPH, nodes, states, entries);
        let mut root = Root::listener(ROOT, GRAPH, case.stateful.then_some(0));
        root.variables = fixture
            .initial
            .iter()
            .map(|(&key, &value)| (key, Value::Integer(value)))
            .collect();
        let mut component = Component::start(
            Arc::new(store(vec![graph])),
            fixture.entity,
            Variables::new(),
            vec![root],
            0,
            &mut LocalOnlyWorld,
            MAX_INIT_WORK,
        )
        .unwrap();
        let before = component.snapshot().unwrap();
        assert!(before.diagnostics.is_empty(), "{}", case.name);
        if case.stateful {
            assert!(before.instances[&ROOT].states[&1].active, "{}", case.name);
        }

        assert_eq!(
            component
                .queue_entity_message_from(fixture.sender, fixture.message, parameters.clone())
                .unwrap(),
            1,
            "{}",
            case.name
        );
        component.run_now(&mut LocalOnlyWorld).unwrap();

        let snapshot = component.snapshot().unwrap();
        let instance = &snapshot.instances[&ROOT];
        let rejected = case.malformed.is_some();
        for (&variable, &value) in &fixture.initial {
            let expected = if rejected {
                Value::Integer(value)
            } else {
                fixture.accepted[&variable].map_or(Value::Null, Value::Integer)
            };
            assert_eq!(
                instance.variables.get(&variable),
                Some(&expected),
                "{}",
                case.name
            );
        }
        if rejected {
            assert!(
                matches!(
                    snapshot.diagnostics.as_slice(),
                    [Diagnostic { issue: Issue::Expression(crate::script_expr::EvalError::MalformedConfig(issue)), .. }]
                        if *issue == fixture.malformed_issue
                ),
                "{}: {:?}",
                case.name,
                snapshot.diagnostics
            );
        } else {
            assert!(snapshot.diagnostics.is_empty(), "{}", case.name);
        }
        assert_eq!(
            instance.variables.get(&CONTINUED),
            (!rejected).then_some(&Value::Bool(true)),
            "{}",
            case.name
        );
        let expected_sender =
            (!case.stateful && !rejected).then_some(Value::Entity(fixture.sender));
        for key in [SENDER_OUTPUT, SECOND_SENDER_OUTPUT] {
            assert_eq!(
                instance.variables.get(&key),
                expected_sender.as_ref(),
                "{}",
                case.name
            );
        }
        if case.stateful {
            assert_eq!(instance.states[&1].active, rejected, "{}", case.name);
        }
    }
}
#[test]
fn body_death_exposes_only_the_terminal_hits_authored_tags_to_the_death_entry() {
    let fixture = graph(
        67,
        vec![node(
            0,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage":{"m_gameMessage":"0x024000000000003E"},
                "m_params":[{"m_B5051BCE":"0x0A4000000000003D","m_out_Var":var(607,true)}]
            }),
        )],
        json!([]),
        json!([0]),
    );
    let mut component = Component::start(
        Arc::new(store(vec![fixture])),
        41,
        Variables::new(),
        vec![Root::new(1, 67)],
        10,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let mut tags = HitTags::EMPTY;
    assert!(tags.push(0x0d80_0000_0000_3a01));
    assert!(tags.push(0x0d80_0000_0000_4af2));
    assert_eq!(
        component
            .queue_body_death_with_tags(42, false, None, tags, None)
            .unwrap(),
        1
    );
    component.run_now(&mut EmptyWorld).unwrap();
    assert_eq!(
        component.snapshot().unwrap().variables[&607],
        Value::Array(vec![
            Value::Asset(0x0d80_0000_0000_3a01),
            Value::Asset(0x0d80_0000_0000_4af2),
        ])
    );
    assert_eq!(component.queue_body_death(0, false, None, None).unwrap(), 1);
    component.run_now(&mut EmptyWorld).unwrap();
    assert_eq!(
        component.snapshot().unwrap().variables[&607],
        Value::Array(vec![])
    );
}
#[test]
fn placement_message_reaches_an_ordinary_receiver_on_its_next_frame() {
    let source = 0x8000_0007;
    let message = RoomMessage {
        id: 0x0240_0000_0000_0301,
        parameters: Variables::new(),
    };
    let receiver = node(
        0,
        "STUStatescriptEntryGameMessage",
        None,
        json!({
            "m_gameMessage": {"m_gameMessage": format!("0x{:016X}", message.id)},
            "m_B60ABDA4": var(28, false),
        }),
    );
    let mut component = Component::start(
        Arc::new(store(vec![graph(1, vec![receiver], json!([]), json!([0]))])),
        4242,
        Variables::new(),
        vec![Root::new(1, 1)],
        0,
        &mut LocalOnlyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert_eq!(
        component
            .queue_room_message_from(source, message.clone())
            .unwrap(),
        0
    );
    assert_eq!(
        component
            .queue_placement_message_from(source, message)
            .unwrap(),
        1
    );
    component.run_now(&mut LocalOnlyWorld).unwrap();
    assert_eq!(
        component.snapshot().unwrap().instances[&1]
            .variables
            .get(&28),
        None
    );
    component.advance_frame(1, &mut LocalOnlyWorld).unwrap();
    let snapshot = component.snapshot().unwrap();
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    assert_eq!(
        snapshot.instances[&1].variables.get(&28),
        Some(&Value::Entity(source))
    );
}

#[test]
fn directed_message_preserves_sender_and_parameters_at_current_time() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-directed-sender-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let number = |v: &Json| u32::try_from(v.as_u64().unwrap()).unwrap();
    let sender = number(&input["sender"]);
    let now = input["now_ms"].as_u64().unwrap();
    let message = RoomMessage {
        id: 0x0240_0000_0000_0301,
        parameters: Variables::from([
            (9, Value::Integer(input["parameters"][0].as_i64().unwrap())),
            (10, Value::Integer(input["parameters"][1].as_i64().unwrap())),
        ]),
    };
    let receiver = node(
        0,
        "STUStatescriptEntryGameMessage",
        None,
        json!({
            "m_gameMessage": {"m_gameMessage": format!("0x{:016X}", message.id)},
            "m_B60ABDA4": var(28, false),
            "m_params": [
                {"m_B5051BCE":"0x0A4000000000000A","m_out_Var":var(30,false)},
                {"m_B5051BCE":"0x0A40000000000009","m_out_Var":var(29,false)}
            ]
        }),
    );
    let mut vm = Component::start(
        Arc::new(store(vec![graph(1, vec![receiver], json!([]), json!([0]))])),
        number(&input["owner"]),
        Variables::new(),
        vec![Root::new(1, 1), Root::new(2, 1)],
        0,
        &mut LocalOnlyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    vm.advance_clock(now, &mut LocalOnlyWorld).unwrap();
    for (instance, source, topic) in [
        (3, sender, message.id),
        (2, 0, message.id),
        (2, sender, 0),
        (2, sender, message.id + 1),
    ] {
        let mut other = message.clone();
        other.id = topic;
        assert_eq!(vm.queue_graph_message_from(instance, source, other), Ok(0));
    }
    assert_eq!(
        vm.queue_graph_message_from(2, sender, message.clone()),
        Ok(1)
    );
    vm.run_now(&mut LocalOnlyWorld).unwrap();
    assert_eq!(vm.now_ms(), now);
    let snapshot = vm.snapshot().unwrap();
    assert!(snapshot.diagnostics.is_empty());
    assert!(snapshot.instances[&1].variables.is_empty());
    let recipient = u16::try_from(number(&expected["recipient"])).unwrap();
    let vars = snapshot.instances[&recipient].variables.clone();
    assert_eq!(vars[&28], Value::Entity(number(&expected["sender"])));
    for (index, slot) in [29, 30].into_iter().enumerate() {
        assert_eq!(
            vars[&slot],
            Value::Integer(expected["values"][index].as_i64().unwrap())
        );
    }
    assert_eq!(vm.queue_local_instance_message(1, message), Ok(1));
    vm.run_now(&mut LocalOnlyWorld).unwrap();
    let snapshot = vm.snapshot().unwrap();
    assert_eq!(
        snapshot.instances[&1].variables[&28],
        Value::Entity(number(&expected["local_sender"]))
    );
    assert_eq!(snapshot.instances[&2].variables, vars);
}

#[test]
fn scoped_message_counts_only_reachable_receivers_before_dispatch() {
    #[derive(Deserialize)]
    struct Case {
        input: Input,
        expected: Expected,
    }
    #[derive(Deserialize)]
    struct Input {
        owner: u32,
        sender: u32,
        value: i64,
    }
    #[derive(Deserialize)]
    struct Expected {
        excluded: usize,
        broadcast: usize,
        sender: u32,
        value: i64,
    }
    let Case { input, expected } = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-message-scope-v1.json"
    ))
    .unwrap();
    let message = RoomMessage {
        id: 0x0240_0000_0000_0301,
        parameters: Variables::from([(9, Value::Integer(input.value))]),
    };
    let receiver = node(
        0,
        "STUStatescriptEntryGameMessage",
        None,
        json!({
            "m_gameMessage": {"m_gameMessage": format!("0x{:016X}", message.id)},
            "m_B60ABDA4": var(28, false),
            "m_params": [{"m_B5051BCE":"0x0A40000000000009","m_out_Var":var(29,false)}]
        }),
    );
    let mut vm = Component::start(
        Arc::new(store(vec![graph(1, vec![receiver], json!([]), json!([0]))])),
        input.owner,
        Variables::new(),
        vec![
            Root::scoped(1, 1, Arc::default()).into_listener(),
            Root::scoped(2, 1, Arc::new([0].into())).into_listener(),
        ],
        0,
        &mut LocalOnlyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert_eq!(
        vm.queue_graph_message_from(1, input.sender, message.clone()),
        Ok(expected.excluded)
    );
    assert_eq!(
        vm.queue_local_instance_message(1, message.clone()),
        Ok(expected.excluded)
    );
    assert_eq!(
        vm.queue_entity_message_from(input.sender, message.id, message.parameters),
        Ok(expected.broadcast)
    );
    vm.run_now(&mut LocalOnlyWorld).unwrap();
    let snapshot = vm.snapshot().unwrap();
    assert!(snapshot.diagnostics.is_empty());
    assert!(snapshot.instances[&1].variables.is_empty());
    let vars = &snapshot.instances[&2].variables;
    assert_eq!(vars[&28], Value::Entity(expected.sender));
    assert_eq!(vars[&29], Value::Integer(expected.value));
}

#[test]
fn local_handoff_reaches_only_the_selected_instance_on_another_component() {
    #[derive(Deserialize)]
    struct Transfer {
        schema_version: u8,
        case_id: String,
        evidence: String,
        entity: u32,
        now_ms: u64,
        topic: String,
        recipient: u16,
        expected_value: i64,
        cases: [Case; 2],
    }

    #[derive(Deserialize)]
    struct Case {
        accept: bool,
        local_variables: BTreeMap<u32, i64>,
        directed_entries: usize,
    }

    struct Relay {
        accept: bool,
        pending: Option<(Site, RoomMessage)>,
    }

    impl World for Relay {
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn messaging(&self) -> Option<&dyn WorldMessaging> {
            Some(self)
        }
        fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
            Some(self)
        }
    }
    impl WorldMessaging for Relay {
        fn route_local_game_message(&mut self, site: Site, id: u64, params: &Variables) -> bool {
            if self.accept {
                let message = RoomMessage {
                    id,
                    parameters: params.clone(),
                };
                assert!(self.pending.replace((site, message)).is_none());
            }
            self.accept
        }
        fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
            false
        }
        fn route_game_message(
            &mut self,
            _site: Site,
            _message: u64,
            _parameters: &Variables,
        ) -> bool {
            false
        }
        fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
            false
        }
    }

    let fixture: Transfer = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-cross-component-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture.schema_version, 1);
    assert_eq!(fixture.case_id, "statescript-cross-component.synthetic.v1");
    assert_eq!(fixture.evidence, "synthetic-rust");
    assert_ne!(fixture.cases[0].accept, fixture.cases[1].accept);

    let contract = local_message_contract();
    let [sender, local] = contract.expected;
    let source =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&contract.input).unwrap()).unwrap());
    let entry = node(
        0,
        "STUStatescriptEntryGameMessage",
        None,
        json!({
            "m_gameMessage": {"m_gameMessage": fixture.topic},
            "m_B60ABDA4": var(28, false),
            "m_params": [{"m_B5051BCE":"0xF10000000000003D","m_out_Var":var(29,false)}]
        }),
    );
    let destination = Arc::new(store(vec![graph(1, vec![entry], json!([]), json!([0]))]));
    for case in fixture.cases {
        let mut relay = Relay {
            accept: case.accept,
            pending: None,
        };
        let mut target = Component::start(
            destination.clone(),
            fixture.entity,
            Variables::new(),
            vec![Root::new(1, 1), Root::new(fixture.recipient, 1)],
            0,
            &mut LocalOnlyWorld,
            MAX_INIT_WORK,
        )
        .unwrap();
        target
            .advance_clock(fixture.now_ms, &mut LocalOnlyWorld)
            .unwrap();
        let origin = Component::start(
            source.clone(),
            fixture.entity,
            Variables::new(),
            vec![
                Root::new(sender.instance, sender.graph),
                Root::new(local.instance, local.graph),
            ],
            0,
            &mut relay,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = origin.snapshot().unwrap();
        assert!(snapshot.diagnostics.is_empty());
        assert_eq!(
            snapshot.instances[&sender.instance].variables[&10],
            Value::Integer(sender.variables[&10])
        );
        let expected_local: Variables = case
            .local_variables
            .into_iter()
            .map(|(slot, value)| (slot, Value::Integer(value)))
            .collect();
        assert_eq!(
            snapshot.instances[&local.instance].variables,
            expected_local
        );
        assert_eq!(relay.pending.is_some(), case.accept);

        // Forward the captured payload only after the sender has overwritten its input.
        let queued = if let Some((site, message)) = relay.pending {
            assert_eq!(site.instance, sender.instance);
            target
                .queue_graph_message_from(fixture.recipient, site.entity, message)
                .unwrap()
        } else {
            0
        };
        assert_eq!(queued, case.directed_entries);
        target.run_now(&mut LocalOnlyWorld).unwrap();
        assert_eq!(target.now_ms(), fixture.now_ms);
        let result = target.snapshot().unwrap();
        assert!(result.diagnostics.is_empty());
        assert!(result.instances[&1].variables.is_empty());
        let expected = if case.accept {
            Variables::from([
                (28, Value::Entity(fixture.entity)),
                (29, Value::Integer(fixture.expected_value)),
            ])
        } else {
            Variables::new()
        };
        assert_eq!(result.instances[&fixture.recipient].variables, expected);
    }
}

#[test]
fn body_death_preserves_boost_sources_separately_from_the_killing_weapon() {
    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/ray-amplification-surface-v1.json"
    )))
    .unwrap();
    let attribution = &fixture["attribution"];
    let fixture_graph = graph(
        68,
        vec![node(
            0,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage":{"m_gameMessage":"0x024000000000003E"},
                "m_params":[
                    {"m_B5051BCE":"0x0A400000000003E7","m_out_Var":var(608,true)},
                    {"m_B5051BCE":"0x0A400000000003E6","m_out_Var":var(609,true)}]
            }),
        )],
        json!([]),
        json!([0]),
    );
    let mut component = Component::start(
        Arc::new(store(vec![fixture_graph])),
        41,
        Variables::new(),
        vec![Root::new(1, 68)],
        10,
        &mut LocalOnlyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let sources: Vec<u32> = serde_json::from_value(attribution["sources_input"].clone()).unwrap();
    let killer = attribution["killer"].as_u64().unwrap() as u32;
    let weapon = crate::script_graph::asset_guid(&attribution["loadout"]).unwrap();
    component
        .queue_body_death_with_sources(killer, false, Some(weapon), HitTags::EMPTY, &sources, None)
        .unwrap();
    component.run_now(&mut LocalOnlyWorld).unwrap();
    let expected: Vec<u32> =
        serde_json::from_value(attribution["sources_expected"].clone()).unwrap();
    assert_eq!(
        component.snapshot().unwrap().variables[&608],
        Value::Array(expected.into_iter().map(Value::Entity).collect())
    );
    assert_eq!(
        component.snapshot().unwrap().variables[&609],
        Value::Asset(weapon)
    );
    component
        .queue_body_death(killer, false, None, None)
        .unwrap();
    component.run_now(&mut LocalOnlyWorld).unwrap();
    assert_eq!(
        component.snapshot().unwrap().variables[&608],
        Value::Array(vec![])
    );
}
