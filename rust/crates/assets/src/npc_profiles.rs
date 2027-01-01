//! Pure-Rust derivation of `data/npc_combat_profiles_174.json` from 104319 CASC.
//!
//! Derives Junkenstein's tagged balcony exit anchor (`0x0D6000000000031F`)
//! directly from the `06C9` map entity chunk (`0x0DD0000B000006C9`) along with
//! per-unit navigation and weapon engagement envelopes.

use std::{collections::BTreeMap, path::Path};

use orpheus_stu::{Object, Value};
use serde::Serialize;

use crate::{Install, Output, Result, asset_error, guid_hex};

pub const NPC_PROFILES: &str = "data/npc_combat_profiles_174.json";

const JUNKENSTEIN_ENTITY_CHUNK: u64 = 0x0DD0_000B_0000_06C9;
const REAPER_BALCONY_TAG: u64 = 0x0D60_0000_0000_031F;

const STU_HERO: u32 = 0x7C34_57DC;
const STU_MAP_HEADER: u32 = 0x8F43_2A42;
const STU_TARGET_TAG_COMPONENT: u32 = 0xE7AA_3038;
const STU_STATE_TRACK_TARGETS: u32 = 0x41E3_C7A7;
const STU_STATE_WAIT: u32 = 0x6540_C278;
const STU_STATESCRIPT_COMPONENT: u32 = 0xFD02_4F42;
const STU_PROJECTILE_VOLLEY: u32 = 0xD782_0071;
const STU_PROJECTILE_GRAVITY_MOTION: u32 = 0xE1A5_B579;
const STU_WEAPON_VOLLEY: u32 = 0xEED6_D952;
const STU_AI_PRIMARY_FIRE: u32 = 0xAF1A_4047;
const STU_AI_SECONDARY_FIRE: u32 = 0xE0D2_F3AA;
const STU_CONFIG_VAR_FLOAT: u32 = 0x7B45_B325;
const STU_CONFIG_VAR_INT: u32 = 0x0640_9D2E;
const STU_CONFIG_VAR_DYNAMIC: u32 = 0x4B09_3107;
const STU_CONFIG_VAR_EXPR: u32 = 0x919F_D47C;
const FIELD_BUTTON: u32 = 0x36A6_5239;
const FIELD_MAX_RANGE: u32 = 0x5723_7EAB;
const FIELD_MIN_RANGE: u32 = 0xDF48_6EDF;
const FIELD_VALUE: u32 = 0x07DD_813E;
const FIELD_EXPR_DATA: u32 = 0x7C7B_1C8D;
const FIELD_EXPR_FLOATS: u32 = 0xD99E_F254;
const BTN_PRIMARY: u64 = 0x0D80_0000_0000_023A;
const BTN_SECONDARY: u64 = 0x0D80_0000_0000_0250;
const BTN_ABILITY: u64 = 0x0D80_0000_0000_1953;
const VAR_SPAWN_HERO: &str = "0x0D800000000020CE";
const VAR_SPAWN_ANCHOR_TAG: &str = "0x0D800000000020AC";

const HERO_TYPE: u16 = 0x075;
const TICK_SECS: f64 = 0.016;

#[derive(Serialize)]
struct BalconyExitProfile {
    hero: String,
    anchor_tag: String,
    position: [f64; 3],
    exit_yaw: i32,
    exit_ticks: u32,
}

#[derive(Serialize)]
struct NpcCombatProfileEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    gate_reach: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    firing_range: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    primary_range: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secondary_min: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    uses_grenade_arc: bool,
}

#[derive(Serialize)]
struct NpcCombatProfilesCatalog {
    version: u32,
    balcony_exit: BalconyExitProfile,
    profiles: BTreeMap<String, NpcCombatProfileEntry>,
}

fn find_tagged_entity_transform(
    install: &Install,
    chunk_guid: u64,
    tag: u64,
) -> Result<([f64; 3], [f64; 4])> {
    let data = install.raw(chunk_guid)?;
    if data.len() < 32 {
        return Err(asset_error("truncated 06C9 entity chunk"));
    }
    let chunk_count = i32::from_le_bytes(data[20..24].try_into().unwrap_or([0; 4])) as usize;
    let mut offset = 32usize;
    for _ in 0..chunk_count {
        if offset + 24 > data.len() {
            break;
        }
        let header_size =
            u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap_or([0; 4])) as usize;
        let payload_size =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap_or([0; 4])) as usize;
        let magic = &data[offset + 8..offset + 12];
        let payload_start = offset + header_size;
        let payload_end = payload_start.saturating_add(payload_size).min(data.len());
        if magic == b"STNE" && payload_end > payload_start {
            let chunk = &data[payload_start..payload_end];
            if let Some(transform) = scan_stne_for_tag(chunk, tag) {
                return Ok(transform);
            }
        }
        offset = payload_end;
    }
    Err(asset_error(format!(
        "target tag {} not found in entity chunk {}",
        guid_hex(tag),
        guid_hex(chunk_guid)
    )))
}

fn scan_stne_for_tag(chunk: &[u8], target_tag: u64) -> Option<([f64; 3], [f64; 4])> {
    if chunk.len() < 16 {
        return None;
    }
    let entity_count = u32::from_le_bytes(chunk[8..12].try_into().ok()?) as usize;
    let mut pos = 16usize;
    for _ in 0..entity_count {
        if pos + 72 > chunk.len() {
            break;
        }
        let px = f32::from_le_bytes(chunk[pos + 32..pos + 36].try_into().ok()?);
        let py = f32::from_le_bytes(chunk[pos + 36..pos + 40].try_into().ok()?);
        let pz = f32::from_le_bytes(chunk[pos + 40..pos + 44].try_into().ok()?);
        let qx = f32::from_le_bytes(chunk[pos + 56..pos + 60].try_into().ok()?);
        let qy = f32::from_le_bytes(chunk[pos + 60..pos + 64].try_into().ok()?);
        let qz = f32::from_le_bytes(chunk[pos + 64..pos + 68].try_into().ok()?);
        let stu_size = u32::from_le_bytes(chunk[pos + 68..pos + 72].try_into().ok()?) as usize;
        let qw = (1.0 - (qx * qx + qy * qy + qz * qz)).max(0.0).sqrt();
        let stu_start = pos + 72;
        let stu_end = stu_start.checked_add(stu_size)?;
        if stu_end > chunk.len() {
            break;
        }
        if stu_size > 0 {
            if let Ok(asset) = orpheus_stu::read(&chunk[stu_start..stu_end]) {
                if stu_has_target_tag(&asset, target_tag) {
                    return Some((
                        [f64::from(px), f64::from(py), f64::from(pz)],
                        [f64::from(qx), f64::from(qy), f64::from(qz), f64::from(qw)],
                    ));
                }
            }
        }
        pos = stu_end;
    }
    None
}

fn yaw_from_quaternion(q: [f64; 4]) -> i32 {
    let [x, y, z, w] = q;
    let fx = 2.0 * (x * z + w * y);
    let fz = 1.0 - 2.0 * (x * x + y * y);
    let yaw = (-fx).atan2(-fz);
    let units = (yaw * (32_768.0 / std::f64::consts::PI)).round();
    units.clamp(-32_768.0, 32_767.0) as i32
}

fn stu_has_target_tag(asset: &orpheus_stu::Asset, target_tag: u64) -> bool {
    let _ = (STU_MAP_HEADER, STU_TARGET_TAG_COMPONENT);
    asset
        .instances
        .iter()
        .flatten()
        .any(|inst| object_has_tag(inst, target_tag))
}

fn object_has_tag(obj: &Object, target_tag: u64) -> bool {
    if let Some(Value::Array(items)) = obj.get("m_targetTags") {
        for item in items {
            if matches!(item, Value::Guid(g) if *g == target_tag) {
                return true;
            }
        }
    }
    false
}

fn resolve_float_var(
    graph: &orpheus_stu::Asset,
    val: &Value,
    overrides: &BTreeMap<u32, f64>,
) -> Option<f64> {
    let obj = graph.resolve(val)?;
    let v = match obj.class {
        STU_CONFIG_VAR_FLOAT => obj.stored(FIELD_VALUE).and_then(|v| match v {
            Value::Float(f) => Some(*f),
            _ => None,
        }),
        STU_CONFIG_VAR_INT => obj.u64("m_value").map(|u| u as f64),
        STU_CONFIG_VAR_DYNAMIC => obj
            .u64("m_identifier")
            .and_then(|id| overrides.get(&(id as u32)).copied()),
        STU_CONFIG_VAR_EXPR => obj
            .stored(FIELD_EXPR_DATA)
            .and_then(|v| match v {
                Value::Object(o) => Some(o),
                _ => None,
            })
            .and_then(|ed| ed.stored(FIELD_EXPR_FLOATS))
            .and_then(|v| match v {
                Value::Array(items) => items.first().and_then(|x| match x {
                    Value::Float(f) => Some(*f),
                    _ => None,
                }),
                Value::Floats(fs) => fs.first().map(|&f| f64::from(f)),
                _ => None,
            }),
        _ => None,
    }?;
    (v.is_finite() && v > 0.0).then_some(v)
}

fn graph_schema_defaults(graph: &orpheus_stu::Asset) -> BTreeMap<u32, f64> {
    let mut defaults = BTreeMap::new();
    let Some(root) = graph.root() else {
        return defaults;
    };
    let Some(schema) = root.get("m_publicSchema").and_then(|v| graph.resolve(v)) else {
        return defaults;
    };
    let Some(Value::Array(entries)) = schema.get("m_entries") else {
        return defaults;
    };
    for entry_val in entries {
        let Some(inst) = graph.resolve(entry_val) else {
            continue;
        };
        let key_guid = inst.u64_or_guid("m_0D09D2D9");
        if key_guid == 0 {
            continue;
        }
        let Some(val_obj) = inst.get("m_value").and_then(|v| graph.resolve(v)) else {
            continue;
        };
        let num = match val_obj.class_name() {
            Some("STUConfigVarFloat") => val_obj.f32("m_value").map(f64::from),
            Some("STUConfigVarInt") => val_obj
                .i64("m_value")
                .map(|i| i as f64)
                .or_else(|| val_obj.u64("m_value").map(|u| u as f64)),
            _ if val_obj.class == STU_CONFIG_VAR_FLOAT => val_obj.f32("m_value").map(f64::from),
            _ if val_obj.class == STU_CONFIG_VAR_INT => val_obj
                .i64("m_value")
                .map(|i| i as f64)
                .or_else(|| val_obj.u64("m_value").map(|u| u as f64)),
            _ => None,
        };
        if let Some(n) = num.filter(|v| v.is_finite() && *v > 0.0) {
            defaults.entry((key_guid & 0xFFFF) as u32).or_insert(n);
        }
    }
    defaults
}

fn projectile_def_has_gravity(install: &Install, def_guid: u64) -> bool {
    let Ok(def) = install.stu(def_guid) else {
        return false;
    };
    let Some(script) = def.instance(STU_STATESCRIPT_COMPONENT) else {
        return false;
    };
    let Some(Value::Array(graph_entries)) = script.get("m_B634821A") else {
        return false;
    };
    for entry in graph_entries {
        let Some(entry_obj) = def.resolve(entry) else {
            continue;
        };
        let g = entry_obj.guid("m_graph");
        if g == 0 {
            continue;
        }
        let Ok(graph) = install.stu(g) else {
            continue;
        };
        for inst in graph.instances.iter().flatten() {
            if let Some(grav) = inst.get("m_gravity").and_then(|v| {
                graph
                    .resolve(v)
                    .and_then(|o| o.f32("m_value").map(f64::from))
            }) {
                if grav.is_finite() && grav.abs() > 0.01 {
                    return true;
                }
            }
            if inst.f32("m_gravity").is_some_and(|grav| grav.abs() > 0.01) {
                return true;
            }
        }
    }
    false
}

/// Derive combat engagement envelope for a single NPC hero from all `.003`
/// entities referenced by its `STUHero` definition.
fn derive_npc_profile(
    install: &Install,
    entity_guids: &[u64],
    extra_graph_guids: &[u64],
) -> Option<(NpcCombatProfileEntry, Option<u32>)> {
    let mut track_radii: Vec<f64> = Vec::new();
    let mut primary_range: Option<f64> = None;
    let mut secondary_min: Option<f64> = None;
    let mut firing_range: Option<f64> = None;
    let mut ability_range: Option<f64> = None;
    let mut hitscan_falloff_end: Option<f64> = None;
    let mut has_ai_fire = false;
    let mut uses_grenade_arc = false;
    let mut exit_ticks: Option<u32> = None;

    for &entity_guid in entity_guids {
        let Ok(body) = install.stu(entity_guid) else {
            continue;
        };
        let Some(script) = body.instance(STU_STATESCRIPT_COMPONENT) else {
            continue;
        };
        let Some(Value::Array(graph_entries)) = script.get("m_B634821A") else {
            continue;
        };
        for entry in graph_entries {
            let Some(entry_obj) = body.resolve(entry) else {
                continue;
            };
            let g = entry_obj.guid("m_graph");
            if g == 0 {
                continue;
            }
            let mut overrides: BTreeMap<u32, f64> = BTreeMap::new();
            if let Some(Value::Array(entries)) = entry_obj.get("m_1EB5A024") {
                for ov in entries {
                    let Some(ov_obj) = body.resolve(ov) else {
                        continue;
                    };
                    let key_guid = ov_obj.guid("m_0D09D2D9");
                    if key_guid == 0 {
                        continue;
                    }
                    let Some(val_obj) = ov_obj.get("m_value").and_then(|v| body.resolve(v)) else {
                        continue;
                    };
                    let num = if val_obj.class == STU_CONFIG_VAR_FLOAT {
                        val_obj.f32("m_value").map(f64::from)
                    } else if val_obj.class == STU_CONFIG_VAR_INT {
                        val_obj.u64("m_value").map(|u| u as f64)
                    } else {
                        val_obj
                            .f32("m_value")
                            .map(f64::from)
                            .or_else(|| val_obj.u64("m_value").map(|u| u as f64))
                    };
                    if let Some(n) = num.filter(|v| v.is_finite() && *v > 0.0) {
                        overrides.insert((key_guid & 0xFFFF) as u32, n);
                    }
                }
            }
            let Ok(graph) = install.stu(g) else {
                continue;
            };
            let mut merged_vars = graph_schema_defaults(&graph);
            merged_vars.extend(overrides.iter().map(|(&k, &v)| (k, v)));
            // Scope exit-recovery wait extraction to the teleport graph (STU_8FAF1FE3)
            // instead of taking the minimum wait across unrelated weapon/ability graphs.
            let graph_has_teleport = graph
                .instances
                .iter()
                .flatten()
                .any(|inst| inst.class == 0x8FAF_1FE3);
            for inst in graph.instances.iter().flatten() {
                match inst.class {
                    STU_AI_PRIMARY_FIRE | STU_AI_SECONDARY_FIRE => {
                        has_ai_fire = true;
                        let btn = match inst.stored(FIELD_BUTTON) {
                            Some(Value::Guid(id)) => *id,
                            _ => 0,
                        };
                        let max_r = inst
                            .stored(FIELD_MAX_RANGE)
                            .and_then(|v| resolve_float_var(&graph, v, &merged_vars));
                        let min_r = inst
                            .stored(FIELD_MIN_RANGE)
                            .and_then(|v| resolve_float_var(&graph, v, &merged_vars));
                        if btn == BTN_PRIMARY {
                            if let Some(r) = max_r {
                                primary_range =
                                    Some(primary_range.map_or(r, |cur: f64| cur.max(r)));
                                firing_range = Some(firing_range.map_or(r, |cur: f64| cur.max(r)));
                            }
                        } else if btn == BTN_SECONDARY {
                            if let Some(r) = max_r {
                                firing_range = Some(firing_range.map_or(r, |cur: f64| cur.max(r)));
                            }
                            if let Some(r) = min_r {
                                secondary_min =
                                    Some(secondary_min.map_or(r, |cur: f64| cur.min(r)));
                            }
                        } else if btn == BTN_ABILITY {
                            if let Some(r) = max_r {
                                ability_range =
                                    Some(ability_range.map_or(r, |cur: f64| cur.max(r)));
                            }
                        }
                    }
                    STU_STATE_TRACK_TARGETS => {
                        if let Some(r_val) = inst.get("m_radius") {
                            if let Some(r) = resolve_float_var(&graph, r_val, &merged_vars) {
                                track_radii.push(r);
                            }
                        }
                    }
                    STU_PROJECTILE_VOLLEY => {
                        if inst.f32("m_gravity").is_some_and(|grav| grav.abs() > 0.01) {
                            uses_grenade_arc = true;
                        }
                    }
                    STU_WEAPON_VOLLEY => {
                        let has_proj_speed = inst
                            .get("m_projectileSpeed")
                            .is_some_and(|v| !matches!(v, Value::Null));
                        if !uses_grenade_arc && has_proj_speed {
                            if let Some(launch) =
                                inst.get("m_5EC1EB38").and_then(|v| graph.resolve(v))
                            {
                                if launch.get("m_0D30E40C").is_some_and(
                                    |v| matches!(v, Value::Array(items) if !items.is_empty()),
                                ) {
                                    uses_grenade_arc = true;
                                }
                            }
                        }
                        if !uses_grenade_arc && has_proj_speed {
                            if let Some(Value::Array(motions)) = inst.get("m_projectileMotions") {
                                if motions.iter().any(|m| {
                                    graph
                                        .resolve(m)
                                        .is_some_and(|o| o.class == STU_PROJECTILE_GRAVITY_MOTION)
                                }) {
                                    uses_grenade_arc = true;
                                }
                            }
                        }
                        if !has_proj_speed {
                            if let Some(hit) = inst.get("m_6396149F").and_then(|v| graph.resolve(v))
                            {
                                if let Some(falloff_end) = hit
                                    .get("m_157E5BC5")
                                    .and_then(|v| resolve_float_var(&graph, v, &merged_vars))
                                {
                                    hitscan_falloff_end = Some(
                                        hitscan_falloff_end
                                            .map_or(falloff_end, |cur: f64| cur.max(falloff_end)),
                                    );
                                }
                            }
                        }
                        if !uses_grenade_arc {
                            if let Some(pe) = inst
                                .get("m_projectileEntity")
                                .and_then(|v| graph.resolve(v))
                            {
                                if let Some(ed) =
                                    pe.get("m_entityDef").and_then(|v| graph.resolve(v))
                                {
                                    let pdef = ed.guid("m_entityDef");
                                    if pdef != 0 && projectile_def_has_gravity(install, pdef) {
                                        uses_grenade_arc = true;
                                    }
                                }
                            }
                        }
                    }
                    STU_STATE_WAIT if graph_has_teleport => {
                        if let Some(t_obj) = inst.get("m_timeout").and_then(|v| graph.resolve(v)) {
                            if let Some(secs) = t_obj.f32("m_value") {
                                let secs = f64::from(secs);
                                if secs.is_finite() && secs > 0.0 {
                                    let ticks = (secs / TICK_SECS).round().max(1.0) as u32;
                                    exit_ticks =
                                        Some(exit_ticks.map_or(ticks, |cur| cur.min(ticks)));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    for &g in extra_graph_guids {
        let Ok(graph) = install.stu(g) else {
            continue;
        };
        let merged_vars = graph_schema_defaults(&graph);
        for inst in graph.instances.iter().flatten() {
            if inst.class != STU_WEAPON_VOLLEY {
                continue;
            }
            let has_proj_speed = inst
                .get("m_projectileSpeed")
                .is_some_and(|v| !matches!(v, Value::Null));
            if !uses_grenade_arc && has_proj_speed {
                if let Some(Value::Array(motions)) = inst.get("m_projectileMotions") {
                    if motions.iter().any(|m| {
                        graph
                            .resolve(m)
                            .is_some_and(|o| o.class == STU_PROJECTILE_GRAVITY_MOTION)
                    }) {
                        uses_grenade_arc = true;
                    }
                }
            }
            if !uses_grenade_arc && has_proj_speed {
                if let Some(pe) = inst
                    .get("m_projectileEntity")
                    .and_then(|v| graph.resolve(v))
                {
                    if let Some(ed) = pe.get("m_entityDef").and_then(|v| graph.resolve(v)) {
                        let pdef = ed.guid("m_entityDef");
                        if pdef != 0 && projectile_def_has_gravity(install, pdef) {
                            uses_grenade_arc = true;
                        }
                    }
                }
            }
            if !has_proj_speed {
                if let Some(hit) = inst.get("m_6396149F").and_then(|v| graph.resolve(v)) {
                    if let Some(falloff_end) = hit
                        .get("m_157E5BC5")
                        .and_then(|v| resolve_float_var(&graph, v, &merged_vars))
                    {
                        hitscan_falloff_end = Some(
                            hitscan_falloff_end
                                .map_or(falloff_end, |cur: f64| cur.max(falloff_end)),
                        );
                    }
                }
            }
        }
    }

    if firing_range.is_none()
        && ability_range.is_none()
        && primary_range.is_none()
        && track_radii.is_empty()
        && !uses_grenade_arc
    {
        return None;
    }
    track_radii.sort_by(f64::total_cmp);
    track_radii.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let mut firing_range = if has_ai_fire {
        firing_range.or(ability_range)
    } else {
        None
    };
    let gate_reach = if !has_ai_fire && !uses_grenade_arc {
        track_radii.first().copied()
    } else {
        None
    };
    let (mut primary_range, secondary_min) = if primary_range.is_some() || secondary_min.is_some() {
        (primary_range, secondary_min)
    } else {
        (None, None)
    };
    if let Some(falloff_end) = hitscan_falloff_end {
        firing_range = firing_range.map(|r| r.min(falloff_end));
        primary_range = primary_range.map(|r| r.min(falloff_end));
    }
    Some((
        NpcCombatProfileEntry {
            gate_reach,
            firing_range,
            primary_range,
            secondary_min,
            uses_grenade_arc,
        },
        exit_ticks,
    ))
}

fn load_junkenstein_pairs(out: &Path) -> BTreeMap<u64, (Vec<u64>, Vec<u64>)> {
    let mut out_map = BTreeMap::new();
    let path = out.join(crate::graphs::GAME_GRAPHS);
    let Ok(file) = std::fs::File::open(path) else {
        return out_map;
    };
    let decoder = flate2::read::GzDecoder::new(std::io::BufReader::new(file));
    let Ok(doc) = serde_json::from_reader::<_, serde_json::Value>(decoder) else {
        return out_map;
    };
    let Some(pairs) = doc
        .get("junkenstein")
        .and_then(|j| j.get("pairs"))
        .and_then(serde_json::Value::as_object)
    else {
        return out_map;
    };
    let bodies = doc.get("bodies").and_then(serde_json::Value::as_object);
    for (hero_hex, pair) in pairs {
        let Ok(hero_guid) = u64::from_str_radix(
            hero_hex.trim_start_matches("0x").trim_start_matches("0X"),
            16,
        ) else {
            continue;
        };
        let mut entities = Vec::new();
        let mut weapon_graphs = Vec::new();
        for key in ["controller", "body"] {
            if let Some(hex) = pair.get(key).and_then(serde_json::Value::as_str) {
                if let Ok(g) =
                    u64::from_str_radix(hex.trim_start_matches("0x").trim_start_matches("0X"), 16)
                {
                    if g != 0 && !entities.contains(&g) {
                        entities.push(g);
                    }
                }
                if key == "body" {
                    if let Some(weapons) = bodies
                        .and_then(|map| map.get(hex))
                        .and_then(|b| b.get("weapons"))
                        .and_then(serde_json::Value::as_array)
                    {
                        for weapon in weapons {
                            if let Some(idx) = weapon.as_u64() {
                                let graph_guid = 0x0580_0000_0000_0000 | idx;
                                if !weapon_graphs.contains(&graph_guid) {
                                    weapon_graphs.push(graph_guid);
                                }
                            }
                        }
                    }
                }
            }
        }
        if !entities.is_empty() {
            out_map.insert(hero_guid, (entities, weapon_graphs));
        }
    }
    out_map
}

pub fn derive(install: &Install, out: &Path) -> Result<Vec<Output>> {
    let (balcony_pos, balcony_rot) = find_balcony_anchor(install, out)?;

    let mut profiles = BTreeMap::new();
    let paired_balcony_hero = find_balcony_hero_from_graphs(out, REAPER_BALCONY_TAG);
    let mut exit_hero = paired_balcony_hero.unwrap_or(0);
    let mut exit_ticks = 0u32;

    let pairs = load_junkenstein_pairs(out);
    if !pairs.is_empty() {
        for (hero_guid, (entity_guids, weapon_graphs)) in pairs {
            let Some((entry, derived_ticks)) =
                derive_npc_profile(install, &entity_guids, &weapon_graphs)
            else {
                continue;
            };
            if paired_balcony_hero == Some(hero_guid) {
                exit_ticks = derived_ticks.unwrap_or(0);
            } else if exit_hero == 0 && entry.firing_range.is_some() {
                exit_hero = hero_guid;
                exit_ticks = derived_ticks.unwrap_or(0);
            }
            profiles.insert(guid_hex(hero_guid), entry);
        }
    } else {
        let hero_guids = install.guids(HERO_TYPE);
        for (hero_guid, result) in install.stu_all(&hero_guids) {
            let Ok(hero_asset) = result else {
                continue;
            };
            let Some(hero) = hero_asset.instance(STU_HERO) else {
                continue;
            };
            let mut entity_guids = Vec::new();
            for (_, v) in hero.fields.iter().take(hero.stored) {
                if let Value::Guid(g) = *v {
                    if (g >> 48) == 0x0400 && g != 0 && !entity_guids.contains(&g) {
                        entity_guids.push(g);
                    }
                }
            }
            if entity_guids.is_empty() {
                continue;
            }
            let Some((entry, derived_ticks)) = derive_npc_profile(install, &entity_guids, &[])
            else {
                continue;
            };
            if paired_balcony_hero == Some(hero_guid) {
                exit_ticks = derived_ticks.unwrap_or(0);
            } else if exit_hero == 0 && entry.firing_range.is_some() {
                exit_hero = hero_guid;
                exit_ticks = derived_ticks.unwrap_or(0);
            }
            profiles.insert(guid_hex(hero_guid), entry);
        }
    }

    let catalog = NpcCombatProfilesCatalog {
        version: 1,
        balcony_exit: BalconyExitProfile {
            hero: guid_hex(exit_hero),
            anchor_tag: guid_hex(REAPER_BALCONY_TAG),
            position: balcony_pos,
            exit_yaw: yaw_from_quaternion(balcony_rot),
            exit_ticks,
        },
        profiles,
    };
    Ok(vec![Output::json_typed(NPC_PROFILES, &catalog)])
}

fn find_balcony_hero_from_graphs(out: &Path, anchor_tag: u64) -> Option<u64> {
    let path = out.join(crate::graphs::GAME_GRAPHS);
    let file = std::fs::File::open(path).ok()?;
    let decoder = flate2::read::GzDecoder::new(std::io::BufReader::new(file));
    let doc: serde_json::Value = serde_json::from_reader(decoder).ok()?;
    let target_tag_hex = guid_hex(anchor_tag);
    for graph in doc.get("graphs")?.as_array()? {
        let Some(nodes) = graph.get("nodes").and_then(serde_json::Value::as_array) else {
            continue;
        };
        for node in nodes {
            if node.get("class").and_then(serde_json::Value::as_str) != Some("STU_37D754C8") {
                continue;
            }
            let Some(entries) = node
                .get("fields")
                .and_then(|f| f.get("m_36F7B64C"))
                .and_then(|f| f.get("m_36F7B64C"))
                .and_then(|f| f.get("m_17BB822A"))
                .and_then(serde_json::Value::as_array)
            else {
                continue;
            };
            let mut matched_tag = false;
            let mut hero_hex = None;
            for entry in entries {
                let vid = entry.get("m_0D09D2D9").and_then(serde_json::Value::as_str);
                let Some(val) = entry.get("m_value") else {
                    continue;
                };
                if vid == Some(VAR_SPAWN_ANCHOR_TAG) {
                    matched_tag |= val
                        .get("m_7D7C86A1")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case(&target_tag_hex));
                } else if vid == Some(VAR_SPAWN_HERO) {
                    hero_hex = val.get("m_hero").and_then(serde_json::Value::as_str);
                }
            }
            if matched_tag {
                if let Some(hex) = hero_hex {
                    if let Ok(guid) = u64::from_str_radix(
                        hex.trim_start_matches("0x").trim_start_matches("0X"),
                        16,
                    ) {
                        if (guid >> 48) == 0x02E0 {
                            return Some(guid);
                        }
                    }
                }
            }
        }
    }
    None
}

fn find_balcony_anchor(install: &Install, out: &Path) -> Result<([f64; 3], [f64; 4])> {
    if let Ok(found) =
        find_tagged_entity_transform(install, JUNKENSTEIN_ENTITY_CHUNK, REAPER_BALCONY_TAG)
    {
        return Ok(found);
    }
    read_balcony_from_map_world(out).ok_or_else(|| {
        asset_error(format!(
            "missing balcony anchor tag {} in map entity chunk {}",
            guid_hex(REAPER_BALCONY_TAG),
            guid_hex(JUNKENSTEIN_ENTITY_CHUNK)
        ))
    })
}

fn read_balcony_from_map_world(out: &Path) -> Option<([f64; 3], [f64; 4])> {
    let raw = std::fs::read(out.join("data/junkenstein/junkenstein-map-world.json")).ok()?;
    let doc: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let tag_hex = guid_hex(REAPER_BALCONY_TAG);
    let entities = doc.get("entities")?.as_array()?;
    for entity in entities {
        let has_tag = entity
            .get("components")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|comps| {
                comps.iter().any(|c| {
                    c.get("fields")
                        .and_then(|f| f.get("m_targetTags"))
                        .or_else(|| c.get("m_targetTags"))
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|tags| {
                            tags.iter().any(|t| {
                                t.as_str().is_some_and(|s| s.eq_ignore_ascii_case(&tag_hex))
                            })
                        })
                })
            });
        if !has_tag {
            continue;
        }
        let pos = entity.get("position")?.as_array()?;
        let rot = entity
            .get("rotation")
            .and_then(serde_json::Value::as_array)
            .filter(|r| r.len() == 4)
            .and_then(|r| {
                Some([
                    r[0].as_f64()?,
                    r[1].as_f64()?,
                    r[2].as_f64()?,
                    r[3].as_f64()?,
                ])
            })
            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
        if pos.len() == 3 {
            return Some(([pos[0].as_f64()?, pos[1].as_f64()?, pos[2].as_f64()?], rot));
        }
    }
    None
}
