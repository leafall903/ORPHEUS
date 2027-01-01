use super::*;
use crate::script_expr::VelocityQuery;

struct PoseWorld {
    velocity: [f64; 3],
    operations: Vec<VelocityOp>,
}

impl World for PoseWorld {
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        Some([0.; 3])
    }
    fn movement(&self) -> Option<&dyn WorldMovement> {
        Some(self)
    }
    fn movement_mut(&mut self) -> Option<&mut dyn WorldMovement> {
        Some(self)
    }
}
impl WorldMovement for PoseWorld {
    fn entity_velocity(&self, _: u32) -> VelocityQuery {
        VelocityQuery::Present(self.velocity)
    }
    fn apply_velocity_ops(&mut self, _: Site, _: u32, operations: &[VelocityOp]) -> bool {
        self.operations.extend_from_slice(operations);
        true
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

fn pose_component(placement: &Json, case: &Json, world: &mut PoseWorld) -> Component {
    let position = placement["node"].as_u64().unwrap() as u16;
    let graph_id = placement["graph"].as_u64().unwrap() as u32;
    let mut fixture = graph(
        graph_id,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":plug(&[(position,"m_beginPlug")],&[])}),
            ),
            node(
                position,
                "STU_54A1A6B6",
                Some(0),
                json!({
                    "m_0D0DCEF0":var(1630,false),
                    "m_FB4A1297":var(1631,false),
                    "m_8BC5C3EF":{"$":"STUConfigVarHardPoint","m_hardPoint":"0x0DC000000000000A"},
                    "m_B4B3486A":case["input"]["smoothing"],
                    "m_5CF4834B":{"$":"STUConfigVarVec3","m_value":{"X":0,"Y":1,"Z":1}}
                }),
            ),
        ],
        json!([position]),
        json!([0]),
    );
    fixture["items"] = json!(position + 1);
    Component::start(
        Arc::new(store(vec![fixture])),
        614,
        Variables::new(),
        vec![Root::new(1, graph_id)],
        0,
        world,
        MAX_INIT_WORK,
    )
    .unwrap()
}

fn run_pose_case(restart: bool) {
    let case: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-wall-pose-control-v1.json"
    ))
    .unwrap();
    let initial: [f64; 3] =
        serde_json::from_value(case["input"]["initial_velocity"].clone()).unwrap();
    for placement in case["input"]["placements"].as_array().unwrap() {
        let mut world = PoseWorld {
            velocity: initial,
            operations: Vec::new(),
        };
        let mut component = pose_component(placement, &case, &mut world);
        for frame in 1..=case["input"]["frames"].as_u64().unwrap() as u32 {
            if restart && frame == 61 {
                component.debug_end_state(1, 0, &mut world).unwrap();
                component.begin_state(1, 0, &mut world).unwrap();
            }
            component
                .advance_command(
                    Command {
                        frame,
                        buttons: orpheus_wire::commands::JUMP,
                        ..Default::default()
                    },
                    &mut world,
                )
                .unwrap();
            assert!(
                component.snapshot().unwrap().instances[&1].states[&0].active,
                "the authored pose state must remain available to the native consumer"
            );
        }
        assert!(
            world.operations.is_empty(),
            "a native wall pose state must not invent an impulse, including on restart: {:?}",
            world.operations
        );
        assert_eq!(
            world.velocity, initial,
            "pose lifetime must preserve independent movement"
        );
        assert!(component.snapshot().unwrap().diagnostics.is_empty());
    }
}

#[test]
fn native_wall_pose_state_does_not_apply_a_jump_impulse() {
    run_pose_case(false);
}

#[test]
fn native_wall_pose_state_reentry_preserves_independent_velocity() {
    run_pose_case(true);
}
