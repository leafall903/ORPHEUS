use super::*;

struct Rules(Option<bool>);

impl World for Rules {
    fn ruleset_present(&self, id: u32) -> Option<bool> {
        assert_eq!(id, 2548);
        self.0
    }

    fn native(&mut self, _: Site, _: &Json) -> Option<Value> {
        None
    }

    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        None
    }

    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
}

#[test]
fn rule_membership_distinguishes_zero_absence_and_unknown() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-rule-presence-v1.json"
    ))
    .unwrap();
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
            json!({"m_out_Var":var(101,true), "m_value":{"$":"STU_BEDA850F"}}),
        ),
    ];
    let graphs = Arc::new(store(vec![graph(42, nodes, json!([]), json!([0]))]));
    for case in contract["cases"].as_array().unwrap() {
        let local = case["local"].as_i64().map(|n| (2548, Value::Integer(n)));
        let component = Component::start(
            Arc::clone(&graphs),
            42,
            local.into_iter().collect(),
            vec![Root::new(1, 42)],
            0,
            &mut Rules(case["host"].as_bool()),
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        if let Some(expected) = case["expected"].as_bool() {
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
            assert_eq!(
                snapshot.variables.get(&101),
                Some(&Value::Bool(expected)),
                "{case}"
            );
        } else {
            assert!(!snapshot.variables.contains_key(&101));
            assert_eq!(snapshot.diagnostics.len(), 1);
            assert_eq!(
                snapshot.diagnostics[0].issue,
                Issue::Expression(EvalError::UnsupportedConfig("STU_BEDA850F".into()))
            );
        }
    }
}
