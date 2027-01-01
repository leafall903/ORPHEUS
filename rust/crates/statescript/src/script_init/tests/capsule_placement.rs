use super::*;
use std::cell::RefCell;

struct PlacementWorld {
    blocked: bool,
    requests: RefCell<Vec<CapsulePlacement>>,
}
impl World for PlacementWorld {
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        Some([99.0; 3])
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
    fn spatial(&self) -> Option<&dyn WorldSpatial> {
        Some(self)
    }
    fn spatial_mut(&mut self) -> Option<&mut dyn WorldSpatial> {
        Some(self)
    }
}
impl WorldMovement for PlacementWorld {
    fn forward(&self, _: u32) -> Option<[f64; 3]> {
        Some([0.0, 0.0, 1.0])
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
impl WorldSpatial for PlacementWorld {
    fn capsule_placement(&self, _: Site, request: CapsulePlacement) -> Option<Option<[f64; 3]>> {
        self.requests.borrow_mut().push(request);
        Some((!self.blocked).then_some([
            request.point[0],
            request.point[1] + request.vertical_offset,
            request.point[2],
        ]))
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
}

#[test]
fn authored_capsule_placement_keeps_vector_and_validity_outputs_distinct() {
    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/capsule-placement-v1.json"
    )))
    .unwrap();
    let input = &fixture["input"];
    let point: [f64; 3] = serde_json::from_value(input["point"].clone()).unwrap();
    let fields = json!({
        "m_69232622": { "$": "STUConfigVarVec3", "m_value": { "X": point[0], "Y": point[1], "Z": point[2] } },
        "m_21A537D3": { "$": "STUConfigVarFloat", "m_value": input["height"] },
        "m_69DB3949": { "$": "STUConfigVarFloat", "m_value": input["radius"] },
        "m_D30B4E6C": { "$": "STUConfigVarFloat", "m_value": input["vertical_offset"] },
        "m_CC27E08A": var(100, false),
        "m_264326B3": var(101, false),
    });
    let graphs = Arc::new(store(vec![graph(
        73,
        vec![node(0, "STU_C3CA88AA", Some(0), fields)],
        json!([0]),
        json!([]),
    )]));
    let mut world = PlacementWorld {
        blocked: false,
        requests: RefCell::new(Vec::new()),
    };
    let mut component = Component::start(
        graphs,
        71,
        Variables::new(),
        vec![Root::new(9, 73)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.begin_state(9, 0, &mut world).unwrap();
    let expected: [f64; 3] = serde_json::from_value(fixture["expected"]["feet"].clone()).unwrap();
    let snapshot = component.snapshot().unwrap();
    let actual = &snapshot.instances[&9].variables;
    assert_eq!(actual.get(&101), Some(&Value::Bool(true)));
    let Some(Value::Vector(actual)) = actual.get(&100) else {
        panic!("missing destination vector");
    };
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(actual, expected)| (actual - expected).abs() < 1e-6)
    );
    assert_eq!(world.requests.borrow()[0].point, point);
    world.blocked = true;
    component.advance_frame(1, &mut world).unwrap();
    assert_eq!(
        component.snapshot().unwrap().instances[&9]
            .variables
            .get(&101),
        Some(&Value::Bool(false))
    );
    assert!(
        world.requests.borrow().len() >= 2,
        "the query must follow a changing destination each frame"
    );
}
