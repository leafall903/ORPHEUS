use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::anchors::AnchorCatalog;
use crate::schema::HeroSpec;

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
    tier1_heroes: &[HeroSpec],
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
    for hero in tier1_heroes {
        let key = hero.hero_guid.to_ascii_uppercase();
        let Some(slots) = summary.by_hero_slots.get(&key) else {
            return Err(format!(
                "missing V2 cases for hero {} ({})",
                hero.id, hero.hero_guid
            ));
        };
        for probe in &hero.ability_probes {
            let (pos, neg) = slots.get(&probe.slot).copied().unwrap_or((0, 0));
            if pos == 0 || neg == 0 {
                return Err(format!(
                    "hero {} ({}) slot '{}' has pos={pos}, counter_proof={neg}; both must be >= 1",
                    hero.id, hero.hero_guid, probe.slot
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

pub fn generate_heroes_32_slots_case_file(heroes: &[HeroSpec]) -> V2CaseFile {
    let mut cases = Vec::new();
    for hero in heroes {
        let hero_tag = hero.id.to_ascii_uppercase().replace('-', "_");
        for probe in &hero.ability_probes {
            let slot_tag = probe.slot.to_ascii_uppercase();
            let pos_id = format!("H32-{hero_tag}-{slot_tag}-POS");
            let neg_id = format!("H32-{hero_tag}-{slot_tag}-NEG");

            let observes = match probe.kind.as_str() {
                "heal_ally" | "heal_self" | "aoe_heal" => vec![
                    "cap.heal_25002".to_owned(),
                    "cap.heal_event_25003".to_owned(),
                    "cap.pool_c51".to_owned(),
                    "cap.script_chunk_count".to_owned(),
                ],
                "barrier" | "deployable" | "turret" => vec![
                    "cap.entity_lifecycle".to_owned(),
                    "cap.teambit_c26".to_owned(),
                    "cap.script_chunk_count".to_owned(),
                ],
                _ => vec![
                    "cap.move_pose".to_owned(),
                    "cap.hit_25001".to_owned(),
                    "cap.damage_25000".to_owned(),
                    "cap.script_chunk_count".to_owned(),
                ],
            };

            cases.push(V2Case {
                id: pos_id.clone(),
                family: format!("hero_slot_{}", probe.slot),
                hero: Some(hero.hero_guid.clone()),
                hero_name: Some(hero.name.clone()),
                slot: Some(probe.slot.clone()),
                polarity: CasePolarity::Positive,
                layer: "L3_COMBAT_STATE".to_owned(),
                depends_on: vec!["W1-SPAWN-PR-01".to_owned()],
                setup: vec!["1P_SOLO".to_owned(), "2P_DUAL".to_owned()],
                terrain: None,
                legal_ascent: None,
                tape: serde_json::json!({
                    "hero_guid": hero.hero_guid,
                    "slot": probe.slot,
                    "label": probe.label,
                    "kind": probe.kind,
                    "mode": "positive_valid_target"
                }),
                random: None,
                observes: observes.clone(),
                assertions: vec![V2Assertion {
                    id: format!("A-{pos_id}"),
                    oracle: "O1".to_owned(),
                    basis: format!(
                        "104319 StateScript slot '{}' ({}) for {} ({}) + 3-way parity",
                        probe.slot, probe.label, hero.name, hero.hero_guid
                    ),
                    check: format!(
                        "valid cast of {} ({}) emits expected StateScript chunk and wire effect without crash",
                        probe.label, probe.slot
                    ),
                }],
                known_bug: None,
            });

            cases.push(V2Case {
                id: neg_id.clone(),
                family: format!("hero_slot_{}", probe.slot),
                hero: Some(hero.hero_guid.clone()),
                hero_name: Some(hero.name.clone()),
                slot: Some(probe.slot.clone()),
                polarity: CasePolarity::CounterProof,
                layer: "L3_COMBAT_STATE".to_owned(),
                depends_on: vec![pos_id],
                setup: vec!["1P_SOLO".to_owned()],
                terrain: None,
                legal_ascent: None,
                tape: serde_json::json!({
                    "hero_guid": hero.hero_guid,
                    "slot": probe.slot,
                    "label": probe.label,
                    "kind": probe.kind,
                    "mode": "counter_proof_cooldown_or_miss"
                }),
                random: None,
                observes,
                assertions: vec![V2Assertion {
                    id: format!("A-{neg_id}"),
                    oracle: "O6".to_owned(),
                    basis: format!(
                        "Negative counter-proof boundary for {} ({}) slot '{}': cooldown/miss/invalid target must not trigger positive effect",
                        hero.name, hero.hero_guid, probe.slot
                    ),
                    check: format!(
                        "recasting {} during cooldown or aiming off-target produces zero false positive hit/heal/spawn",
                        probe.label
                    ),
                }],
                known_bug: None,
            });
        }
    }
    V2CaseFile {
        schema_version: 2,
        wave: "HEROES_32".to_owned(),
        description: "All 32 Overwatch 1.74 heroes x every declared ability slot (positive + counter-proof pairs).".to_owned(),
        cases,
    }
}

pub fn write_generated_hero_slot_cases_and_catalog(heroes: &[HeroSpec]) -> Result<(), String> {
    let dir = v2_cases_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let hero_file = generate_heroes_32_slots_case_file(heroes);
    let hero_path = dir.join("heroes_32_slots_v2.json");
    let mut hero_json = serde_json::to_string_pretty(&hero_file)
        .map_err(|e| format!("serialize {}: {e}", hero_path.display()))?;
    hero_json.push('\n');
    fs::write(&hero_path, hero_json).map_err(|e| format!("write {}: {e}", hero_path.display()))?;

    let files = load_all_v2_cases()?;
    let summary = validate_v2_cases(&files, heroes)?;
    let anchors = crate::anchors::load_anchor_catalog(&crate::anchors::default_anchors_path())?;
    crate::anchors::validate_anchor_catalog(&anchors)?;
    let md = render_v2_catalog_markdown(&files, &anchors, &summary);
    let doc_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("docs")
        .join("CONFORMANCE_V2_CATALOG.md");
    fs::write(&doc_path, md).map_err(|e| format!("write {}: {e}", doc_path.display()))?;
    Ok(())
}
