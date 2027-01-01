//! Six zero-guess spatial fuzzing alarms and root-cause clustering (§9.3).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::miner::HazardCategory;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum AlarmKind {
    #[serde(rename = "ALARM-TUNNEL")]
    Tunnel,
    #[serde(rename = "ALARM-VOID")]
    Void,
    #[serde(rename = "ALARM-BREAKABLE")]
    Breakable,
    #[serde(rename = "ALARM-STUCK")]
    Stuck,
    #[serde(rename = "ALARM-VM-CRASH")]
    VmCrash,
    #[serde(rename = "ALARM-PRED-DIVERGE")]
    PredDiverge,
}

impl AlarmKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::Tunnel => "ALARM-TUNNEL",
            Self::Void => "ALARM-VOID",
            Self::Breakable => "ALARM-BREAKABLE",
            Self::Stuck => "ALARM-STUCK",
            Self::VmCrash => "ALARM-VM-CRASH",
            Self::PredDiverge => "ALARM-PRED-DIVERGE",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReproSeed {
    pub map_guid: String,
    pub mode_guid: String,
    pub hero_guid: String,
    pub hero_name: String,
    pub category: HazardCategory,
    pub start_position: [f64; 3],
    pub yaw: i32,
    pub pitch: i32,
    /// Compact input timeline `(tick_offset, buttons, forward)`.
    pub input_timeline: Vec<(u32, u32, i8)>,
    pub alarm: AlarmKind,
    pub root_cause: String,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct AlarmHit {
    pub seed: ReproSeed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AlarmCluster {
    pub alarm: AlarmKind,
    pub root_cause: String,
    pub total_hits: usize,
    pub unique_heroes: Vec<String>,
    pub unique_maps: Vec<String>,
    pub categories: Vec<HazardCategory>,
    pub minimal_seed: ReproSeed,
}

/// Reserved T4 client-vs-server divergence oracle interface (§9.2 / §9.3).
/// Returns the peak divergence in centimeters when it exceeds `threshold_cm`.
#[allow(dead_code)]
pub fn evaluate_pred_diverge(
    client_pred: &[[f64; 3]],
    server_auth: &[[f64; 3]],
    threshold_cm: f64,
) -> Option<f64> {
    let n = client_pred.len().min(server_auth.len());
    if n == 0 || !threshold_cm.is_finite() || threshold_cm < 0.0 {
        return None;
    }
    let mut peak_cm = 0.0_f64;
    for i in 0..n {
        let a = client_pred[i];
        let b = server_auth[i];
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        let dz = a[2] - b[2];
        let dist_cm = dx.hypot(dy).hypot(dz) * 100.0;
        if dist_cm.is_finite() && dist_cm > peak_cm {
            peak_cm = dist_cm;
        }
    }
    (peak_cm > threshold_cm).then_some(peak_cm)
}

/// Cluster raw alarm hits by `(alarm, root_cause)` sorted by affected hero count, then hit count.
pub fn cluster_hits(hits: Vec<AlarmHit>) -> Vec<AlarmCluster> {
    struct Acc {
        total_hits: usize,
        heroes: BTreeSet<String>,
        maps: BTreeSet<String>,
        categories: BTreeSet<HazardCategory>,
        minimal_seed: ReproSeed,
    }
    let mut groups: BTreeMap<(AlarmKind, String), Acc> = BTreeMap::new();
    for hit in hits {
        let key = (hit.seed.alarm, hit.seed.root_cause.clone());
        let entry = groups.entry(key).or_insert_with(|| Acc {
            total_hits: 0,
            heroes: BTreeSet::new(),
            maps: BTreeSet::new(),
            categories: BTreeSet::new(),
            minimal_seed: hit.seed.clone(),
        });
        entry.total_hits += 1;
        entry.heroes.insert(hit.seed.hero_name.clone());
        entry.maps.insert(hit.seed.map_guid.clone());
        entry.categories.insert(hit.seed.category);
        if hit.seed.input_timeline.len() < entry.minimal_seed.input_timeline.len() {
            entry.minimal_seed = hit.seed;
        }
    }
    let mut clusters: Vec<AlarmCluster> = groups
        .into_iter()
        .map(|((alarm, root_cause), acc)| AlarmCluster {
            alarm,
            root_cause,
            total_hits: acc.total_hits,
            unique_heroes: acc.heroes.into_iter().collect(),
            unique_maps: acc.maps.into_iter().collect(),
            categories: acc.categories.into_iter().collect(),
            minimal_seed: acc.minimal_seed,
        })
        .collect();
    clusters.sort_by(|a, b| {
        b.unique_heroes
            .len()
            .cmp(&a.unique_heroes.len())
            .then_with(|| b.total_hits.cmp(&a.total_hits))
            .then_with(|| a.alarm.cmp(&b.alarm))
            .then_with(|| a.root_cause.cmp(&b.root_cause))
    });
    clusters
}

/// Extract a stable root-cause bucket key from a diagnostic string.
pub fn normalize_root_cause(raw: &str) -> String {
    if let Some(idx) = raw.find("STU") {
        let token: String = raw[idx..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if token.len() >= 6 {
            return token;
        }
    }
    let trimmed = raw.trim();
    let short: String = trimmed
        .split([':', '('])
        .next()
        .unwrap_or(trimmed)
        .chars()
        .take(64)
        .collect();
    if short.is_empty() {
        "unknown".to_owned()
    } else {
        short
    }
}
