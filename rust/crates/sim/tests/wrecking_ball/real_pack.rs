use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared build 104319 runtime"]
fn real_pack_wrecking_ball_graphs_and_mine_armed_wire_frame() {
    let root = prepared_runtime_root();
    let graphs_path = root.join("data/game_graphs_174.json.gz");
    let codecs_path = root.join("data/statescript_codecs_174.json");
    let graphs = Arc::new(GraphStore::load(&graphs_path).unwrap());
    let codecs = CodecTable::load(&codecs_path).unwrap();

    // All Wrecking Ball hero & Minefield graphs exist in the 1.74 pack.
    for index in [
        0x1203u32, 0x14e4, 0x1514, 0x1566, 0x160a, 0x1517, 0x151a, 0x261e,
    ] {
        assert!(
            graphs.graph(index).is_some(),
            "missing Wrecking Ball graph 0x{index:04X} in runtime pack"
        );
    }

    // 1. Minefield armed wire frame (`0x151A` states 3 & 17 + companion `0x261E`) encodes cleanly.
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let bits = encoder
        .armed_projectile_frame(0x0400_0000_0000_2578)
        .unwrap()
        .expect("requires the projectile .003 bindings in the 104319 pack");
    assert!(
        bits.bit_len() > 32,
        "mine_armed_frame produced too few bits: {}",
        bits.bit_len()
    );

    // 2. Real `0x1566` Adaptive Shield initializes cleanly with zero VM faults.
    let owner = 0xa000_0101;
    let mut world = WbTestWorld {
        owner,
        positions: vec![
            (owner, [0.0, 0.0, 0.0]),
            (0xa000_0201, [2.0, 0.0, 0.0]),
            (0xa000_0202, [0.0, 0.0, 2.0]),
        ],
        forward: [0.0, 0.0, 1.0],
        cone_targets: vec![0xa000_0201, 0xa000_0202],
        ..Default::default()
    };
    let mut comp = Component::start(
        Arc::clone(&graphs),
        owner,
        Variables::new(),
        vec![Root::new(1, 0x1566)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    comp.advance_frame(1, &mut world).unwrap();
    assert!(comp.snapshot().is_some());

    // 3. Real `0x1203` Roll `STU_316CFEF2` -> `STU_ED2B22BD` -> `m_9B7A63EA` parses into a full 10.0 m/s MoverProfile!
    let g1203 = graphs.graph(0x1203).unwrap();
    let roll_mover = g1203
        .nodes
        .iter()
        .filter(|n| n.class == "STU_316CFEF2")
        .filter_map(|n| n.field("m_BC5E91CF")?.as_array())
        .flatten()
        .filter(|item| item.get("$").and_then(Json::as_str) == Some("STU_ED2B22BD"))
        .filter_map(|item| item.get("m_9B7A63EA"))
        .find_map(MoverProfile::from_stu_component)
        .expect("real 0x1203 STU_ED2B22BD must parse into retail MoverProfile");
    assert!(
        (roll_mover.run_forward - 10.0).abs() < 1e-4,
        "real Wrecking Ball Roll speed must be 10.0 m/s, got {}",
        roll_mover.run_forward
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared build 104319 runtime"]
fn real_pack_piledriver_full_lifecycle_releases_locks_without_diagnostics() {
    let root = prepared_runtime_root();
    let graphs_path = root.join("data/game_graphs_174.json.gz");
    let codecs_path = root.join("data/statescript_codecs_174.json");
    let graphs = Arc::new(GraphStore::load(&graphs_path).unwrap());
    let codecs = CodecTable::load(&codecs_path).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let owner = 0xa000_0101;
    let enemy = 0xa000_0201;
    let mut world = WbTestWorld {
        owner,
        positions: vec![(owner, [0.0, 6.0, 0.0]), (enemy, [0.0, 0.0, 2.0])],
        forward: [0.0, 0.0, 1.0],
        grounded: false,
        ray_hit: None, // high in air (>3.5m above floor) -> RayCast_90 misses -> var[9570] = true
        cone_targets: vec![enemy],
        surface_distances: vec![(enemy, 1.7)],
        ..Default::default()
    };
    let initial = Variables::from([(417, Value::Bool(true)), (545, Value::Bool(false))]);
    let mut comp = Component::start(
        Arc::clone(&graphs),
        owner,
        initial,
        vec![Root::new(1, 0x160a)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let mut frame = 1u32;
    for _ in 0..5 {
        frame += 1;
        comp.advance_frame(frame, &mut world).unwrap();
        encoder
            .project(
                comp.snapshot().unwrap(),
                orpheus_sim::script_snapshot_wire::View::Owner,
            )
            .expect("pre-crouch owner projection");
    }
    let crouch_mask = orpheus_sim::script_runtime::held_button_mask(12).unwrap();
    for step in 0..80 {
        frame += 1;
        if step >= 50 && world.positions[0].1[1] > 0.0 {
            world.positions[0].1[1] = (world.positions[0].1[1] - 1.5).max(0.0);
            if world.positions[0].1[1] == 0.0 {
                world.grounded = true;
                comp.set_entity_variable(545, Value::Bool(true), &mut world)
                    .unwrap();
            }
        }
        let cmd = orpheus_sim::commands::Command {
            frame,
            buttons: if step < 2 { crouch_mask } else { 0 },
            ..Default::default()
        };
        comp.advance_command(cmd, &mut world).unwrap();
        encoder
            .project(
                comp.snapshot().unwrap(),
                orpheus_sim::script_snapshot_wire::View::Owner,
            )
            .unwrap_or_else(|err| {
                panic!("owner project failed at step={step} frame={frame}: {err}")
            });
    }
    let mods_end = comp
        .movement_modifiers(&mut world)
        .unwrap()
        .unwrap_or_default();
    let snap = comp.snapshot().unwrap();
    assert!(
        snap.diagnostics.is_empty(),
        "Piledriver must finish with zero diagnostics, got {:?}",
        snap.diagnostics
    );
    assert!(
        mods_end.is_empty(),
        "Piledriver must release all movement locks after landing, got {:?}",
        mods_end
            .values()
            .map(|m| (m.index, m.value))
            .collect::<Vec<_>>()
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared build 104319 runtime"]
fn real_pack_roll_transitions_from_fold_anim_to_looping_ball_anim() {
    let root = prepared_runtime_root();
    let graphs_path = root.join("data/game_graphs_174.json.gz");
    let graphs = Arc::new(GraphStore::load(&graphs_path).unwrap());
    let owner = 0xa000_0101;
    let mut world = WbTestWorld {
        owner,
        positions: vec![(owner, [0.0, 0.0, 0.0])],
        forward: [0.0, 0.0, 1.0],
        grounded: true,
        ..Default::default()
    };
    let mut comp = Component::start(
        Arc::clone(&graphs),
        owner,
        Variables::from([(1216, Value::Bool(true))]),
        vec![Root::new(1, 0x1203)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    // Advance 300 ticks (~4.8s): one-shot Anim_41 (state 25) must finish and
    // hand off to looping Anim_40 (state 24), which stays active indefinitely.
    for frame in 2..=300u32 {
        comp.advance_frame(frame, &mut world).unwrap();
    }
    let snap = comp.snapshot().unwrap();
    assert!(
        snap.diagnostics.is_empty(),
        "Roll must have zero diagnostics, got {:?}",
        snap.diagnostics
    );
    let states = &snap.instances[&1].states;
    assert!(
        !states.get(&25).is_some_and(|s| s.active),
        "one-shot fold Anim_41 (state 25) must finish instead of sticking forever"
    );
    assert!(
        states.get(&24).is_some_and(|s| s.active),
        "looping Ball pose Anim_40 (state 24) must stay active indefinitely"
    );
    assert!(
        comp.active_mover_override().is_some(),
        "Roll MoverProfile override must remain active while rolling"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared build 104319 runtime"]
fn real_pack_adaptive_shield_enforces_los_and_survives_owner_death() {
    let root = prepared_runtime_root();
    let graphs_path = root.join("data/game_graphs_174.json.gz");
    let graphs = Arc::new(GraphStore::load(&graphs_path).unwrap());
    let owner = 0xa000_0101;
    let enemy = 0xa000_0201;
    let mut world = WbTestWorld {
        owner,
        positions: vec![(owner, [0.0, 0.0, 0.0]), (enemy, [2.0, 0.0, 0.0])],
        forward: [0.0, 0.0, 1.0],
        grounded: true,
        cone_targets: vec![enemy],
        ..Default::default()
    };
    let mut comp = Component::start(
        Arc::clone(&graphs),
        owner,
        Variables::new(),
        vec![Root::new(1, 0x1566)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    comp.advance_frame(2, &mut world).unwrap();
    assert_eq!(
        world.last_swept_visible,
        Some(true),
        "0x1566:20 TrackTargets_19 has m_32AFE9AA=1 and must pass visible=true to swept_tracked_targets"
    );
    assert_eq!(
        comp.snapshot().unwrap().instances[&1].variables.get(&11),
        Some(&Value::Integer(1)),
        "live enemy count must appear in 0x1566 var[11] without 48ms lag"
    );

    // Owner dies (body_eye_position returns None): 1566:20 must clear targets
    // cleanly without faulting with UnavailableBodyEyePosition.
    world.dead = true;
    comp.set_owner_dead(true);
    for frame in 3..=10u32 {
        comp.advance_frame(frame, &mut world).unwrap();
    }
    let snap = comp.snapshot().unwrap();
    assert!(
        snap.diagnostics.is_empty(),
        "Adaptive Shield must not emit UnavailableBodyEyePosition on owner death: {:?}",
        snap.diagnostics
    );
    assert_eq!(
        snap.instances[&1].variables.get(&11),
        Some(&Value::Integer(0)),
        "var[11] target count must clear to 0 when owner dies"
    );
}

