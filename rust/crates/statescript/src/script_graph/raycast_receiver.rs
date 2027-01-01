//! Native model-space receiver geometry and query policy from build104319.

use serde::{Deserialize, Deserializer};

/// Receiver geometry is independent of health pools and script instances.
/// The exporter has already applied the model's reference-bone transforms.
#[derive(Clone, Debug, Deserialize)]
pub struct RaycastReceiver {
    pub model: String,
    pub resource: String,
    #[serde(default)]
    pub model_sha256: String,
    #[serde(deserialize_with = "finite_triangles")]
    pub triangles: Vec<[[f64; 3]; 3]>,
    pub default_flags: u32,
    #[serde(default)]
    pub overrides: Vec<RaycastReceiverOverride>,
}

#[derive(Clone, Debug)]
pub struct RaycastReceiverOverride {
    pub queries: Vec<String>,
    pub flags_8eb25f67: Option<u32>,
    pub flags_c258455a: Option<u32>,
}

impl<'de> Deserialize<'de> for RaycastReceiverOverride {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = serde_json::Map::<String, serde_json::Value>::deserialize(deserializer)?;
        let queries = map
            .get("queries")
            .ok_or_else(|| serde::de::Error::missing_field("queries"))
            .and_then(|v| Vec::<String>::deserialize(v).map_err(serde::de::Error::custom))?;
        let flags_8eb25f67 = map
            .get(crate::schema::fields::GRAPH_FIELD_8EB25F67)
            .filter(|v| !v.is_null())
            .map(|v| u32::deserialize(v).map_err(serde::de::Error::custom))
            .transpose()?;
        let flags_c258455a = map
            .get(crate::schema::fields::GRAPH_FIELD_C258455A)
            .filter(|v| !v.is_null())
            .map(|v| u32::deserialize(v).map_err(serde::de::Error::custom))
            .transpose()?;
        Ok(Self {
            queries,
            flags_8eb25f67,
            flags_c258455a,
        })
    }
}

impl RaycastReceiver {
    /// A volume with no default receiver response does not block ordinary
    /// shots. Explicit query overrides remain available to their own callers.
    pub fn has_default_response(&self) -> bool {
        self.default_flags != 0
    }
}

fn finite_triangles<'de, D: Deserializer<'de>>(decoder: D) -> Result<Vec<[[f64; 3]; 3]>, D::Error> {
    let triangles = Vec::<[[f64; 3]; 3]>::deserialize(decoder)?;
    if triangles
        .iter()
        .flatten()
        .flatten()
        .any(|axis| !axis.is_finite())
    {
        return Err(serde::de::Error::custom("nonfinite ray receiver geometry"));
    }
    Ok(triangles)
}
