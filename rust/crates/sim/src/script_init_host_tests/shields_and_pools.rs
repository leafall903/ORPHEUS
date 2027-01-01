use super::*;

#[test]
fn shared_charge_contract() {
    fn guid(value: &Json) -> u64 {
        u64::from_str_radix(value.as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
    }
    fn decode(value: &Json) -> Value {
        if let Some(asset) = value.get("asset") {
            Value::Asset(guid(asset))
        } else if let Some(entity) = value.get("entity").and_then(Json::as_u64) {
            Value::Entity(entity.try_into().unwrap())
        } else if let Some(flag) = value.as_bool() {
            Value::Bool(flag)
        } else if let Some(number) = value.as_f64() {
            Value::Float(number)
        } else {
            assert!(value.is_null());
            Value::Null
        }
    }
    struct Host<'a> {
        owner: u32,
        target: u32,
        case: &'a Json,
    }
    impl World for Host<'_> {
        fn position(&mut self, _: u32) -> Option<[f64; 3]> {
            None
        }
        fn entity_variable(&mut self, entity: u32, id: u32) -> Option<Value> {
            (entity == self.target).then(|| {
                if id == 602 {
                    Value::Bool(self.case["no_charge"].as_bool().unwrap_or(false))
                } else {
                    Value::Null
                }
            })
        }
        fn entities(&self) -> Option<&dyn WorldEntities> {
            Some(self)
        }
        fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
            Some(self)
        }
    }
    impl WorldEntities for Host<'_> {
        fn entities_hostile(
            &self,
            _: Site,
            source: u32,
            target: u32,
            option: bool,
        ) -> Option<bool> {
            if source != self.owner
                || target != self.target
                || option
                || self.case["context"] == false
            {
                return None;
            }
            crate::pve_encounter::host::ordinary_hostility(
                self.case["source_flags"].as_u64().unwrap_or(0x800001),
                self.case["target_flags"].as_u64().unwrap_or(0x1000001),
            )
        }
        fn has_target_tag(&self, _: Site, entity: u32, tag: u64) -> Option<bool> {
            (entity == self.target).then(|| {
                self.case["target_tags"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|row| guid(row) == tag))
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
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/statescript-charge-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["case_id"], "statescript.charge.v1");
    assert_eq!(fixture["target_build"], 104319);
    let cases = fixture["input"]["cases"].as_array().unwrap();
    let results = fixture["expected"]["results"].as_array().unwrap();
    assert_eq!(cases.len(), results.len());
    for (case, expected) in cases.iter().zip(results) {
        assert_eq!(case["name"], expected["name"]);
        if case["kind"] == "corpse" {
            let actual = crate::pve_encounter::host::common_corpse_due(
                guid(&case["hero"]),
                case["death_frame"]
                    .as_u64()
                    .map(|value| u32::try_from(value).unwrap()),
                u32::try_from(case["frame"].as_u64().unwrap()).unwrap(),
            );
            assert_eq!(
                json!({"retire":actual}),
                expected["output"],
                "{}",
                case["name"]
            );
            continue;
        }
        let owner = fixture["input"]["owner"].as_u64().unwrap() as u32;
        let target = fixture["input"]["target"].as_u64().unwrap() as u32;
        let mut world = Host {
            owner,
            target,
            case,
        };
        let graphs = Arc::new(store(vec![fixture["input"]["graph"].clone()]));
        let mut variables = Variables::from([
            (338, Value::Float(200.0)),
            (342, Value::Float(0.0)),
            (2426, Value::Bool(false)),
            (842, Value::Bool(false)),
        ]);
        if let Some(initial) = case["initial"].as_object() {
            for (key, value) in initial {
                variables.insert(key.parse().unwrap(), decode(value));
            }
        }
        let mut root = Root::new(1, 0x0b8b);
        root.variables.insert(393, Value::Entity(target));
        root.variables.insert(1, decode(&case["variable"]));
        let mut component = Component::start(
            graphs,
            owner,
            variables,
            vec![root],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let actual = match case["kind"].as_str().unwrap() {
            "query" => match component.evaluate_state_config(1, 0, &case["query"], &mut world) {
                Ok(Value::Bool(value)) => json!({"hostile":value}),
                Err(EvalError::UnsupportedConfig(class)) => json!({"error":class}),
                result => panic!("{}: {result:?}", case["name"]),
            },
            "tags" => {
                use crate::{
                    game_hitscan::{DamageTags, HitDefinition, HitscanShot, TargetPose},
                    projectile_flight::{Blast, ProjectileBallistics, ProjectileFlight},
                };
                let hit = HitDefinition::from_authored(&case["hit"], |cfg| {
                    component.evaluate_state_config(1, 0, cfg, &mut world)
                })
                .unwrap()
                .unwrap();
                if case["name"] == "damage-tags-budget-sixteen" {
                    let mut oversized = case["hit"].clone();
                    let rows = oversized["m_modifyHealth"]["m_148F3152"]
                        .as_array_mut()
                        .unwrap();
                    rows.push(rows[0].clone());
                    assert!(
                        HitDefinition::from_authored(&oversized, |cfg| component
                            .evaluate_state_config(1, 0, cfg, &mut world))
                        .unwrap()
                        .is_none(),
                        "over-budget tags must reject the payload, never truncate it"
                    );
                }
                let expected_tags = expected["output"]["tags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(guid)
                    .collect::<Vec<_>>();
                assert_eq!(hit.tags.as_slice(), expected_tags, "{}", case["name"]);
                let pose = TargetPose {
                    feet: [0.0, 0.0, 3.0],
                    height: 2.0,
                    radius: 0.5,
                    eye: 1.55,
                };
                let shot =
                    HitscanShot::with_direction([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 100.0, hit);
                let impact = shot
                    .resolve([(target, pose)], |_, _, _| Ok(None))
                    .unwrap()
                    .unwrap();
                assert_eq!(impact.tags, hit.tags, "hitscan must retain tags");
                let mut flight = ProjectileFlight::new(
                    ProjectileBallistics {
                        speed: 50.0,
                        lifetime: 2.0,
                        max_distance: None,
                        sticks_on_impact: false,
                        terrain_rebound: None,
                        terrain_radius: 0.0,
                        radius: 0.0,
                        definition: None,
                        direct: Some(hit),
                        blast: Some(Blast {
                            hit: HitDefinition {
                                tags: DamageTags::EMPTY,
                                ..hit
                            },
                            rings: vec![(1.0, 1.0)],
                            self_damage_scale: 0.0,
                            self_knockback_scale: 0.0,
                            knockback: None,
                            detonate_on_expiry: false,
                        }),
                    },
                    [0.0, 1.0, 0.0],
                    [0.0, 0.0, 1.0],
                    None,
                )
                .unwrap();
                assert!(
                    flight
                        .advance(0, &[(target, pose)], |_, _, _| Ok(None))
                        .unwrap()
                        .is_none()
                );
                let end = flight
                    .advance(100, &[(target, pose)], |_, _, _| Ok(None))
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    end.impacts[0].tags, hit.tags,
                    "direct projectile must retain its payload tags"
                );
                assert!(end.impacts.len() > 1);
                assert!(
                    end.impacts[1..]
                        .iter()
                        .all(|impact| impact.tags == DamageTags::EMPTY),
                    "blast must retain its own tags"
                );
                json!({"tags":hit.tags.as_slice().iter().map(|guid|format!("0x{guid:016X}")).collect::<Vec<_>>()})
            }
            "flow" => {
                let mut observed = Vec::new();
                let mut last_frame = 0;
                for step in case["steps"].as_array().unwrap() {
                    match step["op"].as_str().unwrap() {
                        "set" => {
                            for (key, value) in step["values"].as_object().unwrap() {
                                component
                                    .set_entity_variable(
                                        key.parse().unwrap(),
                                        decode(value),
                                        &mut world,
                                    )
                                    .unwrap();
                            }
                            component.run_now(&mut world).unwrap();
                        }
                        "advance" => {
                            let frame = step["frame"].as_u64().unwrap() as u32;
                            for selected in last_frame + 1..=frame {
                                component.advance_frame(selected, &mut world).unwrap();
                            }
                            assert!(frame > last_frame);
                            last_frame = frame;
                        }
                        "damage" => {
                            component
                                .queue_message(
                                    1,
                                    0x0240_0000_0000_0012,
                                    Variables::from([
                                        (0x13, Value::Float(step["amount"].as_f64().unwrap())),
                                        (0x15, Value::Entity(target)),
                                    ]),
                                )
                                .unwrap();
                            component.run_now(&mut world).unwrap();
                        }
                        "poll" => component.run_now(&mut world).unwrap(),
                        "observe" => (),
                        op => panic!("unknown operation {op}"),
                    }
                    let snapshot = component.snapshot().unwrap();
                    assert!(
                        snapshot.initialization_complete(),
                        "{}: {:?}",
                        case["name"],
                        snapshot.diagnostics
                    );
                    observed.push(json!({"charge_bits":format!("{:016x}",script_expr::to_float(&snapshot.variables[&342]).to_bits()),"waiting":snapshot.instances[&1].states.get(&4).is_some_and(|state|state.active)}));
                }
                json!({"steps":observed})
            }
            kind => panic!("unknown case kind {kind}"),
        };
        assert_eq!(actual, expected["output"], "{}", case["name"]);
    }
}

#[test]
fn shared_victory_view_route_contract() {
    #[derive(Default)]
    struct RouteWorld(Vec<DefenderMessage>);
    impl World for RouteWorld {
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
    }
    impl WorldMessaging for RouteWorld {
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
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/statescript-victory-view-route-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["case_id"], "statescript.victory-view-route.v1");
    assert_eq!(contract["target_build"], 104319);
    for case in contract["input"]["cases"].as_array().unwrap() {
        let position = u16::try_from(case["position"].as_u64().unwrap()).unwrap();
        let mut action = node(
            position,
            case["class"].as_str().unwrap(),
            None,
            case["fields"].clone(),
        );
        action["fields"]["m_ADEB6E05"] = json!(true);
        action["fields"]["m_outPlug"] = json!({"$":"Plug", "links":[[5,"m_inPlug"]]});
        let mut model = graph(
            0x0cec,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug":{"$":"Plug","links":[[position,"m_inPlug"]]}}),
                ),
                action,
                node(
                    5,
                    "STUStatescriptActionSetVar",
                    None,
                    json!({
                        "m_out_Var":{"$":"STUConfigVarDynamic","m_60DB8F99":1,"m_identifier":9},
                        "m_value":{"$":"STUConfigVarBool","m_value":true}
                    }),
                ),
            ],
            json!([]),
            json!([0]),
        );
        model["items"] = json!(position.max(5) + 1);
        let graphs = Arc::new(store(vec![model]));
        let mut root = Root::new(1, 0x0cec);
        root.variables.insert(
            8602,
            Value::Entity(u32::try_from(contract["input"]["subject"].as_u64().unwrap()).unwrap()),
        );
        let mut world = RouteWorld::default();
        let component = Component::start(
            graphs,
            GAME_MODE_ENTITY,
            Variables::new(),
            vec![root],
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
        assert_eq!(
            snapshot.variables.get(&9),
            Some(&Value::Bool(
                case["expected"]["forwarded"].as_bool().unwrap()
            ))
        );
        if case["expected"]["parameters"].is_null() {
            assert!(world.0.is_empty());
            continue;
        }
        assert_eq!(world.0.len(), 1);
        let request = &world.0[0];
        assert_eq!(request.source, GAME_MODE_ENTITY);
        assert_eq!(
            request.message,
            crate::pve_encounter::messages::VICTORY_VIEW
        );
        let params: serde_json::Map<String, Json> = request
            .parameters
            .iter()
            .map(|(&key, value)| {
                (
                    key.to_string(),
                    match value {
                        Value::Bool(value) => json!(value),
                        Value::Entity(value) => json!({"entity":value}),
                        other => panic!("unexpected parameter {other:?}"),
                    },
                )
            })
            .collect();
        assert_eq!(Json::Object(params), case["expected"]["parameters"]);
    }
}

struct PoolWorld(Vitals);
impl World for PoolWorld {
    fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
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
}
impl WorldCombat for PoolWorld {
    fn body_health(&self, _: Site, kind: Option<PoolKind>, maximum: bool) -> Option<f64> {
        Some(self.0.amount(kind, maximum))
    }
    fn add_health_pool(
        &mut self,
        _: Site,
        kind: PoolKind,
        maximum: f64,
        current: f64,
    ) -> Option<u32> {
        self.0.add_pool(kind, maximum, current)
    }
    fn add_temporary_shield(
        &mut self,
        _: Site,
        identifier: u64,
        amount: f64,
        stacked: bool,
    ) -> Option<u32> {
        self.0.add_temporary_shield(identifier, amount, stacked)
    }
    fn health_pool_current(&self, _: Site, pool: u32) -> Option<f64> {
        self.0.pool_current(pool)
    }
    fn remove_health_pool(&mut self, _: Site, pool: u32) -> Option<f64> {
        self.0.remove_pool(pool)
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

#[test]
fn nonstacked_shield_is_removed_only_after_its_last_state_exits() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/script-shared-named-shield-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["evidence"], "synthetic-rust");
    let input = &contract["input"];
    let pool = input["pool_identifier"].as_str().unwrap();
    let identifier = orpheus_core::parse_guid(pool).unwrap();
    let amount = input["amount"].as_f64().unwrap();
    let base_health = input["base_health"].as_f64().unwrap();
    let drain = input["drain"].as_f64().unwrap();
    let instances: [u16; 2] = serde_json::from_value(input["instances"].clone()).unwrap();
    let owner = json!({"$":"STU_B5A0CAF0"});
    let graph_index = 0x7111;
    let graphs = Arc::new(store(vec![graph(
        graph_index,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":plug(&[(1, "m_beginPlug")], &[])}),
            ),
            node(
                1,
                "STUStatescriptStateHealthPool",
                Some(0),
                json!({
                    "m_FA3ECC43":owner,
                    "m_69A20070":{"$":"STU_FEDD683C", "m_entity":owner},
                    "m_7E8B666C":2,
                    "m_7BE02F89":{"$":"STUConfigVarIdentifier", "m_identifier":pool, "m_resourceKey":null},
                    "m_64839023":{"$":"STUConfigVarBool","m_value":0},
                    "m_0E8A5C8E":{"$":"STUConfigVarBool","m_value":1},
                    "m_amount":amount
                }),
            ),
        ],
        json!([1]),
        json!([0]),
    )]));
    let remaining = amount - drain;
    let start = || {
        let mut world = PoolWorld(Vitals::new(base_health, 0.0, 0.0));
        let component = Component::start(
            Arc::clone(&graphs),
            777,
            Variables::new(),
            instances.map(|id| Root::new(id, graph_index)).to_vec(),
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        assert_eq!(world.0.total(), base_health + amount);
        assert_eq!(world.0.maximum(), base_health + amount);
        let snapshot = component.snapshot().unwrap();
        assert!(snapshot.diagnostics.is_empty());
        let handles = instances.map(|id| {
            let state = &snapshot.instances[&id].states[&0];
            assert!(state.active);
            let StateKind::HealthPool { pool: Some(handle) } = state.kind else {
                panic!("expected registered health pool");
            };
            handle
        });
        assert_ne!(handles[0], handles[1]);
        assert_eq!(world.0.drain_temporary_shield(identifier, drain), remaining);
        assert_eq!(
            handles.map(|id| world.0.pool_current(id)),
            [Some(remaining); 2]
        );
        (component, world, handles)
    };

    for [first, last] in [[0, 1], [1, 0]] {
        let (mut component, mut world, handles) = start();
        component
            .debug_end_state(instances[first], 0, &mut world)
            .unwrap();
        assert_eq!(world.0.temporary_shield_current(identifier), remaining);
        assert_eq!(world.0.maximum(), base_health + amount);
        assert_eq!(world.0.pool_current(handles[first]), None);
        assert_eq!(world.0.pool_current(handles[last]), Some(remaining));

        component
            .debug_end_state(instances[last], 0, &mut world)
            .unwrap();
        assert_eq!(world.0.temporary_shield_current(identifier), 0.0);
        assert_eq!(world.0.total(), base_health);
        assert_eq!(world.0.maximum(), base_health);
        assert_eq!(handles.map(|id| world.0.pool_current(id)), [None; 2]);
    }

    let (mut component, mut world, handles) = start();
    component.teardown(&mut world).unwrap();
    assert_eq!(world.0.temporary_shield_current(identifier), 0.0);
    assert_eq!(world.0.total(), base_health);
    assert_eq!(world.0.maximum(), base_health);
    assert_eq!(handles.map(|id| world.0.pool_current(id)), [None; 2]);
}

#[test]
fn ordinary_health_pool_dispatches_by_shape_at_any_placement() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/script-base-health-pool-placement-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["evidence"], "synthetic-rust");
    const REMAINING: u32 = 711;
    const BEFORE_EXIT: u32 = 712;
    const ABORT_MESSAGE: u64 = 0xF020_0000_0000_0011;

    for case in contract["input"]["cases"].as_array().unwrap() {
        let graph_index = u32::try_from(case["graph"].as_u64().unwrap()).unwrap();
        let position = u16::try_from(case["state_node"].as_u64().unwrap()).unwrap();
        let exit = if position == 1 { 2 } else { 1 };
        let initial = case["current"].as_f64().unwrap();
        let capacity = case["capacity"].as_f64().unwrap();
        let flag = |value| json!({"$":"STUConfigVarBool","m_value":value});
        let owner = json!({"$":"STU_B5A0CAF0"});
        let fixture = graph(
            graph_index,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug": plug(&[(position,"m_beginPlug")], &[])}),
                ),
                node(
                    position,
                    "STUStatescriptStateHealthPool",
                    Some(0),
                    json!({
                        "m_FA3ECC43": owner, "m_7E8B666C": 0,
                        "m_amount": capacity, "m_BCFDD2E9": initial,
                        "m_69A20070": {"$":"STU_FEDD683C", "m_entity":owner},
                        "m_4895B8B6": flag(case["base_flag"].as_bool().unwrap()),
                        "m_64839023": flag(false), "m_0E8A5C8E": flag(false),
                        "m_CEAB19E8": var(REMAINING, true),
                        "m_onEndPlug": plug(&[(exit,"m_inPlug")], &[])
                    }),
                ),
                node(
                    exit,
                    "STUStatescriptActionSetVar",
                    None,
                    json!({"m_out_Var": var(BEFORE_EXIT,true), "m_value":var(REMAINING,true)}),
                ),
                node(
                    3,
                    "STUStatescriptEntryGameMessage",
                    None,
                    json!({
                        "m_gameMessage": {"m_gameMessage":format!("0x{ABORT_MESSAGE:016X}")},
                        "m_outPlug": plug(&[(position,ABORT_PLUG)], &[]),
                    }),
                ),
            ],
            json!([position]),
            json!([0, 3]),
        );
        let mut world = PoolWorld(Vitals::empty());
        let mut component = Component::start(
            Arc::new(store(vec![fixture])),
            839,
            Variables::new(),
            vec![Root::new(1, graph_index)],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        let label = case["name"].as_str().unwrap();
        if case["admitted"] == true {
            assert!(
                snapshot.diagnostics.is_empty(),
                "{label}: {:?}",
                snapshot.diagnostics
            );
            assert!(snapshot.instances[&1].states[&0].active, "{label}");
            assert_eq!(
                (world.0.total(), world.0.maximum()),
                (initial, capacity),
                "{label}"
            );
            assert_eq!(
                snapshot.variables[&REMAINING],
                Value::Float(initial),
                "{label}"
            );
            assert!(!snapshot.variables.contains_key(&BEFORE_EXIT), "{label}");

            assert_eq!(
                component
                    .queue_message(1, ABORT_MESSAGE, Variables::new())
                    .unwrap(),
                1
            );
            component.run_now(&mut world).unwrap();
            let ended = component.snapshot().unwrap();
            assert!(!ended.instances[&1].states[&0].active, "{label}");
            assert_eq!(
                ended.variables[&BEFORE_EXIT],
                Value::Float(initial),
                "{label}"
            );
            assert_eq!((world.0.total(), world.0.maximum()), (0.0, 0.0), "{label}");
        } else {
            assert!(
                matches!(
                    snapshot.diagnostics.as_slice(),
                    [crate::script_init::Diagnostic {
                        issue: crate::script_init::Issue::UnsupportedState(class),
                        ..
                    }] if class == "STUStatescriptStateHealthPool"
                ),
                "{label}: {:?}",
                snapshot.diagnostics
            );
            assert!(!snapshot.variables.contains_key(&REMAINING), "{label}");
            assert_eq!(world.0.maximum(), 0.0, "{label}");
        }
    }
}

#[test]
fn base_health_pool_keeps_remaining_amount_before_on_end_and_restarts_fresh() {
    let entry = |position, class, message, input| {
        node(
            position,
            class,
            None,
            json!({
                "m_gameMessage": {"m_gameMessage":message},
                "m_outPlug": plug(&[(1, input)], &[])
            }),
        )
    };
    let flag = |value| json!({"$":"STUConfigVarBool","m_value":value});
    let owner = json!({"$":"STU_B5A0CAF0"});
    let fixture = graph(
        42,
        vec![
            entry(0, "STUStatescriptEntry", "", "m_beginPlug"),
            node(
                1,
                "STUStatescriptStateHealthPool",
                Some(0),
                json!({
                    "m_FA3ECC43":owner, "m_7E8B666C":0,
                    "m_amount":var(100,true), "m_BCFDD2E9":var(101,true),
                    "m_69A20070":{"$":"STU_FEDD683C","m_entity":owner},
                    "m_4895B8B6":flag(true), "m_64839023":flag(false), "m_0E8A5C8E":flag(false),
                    "m_CEAB19E8":var(102,true),
                    "m_onEndPlug":plug(&[(4,"m_inPlug")], &[])
                }),
            ),
            entry(
                2,
                "STUStatescriptEntryGameMessage",
                "0x0240000000000002",
                ABORT_PLUG,
            ),
            entry(
                3,
                "STUStatescriptEntryGameMessage",
                "0x0240000000000003",
                "m_beginPlug",
            ),
            node(
                4,
                "STUStatescriptActionSetVar",
                None,
                json!({
                    "m_out_Var":var(101,true), "m_value":var(102,true)
                }),
            ),
        ],
        json!([1]),
        json!([0, 2, 3]),
    );
    let mut world = PoolWorld(Vitals::empty());
    let mut without_output = fixture.clone();
    without_output["nodes"][1]["fields"]["m_CEAB19E8"] = Json::Null;
    let mut component = Component::start(
        Arc::new(store(vec![fixture])),
        42,
        Variables::from([(100, Value::Float(200.0)), (101, Value::Float(175.0))]),
        vec![Root::new(1, 42)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert!(component.snapshot().unwrap().initialization_complete());
    assert_eq!((world.0.total(), world.0.maximum()), (175.0, 200.0));
    world.0.damage(
        25.0,
        Death {
            time: 0.0,
            frame: 0,
            killer: 43,
        },
    );
    component
        .queue_message(1, 0x0240_0000_0000_0002, Variables::new())
        .unwrap();
    component.run_now(&mut world).unwrap();
    let snapshot = component.snapshot().unwrap();
    assert_eq!(snapshot.variables[&101], Value::Float(150.0));
    assert_eq!(snapshot.variables[&OWNER_HEALTH], Value::Float(0.0));
    assert!(!snapshot.instances[&1].states[&0].active);
    assert_eq!(world.0.total(), 0.0);
    component
        .queue_message(1, 0x0240_0000_0000_0003, Variables::new())
        .unwrap();
    component.run_now(&mut world).unwrap();
    let snapshot = component.snapshot().unwrap();
    assert_eq!(
        snapshot.instances[&1].states[&0].kind,
        StateKind::HealthPool { pool: Some(2) }
    );
    assert_eq!(snapshot.variables[&OWNER_HEALTH], Value::Float(150.0));
    assert_eq!(world.0.pool_current(1), None);
    assert_eq!(world.0.pool_current(2), Some(150.0));
    component
        .set_entity_variable(100, Value::Float(225.0), &mut world)
        .unwrap();
    component.run_now(&mut world).unwrap();
    assert_eq!(world.0.maximum(), 200.0);
    assert!(
        component
            .snapshot()
            .unwrap()
            .diagnostics
            .iter()
            .any(|diagnostic| {
                diagnostic.issue
                    == crate::script_init::Issue::UnsupportedField("changing health pool capacity")
            })
    );
    let mut world = PoolWorld(Vitals::empty());
    let mut component = Component::start(
        Arc::new(store(vec![without_output])),
        42,
        Variables::from([(100, Value::Float(200.0)), (101, Value::Float(175.0))]),
        vec![Root::new(1, 42)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert!(component.snapshot().unwrap().initialization_complete());
    assert_eq!(
        component.snapshot().unwrap().variables[&OWNER_HEALTH],
        Value::Float(175.0)
    );
    world.0.damage(
        25.0,
        Death {
            time: 0.0,
            frame: 0,
            killer: 43,
        },
    );
    component.advance_frame(1, &mut world).unwrap();
    assert_eq!(
        component.snapshot().unwrap().variables[&OWNER_HEALTH],
        Value::Float(150.0)
    );
    component
        .queue_message(1, 0x0240_0000_0000_0002, Variables::new())
        .unwrap();
    component.run_now(&mut world).unwrap();
    assert_eq!(world.0.total(), 0.0);
    assert_eq!(
        component.snapshot().unwrap().variables[&OWNER_HEALTH],
        Value::Float(0.0)
    );
}
