use super::*;

const OWNER: u32 = 51;
const TARGET: u32 = 53;
const PROFILE: u64 = 0x0690_0000_0000_00aa;

#[test]
fn profiled_radius_tracker_uses_authored_center_and_available_samples() {
    #[derive(serde::Deserialize)]
    struct Input {
        profile: String,
        position: [f64; 3],
        radius: f64,
        sample_ms: [u64; 3],
        initial_candidates: Vec<u32>,
    }

    #[derive(serde::Deserialize)]
    struct Expected {
        center: [f64; 3],
        initial: Vec<u32>,
        missing_sample: Vec<u32>,
        empty_sample: Vec<u32>,
    }

    #[derive(serde::Deserialize)]
    struct Contract {
        input: Input,
        expected: Expected,
    }

    struct Scene {
        input: Input,
        center: [f64; 3],
        sample: Option<(u64, Vec<u32>)>,
        queried: Vec<u64>,
    }

    impl World for Scene {
        fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
            self.known_position(entity)
        }
        fn entity_variable(&mut self, entity: u32, variable: u32) -> Option<Value> {
            (variable == 91).then_some(Value::Bool(entity == TARGET + 2))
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
        fn entities(&self) -> Option<&dyn WorldEntities> {
            Some(self)
        }
        fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
            Some(self)
        }
    }
    impl WorldMovement for Scene {
        fn known_position(&self, entity: u32) -> Option<[f64; 3]> {
            (entity == OWNER).then_some(self.input.position)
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
        fn queue_scripted_motion(
            &mut self,
            _site: Site,
            _frame: u32,
            _motion: ScriptedMotion,
        ) -> Option<bool> {
            None
        }
        fn set_surface_target_mode(
            &mut self,
            _site: Site,
            _mode: Option<SurfaceTargetMode>,
        ) -> bool {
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
        fn set_wall_contact_state(
            &mut self,
            _site: Site,
            _contact: bool,
        ) -> Option<WallContactState> {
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
    impl WorldSpatial for Scene {
        fn has_profiled_radius_targets(&self, site: Site) -> bool {
            site.entity == OWNER
        }
        fn profiled_radius_targets(
            &mut self,
            site: Site,
            sample_ms: u64,
            center: [f64; 3],
            radius: f64,
            profile: u64,
        ) -> Option<Vec<TrackedTarget>> {
            assert_eq!(site.entity, OWNER);
            assert_eq!(center, self.center);
            assert_eq!(radius, self.input.radius);
            assert_eq!(profile, PROFILE);
            self.queried.push(sample_ms);
            let (available_ms, candidates) = self.sample.as_ref()?;
            (*available_ms == sample_ms)
                .then(|| candidates.iter().copied().map(Into::into).collect())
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
    impl WorldEntities for Scene {
        fn entity_filter_flags(&self, _: Site, entity: u32) -> Option<u64> {
            Some(if entity == TARGET + 1 { 1 } else { 5 })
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

    let Contract { input, expected } = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-profiled-radius-v1.json"
    )))
    .unwrap();
    let [initial_ms, unavailable_ms, empty_ms] = input.sample_ms;
    let angle = json!({"$":"STUConfigVarFloat", "m_value":360.0});
    let graphs = store(vec![graph(
        29,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug": plug(&[(1, "m_beginPlug")], &[])}),
            ),
            node(
                1,
                "STUStatescriptStateTrackTargets",
                Some(0),
                json!({
                    "m_DD792FF0":1, "m_08285CD6":1, "m_32AFE9AA":1,
                    "m_E46A19A3":angle, "m_A30B383E":angle, "m_D45E22FA":angle,
                    "m_8DCA77B6":{"$":"STU_B5A0CAF0"},
                    "m_D59188D5":{"$":"STU_919FD47C",
                        "m_configVars":[{"$":"STU_B5A0CAF0"}],
                        "m_expression":{"m_D99EF254":[0.0, 2.0],
                            "m_opcodes":[14,0,6,0,6,1,6,0,58,23,0]}},
                    "m_radius":var(33, false),
                    "m_3D667CE3":{"$":"STUConfigVarFilter",
                        "m_C1903771":{"$":"STU_20DB8AB5","m_C1903771":input.profile}},
                    "m_filter":{"$":"STUConfigVarFilter","m_84065FD1":1,"m_1E14CCA8":4,
                        "m_condition":{"$":"STU_919FD47C",
                            "m_expression":{"m_dynamicVars":[var(8, false), var(91, false)],
                                "m_opcodes":[13,0,7,1,15,30,0]}}},
                    "m_8A2905A0":var(34, false),
                }),
            ),
        ],
        json!([1]),
        json!([0]),
    )]);
    let mut scene = Scene {
        center: expected.center,
        sample: Some((initial_ms, input.initial_candidates.clone())),
        queried: Vec::new(),
        input,
    };
    let mut root = Root::new(1, 29);
    root.variables.insert(33, Value::Float(scene.input.radius));
    let mut vm = Component::start(
        graphs.into(),
        OWNER,
        Variables::new(),
        vec![root],
        0,
        &mut scene,
        MAX_INIT_WORK,
    )
    .unwrap();
    let assert_targets = |vm: &Component, ids: Vec<u32>| {
        let snapshot = vm.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(
            snapshot.instances[&1].variables.get(&34),
            Some(&Value::Array(ids.into_iter().map(Value::Entity).collect())),
        );
    };
    assert_targets(&vm, expected.initial);

    scene.sample = Some((empty_ms, Vec::new()));
    vm.advance_clock(unavailable_ms, &mut scene).unwrap();
    assert_targets(&vm, expected.missing_sample);
    vm.advance_clock(empty_ms, &mut scene).unwrap();
    assert_targets(&vm, expected.empty_sample);
    assert_eq!(scene.queried, [initial_ms, unavailable_ms, empty_ms]);
}

#[derive(Default)]
struct ContactWorld {
    volume: std::cell::Cell<Option<ContactVolume>>,
    source_frame: Option<u32>,
    damage: Vec<(u32, f64, Option<[f64; 3]>)>,
}

impl World for ContactWorld {
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
    fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
        self.known_position(entity)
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
    fn entities(&self) -> Option<&dyn WorldEntities> {
        Some(self)
    }
    fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
        Some(self)
    }
}
impl WorldCombat for ContactWorld {
    fn queue_contact_damage(
        &mut self,
        site: Site,
        source_frame: u32,
        damage: f64,
        hits: &[(u32, Option<[f64; 3]>)],
    ) -> bool {
        assert_eq!(site.entity, OWNER);
        self.source_frame = Some(source_frame);
        self.damage
            .extend(hits.iter().map(|&(id, impulse)| (id, damage, impulse)));
        true
    }
    fn queue_modify_health(
        &mut self,
        _: Site,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
    ) -> bool {
        self.damage.push((target, -delta, impulse));
        true
    }
    fn set_combat_mod(&mut self, _site: Site, _entry: Option<CombatModEntry>) -> bool {
        false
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
        site: Site,
        _instigator: Option<u32>,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
        _loadout: Option<u64>,
        _tags: HitTags,
    ) -> bool {
        self.queue_modify_health(site, target, delta, impulse)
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
impl WorldMovement for ContactWorld {
    fn known_position(&self, entity: u32) -> Option<[f64; 3]> {
        match entity {
            OWNER => Some([0.0; 3]),
            TARGET => Some([2.0, 0.0, 0.0]),
            _ => None,
        }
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
impl WorldSpatial for ContactWorld {
    fn body_eye_position(&self, entity: u32) -> Option<[f64; 3]> {
        (entity == OWNER).then_some([0.0, 1.25, 0.0])
    }
    fn contact_volume_targets(
        &self,
        site: Site,
        volume: ContactVolume,
    ) -> Option<Vec<ContactTarget>> {
        assert_eq!(site.entity, OWNER);
        self.volume.set(Some(volume));
        Some(vec![
            ContactTarget {
                entity: TARGET,
                feet: [2.0, 0.0, 0.0],
            },
            ContactTarget {
                entity: TARGET + 1,
                feet: [3.0, 0.0, 0.0],
            },
        ])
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
impl WorldEntities for ContactWorld {
    fn room_actor_identity(&self, entity: u32) -> Option<u64> {
        (entity == OWNER).then_some(300)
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
fn discrete_modify_health_uses_authored_impulse_independently_of_graph_id() {
    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/combat-knockback-v1.json"
    )))
    .unwrap();
    let input = &fixture["input"]["modify_health"];
    let expected = &fixture["expected"];
    let scalar = |value: &Json| json!({"$":"STUConfigVarFloat", "m_value":value});
    let vector = &input["explicit_vector"];
    let cases = [
        (json!({}), &expected["damage_only_impulse"]),
        (
            json!({
                "m_E33EFEE1":scalar(&input["horizontal"]),
                "m_10399AE7":scalar(&json!(1)),
                "m_583C208B":scalar(&input["pop_up"])
            }),
            &expected["radial_impulse_at_positive_x"],
        ),
        (
            json!({"m_1376B4DF":{"$":"STUConfigVarVec3",
                "m_value":{"X":vector[0], "Y":vector[1], "Z":vector[2]}
            }}),
            vector,
        ),
    ];
    // Two formerly special-cased graph IDs and an arbitrary third graph run identical inputs.
    for index in [0x0b27, 0x0dd8, 0x545a] {
        for (fields, impulse) in &cases {
            let mut effect = fields.clone();
            effect["$"] = json!("STUStatescriptModifyHealth");
            effect["m_amount"] = scalar(&input["amount"]);
            effect["m_93CDFD2F"] = json!(1);
            let health = node(
                0,
                "STUStatescriptStateModifyHealth",
                Some(0),
                json!({
                    "m_FA3ECC43":var(9, false), "m_modifyHealth":effect, "m_8B707686":1
                }),
            );
            let graphs = Arc::new(store(vec![graph(
                index,
                vec![health],
                json!([0]),
                json!([]),
            )]));
            let mut root = Root::listener(1, index, None);
            root.variables.insert(9, Value::Entity(TARGET));
            let mut world = ContactWorld::default();
            let mut component = Component::start(
                graphs,
                OWNER,
                Variables::new(),
                vec![root],
                1,
                &mut world,
                MAX_INIT_WORK,
            )
            .unwrap();
            component
                .run(&mut world, |vm| {
                    vm.begin(
                        StateKey {
                            instance: 1,
                            raw: 0,
                        },
                        0,
                    )
                })
                .unwrap();
            assert_eq!(
                world.damage,
                [(
                    TARGET,
                    input["amount"].as_f64().unwrap(),
                    serde_json::from_value((*impulse).clone()).unwrap()
                )],
                "graph {index:#x}, fields {fields}"
            );
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared build 104319 StateScript graphs"]
fn prepared_piledriver_victim_node_emits_one_authored_pop_up() {
    let dir = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").expect("ORPHEUS_RUNTIME_DIR"));
    let graphs = Arc::new(GraphStore::load(dir.join("data/game_graphs_174.json.gz")).unwrap());
    let graph = graphs.graph(0x160a).unwrap();
    let victim = graph
        .nodes
        .iter()
        .find(|node| node.class == "STUStatescriptStateModifyHealth")
        .unwrap();
    let key = StateKey {
        instance: 1,
        raw: victim.state.unwrap(),
    };
    let mut root = Root::listener(1, graph.index, None);
    // Supply the landing loop's current index, victims, damage, planar speed and radius.
    root.variables.extend([
        (39, Value::Integer(0)),
        (375, Value::Array(vec![Value::Entity(TARGET)])),
        (476, Value::Float(37.0)),
        (9275, Value::Float(4.0)),
        (6252, Value::Float(5.0)),
    ]);
    let mut world = ContactWorld::default();
    let mut component = Component::start(
        Arc::clone(&graphs),
        OWNER,
        Variables::new(),
        vec![root],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component
        .run(&mut world, |vm| {
            vm.apply_generic_modify_health(key, victim, None)
        })
        .unwrap();
    assert_eq!(world.damage, [(TARGET, 37.0, Some([-4.0, 11.0, 0.0]))]);
}

#[test]
fn authored_contact_damage_uses_the_linked_volume_once_per_activation() {
    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-contact-combat-v1.json"
    )))
    .unwrap();
    let input = &fixture["input"];
    let offset: [f64; 3] = serde_json::from_value(input["offset"].clone()).unwrap();
    let owner = json!({"$":"STU_B5A0CAF0"});
    let vector = |[x, y, z]: [f64; 3]| {
        json!({
            "$":"STUConfigVarVec3", "m_value":{"X":x,"Y":y,"Z":z}
        })
    };
    for (index, tracker, damage) in [(0x3341, 1, 2), (0x527e, 6, 8)] {
        let mut authored = graph(
            index,
            vec![
                node(
                    tracker,
                    "STUStatescriptStateTrackTargets",
                    Some(0),
                    json!({
                        "m_95FFC3C5":1,
                        "m_8DCA77B6":owner,
                        "m_05BE62DD":vector(offset),
                        "m_D59188D5":{"$":"STU_21A13145","m_entity":owner},
                        "m_radius":input["radius"],
                        "m_8A2905A0":var(401, false),
                        "m_24A4AB8A":var(412, false),
                        "m_filter":{"$":"STUConfigVarFilter","m_84065FD1":64,"m_4EA686DB":20,"m_89831602":1},
                        "m_3D667CE3":{"$":"STUConfigVarFilter","m_C1903771":{
                            "$":"STU_20DB8AB5","m_C1903771":format!("0x{PROFILE:016X}")
                        }},
                        "m_subgraphPlug":plug(&[(damage,"m_beginPlug")], &[1]),
                    }),
                ),
                node(
                    damage,
                    "STUStatescriptStateModifyHealth",
                    Some(1),
                    json!({
                        "m_DD792FF0":3,
                        "m_FA3ECC43":var(401,false),
                        "m_B12BFE8B":var(412,false),
                        "m_modifyHealth":{
                            "$":"STUStatescriptModifyHealth",
                            "m_93CDFD2F":1,
                            "m_instigator":owner,
                            "m_724CBA57":owner,
                            "m_C0139FA6":vector([0.0;3]),
                            "m_amount":input["damage"],
                            "m_E33EFEE1":input["knockback"][0],
                            "m_10399AE7":input["knockback"][1],
                            "m_knockbackRings":[{
                                "$":"STUStatescriptModifyHealthKnockbackRing",
                                "m_radius":3.0, "m_579D7CFF":1.0, "m_10399AE7":1.0
                            }]
                        }
                    }),
                ),
            ],
            json!([tracker, damage]),
            json!([]),
        );
        authored["items"] = json!(damage + 1);
        let bundle = json!({
            "version":1, "graphs":[authored], "bodies":{}, "missing":[],
            "static_ray_profiles":{(format!("0x{PROFILE:016X}")):24}
        });
        let graphs =
            Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
        assert!(graphs.uses_spatial_actor_rays());
        assert_eq!(graphs.static_ray_category(PROFILE), Some(24));
        let mut world = ContactWorld::default();
        let mut component = Component::start(
            graphs,
            OWNER,
            Variables::new(),
            vec![Root::listener(1, index, None)],
            input["start_frame"].as_u64().unwrap() as u32,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let key = StateKey {
            instance: 1,
            raw: 0,
        };
        for _ in 0..2 {
            component.run(&mut world, |vm| vm.begin(key, 0)).unwrap();
        }
        let source_frame = input["start_frame"].as_u64().unwrap() as u32;
        component
            .advance_frame(source_frame + 1, &mut world)
            .unwrap();
        let volume = world.volume.get().unwrap();
        assert_eq!(world.source_frame, Some(volume.source_frame));
        assert_eq!(
            u64::from(volume.source_frame),
            fixture["expected"]["source_frame"].as_u64().unwrap()
        );
        assert_eq!(volume.profile, PROFILE);
        assert_eq!(volume.offset, offset);
        assert_eq!(volume.radius, input["radius"].as_f64().unwrap());
        let expected = &fixture["expected"];
        let amount = input["damage"].as_f64().unwrap();
        assert_eq!(
            world.damage,
            [
                (
                    TARGET,
                    amount,
                    serde_json::from_value(expected["full_impulse"].clone()).unwrap()
                ),
                (
                    TARGET + 1,
                    amount,
                    serde_json::from_value(expected["outside_impulse"].clone()).unwrap()
                ),
            ]
        );
        let snapshot = component.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(
            snapshot.instances[&1].variables.get(&401),
            Some(&Value::Array(vec![
                Value::Entity(TARGET),
                Value::Entity(TARGET + 1),
            ]))
        );
    }
}

#[derive(Default)]
struct ContactEffects(Vec<(u64, Vec<u32>)>);

impl World for ContactEffects {
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        None
    }
    fn combat(&self) -> Option<&dyn WorldCombat> {
        Some(self)
    }
    fn combat_mut(&mut self) -> Option<&mut dyn WorldCombat> {
        Some(self)
    }
}
impl WorldCombat for ContactEffects {
    fn emit_contact_effect(
        &mut self,
        site: Site,
        source: u32,
        resource: u64,
        targets: &[u32],
    ) -> bool {
        assert_eq!(site.entity, OWNER);
        assert_eq!(source, OWNER);
        self.0.push((resource, targets.to_vec()));
        true
    }
    fn set_combat_mod(&mut self, _site: Site, _entry: Option<CombatModEntry>) -> bool {
        false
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
        site: Site,
        _instigator: Option<u32>,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
        _loadout: Option<u64>,
        _tags: HitTags,
    ) -> bool {
        self.queue_modify_health(site, target, delta, impulse)
    }
    fn cooldown_rate_modifier(&self, _site: Site) -> Option<f64> {
        None
    }

    fn can_break_breakables(&self, _site: Site) -> bool {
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

#[test]
fn contact_effect_uses_the_authored_resource_and_reacts_to_target_changes() {
    let data: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-contact-effect-v1.json"
    )))
    .unwrap();
    let input = &data["input"];
    let initial: Vec<u32> = serde_json::from_value(input["initial_targets"].clone()).unwrap();
    let changed: Vec<u32> = serde_json::from_value(input["changed_targets"].clone()).unwrap();
    let authored_targets =
        |ids: &[u32]| Value::Array(ids.iter().copied().map(Value::Entity).collect());
    for placement in input["placements"].as_array().unwrap() {
        let index = placement["graph"].as_u64().unwrap() as u32;
        let position = placement["node"].as_u64().unwrap() as u16;
        let resource = crate::script_graph::asset_guid(&placement["contact_set"]).unwrap();
        let mut effect = node(
            position,
            "STU_23A00A53",
            Some(0),
            json!({
                "m_53FCEDBF":var(345, false),
                "m_63CB0D07":{"$":"STU_B5A0CAF0"},
                "m_contactSet":{"$":"STUConfigVarContactSet","m_contactSet":placement["contact_set"]},
                "m_BF5B22B7":[{"$":"STUStatescriptRemoteSyncVar","m_0D09D2D9":"0x0D80000000000159","m_56341592":0}],
            }),
        );
        effect["remote"] = json!(0);
        let mut unsynced = effect.clone();
        unsynced["fields"]["m_BF5B22B7"] = json!([]);
        let graph_with = |node: Json| {
            let mut authored = graph(index, vec![node], json!([position]), json!([]));
            authored["items"] = json!(position + 1);
            authored["remote"] = json!([position]);
            Arc::new(store(vec![authored]))
        };
        assert!(!graph_with(unsynced).uses_room_spatial_frame());
        let graphs = graph_with(effect);
        assert!(graphs.uses_room_spatial_frame());
        let mut world = ContactEffects::default();
        let mut component = Component::start(
            graphs,
            OWNER,
            Variables::new(),
            vec![Root::listener(1, index, None)],
            7,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        component
            .set_instance_variable(1, 345, authored_targets(&initial), &mut world)
            .unwrap();
        let key = StateKey {
            instance: 1,
            raw: 0,
        };
        component.run(&mut world, |vm| vm.begin(key, 0)).unwrap();
        component
            .set_instance_variable(1, 345, authored_targets(&changed), &mut world)
            .unwrap();
        component.run_now(&mut world).unwrap();
        assert_eq!(
            world.0,
            [(resource, initial.clone()), (resource, changed.clone())]
        );
        component
            .run(&mut world, |vm| vm.end(key, false, 0))
            .unwrap();
        component
            .set_instance_variable(1, 345, authored_targets(&initial), &mut world)
            .unwrap();
        component.run_now(&mut world).unwrap();
        assert_eq!(world.0.len(), 2);
        assert!(component.snapshot().unwrap().initialization_complete());
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Junkenstein graphs"]
fn prepared_contact_effect_accepts_distinct_104319_contact_sets() {
    let runtime = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let graphs = Arc::new(GraphStore::load(runtime.join("data/game_graphs_174.json.gz")).unwrap());
    for (index, position, asset) in [
        (0x0c89, 49, 0x0120_0000_0000_0015),
        (0x01c8, 28, 0x0120_0000_0000_017d),
    ] {
        let graph = graphs.graph(index).unwrap();
        let node = graph.node(position).unwrap();
        assert_eq!(node.contact_effect_resource(), Some(asset));
        let raw = node.state.unwrap();
        let target = crate::script_expr::dynamic(node.field("m_53FCEDBF").unwrap())
            .unwrap()
            .unwrap();
        let mut world = ContactEffects::default();
        let mut component = Component::start(
            Arc::clone(&graphs),
            OWNER,
            Variables::new(),
            vec![Root::listener(1, index, None)],
            7,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        component
            .set_instance_variable(
                1,
                target.id,
                Value::Array(vec![Value::Entity(TARGET)]),
                &mut world,
            )
            .unwrap();
        component.begin_state(1, raw, &mut world).unwrap();
        assert_eq!(world.0, [(asset, vec![TARGET])]);
    }
}

#[test]
fn tracked_contact_rechecks_its_transition_when_a_matching_body_enters() {
    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/combat-knockback-v1.json"
    )))
    .unwrap();
    let case = &fixture["input"]["changed_contact"];
    let body_mask = case["body_mask"].as_u64().unwrap();
    let prop_mask = case["prop_mask"].as_u64().unwrap();
    let heading = case["heading_degrees"].as_f64().unwrap();
    struct Scene {
        body_present: bool,
        body_mask: u64,
        prop_mask: u64,
        heading: f64,
    }
    impl World for Scene {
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
    impl WorldSpatial for Scene {
        fn cone_targets_directed(
            &self,
            _: Site,
            _: u32,
            _: [f64; 3],
            _: f64,
            _: f64,
            _: f64,
            yaw: Option<f64>,
            pitch: Option<f64>,
            _: bool,
            _: &Json,
        ) -> Option<Vec<crate::script_init::TrackedTarget>> {
            assert_eq!((yaw, pitch), (Some(self.heading), None));
            Some(
                if self.body_present {
                    vec![TARGET + 1, TARGET]
                } else {
                    vec![TARGET + 1]
                }
                .into_iter()
                .map(Into::into)
                .collect(),
            )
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
    impl WorldEntities for Scene {
        fn entity_filter_flags(&self, _: Site, entity: u32) -> Option<u64> {
            Some(if entity == TARGET {
                self.body_mask
            } else {
                self.prop_mask
            })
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
    let mut world = Scene {
        body_present: false,
        body_mask,
        prop_mask,
        heading,
    };
    let mut condition = node(
        1,
        "STU_3387AB5D",
        None,
        json!({
            "m_condition":var(12,false), "m_truePlug":plug(&[(2,"m_inPlug")], &[])
        }),
    );
    condition["fields"]["m_ADEB6E05"] = json!(true);
    let authored = graph(
        0x5501,
        vec![
            node(
                0,
                "STUStatescriptStateTrackTargets",
                Some(0),
                json!({
                    "m_radius":1.0, "m_A30B383E":60.0,
                    "m_D45E22FA":{"$":"STUConfigVarFloat","m_value":heading},
                    "m_filter":{"$":"STUConfigVarFilter","m_84065FD1":body_mask},
                    "m_8A2905A0":var(12,false), "m_transitionPlug":[plug(&[(1,"m_inPlug")], &[])]
                }),
            ),
            condition,
            node(
                2,
                "STUStatescriptActionSetVar",
                None,
                json!({"m_out_Var":var(15,false),"m_value":1}),
            ),
        ],
        json!([0]),
        json!([]),
    );
    let mut component = Component::start(
        Arc::new(store(vec![authored])),
        OWNER,
        Variables::new(),
        vec![Root::listener(1, 0x5501, None)],
        5,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component
        .run(&mut world, |vm| {
            vm.begin(
                StateKey {
                    instance: 1,
                    raw: 0,
                },
                0,
            )
        })
        .unwrap();
    assert_ne!(
        component.snapshot().unwrap().instances[&1]
            .variables
            .get(&15),
        Some(&Value::Integer(1))
    );
    world.body_present = true;
    component.advance_frame(6, &mut world).unwrap();
    let instance = &component.snapshot().unwrap().instances[&1];
    assert_eq!(
        instance.variables.get(&12),
        Some(&Value::Array(vec![Value::Entity(TARGET)]))
    );
    assert_eq!(instance.variables.get(&15), Some(&Value::Integer(1)));
}

#[test]
fn discrete_one_shot_modify_health_and_continuous_track_targets_finish_cleanly() {
    #[derive(Default)]
    struct LocalWorld {
        body_present: bool,
        damage: Vec<(u32, f64)>,
    }
    impl World for LocalWorld {
        fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
            match entity {
                OWNER => Some([0.0; 3]),
                TARGET => Some([2.0, 0.0, 0.0]),
                _ => None,
            }
        }
        fn combat(&self) -> Option<&dyn WorldCombat> {
            Some(self)
        }
        fn combat_mut(&mut self) -> Option<&mut dyn WorldCombat> {
            Some(self)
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
    impl WorldCombat for LocalWorld {
        fn queue_modify_health(
            &mut self,
            _site: Site,
            target: u32,
            delta: f64,
            _impulse: Option<[f64; 3]>,
        ) -> bool {
            self.damage.push((target, -delta));
            true
        }
        fn set_combat_mod(&mut self, _site: Site, _entry: Option<CombatModEntry>) -> bool {
            false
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
        fn break_breakables_in_sphere(
            &mut self,
            _site: Site,
            _center: [f64; 3],
            _radius: f64,
        ) -> bool {
            false
        }
        fn queue_health_change(&mut self, _site: Site, _target: u32, _delta: f64) -> bool {
            false
        }
        fn queue_modify_health_with_instigator(
            &mut self,
            site: Site,
            _instigator: Option<u32>,
            target: u32,
            delta: f64,
            impulse: Option<[f64; 3]>,
            _loadout: Option<u64>,
            _tags: HitTags,
        ) -> bool {
            self.queue_modify_health(site, target, delta, impulse)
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
    impl WorldSpatial for LocalWorld {
        fn swept_tracked_targets(
            &mut self,
            _site: Site,
            _origin: u32,
            _offset: [f64; 3],
            _end_offset: Option<[f64; 3]>,
            _local_space: bool,
            _radius: f64,
            _sight_origin: Option<[f64; 3]>,
            _visible: bool,
            _filter: &Json,
        ) -> Option<Vec<TrackedTarget>> {
            Some(if self.body_present {
                vec![TrackedTarget {
                    entity: TARGET,
                    surface_distance: Some(0.5),
                }]
            } else {
                Vec::new()
            })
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
    impl WorldEntities for LocalWorld {
        fn entity_alive(&self, _site: Site, entity: u32) -> bool {
            entity == TARGET && self.body_present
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

    // 1. One-shot discrete ModifyHealth (m_8B707686 == 1) finishes immediately even with 0 targets.
    let one_shot = graph(
        0x5502,
        vec![node(
            0,
            "STUStatescriptStateModifyHealth",
            Some(0),
            json!({
                "m_7B2B3F5C": 0,
                "m_DD792FF0": 1,
                "m_8B707686": 1,
                "m_FA3ECC43": var(12, false),
                "m_modifyHealth": {
                    "$": "STUStatescriptModifyHealth",
                    "m_93CDFD2F": 1,
                    "m_amount": 50.0,
                }
            }),
        )],
        json!([0]),
        json!([]),
    );
    let mut world = LocalWorld::default();
    let mut component = Component::start(
        Arc::new(store(vec![one_shot])),
        OWNER,
        Variables::new(),
        vec![Root::listener(1, 0x5502, None)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component
        .run(&mut world, |vm| {
            vm.begin(
                StateKey {
                    instance: 1,
                    raw: 0,
                },
                0,
            )
        })
        .unwrap();
    component.run_now(&mut world).unwrap();
    assert!(
        !component.snapshot().unwrap().instances[&1].states[&0].active,
        "one-shot m_8B707686==1 ModifyHealth must finish immediately even with 0 targets"
    );
    assert!(world.damage.is_empty());

    // 2. Continuous TrackTargets (m_1C2A9945 == 0) with direct transitionPlug -> m_beginPlug
    // waits until a target enters, then transitions into the unscoped discrete ModifyHealth,
    // which deals damage once and finishes cleanly.
    let tracker_and_damage = graph(
        0x5503,
        vec![
            node(
                0,
                "STUStatescriptStateTrackTargets",
                Some(0),
                json!({
                    "m_1C2A9945": 0,
                    "m_radius": 5.0,
                    "m_8A2905A0": var(468, false),
                    "m_transitionPlug": [plug(&[(1, "m_beginPlug")], &[])],
                }),
            ),
            node(
                1,
                "STUStatescriptStateModifyHealth",
                Some(1),
                json!({
                    "m_7B2B3F5C": 0,
                    "m_DD792FF0": 3,
                    "m_8B707686": 1,
                    "m_FA3ECC43": var(468, false),
                    "m_modifyHealth": {
                        "$": "STUStatescriptModifyHealth",
                        "m_93CDFD2F": 1,
                        "m_amount": 75.0,
                    }
                }),
            ),
        ],
        json!([0, 1]),
        json!([]),
    );
    let mut world = LocalWorld::default();
    let mut component = Component::start(
        Arc::new(store(vec![tracker_and_damage])),
        OWNER,
        Variables::new(),
        vec![Root::listener(1, 0x5503, None)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component
        .run(&mut world, |vm| {
            vm.begin(
                StateKey {
                    instance: 1,
                    raw: 0,
                },
                0,
            )
        })
        .unwrap();
    let snap = component.snapshot().unwrap();
    assert!(
        snap.instances[&1].states[&0].active,
        "continuous TrackTargets must remain active while 0 targets are tracked"
    );
    assert!(
        !snap.instances[&1].states.get(&1).is_some_and(|s| s.active),
        "ModifyHealth must not activate before a target is tracked"
    );

    world.body_present = true;
    component.advance_frame(2, &mut world).unwrap();
    let snap = component.snapshot().unwrap();
    assert_eq!(world.damage, [(TARGET, 75.0)]);
    assert!(
        !snap.instances[&1].states[&0].active,
        "TrackTargets should abort once its direct state transition fires"
    );
    assert!(
        !snap.instances[&1].states[&1].active,
        "unscoped discrete ModifyHealth must finish cleanly after applying damage"
    );
}

#[test]
fn stu_550d0c5c_event_plug_does_not_fire_on_valid_targets() {
    let g = graph(
        0x5504,
        vec![
            node(
                0,
                "STU_550D0C5C",
                Some(0),
                json!({
                    "m_targets": [TARGET],
                    "m_C41A9BE2": {
                        "$": "STU_E2DB5B06",
                        "links": [[1, "m_inPlug"]],
                    }
                }),
            ),
            node(
                1,
                "STUStatescriptActionSetVar",
                None,
                json!({
                    "m_out_Var": var(59, false),
                    "m_value": 1,
                }),
            ),
        ],
        json!([0]),
        json!([]),
    );
    struct EmptyWorld;
    impl World for EmptyWorld {
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
    }
    let mut world = EmptyWorld;
    let mut component = Component::start(
        Arc::new(store(vec![g])),
        OWNER,
        Variables::new(),
        vec![Root::listener(1, 0x5504, None)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component
        .run(&mut world, |vm| {
            vm.begin(
                StateKey {
                    instance: 1,
                    raw: 0,
                },
                0,
            )
        })
        .unwrap();
    component.advance_frame(2, &mut world).unwrap();
    let snap = component.snapshot().unwrap();
    assert!(
        !snap.instances[&1].variables.contains_key(&59),
        "STU_550D0C5C with m_C41A9BE2: STU_E2DB5B06 must not fire solely on valid m_targets"
    );
}
