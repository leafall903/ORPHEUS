use std::{collections::BTreeSet, fs::File, path::PathBuf};

use super::*;
use crate::{
    collision_cache::read_movement_cache,
    collision_scene::CollisionScene,
    commands::{CROUCH, JUMP},
    mover_modifiers::Operation,
};

fn swept_fixture() -> serde_json::Value {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/native-swept-displacement-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["case_id"], "native-swept-displacement.synthetic.v1");
    assert_eq!(fixture["evidence"], "synthetic-native");
    fixture
}

#[test]
fn airborne_mover_recovers_when_its_capsule_is_supported_by_the_floor() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    #[derive(serde::Deserialize)]
    struct Landing {
        vertices: [[f64; 3]; 3],
        initial_position: [f64; 3],
        descending_speed: f64,
        settle_ticks: u32,
    }

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/ground-support-v1.json"
    ))
    .unwrap();
    let case: Landing = serde_json::from_value(fixture["capsule_landing"].clone()).unwrap();
    let category = 0x18;
    let rays = TriangleIndex::new([SceneTriangle {
        vertices: case.vertices,
        mask: category,
        surface: 0,
    }])
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: case
                .vertices
                .map(|point| point.map(|axis| axis as f32))
                .to_vec(),
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: category,
                surface: 0,
            }],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let floor = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap();
    let world = Arc::new(ContactWorld::new(vec![floor]).unwrap());
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        case.initial_position,
        0,
        category,
    )
    .unwrap();
    mover.posture.begin_velocity_launch();
    mover.pose.velocity[1] = case.descending_speed;

    for frame in 1..=case.settle_ticks {
        let previous_y = mover.pose().position[1];
        mover
            .step(
                &rays,
                Command {
                    frame,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        let pose = mover.pose();
        if frame == 1 {
            assert_ne!(pose.flags & crate::mover_posture::IN_AIR, 0);
            assert!(
                mover
                    .body
                    .last_move_planes()
                    .iter()
                    .any(|plane| plane.normal[1] > 0.99)
            );
        } else {
            assert_eq!(
                pose.flags & crate::mover_posture::IN_AIR,
                0,
                "{frame}: {pose:?}"
            );
            assert_eq!(pose.velocity[1], 0.0, "{frame}: {pose:?}");
            assert!(pose.position[1] - previous_y <= 0.02, "{frame}: {pose:?}");
        }
    }
    assert!(mover.pose().position[1].abs() <= SCRIPT_STEP);
    assert!(mover.landing_recovery.is_none());
}

#[test]
fn grounded_crouch_release_waits_for_clearance_from_other_actors() {
    #[derive(serde::Deserialize)]
    struct Case {
        stand_height: f64,
        stand_radius: f64,
        crouch_height: f64,
        crouch_radius: f64,
        floor_lift: f64,
        blocker_feet: [[f64; 3]; 2],
    }
    let case: Case = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/actor-stance-clearance-v1.json"
    ))
    .unwrap();
    let settings = MoverSettings {
        stand_height: case.stand_height,
        stand_radius: case.stand_radius,
        crouch_height: case.crouch_height,
        crouch_radius: case.crouch_radius,
        stand_pogo: case.floor_lift,
        crouch_pogo: case.floor_lift,
        ..MoverSettings::default()
    };
    let ground = TriangleIndex::new([crate::collision_index::SceneTriangle {
        vertices: [[-10.0, 0.0, -10.0], [0.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        mask: 0x18,
        surface: 0,
    }])
    .unwrap();
    let geometry = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let step = |mover: &mut Mover, frame, buttons, blockers: &[CapsulePose]| {
        mover
            .step_against(
                &ground,
                Command {
                    frame,
                    buttons,
                    ..Command::default()
                },
                0.016,
                blockers,
                |_, _| {},
            )
            .unwrap();
    };
    for feet in case.blocker_feet {
        let blocker = crate::mover_ground::standing_capsule(&settings, feet);
        let mut mover = Mover::new(settings, Arc::clone(&geometry), [0.0; 3], 0, 0x18).unwrap();
        let standing = mover.contact_capsule();
        step(&mut mover, 1, CROUCH, &[]);
        assert!(mover.crouched());
        assert_eq!(mover.posture.ground(), Ground::Standing);
        let crouched = mover.contact_capsule();
        let position = mover.pose().position;
        for frame in 2..=3 {
            step(&mut mover, frame, 0, &[blocker]);
            let actual = mover.contact_capsule();
            assert!(mover.crouched(), "blocker at {feet:?}");
            assert_eq!((actual.radius, actual.top), (crouched.radius, crouched.top));
            assert_eq!(mover.pose().position, position);
            assert_eq!(mover.pose().crouch_frame, None);
            assert!(!mover.needs_owner_correction_at(frame));
        }
        step(&mut mover, 4, 0, &[]);
        let actual = mover.contact_capsule();
        assert!(!mover.crouched());
        assert_eq!((actual.radius, actual.top), (standing.radius, standing.top));
        assert_eq!(mover.pose().position, position);
        assert_eq!(mover.pose().crouch_frame, Some(4));
    }
}

#[test]
fn owner_move_takeoff_keeps_the_first_two_swept_poses() {
    use crate::{collision_index::SceneTriangle, mover_correction::CorrectionHistory};

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/native-owner-move-takeoff-v1.json"
    ))
    .unwrap();
    let dt = fixture["input"]["dt"].as_f64().unwrap();
    let speed = fixture["input"]["speed"].as_f64().unwrap();
    let target = std::array::from_fn(|i| fixture["input"]["target"][i].as_f64().unwrap());
    let minimum_y = fixture["expected"]["minimum_second_feet_y"]
        .as_f64()
        .unwrap();
    let sample_bits = fixture["expected"]["rising_airborne_sample_bits"]
        .as_u64()
        .unwrap();
    let rays = TriangleIndex::new([SceneTriangle {
        vertices: [[-10.0, 0.0, -10.0], [0.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        mask: 0x18,
        surface: 0,
    }])
    .unwrap();
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(vec![]).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let key = MoveToKey {
        instance: 1,
        raw: 0,
        activation: 1,
        start_ms: 0,
    };
    mover.set_owner_move(Some((key, target, speed)));
    let mut history = CorrectionHistory::new(1, 1);
    let mut observed = Vec::new();
    for frame in 1..=2 {
        mover
            .step(
                &rays,
                Command {
                    frame,
                    ..Command::default()
                },
                dt,
                |_, _| {},
            )
            .unwrap();
        let pose = mover.pose();
        let probe = mover.last_ground_probe.unwrap();
        assert!(mover.scripted_motion_at(frame));
        history.swept_motion(frame, 16_000);
        assert!(history.record(pose));
        let correction = history.candidate(frame, true).unwrap().pose();
        assert_eq!(correction.position, pose.position);
        assert_eq!(correction.velocity, pose.velocity);
        assert_eq!(correction.flags, pose.flags);
        let sample = sample_movement_flags(&pose).unwrap();
        eprintln!(
            "frame={frame} pre_support={:?} feet={:?} velocity={:?} flags={:#x} sample={sample:#x}",
            probe.hit, pose.position, pose.velocity, pose.flags
        );
        observed.push((probe.hit, pose, sample));
    }
    assert!(
        observed[0].0.is_some(),
        "the cast begins with real floor support"
    );
    assert!(
        observed[1].1.position[1] > minimum_y,
        "the second sweep must not reseat on the old floor"
    );
    assert!(
        observed
            .iter()
            .all(|(_, _, sample)| u64::from(sample & 7) == sample_bits),
        "both committed poses are rising and airborne"
    );
    assert!(observed[1].0.is_none());
}

#[test]
fn owner_move_up_a_supported_slope_stays_standing() {
    use crate::collision_index::SceneTriangle;

    let rays = TriangleIndex::new([SceneTriangle {
        vertices: [[-10.0, -5.0, -10.0], [0.0, 0.0, 10.0], [10.0, 5.0, -10.0]],
        mask: 0x18,
        surface: 0,
    }])
    .unwrap();
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(vec![]).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let key = MoveToKey {
        instance: 1,
        raw: 0,
        activation: 1,
        start_ms: 0,
    };
    mover.set_owner_move(Some((key, [4.0, 2.0, 0.0], 20.0)));
    for frame in 1..=2 {
        mover
            .step(
                &rays,
                Command {
                    frame,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        assert!(mover.last_ground_probe.unwrap().grounded);
        let pose = mover.pose();
        assert!(pose.velocity[1] > 0.0);
        assert!((pose.position[1] - pose.position[0] * 0.5).abs() <= SCRIPT_STEP);
        assert_eq!(sample_movement_flags(&pose).unwrap() & 7, 6);
    }
}

#[test]
fn owner_move_supported_arrival_only_retires_forward_drive() {
    use crate::collision_index::SceneTriangle;

    // Reduced replay of the last 104319 cast: the final pose of a
    // diagonal upward drive reaching the height of a walkable shelf.
    let start = [31.10546875, 12.328125, 15.21875];
    let target = [30.985521803373274, 12.500020027160645, 15.357037517438323];
    for (surface, buttons, initial_y, should_settle) in [
        (0, 0, 0.0, true),
        (0, 0, 4.0, true),
        (0, 0, -4.0, true),
        (1, 0, 0.0, false),
        (0, JUMP, 0.0, false),
    ] {
        let rays = TriangleIndex::new([SceneTriangle {
            vertices: [[27.0, 12.5, 14.0], [31.02, 12.5, 20.0], [31.02, 12.5, 14.0]],
            mask: 0x18,
            surface,
        }])
        .unwrap();
        let mut mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            start,
            0,
            0x18,
        )
        .unwrap();
        mover.pose.velocity[1] = initial_y;
        let key = MoveToKey {
            instance: 8,
            raw: 5,
            activation: 1,
            start_ms: 0,
        };
        mover.set_owner_move(Some((key, target, 20.0)));
        mover
            .step(
                &rays,
                Command {
                    frame: 1,
                    buttons,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        assert_eq!(
            mover.owner_move_result(1),
            Some((key, MoveOutcome::Arrived))
        );
        let terminal = mover.pose();
        mover.set_owner_move(None);
        mover
            .step(
                &rays,
                Command {
                    frame: 2,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        if should_settle {
            assert_eq!(
                terminal.velocity, [0.0; 3],
                "the arrival sweep consists entirely of drive motion"
            );
            assert_eq!(
                mover.pose().position,
                terminal.position,
                "the first free pose must stay on the shelf"
            );
        } else {
            assert!(
                terminal.velocity[1] > 10.0,
                "unsupported or jump poses retain their drive carry"
            );
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range movement cache"]
fn practice_range_owner_move_replays_last_promoted_arrival() {
    let root = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let cache = read_movement_cache(File::open(root.join("collision/0688.col")).unwrap()).unwrap();
    let ids = BTreeSet::new();
    let scene = CollisionScene::movement_probe(&cache, &ids).unwrap();
    let world = Arc::new(ContactWorld::from_movement_cache(cache, &ids).unwrap());
    let target = [30.985521803373274, 12.500020027160645, 15.357037517438323];
    let key = MoveToKey {
        instance: 8,
        raw: 5,
        activation: 1,
        start_ms: 0,
    };
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [38.00390625, 2.4716796875, 7.30859375],
        -7501,
        0x18,
    )
    .unwrap();
    mover.pose.velocity = [0.0, -4.0634765625, 0.0];
    mover.set_owner_move(Some((key, target, 20.0)));
    let mut arrival = None;
    for frame in 1..=90 {
        mover
            .step(
                scene.triangles(),
                Command {
                    frame,
                    yaw: -7501,
                    pitch: -7047,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        if let Some((_, outcome)) = mover.owner_move_result(frame) {
            assert_eq!(
                outcome,
                MoveOutcome::Arrived,
                "frame {frame}, pose {:?}",
                mover.pose()
            );
            arrival = Some(frame);
            break;
        }
    }
    let frame = arrival.expect("drive must reach the live target");
    let at = mover.pose();
    mover.set_owner_move(None);
    for frame in frame + 1..=frame + 60 {
        mover
            .step(
                scene.triangles(),
                Command {
                    frame,
                    yaw: -7501,
                    pitch: -7047,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
    }
    let settled = mover.pose();
    println!(
        "terminal frame={frame} feet={:?} velocity={:?}; settled feet={:?} velocity={:?}",
        at.position, at.velocity, settled.position, settled.velocity
    );
    assert!(
        distance(at.velocity) <= SCRIPT_STEP,
        "drive carry at arrival: {:?}",
        at.velocity
    );
    assert!(distance(std::array::from_fn(|i| settled.position[i] - at.position[i])) <= SCRIPT_STEP);
    assert_eq!(settled.velocity, [0.0; 3]);
    assert_eq!(mover.posture.ground(), Ground::Standing);
}

#[test]
fn swept_displacement_waits_for_one_actual_pose_and_first_pending_request_wins() {
    let fixture = swept_fixture();
    let input = &fixture["input"];
    let due: u32 = input["due_frame"].as_u64().unwrap().try_into().unwrap();
    let delta: [f64; 3] = serde_json::from_value(input["displacement"].clone()).unwrap();
    let displacement = SweptDisplacement::new(delta).unwrap();
    let second = SweptDisplacement::new(
        serde_json::from_value(input["rejected_second_displacement"].clone()).unwrap(),
    )
    .unwrap();
    let rays = TriangleIndex::new([]).unwrap();
    let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let make = || {
        Mover::new(
            MoverSettings {
                gravity_scale: 0.0,
                ..MoverSettings::default()
            },
            Arc::clone(&world),
            [0.0; 3],
            0,
            0x18,
        )
        .unwrap()
    };
    let mut moved = make();
    let mut reference = make();
    let velocity = serde_json::from_value(input["velocity"].clone()).unwrap();
    moved.pose.velocity = velocity;
    reference.pose.velocity = velocity;
    assert!(moved.queue_swept_displacement(due, displacement));
    assert!(moved.has_pending_script_motion());
    for frame in 1..=due + 2 {
        let command = Command {
            frame,
            ..Command::default()
        };
        if frame == due {
            let mut pending = moved.pending_poses(command);
            assert_eq!(
                moved
                    .step_pending(&rays, &mut pending, 0.016, 0, Vec::new, |_, _| {})
                    .unwrap(),
                0
            );
            assert!(moved.has_pending_script_motion());
            assert!(!moved.scripted_motion_at(frame));
        }
        if frame == due + 1 {
            assert!(moved.queue_swept_displacement(frame, second));
            moved.clear_pending_script_motion();
            assert!(!moved.has_pending_script_motion());
            assert!(moved.scripted_motion_at(due));
            assert!(!moved.scripted_motion_at(frame));
        }
        moved.step(&rays, command, 0.016, |_, _| {}).unwrap();
        reference.step(&rays, command, 0.016, |_, _| {}).unwrap();
        let expected = if frame >= due { delta } else { [0.0; 3] };
        assert_eq!(
            moved.pose.position,
            std::array::from_fn(|axis| reference.pose.position[axis] + expected[axis])
        );
        assert_eq!(moved.pose.velocity, reference.pose.velocity);
        assert_eq!(moved.pose.flags, reference.pose.flags);
        assert_eq!(moved.pose.frame, reference.pose.frame);
        assert_eq!(moved.has_pending_script_motion(), frame < due);
        assert_eq!(moved.scripted_motion_at(frame), frame == due);
    }
}

#[test]
fn two_same_frame_scripted_motions_execute_in_fifo_order() {
    let rays = TriangleIndex::new([]).unwrap();
    let mut mover = Mover::new(
        MoverSettings {
            gravity_scale: 0.0,
            ..MoverSettings::default()
        },
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let first = SweptDisplacement::new([1.5, 0.0, 0.0]).unwrap();
    let second = SweptDisplacement::new([0.0, 0.0, 2.5]).unwrap();
    assert!(mover.queue_swept_displacement(3, first));
    assert!(mover.queue_swept_displacement(3, second));
    assert!(mover.has_pending_script_motion());
    mover
        .step(
            &rays,
            Command {
                frame: 3,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(!mover.has_pending_script_motion());
    assert!(mover.scripted_motion_at(3));
    assert!((mover.pose.position[0] - 1.5).abs() < 1e-6);
    assert!((mover.pose.position[2] - 2.5).abs() < 1e-6);
}

#[test]
fn swept_displacement_marker_excludes_rounded_and_canceled_requests() {
    let rays = TriangleIndex::new([]).unwrap();
    let mut mover = Mover::new(
        MoverSettings {
            gravity_scale: 0.0,
            ..MoverSettings::default()
        },
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let tiny = SweptDisplacement::new([0.000_001, 0.0, 0.0]).unwrap();
    assert!(mover.queue_swept_displacement(1, tiny));
    mover
        .step(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(mover.pose.position[0], 0.0);
    assert!(!mover.has_pending_script_motion());
    assert!(!mover.scripted_motion_at(1));
    assert!(mover.queue_swept_displacement(2, SweptDisplacement::new([2.0, 0.0, 0.0]).unwrap()));
    mover.clear_pending_script_motion();
    mover
        .step(
            &rays,
            Command {
                frame: 2,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(mover.pose.position[0], 0.0);
    assert!(!mover.has_pending_script_motion());
    assert!(!mover.scripted_motion_at(2));
}

#[test]
fn posed_batches_sample_actor_capsules_without_empty_or_zero_budget_work() {
    let fixture = swept_fixture();
    let input = &fixture["input"];
    let due: u32 = input["due_frame"].as_u64().unwrap().try_into().unwrap();
    let settings = MoverSettings {
        gravity_scale: 0.0,
        stand_height: input["stand_height"].as_f64().unwrap(),
        stand_radius: input["stand_radius"].as_f64().unwrap(),
        ..MoverSettings::default()
    };
    let blocker = crate::mover_ground::standing_capsule(
        &settings,
        serde_json::from_value(input["actor_feet"].clone()).unwrap(),
    );
    let displacement =
        SweptDisplacement::new(serde_json::from_value(input["wall_displacement"].clone()).unwrap())
            .unwrap();
    let rays = TriangleIndex::new([]).unwrap();
    let mut mover = Mover::new(
        settings,
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    assert!(mover.queue_swept_displacement(due, displacement));
    let mut samples = 0;
    for frame in 1..=due + 1 {
        let command = Command {
            frame,
            ..Command::default()
        };
        let mut pending = mover.pending_poses(command);
        if frame == due {
            mover
                .step_pending(
                    &rays,
                    &mut pending,
                    0.016,
                    0,
                    || {
                        samples += 1;
                        vec![blocker]
                    },
                    |_, _| {},
                )
                .unwrap();
            assert_eq!(samples, frame - 1);
        }
        mover
            .step_pending(
                &rays,
                &mut pending,
                0.016,
                usize::MAX,
                || {
                    samples += 1;
                    vec![blocker]
                },
                |_, _| {},
            )
            .unwrap();
        assert_eq!(samples, frame);
        assert_eq!(mover.scripted_motion_at(frame), frame == due);
    }
    assert!(mover.pose.position[2] > fixture["expected"]["wall_min_z"].as_f64().unwrap());
    assert!(mover.pose.position[2] < fixture["expected"]["wall_max_z"].as_f64().unwrap());
    assert_eq!(mover.contact_capsule(), mover.body.capsule_pose());
    assert!(!mover.has_pending_script_motion());
    let before = mover.pose.position;
    assert!(mover.queue_swept_displacement(due + 2, displacement));
    mover.clear_pending_script_motion();
    let mut pending = mover.pending_poses(Command {
        frame: due + 2,
        ..Command::default()
    });
    mover
        .step_pending(
            &rays,
            &mut pending,
            0.016,
            usize::MAX,
            || {
                samples += 1;
                vec![blocker]
            },
            |_, _| {},
        )
        .unwrap();
    assert_eq!(mover.pose.position, before);
    assert_eq!(samples, due + 2);
    mover
        .step_pending(
            &rays,
            &mut pending,
            0.016,
            usize::MAX,
            || -> Vec<CapsulePose> { panic!("exhausted poses must not sample actor capsules") },
            |_, _| {},
        )
        .unwrap();
}

#[test]
fn regular_momentum_uses_one_actor_snapshot_for_all_recovered_poses() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/native-regular-actor-contact-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(
        fixture["case_id"],
        "native-regular-actor-contact.synthetic.v1"
    );
    assert_eq!(fixture["evidence"], "synthetic-native");
    let input = &fixture["input"];
    let warmup_frame: u32 = input["warmup_frame"].as_u64().unwrap().try_into().unwrap();
    let final_frame: u32 = input["final_frame"].as_u64().unwrap().try_into().unwrap();
    let dt = input["dt"].as_f64().unwrap();
    let settings = MoverSettings {
        gravity_scale: 0.0,
        decel_air_per_speed: 0.0,
        stand_height: input["stand_height"].as_f64().unwrap(),
        stand_radius: input["stand_radius"].as_f64().unwrap(),
        ..MoverSettings::default()
    };
    let blocker = crate::mover_ground::standing_capsule(
        &settings,
        serde_json::from_value(input["actor_feet"].clone()).unwrap(),
    );
    let rays = TriangleIndex::new([]).unwrap();
    let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let make = || Mover::new(settings, Arc::clone(&world), [0.0; 3], 0, 0x18).unwrap();
    let mut blocked = make();
    let mut free = make();
    for mover in [&mut blocked, &mut free] {
        mover
            .step(
                &rays,
                Command {
                    frame: warmup_frame,
                    ..Command::default()
                },
                dt,
                |_, _| {},
            )
            .unwrap();
        mover.pose.velocity = serde_json::from_value(input["velocity"].clone()).unwrap();
    }
    let command = Command {
        frame: final_frame,
        ..Command::default()
    };
    let mut pending = blocked.pending_poses(command);
    assert_eq!(
        pending.len(),
        fixture["expected"]["posed_frames"].as_u64().unwrap() as usize
    );
    blocked
        .step_pending(
            &rays,
            &mut pending,
            dt,
            0,
            || -> Vec<CapsulePose> { panic!("zero pose budget must not sample actors") },
            |_, _| {},
        )
        .unwrap();
    let mut samples = 0;
    let mut posed = 0;
    blocked
        .step_pending(
            &rays,
            &mut pending,
            dt,
            usize::MAX,
            || {
                samples += 1;
                vec![blocker]
            },
            |mover, command| {
                posed += 1;
                assert!(
                    mover.pose.position[2] < fixture["expected"]["maximum_z"].as_f64().unwrap()
                );
                assert!(!mover.scripted_motion_at(command.frame));
            },
        )
        .unwrap();
    free.step(&rays, command, dt, |_, _| {}).unwrap();
    assert_eq!(
        samples,
        fixture["expected"]["sample_count"].as_u64().unwrap()
    );
    assert_eq!(posed, fixture["expected"]["posed_frames"].as_u64().unwrap());
    assert!(blocked.pose.position[2] > fixture["expected"]["minimum_z"].as_f64().unwrap());
    assert!(free.pose.position[2] > fixture["expected"]["maximum_z"].as_f64().unwrap());
    assert!(!blocked.has_pending_script_motion());
}

fn swept_wall_world(input: &serde_json::Value, category: u16) -> Arc<ContactWorld> {
    use crate::{
        collision_cache::{Mesh, Triangle},
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let wall = Mesh {
        vertices: serde_json::from_value(input["wall_vertices"].clone()).unwrap(),
        triangles: input["wall_triangles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|corners| Triangle {
                corners: serde_json::from_value(corners.clone()).unwrap(),
                wings: [-1; 3],
                mask: category,
                surface: 0,
            })
            .collect(),
    };
    let mesh = ContactMesh::new(wall, [1.0; 3], u16::MAX).unwrap();
    let shape = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap();
    Arc::new(ContactWorld::new(vec![shape]).unwrap())
}

#[test]
fn scripted_relocation_and_teleport_require_a_clear_destination() {
    let fixture = swept_fixture();
    let input = &fixture["input"];
    let category = u16::try_from(input["category"].as_u64().unwrap()).unwrap();
    let settings = MoverSettings {
        gravity_scale: 0.0,
        stand_height: input["stand_height"].as_f64().unwrap(),
        stand_radius: input["stand_radius"].as_f64().unwrap(),
        ..MoverSettings::default()
    };
    let destination = serde_json::from_value(input["wall_displacement"].clone()).unwrap();
    let blocker = crate::mover_ground::standing_capsule(&settings, destination);
    let relocation = Relocation::new(destination).unwrap();
    let rays = TriangleIndex::new([]).unwrap();
    for motion in [
        ScriptedMotion::Relocate(relocation),
        ScriptedMotion::Teleport(relocation),
    ] {
        let mut mover = Mover::new(
            settings,
            swept_wall_world(input, category),
            [0.0; 3],
            0,
            category,
        )
        .unwrap();
        assert!(mover.queue_scripted_motion(2, motion));
        assert!(mover.queue_swept_displacement(3, SweptDisplacement::new(destination).unwrap()));
        mover.clear_pending_script_motion();
        assert!(mover.queue_scripted_motion(2, motion));
        for frame in 1..=4 {
            if frame == 3 {
                assert!(mover.queue_scripted_motion(frame, motion));
            }
            let blockers = if frame < 3 {
                std::slice::from_ref(&blocker)
            } else {
                &[]
            };
            mover
                .step_against(
                    &rays,
                    Command {
                        frame,
                        ..Command::default()
                    },
                    0.016,
                    blockers,
                    |_, _| {},
                )
                .unwrap();
            assert_eq!(mover.has_pending_script_motion(), frame == 1);
            assert_eq!(mover.scripted_motion_at(frame), frame == 3);
            assert_eq!(
                mover.pose.flags & crate::mover_posture::TELEPORTED != 0,
                frame >= 3 && matches!(motion, ScriptedMotion::Teleport(_))
            );
            assert_eq!(
                mover.pose.position,
                if frame < 3 { [0.0; 3] } else { destination }
            );
        }
    }
}

#[test]
fn elevated_hostile_capsule_does_not_push_the_owner_into_a_neighbor() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/hostile-capsule-glance-v1.json"
    ))
    .unwrap();
    let input = &fixture["vertical_clearance"];
    let feet = |key: &str| serde_json::from_value::<[f64; 3]>(input[key].clone()).unwrap();
    let settings = MoverSettings {
        gravity_scale: 0.0,
        stand_radius: 0.5,
        stand_height: 2.0,
        stand_pogo: 0.5,
        ..MoverSettings::default()
    };
    let geometry = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let rays = TriangleIndex::new([]).unwrap();
    let elevated = crate::mover_ground::standing_capsule(&settings, feet("elevated"));
    let neighbor = crate::mover_ground::standing_capsule(&settings, feet("neighbor"));
    for blockers in [[elevated, neighbor], [neighbor, elevated]] {
        let mut owner = Mover::new(settings, Arc::clone(&geometry), [0.0; 3], 0, 0x18).unwrap();
        assert!(elevated.bounds().low[1] > owner.contact_capsule().bounds().high[1]);
        let command = Command {
            frame: 1,
            ..Command::default()
        };
        owner
            .step_against(&rays, command, 0.016, &blockers, |_, _| {})
            .unwrap();
        assert_eq!(owner.pose().position, [0.0; 3]);
        assert!(!owner.needs_owner_correction_at(command.frame));
    }

    let support = crate::mover_ground::standing_capsule(&settings, [0.0; 3]);
    let crown = f64::from(support.bounds().high[1]);
    let mut owner =
        Mover::new(settings, Arc::clone(&geometry), [0.0, crown, 0.0], 0, 0x18).unwrap();
    owner
        .step_against(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            &[support],
            |_, _| {},
        )
        .unwrap();
    assert_eq!(owner.pose().position, [0.0, crown, 0.0]);
    assert!(!owner.needs_owner_correction_at(1));

    // When actually contacting the actor capsule (within pogo clearance), real
    // CharacterBody contact flags owner correction.
    let mut touching = Mover::new(
        settings,
        geometry,
        [0.0, crown - settings.stand_pogo, 0.0],
        0,
        0x18,
    )
    .unwrap();
    touching
        .step_against(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            &[support],
            |_, _| {},
        )
        .unwrap();
    assert!(touching.needs_owner_correction_at(1));
}

#[test]
fn repeated_hostile_contact_holds_the_boundary_and_allows_a_glance() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/hostile-capsule-glance-v1.json"
    ))
    .unwrap();
    let input = &fixture["held_contact"];
    let dt = input["step_seconds"].as_f64().unwrap();
    let tolerance = input["tolerance"].as_f64().unwrap();
    let actor_feet: [f64; 3] = serde_json::from_value(input["actor_feet"].clone()).unwrap();
    let speed = input["normal_speed"].as_f64().unwrap();
    let tangent = input["tangent_speed"].as_f64().unwrap();
    let head_on = u32::try_from(input["head_on_frames"].as_u64().unwrap()).unwrap();
    let glance = u32::try_from(input["glance_frames"].as_u64().unwrap()).unwrap();
    let settings = MoverSettings {
        gravity_scale: 0.0,
        decel_air_base: 0.0,
        decel_air_per_speed: 0.0,
        ..MoverSettings::default()
    };
    let actor = crate::mover_ground::standing_capsule(&settings, actor_feet);
    let rays = TriangleIndex::new([]).unwrap();
    let mut mover = Mover::new(
        settings,
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let combined_radius = f64::from(mover.contact_capsule().radius + actor.radius);
    let mut previous = 0.0;
    for frame in 1..=head_on + glance {
        let vn = if frame <= head_on { 0.0 } else { tangent };
        mover.queue_velocity_change(frame, VelocityChange::SetVelocity([vn, 0.0, speed]));
        mover
            .step_against(
                &rays,
                Command {
                    frame,
                    ..Command::default()
                },
                dt,
                &[actor],
                |_, _| {},
            )
            .unwrap();
        let [x, _, z] = mover.pose().position;
        let distance = (x - actor_feet[0]).hypot(z - actor_feet[2]);
        assert!(
            distance >= combined_radius - tolerance,
            "frame {frame} separation {distance}"
        );
        if frame <= head_on {
            assert!(
                z >= previous - tolerance,
                "frame {frame} moved back {previous} to {z}"
            );
        }
        if frame == head_on {
            assert!(
                distance <= combined_radius + 0.02,
                "stopped short: {distance}"
            );
        }
        previous = z;
    }
    assert!(mover.pose().position[0] > 0.1);
}

#[test]
fn elevated_actor_with_clearance_does_not_push_the_owner_sideways() {
    let rays = TriangleIndex::new([]).unwrap();
    let settings = MoverSettings {
        gravity_scale: 0.0,
        ..MoverSettings::default()
    };
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/movement-contact-participation-v1.json"
    ))
    .unwrap();
    let case = &fixture["input"]["elevated_enemy_capsules"];
    let feet: [f64; 3] = serde_json::from_value(case["owner_feet"].clone()).unwrap();
    let origins: Vec<[f32; 3]> = serde_json::from_value(case["blocker_origins"].clone()).unwrap();
    let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    for position in origins {
        let mut owner = Mover::new(settings, Arc::clone(&world), feet, 0, 0x18).unwrap();
        let pose = owner.contact_capsule();
        let blocker = CapsulePose { position, ..pose };
        assert!(
            crate::contact_round::capsule_capsule(pose.world_capsule(), blocker.world_capsule())
                .points()
                .is_empty()
        );
        owner
            .step_against(
                &rays,
                Command {
                    frame: 1,
                    ..Default::default()
                },
                0.016,
                &[blocker],
                |_, _| {},
            )
            .unwrap();
        assert_eq!(owner.pose().position[0], feet[0], "blocker {position:?}");
        assert!(!owner.needs_owner_correction_at(1));
    }
}

#[test]
fn effective_character_collision_controls_sweeps_and_regular_motion() {
    let fixture = swept_fixture();
    let input = &fixture["input"];
    let category: u16 = input["category"].as_u64().unwrap().try_into().unwrap();
    let settings = MoverSettings {
        gravity_scale: 0.0,
        decel_air_base: 0.0,
        decel_air_per_speed: 0.0,
        stand_height: input["stand_height"].as_f64().unwrap(),
        stand_radius: input["stand_radius"].as_f64().unwrap(),
        ..MoverSettings::default()
    };
    let world = swept_wall_world(input, category);
    let rays = TriangleIndex::new([]).unwrap();
    let wall_z = fixture["expected"]["wall_max_z"].as_f64().unwrap();
    let actor_z = wall_z / 2.0;
    let blocker = crate::mover_ground::standing_capsule(&settings, [0.0, 0.0, actor_z]);
    let delta = [0.0, 0.0, wall_z * 2.0];
    let dt = 0.25;
    let collision_disabled = BTreeMap::from([(
        ModifierKey {
            instance: 1,
            state: 1,
            slot: 0,
        },
        Modifier {
            index: crate::mover_modifiers::COLLISION,
            operation: Operation::Set,
            value: 0.0,
            priority: 0.0,
        },
    )]);

    for swept in [false, true] {
        let mut mover = Mover::new(settings, Arc::clone(&world), [0.0; 3], 0, category).unwrap();
        let start = mover.body.position();
        for (frame, collides) in [(1, true), (2, false), (3, true)] {
            // Reset position to exercise each interval against the same
            // blockers while keeping the real command and modifier clocks.
            mover.pose.position = [0.0; 3];
            mover.body = mover.body.fresh_at(start);
            mover.pose.velocity = [0.0; 3];
            if swept {
                assert!(
                    mover.queue_swept_displacement(frame, SweptDisplacement::new(delta).unwrap())
                );
            } else {
                mover.queue_velocity_change(
                    frame,
                    VelocityChange::Delta(delta.map(|axis| axis / dt)),
                );
            }
            mover
                .step_against(
                    &rays,
                    Command {
                        frame,
                        ..Command::default()
                    },
                    dt,
                    &[blocker],
                    |_, _| {},
                )
                .unwrap();
            let z = mover.pose.position[2];
            let range = if collides {
                0.0..actor_z
            } else {
                actor_z..wall_z
            };
            assert!(
                range.contains(&z) && z > range.start,
                "frame {frame}, swept {swept}, z {z}"
            );
            assert_eq!(mover.scripted_motion_at(frame), swept);
            if frame == 1 {
                mover.track_modifiers(frame, &collision_disabled);
            } else if frame == 2 {
                mover.track_modifiers(frame, &BTreeMap::new());
            }
        }
    }
}

#[test]
fn swept_displacement_uses_the_existing_capsule_without_clipping_velocity() {
    let fixture = swept_fixture();
    let input = &fixture["input"];
    let category: u16 = input["category"].as_u64().unwrap().try_into().unwrap();
    let mut mover = Mover::new(
        MoverSettings {
            stand_height: input["stand_height"].as_f64().unwrap(),
            stand_radius: input["stand_radius"].as_f64().unwrap(),
            ..MoverSettings::default()
        },
        swept_wall_world(input, category),
        [0.0; 3],
        8192,
        category,
    )
    .unwrap();
    mover.pose.velocity = serde_json::from_value(input["velocity"].clone()).unwrap();
    mover.pose.pitch = -2048;
    let before = mover.pose();
    let displacement =
        SweptDisplacement::new(serde_json::from_value(input["wall_displacement"].clone()).unwrap())
            .unwrap();
    mover
        .apply_swept_displacement(displacement, 0.016, &[])
        .unwrap();
    let after = mover.pose();
    assert!(after.position[2] > fixture["expected"]["wall_min_z"].as_f64().unwrap());
    assert!(after.position[2] < fixture["expected"]["wall_max_z"].as_f64().unwrap());
    assert_eq!(after.velocity, before.velocity);
    assert_eq!(
        (after.yaw, after.pitch, after.flags),
        (before.yaw, before.pitch, before.flags)
    );
    let lift = pogo(&mover.base, mover.posture.crouched()) as f32 + mover.posture.spring_offset();
    assert_eq!(
        mover.body.position(),
        [
            after.position[0] as f32,
            (after.position[1] + f64::from(lift)) as f32,
            after.position[2] as f32,
        ]
    );
    mover
        .apply_swept_displacement(displacement, 0.016, &[])
        .unwrap();
    let tolerance = fixture["expected"]["repeated_block_tolerance"]
        .as_f64()
        .unwrap();
    assert!((mover.pose.position[2] - after.position[2]).abs() <= tolerance);
    assert_eq!(mover.pose.velocity, before.velocity);
}

#[test]
fn velocity_changes_are_ordered_once_and_wait_for_their_pose() {
    let rays = TriangleIndex::new([]).unwrap();
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let mut reference = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    for frame in 1..=4 {
        let command = Command {
            frame,
            ..Default::default()
        };
        if frame == 3 {
            reference.pose.velocity[0] = 3.0;
            reference.pose.velocity[2] = 4.0;
        }
        mover
            .step(&rays, command, 0.016, |mover, command| {
                if command.frame == 1 {
                    mover.queue_velocity_change(3, VelocityChange::Delta([6.0, 0.0, 8.0]));
                    mover.queue_velocity_change(3, VelocityChange::HorizontalCap(5.0));
                    mover.queue_velocity_change(3, VelocityChange::Delta([f64::NAN, 0.0, 0.0]));
                }
            })
            .unwrap();
        reference.step(&rays, command, 0.016, |_, _| {}).unwrap();
        assert_eq!(mover.pose(), reference.pose());
    }
    assert!(mover.velocity_changes.is_empty());
    let mut velocity = [6.0, 7.0, 8.0];
    VelocityChange::HorizontalCap(5.0).apply_with_jump(&mut velocity, 6.0);
    assert_eq!(velocity, [3.0, 7.0, 4.0]);
    assert!(!VelocityChange::HorizontalCap(-1.0).valid());
}

#[test]
fn vertical_impulse_leaves_supported_ground_at_the_due_pose() {
    use crate::collision_index::SceneTriangle;

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/script-vertical-velocity-impulse-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let change = VelocityChange::VerticalImpulse {
        vertical: input["vertical_reset"].as_f64().unwrap(),
        delta: serde_json::from_value(input["delta"].clone()).unwrap(),
    };
    let mut velocity: [f64; 3] = serde_json::from_value(input["prior_velocity"].clone()).unwrap();
    let before_physics: [f64; 3] =
        serde_json::from_value(expected["velocity_before_ground_and_gravity"].clone()).unwrap();
    assert!(change.valid());
    assert!(change.apply_with_jump(&mut velocity, 6.0));
    assert_eq!(velocity, before_physics);

    let extreme = f64::from(f32::MAX);
    let overflow = VelocityChange::VerticalImpulse {
        vertical: 2.0,
        delta: [extreme, 8.0, 1.0],
    };
    velocity = [extreme, -4.0, -1.5];
    assert!(overflow.valid());
    assert!(!overflow.apply_with_jump(&mut velocity, 6.0));
    assert_eq!(velocity, [extreme, -4.0, -1.5]);

    let rays = TriangleIndex::new([SceneTriangle {
        vertices: [[-10.0, 0.0, -10.0], [0.0, 0.0, 20.0], [10.0, 0.0, -10.0]],
        mask: 0x18,
        surface: 0,
    }])
    .unwrap();
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let source = input["frame"].as_u64().unwrap() as u32;
    let due = expected["apply_frame"].as_u64().unwrap() as u32;
    mover.queue_velocity_change(due, change);
    let mut step = |frame| {
        mover
            .step(
                &rays,
                Command {
                    frame,
                    ..Default::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        mover.pose()
    };
    let grounded = step(source);
    assert_eq!(grounded.flags & IN_AIR, 0);
    let lifted = step(due);
    assert_ne!(lifted.flags & IN_AIR, 0);
    assert!(lifted.position[1] > grounded.position[1]);
    assert!(lifted.velocity[1] > 0.0);
    let next = step(due + 1);
    assert!(next.position[1] > lifted.position[1]);
    assert!(next.velocity[1] < lifted.velocity[1]);
    assert!(mover.velocity_changes.is_empty());
}

#[test]
fn directional_modifier_changes_live_motion_without_changing_input_records() {
    let rays = TriangleIndex::new([]).unwrap();
    let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let make_mover = || {
        Mover::new(
            MoverSettings::default(),
            Arc::clone(&world),
            [0.0; 3],
            0,
            0x18,
        )
        .unwrap()
    };
    let mut modified = make_mover();
    let mut reference = make_mover();
    modified.track_modifiers(
        0,
        &BTreeMap::from([(
            ModifierKey {
                instance: 1,
                state: 1,
                slot: 0,
            },
            Modifier {
                index: 17,
                operation: Operation::Multiply,
                value: 0.5,
                priority: 0.0,
            },
        )]),
    );
    for frame in 1..=20 {
        let mut command = Command {
            frame,
            forward: 126,
            ..Command::default()
        };
        modified.step(&rays, command, 0.016, |_, _| {}).unwrap();
        command.forward = 63;
        reference.step(&rays, command, 0.016, |_, _| {}).unwrap();
        assert_eq!(modified.pose().position, reference.pose().position);
        assert_eq!(modified.pose().velocity, reference.pose().velocity);
        assert_eq!(modified.pose().throttles, [0, 126]);
        assert_eq!(modified.pose().input_throttles, [0, 126]);
    }
    assert!(modified.pose().position[2] > 0.0);
}

#[test]
fn owner_movement_sample_covers_fresh_and_live_poses() {
    let mut pose = Movement::default();
    assert_eq!(sample_movement_flags(&pose), Some(1 << 1));

    pose.frame = Some(20);
    assert_eq!(sample_movement_flags(&pose), Some(1 << 1));
    pose.flags = CROUCHED | NOT_GROUND_UNDER;
    assert_eq!(
        sample_movement_flags(&pose),
        Some((1 << 1) | (1 << 6) | (1 << 9))
    );
    pose.flags = JUMPED;
    pose.velocity = [0.0, 2.0, 0.0];
    pose.throttles = [0, -127];
    assert_eq!(
        sample_movement_flags(&pose),
        Some(1 | (1 << 2) | (1 << 4) | (1 << 5) | (1 << 11))
    );
    pose.flags = 0x800000;
    pose.velocity[1] = -2.0;
    pose.throttles = [0; 2];
    assert_eq!(sample_movement_flags(&pose), Some(1 | (1 << 3) | (1 << 4)));
    pose.flags |= 0x80;
    assert_eq!(sample_movement_flags(&pose), None);
}

#[test]
fn scripted_drive_endings_follow_the_reference_threshold_rule() {
    // Reviewer (1) + (3) on the mover alone. The production loop feeds
    // the drive from the live state each pose (`stage_scripted_motion`)
    // and drops it once a terminal was consumed; the mover itself keeps
    // no self-clearing state. Rules mirrored from `_move_to`
    // (mover.py:215, 942-946, 1502-1536): a pose that keeps closing the
    // line — a graze along a face included — keeps the drive, only a
    // pose that closes less than half a quantisation ends it (Blocked,
    // routed and plug-tested in `move_to.rs`), arrival within the
    // quantisation ends it (Arrived), and a drive too slow to cover one
    // quantisation this pose is dropped without an ending, velocity
    // zeroed. The reviewer's "stalled near an obstruction without
    // terminal" hypothesis is REFUTED for the graze: the old
    // `1 mm / 10 %` shortfall rule called the FIRST grazing pose
    // Blocked (measured before this rule change: every pull against
    // sloped geometry aborted at once), and the climb below now ends in
    // a single Arrived after sliding the whole face. A head-on press
    // against a single flat quad behaves fixture-dependently in this
    // port (skin creep / one-sided winding); that regime is closed on
    // the authored graph side (gate Wait / scope exit / kill) and its
    // solver-level forensics is a separate concern from the drive rule.
    use crate::{
        collision_cache::{Mesh, Triangle},
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };
    let step = MoveToKey {
        instance: 1,
        raw: 0,
        activation: 1,
        start_ms: 0,
    };
    // A 30-degree slope under the feet rising toward -y: a drive into
    // it grazes upward and reaches the destination above the edge.
    let wall = Mesh {
        vertices: vec![
            [-20.0, -10.0, 7.77],
            [-20.0, 10.0, -3.77],
            [20.0, -10.0, 7.77],
            [20.0, 10.0, -3.77],
        ],
        triangles: vec![
            Triangle {
                corners: [0, 1, 2],
                wings: [-1, 3, -1],
                mask: 0x18,
                surface: 0,
            },
            Triangle {
                corners: [3, 2, 1],
                wings: [-1, 0, -1],
                mask: 0x18,
                surface: 0,
            },
        ],
    };
    let mesh = ContactMesh::new(wall, [1.0; 3], u16::MAX).unwrap();
    let shape = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap();
    let world = Arc::new(ContactWorld::new(vec![shape]).unwrap());
    let rays = TriangleIndex::new([]).unwrap();
    let neutral = || Command {
        frame: 9,
        ..Command::default()
    };
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::clone(&world),
        [0.0, -9.4, 7.4],
        0,
        0x18,
    )
    .unwrap();
    let destination = [0.0, -6.0, 12.0];
    mover.set_owner_move(Some((step, destination, 8.0)));
    let mut endings = Vec::new();
    for _ in 0..400 {
        mover.step(&rays, neutral(), 0.025, |_, _| {}).unwrap();
        // Reviewer (1) follow-up: each moved drive pose marks the frame
        // as scripted motion for the owner's correction window.
        assert!(mover.scripted_motion_at(9));
        if let Some((_, outcome)) = mover.owner_move_result(9) {
            endings.push(outcome);
            // The live state ends; staging re-derives None from now on.
            mover.set_owner_move(None);
            break;
        }
    }
    assert_eq!(
        endings,
        vec![MoveOutcome::Arrived],
        "grazing keeps driving to the destination, pose {:?}",
        mover.pose.position
    );
    assert!(
        mover.pose.position[2] > 11.0,
        "the graze climbed over the face, pose {:?}",
        mover.pose.position
    );
    // Degenerate pose: a drive too slow to cover a quantisation step
    // drops without an ending; the driven velocity reads zero (there is
    // no fractional world-target progress kept between poses).
    let mut slow = Mover::new(
        MoverSettings::default(),
        Arc::clone(&world),
        [0.0, -9.4, 7.4],
        0,
        0x18,
    )
    .unwrap();
    slow.set_owner_move(Some((step, destination, 0.0001)));
    slow.step(&rays, neutral(), 0.025, |_, _| {}).unwrap();
    assert_eq!(
        slow.owner_move_result(9),
        None,
        "no ending on a dropped drive"
    );
    assert_eq!(
        slow.pose.velocity,
        [0.0, 0.0, 0.0],
        "the drop zeroes the driven velocity"
    );
    // The dropped drive is ordinary motion, not scripted motion: the
    // owner's correction window must not open on this frame (the
    // pre-fix `owner_move.is_some()` marked it anyway).
    assert!(
        !slow.scripted_motion_at(9),
        "a dt-discarded drive must not mark a scripted-motion frame"
    );
}

#[test]
fn ground_probe_and_contact_normals_are_recorded_read_only() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let floor_tris = [
        SceneTriangle {
            vertices: [[-10.0, 0.0, -10.0], [-10.0, 0.0, 10.0], [10.0, 0.0, 10.0]],
            mask: 0x18,
            surface: 0,
        },
        SceneTriangle {
            vertices: [[10.0, 0.0, 10.0], [10.0, 0.0, -10.0], [-10.0, 0.0, -10.0]],
            mask: 0x18,
            surface: 0,
        },
    ];
    let rays = TriangleIndex::new(floor_tris).unwrap();
    let wall = Mesh {
        vertices: vec![
            [-5.0, 0.0, 1.0],
            [-5.0, 4.0, 1.0],
            [5.0, 0.0, 1.0],
            [5.0, 4.0, 1.0],
        ],
        triangles: vec![
            Triangle {
                corners: [0, 1, 2],
                wings: [-1, 3, -1],
                mask: 0x18,
                surface: 0,
            },
            Triangle {
                corners: [3, 2, 1],
                wings: [-1, 0, -1],
                mask: 0x18,
                surface: 0,
            },
        ],
    };
    let mesh = ContactMesh::new(wall, [1.0; 3], u16::MAX).unwrap();
    let shape = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap();
    let world = Arc::new(ContactWorld::new(vec![shape]).unwrap());
    let mut mover = Mover::new(MoverSettings::default(), world, [0.0, 0.0, 0.0], 0, 0x18).unwrap();
    assert!(mover.debug_ground_probe(42).is_none());

    let mut hit_wall = false;
    let mut last_frame = 0;
    for frame in 1..=30 {
        last_frame = frame;
        let command = Command {
            frame,
            forward: 127,
            ..Command::default()
        };
        mover.step(&rays, command, 0.016, |_, _| {}).unwrap();
        let probe = mover.debug_ground_probe(42).unwrap();
        assert_eq!(probe.entity, 42);
        assert_eq!(probe.tick, frame);
        assert!(probe.grounded);
        assert_eq!(probe.normal, Some([0.0, 1.0, 0.0]));
        let normals: Vec<_> = mover.debug_contact_normals(42).collect();
        assert!(normals.len() <= orpheus_core::motion::MAX_DEBUG_MOVER_NORMALS);
        if normals.iter().any(|contact| {
            contact.entity == 42 && contact.tick == frame && contact.normal[2] < -0.5
        }) {
            hit_wall = true;
        }
    }
    assert!(hit_wall, "expected wall contact normal against Z=1 wall");
    assert!(last_frame == 30);
}

#[test]
fn blocked_profile_change_keeps_the_active_capsule_and_can_retry() {
    use crate::{
        contact_round::{RoundShape, Sphere},
        contact_world::{StaticGeometry, StaticShape},
    };

    let obstacle = StaticShape::new(
        StaticGeometry::Round {
            shape: RoundShape::Sphere(Sphere {
                center: [0.9, 1.4, 0.0],
                radius: 0.2,
            }),
            mask: 0x18,
        },
        None,
    )
    .unwrap();
    let world = Arc::new(ContactWorld::new(vec![obstacle]).unwrap());
    let base = MoverSettings::default();
    let wider = MoverSettings {
        stand_radius: 1.0,
        ..base
    };
    let mut mover = Mover::new(base, world, [0.0; 3], 0, 0x18).unwrap();
    let initial = mover.contact_capsule();
    let _ = mover.set_mover_override(Some(wider), &[]).unwrap();
    assert_eq!(mover.contact_capsule(), initial);
    assert_eq!(mover.mover_override, None);
    mover.pose.position[0] = -3.0;
    mover
        .body
        .teleport(mover.capsule_origin(mover.pose.position));
    assert!(mover.set_mover_override(Some(wider), &[]).unwrap());
    assert_eq!(mover.contact_capsule().radius, 1.0);
    assert_eq!(mover.mover_override, Some(wider));
}

#[test]
fn set_mover_override_rejects_expansion_into_dynamic_actor_blocker() {
    let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let base = MoverSettings {
        stand_radius: 0.5,
        ..MoverSettings::default()
    };
    let wider = MoverSettings {
        stand_radius: 1.0,
        ..base
    };
    let mut mover = Mover::new(base, world, [0.0; 3], 0, 0x18).unwrap();
    let blocker = CapsulePose {
        position: [1.2, 0.5, 0.0],
        radius: 0.5,
        top: 1.5,
    };
    assert!(!mover.set_mover_override(Some(wider), &[blocker]).unwrap());
    assert_eq!(mover.contact_capsule().radius, 0.5);
    assert_eq!(mover.mover_override, None);
}

#[test]
fn correction_history_scales_ack_lead_and_window_from_rtt_and_divergence() {
    let mut history = crate::mover_correction::CorrectionHistory::new(0xa000_0001, 1);
    assert_eq!(history.ack_lead(), crate::mover_correction::MIN_ACK_LEAD);
    assert_eq!(history.motion_tail_us(16_000), 32_000);
    history.set_measured_rtt_us(80_000, 16_000);
    assert_eq!(history.ack_lead(), 5);
    assert_eq!(history.motion_tail_us(16_000), 160_000);
    history.record_divergence(10, 16_000, 0.25);
    assert_eq!(history.impulse_correction(), Some((10, 19)));
}

#[test]
fn mover_override_resizes_capsule_and_lands_cleanly_under_piledriver_slam() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let floor = TriangleIndex::new([
        SceneTriangle {
            vertices: [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
            mask: 0x18,
            surface: 0,
        },
        SceneTriangle {
            vertices: [[20.0, 0.0, 20.0], [20.0, 0.0, -20.0], [-20.0, 0.0, -20.0]],
            mask: 0x18,
            surface: 0,
        },
    ])
    .unwrap();
    let floor_mesh = Mesh {
        vertices: vec![
            [-20.0, 0.0, -20.0],
            [-20.0, 0.0, 20.0],
            [20.0, 0.0, -20.0],
            [20.0, 0.0, 20.0],
        ],
        triangles: vec![
            Triangle {
                corners: [0, 1, 2],
                wings: [-1, 3, -1],
                mask: 0x18,
                surface: 0,
            },
            Triangle {
                corners: [3, 2, 1],
                wings: [-1, 0, -1],
                mask: 0x18,
                surface: 0,
            },
        ],
    };
    let mesh = ContactMesh::new(floor_mesh, [1.0; 3], u16::MAX).unwrap();
    let shape = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap();
    let world = Arc::new(ContactWorld::new(vec![shape]).unwrap());
    let crab = MoverSettings {
        stand_height: 2.0,
        stand_radius: 0.7,
        stand_pogo: 0.5,
        ..MoverSettings::default()
    };
    let ball = MoverSettings {
        stand_height: 2.0,
        stand_radius: 0.5,
        stand_pogo: 1.0,
        run_forward: 10.0,
        run_backward: 10.0,
        run_strafe: 10.0,
        ..MoverSettings::default()
    };
    let mut mover = Mover::new(crab, world, [0.0, 6.0, 0.0], 0, 0x18).unwrap();
    // Switch into Ball MoverProfile override while airborne (like Ctrl Piledriver).
    assert!(mover.set_mover_override(Some(ball), &[]).unwrap());
    assert!(
        (mover.contact_capsule().radius - 0.5).abs() < 1e-4,
        "mover override must resize collision capsule to ball radius"
    );
    let slam = BTreeMap::from([
        (
            ModifierKey {
                instance: 1,
                state: 3,
                slot: 0,
            },
            Modifier {
                index: 34,
                operation: Operation::Set,
                value: -98.0,
                priority: 99.0,
            },
        ),
        (
            ModifierKey {
                instance: 1,
                state: 3,
                slot: 1,
            },
            Modifier {
                index: 33,
                operation: Operation::Set,
                value: 0.0,
                priority: 99.0,
            },
        ),
    ]);
    for frame in 2..=60u32 {
        mover.track_modifiers(frame, &slam);
        let cmd = Command {
            frame,
            ..Command::default()
        };
        mover
            .step(&floor, cmd, 0.016, |_, _| {})
            .expect("piledriver slam step");
    }
    assert_eq!(
        mover.pose().flags & crate::mover_posture::IN_AIR,
        0,
        "ball override slam must clear IN_AIR cleanly on floor impact"
    );
    assert!(
        mover.pose().position[1].abs() < 0.05,
        "ball override feet must rest on floor y=0, got {}",
        mover.pose().position[1]
    );
}

#[test]
fn status_velocity_reset_precedes_same_frame_combat_impulse() {
    let mut queue = Vec::new();
    Mover::push_merged_velocity_change(&mut queue, 10, VelocityChange::Impulse([2.0, 11.0, 0.0]));
    Mover::push_status_velocity_change(
        &mut queue,
        10,
        VelocityChange::SetAxisSpeed {
            axis: VelocityAxis::Vertical,
            value: 0.0,
        },
    );
    Mover::push_status_velocity_change(
        &mut queue,
        10,
        VelocityChange::SetAxisSpeed {
            axis: VelocityAxis::Horizontal,
            value: 0.0,
        },
    );
    let mut velocity = [-6.0, -4.0, 3.0];
    for (_, change) in queue {
        change.apply_with_jump(&mut velocity, 6.0);
    }
    assert_eq!(
        velocity,
        [2.0, 11.0, 0.0],
        "same-frame status velocity resets must clear prior velocity before combat knockback"
    );
}

#[test]
fn surface_target_mode_climbs_high_ground_ledge() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
        script_init::SurfaceTargetMode,
    };

    // Low floor at y=0 (z in [-20, 2]), vertical ledge wall at z=2 (y in [0, 4]),
    // and high platform at y=4 (z in [2, 20]).
    let verts = vec![
        // Low floor y=0
        [-10.0, 0.0, -20.0],
        [-10.0, 0.0, 2.0],
        [10.0, 0.0, -20.0],
        [10.0, 0.0, 2.0],
        // Vertical ledge wall z=2, y=0..4
        [-10.0, 0.0, 2.0],
        [-10.0, 4.0, 2.0],
        [10.0, 0.0, 2.0],
        [10.0, 4.0, 2.0],
        // High platform y=4, z=2..20
        [-10.0, 4.0, 2.0],
        [-10.0, 4.0, 20.0],
        [10.0, 4.0, 2.0],
        [10.0, 4.0, 20.0],
    ];
    let tris = [
        [0usize, 1, 2],
        [3, 2, 1],
        [4, 5, 6],
        [7, 6, 5],
        [8, 9, 10],
        [11, 10, 9],
    ];
    let indexed: Vec<SceneTriangle> = tris
        .iter()
        .map(|&[a, b, c]| SceneTriangle {
            vertices: [
                verts[a].map(f64::from),
                verts[b].map(f64::from),
                verts[c].map(f64::from),
            ],
            mask: 0x18,
            surface: 0,
        })
        .collect();
    let rays = TriangleIndex::new(indexed).unwrap();
    let mesh_data = Mesh {
        vertices: verts,
        triangles: tris
            .iter()
            .map(|&[a, b, c]| Triangle {
                corners: [a as i32, b as i32, c as i32],
                wings: [-1; 3],
                mask: 0x18,
                surface: 0,
            })
            .collect(),
    };
    let mesh = ContactMesh::new(mesh_data, [1.0; 3], u16::MAX).unwrap();
    let shape = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap();
    let world = Arc::new(ContactWorld::new(vec![shape]).unwrap());

    let settings = MoverSettings {
        run_forward: 16.5,
        ..MoverSettings::default()
    };
    let mut mover = Mover::new(settings, world, [0.0, 0.0, 0.0], 0, 0x18).unwrap();
    mover.set_surface_target_mode(Some(SurfaceTargetMode {
        stay_under_roof: false,
        max_climb_height: 12.0,
        min_y: -20.0,
    }));
    for frame in 1..=30u32 {
        let cmd = Command {
            frame,
            forward: 127,
            ..Command::default()
        };
        mover.step(&rays, cmd, 0.016, |_, _| {}).unwrap();
    }
    assert!(
        mover.pose().position[2] > 3.5,
        "surface target mode must cross the vertical ledge onto high ground, z={}",
        mover.pose().position[2]
    );
    assert!(
        (mover.pose().position[1] - 4.0).abs() < 0.05,
        "surface target mode must snap cleanly onto the y=4.0 platform, y={}",
        mover.pose().position[1]
    );
}

#[test]
fn surface_target_mode_uses_roof_to_limit_climb() {
    use crate::script_init::SurfaceTargetMode;

    let landing = |roof: bool, stay_under_roof: bool| {
        use crate::{
            contact_hull::box_hull,
            contact_math::ContactFrame,
            contact_world::{StaticGeometry, StaticShape},
        };
        let slab = |min_y: f32, max_y: f32, start_z: f32, end_z: f32| {
            let hy = (max_y - min_y) * 0.5;
            let hz = (end_z - start_z) * 0.5;
            let hull = box_hull([2.0, hy, hz], 0x18);
            StaticShape::new(
                StaticGeometry::Hull(Arc::new(hull)),
                Some(ContactFrame {
                    translation: [0.0, min_y + hy, start_z + hz],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                }),
            )
            .unwrap()
        };
        let mut shapes = vec![slab(-0.2, 0.0, -2.0, 2.0), slab(3.8, 4.0, 0.2, 2.0)];
        if roof {
            shapes.push(slab(2.0, 2.2, -2.0, 1.0));
        }
        let world = Arc::new(ContactWorld::new(shapes).unwrap());
        let mut mover =
            Mover::new(MoverSettings::default(), world, [0.2, 0.0, -0.1], 0, 0x18).unwrap();
        mover
            .step_surface_target(
                [0.0, 0.0, 25.0],
                0.016,
                SurfaceTargetMode {
                    stay_under_roof,
                    max_climb_height: 12.0,
                    min_y: -20.0,
                },
            )
            .unwrap();
        mover.pose().position
    };

    let constrained = landing(true, true);
    let unconstrained = landing(true, false);
    let open_sky = landing(false, true);
    for (case, position) in [
        ("under roof", constrained),
        ("constraint disabled", unconstrained),
        ("open sky", open_sky),
    ] {
        assert!(
            (position[2] - 0.3).abs() < 0.05,
            "{case} must advance onto the elevated footprint: {position:?}"
        );
    }
    assert!(
        constrained[1].abs() < 0.05,
        "roof must limit the selected surface to the low floor: {constrained:?}"
    );
    assert!(
        (unconstrained[1] - 4.0).abs() < 0.05,
        "without the roof constraint the elevated surface must be selected: {unconstrained:?}"
    );
    assert!(
        (open_sky[1] - 4.0).abs() < 0.05,
        "with no roof the enabled constraint must permit climbing: {open_sky:?}"
    );
}

#[test]
fn step_surface_target_uses_dynamic_contact_world_hull_and_roof() {
    use crate::{
        collision_index::SceneTriangle,
        contact_hull::box_hull,
        contact_math::ContactFrame,
        contact_world::{StaticGeometry, StaticShape},
        script_init::SurfaceTargetMode,
    };

    let category = 0x18;
    let _rays = TriangleIndex::new([
        SceneTriangle {
            vertices: [[-10.0, 0.0, -10.0], [-10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
            mask: category,
            surface: 0,
        },
        SceneTriangle {
            vertices: [[10.0, 0.0, 10.0], [10.0, 0.0, -10.0], [-10.0, 0.0, 10.0]],
            mask: category,
            surface: 0,
        },
    ])
    .unwrap();
    // Dynamic ContactWorld Hull platform at z in [1.0, 5.0], top at y = 2.0.
    let platform = StaticShape::new(
        StaticGeometry::Hull(Arc::new(box_hull([3.0, 1.0, 2.0], category))),
        Some(ContactFrame {
            translation: [0.0, 1.0, 3.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }),
    )
    .unwrap();
    // Dynamic ContactWorld Hull ceiling at y in [1.4, 1.8] over the start position.
    let ceiling = StaticShape::new(
        StaticGeometry::Hull(Arc::new(box_hull([3.0, 0.2, 3.0], category))),
        Some(ContactFrame {
            translation: [0.0, 1.6, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }),
    )
    .unwrap();

    // Floor Hull matching the ray floor so ContactWorld owns all ground queries.
    let floor = StaticShape::new(
        StaticGeometry::Hull(Arc::new(box_hull([10.0, 0.1, 10.0], category))),
        Some(ContactFrame {
            translation: [0.0, -0.1, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }),
    )
    .unwrap();
    // Open sky above start -> climbs onto dynamic ContactWorld Hull top (y = 2.0).
    let open_world = Arc::new(ContactWorld::new(vec![floor.clone(), platform.clone()]).unwrap());
    let mut climber = Mover::new(
        MoverSettings::default(),
        open_world,
        [0.0, 0.0, 0.5],
        0,
        category,
    )
    .unwrap();
    climber
        .step_surface_target(
            [0.0, 0.0, 40.0],
            0.016,
            SurfaceTargetMode {
                stay_under_roof: true,
                max_climb_height: 6.0,
                min_y: -10.0,
            },
        )
        .unwrap();
    assert!(
        (climber.pose().position[1] - 2.0).abs() < 0.05,
        "expected climb onto dynamic ContactWorld Hull top (2.0m), got {:?}",
        climber.pose().position
    );

    // Dynamic Hull ceiling overhead -> stay_under_roof prevents climbing onto y = 2.0 platform.
    let roofed_world = Arc::new(ContactWorld::new(vec![floor, platform, ceiling]).unwrap());
    let mut capped = Mover::new(
        MoverSettings::default(),
        roofed_world,
        [0.0, 0.0, 0.5],
        0,
        category,
    )
    .unwrap();
    capped
        .step_surface_target(
            [0.0, 0.0, 40.0],
            0.016,
            SurfaceTargetMode {
                stay_under_roof: true,
                max_climb_height: 6.0,
                min_y: -10.0,
            },
        )
        .unwrap();
    assert!(
        capped.pose().position[1] < 0.5,
        "expected dynamic ContactWorld Hull ceiling to block climb onto y=2.0, got {:?}",
        capped.pose().position
    );
}

#[test]
fn script_velocity_runs_after_friction_with_scalar_before_delta_and_server_only_flag() {
    let floor = vec![
        crate::collision_index::SceneTriangle {
            vertices: [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
            mask: 0x18,
            surface: 0,
        },
        crate::collision_index::SceneTriangle {
            vertices: [[20.0, 0.0, 20.0], [20.0, 0.0, -20.0], [-20.0, 0.0, 20.0]],
            mask: 0x18,
            surface: 0,
        },
    ];
    let rays = TriangleIndex::new(floor).unwrap();
    let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let mut mover = Mover::new(MoverSettings::default(), world, [0.0, 0.0, 0.0], 0, 0x18).unwrap();
    // Seed high horizontal velocity (e.g. Rocket Punch release) then queue
    // a jump-cancel impulse BEFORE the exit cap on the same tick.
    mover.pose.velocity = [0.0, 0.0, 45.0];
    mover.queue_script_velocity_change(1, VelocityChange::Impulse([0.0, 5.0, 25.0]), false);
    mover.queue_script_velocity_change(
        1,
        VelocityChange::CapAxisSpeed {
            axis: VelocityAxis::Horizontal,
            max: 6.0,
        },
        false,
    );
    mover
        .step(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    // Scalar cap (6.0) runs before vector delta (+25.0) and after ground friction.
    assert!(
        (mover.pose().velocity[2] - 31.0).abs() < 0.05,
        "scalar cap must run before vector delta after friction (expected ~31 m/s), got {:?}",
        mover.pose().velocity
    );
    assert!(
        (mover.pose().velocity[1] - 5.0).abs() < 0.05,
        "upward delta must launch without gravity subtraction on its due pose, got {:?}",
        mover.pose().velocity
    );
    assert_ne!(
        mover.pose().flags & IN_AIR,
        0,
        "upward script velocity action must detach from ground"
    );
    // Client-predicted (`server_only = false`) script velocity must NOT open an owner correction window.
    assert!(
        !mover.needs_owner_correction_at(1),
        "srv=0 script velocity must not flag needs_owner_correction_at"
    );

    // Server-only (`server_only = true`) script velocity MUST flag an owner correction window.
    mover.queue_script_velocity_change(
        2,
        VelocityChange::CapAxisSpeed {
            axis: VelocityAxis::Horizontal,
            max: 6.0,
        },
        true,
    );
    mover
        .step(
            &rays,
            Command {
                frame: 2,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(
        (mover.pose().velocity[2] - 6.0).abs() < 0.05,
        "srv=1 cap must clamp velocity to 6.0 m/s, got {:?}",
        mover.pose().velocity
    );
    assert!(
        mover.needs_owner_correction_at(2),
        "srv=1 script velocity must flag needs_owner_correction_at"
    );
}

#[test]
fn owner_move_descent_clamps_to_walkable_ground_and_clears_velocity_on_block() {
    let floor = vec![
        crate::collision_index::SceneTriangle {
            vertices: [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
            mask: 0x18,
            surface: 0,
        },
        crate::collision_index::SceneTriangle {
            vertices: [[20.0, 0.0, 20.0], [20.0, 0.0, -20.0], [-20.0, 0.0, 20.0]],
            mask: 0x18,
            surface: 0,
        },
    ];
    let rays = TriangleIndex::new(floor).unwrap();
    let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    // Start slightly above floor with an airborne downward MoveTo targeting below the floor.
    let mut mover = Mover::new(MoverSettings::default(), world, [0.0, 0.2, 0.0], 0, 0x18).unwrap();
    mover.posture.begin_velocity_launch();
    let key = MoveToKey {
        instance: 1,
        raw: 18,
        activation: 1,
        start_ms: 0,
    };
    mover.set_owner_move(Some((key, [0.0, -1.0, 0.0], 30.0)));
    mover
        .step(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(
        mover.pose().position[1] >= -0.01,
        "downward MoveTo must clamp feet to walkable floor instead of tunneling into pogo gap: {:?}",
        mover.pose().position
    );
    // Next tick continues pushing straight down into the floor and gets Blocked with zeroed velocity.
    mover
        .step(
            &rays,
            Command {
                frame: 2,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(
        mover.owner_move_result(2),
        Some((key, MoveOutcome::Blocked)),
        "pressing downward into clamped floor must report MoveOutcome::Blocked"
    );
    assert_eq!(
        mover.pose().velocity,
        [0.0, 0.0, 0.0],
        "blocked MoveTo must clear residual sweep velocity"
    );
}

#[test]
fn withdrawing_an_airborne_drive_preserves_external_velocity() {
    let case: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/genji-authored-dash-v1.json"
    ))
    .unwrap();
    let external: [f64; 3] =
        serde_json::from_value(case["input"]["external_velocity"].clone()).unwrap();
    let empty = TriangleIndex::new([]).unwrap();
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(vec![]).unwrap()),
        [0.0, 5.0, 0.0],
        0,
        0x18,
    )
    .unwrap();
    let key = MoveToKey {
        instance: 1,
        raw: 0,
        activation: 1,
        start_ms: 0,
    };
    mover.set_owner_move(Some((key, [15.0, 5.0, 0.0], 50.0)));
    mover
        .step(
            &empty,
            Command {
                frame: 1,
                ..Default::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(mover.pose.velocity[0] > 49.0);
    let before = mover.pose.velocity;
    let drive = mover.owner_drive_velocity;
    for (vel, ext) in mover.pose.velocity.iter_mut().zip(external) {
        *vel += ext;
    }
    mover.set_owner_move(None);
    for axis in 0..3 {
        assert!(
            (mover.pose.velocity[axis] - (before[axis] - drive[axis] + external[axis])).abs()
                < 1e-8
        );
    }
    assert!(
        mover.pose.velocity[0] < 5.0,
        "the 50m/s dash must not leak into free movement"
    );
    let released = mover.pose.velocity;
    mover.set_owner_move(None);
    assert_eq!(
        mover.pose.velocity, released,
        "withdrawal consumes only one contribution"
    );

    // a request that never produced a pose owns no measured velocity
    mover.set_owner_move(Some((key, [15.0, 5.0, 0.0], 50.0)));
    mover.set_owner_move(None);
    assert_eq!(mover.pose.velocity, released);
}

#[test]
fn walking_off_sloped_mesh_top_edge_does_not_extrapolate_into_air() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let category = 0x18;
    let ramp = [
        [[0.0, 0.0, -5.0], [0.0, 0.0, 5.0], [2.0, 1.6, -5.0]],
        [[0.0, 0.0, 5.0], [2.0, 1.6, 5.0], [2.0, 1.6, -5.0]],
    ];
    let rays = TriangleIndex::new(ramp.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: vec![
                [0.0, 0.0, -5.0],
                [0.0, 0.0, 5.0],
                [2.0, 1.6, -5.0],
                [2.0, 1.6, 5.0],
            ],
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [1, 3, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [1.5, 1.2, 0.0],
        16384,
        category,
    )
    .unwrap();
    let mut max_y = 0.0_f64;
    for frame in 1..=25 {
        mover
            .step(
                &rays,
                Command {
                    frame,
                    yaw: 16384,
                    forward: 127,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        max_y = max_y.max(mover.pose().position[1]);
    }
    assert!(
        max_y <= 1.615,
        "walking past the ramp top crest (1.6 m) lifted feet to {max_y:.4} m"
    );
}

#[test]
fn landing_recovery_stays_grounded_across_concave_slope_transition() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let category = 0x18;
    let tris = [
        [[-5.0, 0.0, -5.0], [-5.0, 0.0, 5.0], [0.0, 0.0, -5.0]],
        [[-5.0, 0.0, 5.0], [0.0, 0.0, 5.0], [0.0, 0.0, -5.0]],
        [[0.0, 0.0, -5.0], [0.0, 0.0, 5.0], [5.0, 4.5, -5.0]],
        [[0.0, 0.0, 5.0], [5.0, 4.5, 5.0], [5.0, 4.5, -5.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for tri in tris {
        let base = vertices.len() as i32;
        for v in tri {
            vertices.push(v.map(|a| a as f32));
        }
        triangles.push(Triangle {
            corners: [base, base + 1, base + 2],
            wings: [-1; 3],
            mask: category,
            surface: 0,
        });
    }
    let mesh = ContactMesh::new(
        Mesh {
            vertices,
            triangles,
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [-0.25, -0.46, 0.0],
        16384,
        category,
    )
    .unwrap();
    mover.posture.begin_velocity_launch();
    mover.pose.velocity = [0.0, -1.0, 0.0];
    let mut landed = false;
    for frame in 1..=35 {
        let forward = if landed { 127 } else { 0 };
        mover
            .step(
                &rays,
                Command {
                    frame,
                    yaw: 16384,
                    forward,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        let in_air = mover.pose().flags & IN_AIR != 0;
        if landed {
            assert!(
                !in_air,
                "lost ground during landing_recovery concave slope transition at frame {frame}: {:?}",
                mover.pose()
            );
        } else if !in_air {
            landed = true;
            assert!(mover.landing_recovery.is_some());
        }
    }
    assert!(landed);
    assert!(
        mover.pose().position[0] > 1.0,
        "expected mover to climb onto the ramp, ended at {:?}",
        mover.pose().position
    );
}

#[test]
fn reinhardt_charge_mover_respects_authored_modifiers() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/reinhardt-charge-mover-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["case_id"], "reinhardt-charge-mover-v1");
    let input = &fixture["input"];
    let begin_frame = input["begin_frame"].as_u64().unwrap() as u32;
    let travel_frames = input["travel_frames"].as_u64().unwrap() as u32;
    let category = 0x18;
    let tris = [
        [[-50.0, 0.0, -50.0], [-50.0, 0.0, 50.0], [50.0, 0.0, -50.0]],
        [[-50.0, 0.0, 50.0], [50.0, 0.0, 50.0], [50.0, 0.0, -50.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    let mut active = BTreeMap::new();
    for (slot, m) in input["modifiers"].as_array().unwrap().iter().enumerate() {
        let index = m[0].as_u64().unwrap() as u8;
        let operation = match m[1].as_str().unwrap() {
            "set" => Operation::Set,
            "add" => Operation::Add,
            "multiply" => Operation::Multiply,
            other => panic!("unexpected op {other}"),
        };
        active.insert(
            ModifierKey {
                instance: 1,
                state: 1,
                slot,
            },
            Modifier {
                index,
                operation,
                value: m[2].as_f64().unwrap(),
                priority: 10.0,
            },
        );
    }
    for offset in 0..travel_frames {
        let frame = begin_frame + offset;
        mover.track_modifiers(frame, &active);
        mover
            .step(
                &rays,
                Command {
                    frame,
                    forward: 127,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
    }
    let horiz = mover.pose().velocity[0].hypot(mover.pose().velocity[2]);
    assert!(
        horiz > 10.0,
        "charge mover must accelerate forward, got {horiz}"
    );
}

#[test]
fn rising_solid_blocker_lifts_embedded_actor() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let category = 0x18;
    let tris = [
        [[-10.0, 0.0, -10.0], [-10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        [[-10.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let base_world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let pillar_half = [0.78_f32, 1.7_f32, 0.78_f32];
    let pillar_top = f64::from(pillar_half[1]) * 2.0;
    let pillar_shape = StaticShape::new(
        StaticGeometry::Hull(Arc::new(crate::contact_hull::box_hull(
            pillar_half,
            category,
        ))),
        Some(crate::contact_math::ContactFrame {
            translation: [0.0, pillar_half[1], 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }),
    )
    .unwrap();
    let layer_world = Arc::new(
        ContactWorld::with_layer(Arc::clone(&base_world), vec![pillar_shape.clone()]).unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::clone(&base_world),
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    mover
        .set_room_contacts(
            Arc::clone(&layer_world),
            Some((
                [0.0, pillar_top - mover.pose().position[1], 0.0],
                &base_world,
            )),
            0.016,
        )
        .unwrap();
    assert!(
        mover.pose().position[1] >= pillar_top - 0.02,
        "expected dynamic wall carry to lift actor onto top ({pillar_top}m), got {:?}",
        mover.pose().position
    );
    mover
        .step(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(
        mover.pose().flags & IN_AIR,
        0,
        "expected actor to stand natively on ContactWorld Hull layer, got flags={:#x}, pos={:?}",
        mover.pose().flags,
        mover.pose().position
    );

    // With a low ceiling at y = 2.4m in base_world, upward carry must stop beneath
    // the ceiling instead of pushing the actor through it.
    let ceiling_mesh = ContactMesh::new(
        Mesh {
            vertices: vec![
                [-5.0, 2.4, -5.0],
                [-5.0, 2.4, 5.0],
                [5.0, 2.4, -5.0],
                [5.0, 2.4, 5.0],
            ],
            triangles: vec![
                Triangle {
                    corners: [0, 2, 1],
                    wings: [-1, 1, -1],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 1, 2],
                    wings: [-1, 0, -1],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let ceiling_base = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(ceiling_mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let ceiling_layer =
        Arc::new(ContactWorld::with_layer(Arc::clone(&ceiling_base), vec![pillar_shape]).unwrap());
    let mut capped = Mover::new(
        MoverSettings::default(),
        Arc::clone(&ceiling_base),
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    capped
        .set_room_contacts(
            ceiling_layer,
            Some(([0.0, pillar_top, 0.0], &ceiling_base)),
            0.016,
        )
        .unwrap();
    assert!(
        capped.pose().position[1] < 1.0,
        "expected low ceiling to stop upward carry, got {:?}",
        capped.pose().position
    );
}

#[test]
fn cap_axis_speed_runs_after_add_vector_and_hover_lock_zeroes_drift() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let category = 0x18;
    let tris = [
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, 20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, 5.0, 0.0],
        0,
        category,
    )
    .unwrap();
    mover.posture.begin_velocity_launch();
    mover.pose.velocity = [0.0, 4.0, 0.0];
    mover.queue_script_velocity_change(
        1,
        crate::mover::VelocityChange::Delta([0.0, 10.0, 0.0]),
        false,
    );
    mover.queue_script_velocity_change(
        1,
        crate::mover::VelocityChange::CapAxisSpeed {
            axis: crate::mover::VelocityAxis::VerticalUp,
            max: 5.5,
        },
        false,
    );
    mover
        .step(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(
        mover.pose().velocity[1] <= 5.51,
        "CapAxisSpeed must clamp post-Delta upward velocity, got {}",
        mover.pose().velocity[1]
    );
}

#[test]
fn low_angle_grapple_tether_lifts_off_at_small_positive_y() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let category = 0x18;
    let tris = [
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, 20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    // Anchor elevated slightly above horizontal to produce small positive y (~0.2-0.4) when pulled taut.
    mover.set_tether(Some(
        orpheus_statescript::script_init::TetherConstraint::new(
            [0.0, 2.5, -10.0],
            [0.0, 1.0, 0.0],
            10.0,
            2.0,
            false,
        ),
    ));
    mover
        .step(
            &rays,
            Command {
                frame: 1,
                forward: -127,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(mover.pose().position[1] >= 0.0);
}

#[test]
fn grounded_lock_braking_and_yaw_lock_prevent_sliding_and_enforce_facing() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let category = 0x18;
    let tris = [
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, 20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    mover.pose.velocity = [0.0, 0.0, 5.0];
    let mut lock_mods = BTreeMap::new();
    lock_mods.insert(
        ModifierKey {
            instance: 1,
            state: 1,
            slot: 0,
        },
        Modifier {
            index: 0,
            operation: Operation::Set,
            value: 0.0,
            priority: 100.0,
        },
    );
    mover.set_yaw_lock(Some(16384));
    for frame in 1..=20 {
        mover.track_modifiers(frame, &lock_mods);
        mover
            .step(
                &rays,
                Command {
                    frame,
                    yaw: 1234,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
    }
    assert_eq!(mover.pose().yaw, 16384);
    assert!(
        mover.pose().velocity[2].abs() < 0.05,
        "grounded lock must brake sliding drift cleanly, got {:?}",
        mover.pose().velocity
    );
}

#[test]
fn surface_target_stays_under_low_overhang_when_stepping_under_ceiling() {
    use orpheus_collision::{collision_index::SceneTriangle, contact_world::ContactWorld};

    let category = 0x18;
    let floor_tris = [
        [[-5.0, 1.0, -5.0], [-5.0, 1.0, 10.0], [5.0, 1.0, -5.0]],
        [[5.0, 1.0, -5.0], [-5.0, 1.0, 10.0], [5.0, 1.0, 10.0]],
    ];
    // Low ceiling covers z in [-5, 10]: underside at y = 2.9, top surface at y = 3.30.
    let overhang_underside = [
        [[-5.0, 2.9, -5.0], [5.0, 2.9, -5.0], [-5.0, 2.9, 10.0]],
        [[5.0, 2.9, -5.0], [5.0, 2.9, 10.0], [-5.0, 2.9, 10.0]],
    ];
    let overhang_top = [
        [[-5.0, 3.3, -5.0], [-5.0, 3.3, 10.0], [5.0, 3.3, -5.0]],
        [[5.0, 3.3, -5.0], [-5.0, 3.3, 10.0], [5.0, 3.3, 10.0]],
    ];
    let mut tris = Vec::new();
    for vertices in floor_tris
        .into_iter()
        .chain(overhang_underside)
        .chain(overhang_top)
    {
        tris.push(SceneTriangle {
            vertices,
            mask: category,
            surface: 0,
        });
    }
    let rays = TriangleIndex::new(tris).unwrap();
    let slab = |min_y: f32, max_y: f32| {
        let hy = (max_y - min_y) * 0.5;
        let hull = orpheus_collision::contact_hull::box_hull([5.0, hy, 7.5], category);
        orpheus_collision::contact_world::StaticShape::new(
            orpheus_collision::contact_world::StaticGeometry::Hull(Arc::new(hull)),
            Some(orpheus_collision::contact_math::ContactFrame {
                translation: [0.0, min_y + hy, 2.5],
                rotation: [0.0, 0.0, 0.0, 1.0],
            }),
        )
        .unwrap()
    };
    let world = Arc::new(ContactWorld::new(vec![slab(0.8, 1.0), slab(2.9, 3.3)]).unwrap());
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, 1.0, 0.0],
        0,
        category,
    )
    .unwrap();
    mover.set_surface_target_mode(Some(orpheus_statescript::script_init::SurfaceTargetMode {
        min_y: -10.0,
        stay_under_roof: true,
        max_climb_height: 6.0,
    }));
    for frame in 1..=30 {
        mover
            .step(
                &rays,
                Command {
                    frame,
                    forward: 127,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        assert!(
            mover.pose().position[1] <= 1.05,
            "surface target snapped onto overhang top at frame {frame}: {:?}",
            mover.pose().position
        );
    }
    assert!(
        mover.pose().position[2] > 1.5,
        "{:?}",
        mover.pose().position
    );
}

#[test]
fn soft_actor_does_not_lift_jumping_player_or_wedge_against_diagonal_wall() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let category = 0x18;
    // Floor at y=0, diagonal wall at x + z = 2.0 (normal ~ (-0.707, 0, -0.707) opposing +X/+Z).
    let floor_tris = [
        [[-10.0, 0.0, -10.0], [-10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        [[-10.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        [[2.0, 0.0, -4.0], [2.0, 3.0, -4.0], [-2.0, 0.0, 4.0]],
        [[2.0, 3.0, -4.0], [-2.0, 3.0, 4.0], [-2.0, 0.0, 4.0]],
    ];
    let rays = TriangleIndex::new(floor_tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: floor_tris
                .iter()
                .flatten()
                .map(|p| p.map(|a| a as f32))
                .collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [6, 7, 8],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [9, 10, 11],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let soft_bot =
        crate::mover_ground::standing_capsule(&MoverSettings::default(), [0.0, 0.0, 1.5]);

    // 1. Jumping past a soft actor must NOT lift onto its head (y <= 1.15m, never 2.0m).
    let mut jumper = Mover::new(
        MoverSettings::default(),
        Arc::clone(&world),
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    for frame in 1..=25 {
        let mut pending = jumper.pending_poses(Command {
            frame,
            forward: 127,
            buttons: if frame == 1 {
                orpheus_wire::commands::JUMP
            } else {
                0
            },
            ..Command::default()
        });
        jumper
            .step_pending(
                &rays,
                &mut pending,
                0.016,
                usize::MAX,
                || [soft_bot],
                |_, _| {},
            )
            .unwrap();
        assert!(
            jumper.pose().position[1] < 1.35,
            "jumper lifted onto soft_actor at frame {frame}: {:?}",
            jumper.pose().position
        );
    }

    // 2. Walking past a soft actor near a wall must NOT wedge at 0 velocity.
    let mut slider = Mover::new(
        MoverSettings::default(),
        world,
        [-0.35, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    for frame in 1..=45 {
        let mut pending = slider.pending_poses(Command {
            frame,
            forward: 127,
            ..Command::default()
        });
        slider
            .step_pending(
                &rays,
                &mut pending,
                0.016,
                usize::MAX,
                || [soft_bot],
                |_, _| {},
            )
            .unwrap();
    }
    assert!(
        slider.pose().position[2] > 2.2,
        "slider wedged against soft_actor + wall: {:?}",
        slider.pose().position
    );
}

#[test]
fn rising_solid_blocker_respects_ceiling_clearance() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let category = 0x18;
    let tris = [
        [[-10.0, 0.0, -10.0], [-10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        [[-10.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        // Ceiling at y = 2.5m (cannot fit a 2.0m tall capsule lifted to y = 2.78m).
        [[-10.0, 2.5, -10.0], [10.0, 2.5, -10.0], [-10.0, 2.5, 10.0]],
        [[-10.0, 2.5, 10.0], [10.0, 2.5, -10.0], [10.0, 2.5, 10.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [6, 7, 8],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [9, 10, 11],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    let blocker = crate::contact_cache::CapsulePose {
        position: [0.0, 0.0, 0.0],
        radius: 0.78,
        top: 2.0,
    };
    mover
        .step_against(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            &[blocker],
            |_, _| {},
        )
        .unwrap();
    assert!(
        mover.pose().position[1] <= 0.55,
        "rising blocker pushed player through y=2.5m ceiling: {:?}",
        mover.pose().position
    );
}

#[test]
fn slope_ground_gravity_accel_and_launch_tick_apply_fall() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };

    let category = 0x18;
    // Ramp descending along +Z: y = 0 at z = -10, y = -10 at z = +10 (normal points +Y/+Z).
    let tris = [
        [
            [-10.0, 0.0, -10.0],
            [-10.0, -10.0, 10.0],
            [10.0, 0.0, -10.0],
        ],
        [
            [-10.0, -10.0, 10.0],
            [10.0, -10.0, 10.0],
            [10.0, 0.0, -10.0],
        ],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let settings = MoverSettings {
        ground_gravity_accel: 1.75,
        ..MoverSettings::default()
    };
    let mut mover =
        Mover::new(settings, Arc::clone(&world), [0.0, -5.0, 0.0], 0, category).unwrap();
    mover
        .step(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(
        mover.pose().velocity[2] > 0.05,
        "expected downhill slope gravity accel along +Z, got {:?}",
        mover.pose().velocity
    );

    // Launch tick must apply fall gravity on the same tick script_velocity_change launches.
    let mut launcher = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, -5.0, 0.0],
        0,
        category,
    )
    .unwrap();
    launcher.queue_script_velocity_change(1, VelocityChange::Impulse([0.0, 6.0, 0.0]), false);
    launcher
        .step(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_ne!(
        launcher.pose().flags & crate::mover_posture::IN_AIR,
        0,
        "launch tick must transition posture to IN_AIR, got flags={:#x}",
        launcher.pose().flags
    );
}

#[test]
fn wave3_tether_liftoff_override_and_ascent_guard() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };
    let category: u16 = 0x18;
    let tris = [
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, 20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );

    // C6: mover_override caps movement speed cleanly.
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::clone(&world),
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    let slow_override = MoverSettings {
        run_forward: 3.0,
        run_backward: 3.0,
        run_strafe: 3.0,
        ..MoverSettings::default()
    };
    assert!(mover.set_mover_override(Some(slow_override), &[]).unwrap());
    mover
        .step(
            &rays,
            Command {
                frame: 1,
                forward: 127,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(
        mover.pose().velocity[2] <= 3.1,
        "mover_override should cap speed at 3.0, got {:?}",
        mover.pose().velocity
    );

    // D10: LAND_LIMIT > 10.0 (e.g. 99999.0) must not snap an ascending airborne mover to Standing.
    let mods = BTreeMap::from([(
        ModifierKey {
            instance: 1,
            state: 1,
            slot: usize::from(crate::mover_modifiers::LAND_LIMIT),
        },
        Modifier {
            index: crate::mover_modifiers::LAND_LIMIT,
            operation: Operation::Set,
            value: 99999.0,
            priority: 99.0,
        },
    )]);
    let mut flyer = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    flyer.queue_script_velocity_change(1, VelocityChange::Impulse([0.0, 8.0, 0.0]), false);
    flyer.track_modifiers(1, &mods);
    flyer
        .step(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    flyer.track_modifiers(2, &mods);
    flyer
        .step(
            &rays,
            Command {
                frame: 2,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_ne!(
        flyer.pose().flags & crate::mover_posture::IN_AIR,
        0,
        "LAND_LIMIT > 10.0 ascent guard must keep flyer in air, got flags={:#x}",
        flyer.pose().flags
    );
}

#[test]
fn airborne_jump_cancel_release_keeps_the_pose_velocity_once() {
    // Contract fixture: one airborne fixed-target drive, cancelled by a jump.
    let case: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/owner-jump-cancel-v1.json"
    ))
    .unwrap();
    let input = &case["input"];
    let expected = &case["expected"];
    let feet: [f64; 3] = serde_json::from_value(input["feet"].clone()).unwrap();
    let category = input["category"].as_u64().unwrap() as u16;
    let frame = input["frame"].as_u64().unwrap() as u32;
    let second_frame = input["second_frame"].as_u64().unwrap() as u32;
    let third_frame = input["third_frame"].as_u64().unwrap() as u32;
    let dt = input["dt"].as_f64().unwrap();
    let measured: [f64; 3] = serde_json::from_value(expected["measured_velocity"].clone()).unwrap();
    let keep_forward = expected["kept_minimum_forward"].as_f64().unwrap();
    let max_decay = expected["kept_maximum_vertical_decay"].as_f64().unwrap();
    let empty = TriangleIndex::new([]).unwrap();
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(vec![]).unwrap()),
        feet,
        0,
        category,
    )
    .unwrap();
    let key = MoveToKey {
        instance: 1,
        raw: 0,
        activation: 1,
        start_ms: 0,
    };
    let destination: [f64; 3] = serde_json::from_value(input["destination"].clone()).unwrap();
    let speed = input["speed"].as_f64().unwrap();
    let drive = (destination, speed);
    mover.set_owner_move(Some((key, drive.0, drive.1)));
    mover.set_move_request(Some(drive));
    mover
        .step(
            &empty,
            Command {
                frame,
                ..Default::default()
            },
            dt,
            |_, _| {},
        )
        .unwrap();
    assert!(mover.is_airborne(), "an upward drive launches the body");
    let live = mover.pose.velocity;
    assert!(
        live.iter()
            .zip(measured)
            .all(|(live, want)| (live - want).abs() < 1e-9),
        "the pinned drive velocity drifted: {live:?}"
    );
    // The cancellation release: retire the drive bookkeeping without the
    // withdrawal subtraction, exactly once, on the processed jump step.
    mover.release_move_request();
    mover.set_owner_move(None);
    assert_eq!(
        mover.pose.velocity, measured,
        "a cancelled drive contributes no withdrawal subtraction"
    );
    // The preserved velocity is real: the next step flies on ballistically,
    // decelerated only by gravity.
    mover
        .step(
            &empty,
            Command {
                frame: second_frame,
                ..Default::default()
            },
            dt,
            |_, _| {},
        )
        .unwrap();
    let after = mover.pose.velocity;
    assert!(
        after[2] > keep_forward && after[1] <= live[1] && after[1] > live[1] - max_decay,
        "the kept velocity must continue ballistically: {live:?} -> {after:?}"
    );
    // Exactly once: nothing remains to preserve afterwards, and the drive
    // state is gone (a second release is a no-op; with no drive held at all a
    // third release must not arm the keep either).
    mover.release_move_request();
    assert!(!mover.drive_release_keep);
    assert!(mover.move_request.is_none());
    mover.release_move_request();
    assert!(!mover.drive_release_keep);
    // A superseding external impulse due on the kept step is preserved: the
    // keep retains the pose velocity after the queued changes were applied.
    mover.set_owner_move(Some((key, drive.0, drive.1)));
    mover.set_move_request(Some(drive));
    mover
        .step(
            &empty,
            Command {
                frame: third_frame,
                ..Default::default()
            },
            dt,
            |_, _| {},
        )
        .unwrap();
    let impulse = [0.0, 0.0, 6.0];
    mover.queue_velocity_change(third_frame + 1, VelocityChange::Impulse(impulse));
    let before = mover.pose.velocity;
    mover.release_move_request();
    assert!(mover.drive_release_keep);
    mover
        .step(
            &empty,
            Command {
                frame: third_frame + 1,
                ..Default::default()
            },
            dt,
            |_, _| {},
        )
        .unwrap();
    assert!(
        mover.pose.velocity[2] > before[2] + impulse[2] - 0.01,
        "the cancelled drive must not swallow the external impulse: {before:?} -> {:?}",
        mover.pose.velocity
    );
    assert!(
        !mover.drive_release_keep,
        "the keep is consumed in one step"
    );
    // The ordinary retirement path is untouched: a fresh drive withdrawn
    // without a release still subtracts its contribution.
    mover.set_owner_move(Some((key, drive.0, drive.1)));
    mover.set_move_request(Some(drive));
    mover
        .step(
            &empty,
            Command {
                frame: third_frame,
                ..Default::default()
            },
            dt,
            |_, _| {},
        )
        .unwrap();
    let with_drive = mover.pose.velocity;
    let contribution = mover.owner_drive_velocity;
    mover.set_owner_move(None);
    for axis in 0..3 {
        assert!(
            (mover.pose.velocity[axis] - (with_drive[axis] - contribution[axis])).abs() < 1e-8,
            "normal retirement still subtracts the drive contribution"
        );
    }
}

#[test]
fn g2_speed_scale_stays_one_and_g7_slot27_and_teleport_reset() {
    let empty = TriangleIndex::new([]).unwrap();
    let mut mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(vec![]).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        0x18,
    )
    .unwrap();
    let speed_mod = BTreeMap::from([(
        ModifierKey {
            instance: 1,
            state: 1,
            slot: usize::from(crate::mover_modifiers::SPEED_SLOT),
        },
        Modifier {
            index: crate::mover_modifiers::SPEED_SLOT,
            operation: Operation::Set,
            value: 2.0,
            priority: 1.0,
        },
    )]);
    mover.track_modifiers(1, &speed_mod);
    mover
        .step(
            &empty,
            Command {
                frame: 1,
                forward: 127,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(
        mover.pose().speed_scale,
        1.0,
        "G2: STU_316CFEF2 speed modifier must not double-scale wire speed_scale"
    );

    let input_lock = BTreeMap::from([(
        ModifierKey {
            instance: 1,
            state: 2,
            slot: usize::from(crate::mover_modifiers::INPUT_ENABLE_SLOT),
        },
        Modifier {
            index: crate::mover_modifiers::INPUT_ENABLE_SLOT,
            operation: Operation::Set,
            value: 0.0,
            priority: 1.0,
        },
    )]);
    mover.track_modifiers(2, &input_lock);
    let active = mover.modifiers.at(3);
    assert_eq!(
        active.throttles(1.0, 1.0),
        (0.0, 0.0),
        "G7: Modifier Slot 27 = 0 must zero throttles"
    );

    mover.reset_motion_for_teleport();
    assert_eq!(mover.pose().velocity, [0.0; 3]);
    assert!(mover.owner_move.is_none());
}

#[test]
fn g1_soft_actor_near_92_degree_wall_bot_corner_yields_for_r07_capsule() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };
    let category: u16 = 0x18;
    let tris = [
        [[-10.0, 0.0, -10.0], [-10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        [[-10.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        [[0.0, 0.0, -4.0], [0.0, 4.0, -4.0], [0.0, 0.0, 4.0]],
        [[0.0, 4.0, -4.0], [0.0, 4.0, 4.0], [0.0, 0.0, 4.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [6, 7, 8],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [9, 10, 11],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let large_settings = MoverSettings {
        stand_radius: 0.7,
        ..MoverSettings::default()
    };
    let bot = crate::mover_ground::standing_capsule(&MoverSettings::default(), [0.75, 0.0, -1.2]);
    let mut mover = Mover::new(large_settings, world, [0.71, 0.0, 0.0], 0, category).unwrap();
    for frame in 1..=20u32 {
        let mut pending = mover.pending_poses(Command {
            frame,
            forward: -127,
            right: -127,
            ..Command::default()
        });
        mover
            .step_pending(&rays, &mut pending, 0.016, usize::MAX, || [bot], |_, _| {})
            .unwrap();
    }
    assert!(
        mover.pose().position[2] < -0.5,
        "G1: r=0.7 capsule near wall-bot corner must slide along -Z, got {:?}",
        mover.pose().position
    );
}

#[test]
fn yaw_steer_applies_ad_steering_under_cinematic_aim_and_preserves_offset() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };
    let category = 0x18;
    let tris = [
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, 20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, 0.0, 0.0],
        0,
        category,
    )
    .unwrap();
    mover.set_cinematic_aim(Some([16_384, 0]));
    mover.set_yaw_steer(Some(orpheus_statescript::script_init::YawSteerConfig {
        max_rate_deg: 30.0,
        accel_deg: 240.0,
        decel_deg: 240.0,
    }));
    let base_yaw = mover.pose().yaw;
    // Hold A (right = -127) -> yaw increases (turn left)
    for frame in 1..=20u32 {
        mover
            .step(
                &rays,
                Command {
                    frame,
                    right: -127,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
    }
    let after_a = mover.pose().yaw;
    assert!(
        after_a > base_yaw,
        "holding A under YawSteer must increase yaw: base={base_yaw}, after_a={after_a}"
    );
    // Re-applying identical cinematic aim must preserve accumulated yaw offset
    mover.set_cinematic_aim(Some([16_384, 0]));
    assert!(
        mover.pose().yaw > base_yaw,
        "cinematic aim update must preserve yaw_steer offset"
    );
    // Hold D (right = 127) -> yaw decreases back down
    for frame in 21..=60u32 {
        mover
            .step(
                &rays,
                Command {
                    frame,
                    right: 127,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
    }
    assert!(
        mover.pose().yaw < after_a,
        "holding D under YawSteer must decrease yaw: after_a={after_a}, after_d={}",
        mover.pose().yaw
    );
    // Verify YawSteer also steers when cinematic_aim is None (e.g. Reinhardt Charge STU_C168636D).
    mover.set_cinematic_aim(None);
    mover.set_yaw_steer(None);
    let anchor_yaw = 16_384;
    mover.set_yaw_steer(Some(orpheus_statescript::script_init::YawSteerConfig {
        max_rate_deg: 30.0,
        accel_deg: 240.0,
        decel_deg: 240.0,
    }));
    for frame in 61..=80u32 {
        mover
            .step(
                &rays,
                Command {
                    frame,
                    yaw: anchor_yaw,
                    right: -127,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
    }
    let no_cam_a = mover.pose().yaw;
    assert!(
        no_cam_a > anchor_yaw,
        "holding A under standalone YawSteer must increase yaw: anchor={anchor_yaw}, no_cam_a={no_cam_a}"
    );
    mover.set_yaw_steer(None);
}

#[test]
fn apply_teleport_succeeds_under_low_ceiling_for_tall_capsule() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };
    let category = 0x18;
    // Floor at y = 1.0, ceiling overhang at y = 3.45 (2.45m clearance for 2.3m tall hero).
    // Old full-capsule lift to y = 1.0 + step_up + height snagged the ceiling; thin probe must pass.
    let tris = [
        [[-10.0, 1.0, -10.0], [-10.0, 1.0, 10.0], [10.0, 1.0, -10.0]],
        [[-10.0, 1.0, 10.0], [10.0, 1.0, 10.0], [10.0, 1.0, -10.0]],
        [
            [-10.0, 3.45, -10.0],
            [10.0, 3.45, -10.0],
            [-10.0, 3.45, 10.0],
        ],
        [[-10.0, 3.45, 10.0], [10.0, 3.45, -10.0], [10.0, 3.45, 10.0]],
    ];
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [6, 7, 8],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [9, 10, 11],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let settings = MoverSettings {
        stand_height: 2.3,
        ..MoverSettings::default()
    };
    let mut mover = Mover::new(settings, world, [0.0, 1.0, 0.0], 0, category).unwrap();
    let reloc = orpheus_statescript::script_init::Relocation::new([2.0, 1.15, 2.0]).unwrap();
    let moved = mover.apply_teleport(reloc, &[]).unwrap();
    assert!(moved, "apply_teleport must succeed under low ceiling");
    assert!((mover.pose().position[0] - 2.0).abs() < 0.05);
    assert!((mover.pose().position[2] - 2.0).abs() < 0.05);
    assert!((mover.pose().position[1] - 1.0).abs() < 0.2);
}

#[test]
fn apply_teleport_slope_lift_succeeds_on_inclined_floor() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };
    let category = 0x18;
    // 30-degree sloped ramp along +X: y = x * tan(30 deg)
    let slope = 30.0_f64.to_radians().tan() as f32;
    let mesh = ContactMesh::new(
        Mesh {
            vertices: vec![
                [-10.0, -10.0 * slope, -10.0],
                [-10.0, -10.0 * slope, 10.0],
                [10.0, 10.0 * slope, 10.0],
                [-10.0, -10.0 * slope, -10.0],
                [10.0, 10.0 * slope, 10.0],
                [10.0, 10.0 * slope, -10.0],
            ],
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let settings = MoverSettings::default();
    let mut mover = Mover::new(settings, world, [0.0, 1.0, 0.0], 0, category).unwrap();
    let target_x = 3.0_f64;
    let floor_y = target_x * f64::from(slope);
    let reloc =
        orpheus_statescript::script_init::Relocation::new([target_x, floor_y + 0.05, 0.0]).unwrap();
    assert!(
        mover.apply_teleport(reloc, &[]).unwrap(),
        "apply_teleport must succeed on a walkable 30-degree slope using slope_lift"
    );
    assert!((mover.pose().position[0] - target_x).abs() < 0.05);
    assert!(mover.pose().position[1] >= floor_y - 0.05);
}

#[test]
fn high_land_limit_stays_airborne_on_ascent_and_lands_on_descent() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };
    let category = 0x18;
    let tris = [
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, 20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
    ];
    let rays = TriangleIndex::new(tris.map(|vertices| SceneTriangle {
        vertices,
        mask: category,
        surface: 0,
    }))
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: tris.iter().flatten().map(|p| p.map(|a| a as f32)).collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 4, 5],
                    wings: [-1; 3],
                    mask: category,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        category,
    )
    .unwrap();
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap(),
    );
    let mut mover = Mover::new(
        MoverSettings::default(),
        world,
        [0.0, 0.5, 0.0],
        0,
        category,
    )
    .unwrap();
    let mut active = BTreeMap::new();
    active.insert(
        ModifierKey {
            instance: 1,
            state: 1,
            slot: 0,
        },
        Modifier {
            index: 36,
            operation: Operation::Set,
            value: 99_999.0,
            priority: 10.0,
        },
    );
    mover.track_modifiers(1, &active);
    mover.queue_velocity_change(1, VelocityChange::SetVelocity([0.0, 5.0, 0.0]));
    mover
        .step(
            &rays,
            Command {
                frame: 1,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(
        mover.posture.ground() != Ground::Standing,
        "slot 36=99999 must stay airborne while ascending (vy > LAND_SPEED)"
    );
    // Drop back down onto floor while slot 36=99999 is still active
    for frame in 2..=80u32 {
        mover.track_modifiers(frame, &active);
        mover
            .step(
                &rays,
                Command {
                    frame,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
    }
    assert!(
        mover.posture.ground() == Ground::Standing,
        "slot 36=99999 must land cleanly on descent instead of getting stuck in terrain, y={}",
        mover.pose().position[1]
    );
}
