use std::collections::BTreeSet;

use serde::Deserialize;

use super::*;

#[derive(Default)]
struct RailWorld {
    binding: Option<Site>,
    balance: f64,
    commands: Vec<(u64, Option<f64>)>,
    messages: Vec<(Site, Option<u32>, RoomMessage)>,
}

impl World for RailWorld {
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        None
    }
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
    fn movement(&self) -> Option<&dyn WorldMovement> {
        Some(self)
    }
    fn movement_mut(&mut self) -> Option<&mut dyn WorldMovement> {
        Some(self)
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
impl WorldMovement for RailWorld {
    fn has_rail_speed(&self, site: Site) -> bool {
        self.binding == Some(site)
    }
    fn set_rail_speed(&mut self, site: Site, at: u64, speed: Option<f64>) -> bool {
        assert_eq!(self.binding, Some(site));
        self.commands.push((at, speed));
        true
    }
    fn apply_velocity_ops(&mut self, _site: Site, _frame: u32, _ops: &[VelocityOp]) -> bool {
        false
    }
    fn queue_blink(&mut self, _site: Site, _frame: u32, _distance: f64, _dur: f64) -> bool {
        false
    }
    fn record_recall_sample(&mut self, _site: Site, _window_secs: f64) -> bool {
        false
    }
    fn execute_recall(
        &mut self,
        _site: Site,
        _frame: u32,
        _lookback: f64,
        _dur: f64,
    ) -> Option<[f64; 3]> {
        None
    }
    fn apply_rigid_teleport(&mut self, _site: Site, _relocation: Relocation) -> bool {
        false
    }
    fn apply_physics_explosion(&mut self, _site: Site, _request: PhysicsExplosion) -> bool {
        false
    }
    fn known_position(&self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn queue_scripted_motion(
        &mut self,
        _site: Site,
        _frame: u32,
        _motion: ScriptedMotion,
    ) -> Option<bool> {
        None
    }
    fn set_surface_target_mode(&mut self, _site: Site, _mode: Option<SurfaceTargetMode>) -> bool {
        false
    }
    fn creation_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn forward(&self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn authored_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn authored_forward(&self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn set_wall_contact_state(&mut self, _site: Site, _contact: bool) -> Option<WallContactState> {
        None
    }
    fn reset_movement_state(&mut self, _site: Site, _frame: u32, _mode: u8) -> bool {
        false
    }
    fn edit_velocity(
        &mut self,
        _site: Site,
        _frame: u32,
        _value: crate::script_wire::Value,
        _cap: bool,
    ) -> bool {
        false
    }
    fn cap_horizontal_velocity(&mut self, _site: Site, _frame: u32, _cap: f64) -> bool {
        false
    }
    fn apply_velocity_impulse(
        &mut self,
        _site: Site,
        _frame: u32,
        _vertical: f64,
        _delta: [f64; 3],
    ) -> bool {
        false
    }
    fn set_cinematic_aim_lock(&mut self, _site: Site, _active: bool) -> bool {
        false
    }
    fn set_captured_aim_lock(&mut self, _site: Site, _degrees: Option<[f64; 2]>) -> bool {
        false
    }
    fn set_pitch_lock(&mut self, _site: Site, _degrees: Option<f64>) -> bool {
        false
    }
}
impl WorldMessaging for RailWorld {
    fn send_message(&mut self, site: Site, target: u32, id: u64, parameters: &Variables) -> bool {
        self.messages.push((
            site,
            Some(target),
            RoomMessage {
                id,
                parameters: parameters.clone(),
            },
        ));
        true
    }
    fn route_game_message(&mut self, site: Site, id: u64, parameters: &Variables) -> bool {
        self.messages.push((
            site,
            None,
            RoomMessage {
                id,
                parameters: parameters.clone(),
            },
        ));
        true
    }
    fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
        false
    }
    fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
        false
    }
}
impl WorldEntities for RailWorld {
    fn native(&mut self, _: Site, config: &Json) -> Option<Value> {
        (config["$"] == "STU_B182C5C9").then_some(Value::Float(self.balance))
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

#[derive(Deserialize)]
struct Contract {
    input: Input,
    expected: Expected,
}

#[derive(Deserialize)]
struct Input {
    entity: u32,
    variable: u32,
    initial_speed: f64,
    changed_speeds: Vec<Option<f64>>,
    withdraw_at_ms: u64,
}

#[derive(Deserialize)]
struct Expected {
    commands: Vec<(u64, Option<f64>)>,
    without_rail_binding: Vec<(u64, Option<f64>)>,
}

#[test]
fn rail_state_updates_its_signed_command_and_withdraws_on_parent_exit() {
    let contract: Contract = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-rail-speed-v1.json"
    )))
    .unwrap();
    let input = contract.input;
    let graphs = Arc::new(store(vec![graph(
        29,
        vec![
            node(
                0,
                "STUStatescriptState",
                Some(0),
                json!({"m_subgraphPlug": plug(&[(1, "m_beginPlug")], &[1])}),
            ),
            node(
                1,
                "STU_49FE0019",
                Some(1),
                json!({"m_speed": var(input.variable, false)}),
            ),
        ],
        json!([0, 1]),
        json!([]),
    )]));
    let site = Site {
        entity: input.entity,
        instance: 1,
        graph: 29,
        node: Some(1),
    };
    for (binding, expected) in [
        (Some(site), contract.expected.commands),
        (None, contract.expected.without_rail_binding),
    ] {
        let mut world = RailWorld {
            binding,
            ..RailWorld::default()
        };
        let mut root = Root::new(1, site.graph);
        root.variables
            .insert(input.variable, Value::Float(input.initial_speed));
        let mut vm = Component::start(
            Arc::clone(&graphs),
            site.entity,
            Variables::new(),
            vec![root],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        vm.set_host_state_active(1, 0, true, &mut world).unwrap();
        vm.run_now(&mut world).unwrap();
        assert_eq!(active(vm.snapshot().unwrap(), 1), [0, 1]);
        for &speed in &input.changed_speeds {
            let value = speed.map_or(Value::Null, Value::Float);
            vm.set_instance_variable(1, input.variable, value, &mut world)
                .unwrap();
            vm.run_now(&mut world).unwrap();
        }
        vm.advance_clock(input.withdraw_at_ms, &mut world).unwrap();
        vm.set_host_state_active(1, 0, false, &mut world).unwrap();
        vm.set_instance_variable(1, input.variable, Value::Float(5.0), &mut world)
            .unwrap();
        vm.run_now(&mut world).unwrap();
        vm.advance_clock(input.withdraw_at_ms + FRAME_MS, &mut world)
            .unwrap();
        let snapshot = vm.snapshot().unwrap();
        assert!(active(snapshot, 1).is_empty());
        if binding.is_some() {
            assert_eq!(snapshot.diagnostics.len(), 1);
            assert_eq!(
                snapshot.diagnostics[0].issue,
                Issue::UnsupportedField("rail speed")
            );
        } else {
            assert!(snapshot.diagnostics.is_empty());
        }
        assert_eq!(world.commands, expected);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn authored_cart_push_switch_drives_and_releases_the_rail_command() {
    let runtime = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let graphs = Arc::new(GraphStore::load(runtime.join("data/game_graphs_174.json.gz")).unwrap());
    let graph = graphs.graph(0x1225).unwrap();
    let mut root = Root::scoped(
        1,
        graph.index,
        Arc::new(BTreeSet::from(
            [1, 4, 5].map(|state| graph.state(state).unwrap().pos),
        )),
    );
    root.variables.extend([
        (573, Value::Array(Vec::new())),
        (3033, Value::Bool(false)),
        (6815, Value::Array(vec![Value::Entity(100)])),
        (7779, Value::Float(1.25)),
        (9083, Value::Float(0.1)),
        (9671, Value::Float(0.8)),
    ]);
    let site = Site {
        entity: 821,
        instance: 1,
        graph: graph.index,
        node: Some(graph.state(4).unwrap().pos),
    };
    let mut world = RailWorld {
        binding: Some(site),
        balance: 0.5,
        ..RailWorld::default()
    };
    let mut vm = Component::start(
        graphs,
        site.entity,
        Variables::new(),
        vec![root],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    vm.set_host_state_active(1, 5, true, &mut world).unwrap();
    vm.run_now(&mut world).unwrap();
    assert!(world.commands.is_empty());
    let assert_speed = |world: &RailWorld, expected: f64| {
        let speed = world.commands.last().and_then(|(_, speed)| *speed).unwrap();
        assert!(
            (speed - expected).abs() < 1e-6,
            "speed {speed}, expected {expected}"
        );
    };
    for (count, expected) in [(1, 1.5), (2, 1.75), (3, 2.0), (4, 2.0)] {
        let eligible = (100..100 + count).map(Value::Entity).collect();
        vm.set_instance_variable(1, 573, Value::Array(eligible), &mut world)
            .unwrap();
        vm.run_now(&mut world).unwrap();
        assert_speed(&world, expected);
    }
    vm.set_instance_variable(1, 7779, Value::Float(1.0), &mut world)
        .unwrap();
    vm.run_now(&mut world).unwrap();
    assert_speed(&world, 1.6);
    world.balance = 0.75;
    vm.advance_clock(FRAME_MS, &mut world).unwrap();
    assert_speed(&world, 1.68);
    vm.set_instance_variable(1, 3033, Value::Bool(true), &mut world)
        .unwrap();
    vm.run_now(&mut world).unwrap();
    assert_eq!(world.commands.last(), Some(&(FRAME_MS, None)));
    vm.set_instance_variable(1, 3033, Value::Bool(false), &mut world)
        .unwrap();
    vm.run_now(&mut world).unwrap();
    assert_speed(&world, 1.68);
    vm.set_host_state_active(1, 5, false, &mut world).unwrap();
    vm.run_now(&mut world).unwrap();
    let commands = world.commands.len();
    vm.advance_clock(FRAME_MS * 2, &mut world).unwrap();
    assert_eq!(world.commands.len(), commands);
    assert_eq!(world.commands.last(), Some(&(FRAME_MS, None)));
    let snapshot = vm.snapshot().unwrap();
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
}

#[derive(Deserialize)]
struct ArrivalContract {
    input: ArrivalInput,
    expected: ArrivalExpected,
}

#[derive(Deserialize)]
struct ArrivalInput {
    entity: u32,
    arrivals: Vec<ArrivalSample>,
}

#[derive(Deserialize)]
struct ArrivalExpected {
    accepted: Vec<bool>,
    active_after: Vec<bool>,
    messages: Vec<ArrivalSample>,
    commands: Vec<(u64, Option<f64>)>,
}

#[derive(Deserialize)]
struct ArrivalSample {
    target: u32,
    progress: f64,
    finished: bool,
}

#[test]
fn rail_arrival_writes_outputs_before_the_arrival_and_completion_branches() {
    let contract: ArrivalContract = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-rail-arrival-v1.json"
    )))
    .unwrap();
    let send = |pos, message| {
        node(
            pos,
            "STUStatescriptActionSendGameMessage",
            None,
            json!({
                "m_gameMessage":{"m_gameMessage": message},
                "m_targets":var(41, false),
                "m_params":[{"m_B5051BCE":"0x0A40000000000023","m_value":var(40, false)}],
            }),
        )
    };
    let graph = graph(
        29,
        vec![
            node(0, "STUStatescriptState", Some(0), json!({})),
            send(1, "0x0240000000000001"),
            node(
                2,
                "STU_49FE0019",
                Some(1),
                json!({
                    "m_speed":1.5,
                    "m_A3D27CCA":var(40,false),
                    "m_330800D9":var(41,false),
                    "m_625C2727":plug(&[(1,"m_inPlug")], &[]),
                    "m_onFinishedPlug":plug(&[(3,"m_inPlug")], &[]),
                }),
            ),
            send(3, "0x0240000000000002"),
        ],
        json!([0, 2]),
        json!([]),
    );
    let site = Site {
        entity: contract.input.entity,
        instance: 1,
        graph: 29,
        node: Some(2),
    };
    let mut world = RailWorld {
        binding: Some(site),
        ..RailWorld::default()
    };
    let mut vm = Component::start(
        Arc::new(store(vec![graph])),
        site.entity,
        Variables::new(),
        vec![Root::new(site.instance, site.graph)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let probe = RailArrival {
        target: 960,
        progress: 0.25,
        finished: false,
    };
    assert!(!vm.report_rail_arrival(site, probe, &mut world).unwrap());
    vm.set_host_state_active(1, 0, true, &mut world).unwrap();
    vm.set_host_state_active(1, 1, true, &mut world).unwrap();
    vm.run_now(&mut world).unwrap();
    for wrong_site in [
        Site {
            entity: 900,
            ..site
        },
        Site {
            instance: 2,
            ..site
        },
        Site { graph: 30, ..site },
        Site {
            node: Some(0),
            ..site
        },
    ] {
        assert!(
            !vm.report_rail_arrival(wrong_site, probe, &mut world)
                .unwrap()
        );
    }
    assert!(
        !vm.report_rail_arrival(
            site,
            RailArrival {
                progress: f64::NAN,
                ..probe
            },
            &mut world
        )
        .unwrap()
    );
    assert!(world.messages.is_empty());

    let mut accepted = Vec::new();
    let mut active_after = Vec::new();
    for sample in contract.input.arrivals {
        let arrival = RailArrival {
            target: sample.target,
            progress: sample.progress,
            finished: sample.finished,
        };
        accepted.push(vm.report_rail_arrival(site, arrival, &mut world).unwrap());
        vm.run_now(&mut world).unwrap();
        active_after.push(active(vm.snapshot().unwrap(), 1).contains(&1));
    }
    assert_eq!(accepted, contract.expected.accepted);
    assert_eq!(active_after, contract.expected.active_after);
    assert_eq!(world.commands, contract.expected.commands);
    assert_eq!(world.messages.len(), contract.expected.messages.len());
    for ((source, target, message), expected) in
        world.messages.iter().zip(contract.expected.messages)
    {
        assert_eq!(source.entity, site.entity);
        assert_eq!(*target, Some(expected.target));
        assert_eq!(
            message.id,
            0x0240_0000_0000_0001 + u64::from(expected.finished)
        );
        assert_eq!(
            message.parameters.get(&35),
            Some(&Value::Float(expected.progress))
        );
    }
    let snapshot = vm.snapshot().unwrap();
    assert_eq!(active(snapshot, 1), [0]);
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn authored_cart_arrival_reaches_the_waypoint_and_finishes_the_player_drive() {
    let runtime = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let graphs = Arc::new(GraphStore::load(runtime.join("data/game_graphs_174.json.gz")).unwrap());
    let graph = graphs.graph(0x1225).unwrap();
    const ARRIVAL: u64 = 0x0240_0000_0000_0070;
    const REACHED: u64 = 0x0240_0000_0000_007c;
    const TAGS: u64 = 0x0240_0000_0000_0938;
    for (state, scope, section) in [
        (4, &[4, 13, 110, 305][..], Some(2.0)),
        (13, &[18, 21][..], None),
    ] {
        let site = Site {
            entity: 821,
            instance: 1,
            graph: graph.index,
            node: Some(graph.state(state).unwrap().pos),
        };
        let mut drive_world = RailWorld {
            binding: Some(site),
            balance: 0.5,
            ..RailWorld::default()
        };
        let mut root = Root::scoped(1, graph.index, Arc::new(scope.iter().copied().collect()));
        root.variables.extend([
            (573, Value::Array(vec![Value::Entity(100)])),
            (7779, Value::Float(1.0)),
            (9083, Value::Float(0.1)),
            (9671, Value::Float(1.0)),
            (30818, Value::Bool(false)),
        ]);
        let mut drive = Component::start(
            Arc::clone(&graphs),
            site.entity,
            Variables::from([(7926, Value::Float(0.0))]),
            vec![root],
            0,
            &mut drive_world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let state = u16::try_from(state).unwrap();
        drive
            .set_host_state_active(1, state, true, &mut drive_world)
            .unwrap();
        drive.run_now(&mut drive_world).unwrap();

        for (target, progress, finished) in [(960, 0.25, false), (970, 1.0, true)] {
            let arrival = RailArrival {
                target,
                progress,
                finished,
            };
            assert!(
                drive
                    .report_rail_arrival(site, arrival, &mut drive_world)
                    .unwrap()
            );
            drive.run_now(&mut drive_world).unwrap();
            let snapshot = drive.snapshot().unwrap();
            assert_eq!(
                snapshot.instances[&1].variables[&499],
                Value::Float(progress)
            );
            assert_eq!(
                snapshot.instances[&1].variables[&687],
                Value::Entity(target)
            );
            assert_eq!(active(snapshot, 1).contains(&state), !finished);
            assert_eq!(
                snapshot.variables[&7926],
                Value::Float(if state == 4 && finished { 1.0 } else { 0.0 })
            );
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
            assert_eq!(drive_world.messages.len(), 1);
            let (source, recipient, message) = drive_world.messages.pop().unwrap();
            assert_eq!(source.entity, site.entity);
            assert_eq!(recipient, Some(target));
            assert_eq!(message.id, ARRIVAL);
            assert_eq!(
                message.parameters.get(&9),
                Some(&Value::Entity(site.entity))
            );

            let mut waypoint_world = RailWorld::default();
            let mut waypoint_root =
                Root::scoped(1, 0x121e, Arc::new(BTreeSet::from([0, 1, 3, 10])));
            waypoint_root.variables.extend([
                (955, Value::Float(2.5)),
                (2446, Value::Bool(true)),
                (3572, Value::Bool(false)),
                (12576, Value::Integer(0)),
                (12577, Value::Integer(0)),
            ]);
            let mut waypoint = Component::start(
                Arc::clone(&graphs),
                target,
                section
                    .into_iter()
                    .map(|value| (10548, Value::Float(value)))
                    .collect(),
                vec![waypoint_root],
                0,
                &mut waypoint_world,
                MAX_INIT_WORK,
            )
            .unwrap();
            assert_eq!(
                waypoint
                    .queue_placement_message_from(source.entity, message)
                    .unwrap(),
                1
            );
            waypoint
                .advance_clock(FRAME_MS, &mut waypoint_world)
                .unwrap();
            let [(source, None, reached), (_, Some(recipient), tags)] =
                waypoint_world.messages.as_slice()
            else {
                panic!(
                    "unexpected waypoint messages: {:?}",
                    waypoint_world.messages
                );
            };
            assert_eq!(source.entity, target);
            assert_eq!(
                (*recipient, reached.id, tags.id),
                (site.entity, REACHED, TAGS)
            );
            assert_eq!(
                reached.parameters.get(&0x09),
                Some(&Value::Entity(site.entity))
            );
            assert_eq!(reached.parameters.get(&0xb9), Some(&Value::Float(2.5)));
            assert_eq!(
                reached.parameters.get(&0x45e),
                Some(&Value::Float(section.unwrap_or(-1.0)))
            );
            let snapshot = waypoint.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
        }
        assert_eq!(drive_world.commands.last(), Some(&(0, None)));
    }
}
