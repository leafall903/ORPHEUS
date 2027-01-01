use super::*;

#[derive(Default)]
struct CurveHost {
    impulses: Vec<[f64; 3]>,
    overrides: Vec<VelocityOp>,
}
impl World for CurveHost {
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        Some([0.0; 3])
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
impl WorldMovement for CurveHost {
    fn apply_velocity_impulse(&mut self, _: Site, _: u32, _: f64, delta: [f64; 3]) -> bool {
        self.impulses.push(delta);
        true
    }
    fn apply_velocity_ops(&mut self, _: Site, _: u32, ops: &[VelocityOp]) -> bool {
        self.overrides.extend_from_slice(ops);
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
fn zero_motion_curve_preserves_authored_impulse_and_state_lifetime() {
    let contract: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/zero-motion-curve-v1.json"
    )))
    .unwrap();
    let delta: [f64; 3] = serde_json::from_value(contract["input"]["impulse"].clone()).unwrap();
    for index in contract["input"]["graphs"].as_array().unwrap() {
        let index = index.as_u64().unwrap() as u32;
        let nodes = vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":plug(&[(1,"m_inPlug")],&[])}),
            ),
            node(
                1,
                "STU_FF3471E9",
                None,
                json!({
                    "m_BC5E91CF":[
                        {"$":"STU_9AF0FA80","m_A9561CA0":2,"m_9B7A63EA":{"$":"STUConfigVarInt","m_value":0}},
                        {"$":"STU_4635C5E2","m_CFEC5F76":1,"m_9B7A63EA":{"$":"STUConfigVarVec3","m_value":{"X":delta[0],"Y":delta[1],"Z":delta[2]}}}
                    ],"m_outPlug":plug(&[(2,"m_beginPlug")],&[])
                }),
            ),
            node(
                2,
                "STU_1E356736",
                Some(0),
                json!({
                    "m_19A8584E":{"$":"STUConfigVarInt","m_value":0},
                    "m_7690E074":{"$":"STUConfigVarInt","m_value":1},
                    "m_E16940C4":contract["input"]["curve"]
                }),
            ),
        ];
        let mut g = graph(index, nodes, json!([2]), json!([0]));
        g["nodes"][1]["fields"]["m_ADEB6E05"] = json!(true);
        let mut host = CurveHost::default();
        let mut component = Component::start(
            Arc::new(store(vec![g])),
            735,
            Variables::new(),
            vec![Root::new(1, index)],
            0,
            &mut host,
            MAX_INIT_WORK,
        )
        .unwrap();
        component.advance_unposed(110, false, &mut host).unwrap();
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(host.impulses, vec![delta]);
        assert!(
            host.overrides.is_empty(),
            "zero curve fabricated velocity: {:?}",
            host.overrides
        );
        assert!(
            snapshot.instances[&1].states[&0].active,
            "only the authored parent may end this curve"
        );
    }
}
