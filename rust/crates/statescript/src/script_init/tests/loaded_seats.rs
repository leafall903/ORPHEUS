use super::*;

struct Seats {
    loaded: Option<bool>,
    slots: Option<(usize, usize)>,
}

impl World for Seats {
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        None
    }
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
    fn entities(&self) -> Option<&dyn WorldEntities> {
        Some(self)
    }
    fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
        Some(self)
    }
}
impl WorldEntities for Seats {
    fn has_loaded_players(&self) -> Option<bool> {
        self.loaded
    }
    fn team_slots(&self, team: u8) -> Option<(usize, usize)> {
        assert_eq!(team, 4);
        self.slots
    }
    fn native(&mut self, _: Site, _: &Json) -> Option<Value> {
        None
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

fn check_query(world: &mut Seats, operand: &Json, expected: Option<bool>) {
    let nodes = vec![
        node(
            0,
            "STUStatescriptEntry",
            None,
            json!({"m_outPlug":plug(&[(1,"m_inPlug")], &[])}),
        ),
        node(
            1,
            "STUStatescriptActionSetVar",
            None,
            json!({"m_out_Var":var(101,true), "m_value":operand}),
        ),
    ];
    let component = Component::start(
        Arc::new(store(vec![graph(42, nodes, json!([]), json!([0]))])),
        42,
        Variables::new(),
        vec![Root::new(1, 42)],
        0,
        world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let snapshot = component.snapshot().unwrap();
    assert_eq!(
        snapshot.variables.get(&101).cloned(),
        expected.map(Value::Bool),
        "{operand}"
    );
    if expected.is_some() {
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
    } else {
        assert_eq!(snapshot.diagnostics.len(), 1);
        assert_eq!(
            snapshot.diagnostics[0].issue,
            Issue::Expression(EvalError::UnsupportedConfig(
                operand["$"].as_str().unwrap().into()
            ))
        );
    }
}

#[test]
fn loaded_seat_predicates_reject_unknown_facts_and_invalid_operands() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-loaded-seats-v1.json"
    ))
    .unwrap();
    for case in contract["cases"].as_array().unwrap() {
        let mut world = Seats {
            loaded: case["loaded"].as_bool(),
            slots: serde_json::from_value(case["slots"].clone()).unwrap(),
        };
        check_query(&mut world, &contract["loaded"], case["loaded"].as_bool());
        check_query(&mut world, &contract["full"], case["full"].as_bool());
    }
    let mut available = Seats {
        loaded: Some(true),
        slots: Some((3, 3)),
    };
    for operand in contract["invalid"].as_array().unwrap() {
        check_query(&mut available, operand, None);
    }
}

#[test]
fn transition_poll_samples_only_the_requested_wait_at_the_current_time() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-loaded-seats-v1.json"
    ))
    .unwrap();
    let poll = &contract["transition_poll"];
    let now = poll["event_ms"].as_u64().unwrap();
    let nodes = vec![
        node(
            0,
            "STUStatescriptEntry",
            None,
            json!({"m_outPlug":plug(&[(1,"m_beginPlug")], &[])}),
        ),
        node(
            1,
            "STUStatescriptState",
            Some(0),
            json!({"m_transitionPlug":[plug(&[(2,"m_inPlug")], &[])]}),
        ),
        node(
            2,
            "STU_3387AB5D",
            None,
            json!({"m_condition":contract["loaded"], "m_truePlug":plug(&[(3,"m_inPlug")], &[])}),
        ),
        node(
            3,
            "STUStatescriptActionSetVar",
            None,
            json!({"m_out_Var":var(101,false),"m_value":true}),
        ),
    ];
    let mut world = Seats {
        loaded: Some(false),
        slots: None,
    };
    let mut component = Component::start(
        Arc::new(store(vec![graph(42, nodes, json!([1]), json!([0]))])),
        42,
        Variables::new(),
        vec![Root::new(1, 42), Root::new(2, 42)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.advance_clock(now, &mut world).unwrap();
    for step in poll["steps"].as_array().unwrap() {
        world.loaded = step["loaded"].as_bool();
        let instance = serde_json::from_value(step["instance"].clone()).unwrap();
        component
            .poll_state_transitions(instance, 0, &mut world)
            .unwrap();
        component.run_now(&mut world).unwrap();
        assert_eq!(component.now_ms(), now);
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        let waiting: [bool; 2] = serde_json::from_value(step["waiting"].clone()).unwrap();
        for (id, active) in [1, 2].into_iter().zip(waiting) {
            let root = &snapshot.instances[&id];
            assert_eq!(root.states[&0].active, active, "{step}");
            assert_eq!(
                root.variables.get(&101),
                (!active).then_some(&Value::Bool(true)),
                "{step}"
            );
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 mode graph"]
fn prepared_opening_uses_loaded_seats_and_both_team_limits() {
    use crate::script_expr::{Context, evaluate};

    struct Room {
        loaded: Option<bool>,
        slots: [Option<(usize, usize)>; 2],
        reads: Vec<u8>,
    }
    impl Context for Room {
        fn has_loaded_players(&mut self) -> Option<bool> {
            self.loaded
        }

        fn team_slots(&mut self, team: u8) -> Option<(usize, usize)> {
            self.reads.push(team);
            self.slots[usize::from(team)]
        }
    }

    let root = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let graphs = GraphStore::load(root.join("data/game_graphs_174.json.gz")).unwrap();
    let mode = graphs.mode_scripts(0x0230_0000_0000_0020).unwrap();
    let graph = graphs.graph(mode.graph.unwrap()).unwrap();
    let loaded = graph.by_rid(172).unwrap();
    let full = graph.by_rid(10).unwrap();
    assert!(
        loaded
            .links("m_truePlug")
            .any(|(pos, plug)| pos == Some(full.pos) && plug == "m_inPlug")
    );
    let mut room = Room {
        loaded: Some(false),
        slots: [None, None],
        reads: Vec::new(),
    };
    let any = &loaded.fields["m_condition"];
    let both = &full.fields["m_condition"];
    assert_eq!(evaluate(any, &mut room), Ok(Value::Bool(false)));
    room.loaded = Some(true);
    assert_eq!(evaluate(any, &mut room), Ok(Value::Bool(true)));
    assert!(room.reads.is_empty());
    assert_eq!(
        evaluate(both, &mut room),
        Err(EvalError::UnsupportedConfig("STU_A5B9EAAD".into()))
    );
    assert_eq!(room.reads, [0]);
    room.reads.clear();
    room.slots[0] = Some((1, 2));
    assert_eq!(evaluate(both, &mut room), Ok(Value::Bool(false)));
    assert_eq!(room.reads, [0]);
    room.slots[0] = Some((2, 2));
    for (second, expected) in [(Some((1, 3)), false), (Some((3, 3)), true)] {
        room.reads.clear();
        room.slots[1] = second;
        assert_eq!(evaluate(both, &mut room), Ok(Value::Bool(expected)));
        assert_eq!(room.reads, [0, 1]);
    }
}
