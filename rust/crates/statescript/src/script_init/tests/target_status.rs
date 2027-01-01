use super::*;

const EFFECT: u64 = 0x04a0_0000_0000_0001;

#[derive(Default)]
struct StatusWorld {
    named: bool,
    updates: Vec<(Site, Vec<u32>, Variables)>,
    scalar: Vec<(Site, Vec<u32>, Option<f64>)>,
}

impl World for StatusWorld {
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
}
impl WorldCombat for StatusWorld {
    fn set_target_status(
        &mut self,
        site: Site,
        effect: u64,
        targets: &[u32],
        params: Variables,
    ) -> bool {
        if !self.named || effect != EFFECT {
            return false;
        }
        self.updates.push((site, targets.to_vec(), params));
        true
    }
    fn set_target_aura(
        &mut self,
        site: Site,
        targets: &[u32],
        effect: u64,
        param: Option<f64>,
        _: &Variables,
        _: u64,
    ) -> bool {
        assert_eq!(effect, EFFECT);
        self.scalar.push((site, targets.to_vec(), param));
        true
    }
    fn set_combat_mod(&mut self, _site: Site, _entry: Option<CombatModEntry>) -> bool {
        false
    }
    fn set_deflect_state(&mut self, _site: Site, _state: Option<DeflectState>) -> bool {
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

#[test]
fn target_status_uses_named_parameters_and_withdraws_on_state_exit() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-target-status-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let targets: [u32; 2] = serde_json::from_value(input["targets"].clone()).unwrap();
    let flags: [bool; 2] = serde_json::from_value(input["flags"].clone()).unwrap();
    let applications: [(u32, i32, bool); 3] =
        serde_json::from_value(expected["applications"].clone()).unwrap();
    let withdrawn: Vec<u32> = serde_json::from_value(expected["exit_targets"].clone()).unwrap();
    let application = node(
        0,
        "STU_431F3FCC",
        Some(0),
        json!({
            "m_A76A8CF6": {"$":"STU_0E766B33", "m_A76A8CF6": format!("0x{EFFECT:016X}")},
            "m_targets": var(10, true),
            "m_params": [
                {"m_B5051BCE":"0x0A4000000000000B", "m_value":var(11, true)},
                {"m_B5051BCE":"0x0A4000000000000C", "m_value":var(12, true)}
            ]
        }),
    );
    let graph = graph(57, vec![application], json!([0]), json!([]));
    let graphs = Arc::new(store(vec![graph]));
    let values = Variables::from([
        (10, Value::Entity(targets[0])),
        (
            11,
            Value::Integer(serde_json::from_value(input["amount"].clone()).unwrap()),
        ),
        (12, Value::Bool(flags[0])),
    ]);
    let start = |world: &mut StatusWorld| {
        Component::start(
            graphs.clone(),
            500,
            values.clone(),
            vec![Root::listener(1, 57, Some(0))],
            0,
            world,
            MAX_INIT_WORK,
        )
        .unwrap()
    };
    let site = Site {
        entity: 500,
        instance: 1,
        graph: 57,
        node: Some(0),
    };
    let mut world = StatusWorld {
        named: true,
        ..Default::default()
    };
    let mut vm = start(&mut world);
    let check = |world: &StatusWorld, index: usize| {
        let (target, amount, flag) = applications[index];
        let params =
            Variables::from([(11, Value::Integer(amount.into())), (12, Value::Bool(flag))]);
        assert_eq!(world.updates.last(), Some(&(site, vec![target], params)));
    };
    check(&world, 0);
    vm.set_entity_variable(10, Value::Entity(targets[1]), &mut world)
        .unwrap();
    vm.run_now(&mut world).unwrap();
    check(&world, 1);
    vm.set_entity_variable(12, Value::Bool(flags[1]), &mut world)
        .unwrap();
    vm.run_now(&mut world).unwrap();
    check(&world, 2);
    vm.debug_exit_instance(1, &mut world).unwrap();
    assert_eq!(
        world.updates.last(),
        Some(&(site, withdrawn.clone(), Variables::new()))
    );
    assert!(world.scalar.is_empty());
    assert!(vm.snapshot().unwrap().diagnostics.is_empty());

    let mut scalar = StatusWorld::default();
    let mut vm = start(&mut scalar);
    assert_eq!(
        scalar.scalar.last(),
        Some(&(
            site,
            vec![targets[0]],
            Some(expected["scalar"].as_f64().unwrap())
        ))
    );
    vm.debug_exit_instance(1, &mut scalar).unwrap();
    assert_eq!(scalar.scalar.last(), Some(&(site, withdrawn, None)));
    assert!(scalar.updates.is_empty());
}
