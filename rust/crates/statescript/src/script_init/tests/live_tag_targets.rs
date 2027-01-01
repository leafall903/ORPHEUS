use super::*;
use std::cell::Cell;

struct Inventory<'a> {
    case: &'a Json,
    tag: u64,
    required: u64,
    queried: Cell<bool>,
}

impl World for Inventory<'_> {
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        None
    }
    fn spatial(&self) -> Option<&dyn WorldSpatial> {
        Some(self)
    }
    fn spatial_mut(&mut self) -> Option<&mut dyn WorldSpatial> {
        Some(self)
    }
    fn entities(&self) -> Option<&dyn WorldEntities> {
        Some(self)
    }
    fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
        Some(self)
    }
}
impl WorldSpatial for Inventory<'_> {
    fn static_target(&self, tag: u64) -> Option<u32> {
        assert_eq!(tag, self.tag);
        self.case["static"].as_u64().map(|n| n as u32)
    }
    fn live_tag_targets(&self, site: Site, tag: u64) -> Option<Vec<u32>> {
        assert_eq!(site.entity, 31);
        assert_eq!(tag, self.tag);
        self.queried.set(true);
        self.case["live"]
            .as_array()
            .map(|rows| rows.iter().map(|n| n.as_u64().unwrap() as u32).collect())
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
    fn body_hardpoint_fallback_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
        None
    }
    fn placement_hardpoint_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
        None
    }
    fn body_bone_point(&mut self, _entity: u32, _bone: u64, _local: [f64; 3]) -> Option<[f64; 3]> {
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
impl WorldEntities for Inventory<'_> {
    fn has_target_tag(&self, _: Site, entity: u32, tag: u64) -> Option<bool> {
        assert_eq!(tag, self.required);
        Some(
            self.case["matching"]
                .as_array()?
                .iter()
                .any(|id| id == entity),
        )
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
fn live_tag_queries_distinguish_ordered_sets_empty_and_unavailable() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-live-tag-targets-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["target_build"], 104319);
    assert_eq!(contract["cases"].as_array().unwrap().len(), 15);
    let guid =
        |name: &str| orpheus_runtime::format::parse_guid(contract[name].as_str().unwrap()).unwrap();
    let literal =
        |name: &str| json!({"$":"STU_357DABBB", "m_7D7C86A1":contract[name], "m_resourceKey":null});
    for case in contract["cases"].as_array().unwrap() {
        let mut world = Inventory {
            case,
            tag: guid("tag"),
            required: guid("required"),
            queried: Cell::new(false),
        };
        let mut config = json!({"$":case["class"],"m_filter":null,"m_8B2A4DF3":null,
            "m_9C7BD8B8":null,"m_B486603E":null});
        let field = if case["required_only"] == true {
            "m_B486603E"
        } else {
            "m_9C7BD8B8"
        };
        config[field] = if case["dynamic"] == true {
            var(1, true)
        } else {
            literal("tag")
        };
        if case["both"] == true {
            config["m_B486603E"] = literal("required");
        }
        if case["exclude"] == true {
            config["m_8B2A4DF3"] = literal("required");
        }
        let input = if case["integer"] == true {
            Value::Integer(1)
        } else {
            Value::Asset(world.tag)
        };
        let graph = graph(
            42,
            vec![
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
                    json!({"m_out_Var":var(101,true),"m_value":config}),
                ),
            ],
            json!([]),
            json!([0]),
        );
        let snapshot = initialize(
            &store(vec![graph]),
            31,
            Variables::from([(1, input)]),
            vec![Root::new(1, 42)],
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        assert_eq!(world.queried.get(), case["skip_live"] != true, "{case}");
        if case["unsupported"] == true {
            assert!(!snapshot.variables.contains_key(&101), "{case}");
            assert_eq!(snapshot.diagnostics.len(), 1, "{case}");
            assert_eq!(
                snapshot.diagnostics[0].issue,
                Issue::Expression(EvalError::UnsupportedConfig(
                    case["class"].as_str().unwrap().into()
                )),
                "{case}"
            );
        } else {
            assert!(
                snapshot.diagnostics.is_empty(),
                "{case} {:?}",
                snapshot.diagnostics
            );
            let entity = |n: &Json| Value::Entity(n.as_u64().unwrap() as u32);
            let expected = match &case["expected"] {
                Json::Array(rows) => Value::Array(rows.iter().map(entity).collect()),
                n => entity(n),
            };
            assert_eq!(snapshot.variables.get(&101), Some(&expected), "{case}");
        }
    }
}

#[test]
fn live_stack_refreshes_only_on_new_samples_until_abort() {
    use crate::script_expr::Scope;

    struct Bodies {
        tag: u64,
        live: Vec<u32>,
        queries: Cell<u64>,
    }
    impl World for Bodies {
        fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, _: u32) -> Option<[f64; 3]> {
            None
        }
        fn spatial(&self) -> Option<&dyn WorldSpatial> {
            Some(self)
        }
        fn spatial_mut(&mut self) -> Option<&mut dyn WorldSpatial> {
            Some(self)
        }
    }
    impl WorldSpatial for Bodies {
        fn live_tag_targets(&self, site: Site, tag: u64) -> Option<Vec<u32>> {
            assert_eq!(site.entity, 31);
            assert_eq!(tag, self.tag);
            self.queries.set(self.queries.get() + 1);
            Some(self.live.clone())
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

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-live-stack-v1.json"
    ))
    .unwrap();
    let guid =
        |name: &str| orpheus_runtime::format::parse_guid(contract[name].as_str().unwrap()).unwrap();
    let mut world = Bodies {
        tag: guid("tag"),
        live: Vec::new(),
        queries: Cell::new(0),
    };
    let count = json!({
        "$":"STU_919FD47C",
        "m_configVars":[{
            "$":"STU_EB216A0B", "m_filter":null, "m_8B2A4DF3":null, "m_B486603E":null,
            "m_9C7BD8B8":{"$":"STU_357DABBB", "m_7D7C86A1":contract["tag"],"m_resourceKey":null}
        }],
        "m_expression":{"m_opcodes":[14,0,18,0]}
    });
    let fixture = graph(
        42,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug":plug(&[(1,"m_beginPlug"),(2,"m_beginPlug")], &[])
                }),
            ),
            node(
                1,
                "STUStatescriptStateStack",
                Some(0),
                json!({
                    "m_out_Var":var(101,true), "m_value":count
                }),
            ),
            // This stack depends only on a local variable and follows changes via notifications.
            node(
                2,
                "STUStatescriptStateStack",
                Some(1),
                json!({
                    "m_out_Var":var(102,true), "m_value":var(101,true)
                }),
            ),
            node(
                3,
                "STUStatescriptEntryGameMessage",
                None,
                json!({
                    "m_gameMessage":{"m_gameMessage":contract["abort"]},
                    "m_outPlug":plug(&[(1,ABORT_PLUG)],&[])
                }),
            ),
        ],
        json!([1, 2]),
        json!([0, 3]),
    );
    let mut component = Component::start(
        Arc::new(store(vec![fixture])),
        31,
        Variables::from([(101, Value::Integer(contract["base"].as_i64().unwrap()))]),
        vec![Root::new(1, 42)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    for row in contract["samples"].as_array().unwrap() {
        let abort = row["abort_before_sample"] == true;
        if abort {
            component
                .queue_message(1, guid("abort"), Variables::new())
                .unwrap();
            component.run_now(&mut world).unwrap();
        }
        world.live = serde_json::from_value(row["live"].clone()).unwrap();
        component
            .advance_clock(row["ms"].as_u64().unwrap(), &mut world)
            .unwrap();
        assert_eq!(
            world.queries.get(),
            row["queries"].as_u64().unwrap(),
            "{row}"
        );
        if abort {
            assert!(component.machine.ticking.is_empty());
        } else {
            let ticks = &component.machine.ticking[&1];
            assert_eq!(ticks.len(), 1);
            assert!(ticks.contains_key(&0));
        }
        for id in [101, 102] {
            let variable = Variable {
                scope: Scope::Entity,
                id,
            };
            assert_eq!(
                component.resolved_variable(1, variable),
                Some(Value::Integer(row["count"].as_i64().unwrap())),
                "{row}"
            );
        }
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        assert!(snapshot.instances[&1].states[&1].active);
    }
}
