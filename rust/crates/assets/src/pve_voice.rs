//! Pure-Rust derivation of `data/pve_voice_174.json` from 104319 CASC voice sets
//! (`0x05F`), hero voice-set overrides, and `enUS` 48 kHz `.wem` sample counts.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
};

use orpheus_stu::{Asset, Object, Value};
use serde::Serialize;

use crate::{
    Install, Output, Result, asset_error, guid_hex, guid_type,
    voice::{read_wem_samples_48k, value_as_u64},
};

pub const PVE_VOICE: &str = "data/pve_voice_174.json";

const HERO_TYPE: u16 = 0x075;
const VOICE_SET_TYPE: u16 = 0x05F;
const VOICE_LINE_TYPE: u16 = 0x06F;
const STIMULUS_TYPE: u16 = 0x078;

const STU_HERO: u32 = 0x7C34_57DC;
const STU_VOICE_SET_COMPONENT: u32 = 0x8745_618A;
const STU_VOICE_SET: u32 = 0xB466_CBBD;

const ENCOUNTER_VOICE_SET: u64 = 0x07A0_0000_0000_013B;
const STIMULUS_BASE: u64 = 0x0EE0_0000_0000_0000;
const BOSS_INTRO_STIMULUS: u64 = STIMULUS_BASE | 0x06BD;
const VICTORY_STIMULUS: u64 = STIMULUS_BASE | 0x0CB7;

struct DiscoveredVoiceStimuli {
    narration: BTreeSet<u16>,
    defeat: BTreeSet<u16>,
    gate: BTreeSet<u16>,
    barrier_specs: Vec<(u64, u64, u16, bool)>,
}

fn parse_hex_guid(s: &str) -> Option<u64> {
    u64::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok()
}

fn load_game_graphs_doc(out: &Path) -> Option<serde_json::Value> {
    let path = out.join(crate::graphs::GAME_GRAPHS);
    let file = std::fs::File::open(path).ok()?;
    let decoder = flate2::read::GzDecoder::new(file);
    serde_json::from_reader(decoder).ok()
}

fn collect_director_hero_themes_from_graphs(doc: &serde_json::Value) -> BTreeMap<u64, u64> {
    let mut hero_themes = BTreeMap::new();
    let Some(graphs) = doc.get("graphs").and_then(serde_json::Value::as_array) else {
        return hero_themes;
    };
    let Some(director) = graphs
        .iter()
        .find(|g| g.get("index").and_then(serde_json::Value::as_u64) == Some(0x0CBA))
    else {
        return hero_themes;
    };
    let Some(nodes) = director.get("nodes").and_then(serde_json::Value::as_array) else {
        return hero_themes;
    };
    let mut by_pos: HashMap<u64, &serde_json::Value> = HashMap::new();
    for node in nodes {
        if let Some(pos) = node.get("pos").and_then(serde_json::Value::as_u64) {
            by_pos.insert(pos, node);
        }
    }
    for node in nodes {
        if node.get("class").and_then(serde_json::Value::as_str)
            != Some("STUStatescriptActionSwitch")
        {
            continue;
        }
        let Some(cases) = node
            .get("fields")
            .and_then(|f| f.get("m_FDD34C25"))
            .and_then(serde_json::Value::as_array)
        else {
            continue;
        };
        for case in cases {
            let Some(hero_hex) = case
                .get("m_value")
                .and_then(|v| v.get("m_hero"))
                .and_then(serde_json::Value::as_str)
            else {
                continue;
            };
            let Some(hero_guid) = parse_hex_guid(hero_hex).filter(|&g| guid_type(g) == HERO_TYPE)
            else {
                continue;
            };
            let Some(links) = case.get("links").and_then(serde_json::Value::as_array) else {
                continue;
            };
            for link in links {
                let Some(target_pos) = link
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(serde_json::Value::as_u64)
                else {
                    continue;
                };
                let Some(target) = by_pos.get(&target_pos) else {
                    continue;
                };
                if let Some(theme_hex) = target
                    .get("fields")
                    .and_then(|f| f.get("m_value"))
                    .and_then(|v| v.get("m_skinTheme"))
                    .and_then(serde_json::Value::as_str)
                {
                    if let Some(theme_guid) =
                        parse_hex_guid(theme_hex).filter(|&g| (g >> 48) == 0x0A50)
                    {
                        hero_themes.insert(hero_guid, theme_guid);
                    }
                }
            }
        }
    }
    hero_themes
}

fn collect_voice_stimuli_from_graph(graph: &serde_json::Value, out: &mut BTreeSet<u16>) {
    let Some(nodes) = graph.get("nodes").and_then(serde_json::Value::as_array) else {
        return;
    };
    for node in nodes {
        if node.get("class").and_then(serde_json::Value::as_str) != Some("STU_40E05F6B") {
            continue;
        }
        let target_cls = node
            .get("fields")
            .and_then(|f| f.get("m_targets"))
            .and_then(|t| t.get("$"))
            .and_then(serde_json::Value::as_str);
        if target_cls != Some("STU_A3DEF368") {
            continue;
        }
        if let Some(stim_hex) = node
            .get("fields")
            .and_then(|f| f.get("m_stimulus"))
            .and_then(|s| s.get("m_voiceStimulus"))
            .and_then(serde_json::Value::as_str)
        {
            if let Some(stim) = parse_hex_guid(stim_hex).filter(|&g| guid_type(g) == STIMULUS_TYPE)
            {
                out.insert((stim & 0xFFFF) as u16);
            }
        }
    }
}

fn discover_voice_stimuli(
    install: &Install,
    graphs_doc: Option<&serde_json::Value>,
) -> DiscoveredVoiceStimuli {
    let mut narration = BTreeSet::new();
    let mut defeat = BTreeSet::new();
    let mut gate = BTreeSet::new();
    let mut barrier_specs = Vec::new();

    // Map playable hero gameplay graphs -> hero GUID for barrier voice line ownership.
    let mut graph_owner_hero: HashMap<u64, u64> = HashMap::new();
    let hero_guids = install.guids(HERO_TYPE);
    for (hero_guid, res) in install.stu_all(&hero_guids) {
        let Ok(hero_asset) = res else {
            continue;
        };
        let Some(hero_obj) = hero_asset.instance(STU_HERO) else {
            continue;
        };
        let ent = hero_obj.guid("m_gameplayEntity");
        if ent == 0 {
            continue;
        }
        if let Ok(ent_asset) = install.stu(ent) {
            if let Some(script) = ent_asset.instance(0xFD02_4F42) {
                if let Some(Value::Array(entries)) = script.get("m_B634821A") {
                    for e in entries {
                        if let Some(eo) = ent_asset.resolve(e) {
                            let gg = eo.guid("m_graph");
                            if gg != 0 {
                                graph_owner_hero.insert(gg & 0xFFFF_FFFF_FFFF, hero_guid);
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(graphs) = graphs_doc
        .and_then(|d| d.get("graphs"))
        .and_then(serde_json::Value::as_array)
    {
        for graph in graphs {
            let Some(idx) = graph.get("index").and_then(serde_json::Value::as_u64) else {
                continue;
            };
            match idx {
                0x0CA7 => collect_voice_stimuli_from_graph(graph, &mut gate),
                0x0CCD => collect_voice_stimuli_from_graph(graph, &mut defeat),
                0x0CE0 => collect_voice_stimuli_from_graph(graph, &mut narration),
                _ => {}
            }
            let Some(&hero) = graph_owner_hero.get(&idx) else {
                continue;
            };
            let Some(nodes) = graph.get("nodes").and_then(serde_json::Value::as_array) else {
                continue;
            };
            let mut by_pos: HashMap<u64, &serde_json::Value> = HashMap::new();
            for node in nodes {
                if let Some(pos) = node.get("pos").and_then(serde_json::Value::as_u64) {
                    by_pos.insert(pos, node);
                }
            }
            for node in nodes {
                if node.get("class").and_then(serde_json::Value::as_str) != Some("STU_40E05F6B") {
                    continue;
                }
                let fields = node.get("fields");
                let target_cls = fields
                    .and_then(|f| f.get("m_targets"))
                    .and_then(|t| t.get("$"))
                    .and_then(serde_json::Value::as_str);
                if target_cls != Some("STU_B5A0CAF0") {
                    continue;
                }
                let Some(stim) = fields
                    .and_then(|f| f.get("m_stimulus"))
                    .and_then(|s| s.get("m_voiceStimulus"))
                    .and_then(serde_json::Value::as_str)
                    .and_then(parse_hex_guid)
                    .filter(|&s| guid_type(s) == STIMULUS_TYPE)
                else {
                    continue;
                };
                let Some(links) = fields
                    .and_then(|f| f.get("m_onBeginPlug"))
                    .and_then(|p| p.get("links"))
                    .and_then(serde_json::Value::as_array)
                    .filter(|a| !a.is_empty())
                else {
                    continue;
                };
                let Some(pos) = node.get("pos").and_then(serde_json::Value::as_u64) else {
                    continue;
                };
                barrier_specs.push((hero, stim, pos as u16, true));
                for link in links {
                    let Some(next_pos) = link
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(serde_json::Value::as_u64)
                    else {
                        continue;
                    };
                    let Some(next_node) = by_pos.get(&next_pos) else {
                        continue;
                    };
                    if next_node.get("class").and_then(serde_json::Value::as_str)
                        != Some("STU_40E05F6B")
                    {
                        continue;
                    }
                    if let Some(next_stim) = next_node
                        .get("fields")
                        .and_then(|f| f.get("m_stimulus"))
                        .and_then(|s| s.get("m_voiceStimulus"))
                        .and_then(serde_json::Value::as_str)
                        .and_then(parse_hex_guid)
                        .filter(|&s| guid_type(s) == STIMULUS_TYPE)
                    {
                        barrier_specs.push((hero, next_stim, next_pos as u16, false));
                    }
                }
            }
        }
    }

    DiscoveredVoiceStimuli {
        narration,
        defeat,
        gate,
        barrier_specs,
    }
}

fn collect_override_sources_in_stu(
    asset: &Asset,
    value: &Value,
    out: &mut BTreeSet<u64>,
    depth: usize,
) {
    if depth > 6 {
        return;
    }
    match value {
        Value::Guid(g) if *g != 0 && (*g >> 48) == 0x0350 => {
            out.insert(*g);
        }
        Value::Instance(idx) => {
            if let Some(obj) = asset.instances.get(*idx).and_then(Option::as_ref) {
                for (_, v) in &obj.fields {
                    collect_override_sources_in_stu(asset, v, out, depth + 1);
                }
            }
        }
        Value::Object(obj) => {
            for (_, v) in &obj.fields {
                collect_override_sources_in_stu(asset, v, out, depth + 1);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_override_sources_in_stu(asset, item, out, depth + 1);
            }
        }
        _ => {}
    }
}

fn collect_theme_skins(asset: &Asset, value: &Value, out: &mut BTreeSet<u64>, depth: usize) {
    if depth > 6 {
        return;
    }
    match value {
        Value::Guid(g) if *g != 0 && (*g >> 48) == 0x0A50 => {
            out.insert(*g);
        }
        Value::Instance(idx) => {
            if let Some(obj) = asset.instances.get(*idx).and_then(Option::as_ref) {
                for (_, v) in &obj.fields {
                    collect_theme_skins(asset, v, out, depth + 1);
                }
            }
        }
        Value::Object(obj) => {
            for (_, v) in &obj.fields {
                collect_theme_skins(asset, v, out, depth + 1);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_theme_skins(asset, item, out, depth + 1);
            }
        }
        _ => {}
    }
}

fn collect_voice_sets_in_stu(asset: &Asset, value: &Value, out: &mut BTreeSet<u64>, depth: usize) {
    if depth > 6 {
        return;
    }
    match value {
        Value::Guid(g) if *g != 0 && guid_type(*g) == VOICE_SET_TYPE => {
            out.insert(*g);
        }
        Value::Instance(idx) => {
            if let Some(obj) = asset.instances.get(*idx).and_then(Option::as_ref) {
                for (_, v) in &obj.fields {
                    collect_voice_sets_in_stu(asset, v, out, depth + 1);
                }
            }
        }
        Value::Object(obj) => {
            for (_, v) in &obj.fields {
                collect_voice_sets_in_stu(asset, v, out, depth + 1);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_voice_sets_in_stu(asset, item, out, depth + 1);
            }
        }
        _ => {}
    }
}

#[derive(Serialize)]
struct DefeatLineEntry {
    line: u64,
    samples: u32,
    killer: Option<u64>,
    weight: f64,
}

#[derive(Serialize)]
struct BodyVoiceSetEntry {
    default_set: String,
    theme_skin: String,
    encounter_set: String,
}

#[derive(Serialize)]
struct BarrierLineEntry {
    hero: String,
    stimulus: String,
    node: u16,
    line: u64,
    samples: u32,
    opponents: bool,
}

#[derive(Serialize)]
struct GateLineGroup {
    default: Vec<(u16, u32)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    by_attacker: BTreeMap<String, Vec<(u16, u32)>>,
}

#[derive(Serialize)]
struct PveVoiceCatalog {
    version: u32,
    encounter_voice_set: String,
    narration: BTreeMap<String, Vec<(u16, u32)>>,
    defeat_lines: BTreeMap<String, Vec<DefeatLineEntry>>,
    victory_lines: BTreeMap<String, (u16, u32)>,
    victory_default: (u16, u32),
    gate_lines: BTreeMap<String, GateLineGroup>,
    body_voice_sets: BTreeMap<String, BodyVoiceSetEntry>,
    body_intro_lines: BTreeMap<String, Vec<(u16, u32)>>,
    barrier_lines: Vec<BarrierLineEntry>,
}

struct ParsedVoiceRow {
    line_guid: u64,
    stimulus: u64,
    weight: f64,
    hero_condition: Option<u64>,
    sound_guid: Option<u64>,
}

fn find_any_sound_guid(asset: &Asset, value: &Value, depth: usize) -> Option<u64> {
    if depth > 6 {
        return None;
    }
    match value {
        Value::Guid(g) if *g != 0 && (*g >> 48) == 0x08D0 => Some(*g),
        Value::Instance(idx) => {
            let obj = asset.instances.get(*idx)?.as_ref()?;
            for (_, v) in &obj.fields {
                if let Some(g) = find_any_sound_guid(asset, v, depth + 1) {
                    return Some(g);
                }
            }
            None
        }
        Value::Object(obj) => {
            for (_, v) in &obj.fields {
                if let Some(g) = find_any_sound_guid(asset, v, depth + 1) {
                    return Some(g);
                }
            }
            None
        }
        Value::Array(items) => {
            for item in items {
                if let Some(g) = find_any_sound_guid(asset, item, depth + 1) {
                    return Some(g);
                }
            }
            None
        }
        _ => None,
    }
}

fn first_row_sound(asset: &Asset, row: &Object) -> Option<u64> {
    if let Some(container) = row.get("m_AF226247").and_then(|v| asset.resolve(v)) {
        for field in ["m_1485B834", "m_798027DE", "m_A84AA2B5", "m_D872E45C"] {
            let Some(sound_obj) = container.get(field).and_then(|v| asset.resolve(v)) else {
                continue;
            };
            let sound_guid = sound_obj.guid("m_3C099E86");
            if sound_guid != 0 {
                return Some(sound_guid);
            }
        }
    }
    for (_, val) in &row.fields {
        if let Some(g) = find_any_sound_guid(asset, val, 0) {
            return Some(g);
        }
    }
    None
}

fn collect_positive_hero_conditions(
    asset: &Asset,
    value: &Value,
    out: &mut BTreeSet<u64>,
    depth: usize,
) {
    if depth > 8 {
        return;
    }
    match value {
        Value::Guid(g) if *g != 0 && guid_type(*g) == HERO_TYPE => {
            out.insert(*g);
        }
        Value::Instance(idx) => {
            if let Some(obj) = asset.instances.get(*idx).and_then(Option::as_ref) {
                collect_positive_hero_conditions_obj(asset, obj, out, depth + 1);
            }
        }
        Value::Object(obj) => collect_positive_hero_conditions_obj(asset, obj, out, depth + 1),
        Value::Array(items) => {
            for item in items {
                collect_positive_hero_conditions(asset, item, out, depth + 1);
            }
        }
        _ => {}
    }
}

fn collect_positive_hero_conditions_obj(
    asset: &Asset,
    obj: &Object,
    out: &mut BTreeSet<u64>,
    depth: usize,
) {
    // Skip negated criteria (m_967A138B == 0, e.g. "NOT boss X").
    if obj.i64("m_967A138B") == Some(0) {
        return;
    }
    for (_, val) in &obj.fields {
        collect_positive_hero_conditions(asset, val, out, depth);
    }
}

fn single_positive_hero_condition(asset: &Asset, criteria: &Value) -> Option<u64> {
    let mut heroes = BTreeSet::new();
    collect_positive_hero_conditions(asset, criteria, &mut heroes, 0);
    if heroes.len() == 1 {
        heroes.into_iter().next()
    } else {
        None
    }
}

fn parse_voice_set_rows(asset: &Asset) -> Vec<ParsedVoiceRow> {
    let Some(voice_set) = asset.instance(STU_VOICE_SET) else {
        return Vec::new();
    };
    let Some(Value::Array(rows)) = voice_set.get("m_voiceLineInstances") else {
        return Vec::new();
    };
    let Some(Value::Array(line_guids)) = voice_set.get("m_voiceLineGuids") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (row_val, key_val) in rows.iter().zip(line_guids.iter()) {
        let Some(line_guid) = value_as_u64(key_val) else {
            continue;
        };
        if guid_type(line_guid) != VOICE_LINE_TYPE {
            continue;
        }
        let Some(row_inst) = asset.resolve(row_val) else {
            continue;
        };
        let Some(runtime) = row_inst
            .get("m_voiceLineRuntime")
            .and_then(|v| asset.resolve(v))
        else {
            continue;
        };
        let stimulus = runtime.guid("m_stimulus");
        if guid_type(stimulus) != STIMULUS_TYPE {
            continue;
        }
        let active = runtime.u64("m_active").unwrap_or(0);
        let weight = runtime.f32("m_weight").unwrap_or(1.0);
        if stimulus != VICTORY_STIMULUS && (active == 0 || !weight.is_finite() || weight <= 0.0) {
            continue;
        }
        let hero_condition = runtime
            .get("m_criteria")
            .and_then(|v| single_positive_hero_condition(asset, v));
        let sound_guid = first_row_sound(asset, row_inst);
        out.push(ParsedVoiceRow {
            line_guid,
            stimulus,
            weight: f64::from(weight),
            hero_condition,
            sound_guid,
        });
    }
    out
}

pub fn derive(install: &Install, out: &Path) -> Result<Vec<Output>> {
    // Retail Junkenstein timing contracts are measured against `enUS` 48 kHz `.wem` audio.
    let en_install = Install::open_resolved(install.root(), "enUS", "enUS").ok();
    let audio = en_install.as_ref().unwrap_or(install);
    let graphs_doc = load_game_graphs_doc(out);

    let skin_overrides = audio
        .game()
        .skin_overrides()
        .map_err(|error| asset_error(format!("pve_voice skin overrides: {error}")))?;

    // Discover boss hero -> `0x0A5` STUSkinTheme pairs structurally from Junkenstein's director graph (`0x0CBA`).
    let hero_theme_pairs = graphs_doc
        .as_ref()
        .map(collect_director_hero_themes_from_graphs)
        .unwrap_or_default();
    let mut director_theme_skins: BTreeSet<u64> = hero_theme_pairs.values().copied().collect();
    let mut hero_by_theme: HashMap<u64, u64> = hero_theme_pairs
        .iter()
        .map(|(&hero, &theme)| (theme, hero))
        .collect();
    if director_theme_skins.is_empty() {
        if let Ok(director) = audio.stu(0x0580_0000_0000_0CBA) {
            for inst in director.instances.iter().flatten() {
                for (_, v) in &inst.fields {
                    collect_theme_skins(&director, v, &mut director_theme_skins, 0);
                }
            }
        }
        let unlock_guids = audio.guids(0x0A5);
        for (_, res) in audio.stu_all(&unlock_guids) {
            let Ok(asset) = res else {
                continue;
            };
            for inst in asset.instances.iter().flatten() {
                let theme = inst.guid("m_skinTheme");
                if theme != 0 && director_theme_skins.contains(&theme) {
                    let hero = inst.guid("m_hero");
                    if guid_type(hero) == HERO_TYPE {
                        hero_by_theme.entry(theme).or_insert(hero);
                    }
                }
            }
        }
    }
    let mut theme_to_override_voice_sets: HashMap<u64, BTreeSet<u64>> = HashMap::new();
    for &theme_skin in &director_theme_skins {
        let mut refs = BTreeSet::new();
        let mut override_sources = BTreeSet::new();
        if let Ok(theme_asset) = audio.stu(theme_skin) {
            for inst in theme_asset.instances.iter().flatten() {
                for (_, v) in &inst.fields {
                    collect_voice_sets_in_stu(&theme_asset, v, &mut refs, 0);
                    collect_override_sources_in_stu(&theme_asset, v, &mut override_sources, 0);
                }
            }
        }
        for src in override_sources {
            if let Some(pairs) = skin_overrides.get(&src) {
                for &(_, dst) in pairs {
                    if guid_type(dst) == VOICE_SET_TYPE {
                        refs.insert(dst);
                    }
                }
            }
        }
        theme_to_override_voice_sets.insert(theme_skin, refs);
    }

    // Discover heroes whose default voice set is referenced/overridden by a director `0x0A5` theme skin.
    let mut body_voice_sets = BTreeMap::new();
    let mut boss_sets_to_load = BTreeSet::new();
    boss_sets_to_load.insert(ENCOUNTER_VOICE_SET);
    let mut hero_default_sets: HashMap<u64, u64> = HashMap::new();

    let hero_guids = audio.guids(HERO_TYPE);
    for (hero_guid, res) in audio.stu_all(&hero_guids) {
        let Ok(hero_asset) = res else {
            continue;
        };
        let Some(hero_obj) = hero_asset.instance(STU_HERO) else {
            continue;
        };
        let entity_guid = hero_obj.guid("m_gameplayEntity");
        if entity_guid == 0 {
            continue;
        }
        let Ok(entity_asset) = audio.stu(entity_guid) else {
            continue;
        };
        let Some(voice_comp) = entity_asset.instance(STU_VOICE_SET_COMPONENT) else {
            continue;
        };
        let default_set = voice_comp.guid("m_voiceDefinition");
        if default_set == 0 {
            continue;
        }
        hero_default_sets.insert(hero_guid, default_set);
        boss_sets_to_load.insert(default_set);
        let mut matched_theme: Option<(u64, u64)> = None;
        for (&theme_skin, refs) in &theme_to_override_voice_sets {
            let matches_hero = hero_by_theme.get(&theme_skin) == Some(&hero_guid)
                || audio.stu(theme_skin).ok().is_some_and(|theme_asset| {
                    theme_asset.instances.iter().flatten().any(|o| {
                        let h = o.guid("m_hero");
                        guid_type(h) == HERO_TYPE && h == hero_guid
                    })
                });
            if !matches_hero {
                continue;
            }
            let encounter_set = refs
                .iter()
                .copied()
                .find(|&dst| dst != default_set)
                .unwrap_or(default_set);
            matched_theme = Some((theme_skin, encounter_set));
            break;
        }
        if let Some((theme_skin, encounter_set)) = matched_theme {
            boss_sets_to_load.insert(encounter_set);
            body_voice_sets
                .entry(guid_hex(hero_guid))
                .or_insert(BodyVoiceSetEntry {
                    default_set: guid_hex(default_set),
                    theme_skin: guid_hex(theme_skin),
                    encounter_set: guid_hex(encounter_set),
                });
        }
    }

    let set_list: Vec<u64> = boss_sets_to_load.into_iter().collect();
    let mut parsed_sets: HashMap<u64, Vec<ParsedVoiceRow>> = HashMap::new();
    let mut sound_guids = BTreeSet::new();
    for (set_guid, result) in audio.stu_all(&set_list) {
        let asset = result?;
        let rows = parse_voice_set_rows(&asset);
        for row in &rows {
            if let Some(s) = row.sound_guid {
                sound_guids.insert(s);
            }
        }
        parsed_sets.insert(set_guid, rows);
    }

    let sound_list: Vec<u64> = sound_guids.into_iter().collect();
    let samples_by_sound: HashMap<u64, u32> = audio
        .game()
        .read_all(&sound_list)
        .into_iter()
        .filter_map(|(guid, bytes)| {
            let samples = read_wem_samples_48k(&bytes.ok()?)?;
            Some((guid, samples))
        })
        .collect();

    let encounter_rows = parsed_sets
        .get(&ENCOUNTER_VOICE_SET)
        .ok_or_else(|| asset_error("missing encounter voice set 0x07A000000000013B"))?;
    let discovered = discover_voice_stimuli(audio, graphs_doc.as_ref());

    // 1. Narrator intro/spawn lines.
    let mut narration = BTreeMap::new();
    for &code in &discovered.narration {
        let stim = STIMULUS_BASE | u64::from(code);
        let mut lines: Vec<(u16, u32)> = encounter_rows
            .iter()
            .filter(|r| r.stimulus == stim)
            .filter_map(|r| {
                let samples = samples_by_sound.get(&r.sound_guid?)?;
                Some(((r.line_guid & 0xFFFF) as u16, *samples))
            })
            .collect();
        lines.sort_unstable_by_key(|&(idx, _)| idx);
        if !lines.is_empty() {
            narration.insert(format!("0x{code:04x}"), lines);
        }
    }

    // 2. Boss defeat lines (weighted + optional killer hero condition).
    let mut defeat_lines = BTreeMap::new();
    for &code in &discovered.defeat {
        let stim = STIMULUS_BASE | u64::from(code);
        let mut lines: Vec<DefeatLineEntry> = encounter_rows
            .iter()
            .filter(|r| r.stimulus == stim)
            .filter_map(|r| {
                let samples = *samples_by_sound.get(&r.sound_guid?)?;
                Some(DefeatLineEntry {
                    line: r.line_guid,
                    samples,
                    killer: r.hero_condition,
                    weight: r.weight,
                })
            })
            .collect();
        lines.sort_unstable_by_key(|e| e.line);
        if !lines.is_empty() {
            defeat_lines.insert(guid_hex(stim), lines);
        }
    }

    // 3. Victory lines (`0x0EE0000000000CB7`).
    let mut victory_lines = BTreeMap::new();
    let mut victory_default: Option<(u16, u32)> = None;
    for r in encounter_rows
        .iter()
        .filter(|r| r.stimulus == VICTORY_STIMULUS)
    {
        let Some(&samples) = r.sound_guid.and_then(|s| samples_by_sound.get(&s)) else {
            continue;
        };
        let entry = ((r.line_guid & 0xFFFF) as u16, samples);
        if let Some(hero) = r.hero_condition {
            victory_lines.insert(guid_hex(hero), entry);
        } else if victory_default.is_none() {
            victory_default = Some(entry);
        }
    }
    let victory_default = victory_default.ok_or_else(|| {
        asset_error(format!(
            "missing default victory voice line in 0x07A000000000013B (found {} victory_lines)",
            victory_lines.len(),
        ))
    })?;

    // 4. Gate voice lines discovered from encounter rows.
    let mut gate_lines = BTreeMap::new();
    for &code in &discovered.gate {
        let stim = STIMULUS_BASE | u64::from(code);
        let mut default_rows = Vec::new();
        let mut by_attacker: BTreeMap<String, Vec<(u16, u32)>> = BTreeMap::new();
        for r in encounter_rows.iter().filter(|r| r.stimulus == stim) {
            let Some(&samples) = r.sound_guid.and_then(|s| samples_by_sound.get(&s)) else {
                continue;
            };
            let entry = ((r.line_guid & 0xFFFF) as u16, samples);
            if let Some(hero) = r.hero_condition {
                by_attacker.entry(guid_hex(hero)).or_default().push(entry);
            } else {
                default_rows.push(entry);
            }
        }
        default_rows.sort_unstable_by_key(|&(idx, _)| idx);
        for (hero_key, list) in &mut by_attacker {
            let _ = hero_key;
            list.extend_from_slice(&default_rows);
            list.sort_unstable_by_key(|&(idx, _)| idx);
            list.dedup_by_key(|e| e.0);
        }
        if !default_rows.is_empty() || !by_attacker.is_empty() {
            gate_lines.insert(
                guid_hex(stim),
                GateLineGroup {
                    default: default_rows,
                    by_attacker,
                },
            );
        }
    }

    // 5. Boss body intro lines (`0x06BD`) keyed by voice set GUID.
    let mut body_intro_lines = BTreeMap::new();
    for (&set_guid, rows) in &parsed_sets {
        if set_guid == ENCOUNTER_VOICE_SET {
            continue;
        }
        let mut lines: Vec<(u16, u32)> = rows
            .iter()
            .filter(|r| r.stimulus == BOSS_INTRO_STIMULUS)
            .filter_map(|r| {
                let samples = *samples_by_sound.get(&r.sound_guid?)?;
                Some(((r.line_guid & 0xFFFF) as u16, samples))
            })
            .collect();
        lines.sort_unstable_by_key(|&(idx, _)| idx);
        lines.dedup_by_key(|e| e.0);
        if !lines.is_empty() {
            body_intro_lines.insert(guid_hex(set_guid), lines);
        }
    }

    // 6. Barrier voice lines discovered from StateScript graphs.
    let mut barrier_lines = Vec::new();
    for &(hero_guid, stimulus, node, opponents) in &discovered.barrier_specs {
        let Some(&default_set) = hero_default_sets.get(&hero_guid) else {
            continue;
        };
        let Some(rows) = parsed_sets.get(&default_set) else {
            continue;
        };
        if let Some(row) = rows.iter().find(|r| r.stimulus == stimulus) {
            if let Some(&samples) = row.sound_guid.and_then(|s| samples_by_sound.get(&s)) {
                barrier_lines.push(BarrierLineEntry {
                    hero: guid_hex(hero_guid),
                    stimulus: guid_hex(stimulus),
                    node,
                    line: row.line_guid,
                    samples,
                    opponents,
                });
            }
        }
    }

    let catalog = PveVoiceCatalog {
        version: 1,
        encounter_voice_set: guid_hex(ENCOUNTER_VOICE_SET),
        narration,
        defeat_lines,
        victory_lines,
        victory_default,
        gate_lines,
        body_voice_sets,
        body_intro_lines,
        barrier_lines,
    };
    Ok(vec![Output::json_typed(PVE_VOICE, &catalog)])
}
