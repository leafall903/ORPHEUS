//! Per-entity `.03B` critical profiles, `STUGenericSettings_HeroSettings`,
//! and `.003` scale / skin-override / capsule / `STUModelComponent` flags.

use std::collections::{BTreeMap, BTreeSet};

use orpheus_stu::{Object, Value};
use serde_json::{Map, Value as Json, json};

use crate::{Install, Result, guid_hex, guid_type};

const CRIT_PROFILE: u16 = 0x03B;
const GENERIC_SETTINGS: u16 = 0x054;
const SKIN_THEME: u16 = 0x0A6;
const STU_HEALTH_COMPONENT: u32 = 0xA658_CA1C;
const STU_MODEL_COMPONENT: u32 = 0x1918_35F9;
const STU_MOVER_CAPSULE: u32 = 0x50BA_775C;
const STU_HERO_SETTINGS: u32 = 0x6021_C7EC;
const STU_HERO_SETTING_BOOL: u32 = 0xEADA_21EC;
const STU_HERO_SETTING_FLOAT: u32 = 0x76B1_DB1F;
const STU_SKIN_BASE: u32 = 0x2B95_B15A;
const STU_TUNING_SCALAR: u32 = 0xA0E5_F3ED;
const FIELD_TUNING_SCALAR: u32 = 0x3E53_60A1;
const STU_TUNING_FLOAT: u32 = 0xAA80_2F91;
const FIELD_VALUE: u32 = 0x07DD_813E;

pub(super) type HeroSettingsMap = BTreeMap<String, (BTreeMap<String, bool>, BTreeMap<String, f64>)>;

pub(super) fn derive_hero_settings(install: &Install) -> HeroSettingsMap {
    let mut out = BTreeMap::new();
    for (_guid, asset) in install.stu_all(&install.guids(GENERIC_SETTINGS)) {
        let Ok(asset) = asset else {
            continue;
        };
        let Some(root) = asset.instance(STU_HERO_SETTINGS) else {
            continue;
        };
        let Some(entries) = root.get("m_heroSpecificSettings").and_then(as_array) else {
            continue;
        };
        for entry in entries {
            let Some(obj) = asset.resolve(entry) else {
                continue;
            };
            let hero = obj.guid("m_hero");
            if hero == 0 {
                continue;
            }
            let Some(settings) = obj.get("m_settings").and_then(as_array) else {
                continue;
            };
            let mut bools = BTreeMap::new();
            let mut nums = BTreeMap::new();
            for setting in settings {
                let Some(sobj) = asset.resolve(setting) else {
                    continue;
                };
                let id = sobj.guid("m_identifier");
                if id == 0 {
                    continue;
                }
                let key = (id & 0xFFFF_FFFF).to_string();
                if sobj.class == STU_HERO_SETTING_BOOL {
                    if let Some(v) = sobj.stored(0x45A7_A69C).and_then(as_bool) {
                        bools.insert(key, v);
                    }
                } else if sobj.class == STU_HERO_SETTING_FLOAT {
                    if let Some(v) = sobj.stored(0x45A7_A69C).and_then(as_f64) {
                        nums.insert(key, v);
                    }
                }
            }
            if !bools.is_empty() || !nums.is_empty() {
                out.insert(guid_hex(hero), (bools, nums));
            }
        }
    }
    out
}

pub(super) fn derive_skin_overridden_targets(install: &Install) -> BTreeSet<u64> {
    let mut targets = BTreeSet::new();
    for (_guid, asset) in install.stu_all(&install.guids(SKIN_THEME)) {
        let Ok(asset) = asset else {
            continue;
        };
        for inst in asset.instances.iter().flatten() {
            if inst.class != STU_SKIN_BASE && inst.stored(0x258A_7D5C).is_none() {
                continue;
            }
            let Some(rows) = inst.stored(0x258A_7D5C).and_then(as_array) else {
                continue;
            };
            for row in rows {
                if let Some(obj) = asset.resolve(row) {
                    for f in ["m_4E218C90", "m_target", "m_asset", "m_source"] {
                        let g = obj.guid(f);
                        if g != 0 {
                            targets.insert(g);
                        }
                    }
                }
            }
        }
    }
    targets
}

pub(super) fn derive_critical_profiles(
    install: &Install,
    extra_guids: &BTreeSet<u64>,
) -> Result<Map<String, Json>> {
    let mut guids: BTreeSet<u64> = install.stored_guids(CRIT_PROFILE).into_iter().collect();
    guids.extend(
        extra_guids
            .iter()
            .copied()
            .filter(|&g| guid_type(g) == CRIT_PROFILE),
    );
    let guid_list: Vec<u64> = guids.into_iter().collect();
    let mut out = Map::new();
    for (guid, asset) in install.stu_all(&guid_list) {
        let Ok(asset) = asset else {
            continue;
        };
        let Some(root) = asset.root().filter(|r| r.class == 0x9972_0FE9) else {
            continue;
        };
        let multiplier = root.stored(0x13B2_D647).and_then(as_f64);
        let mut tag_multipliers = Vec::new();
        if let Some(rows) = root.stored(0xCF00_F267).and_then(as_array) {
            for row in rows {
                let Some(obj) = asset.resolve(row) else {
                    continue;
                };
                let mult = obj.stored(0x061B_4BCE).and_then(as_f64);
                let mut tags = Vec::new();
                if let Some(list) = obj.stored(0xF60A_A143).and_then(as_array) {
                    for item in list {
                        if let Value::Guid(g) | Value::UInt(g) = *item {
                            if g != 0 {
                                tags.push(guid_hex(g));
                            }
                        }
                    }
                }
                if let Some(m) = mult {
                    tag_multipliers.push(json!({ "tags": tags, "multiplier": m }));
                }
            }
        }
        out.insert(
            guid_hex(guid),
            json!({
                "multiplier": multiplier,
                "tag_multipliers": tag_multipliers,
            }),
        );
    }
    Ok(out)
}

pub(super) fn attach_entity_profiles(
    install: &Install,
    bundle: &mut Json,
) -> Result<Map<String, Json>> {
    let hero_settings = derive_hero_settings(install);
    let skin_targets = derive_skin_overridden_targets(install);
    let mut entity_guids = BTreeSet::new();
    for section in ["bodies", "entities"] {
        if let Some(obj) = bundle[section].as_object() {
            for k in obj.keys() {
                if let Some(g) = k
                    .strip_prefix("0x")
                    .and_then(|s| u64::from_str_radix(s, 16).ok())
                {
                    entity_guids.insert(g);
                }
            }
        }
    }
    let guid_list: Vec<u64> = entity_guids.into_iter().collect();
    let mut crit_refs = BTreeSet::new();
    let mut per_entity: BTreeMap<String, Map<String, Json>> = BTreeMap::new();
    for (guid, asset) in install.stu_all(&guid_list) {
        let Ok(asset) = asset else {
            continue;
        };
        let mut info = Map::new();
        if let Some(health) = asset.instance(STU_HEALTH_COMPONENT) {
            if let Some(rows) = health.stored(0x73AE_A60D).and_then(as_array) {
                for row in rows {
                    if let Some(obj) = asset.resolve(row) {
                        let crit = obj.guid("m_D3F2EBDE");
                        if crit != 0 {
                            crit_refs.insert(crit);
                            info.insert("critical_profile".into(), Json::String(guid_hex(crit)));
                            break;
                        }
                    }
                }
            }
        }
        if let Some(model_comp) = asset.instance(STU_MODEL_COMPONENT) {
            if let Some(scale) = model_comp.stored(0x9454_6E3D).and_then(as_f64) {
                if scale.is_finite() && (scale - 1.0).abs() > 1e-5 {
                    info.insert("default_scale".into(), json!(scale));
                }
            }
            let model = model_comp.guid("m_model");
            let look = model_comp.guid("m_look");
            let has_skin = skin_targets.contains(&guid)
                || (model != 0 && skin_targets.contains(&model))
                || (look != 0 && skin_targets.contains(&look));
            if has_skin {
                info.insert("skin_override_supported".into(), Json::Bool(true));
            }
            let flags = model_component_flags(model_comp);
            if flags != 0 {
                info.insert("model_flags".into(), json!(flags));
            }
        }
        if let Some(capsule) = asset.instance(STU_MOVER_CAPSULE) {
            let radius = capsule.stored(0xED61_D926).and_then(as_f64);
            let height = capsule.stored(0xA164_26C6).and_then(as_f64);
            if let (Some(r), Some(h)) = (radius, height) {
                if r.is_finite() && h.is_finite() && r > 0.0 {
                    info.insert("mover_capsule".into(), json!([r, h]));
                }
            }
        }
        if !info.is_empty() {
            per_entity.insert(guid_hex(guid), info);
        }
    }

    for section in ["bodies", "entities"] {
        if let Some(map) = bundle[section].as_object_mut() {
            for (k, entry) in map.iter_mut() {
                let Some(obj) = entry.as_object_mut() else {
                    continue;
                };
                if let Some(info) = per_entity.get(k) {
                    for (ik, iv) in info {
                        obj.insert(ik.clone(), iv.clone());
                    }
                }
                if section == "bodies" {
                    if let Some(hero) = obj.get("hero").and_then(Json::as_str) {
                        if let Some((bools, nums)) = hero_settings.get(hero) {
                            if !bools.is_empty() {
                                obj.insert("boolean_settings".into(), json!(bools));
                            }
                            if !nums.is_empty() {
                                obj.insert("numeric_settings".into(), json!(nums));
                            }
                        }
                    }
                }
            }
        }
    }
    derive_critical_profiles(install, &crit_refs)
}

fn model_component_flags(comp: &Object) -> u8 {
    const FLAG_FIELDS: [u32; 8] = [
        0x6577_7ADA,
        0xFFAD_7FF2,
        0x60BF_A90D,
        0x6DC5_AE9B,
        0x2056_559D,
        0xADC5_4E57,
        0xB287_A07F,
        0x4A82_B056,
    ];
    let mut mask = 0u8;
    for (idx, field) in FLAG_FIELDS.into_iter().enumerate() {
        if comp.stored(field).and_then(as_bool).unwrap_or(false) {
            mask |= 1u8 << idx;
        }
    }
    mask
}

fn as_array(v: &Value) -> Option<&[Value]> {
    match v {
        Value::Array(items) => Some(items),
        _ => None,
    }
}

fn as_bool(v: &Value) -> Option<bool> {
    match v {
        Value::UInt(u) => Some(*u != 0),
        Value::Int(i) => Some(*i != 0),
        _ => None,
    }
}

fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) => Some(*f),
        Value::Int(i) => Some(*i as f64),
        Value::UInt(u) => Some(*u as f64),
        _ => None,
    }
}

fn collect_tuning_float_guids(value: &Json, out: &mut BTreeSet<u64>) {
    match value {
        Json::Object(map) => {
            if map.get("$").and_then(Json::as_str) == Some("STU_D9BDAA46") {
                if let Some(hex) = map.get("m_DBF61E9A").and_then(Json::as_str) {
                    if let Some(raw) = hex.strip_prefix("0x").or_else(|| hex.strip_prefix("0X")) {
                        if let Ok(guid) = u64::from_str_radix(raw, 16) {
                            if guid != 0 {
                                out.insert(guid);
                            }
                        }
                    }
                }
            }
            for child in map.values() {
                collect_tuning_float_guids(child, out);
            }
        }
        Json::Array(items) => {
            for item in items {
                collect_tuning_float_guids(item, out);
            }
        }
        _ => {}
    }
}

pub(super) fn derive_tuning_floats(install: &Install, bundle: &Json) -> BTreeMap<String, f64> {
    let mut guids = BTreeSet::new();
    if let Some(graphs) = bundle.get("graphs") {
        collect_tuning_float_guids(graphs, &mut guids);
    }
    let mut out = BTreeMap::new();
    for guid in guids {
        let Ok(asset) = install.stu(guid) else {
            continue;
        };
        let val = asset
            .instance(STU_TUNING_SCALAR)
            .and_then(|o| o.stored(FIELD_TUNING_SCALAR))
            .or_else(|| {
                asset
                    .instance(STU_TUNING_FLOAT)
                    .and_then(|o| o.stored(FIELD_VALUE))
            })
            .and_then(as_f64);
        if let Some(val) = val.filter(|v| v.is_finite()) {
            out.insert(guid_hex(guid), val);
        }
    }
    out
}
