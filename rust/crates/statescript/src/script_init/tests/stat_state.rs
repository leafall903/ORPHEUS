use serde::Deserialize;

use super::*;

const MARKER: u32 = 741;
const ENTITY: u32 = 829;
const STATE_CLASS: &str = "STU_441B50E4";
const ACTION_CLASS: &str = "STU_CEBDAF17";

#[derive(Deserialize)]
struct Contract {
    schema_version: u8,
    evidence: String,
    input: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    graph: u32,
    server_only: bool,
    player_stats_available: Option<bool>,
    player_stats_service_available: Option<bool>,
    local_combat_available: Option<bool>,
    fields: serde_json::Map<String, Json>,
    expected_admission: bool,
}

struct StatWorld {
    graph: u32,
    node: u16,
    player_stats_available: Option<bool>,
    player_stats_service_available: Option<bool>,
    local_combat_available: Option<bool>,
}

impl World for StatWorld {
    fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn entity_variable(&mut self, _entity: u32, id: u32) -> Option<Value> {
        assert!(
            ![172, 273, 901].contains(&id),
            "an absent stats sink must leave the target dormant"
        );
        None
    }
    fn combat(&self) -> Option<&dyn WorldCombat> {
        Some(self)
    }
    fn combat_mut(&mut self) -> Option<&mut dyn WorldCombat> {
        Some(self)
    }
    fn entities(&self) -> Option<&dyn WorldEntities> {
        Some(self)
    }
    fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
        Some(self)
    }
    fn presentation(&self) -> Option<&dyn WorldPresentation> {
        Some(self)
    }
    fn presentation_mut(&mut self) -> Option<&mut dyn WorldPresentation> {
        Some(self)
    }
}
impl WorldCombat for StatWorld {
    fn local_combat_context_available(&self, _: Site) -> Option<bool> {
        self.local_combat_available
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
impl WorldEntities for StatWorld {
    fn native(&mut self, _site: Site, config: &Json) -> Option<Value> {
        assert_ne!(
            config.get("$").and_then(Json::as_str),
            Some("fixture.unavailable_stat_amount"),
            "an absent stats sink must leave the amount dormant"
        );
        None
    }
    fn related_entity(
        &mut self,
        _: Site,
        relation: script_expr::EntityRelation,
        _: u32,
    ) -> Option<u32> {
        assert_ne!(
            relation,
            script_expr::EntityRelation::Participant,
            "an absent stats sink must leave the participant query dormant"
        );
        None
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
impl WorldPresentation for StatWorld {
    fn player_stats_available(&self, site: Site) -> Option<bool> {
        assert_eq!(
            (site.entity, site.graph, site.node),
            (ENTITY, self.graph, Some(self.node))
        );
        self.player_stats_available
    }
    fn player_stats_service_available(&self, site: Site) -> Option<bool> {
        assert_eq!(
            (site.entity, site.graph, site.node),
            (ENTITY, self.graph, Some(self.node))
        );
        self.player_stats_service_available
    }
    fn record_player_stat(&mut self, _site: Site, _target: u32, _stat: u64, _amount: f64) -> bool {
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
fn stat_state_fallback_requires_known_player_stat_absence() {
    let contract: Contract = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-stat-state-facts-v1.json"
    )))
    .unwrap();
    assert_eq!(contract.schema_version, 1);
    assert_eq!(contract.evidence, "synthetic-rust");

    for case in &contract.input {
        let mut fields = json!({
            "m_targets": {"$": "STU_B5A0CAF0"},
            "m_onBeginPlug": plug(&[(2, "m_inPlug")], &[]),
            "m_onEndPlug": plug(&[(3, "m_inPlug")], &[]),
        });
        fields.as_object_mut().unwrap().extend(case.fields.clone());
        let mut state = node(1, STATE_CLASS, Some(0), fields);
        state["server_only"] = json!(case.server_only);
        let fixture = graph(
            case.graph,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug": plug(&[(1, "m_beginPlug")], &[])}),
                ),
                state,
                mark(2, true),
                mark(3, false),
            ],
            json!([1]),
            json!([0]),
        );
        let mut world = StatWorld {
            graph: case.graph,
            node: 1,
            player_stats_available: case.player_stats_available,
            player_stats_service_available: case.player_stats_service_available,
            local_combat_available: case.local_combat_available,
        };
        let mut component = Component::start(
            Arc::new(store(vec![fixture])),
            ENTITY,
            Variables::new(),
            vec![Root::new(1, case.graph)],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        if case.expected_admission {
            assert!(
                snapshot.diagnostics.is_empty(),
                "{}: {:?}",
                case.name,
                snapshot.diagnostics
            );
            let state = &snapshot.instances[&1].states[&0];
            assert!(state.active, "{}", case.name);
            assert_eq!(state.kind, StateKind::Plain, "{}", case.name);
            assert_eq!(
                snapshot.variables[&MARKER],
                Value::Bool(true),
                "{}",
                case.name
            );

            component.debug_end_state(1, 0, &mut world).unwrap();
            let ended = component.snapshot().unwrap();
            assert!(!ended.instances[&1].states[&0].active, "{}", case.name);
            assert_eq!(
                ended.variables[&MARKER],
                Value::Bool(false),
                "{}",
                case.name
            );
        } else {
            assert!(
                matches!(
                    snapshot.diagnostics.as_slice(),
                    [Diagnostic { issue: Issue::UnsupportedState(class), .. }]
                    if class == STATE_CLASS
                ),
                "{}: {:?}",
                case.name,
                snapshot.diagnostics
            );
            assert!(
                !snapshot.instances[&1].states.contains_key(&0),
                "{}",
                case.name
            );
            assert!(!snapshot.variables.contains_key(&MARKER), "{}", case.name);
        }
    }
}

#[derive(Deserialize)]
struct ActionContract {
    schema_version: u8,
    evidence: String,
    input: Vec<ActionCase>,
}

#[derive(Deserialize)]
struct ActionCase {
    name: String,
    graph: u32,
    server_only: Option<bool>,
    player_stats_available: Option<bool>,
    player_stats_service_available: Option<bool>,
    linked: bool,
    fields: serde_json::Map<String, Json>,
    expected_admission: bool,
    expected_transition: bool,
}

#[test]
fn track_stat_action_preserves_caller_and_transition_result_without_player_stats() {
    let contract: ActionContract = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-stat-action-facts-v1.json"
    )))
    .unwrap();
    assert_eq!(contract.schema_version, 1);
    assert_eq!(contract.evidence, "synthetic-rust");

    for case in &contract.input {
        let out_links = case.linked.then_some((3, "m_inPlug"));
        let mut fields = json!({
            "m_targets":{"$":"STU_B5A0CAF0", "m_EE729DCB":0},
            "m_inPlug":{"$":"STUStatescriptInputPlug", "links":[]},
            "m_outPlug":{"$":"STUStatescriptOutputPlug", "links":out_links.as_slice()}
        });
        fields.as_object_mut().unwrap().extend(case.fields.clone());
        let mut action = node(2, ACTION_CLASS, None, fields);
        action["server_only"] = json!(case.server_only.unwrap_or(true));
        action["fields"]["m_ADEB6E05"] = json!(1);
        let fixture = graph(
            case.graph,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug":plug(&[(1, "m_beginPlug")], &[])}),
                ),
                node(1, "STUStatescriptState", Some(0), json!({})),
                action,
                node(
                    3,
                    "STU_4E2BCAAB",
                    None,
                    json!({
                        "m_AA6E611E":{"$":"STUConfigVarFloat", "m_value":0.0},
                        "m_truePlug":plug(&[(4, "m_inPlug")], &[]),
                    }),
                ),
                mark(4, true),
            ],
            json!([1]),
            json!([0]),
        );
        let mut world = StatWorld {
            graph: case.graph,
            node: 2,
            player_stats_available: case.player_stats_available,
            player_stats_service_available: case.player_stats_service_available,
            local_combat_available: None,
        };
        let mut component = Component::start(
            Arc::new(store(vec![fixture])),
            ENTITY,
            Variables::new(),
            vec![Root::new(1, case.graph)],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        // Ordinary plug dispatch drops the caller when entering an action.
        // Pass a live caller directly to exercise the action's continuation.
        component
            .run(&mut world, |vm| {
                let action = vm.graph(1).node(2).unwrap();
                let caller = StateKey {
                    instance: 1,
                    raw: 0,
                };
                let taken = vm.run_node(1, action, Some(caller), 0)?;
                assert_eq!(taken, case.expected_transition, "{}", case.name);
                vm.run()
            })
            .unwrap();
        let snapshot = component.snapshot().unwrap();
        if case.expected_admission {
            assert!(
                snapshot.diagnostics.is_empty(),
                "{}: {:?}",
                case.name,
                snapshot.diagnostics
            );
        } else {
            assert!(
                matches!(
                    snapshot.diagnostics.as_slice(),
                    [Diagnostic { issue: Issue::UnsupportedAction(class), .. }] if class == ACTION_CLASS
                ),
                "{}: {:?}",
                case.name,
                snapshot.diagnostics
            );
        }
        assert_eq!(
            snapshot.variables.contains_key(&MARKER),
            case.expected_transition,
            "{}",
            case.name
        );
    }
}
