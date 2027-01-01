use super::*;

#[test]
fn roll_mover_profile_override_and_camera_state_without_speed_hack() {
    let roll_component = json!({
        "$": "STUCharacterMoverComponent",
        "m_1972C687": 2.0,
        "m_7A70E3E3": 0.5,
        "m_4A576BC2": 1.0,
        "m_03E04168": 1.25,
        "m_915FF368": 0.5,
        "m_D97B3735": 0.25,
        "m_D4AE9D05": 0.45,
        "m_5C6B4602": 8,
        "m_6B7FDB90": 10.0,
        "m_E54438F7": 1.0,
        "m_AEBAD1B0": 45.0,
        "m_08FFAA0A": 0.5,
        "m_CFD3E635": 10.0,
        "m_61D6B4E9": 10.0,
        "m_19452F15": 10.0,
        "m_B470B8DA": 3.0,
        "m_AA6F4CE1": 3.0,
        "m_0DDD18C3": 3.0,
        "m_DAA0618B": 4.0,
        "m_E631BA84": 2.0,
        "m_D24BF4E6": 0.5,
        "m_E0A0FE25": 1.0,
        "m_6F25AA23": 18.0,
        "m_4E03E892": 2.0,
        "m_142DA8D4": 0.0,
        "m_031FE7EE": 18.0,
        "m_8895A9C8": 2.0,
        "m_EC289987": 6.0,
        "m_C2C40969": 1.75,
        "m_B74245E8": 30.0,
        "m_975F21A5": 0.0,
        "m_B99EC983": 1.75,
        "m_CEF4898C": 0.0,
        "m_D4A3C694": 1
    });
    let profile = MoverProfile::from_stu_component(&roll_component)
        .expect("34-field retail mover component should parse");
    assert_eq!(profile.run_forward, 10.0);
    assert_eq!(profile.accel_ground, 4.0);
    let settings = MoverSettings::from(profile);
    assert_eq!(settings.run_forward, 10.0);

    // StateScript `STU_316CFEF2` with `STU_ED2B22BD` exposes `active_mover_override()`
    // and cleans up on end; `STU_582E0D5F` (3rd-person camera) must NOT inject a fake SPEED_SLOT.
    let graphs = graph_store(
        0x1203,
        vec![
            node_json(
                0,
                "STUStatescriptEntry",
                None,
                0,
                json!({
                    "m_outPlug": {
                        "$": "STUStatescriptOutputPlug",
                        "links": [[1, "m_beginPlug"], [2, "m_beginPlug"]]
                    }
                }),
            ),
            node_json(
                1,
                "STU_316CFEF2",
                Some(0),
                1,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_BC5E91CF": [{
                        "$": "STU_ED2B22BD",
                        "m_9B7A63EA": roll_component
                    }]
                }),
            ),
            node_json(
                2,
                "STU_582E0D5F",
                Some(1),
                2,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] }
                }),
            ),
        ],
        vec![1, 2],
        vec![0],
    );
    let owner = 0xa000_0101;
    let mut world = WbTestWorld {
        owner,
        positions: vec![(owner, [0.0, 0.0, 0.0])],
        forward: [0.0, 0.0, 1.0],
        ..Default::default()
    };
    let mut comp = Component::start(
        graphs,
        owner,
        Variables::new(),
        vec![Root::new(1, 0x1203)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let active_override = comp
        .active_mover_override()
        .expect("Roll mover override active");
    assert_eq!(active_override.run_forward, 10.0);
    let mods = comp
        .movement_modifiers(&mut world)
        .unwrap()
        .unwrap_or_default();
    assert!(
        mods.is_empty(),
        "STU_582E0D5F must not inject fake speed modifiers: {mods:?}"
    );

    // Ending `STU_316CFEF2` clears the mover override back to None.
    comp.debug_end_state(1, 0, &mut world).unwrap();
    assert!(comp.active_mover_override().is_none());

    let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let _mover = Mover::new(MoverSettings::from(profile), contact, [0.0; 3], 0, 0);
}

#[test]
fn fireball_knockback_vertical_popup_and_array_remove_value() {
    let graphs = graph_store(
        0x1203,
        vec![
            node_json(
                0,
                "STUStatescriptEntry",
                None,
                0,
                json!({
                    "m_outPlug": {
                        "$": "STUStatescriptOutputPlug",
                        "links": [[1, "m_beginPlug"], [2, "m_inPlug"]]
                    }
                }),
            ),
            node_json(
                1,
                "STUStatescriptStateModifyHealth",
                Some(0),
                1,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_FA3ECC43": dyn_var(10, 0),
                    "m_modifyHealth": {
                        "$": "STUStatescriptModifyHealth",
                        "m_93CDFD2F": 1,
                        "m_amount": { "$": "STUConfigVarFloat", "m_value": 50.0 },
                        "m_E33EFEE1": { "$": "STUConfigVarFloat", "m_value": 22.0 },
                        "m_583C208B": { "$": "STUConfigVarFloat", "m_value": 5.0 },
                        "m_9B350209": { "$": "STUConfigVarBool", "m_value": true }
                    }
                }),
            ),
            node_json(
                2,
                "STU_DA54F8F7",
                None,
                2,
                json!({
                    "m_inPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_26E3B366": dyn_var(20, 0),
                    "m_value": dyn_var(21, 0)
                }),
            ),
        ],
        vec![1],
        vec![0],
    );
    let owner = 0xa000_0101;
    let enemy = 0xa000_0201;
    let mut world = WbTestWorld {
        owner,
        positions: vec![(owner, [0.0, 0.0, 0.0]), (enemy, [0.0, 0.0, 3.0])],
        forward: [0.0, 0.0, 1.0],
        ..Default::default()
    };
    let mut root = Root::new(1, 0x1203);
    root.variables.insert(10, Value::Entity(enemy));
    root.variables.insert(
        20,
        Value::Array(vec![Value::Entity(enemy), Value::Entity(0xa000_0202)]),
    );
    root.variables
        .insert(21, Value::Array(vec![Value::Entity(enemy)]));

    let comp = Component::start(
        graphs,
        owner,
        Variables::new(),
        vec![root],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();

    assert_eq!(world.contact_hits.len(), 1);
    let (damage, hits) = &world.contact_hits[0];
    assert_eq!(*damage, 50.0);
    let (hit_entity, impulse) = hits[0];
    assert_eq!(hit_entity, enemy);
    let imp = impulse.expect("Fireball must apply knockback impulse");
    assert!(
        imp[2] > 10.0,
        "Fireball must knock enemy AWAY (+Z), got {imp:?}"
    );
    assert!(
        (imp[1] - 5.0).abs() < 1e-6,
        "Fireball vertical pop-up must be 5.0, got {imp:?}"
    );

    let snap = comp.snapshot().unwrap();
    assert_eq!(
        snap.instances[&1].variables[&20],
        Value::Array(vec![Value::Entity(0xa000_0202)])
    );
}

#[test]
fn grapple_trace_uses_the_selected_attachment_below_datum_and_accepts_vertical_aim() {
    let graph = 0x180;
    let store = graph_store(
        graph,
        vec![
            node_json(
                0,
                "STUStatescriptEntry",
                None,
                0,
                json!({ "m_outPlug": plug_link(1, "m_beginPlug") }),
            ),
            node_json(
                1,
                "STU_4BBC5D09",
                Some(0),
                1,
                json!({
                    "m_speed": {"$":"STUConfigVarFloat","m_value":100.0},
                    "m_2AFC083F": {"$":"STUConfigVarFloat","m_value":25.0},
                    "m_F745334E": {"$":"STUConfigVarHardPoint","m_hardPoint":"0x0DC0000000000042"},
                    "m_F2F8606D": dyn_var(1,0),
                    "m_64801077": dyn_var(2,0),
                    "m_9E1A7C58": dyn_var(3,0)
                }),
            ),
        ],
        vec![1],
        vec![0],
    );
    let origin = [4.0, -23.0, 8.0];
    let target = [4.0, -18.0, 8.0];
    let owner = 0xa000_0101;
    let attachment = 0x0dc0_0000_0000_0042;
    for (sample, aim, expected_hit) in [
        (Some((attachment, origin)), [0.0, 1.0, 0.0], true),
        (None, [0.0, 1.0, 0.0], false),
        (Some((attachment, origin)), [0.0; 3], false),
        (
            Some((attachment, [4.0, -23.0, f64::NAN])),
            [0.0, 1.0, 0.0],
            false,
        ),
    ] {
        let mut world = WbTestWorld {
            owner,
            positions: vec![(owner, [0.0; 3])],
            forward: aim,
            attachment: sample,
            ray_hit: Some(SpatialRayHit {
                point: target,
                normal: [0.0, -1.0, 0.0],
                distance: 5.0,
            }),
            ..Default::default()
        };
        let mut comp = Component::start(
            store.clone(),
            owner,
            Variables::new(),
            vec![Root::new(1, graph as u32)],
            1,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snap = comp.snapshot().unwrap();
        let vars = &snap.instances[&1].variables;
        if expected_hit {
            assert_eq!(vars.get(&1), Some(&Value::Vector(origin)));
            assert_eq!(vars.get(&2), Some(&Value::Vector(aim)));
        } else {
            assert!(!matches!(vars.get(&1), Some(Value::Vector(_))));
        }
        for frame in 1..=10 {
            comp.advance_frame(frame, &mut world).unwrap();
        }
        let snap = comp.snapshot().unwrap();
        assert_eq!(
            snap.instances[&1].variables.get(&3),
            Some(&Value::Bool(expected_hit))
        );
        if expected_hit {
            assert_eq!(
                snap.instances[&1].variables.get(&1),
                Some(&Value::Vector(target))
            );
        }
    }
}

#[test]
fn grapple_trace_preserves_anchor_and_pendulum_tether_constrains_rope() {
    let graph = 0x101;
    let graphs = graph_store(
        u64::from(graph),
        vec![
            node_json(
                0,
                "STUStatescriptEntry",
                None,
                0,
                json!({ "m_outPlug": plug_link(1, "m_beginPlug") }),
            ),
            node_json(
                1,
                "STU_4BBC5D09",
                Some(0),
                1,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_onFinishedPlug": {
                        "$": "STUStatescriptOutputPlug",
                        "links": [[2, "m_beginPlug"], [3, "m_beginPlug"]]
                    },
                    "m_speed": { "$": "STUConfigVarFloat", "m_value": 100.0 },
                    "m_2AFC083F": { "$": "STUConfigVarFloat", "m_value": 25.0 },
                    "m_F745334E": { "$": "STUConfigVarHardPoint", "m_hardPoint": "0x0DC0000000000042" },
                    "m_5ED803CF": dyn_var(431, 0),
                    "m_F2F8606D": dyn_var(432, 0),
                    "m_D7A2A03B": dyn_var(433, 0),
                    "m_13BE2D3D": dyn_var(434, 0),
                    "m_9E1A7C58": dyn_var(435, 0),
                    "m_1FFD7AC0": dyn_var(436, 0),
                    "m_86CF0002": dyn_var(437, 0)
                }),
            ),
            node_json(
                2,
                "STU_8B4B379C",
                Some(1),
                2,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_865F3D01": dyn_var(431, 0),
                    "m_3BC31C57": { "$": "STUConfigVarVec3", "m_value": { "X": 0.0, "Y": 0.7, "Z": 0.0 } },
                    "m_189141AE": { "$": "STUConfigVarFloat", "m_value": 6.0 },
                    "m_5BEFF040": { "$": "STUConfigVarFloat", "m_value": 10.0 }
                }),
            ),
            node_json(
                3,
                "STU_316CFEF2",
                Some(2),
                3,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_BC5E91CF": [{
                        "$": "STU_4CB0950F",
                        "m_9B7A63EA": { "$": "STUConfigVarFloat", "m_value": 1.0 }
                    }]
                }),
            ),
        ],
        vec![1, 2, 3],
        vec![0],
    );
    let owner = 0xa000_0101;
    let mut world = WbTestWorld {
        owner,
        positions: vec![(owner, [0.0, 0.0, 0.0])],
        forward: [0.0, 0.0, 1.0],
        ray_hit: Some(SpatialRayHit {
            point: [0.25, 0.75, 10.0],
            normal: [0.0, 0.0, -1.0],
            distance: 10.0,
        }),
        attachment: Some((0x0dc0_0000_0000_0042, [0.25, 0.75, 0.0])),
        ..Default::default()
    };
    let mut comp = Component::start(
        graphs,
        owner,
        Variables::new(),
        vec![Root::new(1, graph)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();

    assert_eq!(
        comp.snapshot().unwrap().instances[&1].variables.get(&432),
        Some(&Value::Vector([0.25, 0.75, 0.0]))
    );
    for frame in 1..=12 {
        comp.advance_frame(frame, &mut world).unwrap();
    }
    let snap = comp.snapshot().unwrap();
    assert!(!snap.instances[&1].states[&0].active);
    assert!(
        snap.instances[&1].states[&1].active,
        "pendulum tether should be active"
    );
    assert!(
        matches!(snap.instances[&1].variables.get(&431), Some(Value::Vector(v)) if (v[2] - 10.0).abs() < 0.1),
        "anchor var[431] must be preserved after STU_4BBC5D09 finishes: {:?}",
        snap.instances[&1].variables.get(&431)
    );
    assert_eq!(
        snap.instances[&1].variables.get(&435),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        snap.instances[&1].variables.get(&436),
        Some(&Value::Entity(0))
    );
    assert_eq!(
        snap.instances[&1].variables.get(&437),
        Some(&Value::Asset(0))
    );
    assert!(
        world.velocity_ops.is_empty(),
        "casting from rest moved the owner"
    );
    // The VM publishes scope and length. The mover supplies the proposed
    // displacement after composing current input, gravity and other impulses.
    let cable = comp.active_tether().unwrap();
    assert!(
        cable
            .constrain_step(world.positions[0].1, [0.0; 3])
            .is_none()
    );
    world.positions[0].1[2] = 8.0;
    comp.advance_frame(13, &mut world).unwrap();
    assert!(
        comp.active_tether()
            .unwrap()
            .constrain_step(world.positions[0].1, [0.064, 0.0, 0.0])
            .is_none()
    );
    world.positions[0].1[2] = -2.0;
    world.velocity_unavailable = true;
    comp.advance_frame(14, &mut world).unwrap();
    assert!(
        world.velocity_ops.is_empty(),
        "VM wrote a stale velocity impulse"
    );
    let cable = comp.active_tether().unwrap();
    let dt = 0.016;
    let [vx, vy, vz] = cable
        .constrain_step(world.positions[0].1, [8.0 * dt, 0.0, -5.0 * dt])
        .expect("outward input needs a shorter step")
        .map(|axis| axis / dt);
    assert!(vx.hypot(vy).hypot(vz) <= 8.0_f64.hypot(5.0));
    assert!(-0.25 * vx - 0.05 * vy - 12.0 * vz <= 1e-8);
    assert!(vx > 7.0, "tangential motion was lost");
    assert!(
        cable
            .constrain_step(world.positions[0].1, [0.0; 3])
            .is_none(),
        "a corrected idle pose launched the owner"
    );
    let mods = comp
        .movement_modifiers(&mut world)
        .unwrap()
        .unwrap_or_default();
    assert!(
        mods.values()
            .any(|m| m.index == 0 && (m.value - 1.0).abs() < 1e-6),
        "STU_4CB0950F without m_A9561CA0 must default to SPEED_SLOT (0): {mods:?}"
    );
}

#[test]
fn chase_resolves_a_bone_relative_target_before_interpolating() {
    use orpheus_sim::script_expr::{Scope, Variable};

    let graphs = graph_store(
        0x105,
        vec![
            node_json(
                0,
                "STUStatescriptEntry",
                None,
                0,
                json!({ "m_outPlug": plug_link(1, "m_beginPlug") }),
            ),
            node_json(
                1,
                "STUStatescriptStateChaseVar",
                Some(0),
                1,
                json!({
                    "m_out_Var": dyn_var(9, 0),
                    "m_EB0FC261": {"$":"STUConfigVarVec3","m_value":{"X":40,"Y":3,"Z":20}},
                    "m_destination": {"$":"STUConfigVarVec3","m_value":{"X":1,"Y":2,"Z":3}},
                    "m_destinationBone": {"$":"STUConfigVarBone","m_bone":"0x0880000000000067"},
                    "m_destinationObject": {"$":"STU_B5A0CAF0"},
                    "m_9B0385B4": {"$":"STUConfigVarFloat","m_value":10000.0}
                }),
            ),
        ],
        vec![1],
        vec![0],
    );
    let mut world = WbTestWorld {
        owner: 0xa000_0101,
        ..Default::default()
    };
    let mut comp = Component::start(
        graphs,
        world.owner,
        Variables::new(),
        vec![Root::new(1, 0x105)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let position = Variable {
        scope: Scope::Instance,
        id: 9,
    };
    comp.advance_frame(2, &mut world).unwrap();
    assert_eq!(
        comp.resolved_variable(1, position),
        Some(Value::Vector([40., 3., 20.]))
    );
    world.bone = Some((0x0880_0000_0000_0067, [41., 5., 22.]));
    comp.advance_frame(3, &mut world).unwrap();
    assert_eq!(
        comp.resolved_variable(1, position),
        Some(Value::Vector([42., 7., 25.]))
    );
}

