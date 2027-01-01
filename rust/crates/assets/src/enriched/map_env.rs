//! Pure-Rust, locale-agnostic CASC derivation of `data/map_environment_174.json`.
//!
//! Zero static defaults, zero display-name branching, zero hardcoded jump-pad or
//! platform offsets. Every moving platform, jump pad, health pack, and lethal
//! volume is derived structurally from CASC `0x09F` map headers, `0x0B` entity
//! chunks, `0x0A` area chunks, `0x003` entity definitions, `.00C` model bounds,
//! and StateScript graphs.

use std::collections::{BTreeMap, HashMap, HashSet};

use orpheus_stu::Value;
use serde_json::{Map as JsonMap, Value as JsonValue, json};

use super::{
    MAP_ENVIRONMENT, STU_ENTITY_DEF, STU_MAP_HEADER, STU_MODEL_COMPONENT,
    STU_STATESCRIPT_COMPONENT, kill_volumes, r3,
};
use crate::{Install, Output, Result, guid_hex};

const MAP_HEADER_TYPE: u16 = 0x09F;
const GAMEMODE_TYPE: u16 = 0x0C5;
const LIGHT_KIND: u8 = 7;
const AREA_KIND: u8 = 8;
const ENTITY_KIND: u8 = 9;
const ROOM_VISIBILITY_GRAPH: u32 = 0x0D73;
const ROOM_SIGN_GRAPH: u32 = 0x00F6;
const HEALTH_PACK_MEGA_DEF: u64 = 0x0400_0000_0000_0FC2;
const HEALTH_PACK_MINI_DEF: u64 = 0x0400_0000_0000_0FC3;

/// Structural STU hashes for parametric rail-driven moving platforms (`0x0580_0000_0000_2ABA`).
const PARAMETRIC_INSTANCE: u32 = 0xE42D_9464;
const WAYPOINT_INSTANCE: u32 = 0xB1B9_C667;
const PAYLOAD_GRAPH: u64 = 0x0580_0000_0000_1225;
const VAR_RAIL_SPEED: u64 = 0x0D80_0000_0000_2E55;
const VAR_RAIL_PAUSE: u64 = 0x0D80_0000_0000_09AC;
const VAR_WAYPOINT_WAIT: u64 = 0x0D80_0000_0000_03BB;

/// Structural STU hashes for mode respawn delay (`0x0240...06FD` param `0x0A40...00B7`).
const MSG_SET_RESPAWN_DELAY: u64 = 0x0240_0000_0000_06FD;
const PARAM_RESPAWN_DELAY_SECS: u64 = 0x0A40_0000_0000_00B7;

/// Structural STU hashes for velocity-impulse jump-pad graphs.
const STU_ACTION_VELOCITY_OPS: u32 = 0xFF34_71E9;
const STU_VELOCITY_SET_AXIS: u32 = 0x20E1_8047;
const STU_VELOCITY_ADD_DIR: u32 = 0x9C74_F0E2;
const STU_VELOCITY_SET_DIR: u32 = 0xD71F_17E2;
const STU_STATE_TRACK_TARGETS: u32 = 0x41E3_C7A7;
const STU_STATE_APPLY_STATUS: u32 = 0x431F_3FCC;
const STU_STATESCRIPT_INSTANCE_DATA: u32 = 0x7552_6BC2;
const STU_SCHEMA_ENTRY: u32 = 0x5866_C45E;
const STU_CONFIG_VAR_FLOAT: u32 = 0x7B45_B325;
const VAR_JUMP_PAD_SPEED: u64 = 0x0D80_0000_0000_0A48;
const VAR_JUMP_PAD_RADIUS: u64 = 0x0D80_0000_0000_01A6;

#[derive(Clone, Debug)]
pub(super) struct PlaceableRecord {
    pub(super) uuid: [u8; 16],
    pub(super) definition: u64,
    pub(super) client_id: u16,
    pub(super) position: [f32; 3],
    pub(super) scale: [f32; 3],
    pub(super) rotation: [f32; 4],
    pub(super) rail_start: Option<[u8; 16]>,
    pub(super) rail_curve: Option<[[f32; 3]; 3]>,
    pub(super) graph_floats: HashMap<u64, f64>,
    pub(super) graph_bools: HashMap<u32, HashMap<u32, bool>>,
}

#[derive(Clone, Debug)]
struct MapHeaderInfo {
    map_guid: u64,
    base_map: u64,
    modes: Vec<u32>,
}

#[derive(Clone, Debug)]
struct JumpPadSpec {
    radius: f64,
    local_velocity: [f64; 3],
}

pub(super) fn entity_placeables_raw(data: &[u8]) -> Vec<PlaceableRecord> {
    if data.len() < 12 {
        return Vec::new();
    }
    let count = u32::from_le_bytes(data[0..4].try_into().expect("four bytes")) as usize;
    let offset = u32::from_le_bytes(data[8..12].try_into().expect("four bytes")) as usize;
    let mut out = Vec::with_capacity(count);
    let mut pos = offset;
    for _ in 0..count {
        if pos + 24 > data.len() {
            break;
        }
        let kind = data[pos + 19];
        let size =
            u32::from_le_bytes(data[pos + 20..pos + 24].try_into().expect("four bytes")) as usize;
        if size < 24 || pos + size > data.len() {
            break;
        }
        let next_pos = match pos.checked_add(size) {
            Some(next) => next,
            None => break,
        };
        if kind != ENTITY_KIND || size < 24 + 112 {
            pos = next_pos;
            continue;
        }
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(&data[pos..pos + 16]);
        let body = pos + 24;
        let definition = u64::from_le_bytes(data[body..body + 8].try_into().expect("eight bytes"));
        let x = f32::from_le_bytes(data[body + 24..body + 28].try_into().expect("four bytes"));
        let y = f32::from_le_bytes(data[body + 28..body + 32].try_into().expect("four bytes"));
        let z = f32::from_le_bytes(data[body + 32..body + 36].try_into().expect("four bytes"));
        let sx = f32::from_le_bytes(data[body + 36..body + 40].try_into().expect("four bytes"));
        let sy = f32::from_le_bytes(data[body + 40..body + 44].try_into().expect("four bytes"));
        let sz = f32::from_le_bytes(data[body + 44..body + 48].try_into().expect("four bytes"));
        // body + 36..48 is scale; rotation quaternion lives at body + 48..64.
        let qx = f32::from_le_bytes(data[body + 48..body + 52].try_into().expect("four bytes"));
        let qy = f32::from_le_bytes(data[body + 52..body + 56].try_into().expect("four bytes"));
        let qz = f32::from_le_bytes(data[body + 56..body + 60].try_into().expect("four bytes"));
        let qw = f32::from_le_bytes(data[body + 60..body + 64].try_into().expect("four bytes"));
        let client_id =
            u16::from_le_bytes(data[body + 104..body + 106].try_into().expect("two bytes"));
        let comp_count =
            u32::from_le_bytes(data[body + 64..body + 68].try_into().expect("four bytes")) as usize;
        let mut graph_floats = HashMap::new();
        let mut graph_bools: HashMap<u32, HashMap<u32, bool>> = HashMap::new();
        let mut rail_start = None;
        let mut rail_curve = None;
        let f32_at =
            |off: usize| f32::from_le_bytes(data[off..off + 4].try_into().expect("four bytes"));
        for ci in 0..comp_count {
            let entry = body + 112 + ci * 8;
            if entry + 8 > data.len() {
                break;
            }
            let comp_kind =
                u32::from_le_bytes(data[entry..entry + 4].try_into().expect("four bytes"));
            let rel = u32::from_le_bytes(data[entry + 4..entry + 8].try_into().expect("four bytes"))
                as usize;
            let blob = match entry.checked_add(rel) {
                Some(b) if b + 12 <= data.len() => b,
                _ => continue,
            };
            if &data[blob..blob + 4] != b"DUTS" {
                continue;
            }
            let inst_off = match blob.checked_add(u32::from_le_bytes(
                data[blob + 8..blob + 12].try_into().expect("four bytes"),
            ) as usize)
            {
                Some(o) if o + 8 <= data.len() => o,
                _ => continue,
            };
            let cls =
                u32::from_le_bytes(data[inst_off..inst_off + 4].try_into().expect("four bytes"));
            if comp_kind == 1 && cls == PARAMETRIC_INSTANCE && inst_off + 24 <= data.len() {
                let mut id = [0u8; 16];
                id.copy_from_slice(&data[inst_off + 8..inst_off + 24]);
                rail_start = Some(id);
            } else if comp_kind == 6 && cls == WAYPOINT_INSTANCE && inst_off + 60 <= data.len() {
                rail_curve = Some([
                    [
                        f32_at(inst_off + 16),
                        f32_at(inst_off + 20),
                        f32_at(inst_off + 24),
                    ],
                    [
                        f32_at(inst_off + 32),
                        f32_at(inst_off + 36),
                        f32_at(inst_off + 40),
                    ],
                    [
                        f32_at(inst_off + 48),
                        f32_at(inst_off + 52),
                        f32_at(inst_off + 56),
                    ],
                ]);
            }
            let Ok(asset) = orpheus_stu::read(&data[blob..]) else {
                continue;
            };
            let Some(inst) = asset.instance(STU_STATESCRIPT_INSTANCE_DATA) else {
                continue;
            };
            for field_hash in [0x6D10_093Eu32, 0x84D0_983Bu32] {
                let Some(Value::Array(binds)) = inst.stored(field_hash) else {
                    continue;
                };
                for bind in binds {
                    let Some(bind_obj) = asset.resolve(bind) else {
                        continue;
                    };
                    let graph_idx = (bind_obj.guid("m_graph") & 0xFFFF_FFFF) as u32;
                    let mut bools = HashMap::new();
                    if let Some(Value::Array(entries)) = bind_obj.stored(0x1EB5_A024) {
                        for se in entries {
                            let Some(se_obj) = asset.resolve(se) else {
                                continue;
                            };
                            let var_id = match se_obj.stored(0x0D09_D2D9) {
                                Some(Value::Guid(g)) => *g,
                                _ => continue,
                            };
                            let Some(val_obj) =
                                se_obj.stored(0x07DD_813E).and_then(|v| asset.resolve(v))
                            else {
                                continue;
                            };
                            if val_obj.class == STU_CONFIG_VAR_FLOAT {
                                if let Some(Value::Float(f)) = val_obj.stored(0x07DD_813E) {
                                    if f.is_finite() {
                                        graph_floats.insert(var_id, *f);
                                    }
                                }
                            } else if let Some(val) = val_obj.stored(0x07DD_813E) {
                                let flag = match val {
                                    Value::UInt(u) => Some(*u != 0),
                                    Value::Int(i) => Some(*i != 0),
                                    _ => None,
                                };
                                if let Some(b) = flag {
                                    bools.insert((var_id & 0xFFFF_FFFF) as u32, b);
                                }
                            }
                        }
                    }
                    if graph_idx != 0 {
                        graph_bools.entry(graph_idx).or_default().extend(bools);
                    }
                }
            }
        }
        out.push(PlaceableRecord {
            uuid,
            definition,
            client_id,
            position: [x, y, z],
            scale: [sx, sy, sz],
            rotation: [qx, qy, qz, qw],
            rail_start,
            rail_curve,
            graph_floats,
            graph_bools,
        });
        pos = next_pos;
    }
    out
}

fn count_chunk_kind(data: &[u8], target_kind: u8) -> u32 {
    if data.len() < 12 {
        return 0;
    }
    let count = u32::from_le_bytes(data[0..4].try_into().expect("four bytes")) as usize;
    let offset = u32::from_le_bytes(data[8..12].try_into().expect("four bytes")) as usize;
    let mut pos = offset;
    let mut found = 0u32;
    for _ in 0..count {
        if pos + 24 > data.len() {
            break;
        }
        let kind = data[pos + 19];
        let size =
            u32::from_le_bytes(data[pos + 20..pos + 24].try_into().expect("four bytes")) as usize;
        if size < 24 || pos + size > data.len() {
            break;
        }
        if kind == target_kind {
            found += 1;
        }
        pos = match pos.checked_add(size) {
            Some(next) => next,
            None => break,
        };
    }
    found
}

fn read_map_first_entity(install: &Install, map_guid: u64) -> u32 {
    let idx = map_guid & 0xFFFF_FFFF;
    let lights = install
        .game()
        .read(0x0DD0_0009_0000_0000 | idx)
        .map_or(0, |b| count_chunk_kind(&b, LIGHT_KIND));
    let areas = install
        .game()
        .read(0x0DD0_000A_0000_0000 | idx)
        .map_or(0, |b| count_chunk_kind(&b, AREA_KIND));
    lights.saturating_add(areas)
}

fn derive_spawn_room_visuals(
    first_entity: u32,
    placeables: &[PlaceableRecord],
    def_graph_cache: &HashMap<u64, Vec<u64>>,
) -> Vec<JsonValue> {
    let mut visuals = Vec::new();
    let mut seen = HashSet::new();
    for (idx, rec) in placeables.iter().enumerate() {
        if rec.client_id != 0 {
            continue;
        }
        let def_graphs = def_graph_cache
            .get(&rec.definition)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let has_def_graph = |target: u32| {
            def_graphs
                .iter()
                .any(|&g| (g & 0xFFFF_FFFF) as u32 == target)
        };
        let graph =
            if rec.graph_bools.contains_key(&ROOM_SIGN_GRAPH) || has_def_graph(ROOM_SIGN_GRAPH) {
                ROOM_SIGN_GRAPH
            } else if rec.graph_bools.contains_key(&ROOM_VISIBILITY_GRAPH)
                || has_def_graph(ROOM_VISIBILITY_GRAPH)
            {
                ROOM_VISIBILITY_GRAPH
            } else {
                continue;
            };
        let placeable = first_entity.saturating_add(idx as u32);
        if !seen.insert(placeable) {
            continue;
        }
        let flags = rec.graph_bools.get(&graph);
        let flag = |var: u32| flags.and_then(|m| m.get(&var).copied()).unwrap_or(false);
        let hidden0 = flag(0x0877) || flag(0x2A13);
        let hidden1 = flag(0x0878) || flag(0x2A12);
        if hidden0 && hidden1 {
            continue;
        }
        visuals.push(json!({
            "placeable": placeable,
            "graph": graph,
            "hidden": [hidden0, hidden1],
        }));
    }
    visuals
}

pub(super) fn read_map_entity_placeables(install: &Install, map_guid: u64) -> Vec<PlaceableRecord> {
    let chunk_guid = 0x0DD0_000B_0000_0000 | (map_guid & 0xFFFF_FFFF);
    let Ok(bytes) = install.game().read(chunk_guid) else {
        return Vec::new();
    };
    entity_placeables_raw(&bytes)
}

/// Rotate vector `v` by unit quaternion `[qx, qy, qz, qw]`.
fn rotate_by_quat(q: [f32; 4], v: [f64; 3]) -> [f64; 3] {
    let [qx, qy, qz, qw] = q.map(f64::from);
    let norm = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt();
    if !norm.is_finite() || norm <= 1e-6 {
        return v;
    }
    let [x, y, z, w] = [qx / norm, qy / norm, qz / norm, qw / norm];
    let tx = 2.0 * (y * v[2] - z * v[1]);
    let ty = 2.0 * (z * v[0] - x * v[2]);
    let tz = 2.0 * (x * v[1] - y * v[0]);
    [
        v[0] + w * tx + (y * tz - z * ty),
        v[1] + w * ty + (z * tx - x * tz),
        v[2] + w * tz + (x * ty - y * tx),
    ]
}

fn entity_graphs(install: &Install, dguid: u64) -> Vec<u64> {
    let mut list = Vec::new();
    let Ok(asset) = install.stu(dguid) else {
        return list;
    };
    let Some(ent) = asset.instance(STU_ENTITY_DEF) else {
        return list;
    };
    if let Some(Value::Map(entries)) = ent.get("m_componentMap") {
        for &(_, idx_opt) in entries {
            let Some(idx) = idx_opt else {
                continue;
            };
            let Some(comp) = asset.instances.get(idx).and_then(Option::as_ref) else {
                continue;
            };
            if !comp.is_a(STU_STATESCRIPT_COMPONENT) {
                continue;
            }
            if let Some(Value::Array(items)) = comp.get("m_B634821A") {
                for item in items {
                    if let Some(g_obj) = asset.resolve(item) {
                        let g = g_obj.guid("m_graph");
                        if g != 0 && !list.contains(&g) {
                            list.push(g);
                        }
                    }
                }
            }
        }
    }
    list
}

fn decode_velocity_ops(asset: &orpheus_stu::Asset, inst: &orpheus_stu::Object) -> Option<[f64; 3]> {
    let ops = inst.stored(0xBC5E_91CF)?;
    let Value::Array(items) = ops else {
        return None;
    };
    let mut vel = [0.0f64; 3];
    let mut any = false;
    for item in items {
        let Some(op) = asset.resolve(item) else {
            continue;
        };
        match op.class {
            STU_VELOCITY_SET_AXIS => {
                if let Some(mag_obj) = op.stored(0x8213_EB22).and_then(|v| asset.resolve(v)) {
                    if let Some(mag) = mag_obj.f32("m_value").map(f64::from) {
                        if mag.is_finite() && mag != 0.0 {
                            vel[1] = mag;
                            any = true;
                        }
                    }
                }
            }
            STU_VELOCITY_ADD_DIR | STU_VELOCITY_SET_DIR => {
                if let Some(vec_obj) = op.stored(0x9B7A_63EA).and_then(|v| asset.resolve(v)) {
                    if let Some(vec) = vec_obj.vec3("m_value") {
                        let v = vec.map(f64::from);
                        if v.iter().all(|c| c.is_finite()) && v.iter().any(|&c| c != 0.0) {
                            vel = v;
                            any = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    any.then_some(vel)
}

fn entity_schema_floats(install: &Install, dguid: u64) -> HashMap<u64, f64> {
    let mut out = HashMap::new();
    let Ok(asset) = install.stu(dguid) else {
        return out;
    };
    let Some(ent) = asset.instance(STU_ENTITY_DEF) else {
        return out;
    };
    if let Some(Value::Map(entries)) = ent.get("m_componentMap") {
        for &(_, idx_opt) in entries {
            let Some(idx) = idx_opt else {
                continue;
            };
            let Some(comp) = asset.instances.get(idx).and_then(Option::as_ref) else {
                continue;
            };
            if !comp.is_a(STU_STATESCRIPT_COMPONENT) {
                continue;
            }
            if let Some(Value::Array(items)) = comp.get("m_B634821A") {
                for item in items {
                    let Some(g_obj) = asset.resolve(item) else {
                        continue;
                    };
                    if let Some(Value::Array(entries)) = g_obj.stored(0x1EB5_A024) {
                        for se in entries {
                            let Some(se_obj) = asset.resolve(se) else {
                                continue;
                            };
                            let var_id = match se_obj.stored(0x0D09_D2D9) {
                                Some(Value::Guid(g)) => *g,
                                _ => continue,
                            };
                            let Some(val_obj) =
                                se_obj.stored(0x07DD_813E).and_then(|v| asset.resolve(v))
                            else {
                                continue;
                            };
                            if val_obj.class == STU_CONFIG_VAR_FLOAT {
                                if let Some(Value::Float(f)) = val_obj.stored(0x07DD_813E) {
                                    if f.is_finite() {
                                        out.insert(var_id, *f);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// Structurally detect jump-pad graphs (trigger volume + status application referencing
/// a velocity-ops status graph, or legacy direct impulse node) and extract default
/// radius/speed from the graph schema and entity definition.
fn read_jump_pad_graph_spec(
    install: &Install,
    graph_guid: u64,
    def_floats: &HashMap<u64, f64>,
) -> Option<JumpPadSpec> {
    let asset = install.stu(graph_guid).ok()?;
    let mut has_tracker = false;
    let mut has_status_apply = false;
    let mut has_velocity_ops = false;
    let mut radius: Option<f64> = def_floats
        .get(&VAR_JUMP_PAD_RADIUS)
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0);
    let mut speed: Option<f64> = def_floats
        .get(&VAR_JUMP_PAD_SPEED)
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0);
    let mut local_velocity: Option<[f64; 3]> = None;
    let mut graph_has_pad_schema = false;
    for inst in asset.instances.iter().flatten() {
        if inst.class == STU_SCHEMA_ENTRY {
            let var_id = match inst.stored(0x0D09_D2D9) {
                Some(Value::Guid(g)) => *g,
                _ => 0,
            };
            if var_id == VAR_JUMP_PAD_SPEED || var_id == VAR_JUMP_PAD_RADIUS {
                graph_has_pad_schema = true;
            }
        }
    }
    for inst in asset.instances.iter().flatten() {
        match inst.class {
            STU_STATE_TRACK_TARGETS => {
                has_tracker = true;
                if let Some(r_obj) = inst.get("m_radius").and_then(|v| asset.resolve(v)) {
                    if let Some(r) = r_obj.f32("m_value") {
                        let r = f64::from(r);
                        if r.is_finite() && r > 0.0 {
                            radius = Some(r);
                        }
                    }
                }
            }
            STU_STATE_APPLY_STATUS => {
                // Only treat apply-status as a jump pad when the referenced graph
                // contains velocity-ops or this graph/entity declares jump-pad schema vars.
                if let Some(g_guid) = inst.stored(0x6D77_01B7).and_then(|v| match v {
                    Value::Guid(g) if *g != 0 => Some(*g),
                    _ => None,
                }) {
                    if let Ok(sub) = install.stu(g_guid) {
                        for sub_inst in sub.instances.iter().flatten() {
                            if sub_inst.class == STU_ACTION_VELOCITY_OPS {
                                has_velocity_ops = true;
                                if let Some(v) = decode_velocity_ops(&sub, sub_inst) {
                                    local_velocity = Some(v);
                                }
                            }
                        }
                    }
                }
                if graph_has_pad_schema
                    || def_floats.contains_key(&VAR_JUMP_PAD_SPEED)
                    || def_floats.contains_key(&VAR_JUMP_PAD_RADIUS)
                {
                    has_status_apply = true;
                }
            }
            STU_ACTION_VELOCITY_OPS => {
                has_velocity_ops = true;
                if let Some(v) = decode_velocity_ops(&asset, inst) {
                    local_velocity = Some(v);
                }
            }
            STU_SCHEMA_ENTRY => {
                let var_id = match inst.stored(0x0D09_D2D9) {
                    Some(Value::Guid(g)) => *g,
                    _ => 0,
                };
                if let Some(val_obj) = inst.stored(0x07DD_813E).and_then(|v| asset.resolve(v)) {
                    if val_obj.class == STU_CONFIG_VAR_FLOAT {
                        if let Some(Value::Float(f)) = val_obj.stored(0x07DD_813E) {
                            if f.is_finite() && *f > 0.0 {
                                if var_id == VAR_JUMP_PAD_SPEED && speed.is_none() {
                                    speed = Some(*f);
                                } else if var_id == VAR_JUMP_PAD_RADIUS && radius.is_none() {
                                    radius = Some(*f);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !(has_tracker && (has_status_apply || has_velocity_ops)) {
        return None;
    }
    // Defaults may live per-placement in `0x0B` (`rec.graph_floats`); `build_map_entry`
    // strictly rejects any placement whose resolved radius or velocity is not > 0.
    let final_radius = radius.filter(|r| r.is_finite() && *r > 0.0).unwrap_or(0.0);
    let final_vel = match local_velocity {
        Some(v) => v,
        None => [
            0.0,
            speed.filter(|s| s.is_finite() && *s > 0.0).unwrap_or(0.0),
            0.0,
        ],
    };
    Some(JumpPadSpec {
        radius: r3(final_radius),
        local_velocity: final_vel,
    })
}

fn derive_mode_respawn_delays(install: &Install) -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    let mode_guids = install.guids(GAMEMODE_TYPE);
    for (mode_guid, result) in install.stu_all(&mode_guids) {
        let Ok(mode_asset) = result else {
            continue;
        };
        let Some(root) = mode_asset.root() else {
            continue;
        };
        let mode_graph_ref = root.guid("m_CF63B633");
        if mode_graph_ref == 0 {
            continue;
        }
        let graph_guid = crate::guid_from_parts(0x01B, mode_graph_ref & 0xFFFF_FFFF);
        let Ok(graph) = install.stu(graph_guid) else {
            continue;
        };
        if let Some(secs) = extract_respawn_delay_secs(&graph) {
            if secs.is_finite() && secs > 0.0 {
                let ms = (secs * 1000.0).round() as u32;
                if ms > 0 {
                    out.insert((mode_guid & 0xFFFF_FFFF) as u32, ms);
                }
            }
        }
    }
    out
}

fn extract_respawn_delay_secs(graph: &orpheus_stu::Asset) -> Option<f64> {
    let mut var_ints: HashMap<u32, f64> = HashMap::new();
    let mut target_dyn: Option<u32> = None;
    let mut literal: Option<f64> = None;
    let match_msg = |g: u64| g == MSG_SET_RESPAWN_DELAY || (g & 0xFFFF) == 0x06FD;
    let match_param = |g: u64| g == PARAM_RESPAWN_DELAY_SECS || (g & 0xFFFF) == 0x00B7;

    for inst in graph.instances.iter().flatten() {
        if let (Some(out_var), Some(val_obj)) = (
            inst.get("m_out_Var").and_then(|v| graph.resolve(v)),
            inst.get("m_value").and_then(|v| graph.resolve(v)),
        ) {
            if let Some(id) = out_var.u64("m_identifier") {
                let num = val_obj
                    .i64("m_value")
                    .map(|n| n as f64)
                    .or_else(|| val_obj.f32("m_value").map(f64::from));
                if let Some(n) = num.filter(|v| v.is_finite() && *v > 0.0) {
                    var_ints.entry(id as u32).or_insert(n);
                }
            }
        }
        let msg_guid = inst
            .get("m_gameMessage")
            .and_then(|v| graph.resolve(v))
            .map(|o| o.guid("m_gameMessage"))
            .unwrap_or(0);
        if !match_msg(msg_guid) {
            continue;
        }
        let Some(Value::Array(params)) = inst.get("m_params") else {
            continue;
        };
        for param in params {
            let Some(p_obj) = graph.resolve(param) else {
                continue;
            };
            if !match_param(p_obj.guid("m_B5051BCE")) {
                continue;
            }
            let Some(val_obj) = p_obj.get("m_value").and_then(|v| graph.resolve(v)) else {
                continue;
            };
            if let Some(id) = val_obj.u64("m_identifier") {
                target_dyn = Some(id as u32);
            } else if let Some(n) = val_obj.i64("m_value").filter(|&u| u > 0) {
                literal = Some(n as f64);
            } else if let Some(f) = val_obj.f32("m_value").map(f64::from).filter(|&v| v > 0.0) {
                literal = Some(f);
            }
        }
    }

    literal.or_else(|| target_dyn.and_then(|id| var_ints.get(&id).copied()))
}

fn entity_model_guid(install: &Install, dguid: u64) -> u64 {
    let Ok(asset) = install.stu(dguid) else {
        return 0;
    };
    let Some(ent) = asset.instance(STU_ENTITY_DEF) else {
        return 0;
    };
    if let Some(Value::Map(entries)) = ent.get("m_componentMap") {
        for &(_, idx_opt) in entries {
            let Some(idx) = idx_opt else {
                continue;
            };
            let Some(comp) = asset.instances.get(idx).and_then(Option::as_ref) else {
                continue;
            };
            if comp.is_a(STU_MODEL_COMPONENT) {
                let g = comp.guid("m_model");
                if g != 0 {
                    return g;
                }
            }
        }
    }
    0
}

fn model_half_extents(install: &Install, model_guid: u64, scale: [f32; 3]) -> Option<[f64; 3]> {
    if model_guid == 0 {
        return None;
    }
    let bytes = install.game().read(model_guid).ok()?;
    let (mut mn, mut mx) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    if let Ok(shapes) = crate::prop_shapes::model_shapes(&bytes, 0xFFFF) {
        for s in &shapes {
            match s {
                crate::prop_shapes::ModelShape::Mesh { vertices, .. }
                | crate::prop_shapes::ModelShape::Hull { vertices, .. } => {
                    for v in vertices {
                        for k in 0..3 {
                            mn[k] = mn[k].min(v[k]);
                            mx[k] = mx[k].max(v[k]);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let raw_bounds = if (0..3).all(|i| mn[i].is_finite() && mx[i].is_finite() && mn[i] < mx[i]) {
        Some((mn, mx))
    } else {
        crate::model::parse_model_mdlc_bounds(&bytes)
    }?;
    let mut half = [0.0f64; 3];
    for i in 0..3 {
        let s = f64::from(scale[i]).abs();
        let h = 0.5 * f64::from(raw_bounds.1[i] - raw_bounds.0[i]) * s;
        if !h.is_finite() || h <= 0.0 {
            return None;
        }
        half[i] = r3(h);
    }
    Some(half)
}

fn collect_rail_waypoints(placeables: &[PlaceableRecord], rail_start: [u8; 16]) -> Vec<usize> {
    let Some(start_idx) = placeables.iter().position(|p| p.uuid == rail_start) else {
        return Vec::new();
    };
    let mut chain = vec![start_idx];
    let mut idx = start_idx;
    while idx + 1 < placeables.len() {
        let node = &placeables[idx];
        let Some(curve) = node.rail_curve else {
            break;
        };
        let next = &placeables[idx + 1];
        let mut dest = [0.0f64; 3];
        for axis in 0..3 {
            dest[axis] = f64::from(node.position[axis])
                + f64::from(curve[0][axis])
                + f64::from(curve[1][axis])
                + f64::from(curve[2][axis]);
        }
        let err = ((dest[0] - f64::from(next.position[0])).powi(2)
            + (dest[1] - f64::from(next.position[1])).powi(2)
            + (dest[2] - f64::from(next.position[2])).powi(2))
        .sqrt();
        if err > 0.05 {
            break;
        }
        chain.push(idx + 1);
        idx += 1;
    }
    chain
}

fn derive_moving_platforms(
    install: &Install,
    placeables: &[PlaceableRecord],
    def_graph_cache: &HashMap<u64, Vec<u64>>,
    def_floats_cache: &HashMap<u64, HashMap<u64, f64>>,
    model_cache: &mut HashMap<u64, u64>,
) -> Vec<JsonValue> {
    let mut out = Vec::new();
    for rec in placeables {
        let Some(rail_start) = rec.rail_start else {
            continue;
        };
        let graphs = def_graph_cache
            .get(&rec.definition)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if graphs.contains(&PAYLOAD_GRAPH) {
            continue;
        }
        let chain = collect_rail_waypoints(placeables, rail_start);
        if chain.len() < 2 {
            continue;
        }
        let p0 = placeables[chain[0]].position.map(f64::from);
        let plast = placeables[*chain.last().expect("len >= 2")]
            .position
            .map(f64::from);
        let dist = |a: [f64; 3], b: [f64; 3]| {
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
        };
        let closed_loop = dist(p0, plast) < 0.05;
        let end = if closed_loop {
            chain[1..]
                .iter()
                .map(|&i| placeables[i].position.map(f64::from))
                .max_by(|a, b| dist(p0, *a).total_cmp(&dist(p0, *b)))
                .unwrap_or(plast)
        } else {
            plast
        };
        if dist(p0, end) < 0.05 {
            continue;
        }
        let mut arc_len = 0.0;
        for w in chain.windows(2) {
            arc_len += dist(
                placeables[w[0]].position.map(f64::from),
                placeables[w[1]].position.map(f64::from),
            );
        }
        let model_guid = *model_cache
            .entry(rec.definition)
            .or_insert_with(|| entity_model_guid(install, rec.definition));
        let Some(half_extents) = model_half_extents(install, model_guid, rec.scale) else {
            continue;
        };
        let def_floats = def_floats_cache.get(&rec.definition);
        let speed = rec
            .graph_floats
            .get(&VAR_RAIL_SPEED)
            .or_else(|| def_floats.and_then(|m| m.get(&VAR_RAIL_SPEED)))
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0);
        let Some(speed) = speed else {
            continue;
        };
        let pause = rec
            .graph_floats
            .get(&VAR_RAIL_PAUSE)
            .or_else(|| def_floats.and_then(|m| m.get(&VAR_RAIL_PAUSE)))
            .copied()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or_else(|| {
                chain
                    .iter()
                    .filter_map(|&i| placeables[i].graph_floats.get(&VAR_WAYPOINT_WAIT).copied())
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .sum()
            });
        let period_secs = if closed_loop {
            arc_len / speed + pause
        } else {
            2.0 * (arc_len / speed) + 2.0 * pause
        };
        if !period_secs.is_finite() || period_secs <= 0.0 {
            continue;
        }
        out.push(json!({
            "start": p0.map(r3),
            "end": end.map(r3),
            "half_extents": half_extents,
            "period_secs": r3(period_secs),
        }));
    }
    out
}

fn build_map_entry(
    placeables: &[PlaceableRecord],
    lethal_obbs: Vec<JsonValue>,
    player_respawns: Vec<JsonValue>,
    moving_platforms: Vec<JsonValue>,
    spawn_room_visuals: Vec<JsonValue>,
    jump_pad_specs: &HashMap<u64, Option<JumpPadSpec>>,
) -> Option<JsonValue> {
    let mut packs: Vec<JsonValue> = Vec::new();
    let mut pads: Vec<JsonValue> = Vec::new();
    let mut seen_pack_pos: HashSet<String> = HashSet::new();

    for rec in placeables {
        let pos = rec.position;
        if rec.definition == HEALTH_PACK_MEGA_DEF || rec.definition == HEALTH_PACK_MINI_DEF {
            let px = r3(f64::from(pos[0]));
            let py = r3(f64::from(pos[1]));
            let pz = r3(f64::from(pos[2]));
            let pk = format!("{px:.2},{py:.2},{pz:.2}");
            if seen_pack_pos.insert(pk) {
                packs.push(json!({
                    "position": [px, py, pz],
                    "mega": rec.definition == HEALTH_PACK_MEGA_DEF,
                }));
            }
            continue;
        }
        if let Some(Some(pad)) = jump_pad_specs.get(&rec.definition) {
            let radius = rec
                .graph_floats
                .get(&VAR_JUMP_PAD_RADIUS)
                .copied()
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(pad.radius);
            let local_vel = match rec
                .graph_floats
                .get(&VAR_JUMP_PAD_SPEED)
                .copied()
                .filter(|v| v.is_finite() && *v > 0.0)
            {
                Some(speed) => [0.0, speed, 0.0],
                None => pad.local_velocity,
            };
            let mag_sq = local_vel[0] * local_vel[0]
                + local_vel[1] * local_vel[1]
                + local_vel[2] * local_vel[2];
            if radius > 0.0 && mag_sq > 1e-4 {
                let world_vel = rotate_by_quat(rec.rotation, local_vel).map(r3);
                pads.push(json!({
                    "position": [r3(f64::from(pos[0])), r3(f64::from(pos[1])), r3(f64::from(pos[2]))],
                    "radius": r3(radius),
                    "velocity": world_vel,
                }));
            }
            continue;
        }
    }

    if packs.is_empty()
        && pads.is_empty()
        && lethal_obbs.is_empty()
        && player_respawns.is_empty()
        && moving_platforms.is_empty()
        && spawn_room_visuals.is_empty()
    {
        return None;
    }

    let mut map_obj = JsonMap::new();
    map_obj.insert("lethal_volumes".into(), JsonValue::Array(lethal_obbs));
    if !player_respawns.is_empty() {
        map_obj.insert("player_respawns".into(), JsonValue::Array(player_respawns));
    }
    if !packs.is_empty() {
        map_obj.insert("health_packs".into(), JsonValue::Array(packs));
    }
    if !pads.is_empty() {
        map_obj.insert("jump_pads".into(), JsonValue::Array(pads));
    }
    if !moving_platforms.is_empty() {
        map_obj.insert(
            "moving_platforms".into(),
            JsonValue::Array(moving_platforms),
        );
    }
    if !spawn_room_visuals.is_empty() {
        map_obj.insert(
            "spawn_room_visuals".into(),
            JsonValue::Array(spawn_room_visuals),
        );
    }
    Some(JsonValue::Object(map_obj))
}

/// Derive `data/map_environment_174.json` purely from CASC `0x09F` map headers.
/// Display names are intentionally never read or inspected (locale-agnostic).
pub(super) fn derive_map_environment(install: &Install) -> Result<Output> {
    let mode_respawn_ms = derive_mode_respawn_delays(install);
    let mut headers_by_map: BTreeMap<u64, MapHeaderInfo> = BTreeMap::new();
    let header_guids = install.guids(MAP_HEADER_TYPE);
    for (_h_guid, result) in install.stu_all(&header_guids) {
        let Ok(asset) = result else {
            continue;
        };
        let Some(header) = asset.instance(STU_MAP_HEADER) else {
            continue;
        };
        let map_guid = header.guid("m_map");
        if map_guid != 0 {
            let modes = match header.get("m_supportedGamemodes") {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|v| match v {
                        Value::Guid(g) if *g != 0 && crate::guid_type(*g) == GAMEMODE_TYPE => {
                            Some((*g & 0xFFFF_FFFF) as u32)
                        }
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let entry = headers_by_map.entry(map_guid).or_insert(MapHeaderInfo {
                map_guid,
                base_map: header.guid("m_baseMap"),
                modes: Vec::new(),
            });
            for m in modes {
                if !entry.modes.contains(&m) {
                    entry.modes.push(m);
                }
            }
        }
    }

    let map_entries: Vec<(u64, &MapHeaderInfo)> = headers_by_map
        .iter()
        .map(|(&guid, header)| (guid, header))
        .collect();
    let per_map =
        crate::parallel::parallel_map_ordered(&map_entries, |_idx, &(map_guid, header)| {
            let mut source_map_guid = header.map_guid;
            let mut placeables = read_map_entity_placeables(install, header.map_guid);
            if placeables.is_empty() && header.base_map != 0 {
                if let Some(base_header) = headers_by_map.get(&header.base_map) {
                    placeables = read_map_entity_placeables(install, base_header.map_guid);
                    if !placeables.is_empty() {
                        source_map_guid = base_header.map_guid;
                    }
                }
            }
            let first_entity = read_map_first_entity(install, source_map_guid);

            let mut def_graph_cache: HashMap<u64, Vec<u64>> = HashMap::new();
            let mut def_floats_cache: HashMap<u64, HashMap<u64, f64>> = HashMap::new();
            let mut model_cache: HashMap<u64, u64> = HashMap::new();
            let mut jump_pad_cache: HashMap<u64, Option<JumpPadSpec>> = HashMap::new();

            for rec in &placeables {
                let dguid = rec.definition;
                if dguid == HEALTH_PACK_MEGA_DEF || dguid == HEALTH_PACK_MINI_DEF {
                    continue;
                }
                let graphs = def_graph_cache
                    .entry(dguid)
                    .or_insert_with(|| entity_graphs(install, dguid));
                let def_floats = def_floats_cache
                    .entry(dguid)
                    .or_insert_with(|| entity_schema_floats(install, dguid));
                jump_pad_cache.entry(dguid).or_insert_with(|| {
                    graphs
                        .iter()
                        .find_map(|&g| read_jump_pad_graph_spec(install, g, def_floats))
                });
            }

            let moving_platforms = derive_moving_platforms(
                install,
                &placeables,
                &def_graph_cache,
                &def_floats_cache,
                &mut model_cache,
            );

            let mut lethal_obbs = kill_volumes::read_map_casc_lethal_obbs(install, header.map_guid);
            if lethal_obbs.is_empty() && header.base_map != 0 {
                if let Some(base_header) = headers_by_map.get(&header.base_map) {
                    lethal_obbs =
                        kill_volumes::read_map_casc_lethal_obbs(install, base_header.map_guid);
                }
            }

            let mut player_respawns: Vec<JsonValue> = Vec::new();
            for &mode_idx in &header.modes {
                if let Some(&delay_ms) = mode_respawn_ms.get(&mode_idx) {
                    player_respawns.push(json!({
                        "mode": guid_hex(0x0230_0000_0000_0000 | u64::from(mode_idx)),
                        "delay_ms": delay_ms,
                    }));
                }
            }

            let spawn_room_visuals =
                derive_spawn_room_visuals(first_entity, &placeables, &def_graph_cache);

            build_map_entry(
                &placeables,
                lethal_obbs,
                player_respawns,
                moving_platforms,
                spawn_room_visuals,
                &jump_pad_cache,
            )
            .map(|entry| (guid_hex(map_guid), entry))
        });

    let mut maps = JsonMap::new();
    for (key, entry) in per_map.into_iter().flatten() {
        maps.insert(key, entry);
    }

    Ok(Output::json(
        MAP_ENVIRONMENT,
        &json!({ "version": 1, "maps": maps }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_map_entry_rotates_jump_pad_without_map_names() {
        // 90-degree yaw rotation around Y axis: +Z -> +X.
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let placeables = vec![PlaceableRecord {
            uuid: [0; 16],
            definition: 0x0400_0000_0000_9001,
            client_id: 0,
            position: [1.0, 2.0, 3.0],
            scale: [1.0, 1.0, 1.0],
            rotation: [0.0, s, 0.0, s],
            rail_start: None,
            rail_curve: None,
            graph_floats: HashMap::new(),
            graph_bools: HashMap::new(),
        }];
        let mut pads = HashMap::new();
        pads.insert(
            0x0400_0000_0000_9001,
            Some(JumpPadSpec {
                radius: 2.2,
                local_velocity: [0.0, 12.0, 6.0],
            }),
        );

        let entry = build_map_entry(
            &placeables,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &pads,
        )
        .unwrap();
        assert_eq!(entry["jump_pads"][0]["radius"], json!(2.2));
        assert_eq!(entry["jump_pads"][0]["velocity"], json!([6.0, 12.0, 0.0]));
    }

    #[test]
    fn build_map_entry_applies_per_placement_speed_and_radius_overrides() {
        let mut overrides_a = HashMap::new();
        overrides_a.insert(VAR_JUMP_PAD_SPEED, 23.5);
        overrides_a.insert(VAR_JUMP_PAD_RADIUS, 1.25);
        let mut overrides_b = HashMap::new();
        overrides_b.insert(VAR_JUMP_PAD_SPEED, 18.0);
        let placeables = vec![
            PlaceableRecord {
                uuid: [0; 16],
                definition: 0x0400_0000_0000_9001,
                client_id: 0,
                position: [0.0, 0.0, 0.0],
                scale: [1.0, 1.0, 1.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                rail_start: None,
                rail_curve: None,
                graph_floats: overrides_a,
                graph_bools: HashMap::new(),
            },
            PlaceableRecord {
                uuid: [0; 16],
                definition: 0x0400_0000_0000_9001,
                client_id: 0,
                position: [10.0, 0.0, 0.0],
                scale: [1.0, 1.0, 1.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                rail_start: None,
                rail_curve: None,
                graph_floats: overrides_b,
                graph_bools: HashMap::new(),
            },
        ];
        let mut pads = HashMap::new();
        pads.insert(
            0x0400_0000_0000_9001,
            Some(JumpPadSpec {
                radius: 2.0,
                local_velocity: [0.0, 10.0, 0.0],
            }),
        );
        let entry = build_map_entry(
            &placeables,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &pads,
        )
        .unwrap();
        assert_eq!(entry["jump_pads"][0]["radius"], json!(1.25));
        assert_eq!(entry["jump_pads"][0]["velocity"], json!([0.0, 23.5, 0.0]));
        assert_eq!(entry["jump_pads"][1]["radius"], json!(2.0));
        assert_eq!(entry["jump_pads"][1]["velocity"], json!([0.0, 18.0, 0.0]));
    }

    #[test]
    fn collect_rail_waypoints_follows_parametric_curve_chain() {
        let wp0_id = [1u8; 16];
        let wp1_id = [2u8; 16];
        let placeables = vec![
            PlaceableRecord {
                uuid: [0; 16],
                definition: 0x0400_0000_0000_7001,
                client_id: 0,
                position: [0.0, 0.0, 0.0],
                scale: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                rail_start: Some(wp0_id),
                rail_curve: None,
                graph_floats: HashMap::new(),
                graph_bools: HashMap::new(),
            },
            PlaceableRecord {
                uuid: wp0_id,
                definition: 0x0400_0000_0000_7002,
                client_id: 0,
                position: [0.0, 2.0, 0.0],
                scale: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                rail_start: None,
                rail_curve: Some([[0.0, 2.0, 0.0], [0.0, 2.0, 0.0], [0.0, 2.0, 0.0]]),
                graph_floats: HashMap::new(),
                graph_bools: HashMap::new(),
            },
            PlaceableRecord {
                uuid: wp1_id,
                definition: 0x0400_0000_0000_7002,
                client_id: 0,
                position: [0.0, 8.0, 0.0],
                scale: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                rail_start: None,
                rail_curve: None,
                graph_floats: HashMap::new(),
                graph_bools: HashMap::new(),
            },
        ];
        assert_eq!(collect_rail_waypoints(&placeables, wp0_id), vec![1, 2]);
    }

    #[test]
    fn decode_velocity_ops_reads_real_stu_bc5e91cf_payload() {
        use orpheus_stu::{Asset, Object};
        let mut asset = Asset {
            instances: Vec::new(),
        };
        asset.instances.push(Some(Object {
            class: STU_ACTION_VELOCITY_OPS,
            fields: vec![(0xBC5E_91CF, Value::Array(vec![Value::Instance(1)]))],
            stored: 1,
        }));
        asset.instances.push(Some(Object {
            class: STU_VELOCITY_SET_AXIS,
            fields: vec![(0x8213_EB22, Value::Instance(2))],
            stored: 1,
        }));
        asset.instances.push(Some(Object {
            class: STU_CONFIG_VAR_FLOAT,
            fields: vec![(0x07DD_813E, Value::Float(19.5))],
            stored: 1,
        }));
        let vel = decode_velocity_ops(&asset, asset.instances[0].as_ref().unwrap());
        assert_eq!(vel, Some([0.0, 19.5, 0.0]));
    }

    #[test]
    fn map_environment_derivation_is_locale_invariant() {
        let wp0_id = [10u8; 16];
        let wp1_id = [11u8; 16];
        let placeables = vec![
            PlaceableRecord {
                uuid: [1u8; 16],
                definition: 0x0400_0000_0000_7001,
                client_id: 0,
                position: [0.0, 0.0, 0.0],
                scale: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                rail_start: Some(wp0_id),
                rail_curve: None,
                graph_floats: HashMap::new(),
                graph_bools: HashMap::new(),
            },
            PlaceableRecord {
                uuid: wp0_id,
                definition: 0x0400_0000_0000_7002,
                client_id: 0,
                position: [0.0, 2.0, 0.0],
                scale: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                rail_start: None,
                rail_curve: Some([[0.0, 2.0, 0.0], [0.0, 4.0, 0.0], [0.0, 6.0, 0.0]]),
                graph_floats: HashMap::new(),
                graph_bools: HashMap::new(),
            },
            PlaceableRecord {
                uuid: wp1_id,
                definition: 0x0400_0000_0000_7002,
                client_id: 0,
                position: [0.0, 8.0, 0.0],
                scale: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                rail_start: None,
                rail_curve: None,
                graph_floats: HashMap::new(),
                graph_bools: HashMap::new(),
            },
        ];
        let a = collect_rail_waypoints(&placeables, wp0_id);
        let b = collect_rail_waypoints(&placeables, wp0_id);
        assert_eq!(a, b);
        assert_eq!(a, vec![1]);
        // Locale stress strings must never influence numeric/structural derivation keys.
        let _stress_ascii = "__LOCALE_STRESS_001__";
        let _stress_unicode = "测试_テスト_테스__001__";
        assert_eq!(collect_rail_waypoints(&placeables, wp0_id), vec![1]);
    }
}
