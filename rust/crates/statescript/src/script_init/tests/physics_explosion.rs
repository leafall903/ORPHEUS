use serde::Deserialize;

use super::*;

const CLASS: &str = "STUStatescriptStatePhysicsExplosion";
const ENTITY: u32 = 749;
const INSTANCE: u16 = 1;
const TRANSITION_MARKER: u32 = 985;

#[derive(Deserialize)]
struct Contract {
    schema_version: u8,
    case_id: String,
    evidence: String,
    input: Input,
}

#[derive(Deserialize)]
struct Input {
    placements: Vec<Placement>,
    fields: Json,
    nested_plug: Json,
    contexts: Vec<ContextCase>,
}

#[derive(Deserialize)]
struct Placement {
    graph: u32,
    position: u16,
    networked: bool,
}

impl Placement {
    fn site(&self) -> Site {
        Site {
            entity: ENTITY,
            instance: INSTANCE,
            graph: self.graph,
            node: Some(self.position),
        }
    }
}

#[derive(Deserialize)]
struct ContextCase {
    has_dynamic_map_rigid_bodies: Option<bool>,
    admitted: bool,
}

struct StaticMapHost {
    site: Site,
    has_dynamic_map_rigid_bodies: Option<bool>,
}

impl World for StaticMapHost {
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        panic!("map explosion evaluated a dormant position")
    }
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        panic!("map explosion read a dormant entity variable")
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
impl WorldCombat for StaticMapHost {
    fn queue_health_change(&mut self, _: Site, _: u32, _: f64) -> bool {
        panic!("map explosion attempted an actor health change")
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
impl WorldSpatial for StaticMapHost {
    fn has_dynamic_map_rigid_bodies(&self, site: Site) -> Option<bool> {
        assert_eq!(site, self.site);
        self.has_dynamic_map_rigid_bodies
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
impl WorldEntities for StaticMapHost {
    fn native(&mut self, _: Site, _: &Json) -> Option<Value> {
        panic!("map explosion evaluated a dormant native operand")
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

fn contract() -> Input {
    let contract: Contract = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-static-map-explosion-v1.json"
    )))
    .unwrap();
    assert_eq!(contract.schema_version, 1);
    assert_eq!(contract.case_id, "script-static-map-explosion.synthetic.v1");
    assert_eq!(contract.evidence, "synthetic-rust");
    contract.input
}

fn start(
    placement: &Placement,
    fields: Json,
    reciprocal_remote: bool,
    world: &mut StaticMapHost,
) -> Component {
    let position = placement.position;
    let mut explosion = node(position, CLASS, Some(0), fields);
    explosion["server_only"] = json!(!placement.networked);
    if placement.networked {
        explosion["remote"] = json!(0);
    }
    let nodes = vec![
        node(
            0,
            "STUStatescriptEntry",
            None,
            json!({"m_outPlug": plug(&[(position, "m_beginPlug")], &[])}),
        ),
        node(
            1,
            "STUStatescriptActionSetVar",
            None,
            json!({"m_out_Var": var(TRANSITION_MARKER, true), "m_value": true}),
        ),
        explosion,
    ];
    let mut definition = graph(placement.graph, nodes, json!([position]), json!([0]));
    definition["items"] = json!(position + 1);
    if placement.networked && reciprocal_remote {
        definition["remote"] = json!([position]);
    }
    Component::start(
        Arc::new(store(vec![definition])),
        ENTITY,
        Variables::new(),
        vec![Root::new(INSTANCE, placement.graph)],
        0,
        world,
        MAX_INIT_WORK,
    )
    .unwrap()
}

fn assert_unsupported(body: &Component, site: Site) {
    let snapshot = body.snapshot().unwrap();
    assert!(
        matches!(
            snapshot.diagnostics.as_slice(),
            [Diagnostic {
                site: actual_site,
                issue: Issue::UnsupportedState(class),
                registration_rejected: false,
                ..
            }] if actual_site == &site && class == CLASS
        ),
        "{:?}",
        snapshot.diagnostics
    );
    assert!(active(snapshot, INSTANCE).is_empty());
}

#[test]
fn static_map_explosion_uses_ordinary_lifecycle_at_relocated_sites() {
    let input = contract();
    for placement in &input.placements {
        for case in &input.contexts {
            let mut world = StaticMapHost {
                site: placement.site(),
                has_dynamic_map_rigid_bodies: case.has_dynamic_map_rigid_bodies,
            };
            let mut body = start(placement, input.fields.clone(), true, &mut world);
            if !case.admitted {
                assert_unsupported(&body, world.site);
                continue;
            }

            let snapshot = body.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
            assert_eq!(active(snapshot, INSTANCE), [0]);
            assert_eq!(
                snapshot.instances[&INSTANCE].states[&0].kind,
                StateKind::Plain
            );
            assert!(
                snapshot
                    .pending_timers
                    .get(&INSTANCE)
                    .is_none_or(Vec::is_empty)
            );
            body.debug_end_state(INSTANCE, 0, &mut world).unwrap();
            assert!(active(body.snapshot().unwrap(), INSTANCE).is_empty());
        }
    }
}

#[test]
fn static_map_explosion_requires_supported_fields_and_reciprocal_visibility() {
    let input = contract();
    let placement = &input.placements[0];
    assert!(placement.networked);
    let mut world = StaticMapHost {
        site: placement.site(),
        has_dynamic_map_rigid_bodies: Some(false),
    };

    let mut malformed = input.fields.clone();
    malformed["m_66D29548"] = Json::Null;
    let body = start(placement, malformed, true, &mut world);
    assert_unsupported(&body, world.site);

    let body = start(placement, input.fields, false, &mut world);
    assert_unsupported(&body, world.site);
}

#[test]
fn static_map_explosion_preserves_the_networked_base_transition() {
    let input = contract();
    let placement = &input.placements[0];
    assert!(placement.networked);
    let mut fields = input.fields;
    fields["m_transitionPlug"] = json!([plug(&[(1, "m_inPlug")], &[])]);
    let mut world = StaticMapHost {
        site: placement.site(),
        has_dynamic_map_rigid_bodies: Some(false),
    };

    let body = start(placement, fields, true, &mut world);
    let snapshot = body.snapshot().unwrap();
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    assert!(active(snapshot, INSTANCE).is_empty());
    assert_eq!(
        snapshot.variables.get(&TRANSITION_MARKER),
        Some(&Value::Bool(true))
    );
}

#[test]
fn static_map_explosion_requires_matching_nested_state_and_link() {
    let input = contract();
    let placement = &input.placements[0];
    let check = |plug: Json, class: &str| {
        let mut parent = node(1, CLASS, Some(0), input.fields.clone());
        parent["fields"]["m_subgraphPlug"] = plug;
        let child = node(2, class, Some(1), input.fields.clone());
        let mut definition = graph(
            placement.graph,
            vec![parent, child],
            json!([1, 2]),
            json!([]),
        );
        definition["items"] = json!(3);
        let rules = store(vec![definition]);
        let graph = rules.graph(placement.graph).unwrap();
        super::super::shapes::explosion_subgraph(graph, graph.state(0).unwrap())
    };
    assert!(check(input.nested_plug.clone(), CLASS));
    assert!(!check(input.nested_plug.clone(), "STUStatescriptStateWait"));
    let mut mismatched = input.nested_plug;
    mismatched["m_FF3DAF1E"] = json!([0]);
    assert!(!check(mismatched, CLASS));
}
