use std::{collections::BTreeSet, fs::File, io::BufReader, path::PathBuf, sync::Arc};

use orpheus_collision::{
    collision_cache::read_movement_cache,
    collision_scene::{BreakableState, CollisionScene},
    contact_gjk::sweep::MeshProbe,
    contact_world::ContactWorld,
};
use orpheus_physics::{
    mover::Mover,
    mover_posture::IN_AIR,
    mover_settings::MoverSettings,
    surface_mask::{MOVER_CATEGORY, NOT_GROUND},
};
use orpheus_wire::commands::{Command, JUMP};

#[derive(Debug, Clone)]
struct RailingSite {
    floor_pos: [f64; 3],
    dir: [f64; 3],
    hit_point: [f64; 3],
    top_y: f64,
    floor_y: f64,
    top_walkable: bool,
}

fn load_0688() -> (CollisionScene, Arc<ContactWorld>, Arc<BreakableState>) {
    let runtime = PathBuf::from(
        std::env::var_os("ORPHEUS_RUNTIME_DIR")
            .expect("ORPHEUS_RUNTIME_DIR must point to a derived 104319 runtime"),
    );
    let col_path = runtime.join("collision/0688.col");
    let file = File::open(&col_path).expect("open 0688.col");
    let cache = read_movement_cache(BufReader::new(file)).expect("read 0688.col");
    let ids = BTreeSet::new();
    let breakables = Arc::new(BreakableState::with_zones(
        &cache.header.breakable_zone_ranges,
    ));
    let scene = CollisionScene::movement_probe(&cache, &ids).expect("movement_probe");
    let world = Arc::new(ContactWorld::from_movement_cache(cache, &ids).expect("contact_world"));
    (scene, world, breakables)
}

fn discover_playable_railings(scene: &CollisionScene, world: &ContactWorld) -> Vec<RailingSite> {
    let dirs = [
        [1.0_f64, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    let mut sites: Vec<RailingSite> = Vec::new();
    let rays = scene.triangles();
    let mut x = 15.0_f64;
    while x <= 78.0 {
        let mut z = -20.0_f64;
        while z <= 50.0 {
            if let Some(floor) = rays.ground(x, z, 12.0, -5.0, MOVER_CATEGORY) {
                if floor.normal[1] > 0.9 && (floor.surface & NOT_GROUND == 0) {
                    let fy = floor.y;
                    for dir in dirs {
                        let waist = [x, fy + 0.75, z];
                        let above = [x, fy + 1.85, z];
                        let Ok(Some(mid_hit)) = scene.cast_ray(waist, dir, 1.2, MOVER_CATEGORY)
                        else {
                            continue;
                        };
                        if mid_hit.normal[1].abs() > 0.25 {
                            continue;
                        }
                        if scene
                            .cast_ray(above, dir, 1.8, MOVER_CATEGORY)
                            .ok()
                            .flatten()
                            .is_some()
                        {
                            continue;
                        }
                        let end = [
                            (waist[0] + dir[0] * 1.2) as f32,
                            waist[1] as f32,
                            (waist[2] + dir[2] * 1.2) as f32,
                        ];
                        let has_world_shape = world
                            .scene_sweep_with_breakables(
                                MeshProbe {
                                    points: &[[0.0; 3]],
                                    radius: 0.01,
                                    start: waist.map(|v| v as f32),
                                    end,
                                    category: MOVER_CATEGORY,
                                },
                                None,
                            )
                            .ok()
                            .flatten()
                            .is_some();
                        if !has_world_shape {
                            continue;
                        }
                        let crest_x = mid_hit.point[0] + dir[0] * 0.08;
                        let crest_z = mid_hit.point[2] + dir[2] * 0.08;
                        let Some(top_hit) =
                            rays.ground(crest_x, crest_z, fy + 2.0, fy + 0.4, MOVER_CATEGORY)
                        else {
                            continue;
                        };
                        let rail_h = top_hit.y - fy;
                        if !(0.65..=1.45).contains(&rail_h) {
                            continue;
                        }
                        if sites.iter().any(|s| {
                            (s.hit_point[0] - mid_hit.point[0])
                                .hypot(s.hit_point[2] - mid_hit.point[2])
                                < 2.0
                        }) {
                            continue;
                        }
                        sites.push(RailingSite {
                            floor_pos: [x, fy, z],
                            dir,
                            hit_point: mid_hit.point,
                            top_y: top_hit.y,
                            floor_y: fy,
                            top_walkable: top_hit.normal[1] > 0.85
                                && (top_hit.surface & NOT_GROUND == 0),
                        });
                    }
                }
            }
            z += 1.0;
        }
        x += 1.0;
    }
    sites
}

/// Standing/jumping/turning on playable Practice Range railings (both breakable
/// and unbreakable) must neither shatter the railing under ordinary movement nor
/// let the character capsule tunnel horizontally beneath the railing crest.
#[test]
#[ignore = "tier:t3a-runtime: requires derived 104319 Practice Range 0688.col"]
fn practice_range_railing_jump_and_turn_never_shatters_or_tunnels() {
    let (scene, world, breakables) = load_0688();
    let rays = scene.triangles();
    let sites = discover_playable_railings(&scene, &world);
    assert!(
        sites.len() >= 20,
        "expected >= 20 playable railings on 0688.col, found {}",
        sites.len()
    );

    let settings = MoverSettings::default();
    let dt = 0.016_f64;

    for (idx, site) in sites.iter().enumerate() {
        let base_yaw =
            (site.dir[0].atan2(site.dir[2]) * (65536.0 / std::f64::consts::TAU)).round() as i32;
        let signed_dist = |p: [f64; 3]| -> f64 {
            (p[0] - site.hit_point[0]) * site.dir[0] + (p[2] - site.hit_point[2]) * site.dir[2]
        };

        // 1. Pressed against railing side + Jump + Yaw turn + diagonal W/A/D:
        //    ordinary movement/jumping must never shatter a railing or allow the
        //    capsule bottom to cross beneath the railing crest.
        let side_patterns: [(&str, [f64; 3], i32, i8, i8); 3] = [
            ("side_turn_right_wd", site.floor_pos, 1800, 127, 127),
            ("side_turn_left_wa", site.floor_pos, -1800, 127, -127),
            (
                "side_hop_into_rail",
                [
                    site.hit_point[0] - site.dir[0] * 0.62,
                    site.floor_y,
                    site.hit_point[2] - site.dir[2] * 0.62,
                ],
                1200,
                127,
                90,
            ),
        ];

        for (name, start, yaw_step, fwd, right) in side_patterns {
            breakables.clear();
            let mut mover = Mover::new(
                settings,
                Arc::clone(&world),
                start,
                base_yaw,
                MOVER_CATEGORY,
            )
            .expect("mover");
            mover.set_breakables(Arc::clone(&breakables));
            let mut was_front = signed_dist(mover.pose().position) <= -0.10;
            let mut peak_cap_bottom = f64::from(mover.contact_capsule().position[1]);

            for frame in 1..=90u32 {
                let yaw = base_yaw.wrapping_add((frame as i32).wrapping_mul(yaw_step));
                let cmd = Command {
                    frame,
                    yaw,
                    forward: fwd,
                    right: if frame % 16 < 8 { right } else { -right },
                    buttons: if frame % 2 == 1 { JUMP } else { 0 },
                    ..Command::default()
                };
                mover.step(rays, cmd, dt, |_, _| {}).expect("step");
                assert_eq!(
                    breakables.broken_count(),
                    0,
                    "site #{idx} ({name}) frame {frame}: ordinary jump+turn must not shatter railings"
                );
                let cur = mover.pose().position;
                let cur_s = signed_dist(cur);
                let cap_bottom = f64::from(mover.contact_capsule().position[1]);
                if cur_s <= -0.10 {
                    was_front = true;
                    peak_cap_bottom = cap_bottom;
                } else if was_front {
                    peak_cap_bottom = peak_cap_bottom.max(cap_bottom);
                    if cur_s >= 0.15 {
                        if peak_cap_bottom < site.top_y - 0.02 {
                            let ray_y = (site.floor_y + site.top_y) * 0.5;
                            let a = [
                                cur[0] - site.dir[0] * (cur_s + 0.35),
                                ray_y,
                                cur[2] - site.dir[2] * (cur_s + 0.35),
                            ];
                            let blocked = scene
                                .cast_ray(a, site.dir, cur_s + 0.45, MOVER_CATEGORY)
                                .ok()
                                .flatten()
                                .is_some();
                            assert!(
                                !blocked,
                                "site #{idx} ({name}) f={frame}: capsule tunneled under railing crest (peak_cap_bot={peak_cap_bottom:.3} < top_y={:.3}) pos={cur:?}",
                                site.top_y
                            );
                        }
                        was_front = false;
                    }
                }
            }
        }

        // 2. Starting ON TOP of a flat walkable railing + Jump + Yaw turn + diagonal walk:
        //    ordinary landing/turning on top must never shatter the railing beneath the player.
        if site.top_walkable {
            breakables.clear();
            let top_start = [
                site.hit_point[0] + site.dir[0] * 0.05,
                site.top_y + 0.01,
                site.hit_point[2] + site.dir[2] * 0.05,
            ];
            let mut mover = Mover::new(
                settings,
                Arc::clone(&world),
                top_start,
                base_yaw,
                MOVER_CATEGORY,
            )
            .expect("mover");
            mover.set_breakables(Arc::clone(&breakables));
            for frame in 1..=70u32 {
                let (yaw, fwd, right, buttons) = if frame <= 5 {
                    (base_yaw, 0, 0, 0)
                } else {
                    (
                        base_yaw.wrapping_add(((frame - 5) as i32) * 1600),
                        127,
                        if frame % 16 < 8 { 127 } else { -127 },
                        if frame == 6 || frame == 40 { JUMP } else { 0 },
                    )
                };
                mover
                    .step(
                        rays,
                        Command {
                            frame,
                            yaw,
                            forward: fwd,
                            right,
                            buttons,
                            ..Command::default()
                        },
                        dt,
                        |_, _| {},
                    )
                    .expect("step");
                assert_eq!(
                    breakables.broken_count(),
                    0,
                    "site #{idx} top_jump_turn f={frame}: jumping/turning on railing top shattered it (air={})",
                    mover.pose().flags & IN_AIR != 0
                );
            }
        }
    }
}
