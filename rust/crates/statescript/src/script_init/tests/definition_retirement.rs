use super::*;

#[derive(Default)]
struct Definitions(Vec<u32>);

impl World for Definitions {
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        None
    }
    fn admits_definition_retirement(&self, _: Site) -> bool {
        true
    }
    fn retire_definition(&mut self, _: Site, entity: u32) {
        self.0.push(entity);
    }
    fn request_corpse_retirement(&mut self, _: Site, _: u32, _: bool) -> bool {
        panic!("definition retirement reached the corpse service")
    }
}

fn operand(input: &Json) -> Value {
    match input {
        Json::Null => Value::Null,
        Json::Array(values) => Value::Array(values.iter().map(operand).collect()),
        Json::Number(n) => Value::Integer(n.as_i64().unwrap()),
        other => Value::Entity(other["entity"].as_u64().unwrap().try_into().unwrap()),
    }
}

#[test]
fn definition_targets_follow_the_authored_output() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-definition-retirement-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["target_build"], 104319);
    assert_eq!(contract["cases"].as_array().unwrap().len(), 4);
    for case in contract["cases"].as_array().unwrap() {
        let index = 17;
        let position = 12;
        let mut fixture = graph(
            index,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug":plug(&[(position,"m_inPlug")],&[])}),
                ),
                node(
                    position,
                    "STU_523EE38D",
                    None,
                    json!({"m_entity":var(1,true),"m_outPlug":plug(&[(99,"m_inPlug")],&[])}),
                ),
                node(
                    99,
                    "STUStatescriptActionSetVar",
                    None,
                    json!({"m_out_Var":var(90,true),"m_value":{"$":"STUConfigVarBool","m_value":true}}),
                ),
            ],
            json!([]),
            json!([0]),
        );
        fixture["items"] = json!(100);
        fixture["header"]["m_nodesBitCount"] = json!(7);
        let mut host = Definitions::default();
        let snapshot = initialize(
            &store(vec![fixture]),
            31,
            Variables::from([(1, operand(&case["target"]))]),
            vec![Root::new(1, index)],
            &mut host,
            MAX_INIT_WORK,
        )
        .unwrap();
        assert_eq!(json!(host.0), case["requests"]);
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(snapshot.variables.get(&90), Some(&Value::Bool(true)));
    }
}
