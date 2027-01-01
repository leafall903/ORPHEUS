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
    #[serde(default)]
    pub multiplier: Option<f64>,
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

impl super::GraphStore {
    /// Authored float value for a `STU_AA802F91` (`0x0F48...`) tuning asset referenced by
    /// `STU_082FA44E` / `STU_D9BDAA46`.
    pub fn tuning_float(&self, guid: u64) -> Option<f64> {
        self.0.tuning_floats.get(&guid).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::super::GraphStore;

    #[test]
    fn tuning_float_parses_from_bundle_json() {
        let store = GraphStore::from_json(
            serde_json::json!({
                "version": 1,
                "graphs": [],
                "bodies": {},
                "missing": [],
                "tuning_floats": { "0x0F4800000000015D": 350.0 }
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(store.tuning_float(0x0F48_0000_0000_015D), Some(350.0));
        assert_eq!(store.tuning_float(0x0F48_0000_0000_9999), None);
    }
}
