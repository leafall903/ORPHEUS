use serde::Deserialize;

use super::*;

const ACCUMULATOR: &str = "STU_B5C87F3D";
const ENTITY: u32 = 691;
const MARKER: u32 = 847;

#[derive(Deserialize)]
struct Contract {
    schema_version: u8,
    evidence: String,
    input: Input,
}

#[derive(Deserialize)]
struct Input {
    placements: Vec<(u32, u16)>,
    dormant_fields: Json,
    contexts: Vec<ContextCase>,
}

#[derive(Deserialize)]
struct ContextCase {
    available: Option<bool>,
    admitted: bool,
}

struct AccumulatorWorld {
    site: Site,
    available: Option<bool>,
}

impl World for AccumulatorWorld {
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        None
    }
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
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
impl WorldCombat for AccumulatorWorld {
    fn local_combat_context_available(&self, site: Site) -> Option<bool> {
        assert_eq!(site, self.site);
        self.available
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
impl WorldSpatial for AccumulatorWorld {
    fn body_eye_position(&self, _: u32) -> Option<[f64; 3]> {
        panic!("an unimplemented accumulator must not evaluate its position")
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
impl WorldEntities for AccumulatorWorld {
    fn native(&mut self, _: Site, _: &Json) -> Option<Value> {
        panic!("an unimplemented accumulator must not evaluate its spatial inputs")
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

fn mark(position: u16, value: bool) -> Json {
    node(
        position,
        "STUStatescriptActionSetVar",
        None,
        json!({"m_out_Var": var(MARKER, true), "m_value": value}),
    )
}

#[test]
fn accumulator_preserves_lifecycle_only_when_local_context_is_known_absent() {
    let contract: Contract = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-local-combat-accumulator-v1.json"
    )))
    .unwrap();
    assert_eq!(contract.schema_version, 1);
    assert_eq!(contract.evidence, "synthetic-rust");

    for &(graph_index, position) in &contract.input.placements {
        let mut fields = contract.input.dormant_fields.clone();
        fields["m_onBeginPlug"] = plug(&[(1, "m_inPlug")], &[]);
        fields["m_onEndPlug"] = plug(&[(2, "m_inPlug")], &[]);
        let mut fixture = graph(
            graph_index,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug": plug(&[(position, "m_beginPlug")], &[])}),
                ),
                mark(1, true),
                mark(2, false),
                node(position, ACCUMULATOR, Some(0), fields),
            ],
            json!([position]),
            json!([0]),
        );
        fixture["items"] = json!(position + 1);
        fixture["header"]["m_nodesBitCount"] = json!(7);
        let graphs = Arc::new(store(vec![fixture]));
        let site = Site {
            entity: ENTITY,
            instance: 1,
            graph: graph_index,
            node: Some(position),
        };

        for &ContextCase {
            available,
            admitted,
        } in &contract.input.contexts
        {
            let label = format!("graph {graph_index:#06x}, node {position}, context {available:?}");
            let mut world = AccumulatorWorld { site, available };
            let mut component = Component::start(
                Arc::clone(&graphs),
                ENTITY,
                Variables::new(),
                vec![Root::new(1, graph_index)],
                0,
                &mut world,
                MAX_INIT_WORK,
            )
            .unwrap();
            component.advance_frame(8, &mut world).unwrap();
            let snapshot = component.snapshot().unwrap();
            if admitted {
                assert!(snapshot.diagnostics.is_empty(), "{label}");
                let state = &snapshot.instances[&1].states[&0];
                assert!(state.active, "{label}");
                assert_eq!(state.kind, StateKind::Plain, "{label}");
                assert_eq!(snapshot.variables[&MARKER], Value::Bool(true), "{label}");

                component.debug_end_state(1, 0, &mut world).unwrap();
                let ended = component.snapshot().unwrap();
                assert!(!ended.instances[&1].states[&0].active, "{label}");
                assert_eq!(ended.variables[&MARKER], Value::Bool(false), "{label}");
            } else {
                assert!(
                    matches!(
                        snapshot.diagnostics.as_slice(),
                        [Diagnostic {
                            site: diagnostic_site,
                            issue: Issue::UnsupportedState(class),
                            registration_rejected: false,
                            ..
                        }] if class == ACCUMULATOR && diagnostic_site == &site
                    ),
                    "{label}: {:?}",
                    snapshot.diagnostics
                );
                assert!(!snapshot.instances[&1].states.contains_key(&0), "{label}");
                assert!(!snapshot.variables.contains_key(&MARKER), "{label}");
            }
        }
    }
}
