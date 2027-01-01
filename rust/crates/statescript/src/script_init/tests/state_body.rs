use super::*;

#[derive(Default)]
struct BodyHost {
    loaded: bool,
    reads: std::cell::Cell<usize>,
    outputs: Vec<(u16, u16)>,
}

impl World for BodyHost {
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
    fn entities(&self) -> Option<&dyn WorldEntities> {
        Some(self)
    }
    fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
        Some(self)
    }
}
impl WorldMessaging for BodyHost {
    fn observe_local_game_message(&mut self, site: Site, _: u64) -> bool {
        self.outputs.push((site.instance, site.node.unwrap()));
        true
    }
    fn route_game_message(&mut self, _site: Site, _message: u64, _parameters: &Variables) -> bool {
        false
    }
    fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
        false
    }
}
impl WorldEntities for BodyHost {
    fn has_loaded_players(&self) -> Option<bool> {
        self.reads.set(self.reads.get() + 1);
        Some(self.loaded)
    }
    fn assign_team(&mut self, _site: Site, _entity: u32, _team: i8) -> bool {
        false
    }
    fn write_foreign_entity_variable(
        &mut self,
        _site: Site,
        _target: u32,
        _variable: u32,
        _value: Value,
    ) -> bool {
        false
    }
}

#[test]
fn scoped_body_keeps_begin_and_transitions_without_starting_the_subgraph() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-state-body-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["case_id"], "statescript-state-body-v1");
    // Each observed (instance, sender) records one execution, including repeats.
    let marker = |pos| {
        node(
            pos,
            "STUStatescriptActionSendGameMessage",
            None,
            json!({
                "m_gameMessage":{"$":"STUConfigVarGameMessage","m_gameMessage":"0xF000000000000011"},
                "m_params":[]
            }),
        )
    };
    let nodes = vec![
        node(
            0,
            "STUStatescriptState",
            Some(0),
            json!({
                "m_onBeginPlug":plug(&[(1,"m_inPlug")], &[]),
                "m_subgraphPlug":plug(&[(2,"m_inPlug")], &[]),
                "m_transitionPlug":[plug(&[(3,"m_inPlug")], &[])]
            }),
        ),
        marker(1),
        marker(2),
        node(
            3,
            "STU_3387AB5D",
            None,
            json!({
                "m_condition":contract["condition"], "m_truePlug":plug(&[(4,"m_inPlug")], &[])
            }),
        ),
        marker(4),
    ];
    let mut host = BodyHost::default();
    let mut component = Component::start(
        Arc::new(store(vec![graph(42, nodes, json!([0]), json!([]))])),
        42,
        Variables::new(),
        vec![Root::listener(1, 42, None), Root::listener(2, 42, None)],
        0,
        &mut host,
        MAX_INIT_WORK,
    )
    .unwrap();
    let steps = contract["steps"].as_array().unwrap();
    assert!(!steps.is_empty());
    for step in steps {
        let instance = serde_json::from_value(step["instance"].clone()).unwrap();
        host.loaded = step["loaded"].as_bool().unwrap();
        let reads = host.reads.get();
        let op = step["op"].as_str().unwrap();
        let was_active = component.snapshot().unwrap().instances[&instance]
            .states
            .get(&0)
            .is_some_and(|s| s.active);
        match op {
            "normal" => component.run(&mut host, |vm| vm.begin(StateKey { instance, raw: 0 }, 0)),
            "body" => component.begin_state_body(instance, 0, &mut host),
            "restart" => component.restart_state_body(instance, 0, &mut host),
            "end" => component.end_state(instance, 0, &mut host),
            "poll" => component.poll_state_transitions(instance, 0, &mut host),
            _ => panic!("unknown step {step}"),
        }
        .unwrap();
        component.run_now(&mut host).unwrap();
        if op == "poll" && !was_active {
            assert_eq!(host.reads.get(), reads, "{step}");
        }
        let expected: Vec<(u16, u16)> = serde_json::from_value(step["outputs"].clone()).unwrap();
        assert_eq!(std::mem::take(&mut host.outputs), expected, "{step}");
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{step}: {:?}",
            snapshot.diagnostics
        );
        let active = [1, 2].map(|id| {
            snapshot.instances[&id]
                .states
                .get(&0)
                .is_some_and(|s| s.active)
        });
        assert_eq!(json!(active), step["active"], "{step}");
        assert_eq!(component.now_ms(), 0);
    }
    component.begin_state_body(1, 9, &mut host).unwrap();
    let snapshot = component.snapshot().unwrap();
    assert_eq!(snapshot.diagnostics.len(), 1);
    assert_eq!(snapshot.diagnostics[0].issue, Issue::MissingState(9));
    assert!(host.outputs.is_empty());
}

#[test]
fn passive_root_preserves_initial_state_order_without_replaying_startup() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-listener-states-v1.json"
    ))
    .unwrap();
    let mut nodes = Vec::new();
    for raw in 0..2 {
        nodes.push(node(
            raw,
            "STUStatescriptState",
            Some(raw),
            json!({
                "m_onBeginPlug":plug(&[(raw+2,"m_inPlug")], &[])
            }),
        ));
    }
    for pos in 2..4 {
        nodes.push(node(pos,"STUStatescriptActionSendGameMessage",None,json!({
            "m_gameMessage":{"$":"STUConfigVarGameMessage","m_gameMessage":"0xF000000000000011"},
            "m_params":[]
        })));
    }
    nodes.push(node(
        4,
        "STUStatescriptEntry",
        None,
        json!({"m_outPlug":plug(&[(2,"m_inPlug")], &[])}),
    ));
    let graphs = Arc::new(store(vec![graph(42, nodes, json!([0, 1]), json!([4]))]));
    for (index, order) in contract["orders"].as_array().unwrap().iter().enumerate() {
        let states: Vec<u16> = serde_json::from_value(order.clone()).unwrap();
        let mut host = BodyHost::default();
        let component = Component::start(
            graphs.clone(),
            42,
            Variables::new(),
            vec![
                Root::new(1, 42).into_listener(),
                Root::server_only(42)
                    .into_listener()
                    .with_initial_states(states.clone()),
            ],
            0,
            &mut host,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        assert!(snapshot.diagnostics.is_empty());
        assert!(snapshot.instances[&1].states.is_empty());
        let private = *snapshot.instances.keys().find(|&&id| id != 1).unwrap();
        assert_eq!(snapshot.instances[&private].states.len(), states.len());
        let expected: Vec<u16> =
            serde_json::from_value(contract["expected"][index].clone()).unwrap();
        assert_eq!(
            host.outputs,
            expected
                .into_iter()
                .map(|pos| (private, pos))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn startup_selection_rejects_undeclared_and_out_of_scope_entries() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-startup-selection-v1.json"
    ))
    .unwrap();
    let entry = |pos, action| {
        node(
            pos,
            "STUStatescriptEntry",
            None,
            json!({"m_outPlug":plug(&[(action,"m_inPlug")], &[])}),
        )
    };
    let assign = |pos, slot| {
        node(
            pos,
            "STUStatescriptActionSetVar",
            None,
            json!({"m_out_Var":var(slot,true),"m_value":true}),
        )
    };
    let graphs = Arc::new(store(vec![graph(
        42,
        vec![
            entry(0, 4),
            entry(1, 2),
            assign(2, 42),
            entry(3, 4),
            assign(4, 43),
        ],
        json!([]),
        json!([1, 3]),
    )]));
    let root = Root::scoped(1, 42, Arc::new([0, 1, 2, 4].into_iter().collect())).into_listener();
    let mut component = Component::start(
        graphs,
        42,
        Variables::new(),
        vec![root],
        0,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let now = contract["event_ms"].as_u64().unwrap();
    component.advance_clock(now, &mut EmptyWorld).unwrap();
    for pair in contract["rejected"].as_array().unwrap() {
        let [id, pos]: [u16; 2] = serde_json::from_value(pair.clone()).unwrap();
        assert!(
            !component
                .run_startup_entry(id, pos, &mut EmptyWorld)
                .unwrap()
        );
    }
    assert!(component.snapshot().unwrap().variables.is_empty());
    let [id, pos]: [u16; 2] = serde_json::from_value(contract["selected"].clone()).unwrap();
    assert!(
        component
            .run_startup_entry(id, pos, &mut EmptyWorld)
            .unwrap()
    );
    component.run_now(&mut EmptyWorld).unwrap();
    let snapshot = component.snapshot().unwrap();
    assert_eq!(snapshot.now_ms, now);
    assert!(snapshot.diagnostics.is_empty());
    let slot = serde_json::from_value(contract["expected_slot"].clone()).unwrap();
    assert_eq!(
        snapshot.variables,
        Variables::from([(slot, Value::Bool(true))])
    );
}
