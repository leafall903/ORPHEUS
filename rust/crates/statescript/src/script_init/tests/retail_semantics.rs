use orpheus_wire::commands::Command;
use serde::Deserialize;

use super::*;
use crate::script_expr::SpatialRayHit;

struct SemanticProbeWorld {
    combat_mods: Vec<(Site, Option<CombatModEntry>)>,
    velocity_ops: Vec<VelocityOp>,
    teleports: Vec<[f64; 3]>,
    explosions: Vec<(Site, PhysicsExplosion)>,
    routed_messages: Vec<(u64, Variables)>,
    ray_hit: Option<SpatialRayHit>,
    tracked: Vec<u32>,
}

impl Default for SemanticProbeWorld {
    fn default() -> Self {
        Self {
            combat_mods: Vec::new(),
            velocity_ops: Vec::new(),
            teleports: Vec::new(),
            explosions: Vec::new(),
            routed_messages: Vec::new(),
            ray_hit: Some(SpatialRayHit {
                distance: 4.0,
                point: [0.0, 0.0, 4.0],
                normal: [0.0, 1.0, 0.0],
            }),
            tracked: vec![99],
        }
    }
}

impl World for SemanticProbeWorld {
    fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
        match entity {
            10 => Some([0.0, 0.0, 0.0]),
            99 => Some([2.0, 0.0, 0.0]),
            _ => None,
        }
    }
    fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
        None
    }
    fn combat(&self) -> Option<&dyn WorldCombat> {
        Some(self)
    }
    fn combat_mut(&mut self) -> Option<&mut dyn WorldCombat> {
        Some(self)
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
    fn messaging(&self) -> Option<&dyn WorldMessaging> {
        Some(self)
    }
    fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
        Some(self)
    }
}
impl WorldCombat for SemanticProbeWorld {
    fn set_combat_mod(&mut self, site: Site, entry: Option<CombatModEntry>) -> bool {
        self.combat_mods.push((site, entry));
        true
    }
    fn set_deflect_state(&mut self, _site: Site, _state: Option<DeflectState>) -> bool {
        false
    }
    fn set_target_status(
        &mut self,
        _site: Site,
        _effect: u64,
        _targets: &[u32],
        _params: Variables,
    ) -> bool {
        false
    }
    fn set_target_aura(
        &mut self,
        _site: Site,
        _targets: &[u32],
        _effect: u64,
        _param: Option<f64>,
        _parameters: &Variables,
        _elapsed_ms: u64,
    ) -> bool {
        false
    }
    fn break_breakables_in_sphere(&mut self, _site: Site, _center: [f64; 3], _radius: f64) -> bool {
        false
    }
    fn queue_health_change(&mut self, _site: Site, _target: u32, _delta: f64) -> bool {
        false
    }
    fn queue_modify_health_with_instigator(
        &mut self,
        _site: Site,
        _instigator: Option<u32>,
        _target: u32,
        _delta: f64,
        _impulse: Option<[f64; 3]>,
        _loadout: Option<u64>,
        _tags: HitTags,
    ) -> bool {
        false
    }
    fn cooldown_rate_modifier(&self, _site: Site) -> Option<f64> {
        None
    }

    fn can_break_breakables(&self, _site: Site) -> bool {
        false
    }
    fn emit_contact_effect(
        &mut self,
        _site: Site,
        _source: u32,
        _resource: u64,
        _targets: &[u32],
    ) -> bool {
        false
    }
    fn self_damage(&mut self, _site: Site, _amount: f64) -> bool {
        false
    }
    fn queue_health_changes(&mut self, _site: Site, _changes: &[(u32, f64)]) -> bool {
        false
    }
    fn queue_contact_damage(
        &mut self,
        _site: Site,
        _source_frame: u32,
        _damage: f64,
        _changes: &[(u32, Option<[f64; 3]>)],
    ) -> bool {
        false
    }
    fn summoner_beam_damage(&mut self, _site: Site, _target: u32, _amount: f64) -> bool {
        false
    }
    fn recharge_shields(&mut self, _site: Site, _amount: f64) -> bool {
        false
    }
    fn explosion_damage(&mut self, _site: Site, _target: u32, _amount: f64) -> bool {
        false
    }
    fn set_same_team_contact_suppressed(&mut self, _site: Site, _suppressed: bool) -> bool {
        false
    }
    fn set_outgoing_damage_filter(&mut self, _site: Site, _adjustment: Option<f64>) -> bool {
        false
    }
    fn modify_health(&mut self, _site: Site, _elapsed_ms: u64) -> bool {
        false
    }
}
impl WorldMovement for SemanticProbeWorld {
    fn forward(&self, _entity: u32) -> Option<[f64; 3]> {
        Some([0.0, 0.0, 1.0])
    }
    fn authored_forward(&self, _entity: u32) -> Option<[f64; 3]> {
        Some([0.0, 0.0, 1.0])
    }
    fn apply_velocity_ops(&mut self, _site: Site, _frame: u32, ops: &[VelocityOp]) -> bool {
        self.velocity_ops.extend_from_slice(ops);
        true
    }
    fn queue_scripted_motion(
        &mut self,
        _site: Site,
        _frame: u32,
        motion: ScriptedMotion,
    ) -> Option<bool> {
        if let ScriptedMotion::Teleport(reloc) = motion {
            if let Some(dest) = reloc.teleport_destination() {
                self.teleports.push(dest);
            }
        }
        Some(true)
    }
    fn apply_physics_explosion(&mut self, site: Site, request: PhysicsExplosion) -> bool {
        self.explosions.push((site, request));
        true
    }
    fn can_simulate_physics_explosion(&self, _site: Site) -> bool {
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
    fn known_position(&self, _entity: u32) -> Option<[f64; 3]> {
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
impl WorldSpatial for SemanticProbeWorld {
    fn spatial_ray_cast(
        &self,
        _site: Site,
        _frame: u32,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _distance: f64,
    ) -> Option<Option<SpatialRayHit>> {
        Some(self.ray_hit)
    }
    fn tracked_targets(
        &mut self,
        _site: Site,
        _origin_entity: u32,
        _offset: [f64; 3],
        _radius: f64,
        _filter: &Json,
    ) -> Option<Vec<u32>> {
        Some(self.tracked.clone())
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
impl WorldMessaging for SemanticProbeWorld {
    fn route_game_message(&mut self, _site: Site, message: u64, parameters: &Variables) -> bool {
        self.routed_messages.push((message, parameters.clone()));
        true
    }
    fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
        false
    }
    fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
        false
    }
}

#[test]
fn physics_explosion_preserves_both_authored_scalar_operands() {
    #[derive(Deserialize)]
    struct Contract {
        schema_version: u8,
        case_id: String,
        evidence: String,
        input: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Case {
        name: String,
        fields: Json,
        expected_strength: f64,
        expected_impulse: f64,
    }

    let contract: Contract = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-physics-explosion-operands-v1.json"
    )))
    .unwrap();
    assert_eq!(contract.schema_version, 1);
    assert_eq!(
        contract.case_id,
        "script-physics-explosion-operands.synthetic.v1"
    );
    assert_eq!(contract.evidence, "synthetic-rust");

    let graph_id = 0xef43;
    let entity = 29;
    let instance = 1;
    for mut case in contract.input {
        case.fields["m_position"] =
            json!({"$":"STUConfigVarVec3","m_value":{"X":2.0,"Y":1.0,"Z":0.0}});
        case.fields["m_direction"] =
            json!({"$":"STUConfigVarVec3","m_value":{"X":0.0,"Y":0.0,"Z":1.0}});
        case.fields["m_radius"] = json!(0.5);
        let graphs = store(vec![graph(
            graph_id,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug": plug(&[(1, "m_beginPlug")], &[])}),
                ),
                node(
                    1,
                    "STUStatescriptStatePhysicsExplosion",
                    Some(0),
                    case.fields,
                ),
            ],
            json!([1]),
            json!([0]),
        )]);
        let mut world = SemanticProbeWorld::default();
        let snapshot = initialize(
            &graphs,
            entity,
            Variables::new(),
            vec![Root::new(instance, graph_id)],
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{}: {:?}",
            case.name,
            snapshot.diagnostics
        );
        assert_eq!(
            world.explosions,
            vec![(
                Site {
                    entity,
                    instance,
                    graph: graph_id,
                    node: Some(1)
                },
                PhysicsExplosion {
                    center: [2.0, 1.0, 0.0],
                    radius: 0.5,
                    direction: Some([0.0, 0.0, 1.0]),
                    strength: case.expected_strength,
                    impulse: case.expected_impulse,
                },
            )],
            "{}",
            case.name,
        );
    }
}

#[test]
fn promoted_retail_states_execute_real_semantics_and_cleanup() {
    let g = graph(
        0x9100,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug": plug(&[(1, "in"), (2, "in"), (3, "in"), (4, "in"), (5, "in"), (6, "in")], &[])
                }),
            ),
            // 1: CC-immunity status (STU_C5D842D8)
            node(1, "STU_C5D842D8", Some(0), json!({})),
            // 2: 3D Flight (STU_C1BA7545)
            node(
                2,
                "STU_C1BA7545",
                Some(1),
                json!({"m_7E678A84": {"$": "STUConfigVarFloat", "m_value": 8.0}}),
            ),
            // 3: PlacementCast (STU_43DB06B1) writes hit point to var 100
            node(
                3,
                "STU_43DB06B1",
                Some(2),
                json!({
                    "m_BA42208A": {"$": "STUConfigVarFloat", "m_value": 30.0},
                    "m_B747F285": var(100, false),
                    "m_1EB0DDDA": var(101, false)
                }),
            ),
            // 4: ProximityTrigger (STU_FAC489FF) detects enemy 99 -> var 102
            node(
                4,
                "STU_FAC489FF",
                Some(3),
                json!({
                    "m_radius": {"$": "STUConfigVarFloat", "m_value": 5.0},
                    "m_CB6ABF9A": var(102, false)
                }),
            ),
            // 5: SyncVars (STU_BF916E6E) writes Color config var into var 103
            node(
                5,
                "STU_BF916E6E",
                Some(4),
                json!({
                    "m_value": {"$": "STUConfigVarColor", "m_value": {"R": 1.0, "G": 0.5, "B": 0.25}},
                    "m_out_Var": var(103, false)
                }),
            ),
            // 6: TeleportEffect (STU_746F8777) queues unbounded Teleport
            node(
                6,
                "STU_746F8777",
                Some(5),
                json!({
                    "m_AF774F7D": {"$": "STUConfigVarVec3", "m_value": {"X": 80.0, "Y": 5.0, "Z": -40.0}}
                }),
            ),
        ],
        json!([1, 2, 3, 4, 5, 6]),
        json!([0]),
    );
    let graphs = Arc::new(store(vec![g]));
    let mut world = SemanticProbeWorld::default();
    let mut comp = Component::start(
        graphs,
        10,
        Variables::new(),
        vec![Root::new(1, 0x9100)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let snap = comp.snapshot().unwrap();
    assert!(snap.diagnostics.is_empty(), "{:?}", snap.diagnostics);

    // CC-immunity emitted
    assert!(
        world
            .combat_mods
            .iter()
            .any(|(_, entry)| entry.is_some_and(|e| e.cc_immune))
    );
    // Teleport queued
    assert_eq!(world.teleports, vec![[80.0, 5.0, -40.0]]);
    // PlacementCast wrote hit point & valid bool
    let inst = &snap.instances[&1];
    assert_eq!(inst.variables.get(&101), Some(&Value::Bool(true)));
    assert_eq!(
        inst.variables.get(&100),
        Some(&Value::Vector([0.0, 0.0, 4.0]))
    );
    // SyncVars evaluated STUConfigVarColor
    assert_eq!(
        inst.variables.get(&103),
        Some(&Value::Vector([1.0, 0.5, 0.25]))
    );

    // Step 1 tick: ProximityTrigger fires & 3D Flight applies vertical control
    comp.advance(
        16,
        Some(Command {
            frame: 1,
            buttons: 0x0040,
            ..Command::default()
        }),
        false,
        &mut world,
    )
    .unwrap();
    let snap2 = comp.snapshot().unwrap();
    assert_eq!(
        snap2.instances[&1].variables.get(&102),
        Some(&Value::Entity(99))
    );
    assert!(world.velocity_ops.iter().any(|op| matches!(
        op,
        VelocityOp::SetSpeed {
            axis: VelocityAxis::Vertical,
            value
        } if *value > 0.0
    )));
    // STU_C1BA7545 with no authored `m_2166C07A` must NOT fabricate a SPEED_SLOT (1.35x) modifier.
    let mods = comp.movement_modifiers(&mut world).unwrap().unwrap();
    assert!(
        mods.values().all(|m| m.index != 0),
        "unexpected fabricated SPEED_SLOT modifier: {mods:?}"
    );
}

#[test]
fn retail_catalog_actions_execute_and_synthetic_unknowns_stay_rejected() {
    let g = graph(
        0x9101,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug": plug(&[(1, "in")], &[])}),
            ),
            // RemoteSetVar (STU_0BDBC7B2) sets var 200 to STUConfigVarUInt(42)
            node(
                1,
                "STU_0BDBC7B2",
                None,
                json!({
                    "m_entity": {"$": "STUConfigVarEntityReference", "m_entity": var(201, true)},
                    "m_value": {"$": "STUConfigVarUInt", "m_value": 42},
                    "m_out_Var": var(200, false),
                    "m_outPlug": plug(&[(2, "in")], &[])
                }),
            ),
            // SendGameMessage (STU_1470EF32) routes authored message
            node(
                2,
                "STU_1470EF32",
                None,
                json!({
                    "m_gameMessage": {"$": "STUConfigVarGameMessage", "m_gameMessage": "0x0240000000000099"},
                    "m_39C7E0B7": []
                }),
            ),
        ],
        json!([]),
        json!([0]),
    );
    let graphs = Arc::new(store(vec![g]));
    let mut world = SemanticProbeWorld::default();
    let comp = Component::start(
        graphs,
        10,
        Variables::from([(201, Value::Entity(10))]),
        vec![Root::new(1, 0x9101)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let snap = comp.snapshot().unwrap();
    assert!(snap.diagnostics.is_empty(), "{:?}", snap.diagnostics);
    assert_eq!(
        snap.instances[&1].variables.get(&200),
        Some(&Value::Integer(42))
    );
    assert_eq!(world.routed_messages.len(), 1);
    assert_eq!(world.routed_messages[0].0, 0x0240_0000_0000_0099);

    // Unknown synthetic state class MUST still produce UnsupportedState diagnostic!
    let unknown_g = graph(
        0x9102,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug": plug(&[(1, "in")], &[])}),
            ),
            node(1, "STU_SYNTHETIC_NOT_IN_RETAIL", Some(0), json!({})),
        ],
        json!([1]),
        json!([0]),
    );
    let unknown_store = Arc::new(store(vec![unknown_g]));
    let mut world2 = SemanticProbeWorld::default();
    let comp2 = Component::start(
        unknown_store,
        10,
        Variables::new(),
        vec![Root::new(1, 0x9102)],
        0,
        &mut world2,
        MAX_INIT_WORK,
    )
    .unwrap();
    let snap2 = comp2.snapshot().unwrap();
    assert!(
        snap2
            .diagnostics
            .iter()
            .any(|d| matches!(d.issue, Issue::UnsupportedState(_))),
        "expected UnsupportedState for unknown synthetic class, got {:?}",
        snap2.diagnostics
    );
}
