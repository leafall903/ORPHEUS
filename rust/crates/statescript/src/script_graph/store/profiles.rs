//! Deserialization helpers for Stage 4F body/entity profiles (`critical_profiles`,
//! `boolean_settings`, `numeric_settings`, `default_scale`, `mover_capsule`, `model_flags`).

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};

#[derive(Clone, Debug, Deserialize)]
pub struct CriticalTagMultiplier {
    #[serde(default)]
    pub tags: Vec<String>,
    pub multiplier: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CriticalProfile {
    pub multiplier: f64,
    #[serde(default)]
    pub tag_multipliers: Vec<CriticalTagMultiplier>,
}

pub(super) fn deserialize_u32_bool_map<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<u32, bool>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = BTreeMap::<String, bool>::deserialize(deserializer)?;
    let mut out = BTreeMap::new();
    for (k, v) in raw {
        if let Ok(id) = k.parse::<u32>() {
            out.insert(id, v);
        }
    }
    Ok(out)
}

pub(super) fn deserialize_u32_f64_map<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<u32, f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = BTreeMap::<String, f64>::deserialize(deserializer)?;
    let mut out = BTreeMap::new();
    for (k, v) in raw {
        if let Ok(id) = k.parse::<u32>() {
            out.insert(id, v);
        }
    }
    Ok(out)
}
