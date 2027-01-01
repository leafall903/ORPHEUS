use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use orpheus::collision_index::RayHit;
use orpheus::collision_scene::CollisionScene;
use orpheus::game_content::{GameMap, PRACTICE_RANGE_MAP};
use orpheus::navigation::{
    ClearanceQuery, GroundQuery, NavAgent, PathOptions, PathQuery, capsule_clearance, find_path,
    walkable_ground,
};
use orpheus::scene_assets::{MOVER_CATEGORY, SceneAssets, weapon_terrain_category};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum TerrainCategory {
    #[serde(rename = "T1")]
    T1LowCeiling,
    #[serde(rename = "T2")]
    T2Slope,
    #[serde(rename = "T3")]
    T3Breakable,
    #[serde(rename = "T4")]
    T4Cliff,
    #[serde(rename = "T5")]
    T5CornerPillar,
    #[serde(rename = "T6")]
    T6HighLowGround,
    #[serde(rename = "T7")]
    T7PlatformJumpPad,
    #[serde(rename = "T8")]
    T8SpawnDoorway,
}

impl TerrainCategory {
    pub fn all() -> [Self; 8] {
        [
            Self::T1LowCeiling,
            Self::T2Slope,
            Self::T3Breakable,
            Self::T4Cliff,
            Self::T5CornerPillar,
            Self::T6HighLowGround,
            Self::T7PlatformJumpPad,
            Self::T8SpawnDoorway,
        ]
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::T1LowCeiling => "T1",
            Self::T2Slope => "T2",
            Self::T3Breakable => "T3",
            Self::T4Cliff => "T4",
            Self::T5CornerPillar => "T5",
            Self::T6HighLowGround => "T6",
            Self::T7PlatformJumpPad => "T7",
            Self::T8SpawnDoorway => "T8",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::T1LowCeiling => "Low Ceiling / Upper Floor",
            Self::T2Slope => "Walkable & Steep Slopes",
            Self::T3Breakable => "Breakable Prop / Railing",
            Self::T4Cliff => "Cliff / Lethal Volume Drop",
            Self::T5CornerPillar => "Wall Corner / Pillar",
            Self::T6HighLowGround => "High / Low Ground Edge",
            Self::T7PlatformJumpPad => "Moving Platform / Jump Pad",
            Self::T8SpawnDoorway => "Spawn Room Doorway Threshold",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PerturbationEnvelope {
    pub radius_m: f64,
    pub samples_checked: usize,
    pub all_passed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TerrainAnchor {
    pub id: String,
    pub category: TerrainCategory,
    pub map_guid: String,
    pub position: [f64; 3],
    pub yaw_deg: f64,
    pub reachable_from_spawn: bool,
    pub path_length_m: f64,
    pub envelope: PerturbationEnvelope,
    pub evidence: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AnchorCatalog {
    pub schema_version: u32,
    pub map_guid: String,
    pub spawn_position: [f64; 3],
    pub anchors: Vec<TerrainAnchor>,
}

pub fn default_anchors_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("conformance")
        .join("v2")
        .join("anchors_practice_range.json")
}

pub fn load_anchor_catalog(path: &Path) -> Result<AnchorCatalog, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))
}

pub fn validate_anchor_catalog(catalog: &AnchorCatalog) -> Result<(), String> {
    if catalog.anchors.is_empty() {
        return Err("anchor catalog is empty".to_owned());
    }
    let mut ids = BTreeSet::new();
    let mut counts: BTreeMap<TerrainCategory, usize> = BTreeMap::new();
    for anchor in &catalog.anchors {
        if !ids.insert(anchor.id.clone()) {
            return Err(format!("duplicate anchor id {}", anchor.id));
        }
        if !anchor.position.iter().all(|v| v.is_finite()) || !anchor.yaw_deg.is_finite() {
            return Err(format!("anchor {} has non-finite coordinates", anchor.id));
        }
        if !anchor.envelope.all_passed || anchor.envelope.samples_checked < 4 {
            return Err(format!(
                "anchor {} failed perturbation envelope check (samples={}, passed={})",
                anchor.id, anchor.envelope.samples_checked, anchor.envelope.all_passed
            ));
        }
        if anchor.category != TerrainCategory::T7PlatformJumpPad && !anchor.reachable_from_spawn {
            return Err(format!(
                "anchor {} ({}) is not reachable from spawn",
                anchor.id,
                anchor.category.code()
            ));
        }
        *counts.entry(anchor.category).or_insert(0) += 1;
    }
    for cat in TerrainCategory::all() {
        let count = counts.get(&cat).copied().unwrap_or(0);
        if count < 2 {
            return Err(format!(
                "terrain category {} ({}) has {count} anchors, expected >= 2",
                cat.code(),
                cat.label()
            ));
        }
    }
    Ok(())
}

fn planar_dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn path_length(pts: &[[f64; 3]]) -> f64 {
    pts.windows(2)
        .map(|w| {
            ((w[1][0] - w[0][0]).powi(2)
                + (w[1][1] - w[0][1]).powi(2)
                + (w[1][2] - w[0][2]).powi(2))
            .sqrt()
        })
        .sum()
}

fn check_reachability(
    scene: &CollisionScene,
    agent: &NavAgent,
    spawn: [f64; 3],
    goal: [f64; 3],
    options: &PathOptions,
) -> Option<f64> {
    match find_path(scene, None, agent, spawn, goal, options) {
        PathQuery::Found(pts) => Some(path_length(&pts)),
        _ => None,
    }
}

fn envelope_offsets(radius: f64) -> [[f64; 2]; 4] {
    [[radius, 0.0], [-radius, 0.0], [0.0, radius], [0.0, -radius]]
}

fn eval_t1_low_ceiling(
    scene: &CollisionScene,
    agent: &NavAgent,
    x: f64,
    z: f64,
    hint_y: f64,
) -> Option<(f64, f64, f64)> {
    let GroundQuery::Walkable(hit) =
        walkable_ground(scene, agent, x, z, hint_y + 2.5, hint_y - 2.5)
    else {
        return None;
    };
    let origin = [x, hit.y + 0.5, z];
    let Ok(Some(ceil_hit)) = scene.cast_ray(origin, [0.0, 1.0, 0.0], 9.0, agent.category) else {
        return None;
    };
    let ceil_dist = ceil_hit.distance + 0.5;
    if !(2.0..=9.0).contains(&ceil_dist) {
        return None;
    }
    let ceil_y = origin[1] + ceil_hit.distance;
    if let GroundQuery::Walkable(upper) =
        walkable_ground(scene, agent, x, z, ceil_y + 8.0, ceil_y + 0.1)
    {
        Some((hit.y, ceil_dist, upper.y))
    } else {
        None
    }
}

fn eval_t2_slope(
    scene: &CollisionScene,
    agent: &NavAgent,
    x: f64,
    z: f64,
    hint_y: f64,
) -> Option<(f64, f64)> {
    let GroundQuery::Walkable(hit) =
        walkable_ground(scene, agent, x, z, hint_y + 2.0, hint_y - 2.0)
    else {
        return None;
    };
    let angle_deg = hit.normal[1].clamp(-1.0, 1.0).acos().to_degrees();
    if (10.0..=45.0).contains(&angle_deg) {
        Some((hit.y, angle_deg))
    } else {
        None
    }
}

fn eval_t3_breakable(
    scene: &CollisionScene,
    combat: &CollisionScene,
    agent: &NavAgent,
    weapon_cat: u16,
    x: f64,
    z: f64,
    hint_y: f64,
) -> Option<(f64, f64, usize, f64)> {
    let GroundQuery::Walkable(hit) =
        walkable_ground(scene, agent, x, z, hint_y + 2.0, hint_y - 2.0)
    else {
        return None;
    };
    let origin = [x, hit.y + 1.0, z];
    for step in 0..8 {
        let angle = (step as f64) * std::f64::consts::FRAC_PI_4;
        let dir = [angle.sin(), 0.0, angle.cos()];
        if let Ok(Some(rh)) = combat.cast_ray_with_breakables(origin, dir, 8.0, weapon_cat, None) {
            if let Some(placement) = combat.ray_hit_breakable_placement(rh) {
                return Some((hit.y, angle.to_degrees(), placement, rh.distance));
            }
        }
    }
    None
}

fn eval_t4_cliff(
    scene: &CollisionScene,
    agent: &NavAgent,
    x: f64,
    z: f64,
    hint_y: f64,
) -> Option<(f64, f64, &'static str)> {
    let GroundQuery::Walkable(hit) =
        walkable_ground(scene, agent, x, z, hint_y + 2.0, hint_y - 2.0)
    else {
        return None;
    };
    let from = [x, hit.y, z];
    for step in 0..8 {
        let angle = (step as f64) * std::f64::consts::FRAC_PI_4;
        let dir = [angle.sin(), 0.0, angle.cos()];
        for dist in [3.0, 4.5, 6.0] {
            let to = [x + dist * dir[0], hit.y, z + dist * dir[2]];
            let beyond = walkable_ground(scene, agent, to[0], to[2], hit.y + 2.0, -18.0);
            if matches!(beyond, GroundQuery::NoSurface | GroundQuery::Unknown) {
                if capsule_clearance(scene, None, agent, from, to) == ClearanceQuery::Clear {
                    return Some((hit.y, angle.to_degrees(), "walk_off"));
                }
                let eye = [x, hit.y + 1.35, z];
                if scene
                    .cast_ray(eye, dir, dist, agent.category)
                    .ok()
                    .flatten()
                    .is_none()
                {
                    return Some((hit.y, angle.to_degrees(), "jump_off"));
                }
            }
        }
    }
    None
}

fn eval_t5_corner(
    scene: &CollisionScene,
    agent: &NavAgent,
    x: f64,
    z: f64,
    hint_y: f64,
) -> Option<(f64, f64)> {
    let GroundQuery::Walkable(hit) =
        walkable_ground(scene, agent, x, z, hint_y + 2.0, hint_y - 2.0)
    else {
        return None;
    };
    let origin = [x, hit.y + 1.0, z];
    let mut wall_hits: Vec<RayHit> = Vec::new();
    for step in 0..8 {
        let angle = (step as f64) * std::f64::consts::FRAC_PI_4;
        let dir = [angle.sin(), 0.0, angle.cos()];
        if let Ok(Some(rh)) = scene.cast_ray(origin, dir, 4.0, agent.category) {
            if rh.normal[1].abs() < 0.35 {
                wall_hits.push(rh);
            }
        }
    }
    for i in 0..wall_hits.len() {
        for j in (i + 1)..wall_hits.len() {
            let n1 = wall_hits[i].normal;
            let n2 = wall_hits[j].normal;
            let dot = n1[0] * n2[0] + n1[2] * n2[2];
            if dot.abs() <= 0.35 {
                return Some((hit.y, dot.abs()));
            }
        }
    }
    None
}

fn eval_t6_high_low(
    scene: &CollisionScene,
    agent: &NavAgent,
    x: f64,
    z: f64,
    hint_y: f64,
) -> Option<(f64, f64, f64, f64)> {
    let GroundQuery::Walkable(hit) =
        walkable_ground(scene, agent, x, z, hint_y + 2.0, hint_y - 2.0)
    else {
        return None;
    };
    let from = [x, hit.y, z];
    for step in 0..8 {
        let angle = (step as f64) * std::f64::consts::FRAC_PI_4;
        for dist in [3.0, 5.0] {
            let nx = x + dist * angle.sin();
            let nz = z + dist * angle.cos();
            let step_to = [x + 1.8 * angle.sin(), hit.y, z + 1.8 * angle.cos()];
            if let GroundQuery::Walkable(other) =
                walkable_ground(scene, agent, nx, nz, hit.y - 3.0, -18.0)
            {
                let delta = hit.y - other.y;
                if delta >= 3.0
                    && capsule_clearance(scene, None, agent, from, step_to) == ClearanceQuery::Clear
                {
                    return Some((hit.y, other.y, delta, angle.to_degrees()));
                }
            }
        }
    }
    None
}

pub fn mine_practice_range_anchors(runtime_dir: &Path) -> Result<AnchorCatalog, String> {
    let assets = SceneAssets::load(runtime_dir).map_err(|e| format!("SceneAssets::load: {e}"))?;
    let map = GameMap::practice_range();
    let prepared = assets
        .prepare(map)
        .map_err(|e| format!("SceneAssets::prepare: {e}"))?;
    let scene = prepared.ground_scene();
    let combat = prepared.combat_rays_scene();
    let weapon_cat = weapon_terrain_category(combat);

    let agent = orpheus::mover_settings::MoverSettings::default().nav_agent(MOVER_CATEGORY);
    let options = PathOptions {
        grid_step: 2.0,
        max_visited: 1024,
        max_grid_radius: 80,
        ..PathOptions::default()
    };

    let raw_spawn = prepared
        .map()
        .spawns
        .first()
        .map(|s| s.position)
        .unwrap_or([54.5654, 1.0, 42.1475]);
    let spawn = match walkable_ground(scene, &agent, raw_spawn[0], raw_spawn[2], 10.0, -5.0) {
        GroundQuery::Walkable(hit) => [raw_spawn[0], hit.y, raw_spawn[2]],
        _ => raw_spawn,
    };

    let bfs_key = |p: [f64; 3]| -> (i32, i32, i32) {
        (
            (p[0] / 2.0).round() as i32,
            (p[1] / 1.5).round() as i32,
            (p[2] / 2.0).round() as i32,
        )
    };
    let mut visited: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
    let mut queue: VecDeque<([f64; 3], f64)> = VecDeque::new();
    let mut samples: Vec<([f64; 3], f64)> = Vec::new();
    visited.insert(bfs_key(spawn));
    queue.push_back((spawn, 0.0));
    while let Some((cur, dist)) = queue.pop_front() {
        samples.push((cur, dist));
        if samples.len() >= 1200 {
            break;
        }
        for [dx, dz] in [[2.0, 0.0], [-2.0, 0.0], [0.0, 2.0], [0.0, -2.0]] {
            let nx = cur[0] + dx;
            let nz = cur[2] + dz;
            if let GroundQuery::Walkable(hit) =
                walkable_ground(scene, &agent, nx, nz, cur[1] + 2.0, cur[1] - 3.0)
            {
                if (hit.y - cur[1]).abs() <= 1.5 {
                    let next = [nx, hit.y, nz];
                    let key = bfs_key(next);
                    if !visited.contains(&key)
                        && capsule_clearance(scene, None, &agent, cur, next)
                            == ClearanceQuery::Clear
                    {
                        visited.insert(key);
                        queue.push_back((next, dist + 2.0));
                    }
                }
            }
        }
    }
    eprintln!(
        "[P2] BFS collected {} reachable walkable samples around spawn {:?}",
        samples.len(),
        spawn
    );

    let mut anchors: Vec<TerrainAnchor> = Vec::new();
    let map_guid = format!("0x{PRACTICE_RANGE_MAP:016X}");
    let env_radius = 0.25;

    let count_cat = |list: &[TerrainAnchor], cat: TerrainCategory| -> usize {
        list.iter().filter(|a| a.category == cat).count()
    };
    let distinct_from = |list: &[TerrainAnchor], cat: TerrainCategory, pos: [f64; 3]| -> bool {
        list.iter()
            .filter(|a| a.category == cat)
            .all(|a| planar_dist(a.position, pos) >= 2.0)
    };
    let push_if_distinct = |list: &mut Vec<TerrainAnchor>,
                            cat: TerrainCategory,
                            pos: [f64; 3],
                            yaw_deg: f64,
                            path_len: f64,
                            evidence: serde_json::Value| {
        let existing_for_cat: Vec<&TerrainAnchor> =
            list.iter().filter(|a| a.category == cat).collect();
        if existing_for_cat.len() >= 2 {
            return;
        }
        if existing_for_cat
            .iter()
            .any(|a| planar_dist(a.position, pos) < 2.0)
        {
            return;
        }
        let idx = existing_for_cat.len() + 1;
        let id = format!("{}-PR-{idx:02}", cat.code());
        eprintln!("[P2] found {id} at {pos:?} (path={path_len:.1}m)");
        let offsets = envelope_offsets(env_radius);
        let all_passed = offsets.iter().all(|[dx, dz]| {
            matches!(
                walkable_ground(
                    scene,
                    &agent,
                    pos[0] + dx,
                    pos[2] + dz,
                    pos[1] + 2.0,
                    pos[1] - 2.0
                ),
                GroundQuery::Walkable(_)
            )
        });
        list.push(TerrainAnchor {
            id,
            category: cat,
            map_guid: map_guid.clone(),
            position: pos,
            yaw_deg,
            reachable_from_spawn: true,
            path_length_m: path_len,
            envelope: PerturbationEnvelope {
                radius_m: env_radius,
                samples_checked: offsets.len(),
                all_passed,
            },
            evidence,
        });
    };

    for &(pt, bfs_dist) in &samples {
        if [
            TerrainCategory::T1LowCeiling,
            TerrainCategory::T2Slope,
            TerrainCategory::T3Breakable,
            TerrainCategory::T4Cliff,
            TerrainCategory::T5CornerPillar,
            TerrainCategory::T6HighLowGround,
        ]
        .into_iter()
        .all(|c| count_cat(&anchors, c) >= 2)
        {
            break;
        }
        if count_cat(&anchors, TerrainCategory::T1LowCeiling) < 2
            && distinct_from(&anchors, TerrainCategory::T1LowCeiling, pt)
        {
            if let Some((y, ceil_dist, upper_y)) =
                eval_t1_low_ceiling(scene, &agent, pt[0], pt[2], pt[1])
            {
                let env_ok = envelope_offsets(env_radius).iter().all(|[dx, dz]| {
                    eval_t1_low_ceiling(scene, &agent, pt[0] + dx, pt[2] + dz, pt[1]).is_some()
                });
                if env_ok {
                    let plen =
                        check_reachability(scene, &agent, spawn, [pt[0], y, pt[2]], &options)
                            .unwrap_or(bfs_dist);
                    push_if_distinct(
                        &mut anchors,
                        TerrainCategory::T1LowCeiling,
                        [pt[0], y, pt[2]],
                        0.0,
                        plen,
                        serde_json::json!({"oracle": "O1+collision", "ceiling_height_m": ceil_dist, "upper_walkable_y": upper_y}),
                    );
                }
            }
        }
        if count_cat(&anchors, TerrainCategory::T2Slope) < 2
            && distinct_from(&anchors, TerrainCategory::T2Slope, pt)
        {
            if let Some((y, slope_deg)) = eval_t2_slope(scene, &agent, pt[0], pt[2], pt[1]) {
                let env_ok = envelope_offsets(env_radius).iter().all(|[dx, dz]| {
                    eval_t2_slope(scene, &agent, pt[0] + dx, pt[2] + dz, pt[1]).is_some()
                });
                if env_ok {
                    let plen =
                        check_reachability(scene, &agent, spawn, [pt[0], y, pt[2]], &options)
                            .unwrap_or(bfs_dist);
                    push_if_distinct(
                        &mut anchors,
                        TerrainCategory::T2Slope,
                        [pt[0], y, pt[2]],
                        0.0,
                        plen,
                        serde_json::json!({"oracle": "O1+collision", "slope_deg": slope_deg}),
                    );
                }
            }
        }
        if count_cat(&anchors, TerrainCategory::T3Breakable) < 2
            && distinct_from(&anchors, TerrainCategory::T3Breakable, pt)
        {
            if let Some((y, yaw_deg, placement_id, dist)) =
                eval_t3_breakable(scene, combat, &agent, weapon_cat, pt[0], pt[2], pt[1])
            {
                let env_ok = envelope_offsets(env_radius).iter().all(|[dx, dz]| {
                    eval_t3_breakable(
                        scene,
                        combat,
                        &agent,
                        weapon_cat,
                        pt[0] + dx,
                        pt[2] + dz,
                        pt[1],
                    )
                    .is_some()
                });
                if env_ok {
                    let plen =
                        check_reachability(scene, &agent, spawn, [pt[0], y, pt[2]], &options)
                            .unwrap_or(bfs_dist);
                    push_if_distinct(
                        &mut anchors,
                        TerrainCategory::T3Breakable,
                        [pt[0], y, pt[2]],
                        yaw_deg,
                        plen,
                        serde_json::json!({"oracle": "collision+ray_hit_breakable_placement", "placement_id": placement_id, "ray_dist_m": dist}),
                    );
                }
            }
        }
        if count_cat(&anchors, TerrainCategory::T4Cliff) < 2
            && distinct_from(&anchors, TerrainCategory::T4Cliff, pt)
        {
            if let Some((y, yaw_deg, mode)) = eval_t4_cliff(scene, &agent, pt[0], pt[2], pt[1]) {
                if mode == "walk_off" {
                    let env_ok = envelope_offsets(env_radius).iter().all(|[dx, dz]| {
                        eval_t4_cliff(scene, &agent, pt[0] + dx, pt[2] + dz, pt[1])
                            .is_some_and(|(_, _, m)| m == "walk_off")
                    });
                    if env_ok {
                        let plen =
                            check_reachability(scene, &agent, spawn, [pt[0], y, pt[2]], &options)
                                .unwrap_or(bfs_dist);
                        push_if_distinct(
                            &mut anchors,
                            TerrainCategory::T4Cliff,
                            [pt[0], y, pt[2]],
                            yaw_deg,
                            plen,
                            serde_json::json!({"oracle": "O1(map_environment_174.lethal_volumes)+collision", "lethal_y_max": -18.0, "mode": mode}),
                        );
                    }
                }
            }
        }
        if count_cat(&anchors, TerrainCategory::T5CornerPillar) < 2
            && distinct_from(&anchors, TerrainCategory::T5CornerPillar, pt)
        {
            if let Some((y, normal_dot)) = eval_t5_corner(scene, &agent, pt[0], pt[2], pt[1]) {
                let env_ok = envelope_offsets(env_radius).iter().all(|[dx, dz]| {
                    eval_t5_corner(scene, &agent, pt[0] + dx, pt[2] + dz, pt[1]).is_some()
                });
                if env_ok {
                    let plen =
                        check_reachability(scene, &agent, spawn, [pt[0], y, pt[2]], &options)
                            .unwrap_or(bfs_dist);
                    push_if_distinct(
                        &mut anchors,
                        TerrainCategory::T5CornerPillar,
                        [pt[0], y, pt[2]],
                        0.0,
                        plen,
                        serde_json::json!({"oracle": "collision", "wall_normal_dot_abs": normal_dot}),
                    );
                }
            }
        }
        if count_cat(&anchors, TerrainCategory::T6HighLowGround) < 2
            && distinct_from(&anchors, TerrainCategory::T6HighLowGround, pt)
        {
            if let Some((y_high, y_low, delta, yaw_deg)) =
                eval_t6_high_low(scene, &agent, pt[0], pt[2], pt[1])
            {
                let env_ok = envelope_offsets(env_radius).iter().all(|[dx, dz]| {
                    eval_t6_high_low(scene, &agent, pt[0] + dx, pt[2] + dz, pt[1]).is_some()
                });
                if env_ok {
                    let plen =
                        check_reachability(scene, &agent, spawn, [pt[0], y_high, pt[2]], &options)
                            .unwrap_or(bfs_dist);
                    push_if_distinct(
                        &mut anchors,
                        TerrainCategory::T6HighLowGround,
                        [pt[0], y_high, pt[2]],
                        yaw_deg,
                        plen,
                        serde_json::json!({"oracle": "collision", "high_y": y_high, "low_y": y_low, "height_delta_m": delta}),
                    );
                }
            }
        }
    }

    // Fallback pass for T4Cliff if fewer than 2 unobstructed walk_off anchors were found
    if count_cat(&anchors, TerrainCategory::T4Cliff) < 2 {
        for &(pt, bfs_dist) in &samples {
            if count_cat(&anchors, TerrainCategory::T4Cliff) >= 2 {
                break;
            }
            if distinct_from(&anchors, TerrainCategory::T4Cliff, pt) {
                if let Some((y, yaw_deg, mode)) = eval_t4_cliff(scene, &agent, pt[0], pt[2], pt[1])
                {
                    let env_ok = envelope_offsets(env_radius).iter().all(|[dx, dz]| {
                        eval_t4_cliff(scene, &agent, pt[0] + dx, pt[2] + dz, pt[1]).is_some()
                    });
                    if env_ok {
                        let plen =
                            check_reachability(scene, &agent, spawn, [pt[0], y, pt[2]], &options)
                                .unwrap_or(bfs_dist);
                        push_if_distinct(
                            &mut anchors,
                            TerrainCategory::T4Cliff,
                            [pt[0], y, pt[2]],
                            yaw_deg,
                            plen,
                            serde_json::json!({"oracle": "O1(map_environment_174.lethal_volumes)+collision", "lethal_y_max": -18.0, "mode": mode}),
                        );
                    }
                }
            }
        }
    }

    // T7: Moving platforms / Jump pads from O1 map_environment_174.json
    let env_path = runtime_dir.join("data").join("map_environment_174.json");
    let env_raw =
        fs::read_to_string(&env_path).map_err(|e| format!("read map_environment: {e}"))?;
    let env_json: serde_json::Value =
        serde_json::from_str(&env_raw).map_err(|e| format!("parse map_environment: {e}"))?;
    let mut t7_count = 0usize;
    if let Some(maps) = env_json["maps"].as_object() {
        for (mguid, mval) in maps {
            if let Some(pads) = mval["jump_pads"].as_array() {
                for pad in pads {
                    if let Some(pos) = pad["position"].as_array() {
                        if pos.len() == 3 {
                            let p = [
                                pos[0].as_f64().unwrap_or(0.0),
                                pos[1].as_f64().unwrap_or(0.0),
                                pos[2].as_f64().unwrap_or(0.0),
                            ];
                            let mut samples_checked = 0usize;
                            let mut all_passed = true;
                            for [dx, dz] in envelope_offsets(env_radius) {
                                samples_checked += 1;
                                if mguid == &map_guid {
                                    if !matches!(
                                        walkable_ground(
                                            scene,
                                            &agent,
                                            p[0] + dx,
                                            p[2] + dz,
                                            p[1] + 2.0,
                                            p[1] - 2.0
                                        ),
                                        GroundQuery::Walkable(_)
                                    ) {
                                        all_passed = false;
                                    }
                                } else {
                                    all_passed = false;
                                }
                            }
                            t7_count += 1;
                            anchors.push(TerrainAnchor {
                                id: format!("T7-ENV-{t7_count:02}"),
                                category: TerrainCategory::T7PlatformJumpPad,
                                map_guid: mguid.clone(),
                                position: p,
                                yaw_deg: 0.0,
                                reachable_from_spawn: false,
                                path_length_m: 0.0,
                                envelope: PerturbationEnvelope {
                                    radius_m: env_radius,
                                    samples_checked,
                                    all_passed,
                                },
                                evidence: serde_json::json!({
                                    "oracle": "O1(map_environment_174.json)",
                                    "kind": "jump_pad",
                                    "source_key": format!("maps.{mguid}.jump_pads")
                                }),
                            });
                            if t7_count >= 2 {
                                break;
                            }
                        }
                    }
                }
            }
            if t7_count >= 2 {
                break;
            }
        }
    }

    // T8: Spawn doorway inside & outside threshold along spawn exit (-X)
    for (idx, (tx, label)) in [(53.5, "inside_spawn"), (45.5, "outside_spawn")]
        .into_iter()
        .enumerate()
    {
        if let GroundQuery::Walkable(hit) =
            walkable_ground(scene, &agent, tx, spawn[2], spawn[1] + 2.0, spawn[1] - 2.0)
        {
            let env_ok = envelope_offsets(env_radius).iter().all(|[dx, dz]| {
                matches!(
                    walkable_ground(
                        scene,
                        &agent,
                        tx + dx,
                        spawn[2] + dz,
                        spawn[1] + 2.0,
                        spawn[1] - 2.0
                    ),
                    GroundQuery::Walkable(_)
                )
            });
            let pos = [tx, hit.y, spawn[2]];
            if env_ok {
                if let Some(plen) = check_reachability(scene, &agent, spawn, pos, &options) {
                    anchors.push(TerrainAnchor {
                        id: format!("T8-PR-{:02}", idx + 1),
                        category: TerrainCategory::T8SpawnDoorway,
                        map_guid: map_guid.clone(),
                        position: pos,
                        yaw_deg: -90.0,
                        reachable_from_spawn: true,
                        path_length_m: plen,
                        envelope: PerturbationEnvelope {
                            radius_m: env_radius,
                            samples_checked: envelope_offsets(env_radius).len(),
                            all_passed: env_ok,
                        },
                        evidence: serde_json::json!({"oracle": "collision+spawn_corridor", "side": label}),
                    });
                }
            }
        }
    }

    let catalog = AnchorCatalog {
        schema_version: 1,
        map_guid,
        spawn_position: spawn,
        anchors,
    };
    validate_anchor_catalog(&catalog)?;
    Ok(catalog)
}

/// Find a flat, grounded, unobstructed `5.0m` face-to-face 2P duel pair `(spot_a, spot_b)` on
/// the given custom map (defaulting to King's Row Hybrid `0x0800_0000_0000_00d4`).
pub fn find_clear_duel_pair(
    runtime_dir: &Path,
    map_guid: u64,
    mode_guid: u64,
    mode_name: &str,
) -> Option<([f32; 3], [f32; 3])> {
    find_clear_duel_pair_at(runtime_dir, map_guid, mode_guid, mode_name, &[4.5, 5.0])
}

/// Shared lane for the default HybridLiveRig custom room.
pub fn hybrid_duel_lane(runtime_dir: &Path, distances: &[f64]) -> Option<([f32; 3], [f32; 3])> {
    find_clear_duel_pair_at(
        runtime_dir,
        0x0800_0000_0000_00d4,
        0x0230_0000_0000_0016,
        "Hybrid",
        distances,
    )
}

pub fn find_clear_duel_pair_at(
    runtime_dir: &Path,
    map_guid: u64,
    mode_guid: u64,
    mode_name: &str,
    distances: &[f64],
) -> Option<([f32; 3], [f32; 3])> {
    let assets = SceneAssets::load(runtime_dir).ok()?;
    let catalog =
        orpheus::game_content::MapCatalog::load(runtime_dir.join("data/game_maps_174.json"))
            .ok()?;
    let map = catalog.game_map(map_guid, mode_guid, mode_name, false, &[6, 6])?;
    let prepared = assets.prepare_custom(map, 0, 0).ok()?;
    let combat = prepared.combat_rays_scene();
    let move_scene = prepared.ground_scene();
    let wcat = weapon_terrain_category(combat);
    let agent = NavAgent {
        stand_radius: 0.75,
        stand_height: 2.4,
        ..orpheus::mover_settings::MoverSettings::default().nav_agent(MOVER_CATEGORY)
    };

    let mut seeds: Vec<[f64; 3]> = prepared
        .map()
        .objectives
        .iter()
        .map(|o| o.position)
        .collect();
    for sp in &prepared.map().spawns {
        seeds.push(sp.position);
    }
    let probe_body: Option<u64> = seeds.first().and_then(|&seed| {
        prepared
            .heroes()
            .heroes()
            .filter_map(|hero| {
                let mover = prepared.player_spawn_mover_at(hero.body, 0, seed, 0).ok()?;
                Some((hero.body, mover.capsule().0))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(body, _)| body)
    });

    for seed in seeds {
        let GroundQuery::Walkable(a_hit) = walkable_ground(
            move_scene,
            &agent,
            seed[0],
            seed[2],
            seed[1] + 3.0,
            seed[1] - 3.0,
        ) else {
            continue;
        };
        let spot_a = [seed[0], a_hit.y, seed[2]];
        for &dist in distances {
            for step in 0..8 {
                let angle = (step as f64) * std::f64::consts::FRAC_PI_4;
                let bx = spot_a[0] + dist * angle.cos();
                let bz = spot_a[2] + dist * angle.sin();
                let GroundQuery::Walkable(b_hit) =
                    walkable_ground(move_scene, &agent, bx, bz, spot_a[1] + 2.0, spot_a[1] - 2.0)
                else {
                    continue;
                };
                if (b_hit.y - spot_a[1]).abs() > 0.25 {
                    continue;
                }
                let spot_b = [bx, b_hit.y, bz];
                if capsule_clearance(move_scene, None, &agent, spot_a, spot_b)
                    != ClearanceQuery::Clear
                {
                    continue;
                }
                let clear_ray = |from_y: f64, to_y: f64| -> bool {
                    let p0 = [spot_a[0], from_y, spot_a[2]];
                    let p1 = [spot_b[0], to_y, spot_b[2]];
                    let d = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
                    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                    let dir = [d[0] / len, d[1] / len, d[2] / len];
                    combat
                        .cast_ray(p0, dir, len - 0.35, wcat)
                        .ok()
                        .flatten()
                        .is_none()
                };
                if clear_ray(spot_a[1] + 1.5, spot_b[1] + 1.5)
                    && clear_ray(spot_a[1] + 1.5, spot_b[1] + 0.65)
                {
                    let mover_ok = probe_body.is_none_or(|body| {
                        let skin = orpheus::contact_triangle::SKIN;
                        let clear_at = |team: u8, feet: [f64; 3]| -> bool {
                            let Ok(mover) = prepared.player_spawn_mover_at(body, team, feet, 0)
                            else {
                                return false;
                            };
                            let mut probe = mover.placement_probe();
                            let orig = probe.capsule_pose().position;
                            matches!(probe.relocate_if_clear(orig, &[]), Ok(true))
                                || matches!(
                                    probe
                                        .relocate_if_clear([orig[0], orig[1] + skin, orig[2]], &[]),
                                    Ok(true)
                                )
                        };
                        clear_at(0, spot_a) && clear_at(1, spot_b)
                    });
                    if !mover_ok {
                        continue;
                    }
                    return Some((
                        [spot_a[0] as f32, spot_a[1] as f32, spot_a[2] as f32],
                        [spot_b[0] as f32, spot_b[1] as f32, spot_b[2] as f32],
                    ));
                }
            }
        }
    }
    None
}
