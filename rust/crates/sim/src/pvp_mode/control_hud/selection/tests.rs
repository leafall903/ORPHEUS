use crate::script_init::*;
use std::sync::Arc;

use super::*;
use crate::{
    script_expr::equal,
    script_init::{MAX_INIT_WORK, Root, Site, World},
    script_wire::Variables,
    world::GAME_MODE_ENTITY,
};

#[derive(Default)]
struct Samples {
    base: i64,
    reads: usize,
    sample: Option<i32>,
    draws: Vec<(i64, i32, i32)>,
}

impl World for Samples {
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
impl WorldEntities for Samples {
    fn fixed_random_index(&mut self, _: Site) -> Option<i64> {
        self.reads += 1;
        Some(self.base)
    }
    fn fixed_random(&mut self, _: Site, index: i64, low: i32, high: i32) -> Option<i32> {
        self.draws.push((index, low, high));
        self.sample.take()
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
#[ignore = "tier:t3a-runtime: requires prepared 104319 mode graphs"]
fn indexed_rotation_follows_authored_watch_and_publisher() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/control-indexed-rotation-v1.json"
    ))
    .unwrap();
    let _dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let mode = 0x0230_0000_0000_0017;
    let graph = graphs
        .graph(graphs.mode_scripts(mode).unwrap().graph.unwrap())
        .unwrap();
    for indexed in [false, true] {
        let mut nodes = BTreeSet::new();
        let selection = StageSelection::bind_for_host(graph, &mut nodes, indexed).unwrap();
        let scope = Arc::new(nodes);
        for case in contract["cases"].as_array().unwrap() {
            let mut world = Samples {
                base: case["base"].as_i64().unwrap(),
                ..Samples::default()
            };
            let mut root = Root::scoped(MODE_ROOT_INSTANCE, graph.index, Arc::clone(&scope));
            root.variables
                .insert(ROUND_NUMBER_INPUT.id, Value::Integer(0));
            let mut component = None;
            let mut expected = Vec::new();
            for (round, stage) in case["stages"].as_array().unwrap().iter().enumerate() {
                if let Some(draw) = case["queries"][round].as_array().filter(|_| indexed) {
                    let int = |i: usize| i32::try_from(draw[i].as_i64().unwrap()).unwrap();
                    expected.push((draw[0].as_i64().unwrap(), int(1), int(2)));
                    world.sample = Some(int(3));
                }
                if round == 0 {
                    component = Some(
                        Component::start(
                            Arc::clone(&graphs),
                            GAME_MODE_ENTITY,
                            Variables::new(),
                            vec![root.clone()],
                            0,
                            &mut world,
                            MAX_INIT_WORK,
                        )
                        .unwrap(),
                    );
                }
                let vm = component.as_mut().unwrap();
                // Rewriting the same round must not resample the watch.
                for _ in 0..2 {
                    vm.set_instance_variable(
                        MODE_ROOT_INSTANCE,
                        ROUND_NUMBER_INPUT.id,
                        Value::Integer(round as i64),
                        &mut world,
                    )
                    .unwrap();
                    vm.run_now(&mut world).unwrap();
                }
                let snapshot = vm.snapshot().unwrap();
                assert!(
                    snapshot.diagnostics.is_empty(),
                    "{:?}",
                    snapshot.diagnostics
                );
                let instance = &snapshot.instances[&MODE_ROOT_INSTANCE];
                assert!(instance.states[&selection.rotation].active);
                assert_eq!(world.reads, expected.len());
                assert_eq!(world.draws, expected);
                assert_eq!(world.sample, None);
                if indexed {
                    let result = &instance.variables[&STAGE];
                    assert!(
                        equal(result, &Value::Integer(stage.as_i64().unwrap())),
                        "{case} round {round}: {result:?}"
                    );
                    assert_eq!(&snapshot.resolved_bindings[&(0, STAGE)], result);
                    let [source] = snapshot.bindings[&(0, STAGE)].as_slice() else {
                        panic!("expected one stage contributor");
                    };
                    assert_eq!(
                        (source.instance, source.raw_state),
                        (MODE_ROOT_INSTANCE, selection.stack)
                    );
                } else {
                    assert_eq!(selection.initial_stage(vm, 3).unwrap(), None);
                }
            }
        }
    }
}
