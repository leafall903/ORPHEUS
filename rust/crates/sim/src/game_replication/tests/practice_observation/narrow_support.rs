use super::*;

fn practice_range_scene() -> PreparedScene {
    let runtime = crate::test_support::runtime::shared_runtime_104319();
    let assets = SceneAssets::load(runtime.root_dir()).unwrap();
    let map = runtime
        .maps()
        .game_map(
            crate::game_content::PRACTICE_RANGE_MAP,
            crate::game_content::PRACTICE_RANGE_MODE,
            "Practice Range",
            false,
            &[1],
        )
        .unwrap_or_else(GameMap::practice_range);
    let mut scene = assets.prepare(map.clone()).unwrap();
    scene.simulation_mut().seat_bots(&map, 1);
    scene
}

/// A body left alone on a narrow top beside a higher ledge must come to rest.
/// It used to climb to the support, lose it to the ledge, fall and repeat.
#[test]
#[ignore = "tier:t3a-runtime: requires the private 104319 hero catalog and range"]
fn prepared_idle_body_rests_beside_a_higher_ledge() {
    let scene = practice_range_scene();
    let body = scene
        .heroes()
        .heroes()
        .find(|hero| hero.body != 0)
        .expect("at least one playable hero body in the prepared roster")
        .body;
    let rays = scene.movement_index();
    let dt = crate::game_clock::TICK_PERIOD.as_secs_f64();
    for start in [[31.0, 1.55, 15.9], [36.6, -3.70, 52.6], [41.4, 9.48, 48.2]] {
        let mut mover = scene
            .player_spawn_mover_at(body, 0, start, 0)
            .expect("a body on the narrow top");
        let mut heights = Vec::new();
        for frame in 1..=300 {
            let command = Command {
                frame,
                ..Command::default()
            };
            mover.step(rays, command, dt, |_, _| {}).unwrap();
            if frame > 200 {
                heights.push(mover.pose().position[1]);
            }
        }
        let low = heights.iter().copied().fold(f64::MAX, f64::min);
        let high = heights.iter().copied().fold(f64::MIN, f64::max);
        assert!(high - low < 0.002, "{start:?} moves {:.3} m", high - low);
    }
}

/// Standing, micro-moving, and jumping on the Practice Range target hero
/// pedestal (placeable 586) and walking against the console (placeable 267)
/// must use their derived `.00C` scene collision shapes without jitter,
/// grounded/airborne flapping, or fall-through.
#[test]
#[ignore = "tier:t3a-runtime: requires derived 104319 Practice Range scene collision"]
fn prepared_practice_range_pedestal_and_console_are_solid_and_stable() {
    use orpheus_physics::mover_posture::IN_AIR;
    let scene = practice_range_scene();
    assert!(
        scene
            .map()
            .scene_collision
            .iter()
            .any(|row| row.placeable == 586),
        "Practice Range must load static scene collision for target pedestal 586"
    );
    assert!(
        scene
            .map()
            .scene_collision
            .iter()
            .any(|row| row.placeable == 267),
        "Practice Range must load static scene collision for target console 267"
    );
    let body = scene
        .heroes()
        .heroes()
        .find(|hero| hero.body != 0)
        .expect("playable hero")
        .body;
    let rays = scene.movement_index();
    let dt = crate::game_clock::TICK_PERIOD.as_secs_f64();

    // 1. Target pedestal [34.24, 1.992, 22.97] has a flat walkable top at y ~ 2.142m.
    let pedestal = [34.24, 1.992, 22.97];
    let top_hit = rays
        .ground(
            pedestal[0],
            pedestal[2],
            pedestal[1] + 2.0,
            pedestal[1] - 1.0,
            0x10,
        )
        .expect("pedestal top ground hit");
    assert!(
        top_hit.y > 2.12 && top_hit.y < 2.20 && top_hit.normal[1] > 0.99,
        "expected flat pedestal plateau near y=2.142m, got {top_hit:?}"
    );

    // 2. Walk from surrounding floor onto the pedestal, stand, micro-move, and jump/land
    //    for 120 frames: Y jitter <= 2cm during settled standing, zero air flapping, no fall-through.
    let mut mover = scene
        .player_spawn_mover_at(body, 0, [pedestal[0], 2.0, pedestal[2] - 1.2], 0)
        .expect("spawn mover beside pedestal");
    for frame in 1..=14u32 {
        mover
            .step(
                rays,
                Command {
                    frame,
                    forward: 127,
                    ..Command::default()
                },
                dt,
                |_, _| {},
            )
            .unwrap();
    }
    assert!(
        mover.pose().position[1] > 2.12,
        "walking onto pedestal must climb onto y=2.142 plateau, got {:?}",
        mover.pose().position
    );

    let mut settle_min_y = f64::INFINITY;
    let mut settle_max_y = f64::NEG_INFINITY;
    let mut air_flips = 0u32;
    let mut prev_air = mover.pose().flags & IN_AIR != 0;
    for frame in 15..=134u32 {
        let (fwd, right, buttons) = if (44..56).contains(&frame) {
            (20i8, 10i8, 0u32)
        } else if frame == 74 {
            (0, 0, crate::commands::JUMP)
        } else {
            (0, 0, 0)
        };
        mover
            .step(
                rays,
                Command {
                    frame,
                    forward: fwd,
                    right,
                    buttons,
                    ..Command::default()
                },
                dt,
                |_, _| {},
            )
            .unwrap();
        let pose = mover.pose();
        let air = pose.flags & IN_AIR != 0;
        if (20..73).contains(&frame) {
            if air != prev_air {
                air_flips += 1;
            }
            settle_min_y = settle_min_y.min(pose.position[1]);
            settle_max_y = settle_max_y.max(pose.position[1]);
        }
        assert!(
            pose.position[1] >= 2.10,
            "frame {frame}: must not clip/fall through pedestal (pos={:?})",
            pose.position
        );
        prev_air = air;
    }
    assert_eq!(air_flips, 0, "must not flap grounded/airborne on pedestal");
    assert!(
        settle_max_y - settle_min_y <= 0.02,
        "pedestal standing Y jitter {:.4}m exceeds 2cm ({settle_min_y:.4}..{settle_max_y:.4})",
        settle_max_y - settle_min_y
    );
    assert_eq!(
        mover.pose().flags & IN_AIR,
        0,
        "mover must land cleanly back on pedestal after jump"
    );
    assert!(
        (mover.pose().position[1] - top_hit.y).abs() <= 0.02,
        "landed height {:?} must match pedestal plateau {:.3}",
        mover.pose().position,
        top_hit.y
    );

    // 3. Console [34.62, 1.994, 17.86] must block horizontal walk-through.
    let console = [34.62, 1.994, 17.86];
    let console_top = rays
        .ground(
            console[0],
            console[2],
            console[1] + 2.5,
            console[1] - 0.5,
            0x10,
        )
        .expect("console top collision hit");
    assert!(
        console_top.y > 2.8,
        "console 267 must have solid collision above floor, got {console_top:?}"
    );
    let mut blocker_test = scene
        .player_spawn_mover_at(body, 0, [console[0], 2.0, console[2] - 1.5], 0)
        .expect("spawn mover in front of console");
    for frame in 1..=60u32 {
        blocker_test
            .step(
                rays,
                Command {
                    frame,
                    forward: 127,
                    ..Command::default()
                },
                dt,
                |_, _| {},
            )
            .unwrap();
    }
    let final_pos = blocker_test.pose().position;
    let dist_to_console = (final_pos[0] - console[0]).hypot(final_pos[2] - console[2]);
    assert!(
        dist_to_console >= 0.45,
        "console 267 must block player capsule from clipping into its center (dist={dist_to_console:.3}m pos={final_pos:?})"
    );
}
