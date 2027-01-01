use super::*;

#[test]
fn tesla_arc_reselects_only_living_opponents_in_the_forward_volume() {
    let mut s = Scenario::combat([
        (1, [1., 2., 6.]),
        (1, [3., 2., 8.]),
        (0, [1., 2., 5.]),
        (1, [1., 2., 1.]),
        (1, [1., 2., 14.]),
    ]);
    let owner = s.id.entity;
    let arc = |s: &Scenario| {
        s.room
            .spatial_frame()
            .unwrap()
            .cone_targets(owner, EYE, FORWARD, 8., 40., 0., true, 2)
            .unwrap()
    };
    let targets = arc(&s);
    assert_eq!(targets, s.bots[..2]);
    let changes: Vec<_> = targets.into_iter().map(|t| (t, None)).collect();
    s.contact(owner, 0, 15., &changes);
    assert_eq!(s.healths(), [85., 85., 100., 100., 100.]);
    s.contact(owner, 0, 85., &[(s.bots[0], None)]);
    s.move_bot(1, [1., 2., -5.]);
    s.move_bot(4, [1., 2., 7.]);
    s.room.prepare_spatial_frame(s.start + 1).unwrap();
    assert_eq!(arc(&s), [s.bots[4]]);
    s.contact(owner, 1, 15., &[(s.bots[4], None)]);
    assert_eq!(s.healths(), [0., 85., 100., 100., 85.]);
}

#[test]
fn jump_pack_launches_once_while_held_and_gravity_recovers() {
    let contract = fixture!("winston-jump-cycle");
    let mut s = Scenario::at(launch_factory(35, [0., 14., 10.]), []);
    let (base, _) = s.motion(1, 0);
    assert!(s.motion(2, 8).1[1] <= 0.);
    let (mut top, initial) = s.motion(3, 8);
    assert!(
        initial[1] > contract["minimum_up_velocity"].as_f64().unwrap(),
        "{initial:?}"
    );
    let mut previous = initial;
    for i in 4..=70 {
        let (pos, velocity) = s.motion(i, 8);
        assert!(velocity[1] < previous[1], "{i} {velocity:?}");
        top[1] = top[1].max(pos[1]);
        previous = velocity;
    }
    assert!(top[1] - base[1] >= contract["minimum_rise"].as_f64().unwrap());
    assert!(previous[1] < 0.);
    s.motion(71, 0);
    s.motion(72, 8);
    assert!(s.motion(73, 0).1[1] > 5.);
}

#[test]
fn primal_swing_damages_once_and_impacts_the_next_pose_unless_cc_immune() {
    let a = fixture!("winston-primal-knockback")["authored"].take();
    let damage = a["expected_damage"].as_f64().unwrap();
    let delta = [
        0.,
        a["upward_knockback"].as_f64().unwrap(),
        a["horizontal_knockback"].as_f64().unwrap(),
    ];
    for immune in [false, true] {
        let mut s = Scenario::combat([(1, [1., 2., 0.])]);
        let owner = s.id.entity;
        if immune {
            s.room.actor_status_mut(owner).unwrap().cc_immune_until = Some(s.start + 2);
        }
        s.contact(s.bots[0], 0, damage, &[(owner, Some(delta))]);
        assert_eq!(s.hp(), 200. - damage);
        let trace = &s.room.services().combat_impulse_trace;
        assert_eq!(trace.len(), usize::from(!immune));
        if !immune {
            assert_eq!(trace[0], (owner, s.start, delta));
        }
        let (pos, v) = s.motion(1, 0);
        assert_eq!(pos[2] > 3., !immune, "{pos:?} {v:?}");
        assert_eq!(v[1] > 0., !immune);
        let (_, v2) = s.motion(2, 0);
        assert!(v2[2] <= v[2] && v2[1] < v[1]);
    }
}

#[test]
fn projector_intercepts_incoming_fire_only_until_its_last_hit_point() {
    let mut s = Scenario::combat([(1, [1., 2., 9.])]);
    let barrier = 0xc008_7102;
    let owner = s.id.entity;
    s.room.spawn_room_pet(
        s.bots[0],
        1,
        barrier,
        0x0400_0000_0000_7102,
        None,
        [1., 2., 7.],
        0,
        Some(700.),
        None,
        s.start,
    );
    let mut fire = |team, range, amount| {
        s.room
            .intercept_barrier_ray(
                Some(team),
                false,
                EYE,
                FORWARD,
                range,
                amount,
                owner,
                s.start,
                Duration::ZERO,
            )
            .map(|x| x.0)
    };
    assert_eq!(fire(1, 10., 700.), None);
    assert_eq!(fire(0, 1., 700.), None);
    assert_eq!(fire(0, 10., 699.), Some(barrier));
    assert_eq!(fire(0, 10., 1.), Some(barrier));
    assert_eq!(fire(0, 10., 1.), None);
}

#[test]
fn recast_projector_intercepts_fresh_shots_and_retiring_its_owner_clears_it() {
    let mut s = Scenario::combat([(1, [1., 2., 9.])]);
    let owner = s.id.entity;
    // Each new barrier blocks a shot. Only the next shot may hit the exposed target.
    for (index, wire) in [0xc008_7460, 0xc008_7461].into_iter().enumerate() {
        let tick = 2 * index as u32 + 1;
        s.room.spawn_room_pet(
            s.bots[0],
            1,
            wire,
            0x0400_0000_0000_7102,
            None,
            [1., 2., 7.],
            0,
            Some(700.),
            None,
            s.start + tick,
        );
        assert!(
            s.shoot(tick, EYE, 10., round(700.), HitTargetPolicy::default())
                .is_none()
        );
        assert!(
            s.shoot(tick + 1, EYE, 10., round(12.), HitTargetPolicy::default())
                .is_some()
        );
        s.room.advance_deployables(s.start + tick + 1);
        assert_eq!(s.healths(), [100. - 12. * (index + 1) as f64]);
        assert_eq!(s.room.active_room_pets(), 0);
    }
    let wire = 0xc008_7462;
    s.room.spawn_room_pet(
        owner,
        0,
        wire,
        0x0400_0000_0000_7102,
        None,
        [1., 2., 7.],
        0,
        Some(700.),
        None,
        s.start + 5,
    );
    assert!(
        s.shoot(5, EYE, 10., round(12.), HitTargetPolicy::default())
            .is_some()
    );
    assert_eq!(s.healths(), [64.]);
    assert!(s.room.retire_player_body(s.id));
    assert!(s.room.pet(wire).is_none());
    assert_eq!(
        s.room.probe_barrier_ray(Some(1), false, EYE, FORWARD, 10.),
        None
    );
}

#[test]
fn jump_pack_recovers_ground_contact_twice_and_restores_strafing() {
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::{SceneTriangle, TriangleIndex},
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
        mover_posture::IN_AIR,
    };
    let contract = fixture!("winston-jump-cycle");
    let vertices: [Vec3; 3] =
        serde_json::from_value(fixture!("ground-support")["capsule_landing"]["vertices"].clone())
            .unwrap();
    let rays = TriangleIndex::new([SceneTriangle {
        vertices,
        mask: MOVER_CATEGORY,
        surface: 0,
    }])
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: vertices.map(|p| p.map(|v| v as f32)).to_vec(),
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: MOVER_CATEGORY,
                surface: 0,
            }],
        },
        [1.; 3],
        MOVER_CATEGORY,
    )
    .unwrap();
    let floor = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap();
    let mut s = Scenario::at(launch_factory(35, [0., 12., 0.]), []);
    s.room.player_body_mut(s.id).unwrap().mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(vec![floor]).unwrap()),
        [-1., 0., -1.],
        0,
        MOVER_CATEGORY,
    )
    .unwrap();
    let jump = &contract["normal"];
    let presses: Vec<u32> = serde_json::from_value(jump["jump_frames"].clone()).unwrap();
    let mut landings = 0;
    let mut airborne = false;
    let mut peak: f64 = 0.;
    let mut takeoffs = 0;
    // The synthetic velocity uses the default body. Measure ground movement
    // from its actual touchdown within the scenario's observation window.
    let walk = jump["restore_walk_frame"].as_u64().unwrap() as u32;
    let end = jump["end_frame"].as_u64().unwrap() as u32;
    let mut walking = 0;
    for frame in 1..=end {
        // Hold across the first landing. A release is necessary for takeoff two.
        let held = (presses[0]..presses[1] + 60).contains(&frame) || frame == presses[2];
        let strafe = frame >= walk && landings == 2 && walking < 10;
        let (pos, velocity) = s.motion_on(
            &rays,
            frame,
            if held { 8 } else { 0 },
            if strafe { 127 } else { 0 },
        );
        let flying = s.room.player_body(s.id).unwrap().mover.pose().flags & IN_AIR != 0;
        if flying && !airborne {
            assert!(
                velocity[1] > contract["minimum_up_velocity"].as_f64().unwrap(),
                "{frame} {velocity:?}"
            );
            takeoffs += 1;
        }
        peak = peak.max(pos[1]);
        if !flying && airborne {
            assert!(peak > contract["minimum_rise"].as_f64().unwrap());
            assert!(pos[1].abs() < 0.1 && velocity[1].abs() < 0.01);
            landings += 1;
            peak = 0.;
        }
        airborne = flying;
        if strafe {
            assert!(!airborne);
            walking += 1;
            if walking == 10 {
                let speed = contract["normal_speed"].as_f64().unwrap();
                // At yaw zero, positive strafe points along negative world X.
                assert!(
                    pos[0] < -1. && (velocity[0] + speed).abs() < 0.1,
                    "{pos:?} {velocity:?}"
                );
            }
        }
    }
    assert_eq!(jump["valid_jumps"], takeoffs);
    assert_eq!(landings, takeoffs);
    assert_eq!(walking, 10);
}
