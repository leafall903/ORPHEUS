//! Offline 104319 map geometry miner for the 8 §9.3 high-risk terrain categories.
//!
//! Identifies target maps strictly by CASC GUID (locale-agnostic).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::f64::consts::TAU;

use orpheus_sim::collision_scene::{BreakableState, CollisionScene};
use orpheus_sim::game_content::{GameMap, MapCatalog};
use orpheus_sim::map_environment::EnvironmentCatalog;
use orpheus_sim::navigation::{GroundQuery, PathOptions, walkable_ground};
use orpheus_sim::scene_assets::{MOVER_CATEGORY, SceneAssets, weapon_terrain_category};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug)]
pub struct TargetMapSpec {
    pub tag: &'static str,
    pub map_guid: u64,
    pub mode_guid: u64,
}

/// Six canonical 104319 maps from §9.3 identified strictly by CASC GUID.
pub const TARGET_MAPS: &[TargetMapSpec] = &[
    TargetMapSpec {
        tag: "0x0688",
        map_guid: orpheus_sim::game_content::PRACTICE_RANGE_MAP,
        mode_guid: orpheus_sim::game_content::PRACTICE_RANGE_MODE,
    },
    TargetMapSpec {
        tag: "0x00D4",
        map_guid: 0x0800_0000_0000_00D4,
        mode_guid: orpheus_sim::pvp_mode::MODE_HYBRID,
    },
    TargetMapSpec {
        tag: "0x02AF",
        map_guid: 0x0800_0000_0000_02AF,
        mode_guid: orpheus_sim::pvp_mode::MODE_HYBRID,
    },
    TargetMapSpec {
        tag: "0x0662",
        map_guid: 0x0800_0000_0000_0662,
        mode_guid: orpheus_sim::pvp_mode::MODE_CONTROL,
    },
    TargetMapSpec {
        tag: "0x066D",
        map_guid: 0x0800_0000_0000_066D,
        mode_guid: orpheus_sim::pvp_mode::MODE_CONTROL,
    },
    TargetMapSpec {
        tag: "0x069E",
        map_guid: 0x0800_0000_0000_069E,
        mode_guid: orpheus_sim::pvp_mode::MODE_CONTROL,
    },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum HazardCategory {
    #[serde(rename = "UnbreakableRailing")]
    UnbreakableRailing,
    #[serde(rename = "BreakableRailing")]
    BreakableRailing,
    #[serde(rename = "CliffEdge")]
    CliffEdge,
    #[serde(rename = "SteepSlope")]
    SteepSlope,
    #[serde(rename = "LowCeiling")]
    LowCeiling,
    #[serde(rename = "CornerDoorway")]
    CornerDoorway,
    #[serde(rename = "HighLowEdge")]
    HighLowEdge,
    #[serde(rename = "PlatformJumpPad")]
    PlatformJumpPad,
}

impl HazardCategory {
    pub fn all() -> [Self; 8] {
        [
            Self::UnbreakableRailing,
            Self::BreakableRailing,
            Self::CliffEdge,
            Self::SteepSlope,
            Self::LowCeiling,
            Self::CornerDoorway,
            Self::HighLowEdge,
            Self::PlatformJumpPad,
        ]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HazardAnchor {
    pub id: String,
    pub category: HazardCategory,
    pub map_guid: String,
    pub mode_guid: String,
    pub position: [f64; 3],
    pub yaw_deg: f64,
    pub pitch_deg: f64,
}

#[derive(Clone, Debug)]
pub struct MinedMap {
    pub spec: TargetMapSpec,
    pub map: GameMap,
    pub anchors: Vec<HazardAnchor>,
    pub counts: BTreeMap<HazardCategory, usize>,
    pub samples_scanned: usize,
}

fn planar_dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

fn can_accept(existing: &[HazardAnchor], candidate: [f64; 3], min_sep: f64) -> bool {
    existing
        .iter()
        .all(|a| planar_dist(a.position, candidate) >= min_sep)
}

pub fn load_game_map(catalog: &MapCatalog, spec: TargetMapSpec) -> Option<GameMap> {
    if spec.map_guid == orpheus_sim::game_content::PRACTICE_RANGE_MAP {
        return Some(
            catalog
                .game_map(spec.map_guid, spec.mode_guid, "", false, &[1, 0])
                .unwrap_or_else(GameMap::practice_range),
        );
    }
    catalog.game_map(spec.map_guid, spec.mode_guid, "", false, &[6, 6])
}

pub fn mine_map_hazards(
    spec: TargetMapSpec,
    map: GameMap,
    assets: &SceneAssets,
    env_catalog: &EnvironmentCatalog,
    max_per_category: usize,
) -> Result<MinedMap, String> {
    let prepared = assets
        .prepare(map.clone())
        .map_err(|e| format!("prepare {}: {e}", spec.tag))?;
    let ground = prepared.ground_scene();
    let combat = prepared.combat_rays_scene();
    let weapon_cat = weapon_terrain_category(combat);
    let agent = orpheus_sim::mover_settings::MoverSettings::default().nav_agent(MOVER_CATEGORY);
    let _opts = PathOptions::default();

    let bfs_key = |p: [f64; 3]| -> (i32, i32, i32) {
        (
            (p[0] / 2.5).round() as i32,
            (p[1] / 1.5).round() as i32,
            (p[2] / 2.5).round() as i32,
        )
    };
    let mut visited: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
    let mut queue: VecDeque<[f64; 3]> = VecDeque::new();
    let mut samples: Vec<[f64; 3]> = Vec::new();
    let seed_spawns: Vec<[f64; 3]> = if map.spawns.is_empty() {
        vec![[0.0, 1.0, 0.0]]
    } else {
        map.spawns.iter().map(|s| s.position).collect()
    };
    for raw_spawn in seed_spawns {
        let seed = match walkable_ground(ground, &agent, raw_spawn[0], raw_spawn[2], 12.0, -8.0) {
            GroundQuery::Walkable(hit) => [raw_spawn[0], hit.y, raw_spawn[2]],
            _ => raw_spawn,
        };
        if visited.insert(bfs_key(seed)) {
            queue.push_back(seed);
        }
    }

    while let Some(cur) = queue.pop_front() {
        samples.push(cur);
        if samples.len() >= 900 {
            break;
        }
        for (dx, dz) in [(2.5, 0.0), (-2.5, 0.0), (0.0, 2.5), (0.0, -2.5)] {
            let nx = cur[0] + dx;
            let nz = cur[2] + dz;
            if let GroundQuery::Walkable(hit) =
                walkable_ground(ground, &agent, nx, nz, cur[1] + 2.5, cur[1] - 3.5)
            {
                let dist = dx.hypot(dz);
                let ray_dir = [dx / dist, 0.0, dz / dist];
                let check_y = cur[1].max(hit.y) + 1.2;
                let blocked_by_wall = ground
                    .cast_ray(
                        [cur[0], check_y, cur[2]],
                        ray_dir,
                        dist,
                        orpheus_collision::surface_mask::TEAM_0_MOVER_CATEGORY,
                    )
                    .ok()
                    .flatten()
                    .is_some_and(|wh| {
                        let dot_rn = ray_dir[0] * wh.normal[0] + ray_dir[2] * wh.normal[2];
                        wh.distance < dist - 0.1 && dot_rn < 0.0
                    });
                if blocked_by_wall {
                    continue;
                }
                let next = [nx, hit.y, nz];
                if visited.insert(bfs_key(next)) {
                    queue.push_back(next);
                }
            }
        }
    }

    let mut by_cat: BTreeMap<HazardCategory, Vec<HazardAnchor>> = BTreeMap::new();
    for cat in HazardCategory::all() {
        by_cat.insert(cat, Vec::new());
    }
    let map_hex = format!("0x{:016X}", spec.map_guid);
    let mode_hex = format!("0x{:016X}", spec.mode_guid);
    let breakables = BreakableState::new();
    let dirs_8: Vec<(f64, f64, f64)> = (0..8)
        .map(|i| {
            let deg = i as f64 * 45.0;
            let (s, c) = deg.to_radians().sin_cos();
            (deg, s, c)
        })
        .collect();

    let push_anchor = |by_cat: &mut BTreeMap<HazardCategory, Vec<HazardAnchor>>,
                       cat: HazardCategory,
                       pos: [f64; 3],
                       yaw_deg: f64,
                       pitch_deg: f64| {
        let list = by_cat.entry(cat).or_default();
        if list.len() >= max_per_category || !can_accept(list, pos, 3.0) {
            return;
        }
        let idx = list.len() + 1;
        list.push(HazardAnchor {
            id: format!("{}-{cat:?}-{idx}", spec.tag),
            category: cat,
            map_guid: map_hex.clone(),
            mode_guid: mode_hex.clone(),
            position: pos,
            yaw_deg,
            pitch_deg,
        });
    };

    // Mine PlatformJumpPad directly from derived MapEnvironment.
    let env = env_catalog.for_map(spec.map_guid);
    for plat in env.moving_platforms() {
        push_anchor(
            &mut by_cat,
            HazardCategory::PlatformJumpPad,
            [
                plat.start[0],
                plat.start[1] + plat.half_extents[1],
                plat.start[2],
            ],
            0.0,
            0.0,
        );
    }
    for pad in env.jump_pads() {
        push_anchor(
            &mut by_cat,
            HazardCategory::PlatformJumpPad,
            pad.position,
            0.0,
            0.0,
        );
    }

    for &pos in &samples {
        let feet_up = [pos[0], pos[1] + 0.9, pos[2]];
        let eye = [pos[0], pos[1] + 1.5, pos[2]];
        let above = [pos[0], pos[1] + 2.2, pos[2]];

        // LowCeiling: ceiling hit in [2.2, 3.8]m.
        if let Some(hit) = ground
            .cast_ray(eye, [0.0, 1.0, 0.0], 2.5, MOVER_CATEGORY)
            .ok()
            .flatten()
        {
            let ceil_h = (hit.point[1] - pos[1]).abs();
            if (2.2..=3.8).contains(&ceil_h) {
                push_anchor(&mut by_cat, HazardCategory::LowCeiling, pos, 0.0, 20.0);
            }
        }

        // SteepSlope: ground normal Y in [0.70, 0.91] (~25-45 deg).
        if let Some(hit) = ground
            .cast_ray(
                [pos[0], pos[1] + 0.8, pos[2]],
                [0.0, -1.0, 0.0],
                1.6,
                MOVER_CATEGORY,
            )
            .ok()
            .flatten()
        {
            if (0.70..=0.91).contains(&hit.normal[1]) {
                let yaw_deg = hit.normal[0].atan2(hit.normal[2]).to_degrees();
                push_anchor(&mut by_cat, HazardCategory::SteepSlope, pos, yaw_deg, 0.0);
            }
        }

        // Directional probes for railings, breakables, cliffs, high/low, corners.
        let mut wall_hits = 0usize;
        for &(deg, sx, cz) in &dirs_8 {
            let dir = [sx, 0.0, cz];
            // Unbreakable waist-high railing: blocked by a genuinely vertical barrier
            // (|normal.y| < 0.3, NOT a walkable staircase/ramp) at 0.9m within 1.5m,
            // open above at 2.2m, with a steep drop (>= 2.5m or void) beyond.
            let mid_hit = ground
                .cast_ray(feet_up, dir, 1.5, MOVER_CATEGORY)
                .ok()
                .flatten();
            let high_hit = ground
                .cast_ray(above, dir, 2.2, MOVER_CATEGORY)
                .ok()
                .flatten();
            if mid_hit.is_some() {
                wall_hits += 1;
            }
            let is_vertical_barrier = mid_hit.is_some_and(|h| h.normal[1].abs() < 0.3);
            if is_vertical_barrier && high_hit.is_none() {
                let wp = combat.cast_weapon_ray(feet_up, dir, 2.4, weapon_cat, Some(&breakables));
                let is_breakable = wp.ok().is_some_and(|h| !h.breakables.is_empty());
                let beyond_x = pos[0] + sx * 2.8;
                let beyond_z = pos[2] + cz * 2.8;
                let drop_beyond = ground
                    .cast_ray(
                        [beyond_x, pos[1] + 0.8, beyond_z],
                        [0.0, -1.0, 0.0],
                        8.0,
                        MOVER_CATEGORY,
                    )
                    .ok()
                    .flatten();
                let has_drop = drop_beyond.is_none_or(|h| pos[1] - h.point[1] >= 2.5);
                if !is_breakable && has_drop {
                    push_anchor(
                        &mut by_cat,
                        HazardCategory::UnbreakableRailing,
                        pos,
                        deg,
                        -10.0,
                    );
                }
            }

            // Breakable railing/prop within 0.8..=2.6m (reachable by both shots and melee).
            if let Ok(wh) = combat.cast_weapon_ray(eye, dir, 2.8, weapon_cat, Some(&breakables)) {
                if let Some((dist, _)) = wh.breakables.first() {
                    if (0.8..=2.6).contains(dist) {
                        push_anchor(&mut by_cat, HazardCategory::BreakableRailing, pos, deg, 0.0);
                    }
                }
            }

            // Cliff / High-Low probes at 2.5m forward.
            let probe_x = pos[0] + sx * 2.5;
            let probe_z = pos[2] + cz * 2.5;
            let drop = ground
                .cast_ray(
                    [probe_x, pos[1] + 0.8, probe_z],
                    [0.0, -1.0, 0.0],
                    10.0,
                    MOVER_CATEGORY,
                )
                .ok()
                .flatten();
            match drop {
                None => push_anchor(&mut by_cat, HazardCategory::CliffEdge, pos, deg, -15.0),
                Some(hit) if pos[1] - hit.point[1] > 4.0 => {
                    push_anchor(&mut by_cat, HazardCategory::CliffEdge, pos, deg, -20.0);
                }
                Some(hit) if pos[1] - hit.point[1] > 2.5 => {
                    push_anchor(&mut by_cat, HazardCategory::HighLowEdge, pos, deg, -15.0);
                }
                _ => {}
            }
        }
        if wall_hits >= 3 {
            push_anchor(&mut by_cat, HazardCategory::CornerDoorway, pos, 0.0, 0.0);
        }
    }

    let mut counts = BTreeMap::new();
    let mut anchors = Vec::new();
    for cat in HazardCategory::all() {
        let list = by_cat.remove(&cat).unwrap_or_default();
        counts.insert(cat, list.len());
        anchors.extend(list);
    }

    let _ = (TAU, std::any::type_name::<CollisionScene>());
    Ok(MinedMap {
        spec,
        map,
        anchors,
        counts,
        samples_scanned: samples.len(),
    })
}
