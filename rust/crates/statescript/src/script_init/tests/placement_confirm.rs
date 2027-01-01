use super::*;

const INSTANCE: u16 = 1;
const GRAPH: u32 = 931;
const PROBE_GRAPH: u32 = 932;
const POINT: u32 = 55;
const VALID: u32 = 56;
const BRANCH: u32 = 47;
const PROBE: u32 = 57;
const MARK: u32 = 48;

struct PlacementWorld {
    landing: LandingSelection,
}

impl World for PlacementWorld {
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        Some([1.0, 0.0, 4.0])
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
    fn spawns_ai(&self) -> Option<&dyn WorldSpawnsAi> {
        Some(self)
    }
    fn spawns_ai_mut(&mut self) -> Option<&mut dyn WorldSpawnsAi> {
        Some(self)
    }
}
impl WorldSpawnsAi for PlacementWorld {
    fn spawn_placement_probe(
        &mut self,
        _: Site,
        point: [f64; 3],
        facing: [f64; 3],
    ) -> Option<PlacementProbeSpawn> {
        let mut variables = Variables::new();
        variables.insert(0x04e7, Value::Vector(point));
        variables.insert(0x006f, Value::Vector(facing));
        Some(PlacementProbeSpawn {
            graph: PROBE_GRAPH,
            variables,
        })
    }
    fn spawn_pet(&mut self, _: Site, _: PetSpawn) -> Option<u32> {
        None
    }
    fn despawn_pet(&mut self, _: Site, _: u32) -> bool {
        false
    }
    fn request_possess_entity(&mut self, _: Site, _: u32) -> bool {
        false
    }
    fn duplicate_target_entity(&mut self, _: Site, _: u32) -> bool {
        false
    }
    fn create_entity(&mut self, _: Site, _: &EntityCreation) -> Result<Option<u32>, String> {
        Err("unsupported".into())
    }
}
impl WorldMovement for PlacementWorld {
    fn select_landing(&mut self, _: Site) -> LandingSelection {
        self.landing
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
    fn set_rail_speed(&mut self, _site: Site, _now_ms: u64, _speed: Option<f64>) -> bool {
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

fn fixture() -> GraphStore {
    let nodes = vec![
        node(
            0,
            "STU_4C96470A",
            Some(0),
            json!({
                "m_B02B1FD7": null,
                "m_A6BB0869": null,
                "m_30710B76": var(POINT, false),
                "m_C3240FFC": var(VALID, false),
                "m_F6955E81": plug(&[(1, "m_inPlug")], &[]),
                "m_425337C6": plug(&[(2, "m_inPlug")], &[]),
            }),
        ),
        node(
            1,
            "STUStatescriptActionSetVar",
            None,
            json!({"m_out_Var": var(BRANCH, false), "m_value": 1}),
        ),
        node(
            2,
            "STUStatescriptActionSetVar",
            None,
            json!({"m_out_Var": var(BRANCH, false), "m_value": 2}),
        ),
        node(
            3,
            "STUStatescriptStateBooleanSwitch",
            Some(1),
            json!({
                "m_condition": {"$": "STUConfigVarBool", "m_EE729DCB": 0, "m_value": true},
                "m_onTruePlug": plug(&[(4, "m_inPlug")], &[]),
            }),
        ),
        node(
            4,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var": var(MARK, false),
                "m_value": 0,
                "m_outPlug": plug(&[(0, "m_6647ED22")], &[]),
            }),
        ),
        node(
            5,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": "0x0240000000000BFE"},
                "m_outPlug": plug(&[(6, "m_inPlug")], &[]),
            }),
        ),
        node(
            6,
            "STUStatescriptActionSetVar",
            None,
            json!({"m_out_Var": var(PROBE, false), "m_value": true}),
        ),
    ];
    let probe_nodes = vec![
        node(
            0,
            "STUStatescriptEntry",
            None,
            json!({"m_outPlug": plug(&[(1, "m_inPlug")], &[])}),
        ),
        node(
            1,
            "STUStatescriptActionSendGameMessage",
            None,
            json!({
                "m_gameMessage": {
                    "$": "STUConfigVarGameMessage",
                    "m_EE729DCB": 0,
                    "m_gameMessage": "0x0240000000000BFE"
                },
                "m_target": null,
                "m_params": [
                    {"m_0D09D2D9": 0x04e7, "m_value": {"$": "STUConfigVarDynamic", "m_60DB8F99": 1, "m_EE729DCB": 0, "m_identifier": 0x04e7}},
                    {"m_0D09D2D9": 0x006f, "m_value": {"$": "STUConfigVarDynamic", "m_60DB8F99": 1, "m_EE729DCB": 0, "m_identifier": 0x006f}}
                ]
            }),
        ),
    ];
    store(vec![
        graph(GRAPH, nodes, json!([0, 3]), json!([5])),
        graph(PROBE_GRAPH, probe_nodes, json!([]), json!([0])),
    ])
}

fn confirm_with(landing: LandingSelection) -> crate::script_init::Snapshot {
    let graphs = Arc::new(fixture());
    let mut world = PlacementWorld { landing };
    let mut component = Component::start(
        Arc::clone(&graphs),
        4242,
        Variables::new(),
        vec![Root::listener(INSTANCE, GRAPH, None)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.begin_state(INSTANCE, 0, &mut world).unwrap();
    component.begin_state(INSTANCE, 1, &mut world).unwrap();
    // The queued probe message is delivered by an event pump run; the
    // already-confirmed selector ignores a second confirm input.
    component.run_now(&mut world).unwrap();
    component.snapshot().unwrap().clone()
}

#[test]
fn placement_confirm_input_routes_the_valid_branch_and_reports_the_probe_message() {
    let snapshot = confirm_with(LandingSelection::Point([9.0, 0.5, 7.0]));
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    let instance = &snapshot.instances[&INSTANCE];
    assert!(matches!(
        instance.states[&0].kind,
        StateKind::PlacementSelector {
            confirmed: true,
            ..
        }
    ));
    assert_eq!(instance.variables.get(&BRANCH), Some(&Value::Integer(1)));
    assert_eq!(
        instance.variables.get(&POINT),
        Some(&Value::Vector([9.0, 0.5, 7.0]))
    );
    assert_eq!(instance.variables.get(&VALID), Some(&Value::Bool(true)));
    assert_eq!(instance.variables.get(&PROBE), Some(&Value::Bool(true)));
}

#[test]
fn placement_confirm_input_routes_the_invalid_branch_for_an_unavailable_landing() {
    let snapshot = confirm_with(LandingSelection::Invalid);
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    let instance = &snapshot.instances[&INSTANCE];
    assert!(matches!(
        instance.states[&0].kind,
        StateKind::PlacementSelector {
            confirmed: false,
            ..
        }
    ));
    assert_eq!(instance.variables.get(&BRANCH), Some(&Value::Integer(2)));
    assert_eq!(instance.variables.get(&VALID), Some(&Value::Bool(false)));
    assert!(instance.variables.get(&PROBE).is_none());
}
