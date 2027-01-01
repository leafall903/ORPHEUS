use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::anchors::AnchorCatalog;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeroRosterEntry {
    pub id: String,
    pub name: String,
    pub hero_guid: String,
    pub slots: Vec<String>,
}

pub fn load_hero_roster_from_v2(files: &[V2CaseFile]) -> Result<Vec<HeroRosterEntry>, String> {
    let h32 = files
        .iter()
        .find(|f| f.wave == "HEROES_32")
        .ok_or_else(|| "missing HEROES_32 wave in fixtures/conformance/v2/cases/".to_owned())?;
    let mut by_guid: BTreeMap<String, HeroRosterEntry> = BTreeMap::new();
    for case in &h32.cases {
        let Some(hero_guid) = case.hero.as_deref() else {
            continue;
        };
        let key = hero_guid.to_ascii_uppercase();
        let entry = by_guid.entry(key).or_insert_with(|| {
            let slug = case
                .id
                .strip_prefix("H32-")
                .and_then(|s| s.split('-').next())
                .unwrap_or("unknown")
                .to_ascii_lowercase();
            HeroRosterEntry {
                id: slug,
                name: case.hero_name.clone().unwrap_or_default(),
                hero_guid: hero_guid.to_owned(),
                slots: Vec::new(),
            }
        });
        if let Some(slot) = &case.slot {
            if !entry.slots.iter().any(|s| s == slot) {
                entry.slots.push(slot.clone());
            }
        }
    }
    Ok(by_guid.into_values().collect())
}

pub fn slot_to_wire_button(slot: &str) -> Option<u32> {
    match slot {
        "primary" => Some(0x0001),
        "secondary" => Some(0x0002),
        "ability1" | "shift" => Some(0x0008),
        "ability2" | "e" => Some(0x0010),
        "ultimate" | "q" => Some(0x0020),
        "jump" => Some(0x0004),
        "crouch" => Some(0x0040),
        "reload" => Some(0x0080),
        "melee" => Some(0x0800),
        "interact" => Some(0x0400),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoveringCase {
    pub hero_name: &'static str,
    pub hero_guid: u64,
    pub ability_order_idx: usize,
    pub yaw_perturb_deg: i16,
    pub timing_ticks: u32,
}

pub fn fnv1a_64(master_seed: u64, round: u32, case_id: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ master_seed;
    for b in round.to_le_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for b in case_id.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub fn generate_pairwise_covering_array() -> Vec<CoveringCase> {
    let heroes = [
        ("Cassidy", crate::roster::hero_guid("cassidy")),
        ("Tracer", crate::roster::hero_guid("tracer")),
        ("Doomfist", crate::roster::hero_guid("doomfist")),
        ("Ana", crate::roster::hero_guid("ana")),
        ("WreckingBall", crate::roster::hero_guid("wrecking_ball")),
        ("Genji", crate::roster::hero_guid("genji")),
    ];
    let orders = [0usize, 1, 2];
    let yaws = [-15i16, 0, 15];
    let timings = [4u32, 8, 12];

    let mut all_candidates = Vec::new();
    for (hi, &(hname, hguid)) in heroes.iter().enumerate() {
        for &ord in &orders {
            for &yaw in &yaws {
                for &tim in &timings {
                    all_candidates.push((hi, ord, yaw, tim, hname, hguid));
                }
            }
        }
    }

    let mut uncovered: BTreeSet<(usize, usize, usize, usize)> = BTreeSet::new();
    for hi in 0..heroes.len() {
        for oi in 0..orders.len() {
            uncovered.insert((0, hi, 1, oi));
        }
        for yi in 0..yaws.len() {
            uncovered.insert((0, hi, 2, yi));
        }
        for ti in 0..timings.len() {
            uncovered.insert((0, hi, 3, ti));
        }
    }
    for oi in 0..orders.len() {
        for yi in 0..yaws.len() {
            uncovered.insert((1, oi, 2, yi));
        }
        for ti in 0..timings.len() {
            uncovered.insert((1, oi, 3, ti));
        }
    }
    for yi in 0..yaws.len() {
        for ti in 0..timings.len() {
            uncovered.insert((2, yi, 3, ti));
        }
    }

    let mut selected = Vec::new();
    while !uncovered.is_empty() {
        let mut best_idx = 0usize;
        let mut best_gain = 0usize;
        for (idx, &(hi, ord, yaw, tim, _, _)) in all_candidates.iter().enumerate() {
            let yi = yaws.iter().position(|&y| y == yaw).unwrap_or(0);
            let ti = timings.iter().position(|&t| t == tim).unwrap_or(0);
            let pairs = [
                (0, hi, 1, ord),
                (0, hi, 2, yi),
                (0, hi, 3, ti),
                (1, ord, 2, yi),
                (1, ord, 3, ti),
                (2, yi, 3, ti),
            ];
            let gain = pairs.iter().filter(|p| uncovered.contains(p)).count();
            if gain > best_gain {
                best_gain = gain;
                best_idx = idx;
            }
        }
        let (hi, ord, yaw, tim, hname, hguid) = all_candidates[best_idx];
        let yi = yaws.iter().position(|&y| y == yaw).unwrap_or(0);
        let ti = timings.iter().position(|&t| t == tim).unwrap_or(0);
        for p in [
            (0, hi, 1, ord),
            (0, hi, 2, yi),
            (0, hi, 3, ti),
            (1, ord, 2, yi),
            (1, ord, 3, ti),
            (2, yi, 3, ti),
        ] {
            uncovered.remove(&p);
        }
        selected.push(CoveringCase {
            hero_name: hname,
            hero_guid: hguid,
            ability_order_idx: ord,
            yaw_perturb_deg: yaw,
            timing_ticks: tim,
        });
    }
    selected
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CasePolarity {
    Positive,
    CounterProof,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct V2Assertion {
    pub id: String,
    pub oracle: String,
    pub basis: String,
    pub check: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct V2KnownBug {
    pub seed: String,
    pub expect_on_current_branch: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct V2Case {
    pub id: String,
    pub family: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    pub polarity: CasePolarity,
    pub layer: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    pub setup: Vec<String>,
    #[serde(default)]
    pub terrain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legal_ascent: Option<bool>,
    pub tape: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub random: Option<serde_json::Value>,
    pub observes: Vec<String>,
    pub assertions: Vec<V2Assertion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_bug: Option<V2KnownBug>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct V2CaseFile {
    pub schema_version: u32,
    pub wave: String,
    pub description: String,
    pub cases: Vec<V2Case>,
}

#[derive(Clone, Debug, Default)]
pub struct CoverageSummary {
    pub total_cases: usize,
    pub by_family: BTreeMap<String, usize>,
    pub by_terrain: BTreeMap<String, usize>,
    pub by_oracle: BTreeMap<String, usize>,
    pub by_hero_slots: BTreeMap<String, BTreeMap<String, (usize, usize)>>,
    pub known_bugs: BTreeSet<String>,
    pub not_observable_gaps: BTreeMap<String, usize>,
}

pub fn v2_cases_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("conformance")
        .join("v2")
        .join("cases")
}

pub fn load_all_v2_cases() -> Result<Vec<V2CaseFile>, String> {
    let dir = v2_cases_dir();
    let entries = fs::read_dir(&dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    if paths.is_empty() {
        return Err(format!("no V2 case JSON files found in {}", dir.display()));
    }
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let raw = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let parsed: V2CaseFile =
            serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))?;
        files.push(parsed);
    }
    Ok(files)
}

fn is_valid_capability(cap: &str) -> (bool, bool) {
    match cap {
        "cap.move_pose"
        | "cap.hit_25001"
        | "cap.heal_25002"
        | "cap.heal_event_25003"
        | "cap.damage_25000"
        | "cap.death_25004"
        | "cap.elim_25005"
        | "cap.voice_27500"
        | "cap.pool_c51"
        | "cap.possess_c44"
        | "cap.teambit_c26"
        | "cap.entity_lifecycle"
        | "cap.script_chunk_count" => (true, true),
        "cap.script_vars" | "cap.controller_vars" | "cap.projectile" | "cap.retail_pred" => {
            (true, false)
        }
        _ => (false, false),
    }
}

pub fn validate_v2_cases(
    files: &[V2CaseFile],
    heroes: &[HeroRosterEntry],
) -> Result<CoverageSummary, String> {
    let mut all_cases: Vec<&V2Case> = Vec::new();
    let mut by_id: BTreeMap<&str, &V2Case> = BTreeMap::new();
    for file in files {
        for case in &file.cases {
            if by_id.insert(case.id.as_str(), case).is_some() {
                return Err(format!("duplicate V2 case id '{}'", case.id));
            }
            all_cases.push(case);
        }
    }

    let mut summary = CoverageSummary {
        total_cases: all_cases.len(),
        ..CoverageSummary::default()
    };

    // 1. Validate fields, capabilities, oracle declarations, and collect stats
    for case in &all_cases {
        if case.assertions.is_empty() {
            return Err(format!("case '{}' has no assertions", case.id));
        }
        if case.setup.is_empty() {
            return Err(format!("case '{}' has empty setup modes", case.id));
        }
        for dep in &case.depends_on {
            if !by_id.contains_key(dep.as_str()) {
                return Err(format!(
                    "case '{}' depends_on unknown id '{}'",
                    case.id, dep
                ));
            }
        }
        for cap in &case.observes {
            let (valid, verified) = is_valid_capability(cap);
            if !valid {
                return Err(format!(
                    "case '{}' uses unknown capability '{cap}'",
                    case.id
                ));
            }
            if !verified {
                *summary.not_observable_gaps.entry(cap.clone()).or_insert(0) += 1;
            }
        }
        for a in &case.assertions {
            if !matches!(a.oracle.as_str(), "O1" | "O2" | "O3" | "O4" | "O5" | "O6") {
                return Err(format!(
                    "case '{}' assertion '{}' has invalid oracle '{}'",
                    case.id, a.id, a.oracle
                ));
            }
            if a.basis.trim().is_empty() {
                return Err(format!(
                    "case '{}' assertion '{}' has empty basis",
                    case.id, a.id
                ));
            }
            *summary.by_oracle.entry(a.oracle.clone()).or_insert(0) += 1;
        }
        *summary.by_family.entry(case.family.clone()).or_insert(0) += 1;
        if let Some(t) = &case.terrain {
            *summary.by_terrain.entry(t.clone()).or_insert(0) += 1;
        }
        if let Some(kb) = &case.known_bug {
            summary.known_bugs.insert(kb.seed.clone());
        }
        if let (Some(hero), Some(slot)) = (&case.hero, &case.slot) {
            let entry = summary
                .by_hero_slots
                .entry(hero.to_ascii_uppercase())
                .or_default()
                .entry(slot.clone())
                .or_insert((0, 0));
            match case.polarity {
                CasePolarity::Positive => entry.0 += 1,
                CasePolarity::CounterProof => entry.1 += 1,
            }
        }
    }

    // 2. Verify dependency graph is a DAG (3-color DFS)
    let mut state: BTreeMap<&str, u8> = BTreeMap::new();
    fn visit<'a>(
        id: &'a str,
        by_id: &BTreeMap<&'a str, &'a V2Case>,
        state: &mut BTreeMap<&'a str, u8>,
    ) -> Result<(), String> {
        match state.get(id).copied().unwrap_or(0) {
            1 => return Err(format!("dependency cycle detected at '{id}'")),
            2 => return Ok(()),
            _ => {}
        }
        state.insert(id, 1);
        if let Some(case) = by_id.get(id) {
            for dep in &case.depends_on {
                visit(dep.as_str(), by_id, state)?;
            }
        }
        state.insert(id, 2);
        Ok(())
    }
    for case in &all_cases {
        visit(case.id.as_str(), &by_id, &mut state)?;
    }

    // 3. Verify 32 heroes x every declared slot has >= 1 Positive and >= 1 CounterProof
    for hero in heroes {
        let key = hero.hero_guid.to_ascii_uppercase();
        let Some(slots) = summary.by_hero_slots.get(&key) else {
            return Err(format!(
                "missing V2 cases for hero {} ({})",
                hero.id, hero.hero_guid
            ));
        };
        for slot in &hero.slots {
            let (pos, neg) = slots.get(slot).copied().unwrap_or((0, 0));
            if pos == 0 || neg == 0 {
                return Err(format!(
                    "hero {} ({}) slot '{slot}' has pos={pos}, counter_proof={neg}; both must be >= 1",
                    hero.id, hero.hero_guid
                ));
            }
        }
    }

    // 4. Verify T1..T8 and KB-01..KB-07 coverage
    for t in ["T1", "T2", "T3", "T4", "T5", "T6", "T7", "T8"] {
        if summary.by_terrain.get(t).copied().unwrap_or(0) == 0 {
            return Err(format!("missing V2 cases for terrain category {t}"));
        }
    }
    for kb in [
        "KB-01", "KB-02", "KB-03", "KB-04", "KB-05", "KB-06", "KB-07",
    ] {
        if !summary.known_bugs.contains(kb) {
            return Err(format!("missing V2 case for known bug seed {kb}"));
        }
    }

    Ok(summary)
}

pub fn render_v2_catalog_markdown(
    files: &[V2CaseFile],
    anchors: &AnchorCatalog,
    summary: &CoverageSummary,
) -> String {
    let mut out = String::new();
    out.push_str("# ORPHEUS 104319 Conformance V2 Catalog (Generated)\n\n");
    out.push_str(
        "> Generated deterministically from `fixtures/conformance/v2/cases/*.json` and `fixtures/conformance/v2/anchors_practice_range.json`.\n\n",
    );
    out.push_str(&format!("- Total V2 cases: **{}**\n", summary.total_cases));
    out.push_str(&format!(
        "- Covered heroes: **{}**\n",
        summary.by_hero_slots.len()
    ));
    out.push_str(&format!(
        "- Mined terrain anchors: **{}**\n\n",
        anchors.anchors.len()
    ));

    out.push_str("## Case Files by Wave\n\n");
    out.push_str("| Wave | Cases | Description |\n");
    out.push_str("| --- | ---: | --- |\n");
    for f in files {
        out.push_str(&format!(
            "| `{}` | {} | {} |\n",
            f.wave,
            f.cases.len(),
            f.description
        ));
    }
    out.push('\n');

    out.push_str("## Assertions by Oracle Source (`O1..O6`)\n\n");
    out.push_str("| Oracle | Assertions |\n");
    out.push_str("| --- | ---: |\n");
    for (oracle, count) in &summary.by_oracle {
        out.push_str(&format!("| `{oracle}` | {count} |\n"));
    }
    out.push('\n');

    out.push_str("## Cases by Mechanism Family\n\n");
    out.push_str("| Family | Cases |\n");
    out.push_str("| --- | ---: |\n");
    for (fam, count) in &summary.by_family {
        out.push_str(&format!("| `{fam}` | {count} |\n"));
    }
    out.push('\n');

    out.push_str("## Mined Terrain Anchors (`T1..T8`)\n\n");
    out.push_str("| Anchor ID | Category | Map | Position | Envelope (r, n, ok) |\n");
    out.push_str("| --- | --- | --- | --- | --- |\n");
    for a in &anchors.anchors {
        out.push_str(&format!(
            "| `{}` | `{}` | `{}` | `[{:.2}, {:.2}, {:.2}]` | `r={:.2}m, n={}, ok={}` |\n",
            a.id,
            a.category.code(),
            a.map_guid,
            a.position[0],
            a.position[1],
            a.position[2],
            a.envelope.radius_m,
            a.envelope.samples_checked,
            a.envelope.all_passed
        ));
    }
    out.push('\n');

    out.push_str("## Known Bug Seeds (`KB-01..KB-07`)\n\n");
    out.push_str("| Seed | Case ID | Expected on Current Branch |\n");
    out.push_str("| --- | --- | --- |\n");
    for f in files {
        for c in &f.cases {
            if let Some(kb) = &c.known_bug {
                out.push_str(&format!(
                    "| `{}` | `{}` | {} |\n",
                    kb.seed, c.id, kb.expect_on_current_branch
                ));
            }
        }
    }
    out.push('\n');

    if !summary.not_observable_gaps.is_empty() {
        out.push_str("## Unverified Capability Gaps (`NOT_OBSERVABLE`)\n\n");
        out.push_str("| Capability | Referencing Cases |\n");
        out.push_str("| --- | ---: |\n");
        for (cap, count) in &summary.not_observable_gaps {
            out.push_str(&format!("| `{cap}` | {count} |\n"));
        }
        out.push('\n');
    }

    out
}

pub fn write_generated_v2_catalog() -> Result<(), String> {
    let files = load_all_v2_cases()?;
    let heroes = load_hero_roster_from_v2(&files)?;
    let summary = validate_v2_cases(&files, &heroes)?;
    let anchors = crate::anchors::load_anchor_catalog(&crate::anchors::default_anchors_path())?;
    crate::anchors::validate_anchor_catalog(&anchors)?;
    let md = render_v2_catalog_markdown(&files, &anchors, &summary);
    let doc_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("docs")
        .join("CONFORMANCE_V2_CATALOG.md");
    fs::write(&doc_path, md).map_err(|e| format!("write {}: {e}", doc_path.display()))?;
    Ok(())
}
