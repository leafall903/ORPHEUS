use super::*;
use crate::script_init::AbilityCooldown;

#[test]
#[ignore = "tier:t3a-runtime: requires a local 1.74 graph pack"]
fn authored_helix_uses_its_six_second_cooldown_before_the_next_volley() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let body = &graphs.bodies()[&0x0400_0000_0000_03cf];
    let mut world = RifleWorld(Arc::clone(&graphs));
    let mut component = Component::start(
        Arc::clone(&graphs),
        0xa000_0101,
        player_entity_variables(body, 200.0, 200.0),
        player_roots(body, &graphs).unwrap(),
        1000,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.advance_frame(1000, &mut world).unwrap();
    let mut shots = Vec::new();
    let cooldown = crate::script_expr::Variable {
        scope: Scope::Instance,
        id: 61,
    };
    for frame in 1001..=1411 {
        let buttons = if matches!(frame, 1030 | 1031 | 1040 | 1041 | 1410 | 1411) {
            2
        } else {
            0
        };
        component
            .advance_command(
                Command {
                    frame,
                    buttons,
                    ..Command::default()
                },
                &mut world,
            )
            .unwrap();
        shots.extend(component.take_shots().into_iter().flatten());
        let (flags, last_ms, remaining, due) = match frame {
            1029 => (0, 16000, 0.0, None),
            1030 => (5, 16480, 5.985000133514404, Some(22480)),
            1040 => (1, 16480, 5.824999809265137, Some(22480)),
            1404 => (1, 16480, 0.0009999275207519531, Some(22480)),
            1405 => (1, 16480, 0.0, None),
            1410 => (1, 22560, 5.985000133514404, Some(28560)),
            _ => continue,
        };
        let snapshot = component.snapshot().unwrap();
        let ability = &snapshot.instances[&11].states[&31];
        assert_eq!(ability.kind, StateKind::Ability { flags }, "frame {frame}");
        assert_eq!(
            ability.ability_cooldown,
            Some(AbilityCooldown {
                current: if frame == 1029 { 0.0 } else { 6.0 },
                rate: 1.0,
                last_ms,
            }),
            "frame {frame}"
        );
        assert_eq!(
            component.resolved_variable(11, cooldown),
            Some(Value::Float(remaining)),
            "frame {frame}"
        );
        assert_eq!(
            snapshot
                .pending_timers
                .get(&11)
                .into_iter()
                .flatten()
                .find(|timer| timer.raw_state == 31 && timer.parameter == 2)
                .map(|timer| timer.due_ms),
            due,
            "frame {frame}"
        );
    }
    assert_eq!(
        shots
            .iter()
            .map(|shot| (
                shot.instance,
                shot.raw_state,
                shot.time_ms,
                shot.activation,
                shot.ordinal
            ))
            .collect::<Vec<_>>(),
        [(11, 16, 16480, 1, 0), (11, 16, 22560, 2, 0)]
    );
    let shot = &shots[0];
    let node = component.shot_node(shot).unwrap();
    let rocket = crate::projectile_flight::ProjectileBallistics::from_authored(node, |config| {
        component.evaluate_shot_config(shot, config, &mut world)
    })
    .unwrap()
    .unwrap();
    assert_eq!(rocket.definition, Some(0x0400_0000_0000_072c));
    assert_eq!(
        (rocket.speed, rocket.lifetime, rocket.max_distance),
        (50.0, 5.0, Some(100.0))
    );
    let direct = rocket.direct.unwrap();
    assert_eq!(
        (direct.amount, direct.loadout),
        (40.0, Some(0x0b90_0000_0000_008e))
    );
    let blast = rocket.blast.unwrap();
    assert_eq!(
        (blast.hit.amount, blast.hit.loadout),
        (80.0, Some(0x0b90_0000_0000_008e))
    );
    assert_eq!(blast.rings, [(1.0, 1.0), (3.0, 0.5)]);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a local 1.74 graph pack"]
fn authored_soldier_rifle_holds_releases_and_reloads_on_the_reference_clock() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let body = &graphs.bodies()[&0x0400_0000_0000_03cf];
    let mut world = RifleWorld(Arc::clone(&graphs));
    let mut component = Component::start(
        Arc::clone(&graphs),
        0xa000_0101,
        player_entity_variables(body, 200.0, 200.0),
        player_roots(body, &graphs).unwrap(),
        999,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.advance_frame(999, &mut world).unwrap();
    let mut shots = Vec::new();
    let ammo = crate::script_expr::Variable {
        scope: Scope::Instance,
        id: 53,
    };
    let reload = crate::script_expr::Variable {
        scope: Scope::Instance,
        id: 51,
    };
    for frame in 1000..=1201 {
        let buttons = match frame {
            1030..=1073 | 1200 => 1,
            1095 => 0x400,
            _ => 0,
        };
        component
            .advance_command(
                Command {
                    frame,
                    buttons,
                    ..Command::default()
                },
                &mut world,
            )
            .unwrap();
        shots.extend(component.take_shots().into_iter().flatten());
        let expected = match frame {
            1029 => Some(30),
            1030 | 1036 => Some(29),
            1074 | 1095 | 1141 => Some(23),
            1142 | 1188 => Some(30),
            1201 => Some(29),
            _ => None,
        };
        if let Some(expected) = expected {
            assert_eq!(
                component.resolved_variable(11, ammo),
                Some(Value::Integer(expected)),
                "frame {frame}, rifle states {:?}, diagnostics {:?}",
                active(component.snapshot().unwrap(), 11),
                component
                    .snapshot()
                    .unwrap()
                    .diagnostics
                    .iter()
                    .filter(|d| d.site.graph == 0x0254)
                    .collect::<Vec<_>>()
            );
        }
        if frame == 1142 {
            assert_eq!(
                component.resolved_variable(11, reload),
                Some(Value::Bool(true))
            );
        }
        if frame == 1188 {
            assert_eq!(
                component.resolved_variable(11, reload),
                Some(Value::Bool(false))
            );
        }
    }
    assert_eq!(
        shots
            .iter()
            .map(|shot| (shot.time_ms, shot.activation, shot.ordinal))
            .collect::<Vec<_>>(),
        [
            (16480, 1, 0),
            (16591, 1, 1),
            (16702, 1, 2),
            (16813, 1, 3),
            (16924, 1, 4),
            (17036, 1, 5),
            (17147, 1, 6),
            (19200, 2, 0),
        ]
    );
    assert!(
        shots
            .iter()
            .all(|shot| shot.instance == 11 && shot.raw_state == 10)
    );
    let shot = &shots[0];
    let node = component.shot_node(shot).unwrap();
    let mut evaluate = |config: &Json| component.evaluate_shot_config(shot, config, &mut world);
    let hit = crate::game_hitscan::HitDefinition::from_authored(
        node.field("m_6396149F").unwrap(),
        &mut evaluate,
    )
    .unwrap()
    .unwrap();
    assert_eq!(hit.amount, 20.0);
    assert_eq!(hit.loadout, Some(0x0b90_0000_0000_008d));
    assert_eq!(hit.critical, 2.0);
    assert_eq!(
        hit.falloff,
        Some(crate::game_hitscan::DamageFalloff {
            start: 30.0,
            end: 50.0,
            floor: f64::from(0.3_f32),
        })
    );
    assert_eq!(
        evaluate(node.field("m_FEC435C6").unwrap()),
        Ok(Value::Integer(180))
    );
    assert_eq!(component.take_shots(), Some(Vec::new()));
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Junkenstein Boss intro graph"]
fn authored_boss_body_voice_waits_and_cancels_with_the_instance() {
    #[derive(Default)]
    struct Voice(Vec<(Site, IntroCue)>);
    impl World for Voice {
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn presentation(&self) -> Option<&dyn WorldPresentation> {
            Some(self)
        }
        fn presentation_mut(&mut self) -> Option<&mut dyn WorldPresentation> {
            Some(self)
        }
    }
    impl WorldPresentation for Voice {
        fn boss_intro_cue(&self, node: &crate::script_graph::Node) -> Option<IntroCue> {
            intro_cue(node)
        }
        fn play_boss_intro_voice(&mut self, site: Site, cue: IntroCue) -> Option<u64> {
            self.0.push((site, cue));
            Some(3591)
        }
        fn record_player_stat(
            &mut self,
            _site: Site,
            _target: u32,
            _stat: u64,
            _amount: f64,
        ) -> bool {
            false
        }
    }
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let mut world = Voice::default();
    let mut component = Component::start(
        graphs,
        0xc000_1000,
        Variables::new(),
        vec![
            Root::listener(1, 0x0ce0, Some(49)),
            Root::listener(2, 0x0ce0, Some(49)),
        ],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.advance_frame(11, &mut world).unwrap();
    assert!(world.0.is_empty());
    component.debug_exit_instance(2, &mut world).unwrap();
    component.advance_frame(12, &mut world).unwrap();
    let &[(site, cue)] = world.0.as_slice() else {
        panic!("expected one Boss voice submission")
    };
    assert_eq!(site.instance, 1);
    assert_eq!(site.node, Some(77));
    assert_eq!(cue.stimulus, 0x0ee0_0000_0000_06bd);
    assert!(!cue.narrator);
    let snapshot = component.snapshot().unwrap();
    assert!(snapshot.instances[&1].states[&49].active);
    let codecs =
        crate::script_codecs::CodecTable::load(runtime.join("data/statescript_codecs_174.json"))
            .unwrap();
    let encoder =
        crate::script_snapshot_wire::SnapshotEncoder::new(component.graph_store(), &codecs);
    for view in [
        crate::script_snapshot_wire::View::Owner,
        crate::script_snapshot_wire::View::Observer,
    ] {
        encoder
            .full(&encoder.project(snapshot, view).unwrap())
            .unwrap();
    }
    component.advance_frame(237, &mut world).unwrap();
    let snapshot = component.snapshot().unwrap();
    assert_eq!(world.0.len(), 1);
    assert!(!snapshot.instances[&1].states[&49].active);
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Junkenstein wave health graph"]
fn authored_boss_wave_health_scales_with_difficulty_and_retires() {
    struct Health {
        vitals: Vitals,
        difficulty: i64,
    }
    impl World for Health {
        fn entity_variable(&mut self, entity: u32, id: u32) -> Option<Value> {
            (entity == GAME_MODE_ENTITY).then_some({
                if id == 9948 {
                    Value::Integer(self.difficulty)
                } else {
                    Value::Null
                }
            })
        }
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn combat(&self) -> Option<&dyn WorldCombat> {
            Some(self)
        }
        fn combat_mut(&mut self) -> Option<&mut dyn WorldCombat> {
            Some(self)
        }
    }
    impl WorldCombat for Health {
        fn local_combat_context_available(&self, _: Site) -> Option<bool> {
            Some(false)
        }
        fn body_health(&self, _: Site, kind: Option<PoolKind>, maximum: bool) -> Option<f64> {
            Some(self.vitals.amount(kind, maximum))
        }
        fn add_wave_health(&mut self, _: Site, amount: f64) -> Option<Option<u32>> {
            self.vitals.add_wave_health(amount).map(Some)
        }
        fn remove_health_pool(&mut self, _: Site, pool: u32) -> Option<f64> {
            self.vitals.remove_pool(pool)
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
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let tables: [(u16, [f64; 4]); 6] = [
        (0, [750.0, 1000.0, 1350.0, 1750.0]),
        (1, [3200.0, 3600.0, 3800.0, 4000.0]),
        (2, [2000.0, 2500.0, 2800.0, 3000.0]),
        (8, [1400.0, 1500.0, 1900.0, 2300.0]),
        (13, [0.0, 100.0, 100.0, 100.0]),
        (47, [1400.0, 1600.0, 1900.0, 2200.0]),
    ];
    let maximum = graphs
        .graph(0x0cbc)
        .unwrap()
        .node(53)
        .unwrap()
        .field("m_condition.m_configVars[1]")
        .unwrap();
    for (raw, table) in tables {
        for (difficulty, bonus) in table.into_iter().enumerate() {
            let mut world = Health {
                vitals: Vitals::new(250.0, 0.0, 0.0),
                difficulty: difficulty as i64,
            };
            let mut root = Root::listener(1, 0x0cbc, None);
            root.variables
                .insert(9948, Value::Integer(difficulty as i64));
            let mut component = Component::start(
                Arc::clone(&graphs),
                0xc000_1000,
                Variables::from([(HUD_MAX_HEALTH, Value::Float(250.0))]),
                vec![root],
                0,
                &mut world,
                MAX_INIT_WORK,
            )
            .unwrap();
            component
                .debug_begin_isolated_wave_health_pool(1, raw, &mut world)
                .unwrap();
            let snapshot = component.snapshot().unwrap();
            assert!(
                snapshot.initialization_complete(),
                "{:?}",
                snapshot.diagnostics
            );
            assert_eq!(world.vitals.maximum(), 250.0 + bonus);
            assert_eq!(world.vitals.total(), 250.0 + bonus);
            assert_eq!(
                component.evaluate_state_config(1, raw, maximum, &mut world),
                Ok(Value::Float(250.0 + bonus))
            );
            assert_eq!(
                snapshot.variables[&HUD_MAX_HEALTH],
                Value::Float(250.0 + bonus)
            );
            component.debug_end_state(1, raw, &mut world).unwrap();
            assert_eq!(world.vitals.maximum(), 250.0);
            assert_eq!(world.vitals.total(), 250.0);
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein mode graphs"]
fn authored_victory_voice_releases_the_client_outcome_action() {
    #[derive(Default)]
    struct VictoryWorld {
        actors: Vec<Value>,
        actions: Vec<Site>,
    }

    impl World for VictoryWorld {
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn messaging(&self) -> Option<&dyn WorldMessaging> {
            Some(self)
        }
        fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
            Some(self)
        }
        fn presentation(&self) -> Option<&dyn WorldPresentation> {
            Some(self)
        }
        fn presentation_mut(&mut self) -> Option<&mut dyn WorldPresentation> {
            Some(self)
        }
    }
    impl WorldMessaging for VictoryWorld {
        fn queue_mode_action(&mut self, site: Site) -> bool {
            self.actions.push(site);
            true
        }
        fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
            false
        }
        fn route_game_message(
            &mut self,
            _site: Site,
            _message: u64,
            _parameters: &Variables,
        ) -> bool {
            false
        }
        fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
            false
        }
    }
    impl WorldPresentation for VictoryWorld {
        fn is_victory_voice(&self, node: &crate::script_graph::Node) -> bool {
            victory_cue(node)
        }
        fn play_victory_voice(&mut self, site: Site, actor: &Value) -> Option<u64> {
            assert_eq!(site.node, Some(221));
            self.actors.push(actor.clone());
            Some(13_138)
        }
        fn record_player_stat(
            &mut self,
            _site: Site,
            _target: u32,
            _stat: u64,
            _amount: f64,
        ) -> bool {
            false
        }
    }

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let raw = graphs
        .graph(0x0c8c)
        .unwrap()
        .node(221)
        .unwrap()
        .state
        .unwrap();
    let actor = Value::Entity(0xc000_1010);
    let mut root = Root::listener(2, 0x0c8c, Some(raw));
    root.variables.insert(8504, Value::Float(4.5));
    let mut world = VictoryWorld::default();
    let mut component = Component::start(
        graphs,
        GAME_MODE_ENTITY,
        Variables::from([(8602, actor.clone())]),
        vec![root],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert!(world.actions.is_empty());
    assert_eq!(world.actors, [actor]);
    for frame in 1..=300 {
        component.advance_frame(frame, &mut world).unwrap();
    }
    assert_eq!(world.actions.len(), 1);
    assert_eq!(world.actions[0].node, Some(265));
    let snapshot = component.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein mode graphs"]
fn authored_victory_view_child_finishes_the_mode_phase() {
    #[derive(Default)]
    struct EndWorld(Vec<DefenderMessage>);
    impl World for EndWorld {
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn messaging(&self) -> Option<&dyn WorldMessaging> {
            Some(self)
        }
        fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
            Some(self)
        }
        fn presentation(&self) -> Option<&dyn WorldPresentation> {
            Some(self)
        }
        fn presentation_mut(&mut self) -> Option<&mut dyn WorldPresentation> {
            Some(self)
        }
    }
    impl WorldMessaging for EndWorld {
        fn queue_mode_action(&mut self, _site: Site) -> bool {
            true
        }
        fn route_game_message(&mut self, site: Site, message: u64, params: &Variables) -> bool {
            let Some(request) = DefenderMessage::victory_view(site, message, params) else {
                return false;
            };
            self.0.push(request);
            true
        }
        fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
            false
        }
        fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
            false
        }
    }
    impl WorldPresentation for EndWorld {
        fn is_victory_voice(&self, node: &crate::script_graph::Node) -> bool {
            victory_cue(node)
        }
        fn play_victory_voice(&mut self, _site: Site, _actor: &Value) -> Option<u64> {
            Some(100)
        }
        fn record_player_stat(
            &mut self,
            _site: Site,
            _target: u32,
            _stat: u64,
            _amount: f64,
        ) -> bool {
            false
        }
    }
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let raw = graphs
        .graph(0x0c8c)
        .unwrap()
        .node(73)
        .unwrap()
        .state
        .unwrap();
    let mut root = Root::listener(2, 0x0c8c, Some(raw));
    root.variables.insert(8504, Value::Float(4.5));
    let mut world = EndWorld::default();
    let mut component = Component::start(
        graphs,
        GAME_MODE_ENTITY,
        Variables::from([(8602, Value::Entity(0xa000_0101))]),
        vec![root],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    for frame in 1..=80 {
        component.advance_frame(frame, &mut world).unwrap();
    }
    let snapshot = component.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    let mode = &snapshot.instances[&2];
    assert_eq!(mode.variables.get(&59), Some(&Value::Integer(5)));
    assert!(!mode.states[&raw].active);
    assert!(
        !snapshot
            .instances
            .values()
            .any(|instance| instance.graph == 0x0cec)
    );
    assert_eq!(
        world
            .0
            .iter()
            .map(|message| message.parameters[&0x390].clone())
            .collect::<Vec<_>>(),
        [Value::Bool(true), Value::Bool(false)]
    );
}

#[test]
fn shared_flashbang_base_state_contract() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/flashbang-base-state-v1.json"
    ))
    .unwrap();
    for (index, supported) in [(0x224e, true), (42, false)] {
        let mut data = graph(
            index,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug":plug(&[(25,"m_beginPlug")],&[])}),
                ),
                node(1, "STUStatescriptState", Some(1), json!({})),
                node(
                    2,
                    "STUStatescriptActionSetVar",
                    None,
                    json!({"m_out_Var":var(100,true),"m_value":true}),
                ),
                node(
                    3,
                    "STUStatescriptActionSetVar",
                    None,
                    json!({"m_out_Var":var(101,true),"m_value":true}),
                ),
                node(
                    25,
                    "STU_0DB9E66B",
                    Some(0),
                    json!({
                        "m_targets":{"$":"unsupported-if-evaluated"},
                        "m_loadout":{"$":"unsupported-if-evaluated"},
                        "m_43B917C6":{"$":"unsupported-if-evaluated"},
                        "m_onBeginPlug":plug(&[(2,"m_inPlug")],&[]),
                        "m_onEndPlug":plug(&[(3,"m_inPlug")],&[]),
                        "m_subgraphPlug":plug(&[(1,"m_beginPlug")],&[1]),
                    }),
                ),
                node(
                    26,
                    "STUStatescriptEntryGameMessage",
                    None,
                    json!({
                "m_gameMessage":{"m_gameMessage":"0x0240000000000002"},
                "m_outPlug":plug(&[(25,ABORT_PLUG)],&[])}),
                ),
                node(
                    27,
                    "STUStatescriptEntryGameMessage",
                    None,
                    json!({
                "m_gameMessage":{"m_gameMessage":"0x0240000000000003"},
                "m_outPlug":plug(&[(25,"m_beginPlug")],&[])}),
                ),
            ],
            json!([25, 1]),
            json!([0, 26, 27]),
        );
        data["items"] = json!(28);
        data["remote"] = json!([25]);
        data["nodes"][4]["remote"] = json!(0);
        let graphs = Arc::new(store(vec![data]));
        let codecs = crate::script_codecs::CodecTable::from_json(
            r#"{"classes":{"0DB9E66B":{"name":"STU_0DB9E66B","codec":"none","stec":false,"status":"VERIFIED","layout":[]}}}"#,
        )
        .unwrap();
        let mut component = Component::start(
            Arc::clone(&graphs),
            42,
            Variables::new(),
            vec![Root::new(1, index)],
            0,
            &mut crate::script_init::EmptyWorld,
            MAX_INIT_WORK,
        )
        .unwrap();
        if !supported {
            // STU_0DB9E66B dispatches by STU class & shape across any graph placement.
            assert!(component.snapshot().unwrap().initialization_complete());
            continue;
        }
        for step in fixture["steps"].as_array().unwrap() {
            if let Some(message) = step["message"].as_u64() {
                component
                    .queue_message(1, message, Variables::new())
                    .unwrap();
                component
                    .run_now(&mut crate::script_init::EmptyWorld)
                    .unwrap();
            }
            let snapshot = component.snapshot().unwrap();
            assert!(
                snapshot.initialization_complete(),
                "{:?}",
                snapshot.diagnostics
            );
            let states = &snapshot.instances[&1].states;
            assert_eq!(states[&0].kind, StateKind::Plain);
            for raw in [0, 1] {
                assert_eq!(states[&raw].active, step["active"].as_bool().unwrap());
            }
            assert_eq!(
                states[&0].activation,
                u16::try_from(step["activation"].as_u64().unwrap()).unwrap()
            );
            assert_eq!(snapshot.variables.get(&100), Some(&Value::Bool(true)));
            if step["ended"] == true {
                assert_eq!(snapshot.variables.get(&101), Some(&Value::Bool(true)));
            }
            let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(&graphs, &codecs);
            let projection = encoder
                .project(snapshot, crate::script_snapshot_wire::View::Observer)
                .unwrap();
            encoder.full(&projection).unwrap();
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Junkenstein Boss intro graphs"]
fn authored_boss_pause_keeps_the_receiver_until_the_last_sender_retires() {
    #[derive(Default)]
    struct Aim(Vec<(Site, bool)>);
    impl World for Aim {
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn movement(&self) -> Option<&dyn WorldMovement> {
            Some(self)
        }
        fn movement_mut(&mut self) -> Option<&mut dyn WorldMovement> {
            Some(self)
        }
    }
    impl WorldMovement for Aim {
        fn set_cinematic_aim_lock(&mut self, site: Site, active: bool) -> bool {
            self.0.push((site, active));
            true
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
            _value: orpheus_statescript::script_wire::Value,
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
        fn set_captured_aim_lock(&mut self, _site: Site, _degrees: Option<[f64; 2]>) -> bool {
            false
        }
        fn set_pitch_lock(&mut self, _site: Site, _degrees: Option<f64>) -> bool {
            false
        }
    }
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let mut world = Aim::default();
    let mut component = Component::start(
        graphs,
        0xc000_1000,
        Variables::new(),
        vec![
            Root::listener(1, 0x0ce0, Some(8)),
            Root::listener(2, 0x0cbc, Some(56)),
        ],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.refresh_boss_pause(&mut world, false).unwrap();
    let snapshot = component.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    assert!(snapshot.boss_pause_active());
    assert!(snapshot.instances[&2].states[&57].active);
    assert_eq!(world.0.len(), 1);
    assert_eq!(world.0[0].0.node, Some(45));
    assert!(world.0[0].1);
    let codecs =
        crate::script_codecs::CodecTable::load(runtime.join("data/statescript_codecs_174.json"))
            .unwrap();
    let encoder =
        crate::script_snapshot_wire::SnapshotEncoder::new(component.graph_store(), &codecs);
    encoder
        .full(
            &encoder
                .project(snapshot, crate::script_snapshot_wire::View::Observer)
                .unwrap(),
        )
        .unwrap();

    component.debug_exit_instance(1, &mut world).unwrap();
    component.refresh_boss_pause(&mut world, true).unwrap();
    let snapshot = component.snapshot().unwrap();
    assert!(!snapshot.boss_pause_active());
    assert!(snapshot.instances[&2].states[&57].active);
    assert_eq!(snapshot.instances[&2].states[&57].activation, 1);
    component.refresh_boss_pause(&mut world, false).unwrap();
    assert!(!component.snapshot().unwrap().instances[&2].states[&57].active);
    assert_eq!(world.0, [(world.0[0].0, true), (world.0[0].0, false)]);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Junkenstein boss intro graphs"]
fn authored_boss_control_links_active_instances_and_releases_the_model() {
    struct Model(Vec<bool>);
    impl World for Model {
        fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
            None
        }
        fn spawns_ai(&self) -> Option<&dyn WorldSpawnsAi> {
            Some(self)
        }
        fn spawns_ai_mut(&mut self) -> Option<&mut dyn WorldSpawnsAi> {
            Some(self)
        }
    }
    impl WorldSpawnsAi for Model {
        fn supports_static_model_protection(&self, site: Site) -> bool {
            site.entity == 0xc000_1000
        }
        fn set_encounter_model_enabled(&mut self, _: Site, enabled: bool) -> bool {
            self.0.push(enabled);
            true
        }
        fn spawn_pet(&mut self, _site: Site, _spawn: PetSpawn) -> Option<u32> {
            None
        }
        fn despawn_pet(&mut self, _site: Site, _entity: u32) -> bool {
            false
        }
        fn request_possess_entity(&mut self, _site: Site, _target: u32) -> bool {
            false
        }
        fn duplicate_target_entity(&mut self, _site: Site, _target: u32) -> bool {
            false
        }
        fn create_entity(
            &mut self,
            _site: Site,
            _request: &EntityCreation,
        ) -> Result<Option<u32>, String> {
            Err("unsupported".into())
        }
        fn spawn_placement_probe(
            &mut self,
            _site: Site,
            _point: [f64; 3],
            _facing: [f64; 3],
        ) -> Option<PlacementProbeSpawn> {
            None
        }
    }
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let mut world = Model(Vec::new());
    let mut component = Component::start(
        Arc::clone(&graphs),
        0xc000_1000,
        Variables::new(),
        vec![
            Root::listener(1, 0x0ce0, Some(10)),
            Root::listener(2, 0x0d03, Some(1)),
        ],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let snapshot = component.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    assert_eq!(world.0, [false, false]);
    for (source, successor) in [(10, 1), (20, 4), (21, 3), (27, 0)] {
        assert_eq!(
            snapshot.instances[&1].states[&source].kind,
            StateKind::Registered {
                next: Some((2, successor))
            }
        );
        assert!(snapshot.instances[&2].states[&successor].active);
    }
    assert!(snapshot.instances[&1].states[&31].active);
    assert!(snapshot.instances[&2].states[&12].active);
    let codecs =
        crate::script_codecs::CodecTable::load(runtime.join("data/statescript_codecs_174.json"))
            .unwrap();
    let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(&graphs, &codecs);
    for view in [
        crate::script_snapshot_wire::View::Owner,
        crate::script_snapshot_wire::View::Observer,
    ] {
        let projected = encoder.project(snapshot, view).unwrap();
        encoder.full(&projected).unwrap();
    }
    component.debug_exit_instance(2, &mut world).unwrap();
    assert_eq!(world.0, [false, false]);
    for source in [10, 20, 21, 27] {
        assert_eq!(
            component.snapshot().unwrap().instances[&1].states[&source].kind,
            StateKind::Registered { next: None }
        );
    }
    component.debug_end_state(1, 10, &mut world).unwrap();
    assert_eq!(world.0, [false, false, true]);
    assert!(active(component.snapshot().unwrap(), 1).is_empty());
}
