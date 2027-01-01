use super::*;

#[derive(Default)]
struct FixedRandom {
    base: Option<i64>,
    sample: Option<i32>,
    index_sites: Vec<Site>,
    draws: Vec<(Site, i64, i32, i32)>,
}

impl World for FixedRandom {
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
impl WorldEntities for FixedRandom {
    fn fixed_random_index(&mut self, site: Site) -> Option<i64> {
        self.index_sites.push(site);
        self.base
    }
    fn fixed_random(&mut self, site: Site, index: i64, low: i32, high: i32) -> Option<i32> {
        self.draws.push((site, index, low, high));
        self.sample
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

fn contract() -> Json {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-fixed-random-query-v1.json"
    ))
    .unwrap()
}

#[test]
fn fixed_random_requires_authored_operands_and_a_host_result() {
    const GRAPH: u32 = 42;
    const RESULT: u32 = 101;
    let site = Site {
        entity: 42,
        instance: 1,
        graph: GRAPH,
        node: Some(1),
    };
    for case in contract()["cases"].as_array().unwrap() {
        let index = if case["use_base"].as_bool().unwrap() {
            json!({"$":"STU_CBF6FF14","m_EE729DCB":0})
        } else {
            var(12, false)
        };
        let sample = json!({
            "$":"STU_4EC41E8A", "m_EE729DCB":0,
            "m_1C002272":var(10,false), "m_52CAFE20":var(11,false), "m_index":index,
        });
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
                json!({"m_out_Var":var(RESULT,true), "m_value":sample}),
            ),
        ];
        let mut world = FixedRandom {
            base: case["base"].as_i64(),
            sample: case["sample"]
                .as_i64()
                .map(|value| i32::try_from(value).unwrap()),
            ..Default::default()
        };
        let mut root = Root::new(1, GRAPH);
        root.variables.extend(
            [(10, "low"), (11, "high"), (12, "index")]
                .into_iter()
                .filter_map(|(id, field)| case[field].as_i64().map(|n| (id, Value::Integer(n)))),
        );
        let component = Component::start(
            Arc::new(store(vec![graph(GRAPH, nodes, json!([]), json!([0]))])),
            site.entity,
            Variables::new(),
            vec![root],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        let label = case["name"].as_str().unwrap();
        let expected = case["expected"].as_i64().map(Value::Integer);
        assert_eq!(
            snapshot.variables.get(&RESULT),
            expected.as_ref(),
            "{label}"
        );
        if let Some(error) = case["error"].as_str() {
            let issue = match error {
                "operand" => EvalError::MalformedConfig("fixed random integer operand"),
                "bounds" => EvalError::MalformedConfig("fixed random bounds"),
                class => EvalError::UnsupportedConfig(class.into()),
            };
            assert_eq!(snapshot.diagnostics.len(), 1, "{label}");
            assert_eq!(snapshot.diagnostics[0].site, site, "{label}");
            assert_eq!(
                snapshot.diagnostics[0].issue,
                Issue::Expression(issue),
                "{label}"
            );
        } else {
            assert!(
                snapshot.diagnostics.is_empty(),
                "{label}: {:?}",
                snapshot.diagnostics
            );
        }
        assert_eq!(
            world.index_sites,
            if case["reads_base"].as_bool().unwrap() {
                vec![site]
            } else {
                Vec::new()
            },
            "{label}"
        );
        let draws: Vec<_> = case["query"]
            .as_array()
            .map(|args| {
                let [index, low, high] = args.as_slice() else {
                    panic!("expected query operands")
                };
                (
                    site,
                    index.as_i64().unwrap(),
                    i32::try_from(low.as_i64().unwrap()).unwrap(),
                    i32::try_from(high.as_i64().unwrap()).unwrap(),
                )
            })
            .into_iter()
            .collect();
        assert_eq!(world.draws, draws, "{label}");
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Control mode graph"]
fn authored_control_rotation_consumes_fixed_random_queries_across_rounds() {
    const ROUND: u32 = 7901;
    const STAGE: u32 = 10146;
    const FIRST_STAGE: u32 = 10149;
    const STAGE_STACK: u16 = 143;
    let dir = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let graphs = Arc::new(GraphStore::load(dir.join("data/game_graphs_174.json.gz")).unwrap());
    let control = 0x0230_0000_0000_0017;
    let mode_graph = graphs.mode_scripts(control).unwrap().graph.unwrap();
    // The startup selector, rotation watch, reachable branch actions and publishing stack.
    let scope = Arc::new(BTreeSet::from([
        98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 267, 268, 269, 377,
    ]));
    for case in contract()["control_rotation"].as_array().unwrap() {
        let base = case["base"].as_i64().unwrap();
        let samples = case["samples"].as_array().unwrap();
        let stages = case["stages"].as_array().unwrap();
        let second_bounds = case["second_bounds"].as_array().unwrap();
        let mut world = FixedRandom {
            base: Some(base),
            sample: Some(i32::try_from(samples[0].as_i64().unwrap()).unwrap()),
            ..Default::default()
        };
        let mut root = Root::scoped(1, mode_graph, Arc::clone(&scope));
        root.variables.insert(ROUND, Value::Integer(0));
        let mut component = Component::start(
            Arc::clone(&graphs),
            42,
            Variables::new(),
            vec![root],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let assert_stage = |component: &Component, round: usize| {
            let snapshot = component.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
            let instance = &snapshot.instances[&1];
            assert!(instance.states[&43].active);
            assert_eq!(instance.states[&42].kind, StateKind::Switch { case: None });
            assert_eq!(
                instance.variables[&FIRST_STAGE],
                Value::Integer(stages[0].as_i64().unwrap())
            );
            let stage = &instance.variables[&STAGE];
            assert!(script_expr::equal(
                stage,
                &Value::Integer(stages[round].as_i64().unwrap())
            ));
            assert_eq!(snapshot.variables[&STAGE], Value::Null);
            assert_eq!(&snapshot.resolved_bindings[&(0, STAGE)], stage);
            let [source] = snapshot.bindings[&(0, STAGE)].as_slice() else {
                panic!("expected one authored stage source");
            };
            assert_eq!((source.instance, source.raw_state), (1, STAGE_STACK));
        };
        assert_stage(&component, 0);
        assert_eq!(world.index_sites.len(), 1);
        assert_eq!(world.draws.len(), 1);
        assert_eq!(
            (world.draws[0].1, world.draws[0].2, world.draws[0].3),
            (base, 0, 2)
        );

        world.sample = Some(i32::try_from(samples[1].as_i64().unwrap()).unwrap());
        component
            .set_instance_variable(1, ROUND, Value::Integer(1), &mut world)
            .unwrap();
        component.run_now(&mut world).unwrap();
        assert_stage(&component, 1);
        assert_eq!(world.index_sites.len(), 2);
        assert_eq!(world.draws.len(), 2);
        let low = i32::try_from(second_bounds[0].as_i64().unwrap()).unwrap();
        let high = i32::try_from(second_bounds[1].as_i64().unwrap()).unwrap();
        assert_eq!(
            (world.draws[1].1, world.draws[1].2, world.draws[1].3),
            (base + 1, low, high)
        );

        world.sample = None;
        component
            .set_instance_variable(1, ROUND, Value::Integer(2), &mut world)
            .unwrap();
        component.run_now(&mut world).unwrap();
        assert_stage(&component, 2);
        assert_eq!(world.index_sites.len(), 2);
        assert_eq!(world.draws.len(), 2);
    }
}
