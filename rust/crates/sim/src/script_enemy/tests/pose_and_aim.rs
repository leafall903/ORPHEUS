use super::*;

#[test]
fn npc_direct_projectile_uses_the_resolved_launch_lift_in_its_sweep() {
    use crate::script_expr::{EmptyContext, evaluate};
    use serde_json::json;

    let mut fields = json!({
        "m_projectileSpeed": 30, "m_projectileLifetime": 2,
        "m_5EC1EB38": {
            "$": "STU_239B571E",
            "m_22CE7F30": {"$":"STUConfigVarDynamic", "m_identifier": 42}
        }
    });
    let shot = script_init::ShotEvent {
        entity: 0xc000_1000,
        instance: 1,
        graph: 44,
        raw_state: 3,
        frame: 100,
        time_ms: 0,
        activation: 1,
        activation_ms: 0,
        ordinal: 0,
    };
    let forward = [0.0, 0.0, 1.0];
    let mut resolve = |config: &Json| {
        if config["m_identifier"] == 42 {
            Ok(Value::Float(0.125))
        } else {
            evaluate(config, &mut EmptyContext)
        }
    };
    let mut projectile = projectile_pattern(&fields, forward, &shot, 22, &mut resolve)
        .unwrap()
        .launch(shot.entity, 1, [0.0; 3], shot.frame)
        .next()
        .unwrap();
    let mut swept = None;
    projectile
        .flight
        .advance(shot.frame + 1, &[], |_, direction, _| {
            swept = Some(direction);
            Ok(None)
        })
        .unwrap();
    let [x, y, z] = swept.unwrap();
    assert_eq!(x, 0.0);
    assert!((y / z - 0.125).abs() < 1e-7);
    assert!((y * y + z * z - 1.0).abs() < 1e-7);

    assert!(
        projectile_pattern(&fields, forward, &shot, 22, &mut |cfg| {
            if cfg["m_identifier"] == 42 {
                Err(crate::script_expr::EvalError::MalformedConfig(
                    "test launch lift",
                ))
            } else {
                evaluate(cfg, &mut EmptyContext)
            }
        })
        .is_none()
    );
    fields["m_5EC1EB38"]["m_22CE7F30"] = Json::Null;
    assert_eq!(
        projectile_pattern(&fields, forward, &shot, 22, &mut resolve)
            .unwrap()
            .directions,
        [forward]
    );
}

#[test]
fn authored_pose_queries_read_live_npc_pose_with_static_fallback() {
    let (graphs, _, definition, _) = fixture(false);
    let gate = EnemyGate {
        entity: 0x8000_0077,
        position: [0.0, 5.5, -3.0],
    };
    let pose = Movement {
        position: [-2.0, 0.0, 9.0],
        yaw: -16_384,
        pitch: 8_192,
        ..Movement::default()
    };
    let binding = EnemyBinding {
        body: 0xc000_1000,
        controller: 0xc000_1001,
        hero: definition.hero,
        pair: graphs.enemy_pair(definition.hero).unwrap(),
        mode: crate::game_content::PRACTICE_RANGE_MODE,
        mode_variables: Arc::default(),
        team: 1,
        skin: None,
        pose,
        gate: Some(gate),
        spatial_frame: None,
        roster: None,
        retired_entities: Arc::default(),
        frame: 0,
        now_secs: 0.0,
        spawn_anchors: None,
        game_params: None,
        mode_voice_set: None,
    };
    let vitals = definition.pools.vitals();
    let (mut ecs, subject) = build_npc_ecs_world(
        Arc::clone(&graphs),
        &binding,
        vitals,
        TargetTagEffects::default(),
        AiControlRecords::default(),
        Default::default(),
        VecDeque::new(),
        false,
        Variables::new(),
        Variables::new(),
    );
    let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
    assert_eq!(world.authored_position(binding.body), Some(pose.position));
    assert_eq!(world.forward(binding.body), None);
    let axis = std::f64::consts::FRAC_1_SQRT_2;
    let direction = world.authored_forward(binding.body).unwrap();
    for (actual, expected) in direction.into_iter().zip([-axis, -axis, 0.0]) {
        assert!((actual - expected).abs() < 1e-12);
    }

    assert_eq!(world.authored_position(gate.entity), Some(gate.position));
    assert_eq!(world.authored_forward(gate.entity), None);
    assert_eq!(world.authored_position(binding.controller), None);
    assert_eq!(world.authored_forward(binding.controller), None);
}

#[test]
fn npc_bound_body_angles_follow_the_live_pose_outside_encounter_mode() {
    use crate::script_expr::{AngleQuery, BodyAngle};
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-bound-body-angle-v1.json"
    ))
    .unwrap();
    let poses = contract["input"]["poses"].as_array().unwrap();
    let expected = contract["expected"].as_array().unwrap();
    assert_eq!(poses.len(), expected.len());
    let (graphs, _, definition, _) = fixture(false);
    let mut binding = EnemyBinding {
        body: 0xc000_1000,
        controller: 0xc000_1001,
        hero: definition.hero,
        pair: graphs.enemy_pair(definition.hero).unwrap(),
        mode: crate::game_content::PRACTICE_RANGE_MODE,
        mode_variables: Arc::default(),
        team: 1,
        skin: None,
        pose: Movement::default(),
        gate: None,
        spatial_frame: None,
        roster: None,
        retired_entities: Arc::default(),
        frame: 0,
        now_secs: 0.0,
        spawn_anchors: None,
        game_params: None,
        mode_voice_set: None,
    };
    for (pose, angles) in poses.iter().zip(expected) {
        binding.pose.yaw = i32::try_from(pose["yaw"].as_i64().unwrap()).unwrap();
        binding.pose.pitch = i32::try_from(pose["pitch"].as_i64().unwrap()).unwrap();
        let (mut ecs, subject) = build_npc_ecs_world(
            Arc::clone(&graphs),
            &binding,
            definition.pools.vitals(),
            TargetTagEffects::default(),
            AiControlRecords::default(),
            Default::default(),
            VecDeque::new(),
            false,
            Variables::new(),
            Variables::new(),
        );
        let world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
        for (axis, key) in [(BodyAngle::Yaw, "yaw"), (BodyAngle::Pitch, "pitch")] {
            assert_eq!(world.body_angle(0, axis), AngleQuery::Unbound);
            assert_eq!(
                world.body_angle(binding.body, axis),
                angles[key]
                    .as_f64()
                    .map_or(AngleQuery::Unavailable, AngleQuery::Present)
            );
            assert_eq!(
                world.body_angle(binding.controller, axis),
                AngleQuery::Unavailable
            );
            assert_eq!(
                world.body_angle(binding.body + 2, axis),
                AngleQuery::Unavailable
            );
        }
    }
}

#[test]
fn shared_captured_aim_lifecycle_contract() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/flashbang-captured-aim-lock-v1.json"
    ))
    .unwrap();
    let (graphs, _, definition, _) = fixture_with_graphs(false, &[fixture["graph"].clone()]);
    let binding = EnemyBinding {
        body: 0xc0001000,
        controller: 0xc0001001,
        hero: definition.hero,
        pair: graphs.enemy_pair(definition.hero).unwrap(),
        mode: crate::game_content::JUNKENSTEIN_REVENGE,
        mode_variables: Arc::default(),
        team: 1,
        skin: None,
        pose: Movement::default(),
        gate: None,
        spatial_frame: None,
        roster: None,
        retired_entities: Arc::default(),
        frame: 0,
        now_secs: 0.0,
        spawn_anchors: None,
        game_params: None,
        mode_voice_set: None,
    };
    let vitals = definition.pools.vitals();
    let retirement_requested = false;
    let messages = VecDeque::new();
    let tags = TargetTagEffects::default();
    let behaviors = Default::default();
    let mut control = AiControlRecords::default();
    let empty = Variables::new();
    let earlier = Site {
        entity: binding.body,
        instance: 99,
        graph: 0x0ce0,
        node: Some(45),
    };
    control.cinematic_aim.insert(earlier, [8192, 0]);
    let (mut ecs, subject) = build_npc_ecs_world(
        Arc::clone(&graphs),
        &binding,
        vitals,
        tags,
        control,
        behaviors,
        messages,
        retirement_requested,
        empty.clone(),
        empty,
    );
    let mut world = crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject);
    let mut roots = Vec::new();
    for (id, yaw, pitch) in [(1, 30.5, -22.5), (2, 90.0, 90.0)] {
        let mut root = script_init::Root::new(id, 0x224e);
        root.variables
            .extend([(501, Value::Float(yaw)), (502, Value::Float(pitch))]);
        roots.push(root);
    }
    let mut component = Component::start(
        Arc::clone(&graphs),
        binding.body,
        Variables::new(),
        roots,
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let first = Site {
        instance: 1,
        graph: 0x224e,
        node: Some(34),
        ..earlier
    };
    let second = Site {
        instance: 2,
        ..first
    };
    let snapshot = component.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    fn npc<'a>(
        world: &'a crate::room_script_world::RoomScriptWorld<'_>,
    ) -> &'a crate::room_script_world::components::ScriptNpcPairComponent {
        world
            .world
            .get::<crate::room_script_world::components::ScriptNpcPairComponent>(world.subject)
            .unwrap()
    }
    assert_eq!(
        npc(&world).control_records.cinematic_aim[&first],
        [5552, -4096]
    );
    assert_eq!(
        npc(&world).control_records.cinematic_aim[&second],
        [16384, 16202]
    );
    assert!(matches!(
        snapshot.instances[&1].states[&0].kind,
        script_init::StateKind::Registered { next: Some((2, 0)) }
    ));
    component
        .set_instance_variable(1, 501, Value::Float(-90.0), &mut world)
        .unwrap();
    component.advance_frame(1, &mut world).unwrap();
    assert_eq!(
        npc(&world).control_records.cinematic_aim[&first],
        [5552, -4096],
        "selector1 retains captured angles"
    );
    component
        .queue_message(2, 0x0240000000000002, Variables::new())
        .unwrap();
    component.run_now(&mut world).unwrap();
    assert!(
        !npc(&world)
            .control_records
            .cinematic_aim
            .contains_key(&second)
    );
    assert_eq!(
        npc(&world).control_records.cinematic_aim.last(),
        Some((&first, &[5552, -4096]))
    );
    assert!(matches!(
        component.snapshot().unwrap().instances[&1].states[&0].kind,
        script_init::StateKind::Registered { next: None }
    ));
    component
        .queue_message(1, 0x0240000000000002, Variables::new())
        .unwrap();
    component.run_now(&mut world).unwrap();
    assert_eq!(
        npc(&world).control_records.cinematic_aim.last(),
        Some((&earlier, &[8192, 0]))
    );
    component
        .queue_message(1, 0x0240000000000003, Variables::new())
        .unwrap();
    component.run_now(&mut world).unwrap();
    assert_eq!(
        npc(&world).control_records.cinematic_aim[&first],
        [-16384, -4096]
    );
    assert!(!world.set_captured_aim_lock(first, Some([f64::NAN, 0.0])));
    component
        .queue_message(1, 0x0240000000000002, Variables::new())
        .unwrap();
    component.run_now(&mut world).unwrap();
    assert_eq!(npc(&world).control_records.cinematic_aim.len(), 1);
}
