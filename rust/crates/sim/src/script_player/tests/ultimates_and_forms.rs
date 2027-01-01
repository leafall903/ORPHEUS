use super::*;

#[test]
fn authored_pose_queries_read_live_player_position_and_aim_outside_encounter_mode() {
    let (factory, spawn) = fixture_body_factory();
    let mut runtime_tmp = factory.start(spawn).unwrap();
    assert!(
        !runtime_tmp
            .env()
            .graphs
            .mode_scripts(runtime_tmp.env().mode)
            .is_some_and(|s| s.is_pve_encounter())
    );
    let current = [0.0, 1.5, -6.25];
    runtime_tmp.pose_mut().position = current;
    runtime_tmp.pose_mut().movement.yaw = 16_384;
    runtime_tmp.pose_mut().movement.pitch = -8_192;
    assert_eq!(
        runtime_tmp.script_world().known_position(spawn.entity),
        Some(current)
    );
    assert_eq!(
        runtime_tmp.script_world().position(spawn.entity),
        Some(current)
    );
    assert_eq!(
        runtime_tmp.script_world().authored_position(spawn.entity),
        Some(current)
    );
    let heading = runtime_tmp.script_world().forward(spawn.entity).unwrap();
    for (actual, expected) in heading.into_iter().zip([1.0, 0.0, 0.0]) {
        assert!((actual - expected).abs() < 1e-12);
    }
    let axis = std::f64::consts::FRAC_1_SQRT_2;
    let direction = runtime_tmp
        .script_world()
        .authored_forward(spawn.entity)
        .unwrap();
    for (actual, expected) in direction.into_iter().zip([axis, axis, 0.0]) {
        assert!((actual - expected).abs() < 1e-12);
    }

    let foreign = spawn.entity + 1;
    let static_position = [12.0, 4.0, -2.0];
    let static_forward = [0.0, 0.0, 1.0];
    runtime_tmp
        .owner_input_mut()
        .deadeye_scene
        .view_subjects
        .insert(
            foreign,
            crate::deadeye::ViewSubject {
                position: static_position,
                forward: static_forward,
                tags: Default::default(),
            },
        );
    assert_eq!(runtime_tmp.script_world().known_position(foreign), None);
    assert_eq!(
        runtime_tmp.script_world().authored_position(foreign),
        Some(static_position)
    );
    assert_eq!(
        runtime_tmp.script_world().authored_forward(foreign),
        Some(static_forward)
    );
    assert_eq!(
        runtime_tmp
            .script_world()
            .authored_position(spawn.controller),
        None
    );
    assert_eq!(
        runtime_tmp
            .script_world()
            .authored_forward(spawn.controller),
        None
    );
}

#[test]
fn body_world_queries_only_expose_its_body_and_available_mode_variable_table() {
    use serde_json::json;

    let (factory, spawn) = fixture_body_factory();
    let mut runtime_tmp = factory.start(spawn).unwrap();
    assert_eq!(
        runtime_tmp.script_world().position(spawn.entity),
        Some(spawn.pose.position)
    );
    runtime_tmp.pose_mut().position = [0.0; 3];
    assert_eq!(
        runtime_tmp.script_world().position(spawn.entity),
        Some([0.0; 3])
    );
    for foreign in [0, spawn.controller, spawn.entity + 1, GAME_MODE_ENTITY] {
        assert_eq!(runtime_tmp.script_world().position(foreign), None);
    }
    // The initial fixture has no mode table; it cannot claim an unset
    // value for a mode it knows nothing about.
    assert_eq!(
        runtime_tmp
            .script_world()
            .entity_variable(GAME_MODE_ENTITY, 1),
        None
    );
    let current_mode = runtime_tmp.env().mode;
    runtime_tmp.env_mut().graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version":1,"graphs":[],"bodies":{},"missing":[],
                "mode_variables":{format!("0x{:016X}", current_mode):{"1":42}}
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    assert_eq!(
        runtime_tmp
            .script_world()
            .entity_variable(GAME_MODE_ENTITY, 1),
        Some(Value::Integer(42))
    );
    assert_eq!(
        runtime_tmp
            .script_world()
            .entity_variable(GAME_MODE_ENTITY, 2),
        Some(Value::Null)
    );
    // A bound controller has a known, empty table even before the first sample.
    assert_eq!(
        runtime_tmp
            .script_world()
            .entity_variable(spawn.controller, 1),
        Some(Value::Null)
    );
    runtime_tmp.subject_comp_mut().controller = spawn.controller + 1;
    for foreign in [0, spawn.controller, spawn.entity, spawn.entity + 1] {
        assert_eq!(runtime_tmp.script_world().entity_variable(foreign, 1), None);
    }
    runtime_tmp.env_mut().mode += 1;
    assert_eq!(
        runtime_tmp
            .script_world()
            .entity_variable(GAME_MODE_ENTITY, 1),
        None
    );
}

#[test]
fn owner_mode_entity_query_reads_the_active_mode_at_any_script_site() {
    use crate::{game_content::JUNKENSTEIN_REVENGE, script_expr::EvalError};
    use serde_json::json;

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-mode-entity-query-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let present = Ok(Value::Bool(expected["present"].as_bool().unwrap()));
    let known_absent = Ok(Value::Bool(expected["known_absent"].as_bool().unwrap()));
    assert_eq!(expected["unknown"], "unsupported");
    let variable = u32::try_from(input["entity_variable"].as_u64().unwrap()).unwrap();

    let spawn = fixture_body_factory().1;
    let mut runtime = fixture_hitscan_factory(20.0).start(spawn).unwrap();
    let junk_mode_key = format!("0x{JUNKENSTEIN_REVENGE:016X}");
    runtime.env_mut().graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version": 1,
                "graphs": [],
                "bodies": {},
                "missing": [],
                "mode_variables": input["mode_variables"],
                "mode_scripts": {
                    junk_mode_key: {
                        "pve": true,
                        "scripted_loading": false,
                        "teams": {
                            "0": { "body": "0x0580000000000001" }
                        }
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let evaluate = |body: &mut PlayerBodyRuntime, config: &Json| {
        body.component.evaluate_state_config(
            1,
            0,
            config,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut body.ecs, body.subject),
        )
    };
    let mode = json!({"$":"STU_A3DEF368","m_EE729DCB":0});
    let exists = json!({"$":"STU_E72F6348","m_entity":mode.clone()});
    let unsupported = Err(EvalError::UnsupportedConfig("STU_A3DEF368".into()));
    let foreign_site = Site {
        entity: spawn.controller,
        instance: 1,
        graph: 42,
        node: Some(0),
    };

    runtime.env_mut().mode = input["present_mode"].as_u64().unwrap();
    assert_eq!(
        evaluate(&mut runtime, &mode),
        Ok(Value::Entity(GAME_MODE_ENTITY))
    );
    assert_eq!(evaluate(&mut runtime, &exists), present);
    assert_eq!(runtime.script_world().native(foreign_site, &mode), None);

    let slot = json!({"$":"STUConfigVarDynamic","m_identifier":variable,"m_60DB8F99":true});
    let stored = json!({"$":"STU_E72F6348","m_entity":slot});
    runtime
        .component
        .set_entity_variable(
            variable,
            Value::Entity(GAME_MODE_ENTITY),
            &mut crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
        )
        .unwrap();
    assert_eq!(evaluate(&mut runtime, &stored), present);

    let mut malformed = exists.clone();
    malformed["m_entity"]["m_extra"] = Json::Null;
    assert_eq!(evaluate(&mut runtime, &malformed), unsupported);

    runtime.env_mut().mode = JUNKENSTEIN_REVENGE;
    assert_eq!(evaluate(&mut runtime, &exists), known_absent);
    assert_eq!(evaluate(&mut runtime, &stored), known_absent);
    assert_eq!(runtime.script_world().native(foreign_site, &exists), None);
    assert_eq!(evaluate(&mut runtime, &mode), unsupported);
    assert_eq!(evaluate(&mut runtime, &malformed), unsupported);

    runtime.env_mut().mode = input["unknown_mode"].as_u64().unwrap();
    assert_eq!(evaluate(&mut runtime, &exists), unsupported);
    assert_eq!(
        evaluate(&mut runtime, &stored),
        Err(EvalError::UnsupportedConfig("STU_E72F6348".into()))
    );
}

#[test]
fn posed_volley_keeps_the_authored_shot_frame_and_drains_unposed_reports() {
    let factory = fixture_hitscan_factory(20.0);
    let (_, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let fire = Command {
        frame: 101,
        buttons: crate::commands::FIRE,
        ..Command::default()
    };
    runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
    let command = Command {
        frame: 102,
        yaw: 12,
        pitch: 30,
        ..Command::default()
    };
    let shots = runtime.take_shots(Some(command), &mover);
    let [PosedShot::Hitscan(shot)] = shots.as_slice() else {
        panic!("expected the opening shot")
    };
    assert_eq!(shot.source, spawn.entity);
    assert_eq!(
        shot.origin,
        [1.0, 2.0 + MoverSettings::default().eye_height(false), 3.0]
    );
    assert_eq!(shot.shot_frame, 101);
    assert_eq!(shot.command, command);
    assert_eq!(
        (shot.reach, shot.hit.amount, shot.hit.critical),
        (180.0, 20.0, 2.0)
    );
    assert!(runtime.take_shots(Some(command), &mover).is_empty());

    runtime
        .advance(command, &mover, BodyStep::UnposedBoundary)
        .unwrap();
    assert_eq!(
        runtime.snapshot().unwrap().instances[&1].states[&0].kind,
        crate::script_init::StateKind::LogicalButton { down: false }
    );
    let timer = Command {
        frame: 107,
        ..Command::default()
    };
    runtime
        .advance(timer, &mover, BodyStep::UnposedTimer)
        .unwrap();
    assert!(runtime.take_shots(None, &mover).is_empty());
    assert!(runtime.take_shots(Some(timer), &mover).is_empty());
}

#[test]
fn a_volley_skips_unposed_rounds_and_bills_the_next_posed_round() {
    use crate::{
        script_expr::{Scope, Variable},
        script_player::fixture_volley_factory,
    };

    #[derive(serde::Deserialize)]
    struct Contract {
        schema_version: u32,
        magazine: i64,
        maximum_rounds: u32,
        shots_per_second: f64,
        unposed_offset: u32,
        resumed_offset: u32,
        expected_ammunition: [i64; 3],
        expected_shots: [usize; 3],
    }
    let contract: Contract = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-unposed-volley-v1.json"
    ))
    .unwrap();
    assert_eq!(contract.schema_version, 1);

    const AMMO: u32 = 147;
    let mut factory = fixture_volley_factory(
        20,
        false,
        serde_json::json!({
            "m_A17BE89B":contract.maximum_rounds,
            "m_numShotsPerSecond":contract.shots_per_second,
            "m_FEC435C6":100,
            "m_24E351A4":{"$":"STUConfigVarDynamic","m_identifier":AMMO},
            "m_6396149F":{"m_modifyHealth":{"m_amount":10.0}},
        }),
    );
    factory.roots[0]
        .variables
        .insert(AMMO, Value::Integer(contract.magazine));
    let (_, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let ammo = |runtime: &PlayerBodyRuntime| {
        runtime.component.resolved_variable(
            1,
            Variable {
                scope: Scope::Instance,
                id: AMMO,
            },
        )
    };
    let fire = Command {
        frame: spawn.frame + 1,
        buttons: crate::commands::FIRE,
        ..Command::default()
    };
    runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
    assert_eq!(
        runtime.take_shots(Some(fire), &mover).len(),
        contract.expected_shots[0]
    );
    assert_eq!(
        ammo(&runtime),
        Some(Value::Integer(contract.expected_ammunition[0]))
    );

    // Advance the authored clock across the second round, which has no
    // usable pose. The volley survives to its scheduled third round.
    let timer = Command {
        frame: fire.frame + contract.unposed_offset,
        ..Command::default()
    };
    runtime
        .advance(timer, &mover, BodyStep::UnposedTimer)
        .unwrap();
    assert_eq!(
        runtime.take_shots(None, &mover).len(),
        contract.expected_shots[1]
    );
    assert_eq!(
        ammo(&runtime),
        Some(Value::Integer(contract.expected_ammunition[1]))
    );

    let resumed = Command {
        frame: fire.frame + contract.resumed_offset,
        ..fire
    };
    runtime.advance(resumed, &mover, BodyStep::Posed).unwrap();
    let shots = runtime.take_shots(Some(resumed), &mover);
    assert_eq!(shots.len(), contract.expected_shots[2]);
    let [PosedShot::Hitscan(shot)] = shots.as_slice() else {
        panic!("expected the last scheduled round with a valid pose");
    };
    assert_eq!(shot.shot_frame, resumed.frame);
    assert_eq!(
        ammo(&runtime),
        Some(Value::Integer(contract.expected_ammunition[2]))
    );
}

#[test]
fn secondary_volley_uses_authored_projectile_and_owner_lease() {
    let factory = fixture_projectile_factory(40.0);
    let (_, mut spawn) = fixture_body_factory();
    spawn.slot = 2;
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let fire = Command {
        frame: spawn.frame + 1,
        buttons: crate::commands::SECONDARY,
        yaw: 16384,
        ..Command::default()
    };
    let mut runtime = factory.start(spawn).unwrap();
    assert_eq!(
        runtime
            .projectile_leases()
            .unwrap()
            .entity(FIXTURE_PROJECTILE_DEFINITION, fire.frame, 0),
        Some(0xa210_0065)
    );
    runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
    let shots = runtime.take_shots(Some(fire), &mover);
    let [PosedShot::Projectile(rocket)] = shots.as_slice() else {
        panic!("expected a predicted rocket");
    };
    assert_eq!(
        (rocket.shot.entity, rocket.shot.frame),
        (spawn.entity, fire.frame)
    );
    assert_eq!((rocket.shot.instance, rocket.shot.raw_state), (1, 1));
    assert_eq!(
        rocket.origin,
        [1.0, 2.0 + MoverSettings::default().eye_height(false), 3.0]
    );
    assert_eq!(rocket.direction, aim_direction(&fire));
    assert_eq!(
        rocket.ballistics.definition,
        Some(FIXTURE_PROJECTILE_DEFINITION)
    );
    assert_eq!(
        (rocket.ballistics.speed, rocket.ballistics.lifetime),
        (50.0, 2.0)
    );
    assert_eq!(rocket.ballistics.direct.unwrap().amount, 40.0);
    assert_eq!(rocket.ballistics.blast.as_ref().unwrap().hit.amount, 80.0);
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/predicted-projectile-observer-v1.json"
    ))
    .unwrap();
    assert!(
        rocket.predicted,
        "the owner keeps its native leased projectile"
    );
    let remote = rocket
        .presentation
        .as_ref()
        .expect("predicted shots still need a remote launch");
    assert_eq!(remote.skip_owner, contract["skip_owner"].as_bool().unwrap());
    assert_eq!(remote.definition, FIXTURE_PROJECTILE_DEFINITION);
    assert_eq!(
        remote.volley.event, rocket.shot,
        "remote launch must refer to the exact predicted volley"
    );
    assert_eq!(remote.origin, rocket.origin.map(|v| v as f32));
    assert_eq!(remote.direction, rocket.direction);
    assert!(runtime.take_shots(Some(fire), &mover).is_empty());

    let encoder = runtime.encoder();
    let owner = encoder
        .project(runtime.snapshot().unwrap(), View::Owner)
        .unwrap();
    assert_eq!(
        owner.volley_identity(1, 1),
        Some((rocket.shot.activation, rocket.shot.activation_ms))
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Flashbang effect graphs"]
fn authored_flashbang_duration_follows_both_mode_branches() {
    use serde_json::json;
    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = GraphStore::load(root.join("data/game_graphs_174.json.gz")).unwrap();
    let duration_var = 0x0d80_0000_0000_00d7_u64;
    let config = graphs
        .graphs()
        .filter(|g| g.index == 0x0228)
        .flat_map(|g| &g.nodes)
        .filter_map(|n| {
            n.field("m_69F4B52C.m_6525E98B.m_1EB5A024")
                .and_then(Json::as_array)
        })
        .flatten()
        .find(|row| {
            row.get("m_0D09D2D9")
                .and_then(crate::script_graph::asset_guid)
                == Some(duration_var)
        })
        .and_then(|row| row.get("m_value"))
        .unwrap();
    for (flag, ticks) in [(false, 50), (true, 107)] {
        let (_, spawn) = fixture_body_factory();
        let mut runtime = fixture_volley_factory(29, true, fixture_projectile_fields(40.0))
            .start(spawn)
            .unwrap();
        let mode = format!("0x{:016X}", runtime.env().mode);
        runtime.env_mut().graphs = Arc::new(
            GraphStore::from_json(
                &serde_json::to_vec(&json!({
                    "version":1,"graphs":[],"bodies":{},"missing":[],
                    "mode_variables":{mode:{"13408":flag}}
                }))
                .unwrap(),
            )
            .unwrap(),
        );
        let duration = runtime
            .component
            .evaluate_state_config(
                1,
                1,
                config,
                &mut crate::room_script_world::RoomScriptWorld::new(
                    &mut runtime.ecs,
                    runtime.subject,
                ),
            )
            .unwrap();
        assert_eq!(
            Stun::from_seconds(to_float(&duration)).unwrap().ticks,
            ticks
        );
    }
}

#[test]
fn authoritative_projectiles_survive_an_unavailable_observer_projection() {
    use serde_json::json;

    let (_, spawn) = fixture_body_factory();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let fire = Command {
        frame: spawn.frame + 1,
        buttons: crate::commands::SECONDARY,
        ..Default::default()
    };
    for count in [1usize, 3] {
        let mut fields = fixture_projectile_fields(40.0);
        fields["m_45271E8C"] = json!(false);
        fields["m_numProjectilesPerShot"] = json!(count);
        if count > 1 {
            fields["m_5EC1EB38"] = json!({
                "$":"STU_613BDDB0", "m_spread":12,
                "m_0D30E40C":[{"m_6425FFB9":1,"m_B19BD35D":count}]
            });
        }
        let mut runtime = fixture_volley_factory(29, true, fields)
            .start(spawn)
            .unwrap();
        runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
        runtime.codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
        assert!(
            runtime
                .encoder()
                .project(runtime.snapshot().unwrap(), View::Observer)
                .ok()
                .and_then(|snapshot| snapshot.volley_identity(1, 1))
                .is_none()
        );
        let shots = runtime.take_shots(Some(fire), &mover);
        assert_eq!(shots.len(), count);
        for shot in shots {
            let PosedShot::Projectile(projectile) = shot else {
                panic!("expected an authoritative projectile");
            };
            assert_eq!(projectile.shot.frame, fire.frame);
            assert_eq!(projectile.ballistics.direct.unwrap().amount, 40.0);
            assert!(projectile.presentation.is_none());
        }
        assert!(runtime.take_shots(Some(fire), &mover).is_empty());
    }
}

#[test]
fn posed_single_projectiles_use_the_supported_aim_configurations() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/projectile-posed-aim-v1.json"
    ))
    .unwrap();
    let (_, spawn) = fixture_body_factory();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let fire = Command {
        frame: spawn.frame + 1,
        buttons: crate::commands::SECONDARY,
        yaw: 16_384,
        pitch: 4_096,
        ..Command::default()
    };
    for case in fixture["cases"].as_array().unwrap() {
        let mut fields = fixture_projectile_fields(40.0);
        fields["m_aimID"] = case["aim"].clone();
        fields["m_5EC1EB38"] = case["launch"].clone();
        let mut runtime = fixture_volley_factory(29, true, fields)
            .start(spawn)
            .unwrap();
        runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
        let shots = runtime.take_shots(Some(fire), &mover);
        if case["uses_pose"] == true {
            let [PosedShot::Projectile(projectile)] = shots.as_slice() else {
                panic!("expected the posed projectile for {}", case["name"]);
            };
            assert_eq!(projectile.direction, aim_direction(&fire));
        } else {
            assert!(shots.is_empty(), "{}", case["name"]);
        }
    }
}

#[test]
fn impact_spawn_uses_declared_resources_on_a_relocated_volley() {
    use crate::{
        game_combat::{BIOTIC_CANISTER, BIOTIC_FIELD_ENTITY},
        game_projectiles::ImpactSpawn,
    };
    use serde_json::json;

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/projectile-impact-spawn-v1.json"
    ))
    .unwrap();
    let (_, spawn) = fixture_body_factory();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let fire = Command {
        frame: spawn.frame + 1,
        buttons: crate::commands::SECONDARY,
        ..Command::default()
    };
    for case in fixture["cases"].as_array().unwrap() {
        let mut fields = fixture_projectile_fields(40.0);
        fields["m_projectileEntity"]["m_entityDef"]["m_entityDef"] =
            json!(format!("0x{BIOTIC_CANISTER:016X}"));
        fields["m_49CBA3BC"] = json!({
            "$": case["class"],
            "m_entityDefinition": {"$":"STU_8556841E", "m_entityDef":format!("0x{BIOTIC_FIELD_ENTITY:016X}")},
        });
        if let Some(graph) = case["on_spawn_graph"].as_str() {
            fields["m_49CBA3BC"]["m_410BF8BD"] = json!({"$":"STU_105E1BCC","m_graph":graph});
        }
        let mut factory = fixture_volley_factory(29, true, fields);
        factory.hero = CASSIDY;
        let node = factory.graphs.graph(42).unwrap().state(1).unwrap();
        let parsed = ImpactSpawn::from_volley(node, |value| {
            crate::script_expr::evaluate(value, &mut crate::script_expr::EmptyContext)
        });
        match case["on_spawn_graph"].as_str() {
            Some(graph) => assert_eq!(
                parsed.unwrap().unwrap().on_spawn_graph,
                orpheus_core::parse_guid(graph)
            ),
            None if case["field"] == true => assert_eq!(
                parsed.unwrap(),
                Some(ImpactSpawn {
                    definition: BIOTIC_FIELD_ENTITY,
                    on_spawn_graph: None
                })
            ),
            None => assert!(parsed.is_err()),
        }
        let mut runtime = factory.start(spawn).unwrap();
        runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
        let shots = runtime.take_shots(Some(fire), &mover);
        assert_eq!(
            matches!(shots.as_slice(), [PosedShot::BioticField(_)]),
            case["field"] == true,
            "{}",
            case["name"],
        );
    }
}

#[test]
fn impact_spawn_without_a_named_script_still_deploys_its_entity() {
    use crate::game_projectiles::ImpactSpawn;
    use serde_json::json;

    const DEPLOYED_ACTOR: u64 = 0x0400_0000_0000_28B7;
    let parse = |script: Json| {
        let mut fields = fixture_projectile_fields(40.0);
        fields["m_49CBA3BC"] = json!({
            "$": "STU_78BF9026",
            "m_entityDefinition": {"$":"STU_8556841E", "m_entityDef":format!("0x{DEPLOYED_ACTOR:016X}")},
            "m_410BF8BD": script,
        });
        let factory = fixture_volley_factory(29, true, fields);
        let node = factory.graphs.graph(42).unwrap().state(1).unwrap();
        ImpactSpawn::from_volley(node, |value| {
            crate::script_expr::evaluate(value, &mut crate::script_expr::EmptyContext)
        })
    };
    assert_eq!(
        parse(json!({"$":"STU_105E1BCC", "m_graph":null, "m_resourceKey":null})).unwrap(),
        Some(ImpactSpawn {
            definition: DEPLOYED_ACTOR,
            on_spawn_graph: None
        })
    );
    assert!(parse(json!({"$":"STU_105E1BCC", "m_graph":"0x0400000000000001"})).is_err());
}

#[test]
fn unleased_damaging_volley_poses_projectile_without_definition() {
    let (_, spawn) = fixture_body_factory();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let fire = Command {
        frame: spawn.frame + 1,
        buttons: crate::commands::SECONDARY,
        yaw: 16_384,
        ..Command::default()
    };
    let mut fields = fixture_projectile_fields(40.0);
    fields["m_projectileEntity"] = serde_json::json!({
        "$": "STU_8E565E79",
        "m_entityDef": {"$": "STU_8556841E", "m_entityDef": null, "m_resourceKey": null}
    });
    let mut runtime = fixture_volley_factory(29, true, fields)
        .start(spawn)
        .unwrap();
    runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
    let shots = runtime.take_shots(Some(fire), &mover);
    let [PosedShot::Projectile(rocket)] = shots.as_slice() else {
        panic!("expected an unleased posed rocket");
    };
    assert_eq!(rocket.ballistics.definition, None);
    assert_eq!(rocket.ballistics.direct.unwrap().amount, 40.0);
}

fn pellet_fixture() -> Json {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/player-pellet-rings-v1.json"
    ))
    .unwrap()
}

#[test]
fn player_volley_projects_each_authored_ring_pellet_once() {
    check_ring_volley(&pellet_fixture(), 29, crate::commands::SECONDARY);
}

#[test]
fn reaper_primary_projects_twenty_distinct_pellets_from_one_press() {
    check_ring_volley(
        &pellet_fixture()["reaper_primary"],
        20,
        crate::commands::FIRE,
    );
}

fn check_ring_volley(fixture: &Json, button: u8, buttons: u32) {
    use serde_json::json;

    let rings: Vec<(f64, usize)> = serde_json::from_value(fixture["rings"].clone()).unwrap();
    let cone = fixture["cone_degrees"].as_f64().unwrap();
    let count = fixture["pellets"].as_u64().unwrap() as usize;
    let damage = fixture["damage_per_pellet"].as_f64().unwrap();
    let (_, spawn) = fixture_body_factory();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let fire = Command {
        frame: spawn.frame + 1,
        buttons,
        ..Command::default()
    };
    let mut fields = json!({
        "m_A17BE89B": 1, "m_numShotsPerSecond": 1, "m_FEC435C6": 100,
        "m_6396149F": {"m_modifyHealth": {"m_amount": damage}},
        "m_numProjectilesPerShot": count,
        "m_5EC1EB38": {
            "$": "STU_613BDDB0",
            "m_spread": cone,
            "m_0D30E40C": rings.iter().map(|&(radius, count)| json!({
                "m_6425FFB9": radius, "m_B19BD35D": count
            })).collect::<Vec<_>>()
        }
    });
    let mut runtime = fixture_volley_factory(button, false, fields.clone())
        .start(spawn)
        .unwrap();
    runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
    let shots = runtime.take_shots(Some(fire), &mover);
    assert_eq!(shots.len(), count);
    let mut directions = BTreeSet::new();
    for (shot, radius) in shots.into_iter().zip(
        rings
            .iter()
            .flat_map(|&(radius, count)| std::iter::repeat_n(radius, count)),
    ) {
        let PosedShot::Hitscan(shot) = shot else {
            panic!("expected a hitscan pellet");
        };
        assert_eq!(shot.source, spawn.entity);
        assert_eq!(shot.shot_frame, fire.frame);
        assert_eq!(shot.hit.amount, damage);
        assert!((shot.direction[2] - (cone * radius).to_radians().cos()).abs() < 1e-6);
        directions.insert(shot.direction.map(f64::to_bits));
    }
    assert_eq!(directions.len(), count);
    assert!(runtime.take_shots(Some(fire), &mover).is_empty());

    fields["m_numProjectilesPerShot"] = json!(count + 1);
    let mut invalid = fixture_volley_factory(button, false, fields)
        .start(spawn)
        .unwrap();
    invalid.advance(fire, &mover, BodyStep::Posed).unwrap();
    assert!(invalid.take_shots(Some(fire), &mover).is_empty());
}

#[test]
fn player_volley_projects_each_uniform_cone_pellet_from_one_report() {
    use serde_json::json;

    let (_, spawn) = fixture_body_factory();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let fire = Command {
        frame: spawn.frame + 1,
        buttons: crate::commands::SECONDARY,
        ..Command::default()
    };
    let fields = json!({
        "m_A17BE89B": 1, "m_numShotsPerSecond": 1, "m_FEC435C6": 100,
        "m_6396149F": {"m_modifyHealth": {"m_amount": 4}},
        "m_numProjectilesPerShot": 2,
        "m_5EC1EB38": {"$": "STU_239B571E", "m_7F0FED02": 6, "m_429A6C85": 6}
    });
    let mut runtime = fixture_volley_factory(29, false, fields)
        .start(spawn)
        .unwrap();
    runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
    let shots = runtime.take_shots(Some(fire), &mover);
    assert_eq!(shots.len(), 2);
    let mut directions = BTreeSet::new();
    for shot in shots {
        let PosedShot::Hitscan(shot) = shot else {
            panic!("expected a hitscan pellet");
        };
        assert_eq!(shot.source, spawn.entity);
        assert_eq!(shot.shot_frame, fire.frame);
        assert_eq!(shot.hit.amount, 4.0);
        assert!(shot.direction[2] >= 6.0_f64.to_radians().cos() - 1e-6);
        directions.insert(shot.direction.map(f64::to_bits));
    }
    assert_eq!(directions.len(), 2);
    assert!(runtime.take_shots(Some(fire), &mover).is_empty());
}

#[test]
fn unsupported_projectile_modes_do_not_become_hitscan_or_straight_damage() {
    use serde_json::json;

    let (_, spawn) = fixture_body_factory();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let fire = Command {
        frame: spawn.frame + 1,
        buttons: crate::commands::SECONDARY,
        ..Command::default()
    };
    for (field, value) in [
        ("m_projectileMotions", json!([{"$":"STU_E1A5B579"}])),
        ("m_numProjectilesPerShot", json!(2)),
        ("m_6396149F", json!({"m_modifyHealth":{"m_amount":-1.0}})),
    ] {
        let mut fields = fixture_projectile_fields(40.0);
        fields[field] = value;
        let mut runtime = fixture_volley_factory(29, true, fields)
            .start(spawn)
            .unwrap();
        runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
        assert!(runtime.take_shots(Some(fire), &mover).is_empty(), "{field}");
    }
    // Unpredicted projectiles emit server-authoritative Projectile shots (never hitscan).
    let mut unpredicted = fixture_projectile_fields(40.0);
    unpredicted["m_45271E8C"] = json!(false);
    let mut runtime = fixture_volley_factory(29, true, unpredicted)
        .start(spawn)
        .unwrap();
    runtime.advance(fire, &mover, BodyStep::Posed).unwrap();
    let shots = runtime.take_shots(Some(fire), &mover);
    assert!(
        matches!(shots.as_slice(), [PosedShot::Projectile(p)] if !p.predicted),
        "expected unpredicted projectile shot, got {} shots",
        shots.len()
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires a tagged separately prepared 104319 statescript catalog"]
fn prepared_soldier_without_target_tags_reports_unavailable_filter() {
    use crate::{script_expr::EvalError, script_init::Issue};
    let _root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let (component, ecs, subject) = prepared_soldier_component(graphs, false);
    assert!(
        ecs.get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(subject)
            .unwrap()
            .base_target_tags
            .is_none()
    );
    let snapshot = component.snapshot().unwrap();
    assert!(!snapshot.initialization_complete());
    assert!(snapshot.diagnostics.iter().any(|diagnostic| {
        diagnostic.site.graph == 0x004b
            && diagnostic.site.node == Some(21)
            && matches!(&diagnostic.issue, Issue::Expression(EvalError::UnsupportedConfig(class)) if class == "STU_AC829876")
    }), "{:?}", snapshot.diagnostics);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a tagged separately prepared 104319 statescript catalog"]
fn prepared_shared_combat_graph_projects_hit_and_elimination_effects() {
    use crate::script_init::{
        HealthTargetFacts, HitTags, HostEvent, HostHealthContext, RoomEntityStatus,
    };

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let (mut component, mut ecs, subject) = prepared_soldier_component(Arc::clone(&graphs), true);
    let instance = component
        .snapshot()
        .unwrap()
        .instances
        .iter()
        .find(|(_, instance)| instance.graph == 0x01c7)
        .map(|(&id, _)| id)
        .unwrap();
    let target = 0xc000_0001;
    let target_facts = Arc::new(HealthTargetFacts {
        target,
        filter_flags: Some(crate::match_scene::team_bit(1).unwrap()),
        room_status: Some(RoomEntityStatus {
            team: Some(1),
            alive: true,
        }),
        tags: TargetTagEffects::default().snapshot(Some(&Default::default())),
        script_state: crate::script_entity_state::EntityScriptState::Absent,
    });
    let expect_effect =
        |snapshot: &crate::script_init::Snapshot, before: usize, effect_index: u64| {
            let actions = &snapshot.frame_actions;
            assert_eq!(
                actions.len(),
                before + 1,
                "{:?}",
                snapshot
                    .diagnostics
                    .iter()
                    .filter(|item| item.site.graph == 0x01c7)
                    .collect::<Vec<_>>(),
            );
            let action = actions.back().unwrap();
            assert_eq!(action.callout.instance, instance);
            let graph = graphs.graph(snapshot.instances[&instance].graph).unwrap();
            let node = graph.node(action.callout.position).unwrap();
            assert_eq!(
                crate::script_graph::asset_guid(&node.fields["m_effect"]["m_effect"]),
                Some(0x0300_0000_0000_0000 | effect_index),
            );
            action.values.contains_key(&(instance, 18702))
        };

    // These inputs exercise the authored switch. They do not assign the native 0724 scalar
    // a gameplay meaning or derive it from a physical hit.
    for (critical, scalar, effect_index) in [
        (false, Some(1.0), 0x0206),
        (true, Some(1.0), 0x183b),
        (false, Some(0.0), 0x2894),
        (true, Some(0.0), 0x2892),
        (false, Some(2.0), 0x2893),
        (true, Some(2.0), 0x2891),
        (false, None, 0x2894),
    ] {
        let before = component.snapshot().unwrap().frame_actions.len();
        let queued = if let Some(scalar) = scalar {
            let body_entity = ecs
                .get::<crate::room_script_world::components::ScriptSubjectComponent>(subject)
                .unwrap()
                .entity;
            let event = HostEvent::HealthApplied {
                source: Some(body_entity),
                target,
                delta: -9.0,
                killed: false,
                hit_tags: Some(HitTags::EMPTY),
            };
            let mut context = HostHealthContext {
                target_facts: Some(Arc::clone(&target_facts)),
                ..HostHealthContext::default()
            };
            assert_eq!(
                component
                    .queue_authored_hit_feedback(event, &context, scalar)
                    .unwrap(),
                0,
            );
            context.critical_hit = Some(critical);
            component.queue_authored_hit_feedback(event, &context, scalar)
        } else {
            component.queue_settled_damage_message(
                instance,
                0x0240_0000_0000_0012,
                Variables::from([
                    (0x13, Value::Float(9.0)),
                    (0x15, Value::Entity(target)),
                    (0x3d, Value::Array(Vec::new())),
                    (0x95, Value::Bool(critical)),
                ]),
                Arc::clone(&target_facts),
            )
        };
        assert_eq!(queued.unwrap(), 1);
        component
            .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                &mut ecs, subject,
            ))
            .unwrap();
        assert!(expect_effect(
            component.snapshot().unwrap(),
            before,
            effect_index
        ));
    }

    let mut retired = (*target_facts).clone();
    retired.room_status.as_mut().unwrap().alive = false;
    let retired = Arc::new(retired);
    // The two modes take opposite branches of the authored mode flag.
    for (mode, effect_index) in [
        (PRACTICE_RANGE_MODE, 0x00ee),
        (0x0230_0000_0000_0003, 0x2939),
    ] {
        ecs.resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
            .mode = mode;
        for final_blow in [true, false] {
            let before = component.snapshot().unwrap().frame_actions.len();
            assert_eq!(
                component
                    .queue_authored_elimination_feedback(Arc::clone(&retired), final_blow)
                    .unwrap(),
                1,
            );
            component
                .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                    &mut ecs, subject,
                ))
                .unwrap();
            assert!(!expect_effect(
                component.snapshot().unwrap(),
                before,
                effect_index
            ));
        }
    }
}
