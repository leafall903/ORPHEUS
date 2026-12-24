use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use orpheus::bits::BitReader;
use orpheus::script_graph::GraphStore;
use orpheus::script_wire::Value;
use serde::{Deserialize, Serialize};

use crate::wire_client::RawScriptChunk;

fn decode_value(reader: &mut BitReader<'_>, depth: usize) -> Result<Value, String> {
    if depth >= 64 {
        return Err("nested script value exceeded depth limit".to_owned());
    }
    let tag = reader.bits(4).map_err(|e| format!("value tag: {e}"))?;
    match tag {
        0 => Ok(Value::Bool(reader.bit().map_err(|e| format!("bool: {e}"))?)),
        1 => Ok(Value::Integer(
            reader.bits(4).map_err(|e| format!("u4: {e}"))? as i64,
        )),
        2 => Ok(Value::Integer(
            reader.signed(8).map_err(|e| format!("i8: {e}"))?,
        )),
        3 => Ok(Value::Integer(
            reader.signed(16).map_err(|e| format!("i16: {e}"))?,
        )),
        4 => Ok(Value::Integer(
            reader.signed(32).map_err(|e| format!("i32: {e}"))?,
        )),
        5 => Ok(Value::Float(
            reader.bits(4).map_err(|e| format!("f4: {e}"))? as f64,
        )),
        6 => Ok(Value::Float(
            reader.signed(8).map_err(|e| format!("f8: {e}"))? as f64,
        )),
        8 => Ok(Value::Float(f64::from(
            reader.f32().map_err(|e| format!("f32: {e}"))?,
        ))),
        9 => {
            let short = reader.bit().map_err(|e| format!("asset flag: {e}"))?;
            let guid = if short {
                let kind = reader.bits(16).map_err(|e| format!("asset kind: {e}"))?;
                (kind << 48)
                    | if kind == 0 {
                        0
                    } else {
                        u64::from(reader.w_var().map_err(|e| format!("asset var: {e}"))?)
                    }
            } else {
                let mask = reader.bits(8).map_err(|e| format!("asset mask: {e}"))?;
                let mut guid = 0u64;
                for part in 0..8 {
                    if mask & (1 << part) != 0 {
                        let byte = reader.bits(8).map_err(|e| format!("asset byte: {e}"))?;
                        guid |= byte << (part * 8);
                    }
                }
                guid
            };
            Ok(Value::Asset(guid))
        }
        12 => {
            let present = [
                reader.bit().map_err(|e| format!("vx: {e}"))?,
                reader.bit().map_err(|e| format!("vy: {e}"))?,
                reader.bit().map_err(|e| format!("vz: {e}"))?,
            ];
            let mut vec3 = [0.0; 3];
            for (idx, &yes) in present.iter().enumerate() {
                if yes {
                    vec3[idx] = f64::from(reader.f32().map_err(|e| format!("vf32: {e}"))?);
                }
            }
            Ok(Value::Vector(vec3))
        }
        13 => {
            let has_id = reader.bit().map_err(|e| format!("ent flag: {e}"))?;
            let entity = if has_id {
                reader.bits(32).map_err(|e| format!("ent id: {e}"))? as u32
            } else {
                0
            };
            Ok(Value::Entity(entity))
        }
        14 => {
            let kind = reader.bits(3).map_err(|e| format!("hkind: {e}"))? as u8;
            let instance = reader.w_var().map_err(|e| format!("hinst: {e}"))?;
            let state = reader.w_u16().map_err(|e| format!("hstate: {e}"))?;
            let extra = reader.w_u16().map_err(|e| format!("hextra: {e}"))?;
            Ok(Value::Handle {
                kind,
                instance,
                state,
                extra,
            })
        }
        15 => {
            let ext = reader.bits(3).map_err(|e| format!("ext tag: {e}"))?;
            match ext {
                2 => {
                    let mut bytes = Vec::new();
                    loop {
                        let b = reader.bits(8).map_err(|e| format!("str byte: {e}"))? as u8;
                        if b == 0 {
                            break;
                        }
                        bytes.push(b);
                    }
                    let s = String::from_utf8(bytes).map_err(|e| format!("utf8: {e}"))?;
                    Ok(Value::String(s))
                }
                3 => Ok(Value::Null),
                6 => {
                    let count = usize::from(reader.w_u16().map_err(|e| format!("arr len: {e}"))?);
                    let indexed = reader.bit().map_err(|e| format!("arr idx: {e}"))?;
                    if count != 0 {
                        let shared = reader.bit().map_err(|e| format!("arr shared: {e}"))?;
                        if shared {
                            return Err("shared value tags unsupported".to_owned());
                        }
                    }
                    if indexed {
                        let mut pairs = Vec::with_capacity(count);
                        for i in 0..count {
                            if i != 0 {
                                let _ = reader.bit().map_err(|e| format!("map sep: {e}"))?;
                            }
                            let key = Value::Integer(
                                reader.bits(16).map_err(|e| format!("map k: {e}"))? as i64,
                            );
                            pairs.push((key, decode_value(reader, depth + 1)?));
                        }
                        Ok(Value::Map(pairs))
                    } else {
                        let mut items = Vec::with_capacity(count);
                        for _ in 0..count {
                            items.push(decode_value(reader, depth + 1)?);
                        }
                        Ok(Value::Array(items))
                    }
                }
                7 => {
                    let count = usize::from(reader.w_u16().map_err(|e| format!("map len: {e}"))?);
                    let _ = reader.bit().map_err(|e| format!("map flag0: {e}"))?;
                    if count != 0 {
                        let _ = reader.bit().map_err(|e| format!("map flag1: {e}"))?;
                    }
                    let mut pairs = Vec::with_capacity(count);
                    for _ in 0..count {
                        let k = decode_value(reader, depth + 1)?;
                        let v = decode_value(reader, depth + 1)?;
                        pairs.push((k, v));
                    }
                    Ok(Value::Map(pairs))
                }
                other => Err(format!("unsupported extended script value {other}")),
            }
        }
        other => Err(format!("unsupported script value tag {other}")),
    }
}

/// Generic S2 wire decoder for entity StateScript chunks (owner and observer views).
pub const OPEN_SELECT_VAR: u32 = 2438;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodedVarBinding {
    pub source_instance: u16,
    pub source_graph: u32,
    pub state: u16,
    pub slot: u32,
    pub priority: Option<(i32, bool)>,
}

#[derive(Clone, Debug, Default)]
pub struct StateScriptWireDecoder {
    pub graphs: BTreeMap<u16, u32>,
    pub values: BTreeMap<u32, Value>,
    pub history: Vec<(u32, u32, Value)>,
    pub bindings: BTreeMap<u32, Vec<DecodedVarBinding>>,
    pub binding_history: Vec<(u32, u32, Vec<DecodedVarBinding>)>,
    pub last_seq: u32,
    pub chunks_applied: usize,
    pub command_frame: Option<u32>,
}

impl StateScriptWireDecoder {
    pub fn var_bindings(&self, var_id: u32) -> &[DecodedVarBinding] {
        self.bindings.get(&var_id).map_or(&[], Vec::as_slice)
    }

    pub fn has_binding(&self, var_id: u32) -> bool {
        self.bindings.get(&var_id).is_some_and(|v| !v.is_empty())
    }

    pub fn apply_chunk(
        &mut self,
        chunk: &RawScriptChunk,
        mut state_width: impl FnMut(u32) -> Option<u8>,
    ) -> Result<(), String> {
        let last = chunk.first.saturating_add(chunk.span);
        if self.chunks_applied > 0 && last <= self.last_seq {
            return Ok(());
        }
        let mut reader = BitReader::new(&chunk.data);
        let baseline = chunk.first == 0;
        let bit0 = reader.bit().map_err(|e| format!("header bit0: {e}"))?;
        if bit0 {
            return Err("unexpected header bit0=true in entity script chunk".to_owned());
        }
        let owner = reader.bit().map_err(|e| format!("owner bit: {e}"))?;
        if owner {
            let _initial = reader.bit().map_err(|e| format!("owner initial: {e}"))?;
            let frame = reader.w_var().map_err(|e| format!("owner frame: {e}"))?;
            self.command_frame = Some(frame);
            if !baseline {
                let _width = reader.w_var().map_err(|e| format!("owner width: {e}"))?;
            }
        }
        if baseline {
            self.graphs.clear();
            self.bindings.clear();
        }
        let mut id = 0u16;
        loop {
            let step = reader.w_u16().map_err(|e| format!("inst step: {e}"))?;
            if step == 0 {
                break;
            }
            id = id
                .checked_add(step)
                .ok_or_else(|| "instance id overflow".to_owned())?;
            let descriptor = if baseline {
                true
            } else if reader.bit().map_err(|e| format!("inst remove: {e}"))? {
                self.graphs.remove(&id);
                false
            } else {
                reader.bit().map_err(|e| format!("inst desc: {e}"))?
            };
            if descriptor {
                let graph = reader.bits(16).map_err(|e| format!("graph idx: {e}"))? as u32;
                let other_entity = reader.bit().map_err(|e| format!("other entity: {e}"))?;
                if other_entity {
                    let _ = reader
                        .entity_id()
                        .map_err(|e| format!("source entity: {e}"))?;
                }
                let _flag = reader.bit().map_err(|e| format!("graph flag: {e}"))?;
                if reader.bit().map_err(|e| format!("has parent: {e}"))? {
                    let _ = reader.w_var().map_err(|e| format!("parent inst: {e}"))?;
                    let _ = reader.w_var().map_err(|e| format!("parent state: {e}"))?;
                }
                let has_refs = reader.bit().map_err(|e| format!("desc refs: {e}"))?;
                if has_refs {
                    return Err("descriptor references unsupported in decoder".to_owned());
                }
                self.graphs.insert(id, graph);
            }
        }
        let has_vars = reader.bit().map_err(|e| format!("has_vars: {e}"))?;
        if has_vars {
            loop {
                let var_id = reader.w_var().map_err(|e| format!("var id: {e}"))?;
                if var_id == 0 {
                    break;
                }
                let val = decode_value(&mut reader, 0)?;
                let mut var_bindings = Vec::new();
                if owner {
                    let count = if !reader.bit().map_err(|e| format!("b0: {e}"))? {
                        0
                    } else if !reader.bit().map_err(|e| format!("b1: {e}"))? {
                        1
                    } else if !reader.bit().map_err(|e| format!("b2: {e}"))? {
                        2
                    } else {
                        reader.w_u16().map_err(|e| format!("bcount: {e}"))? as usize
                    };
                    for _ in 0..count {
                        let native = reader.bit().map_err(|e| format!("native: {e}"))?;
                        if native {
                            return Err("native binding path unsupported".to_owned());
                        }
                        let has_src = reader.bit().map_err(|e| format!("src bit: {e}"))?;
                        if !has_src {
                            return Err("entity binding cannot use instance zero".to_owned());
                        }
                        let _ = reader.bit().map_err(|e| format!("src flag: {e}"))?;
                        let source = reader.w_u16().map_err(|e| format!("src inst: {e}"))?;
                        let graph_idx = self.graphs.get(&source).copied().unwrap_or(0);
                        let state_bits = state_width(graph_idx).unwrap_or(6);
                        let state = reader
                            .bits(usize::from(state_bits))
                            .map_err(|e| format!("bind state: {e}"))?
                            as u16;
                        let slot = if reader.bit().map_err(|e| format!("has slot: {e}"))? {
                            reader.w_var().map_err(|e| format!("slot: {e}"))?
                        } else {
                            0
                        };
                        let priority = if reader.bit().map_err(|e| format!("has prio: {e}"))? {
                            let _ = reader.bit().map_err(|e| format!("prio flag: {e}"))?;
                            let neg = reader.bit().map_err(|e| format!("prio sign: {e}"))?;
                            let mag = reader.w_var().map_err(|e| format!("prio mag: {e}"))? as i32;
                            let above = reader.bit().map_err(|e| format!("prio above: {e}"))?;
                            Some((if neg { -mag } else { mag }, above))
                        } else {
                            None
                        };
                        let _ = reader.bit().map_err(|e| format!("per frame: {e}"))?;
                        var_bindings.push(DecodedVarBinding {
                            source_instance: source,
                            source_graph: graph_idx,
                            state,
                            slot,
                            priority,
                        });
                    }
                    if var_bindings.is_empty() {
                        self.bindings.remove(&var_id);
                    } else {
                        self.bindings.insert(var_id, var_bindings.clone());
                    }
                    self.binding_history
                        .push((chunk.tick, var_id, var_bindings));
                } else {
                    let _resolved = reader.bit().map_err(|e| format!("obs resolved: {e}"))?;
                }
                self.values.insert(var_id, val.clone());
                self.history.push((chunk.tick, var_id, val));
            }
        }
        self.last_seq = last;
        self.chunks_applied += 1;
        Ok(())
    }

    pub fn apply_chunks_for_entity(
        &mut self,
        chunks: &[RawScriptChunk],
        entity: u32,
        mut state_width: impl FnMut(u32) -> Option<u8>,
    ) -> usize {
        let mut ok = 0usize;
        for c in chunks {
            if c.entity == entity && self.apply_chunk(c, &mut state_width).is_ok() {
                ok += 1;
            }
        }
        ok
    }

    pub fn has_graph(&self, graph_idx: u32) -> bool {
        self.graphs.values().any(|&g| g == graph_idx)
    }

    pub fn float_var(&self, var_id: u32) -> Option<f64> {
        match self.values.get(&var_id)? {
            Value::Float(f) => Some(*f),
            Value::Integer(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn bool_var(&self, var_id: u32) -> Option<bool> {
        match self.values.get(&var_id)? {
            Value::Bool(b) => Some(*b),
            Value::Integer(i) => Some(*i != 0),
            _ => None,
        }
    }

    pub fn int_var(&self, var_id: u32) -> Option<i64> {
        match self.values.get(&var_id)? {
            Value::Integer(i) => Some(*i),
            _ => None,
        }
    }

    pub fn ult_charge_candidates(&self) -> Vec<(u32, f64)> {
        self.values
            .iter()
            .filter_map(|(&id, v)| {
                let f = match v {
                    Value::Float(x) if x.is_finite() && (0.0..=100.0).contains(x) => Some(*x),
                    _ => None,
                }?;
                Some((id, f))
            })
            .collect()
    }

    pub fn summary(&self) -> String {
        let sample_graphs: Vec<String> = self
            .graphs
            .values()
            .take(6)
            .map(|g| format!("0x{g:04X}"))
            .collect();
        format!(
            "chunks={} graphs={} vars={} sample={:?}",
            self.chunks_applied,
            self.graphs.len(),
            self.values.len(),
            sample_graphs
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct O5NodeConstant {
    pub graph_index: u32,
    pub node_pos: u16,
    pub class_name: String,
    pub field_name: String,
    pub value: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct O5StaticTable {
    pub schema_version: u32,
    pub oracle_source: String,
    pub total_graphs: usize,
    pub total_states: usize,
    pub total_nodes: usize,
    pub cooldown_nodes: usize,
    pub modify_health_nodes: usize,
    pub cc_status_nodes: usize,
    pub surface_target_nodes: usize,
    pub weapon_nodes: usize,
    pub barrier_nodes: usize,
    pub sample_cooldown_durations: Vec<O5NodeConstant>,
}

pub fn default_o5_static_table_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("conformance")
        .join("v2")
        .join("o5_static_table.json")
}

pub fn extract_o5_static_table(runtime_dir: &Path) -> Result<O5StaticTable, String> {
    let graphs_path = runtime_dir.join("data").join("game_graphs_174.json.gz");
    let store = GraphStore::load(&graphs_path)
        .map_err(|e| format!("load {}: {e}", graphs_path.display()))?;

    let mut total_graphs = 0usize;
    let mut total_states = 0usize;
    let mut total_nodes = 0usize;
    let mut cooldown_nodes = 0usize;
    let mut modify_health_nodes = 0usize;
    let mut cc_status_nodes = 0usize;
    let mut surface_target_nodes = 0usize;
    let mut weapon_nodes = 0usize;
    let mut barrier_nodes = 0usize;
    let mut sample_cooldown_durations = Vec::new();

    for idx in 0..0x6000u32 {
        let Some(g) = store.graph(idx) else {
            continue;
        };
        total_graphs += 1;
        total_states += g.states.len();
        total_nodes += g.nodes.len();
        for n in &g.nodes {
            let cls = n.class.as_str();
            if cls.contains("Cooldown")
                || cls.contains("Timer")
                || cls == "STUStatescriptStateWait"
                || cls == "STUStatescriptStateAbility"
                || n.fields.get("m_duration").is_some()
            {
                cooldown_nodes += 1;
                if sample_cooldown_durations.len() < 24 {
                    if let Some(fields_obj) = n.fields.as_object() {
                        for (fname, fval) in fields_obj {
                            if let Some(v) = fval
                                .get("m_value")
                                .and_then(serde_json::Value::as_f64)
                                .filter(|v| v.is_finite() && *v > 0.0 && *v <= 120.0)
                            {
                                sample_cooldown_durations.push(O5NodeConstant {
                                    graph_index: idx,
                                    node_pos: n.pos,
                                    class_name: cls.to_owned(),
                                    field_name: fname.clone(),
                                    value: v,
                                });
                                break;
                            }
                        }
                    }
                }
            }
            if cls == "STUStatescriptStateModifyHealth" {
                modify_health_nodes += 1;
            }
            if matches!(
                cls,
                "STU_C5D842D8"
                    | "STUStatescriptStateStun"
                    | "STUStatescriptStateSleep"
                    | "STU_4C02B3D7"
            ) {
                cc_status_nodes += 1;
            }
            if cls == "STU_6154B909" {
                surface_target_nodes += 1;
            }
            if cls.contains("Weapon") {
                weapon_nodes += 1;
            }
            if cls.contains("Barrier") || cls.contains("Shield") {
                barrier_nodes += 1;
            }
        }
    }

    Ok(O5StaticTable {
        schema_version: 1,
        oracle_source: "O5(game_graphs_174.json.gz)".to_owned(),
        total_graphs,
        total_states,
        total_nodes,
        cooldown_nodes,
        modify_health_nodes,
        cc_status_nodes,
        surface_target_nodes,
        weapon_nodes,
        barrier_nodes,
        sample_cooldown_durations,
    })
}

pub fn save_o5_static_table(table: &O5StaticTable, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(table).map_err(|e| format!("serialize: {e}"))?;
    fs::write(path, json).map_err(|e| format!("write {}: {e}", path.display()))
}

pub fn load_o5_static_table(path: &Path) -> Result<O5StaticTable, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))
}
