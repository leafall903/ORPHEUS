use super::*;
use serde::Deserialize;

#[test]
fn synchronized_room_publication_requires_a_networked_state_and_topic_admission() {
    let topic = 0x0240_0000_0000_0035;
    let mut publisher = node(
        0,
        "STU_38EE1100",
        Some(0),
        json!({
            "m_gameMessage": {"m_gameMessage": "0x0240000000000035"},
            "m_67FD6A60": 0,
            "m_target": {"$": "STU_1D719351", "m_111E4A0E": 0, "m_1199BFE0": 1, "m_6A8DB059": 1},
            "m_params": [{"m_B5051BCE": "0x0A40000000000009", "m_value": true}],
        }),
    );
    publisher["remote"] = json!(0);
    let mut fixture = graph(1, vec![publisher.clone()], json!([0]), json!([]));
    fixture["remote"] = json!([0]);
    let mut unsynchronized = publisher;
    unsynchronized["remote"] = json!(-1);
    let graphs = store(vec![
        fixture,
        graph(2, vec![unsynchronized], json!([0]), json!([])),
    ]);
    use crate::script_init::shapes::sampled_room_publication as sample;
    let synchronized = graphs.graph(1).unwrap().state(0).unwrap();
    let unsynchronized = graphs.graph(2).unwrap().state(0).unwrap();
    assert_eq!(
        sample(synchronized, |admitted| admitted == topic),
        Some(topic)
    );
    assert_eq!(sample(synchronized, |admitted| admitted == topic + 1), None);
    assert_eq!(sample(unsynchronized, |_| true), None);
}

#[test]
fn room_publications_accept_only_bounded_flat_parameter_arrays() {
    let parameter = |value| RoomPublication {
        source: Site {
            entity: 0x100,
            instance: 1,
            graph: 0,
            node: None,
        },
        started_ms: 0,
        recipients: None,
        message: RoomMessage {
            id: 0x0240_0000_0000_0001,
            parameters: Variables::from([(1, value)]),
        },
    };
    let rates = parameter(Value::Array(
        [0.125, 0.1875, 0.25].map(Value::Float).to_vec(),
    ));
    assert!(rates.is_valid());
    assert!(!rates.message.is_valid());
    assert!(!parameter(Value::Array(vec![Value::Null; 17])).is_valid());
    assert!(!parameter(Value::Array(vec![Value::Array(Vec::new())])).is_valid());
    assert!(!parameter(Value::Array(vec![Value::Float(f64::NAN)])).is_valid());
}

struct PublicationWorld;

impl World for PublicationWorld {
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        None
    }
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
    fn messaging(&self) -> Option<&dyn WorldMessaging> {
        Some(self)
    }
    fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
        Some(self)
    }
}
impl WorldMessaging for PublicationWorld {
    fn samples_room_publications(&self) -> bool {
        true
    }
    fn send_message(&mut self, _: Site, _: u32, _: u64, _: &Variables) -> bool {
        panic!("a publication must use the sampling path");
    }
    fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
        false
    }
    fn route_game_message(&mut self, _site: Site, _message: u64, _parameters: &Variables) -> bool {
        false
    }
    fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
        false
    }
}

#[derive(Deserialize)]
struct Contract {
    input: Input,
    expected: Vec<Vec<Publication>>,
}

#[derive(Deserialize)]
struct Input {
    source: u32,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    targets: Vec<u32>,
    value: i64,
    #[serde(default)]
    stop: bool,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Publication {
    topic: String,
    targets: Option<Vec<u32>>,
    value: i64,
}

#[test]
fn persistent_room_publications_follow_authored_recipients_and_state_lifetime() {
    let contract: Contract = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-room-publication-v1.json"
    )))
    .unwrap();
    assert_eq!(contract.input.steps.len(), contract.expected.len());
    let publish = |position, topic, target, notify| {
        node(
            position,
            "STU_38EE1100",
            Some(position - 1),
            json!({
                "m_gameMessage":{"m_gameMessage":topic},
                "m_67FD6A60":notify,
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
                json!({"m_outPlug":plug(&[(1, "m_beginPlug"), (2, "m_beginPlug")], &[])}),
            ),
            publish(
                1,
                "0x0240000000000031",
                json!({"$":"STU_9B213168","m_targets":var(40,true)}),
                0,
            ),
            publish(
                2,
                "0x0240000000000032",
                json!({"$":"STU_1D719351","m_111E4A0E":0,"m_1199BFE0":0,"m_6A8DB059":1}),
                0,
            ),
            publish(
                3,
                "0x0240000000000033",
                json!({"$":"STU_1D719351","m_111E4A0E":0,"m_1199BFE0":1,"m_6A8DB059":1}),
                1,
            ),
            publish(
                4,
                "0x0240000000000034",
                json!({"$":"STU_9B213168","m_targets":var(40,true)}),
                1,
            ),
        ],
        json!([1, 2, 3, 4]),
        json!([0]),
    );
    let mut world = PublicationWorld;
    let source = contract.input.source;
    let mut vm = Component::start(
        Arc::new(store(vec![fixture])),
        source,
        Variables::new(),
        vec![Root::new(1, 1)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    for (step, expected) in contract.input.steps.into_iter().zip(contract.expected) {
        vm.set_entity_variable(
            40,
            Value::Array(step.targets.into_iter().map(Value::Entity).collect()),
            &mut world,
        )
        .unwrap();
        vm.set_entity_variable(41, Value::Integer(step.value), &mut world)
            .unwrap();
        vm.set_host_state_active(1, 2, !step.stop, &mut world)
            .unwrap();
        if step.stop {
            for state in [0, 1, 3] {
                vm.set_host_state_active(1, state, false, &mut world)
                    .unwrap();
            }
        } else {
            vm.set_host_state_active(1, 3, true, &mut world).unwrap();
        }
        let actual: Vec<_> = vm
            .room_publications(&mut world)
            .unwrap()
            .into_iter()
            .map(|publication| {
                assert_eq!(publication.source.entity, source);
                assert_eq!(publication.source.instance, 1);
                assert_eq!(publication.started_ms, 0);
                let Value::Integer(value) = publication.message.parameters[&9] else {
                    panic!("expected integer parameter");
                };
                Publication {
                    topic: format!("0x{:016X}", publication.message.id),
                    targets: publication.recipients,
                    value,
                }
            })
            .collect();
        assert_eq!(actual, expected);
        assert!(vm.snapshot().unwrap().diagnostics.is_empty());
    }
}

#[test]
fn persistent_room_publications_admit_repeated_identical_float_slots() {
    let contract: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-room-publication-v1.json"
    )))
    .unwrap();
    for case in contract["repeated_slot_cases"].as_array().unwrap() {
        let operands: Vec<_> = if let Some(values) = case["float_operands"].as_array() {
            values
                .iter()
                .map(|value| json!({"$":"STUConfigVarFloat", "m_EE729DCB":0, "m_value":value}))
                .collect()
        } else {
            case["dynamic_operands"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| var(id.as_u64().unwrap() as u32, true))
                .collect()
        };
        let parameters: Vec<_> = operands
            .into_iter()
            .map(|value| json!({"m_B5051BCE":"0x0A4000000000000A", "m_value":value}))
            .collect();
        let graphs = store(vec![graph(
            1,
            vec![node(
                0,
                "STU_38EE1100",
                Some(0),
                json!({
                    "m_gameMessage":{"m_gameMessage":"0x0240000000000031"},
                    "m_67FD6A60":0,
                    "m_target":{"$":"STU_9B213168","m_targets":var(40,true)},
                    "m_params":parameters
                }),
            )],
            json!([0]),
            json!([]),
        )]);
        let publication = graphs.graph(1).unwrap().state(0).unwrap();
        assert!(!publication.valid_message_parameters(usize::MAX));
        let expected = case["expected"].as_f64();
        assert_eq!(
            crate::script_init::shapes::sampled_room_publication(publication, |_| false).is_some(),
            expected.is_some()
        );
        if let Some(expected) = expected {
            let mut world = PublicationWorld;
            let mut vm = Component::start(
                Arc::new(graphs),
                400,
                Variables::from([(40, Value::Entity(601))]),
                vec![Root::new(1, 1)],
                0,
                &mut world,
                MAX_INIT_WORK,
            )
            .unwrap();
            vm.set_host_state_active(1, 0, true, &mut world).unwrap();
            let publications = vm.room_publications(&mut world).unwrap();
            let [publication] = publications.as_slice() else {
                panic!("expected one publication: {publications:?}");
            };
            assert_eq!(publication.recipients.as_deref(), Some(&[601][..]));
            assert_eq!(
                publication.message.parameters,
                Variables::from([(10, Value::Float(expected))])
            );
            assert!(vm.snapshot().unwrap().diagnostics.is_empty());
        }
    }
}

#[test]
fn routed_room_publications_restore_subscription_defaults_after_withdrawal() {
    check_subscription_contract(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-room-subscription-v1.json"
    )));
}

#[test]
fn room_publication_filters_run_before_source_selection_and_binding() {
    check_subscription_contract(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-filtered-room-subscription-v1.json"
    )));
}

#[test]
fn room_publication_reenters_flagged_subscriptions_only_when_sender_changes() {
    check_subscription_contract(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-room-subscription-sender-v1.json"
    )));
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn authored_route_door_receives_directed_publication_and_restores_defaults() {
    use crate::script_expr::{Scope, Variable};

    const TOPIC: u64 = 0x0240_0000_0000_0702;
    let runtime = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let data = runtime.join("data");
    let maps: Json = serde_json::from_reader(std::io::BufReader::new(
        std::fs::File::open(data.join("game_maps_174.json")).unwrap(),
    ))
    .unwrap();
    let door = maps["0x08000000000002C3"]["escort_room_placeables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["placeable"] == 1947)
        .unwrap();
    let binding = &door["script_bindings"][0];
    let graph = binding["graph"].as_u64().unwrap() as u32;
    let graphs = Arc::new(GraphStore::load(data.join("game_graphs_174.json.gz")).unwrap());
    let mut root = Root::new(1, graph);
    for (id, value) in binding["variables"].as_object().unwrap() {
        root.variables.insert(
            id.parse().unwrap(),
            crate::script_expr::evaluate(value, &mut crate::script_expr::EmptyContext).unwrap(),
        );
    }
    let wire = 0x8000_0000 | 1947;
    let mut world = PublicationWorld;
    let mut vm = Component::start_with_public_schema(
        graphs,
        wire,
        Variables::new(),
        vec![root],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let publication = |node, recipients, open| RoomPublication {
        source: Site {
            entity: 400,
            graph: 0x0f4a,
            instance: 1,
            node: Some(node),
        },
        started_ms: 0,
        recipients: Some(recipients),
        message: RoomMessage {
            id: TOPIC,
            parameters: Variables::from([
                (0x03c5, Value::Bool(open)),
                (0x03c4, Value::Bool(false)),
                (0x03c3, Value::Bool(false)),
            ]),
        },
    };
    for (publications, open) in [
        (vec![publication(1, vec![wire + 1], true)], false),
        (vec![publication(1, vec![wire], true)], true),
        (vec![publication(2, vec![wire], false)], false),
        (vec![publication(1, vec![wire], true)], true),
        (vec![], false),
    ] {
        vm.reconcile_room_publications(&publications, &mut world)
            .unwrap();
        assert_eq!(
            vm.resolved_variable(
                1,
                Variable {
                    scope: Scope::Instance,
                    id: 8869,
                },
            ),
            Some(Value::Bool(open)),
        );
        let snapshot = vm.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
    }
}

#[test]
fn collecting_room_subscription_routes_nested_recipients_and_restores_defaults() {
    use crate::script_expr::{Scope, Variable};

    const INPUT: u64 = 0x0240_0000_0000_0031;
    const OUTPUT: u64 = 0x0240_0000_0000_0032;
    let graph = graph(
        12,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug": plug(&[(1, "m_beginPlug")], &[])
                }),
            ),
            node(
                1,
                "STUStatescriptStateGameMessageEntry",
                Some(0),
                json!({
                    "m_gameMessage": {"m_gameMessage": format!("0x{INPUT:016X}")},
                    "m_39B47960": 1,
                    "m_params": [{"m_B5051BCE":"0x0A40000000000009","m_out_Var":var(21, false)}],
                    "m_subgraphPlug": plug(&[(2, "m_beginPlug")], &[1])
                }),
            ),
            node(
                2,
                "STU_38EE1100",
                Some(1),
                json!({
                    "m_gameMessage": {"m_gameMessage": format!("0x{OUTPUT:016X}")},
                    "m_67FD6A60": 0,
                    "m_target": {"$":"STU_9B213168", "m_targets":var(21, false)}
                }),
            ),
        ],
        json!([1, 2]),
        json!([0]),
    );
    let mut world = PublicationWorld;
    let mut root = Root::new(1, 12);
    let default = Value::Array(Vec::new());
    root.variables.insert(21, default.clone());
    let mut vm = Component::start(
        Arc::new(store(vec![graph])),
        0x100,
        Variables::new(),
        vec![root],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let publish = |entity, started_ms, targets: &[u32], recipients| RoomPublication {
        source: Site {
            entity,
            graph: 10,
            instance: 1,
            node: Some(7),
        },
        started_ms,
        recipients: Some(vec![recipients]),
        message: RoomMessage {
            id: INPUT,
            parameters: Variables::from([(
                9,
                Value::Array(targets.iter().copied().map(Value::Entity).collect()),
            )]),
        },
    };
    let later = publish(0x101, 2, &[0x300, 0x301], 0x100);
    let earlier = publish(0x102, 1, &[0x302, 0x300], 0x100);
    let unrelated = publish(0x103, 0, &[0x303], 0x200);
    for (sample, expected) in [
        (
            vec![later.clone(), earlier, unrelated],
            vec![0x302, 0x300, 0x301],
        ),
        (vec![later], vec![0x300, 0x301]),
        (Vec::new(), Vec::new()),
    ] {
        vm.reconcile_room_publications(&sample, &mut world).unwrap();
        let output = vm.room_publications(&mut world).unwrap();
        if expected.is_empty() {
            assert!(output.is_empty());
            assert_eq!(
                vm.resolved_variable(
                    1,
                    Variable {
                        scope: Scope::Instance,
                        id: 21
                    }
                ),
                Some(default.clone())
            );
        } else {
            assert_eq!(output.len(), 1);
            assert_eq!(output[0].message.id, OUTPUT);
            assert_eq!(output[0].recipients.as_ref(), Some(&expected));
        }
        assert!(vm.snapshot().unwrap().diagnostics.is_empty());
    }
}

fn check_subscription_contract(fixture: &str) {
    use crate::{
        script_expr::{Scope, Variable},
        script_init::{RoomMessage, RoomPublication},
    };

    #[derive(Deserialize)]
    struct Contract {
        input: SubscriptionInput,
        expected: Vec<Receiver>,
    }
    #[derive(Deserialize)]
    struct SubscriptionInput {
        recipient: u32,
        default_value: i64,
        topic: String,
        #[serde(default)]
        minimum: Option<i64>,
        #[serde(default)]
        restart_on_sender_change: bool,
        steps: Vec<SubscriptionStep>,
    }
    #[derive(Deserialize)]
    struct SubscriptionStep {
        sources: Vec<Source>,
        #[serde(default)]
        end_receiver: bool,
    }
    #[derive(Deserialize)]
    struct Source {
        entity: u32,
        started: u64,
        node: Option<u16>,
        targets: Option<Vec<u32>>,
        value: Option<i64>,
    }
    #[derive(Debug, Deserialize, PartialEq)]
    struct Receiver {
        entity: Option<u32>,
        value: i64,
        present: bool,
        absent: bool,
        present_activations: Option<u16>,
    }

    let fixture: Contract = serde_json::from_str(fixture).unwrap();
    let input = fixture.input;
    let topic = u64::from_str_radix(&input.topic[2..], 16).unwrap();
    let filter = input.minimum.map(|_| {
        json!({
            "$": "STUConfigVarFilter",
            "m_84065FD1": 0,
            "m_93FA1642": null,
            "m_condition": {"$":"STU_919FD47C","m_expression":{
                "m_dynamicVars":[var(9, false), var(22, false)],
                "m_opcodes":[13, 0, 8, 1, 35, 0]
            }}
        })
    });
    let receiver = graph(
        12,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug": plug(&[(1, "m_beginPlug")], &[])
                }),
            ),
            node(
                1,
                "STUStatescriptStateGameMessageEntry",
                Some(0),
                json!({
                    "m_gameMessage":{"m_gameMessage": input.topic},
                    "m_filter": filter,
                    "m_586B4905": u8::from(input.restart_on_sender_change),
                    "m_B60ABDA4": var(20, false),
                    "m_params":[{"m_B5051BCE":"0x0A40000000000009","m_out_Var":var(21, false)}],
                    "m_452862E6": plug(&[(2,"m_beginPlug")], &[1]),
                    "m_33DA5163": plug(&[(3,"m_beginPlug")], &[2])
                }),
            ),
            node(2, "STUStatescriptState", Some(1), json!({})),
            node(3, "STUStatescriptState", Some(2), json!({})),
        ],
        json!([1, 2, 3]),
        json!([0]),
    );
    let mut world = PublicationWorld;
    let mut root = Root::new(1, 12);
    root.variables
        .insert(21, Value::Integer(input.default_value));
    if let Some(minimum) = input.minimum {
        root.variables.insert(22, Value::Integer(minimum));
    }
    let mut vm = Component::start(
        Arc::new(store(vec![receiver])),
        input.recipient,
        Variables::new(),
        vec![root],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert_eq!(input.steps.len(), fixture.expected.len());
    for (step, expected) in input.steps.into_iter().zip(fixture.expected) {
        let publications: Vec<_> = step
            .sources
            .into_iter()
            .map(|source| RoomPublication {
                source: Site {
                    entity: source.entity,
                    graph: 10,
                    instance: 1,
                    node: source.node.or(Some(7)),
                },
                started_ms: source.started,
                recipients: source.targets,
                message: RoomMessage {
                    id: topic,
                    parameters: source
                        .value
                        .into_iter()
                        .map(|value| (9, Value::Integer(value)))
                        .collect(),
                },
            })
            .collect();
        vm.reconcile_room_publications(&publications, &mut world)
            .unwrap();
        if step.end_receiver {
            vm.debug_end_state(1, 0, &mut world).unwrap();
            vm.reconcile_room_publications(&publications, &mut world)
                .unwrap();
        }
        let entity = match vm.resolved_variable(
            1,
            Variable {
                scope: Scope::Instance,
                id: 20,
            },
        ) {
            Some(Value::Entity(entity)) => Some(entity),
            Some(Value::Null) | None => None,
            value => panic!("unexpected source: {value:?}"),
        };
        let Some(Value::Integer(value)) = vm.resolved_variable(
            1,
            Variable {
                scope: Scope::Instance,
                id: 21,
            },
        ) else {
            panic!("expected bound or default value")
        };
        let snapshot = vm.snapshot().unwrap();
        let states = &snapshot.instances[&1].states;
        let actual = Receiver {
            entity,
            value,
            present: states.get(&1).is_some_and(|state| state.active),
            absent: states.get(&2).is_some_and(|state| state.active),
            present_activations: expected
                .present_activations
                .map(|_| states.get(&1).map_or(0, |state| state.activation)),
        };
        assert_eq!(actual, expected);
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn authored_cart_activation_filters_the_section_and_withdraws_its_stack() {
    use crate::script_expr::Scope;

    struct RailWorld(u32);

    impl World for RailWorld {
        fn position(&mut self, _: u32) -> Option<[f64; 3]> {
            None
        }
        fn entity_variable(&mut self, entity: u32, variable: u32) -> Option<Value> {
            match (entity == self.0, variable) {
                (true, 7583) => Some(Value::Float(100.0)),
                (true, 479) => Some(Value::Float(85.0)),
                _ => None,
            }
        }
        fn messaging(&self) -> Option<&dyn WorldMessaging> {
            Some(self)
        }
        fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
            Some(self)
        }
    }
    impl WorldMessaging for RailWorld {
        fn samples_room_publications(&self) -> bool {
            true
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

    let runtime = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let graphs = Arc::new(GraphStore::load(runtime.join("data/game_graphs_174.json.gz")).unwrap());
    let topic = 0x0240_0000_0000_0919;
    let cart_graph = 0x1225;
    let cart = 602;
    let mut world = RailWorld(cart);
    let cart_definition = graphs.graph(cart_graph).unwrap();
    let receiver = cart_definition.state(71).unwrap();
    let relay = receiver
        .links("m_452862E6")
        .next()
        .and_then(|(position, _)| position)
        .unwrap();
    let activation = cart_definition.state(34).unwrap();
    let cart_nodes = Arc::new(BTreeSet::from([receiver.pos, relay, activation.pos]));
    for mode in [0x0230_0000_0000_0015, 0x0230_0000_0000_0016] {
        let mode_graph = graphs.mode_scripts(mode).unwrap().graph.unwrap();
        let publisher = graphs.graph(mode_graph).unwrap().state(83).unwrap();
        let mut mode_root = Root::scoped(1, mode_graph, Arc::new(BTreeSet::from([publisher.pos])));
        mode_root.variables.extend([
            (2190, Value::Entity(cart)),
            (10354, Value::Float(1.25)),
            (16160, Value::Float(20.0)),
        ]);
        let mut mode_vm = Component::start(
            Arc::clone(&graphs),
            400,
            Variables::from([
                (10548, Value::Integer(0)),
                (
                    12376,
                    Value::Array(vec![
                        Value::Entity(601),
                        Value::Entity(603),
                        Value::Entity(604),
                    ]),
                ),
                (18600, Value::Bool(true)),
            ]),
            vec![mode_root],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let mut cart_root = Root::scoped(1, cart_graph, Arc::clone(&cart_nodes));
        cart_root.variables.extend([
            (12454, Value::Integer(1)),
            (12455, Value::Integer(2)),
            (10354, Value::Float(1.0)),
        ]);
        let mut cart_vm = Component::start(
            Arc::clone(&graphs),
            cart,
            Variables::from([(699, Value::Bool(false))]),
            vec![cart_root],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        mode_vm
            .set_host_state_active(1, 83, true, &mut world)
            .unwrap();
        cart_vm
            .set_host_state_active(1, 71, true, &mut world)
            .unwrap();
        let active = Variable {
            scope: Scope::Entity,
            id: 699,
        };
        let rate = Variable {
            scope: Scope::Instance,
            id: 10354,
        };
        let short_section = Variable {
            scope: Scope::Instance,
            id: 13158,
        };
        let final_section = Variable {
            scope: Scope::Instance,
            id: 30818,
        };
        for (section, eligible) in [(0, false), (1, true), (2, true), (3, false), (2, true)] {
            mode_vm
                .set_entity_variable(10548, Value::Integer(section), &mut world)
                .unwrap();
            let publications = mode_vm.room_publications(&mut world).unwrap();
            let [publication] = publications.as_slice() else {
                panic!(
                    "expected one authored publication for mode {mode:016X} in section {section}; got {publications:?}, diagnostics: {:?}",
                    mode_vm.snapshot().unwrap().diagnostics
                );
            };
            assert_eq!(publication.source.entity, 400);
            assert_eq!(publication.recipients.as_deref(), Some([cart].as_slice()));
            assert_eq!(publication.message.id, topic);
            assert_eq!(publication.message.parameters.len(), 4);
            assert_eq!(
                publication.message.parameters[&0x45e],
                Value::Integer(section)
            );
            assert_eq!(publication.message.parameters[&0x6a], Value::Float(1.25));
            assert_eq!(
                publication.message.parameters[&0x55c],
                Value::Bool(section >= 2)
            );
            assert_eq!(
                publication.message.parameters[&0x918],
                Value::Bool(section == 2)
            );
            cart_vm
                .reconcile_room_publications(&publications, &mut world)
                .unwrap();
            assert_eq!(
                cart_vm.resolved_variable(1, active),
                Some(Value::Bool(eligible))
            );
            assert_eq!(
                cart_vm.resolved_variable(1, rate),
                Some(Value::Float(if eligible { 1.25 } else { 1.0 }))
            );
            for (variable, parameter) in [(short_section, 0x55c), (final_section, 0x918)] {
                let expected = if eligible {
                    publication.message.parameters[&parameter].clone()
                } else {
                    Value::Null
                };
                assert_eq!(cart_vm.resolved_variable(1, variable), Some(expected));
            }
        }
        mode_vm
            .set_host_state_active(1, 83, false, &mut world)
            .unwrap();
        let publications = mode_vm.room_publications(&mut world).unwrap();
        assert!(publications.is_empty());
        cart_vm
            .reconcile_room_publications(&publications, &mut world)
            .unwrap();
        assert_eq!(
            cart_vm.resolved_variable(1, active),
            Some(Value::Bool(false))
        );
        assert_eq!(cart_vm.resolved_variable(1, rate), Some(Value::Float(1.0)));
        for vm in [mode_vm, cart_vm] {
            let diagnostics = &vm.snapshot().unwrap().diagnostics;
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
        }
    }
}

#[test]
fn mixed_room_subscriptions_keep_independent_bindings_and_sender_lifetimes() {
    #[derive(Deserialize)]
    struct Contract {
        input: Input,
        expected: Vec<Expected>,
    }
    #[derive(Deserialize)]
    struct Input {
        recipient: u32,
        default_value: i64,
        // Provider, start time, parameter entity, addressed recipient.
        steps: Vec<Vec<(u32, u64, u32, u32)>>,
    }
    #[derive(Deserialize)]
    struct Expected {
        values: Vec<u32>,
        activations: u16,
    }
    let Contract { input, expected } = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-room-subscription-mixed-v1.json"
    )))
    .unwrap();
    assert_eq!(input.steps.len(), expected.len());
    const TOPIC: u64 = 0x0240_0000_0000_0042;
    let receiver = |index, collection, sender_change| {
        graph(
            index,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({
                        "m_outPlug": plug(&[(1, "m_beginPlug")], &[])
                    }),
                ),
                node(
                    1,
                    "STUStatescriptStateGameMessageEntry",
                    Some(0),
                    json!({
                        "m_gameMessage": {"m_gameMessage": format!("0x{TOPIC:016X}")},
                        "m_39B47960": collection,
                        "m_586B4905": sender_change,
                        "m_params": [{"m_B5051BCE": "0x0A40000000000009", "m_out_Var": var(40, false)}],
                        "m_452862E6": plug(&[(2, "m_beginPlug")], &[1]),
                        "m_33DA5163": plug(&[(3, "m_beginPlug")], &[2])
                    }),
                ),
                node(2, "STUStatescriptState", Some(1), json!({})),
                node(3, "STUStatescriptState", Some(2), json!({})),
            ],
            json!([1, 2, 3]),
            json!([0]),
        )
    };
    let default = Value::Integer(input.default_value);
    let roots = [1, 2, 3]
        .into_iter()
        .map(|instance| {
            let mut root = Root::new(instance, u32::from(instance));
            root.variables.insert(40, default.clone());
            root
        })
        .collect();
    let mut world = PublicationWorld;
    let mut vm = Component::start(
        Arc::new(store(vec![
            receiver(1, 0, 0),
            receiver(2, 1, 0),
            receiver(3, 0, 1),
        ])),
        input.recipient,
        Variables::new(),
        roots,
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    for (step, (sources, expected)) in input.steps.into_iter().zip(expected).enumerate() {
        let publications: Vec<_> = sources
            .into_iter()
            .map(|(entity, started_ms, value, target)| RoomPublication {
                source: Site {
                    entity,
                    graph: 10,
                    instance: 1,
                    node: Some(7),
                },
                started_ms,
                recipients: Some(vec![target]),
                message: RoomMessage {
                    id: TOPIC,
                    parameters: Variables::from([(9, Value::Entity(value))]),
                },
            })
            .collect();
        vm.reconcile_room_publications(&publications, &mut world)
            .unwrap();
        let snapshot = vm.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "step {step}: {:?}",
            snapshot.diagnostics
        );
        let present = !expected.values.is_empty();
        let scalar = expected
            .values
            .first()
            .copied()
            .map(Value::Entity)
            .unwrap_or_else(|| default.clone());
        let collection = if present {
            Value::Array(expected.values.into_iter().map(Value::Entity).collect())
        } else {
            default.clone()
        };
        for (instance, value) in [(1, &scalar), (2, &collection), (3, &scalar)] {
            let root = &snapshot.instances[&instance];
            assert_eq!(
                &root.variables[&40], value,
                "step {step}, instance {instance}"
            );
            assert_eq!(
                root.states.get(&1).is_some_and(|s| s.active),
                present,
                "step {step}"
            );
            assert_eq!(
                root.states.get(&2).is_some_and(|s| s.active),
                !present,
                "step {step}"
            );
        }
        assert_eq!(
            snapshot.instances[&3]
                .states
                .get(&1)
                .map_or(0, |s| s.activation),
            expected.activations,
            "step {step}"
        );
    }
}

mod scoped;
