use super::*;

#[test]
fn adaptive_shield_counts_targets_and_switches_by_zero_based_index() {
    let graphs = graph_store(
        0x1566,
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
                "STUStatescriptStateTrackTargets",
                Some(0),
                1,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_transitionPlug": [plug_link(2, "m_inPlug")],
                    "m_radius": { "$": "STUConfigVarFloat", "m_value": 10.0 },
                    "m_A30B383E": { "$": "STUConfigVarFloat", "m_value": 360.0 },
                    "m_8A2905A0": dyn_var(100, 0),
                    "m_CEE20F6F": dyn_var(101, 0),
                    "m_1B89EA79": dyn_var(102, 0)
                }),
            ),
            node_json(
                2,
                "STUStatescriptActionSwitch",
                None,
                2,
                json!({
                    "m_inPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_F0F0720B": 1,
                    "m_262AE982": dyn_var(102, 0),
                    "m_FDD34C25": [
                        plug_link(3, "m_inPlug"),
                        plug_link(3, "m_inPlug"),
                        plug_link(4, "m_inPlug")
                    ]
                }),
            ),
            node_json(
                3,
                "STUStatescriptActionSetVar",
                None,
                3,
                json!({
                    "m_inPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_out_Var": dyn_var(200, 0),
                    "m_value": { "$": "STUConfigVarInt", "m_value": 99 }
                }),
            ),
            node_json(
                4,
                "STUStatescriptActionSetVar",
                None,
                4,
                json!({
                    "m_inPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_out_Var": dyn_var(200, 0),
                    "m_value": { "$": "STUConfigVarInt", "m_value": 2 }
                }),
            ),
        ],
        vec![1],
        vec![0],
    );
    let owner = 0xa000_0101;
    let e1 = 0xa000_0201;
    let e2 = 0xa000_0202;
    let mut world = WbTestWorld {
        owner,
        positions: vec![
            (owner, [0.0, 0.0, 0.0]),
            (e1, [3.0, 0.0, 0.0]),
            (e2, [0.0, 0.0, 5.0]),
        ],
        forward: [0.0, 0.0, 1.0],
        cone_targets: vec![e1, e2],
        surface_distances: vec![(e1, 2.625), (e2, 4.75)],
        ..Default::default()
    };
    let comp = Component::start(
        graphs,
        owner,
        Variables::new(),
        vec![Root::new(1, 0x1566)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let snap = comp.snapshot().unwrap();
    assert_eq!(
        snap.instances[&1].variables.get(&102),
        Some(&Value::Integer(2))
    );
    assert_eq!(
        snap.instances[&1].variables.get(&200),
        Some(&Value::Integer(2))
    );
    assert!(matches!(
        snap.instances[&1].variables.get(&101),
        Some(Value::Array(arr)) if arr == &[Value::Float(2.625),Value::Float(4.75)]
    ));
}

#[test]
fn piledriver_raycast_and_discrete_modify_health_finish_loop() {
    let graphs = graph_store(
        0x160a,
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
                "STUStatescriptStateRayCast",
                Some(0),
                1,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_startPosWS": { "$": "STUConfigVarVec3", "m_value": { "X": 0.0, "Y": 5.0, "Z": 0.0 } },
                    "m_dirWS": { "$": "STUConfigVarVec3", "m_value": { "X": 0.0, "Y": -1.0, "Z": 0.0 } },
                    "m_castLength": { "$": "STUConfigVarFloat", "m_value": 10.0 },
                    "m_out_HitSomething": dyn_var(50, 0)
                }),
            ),
            node_json(
                2,
                "STUStatescriptStateModifyHealth",
                Some(1),
                2,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_onFinishedPlug": plug_link(3, "m_inPlug"),
                    "m_8B707686": 1,
                    "m_FA3ECC43": dyn_var(10, 0),
                    "m_modifyHealth": {
                        "$": "STUStatescriptModifyHealth",
                        "m_93CDFD2F": 1,
                        "m_amount": { "$": "STUConfigVarFloat", "m_value": 100.0 },
                        "m_E33EFEE1": { "$": "STUConfigVarFloat", "m_value": 5.0 },
                        "m_583C208B": { "$": "STUConfigVarFloat", "m_value": 11.0 }
                    }
                }),
            ),
            node_json(
                3,
                "STUStatescriptActionSetVar",
                None,
                3,
                json!({
                    "m_inPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_out_Var": dyn_var(51, 0),
                    "m_value": { "$": "STUConfigVarBool", "m_value": true }
                }),
            ),
        ],
        vec![1, 2],
        vec![0],
    );
    let owner = 0xa000_0101;
    let enemy = 0xa000_0201;
    let mut world = WbTestWorld {
        owner,
        positions: vec![(owner, [0.0, 0.0, 0.0]), (enemy, [0.0, 0.0, 2.0])],
        forward: [0.0, 0.0, 1.0],
        ray_hit: Some(SpatialRayHit {
            point: [0.0, 0.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            distance: 5.0,
        }),
        ..Default::default()
    };
    let mut root = Root::new(1, 0x160a);
    root.variables.insert(10, Value::Entity(enemy));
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
    let snap = comp.snapshot().unwrap();
    assert_eq!(
        snap.instances[&1].variables.get(&50),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        snap.instances[&1].variables.get(&51),
        Some(&Value::Bool(true)),
        "discrete ModifyHealth must post Finish and follow m_onFinishedPlug"
    );
    let (damage, hits) = &world.contact_hits[0];
    assert_eq!(*damage, 100.0);
    let imp = hits[0].1.expect("Piledriver must emit knockback");
    assert!(
        (imp[1] - 11.0).abs() < 1e-6,
        "Piledriver pop-up must be 11.0, got {imp:?}"
    );
}


#[test]
fn modify_health_on_target_enter_hits_each_new_target_once_until_it_leaves() {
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
                "STUStatescriptStateTrackTargets",
                Some(0),
                1,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_radius": { "$": "STUConfigVarFloat", "m_value": 3.0 },
                    "m_A30B383E": { "$": "STUConfigVarInt", "m_value": 70 },
                    "m_8A2905A0": dyn_var(375, 0)
                }),
            ),
            node_json(
                2,
                "STUStatescriptStateModifyHealth",
                Some(1),
                2,
                json!({
                    "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                    "m_DD792FF0": 1,
                    "m_7B2B3F5C": 0,
                    "m_8B707686": 0,
                    "m_FA3ECC43": dyn_var(375, 0),
                    "m_modifyHealth": {
                        "$": "STUStatescriptModifyHealth",
                        "m_93CDFD2F": 1,
                        "m_amount": { "$": "STUConfigVarFloat", "m_value": 50.0 },
                        "m_E33EFEE1": { "$": "STUConfigVarFloat", "m_value": 22.0 },
                        "m_583C208B": { "$": "STUConfigVarFloat", "m_value": 5.0 },
                        "m_10399AE7": { "$": "STUConfigVarInt", "m_value": 1 }
                    }
                }),
            ),
        ],
        vec![1, 2],
        vec![0],
    );
    let owner = 0xa000_0101;
    let enemy = 0xa000_0201;
    let mut world = WbTestWorld {
        owner,
        positions: vec![(owner, [0.0, 0.0, 0.0]), (enemy, [0.0, 0.0, 2.0])],
        forward: [0.0, 0.0, 1.0],
        grounded: true,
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
    // Spawn with empty targets: no damage yet.
    comp.advance_frame(2, &mut world).unwrap();
    assert!(world.contact_hits.is_empty());

    // Enemy enters tracked array: exactly one 50-damage hit with knockback.
    world.cone_targets = vec![enemy];
    for frame in 3..=6 {
        comp.advance_frame(frame, &mut world).unwrap();
    }
    assert_eq!(world.contact_hits.len(), 1, "must hit once per entry");
    assert_eq!(world.contact_hits[0].0, 50.0);
    assert!(world.contact_hits[0].1[0].1.is_some());

    // Enemy leaves, then re-enters on a second pass: hits once more.
    world.cone_targets.clear();
    comp.advance_frame(7, &mut world).unwrap();
    world.cone_targets = vec![enemy];
    comp.advance_frame(8, &mut world).unwrap();
    comp.advance_frame(9, &mut world).unwrap();
    assert_eq!(
        world.contact_hits.len(),
        2,
        "leaving and re-entering must trigger a fresh hit"
    );
}
