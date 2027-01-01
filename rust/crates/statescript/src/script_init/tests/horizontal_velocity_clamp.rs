use serde::Deserialize;

use super::*;

const ACTION: &str = "STU_FF3471E9";
const OWNER: u32 = 731;
const INSTANCE: u16 = 1;
const MARKER: u32 = 900;

#[derive(Deserialize)]
struct Fixture {
    graph: Json,
    source_frame: u32,
    portable_action_cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    graph: u32,
    node: u16,
    #[serde(default)]
    row_fields: serde_json::Map<String, Json>,
    #[serde(default)]
    repeat_row: bool,
    host_accepts: bool,
    attempted_cap: Option<f64>,
    unsupported_shape: bool,
}

struct ClampWorld {
    accepts: bool,
    attempts: Vec<(Site, u32, f64)>,
}

impl World for ClampWorld {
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
}
impl WorldMovement for ClampWorld {
    fn cap_horizontal_velocity(&mut self, site: Site, frame: u32, cap: f64) -> bool {
        self.attempts.push((site, frame, cap));
        self.accepts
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

#[test]
fn native_horizontal_clamp_uses_pinned_selector_and_numeric_bounds_at_any_site() {
    let fixture: Fixture = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/flashbang-horizontal-cap-v1.json"
    )))
    .unwrap();

    for case in &fixture.portable_action_cases {
        let mut graph = fixture.graph.clone();
        graph["index"] = json!(case.graph);
        let nodes = graph["nodes"].as_array_mut().unwrap();
        nodes[0]["fields"]["m_outPlug"]["links"][0][0] = json!(case.node);
        let action = &mut nodes[1];
        for key in ["pos", "uid", "rid"] {
            action[key] = json!(case.node);
        }
        let rows = action["fields"]["m_BC5E91CF"].as_array_mut().unwrap();
        rows[0]
            .as_object_mut()
            .unwrap()
            .extend(case.row_fields.clone());
        if case.repeat_row {
            rows.push(rows[0].clone());
        }

        let mut world = ClampWorld {
            accepts: case.host_accepts,
            attempts: Vec::new(),
        };
        let component = Component::start(
            Arc::new(store(vec![graph])),
            OWNER,
            Variables::new(),
            vec![Root::new(INSTANCE, case.graph)],
            fixture.source_frame,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        let site = Site {
            entity: OWNER,
            instance: INSTANCE,
            graph: case.graph,
            node: Some(case.node),
        };
        let expected_attempt = case
            .attempted_cap
            .map(|cap| (site, fixture.source_frame, cap));
        assert_eq!(
            world.attempts.as_slice(),
            expected_attempt.as_slice(),
            "{}",
            case.name
        );
        assert_eq!(
            snapshot.variables.get(&MARKER),
            (expected_attempt.is_some() && case.host_accepts).then_some(&Value::Bool(true)),
            "{}",
            case.name
        );
        if case.unsupported_shape {
            assert!(
                matches!(
                    snapshot.diagnostics.as_slice(),
                    [Diagnostic { site: actual, issue: Issue::UnsupportedAction(class), .. }]
                    if *actual == site && class == ACTION
                ),
                "{}: {:?}",
                case.name,
                snapshot.diagnostics
            );
        } else {
            assert!(
                snapshot.diagnostics.is_empty(),
                "{}: {:?}",
                case.name,
                snapshot.diagnostics
            );
        }
    }
}
