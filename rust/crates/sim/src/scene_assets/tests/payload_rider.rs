use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Dorado room"]
fn prepared_payload_rider_stays_on_live_cart() {
    use crate::{
        commands::Command,
        game_combat::PlayerBodyState,
        game_heroes::SOLDIER,
        game_replication::BodyId,
        mover_ground::{GroundProbe, ProbePose},
        mover_settings::{MoverSettings, SOLDIER_BODY},
        pvp_mode::{MODE_ESCORT, START_IMMEDIATELY},
        room_primitives::RiderCarry,
    };
    use std::time::Duration;

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-layer-support-v1.json"
    ))
    .unwrap();
    let expected = &fixture["prepared_room"];
    let ticks = expected["carry_ticks"].as_u64().unwrap() as u32;
    let error_limit = expected["maximum_anchor_error"].as_f64().unwrap();
    let travel_minimum = expected["minimum_horizontal_travel"].as_f64().unwrap();

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let map = maps
        .game_map(0x0800_0000_0000_02c3, MODE_ESCORT, "Escort", false, &[6, 6])
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let base = *scene.movers.require_for_body(SOLDIER_BODY).unwrap();
    let category = mover_category(scene.map(), 1);
    let probe = GroundProbe::new(&base).unwrap();
    let rays = Arc::clone(&scene.ground);
    let room_tick = |scene: &mut PreparedScene, frame, ms| {
        let now = Duration::from_millis(ms);
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, frame, now).unwrap();
    };
    let base_tick = crate::game_clock::FIRST_TICK;
    for (offset, ms) in [(0, 0), (1, 30_000), (2, 75_000), (3, 75_016)] {
        room_tick(&mut scene, base_tick + offset, ms);
    }
    let start = scene.payload_round().unwrap().pose();
    let contacts = scene.simulation().payload_contacts().unwrap();
    let centre_probe = GroundProbe::new(&MoverSettings {
        ground_circle_rays: 0,
        ..base
    })
    .unwrap();
    let cart_support = |probe: &GroundProbe, feet| {
        let support = probe
            .probe(
                rays.triangles(),
                contacts.world(),
                &base,
                ProbePose {
                    feet,
                    velocity: [0.0; 3],
                    spring: 0.0,
                    crouched: false,
                    airborne: false,
                },
                0.016,
                category,
            )
            .unwrap();
        let shape = support.supporting_shape?;
        support.ground.filter(|_| contacts.is_cart_shape(shape))
    };
    let centre = (0..=12)
        .rev()
        .find_map(|height| {
            let mut feet = start.position;
            feet[1] += f64::from(height) * 0.25;
            feet[1] = cart_support(&centre_probe, feet)?.y;
            Some(feet)
        })
        .expect("walkable deck at the cart's authored initial pose");
    let edge = (0..16)
        .find_map(|ray| {
            let angle = f64::from(ray) * std::f64::consts::TAU / 16.0;
            let (dz, dx) = angle.sin_cos();
            let mut last_ground = cart_support(&centre_probe, centre)?;
            for step in 1..=140 {
                let distance = f64::from(step) * 0.02;
                let [nx, ny, nz] = last_ground.normal;
                let mut feet = [
                    centre[0] + distance * dx,
                    last_ground.y - 0.02 * (nx * dx + nz * dz) / ny,
                    centre[2] + distance * dz,
                ];
                if let Some(ground) = cart_support(&centre_probe, feet) {
                    last_ground = ground;
                    continue;
                }
                feet[1] = cart_support(&probe, feet)?.y;
                return Some(feet);
            }
            None
        })
        .expect("deck edge reachable by the disc but clear of the centre ray");
    let riders = [centre, edge].map(|feet| {
        let mut mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 1, feet, 0)
            .unwrap();
        mover
            .step(
                rays.triangles(),
                Command {
                    frame: base_tick + 3,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        (
            RiderCarry::local_anchor(start, mover.pose().position),
            mover,
        )
    });
    let riders: Vec<_> = riders
        .into_iter()
        .zip(0_u8..)
        .map(|((anchor, mover), slot)| {
            let rider = BodyId {
                entity: 0xa000_0100 + u32::from(slot),
                generation: 1,
            };
            scene
                .simulation_mut()
                .spawn_player_body(PlayerBodyState::new(
                    rider,
                    u32::from(slot) + 1,
                    slot,
                    1,
                    SOLDIER,
                    mover,
                    None,
                    base_tick + 3,
                    None,
                ))
                .unwrap();
            (rider, anchor)
        })
        .collect();
    let mut max_error = 0.0_f64;
    for offset in 4..=3 + ticks {
        let frame = base_tick + offset;
        room_tick(&mut scene, frame, 75_016 + 16 * u64::from(offset - 3));
        let cart_pose = scene.payload_round().unwrap().pose();
        for &(rider, anchor) in &riders {
            let expected = RiderCarry::world_target(cart_pose, anchor);
            let mover = &mut scene.simulation_mut().player_body_mut(rider).unwrap().mover;
            let command = Command {
                frame,
                ..Command::default()
            };
            mover
                .step(rays.triangles(), command, 0.016, |_, _| {})
                .unwrap();
            let pose = mover.pose();
            let [x, y, z] = pose.position;
            let error = (x - expected[0])
                .hypot(y - expected[1])
                .hypot(z - expected[2]);
            assert!(
                error < error_limit,
                "rider {rider:?} frame {frame}: {:?}, expected {expected:?}",
                pose.position
            );
            assert_eq!(
                pose.flags & crate::mover_posture::IN_AIR,
                0,
                "rider {rider:?} frame {frame}"
            );
            max_error = max_error.max(error);
        }
    }
    let end = scene.payload_round().unwrap().pose();
    let meters = (end.position[0] - start.position[0]).hypot(end.position[2] - start.position[2]);
    assert!(meters > travel_minimum, "the cart advanced {meters} m");
    eprintln!("Dorado advanced {meters:.3} m; maximum rider error {max_error:.6} m");
}
