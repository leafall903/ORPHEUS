//! Clean-room synthesis of `data/retail_templates.json` directly from 104319 schemas
//! and derived catalogs (`scripts/runtime_lobby_templates.py` pure-Rust port).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::Path,
};

use orpheus_stu::{Object, Value};
use serde_json::{Map as JsonMap, Value as JsonValue, json};

use crate::{
    Install, Output, Result, arcade_cards, asset_error, client, guid_from_parts, heroes, lists,
};

pub const RETAIL_TEMPLATES: &str = "data/retail_templates.json";

const HERO_TYPE: u16 = 0x075;

// Protocol CRCs matching rust/src/retail_templates.rs & lobby modules.
const ARCADE: &str = "00A8654E";
const CONFIG: &str = "1732EBF2";
const LOBBY: &str = "1A9879A4";
const CUSTOM_GAMES: &str = "21286B49";
const RANKED: &str = "2372A2E8";
const HERO_CATALOG: &str = "70E5A247";
const PROGRESSION: &str = "779A8581";
const MODE_RULES: &str = "B9DCA497";
const FRIENDS: &str = "F470E2AB";
const IN_CONNECT: &str = "F5FF548A";

// Protocol constants used by rust/src/lobby_ranked.rs & lobby_presence.rs.
const CARD_BASE: u64 = 0x0630_0000_0000_0000;
const QUICK_PLAY: u64 = CARD_BASE | 0xED;
const ROLE_QUEUE: u64 = CARD_BASE | 0x1B3;
const OPEN_QUEUE: u64 = CARD_BASE | 0x1B4;
const TANK: u64 = 0x0D80_0000_0000_0850;
const DAMAGE: u64 = 0x0D80_0000_0000_084E;
const SUPPORT: u64 = 0x0D80_0000_0000_0851;
const PC_PLATFORM: u64 = 15_959_616;
const PC_POOL: u64 = 16_025_156;
const SUPPORTED_BUILDS_KEY: u64 = 0x0422_7E56;
const SHOW_CLOSED_CAPTION_OPTION_KEY: u64 = 0x45D4_C9FB;
const CLIENT_BUILD: u64 = 104_319;

const RETAIL_ACCOUNT: u64 = 0x425A_E13F;
const RETAIL_APP_ACCOUNT: u64 = 0x3A16_9DEF;
const RETAIL_PRO_ACCOUNT: u64 = 0x3A16_9E4C;
const REDACTED_NAME: &str = "XXXXXXXXXXXXXXX";
const PRESENCE_PROGRAM: u64 = 16_974;
const ACCOUNT_HIGH: u64 = 0x0100_0000_0000_0000;
const GAME_ACCOUNT_HIGH: u64 = 0x0200_0001_0050_726F;

const DEFAULT_SPRAY: u64 = 0x0250_0000_0000_008D;
const PRELOAD_SHARED_ASSET: u64 = 0x0308_0000_0000_0001;
const NO_UNLOCK_LEVEL: u64 = 65_535;
const TUTORIAL_MODE_GUID: &str = "000000000019.0C5";
const PRACTICE_RANGE_MODE_GUID: &str = "000000000018.0C5";

const SR_TIER_RANGES: [(u64, u64); 7] = [
    (1, 1499),
    (1500, 1999),
    (2000, 2499),
    (2500, 2999),
    (3000, 3499),
    (3500, 3999),
    (4000, 5000),
];

struct SeasonSpec {
    card_id: u64,
    season: u64,
    parent: u64,
    children: Vec<u64>,
    roles: Vec<u64>,
    running: bool,
    title: u64,
    subtitle: u64,
    banner: u64,
    tier_rewards: Vec<u64>,
    placement_rewards: Vec<u64>,
    top500_rewards: Vec<u64>,
    maps: Vec<u64>,
    dates: [u64; 4],
    top500_min: u64,
    placements: u64,
}

fn derive_season_specs(
    install: &Install,
    arcade_cards_doc: &JsonValue,
    extracted_maps: &JsonValue,
) -> Result<Vec<SeasonSpec>> {
    let mut maps_by_mode: HashMap<u64, BTreeSet<u64>> = HashMap::new();
    if let Some(raw_maps) = extracted_maps.as_object() {
        for item in raw_maps.values() {
            let Some(obj) = item.as_object() else {
                continue;
            };
            if obj.get("State").and_then(JsonValue::as_str) == Some("Disabled") {
                continue;
            }
            let Some(map_guid) = obj
                .get("MapGUID")
                .and_then(JsonValue::as_str)
                .and_then(parse_guid)
            else {
                continue;
            };
            if (map_guid >> 48) != 0x0800 {
                continue;
            }
            if let Some(modes) = obj.get("GameModes").and_then(JsonValue::as_array) {
                for m in modes {
                    if let Some(mg) = m
                        .get("GUID")
                        .or_else(|| m.get("GameModeGUID"))
                        .and_then(JsonValue::as_str)
                        .and_then(parse_guid)
                    {
                        maps_by_mode
                            .entry(mg & 0xFFFF_FFFF_FFFF)
                            .or_default()
                            .insert(map_guid);
                    }
                }
            }
        }
    }

    let mut specs = Vec::new();
    let card_guids = install.guids(0x0C7);
    for (card_guid, res) in install.stu_all(&card_guids) {
        let Ok(asset) = res else {
            continue;
        };
        let Some(root) = asset.instance(0x2B80_93CD) else {
            continue;
        };
        let card_id = CARD_BASE | (card_guid & 0xFFFF_FFFF_FFFF);
        let key = format!("0x{:X}", card_guid & 0xFFFF_FFFF_FFFF);
        let card_doc = arcade_cards_doc.get(&key);
        let has_roles = card_doc
            .and_then(|c| c.get("roles"))
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let is_competitive = root.u64("m_157AF68C") == Some(1);
        if !is_competitive {
            continue;
        }
        let meta = root.get("m_2226CBD8").and_then(|v| asset.resolve(v));
        let title = meta.map(|m| m.guid("m_1E4E5957")).unwrap_or(0);
        let subtitle = meta.map(|m| m.guid("m_B804C4DB")).unwrap_or(0);
        let banner = meta.map(|m| m.guid("m_21EB3E73")).unwrap_or(0);
        let placements = meta
            .and_then(|m| m.u64("m_82AA08B4"))
            .unwrap_or(if has_roles { 5 } else { 10 });
        let top500_min = meta
            .and_then(|m| m.u64("m_AE69132D"))
            .unwrap_or(if has_roles { 25 } else { 50 });
        let parent = root.guid("m_2593569C");
        let is_main = root.u64("m_0BB1E4C3") == Some(1);
        let is_event = root.u64("m_042CE0C5") == Some(1);
        let season = if parent == 0 && is_main {
            root.i64("m_rankedSeason")
                .filter(|&n| n > 0)
                .map(|n| n as u64)
                .or_else(|| root.u64("m_rankedSeason").filter(|&n| n > 0))
                .unwrap_or(0)
        } else {
            0
        };
        let running = is_main || is_event;
        let rewards: Vec<u64> = meta
            .and_then(|m| m.stored(0x5BB8_DFF3))
            .and_then(|v| match v {
                Value::Array(items) => {
                    let mut out = Vec::new();
                    for item in items {
                        let Some(tier) = asset.resolve(item) else {
                            continue;
                        };
                        let Some(bag) = tier.stored(0xDB80_3F2F).and_then(|v| asset.resolve(v))
                        else {
                            continue;
                        };
                        if let Some(Value::Array(guids)) = bag.stored(0xDB80_3F2F) {
                            if let Some(Value::Guid(g)) = guids
                                .iter()
                                .find(|g| matches!(g, Value::Guid(id) if *id != 0))
                            {
                                out.push(*g);
                            }
                        }
                    }
                    (!out.is_empty()).then_some(out)
                }
                _ => None,
            })
            .unwrap_or_else(|| match root.get("m_B1449DF7") {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|v| match v {
                        Value::Guid(g) if *g != 0 => Some(*g),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            });
        let mut maps = BTreeSet::new();
        let rulesets_val = root.stored(0x4EEA_6AF4).or_else(|| root.get("m_rulesets"));
        if let Some(Value::Array(rulesets)) = rulesets_val {
            for r in rulesets {
                if let Value::Guid(rs_guid) = *r {
                    if let Ok(rs_asset) = install.stu(rs_guid) {
                        if let Some(rs_root) = rs_asset.root() {
                            let mode_guid = rs_root
                                .stored(0xEB4F_2408)
                                .and_then(|v| rs_asset.resolve(v))
                                .map(|inner| match inner.stored(0xEB4F_2408) {
                                    Some(Value::Guid(g)) => *g,
                                    _ => 0,
                                })
                                .filter(|&g| g != 0)
                                .unwrap_or_else(|| rs_root.guid("m_gamemode"));
                            let key = mode_guid & 0xFFFF_FFFF_FFFF;
                            if let Some(found) = maps_by_mode.get(&key) {
                                maps.extend(found.iter().copied());
                            }
                        }
                    }
                }
            }
        }
        let roles = if has_roles {
            vec![TANK, DAMAGE, SUPPORT]
        } else {
            vec![0]
        };
        specs.push(SeasonSpec {
            card_id,
            season,
            parent,
            children: Vec::new(),
            roles,
            running,
            title,
            subtitle,
            banner,
            tier_rewards: rewards.iter().copied().take(7).collect(),
            placement_rewards: Vec::new(),
            top500_rewards: Vec::new(),
            maps: maps.into_iter().collect(),
            dates: [0, 0, 0, 0],
            top500_min,
            placements,
        });
    }
    // Populate children from derived parent links and sort active numbered seasons first.
    let parent_links: Vec<(u64, u64)> = specs
        .iter()
        .filter(|s| s.parent != 0)
        .map(|s| (s.parent, s.card_id))
        .collect();
    for (parent_id, child_id) in parent_links {
        if let Some(parent) = specs.iter_mut().find(|s| s.card_id == parent_id) {
            if !parent.children.contains(&child_id) {
                parent.children.push(child_id);
            }
        }
    }
    // Assign deterministic 1-based sequential season numbers for main competitive
    // cards (parent == 0 && running && season == 0) ordered by CASC card_id when
    // the build's 0x0C7 STU carries no explicit `m_rankedSeason` integer field.
    let mut main_indices: Vec<usize> = specs
        .iter()
        .enumerate()
        .filter(|(_, s)| s.parent == 0 && s.running && s.season == 0 && s.title != 0)
        .map(|(i, _)| i)
        .collect();
    main_indices.sort_by_key(|&i| specs[i].card_id);
    for (offset, idx) in main_indices.into_iter().enumerate() {
        specs[idx].season = (offset + 1) as u64;
    }
    // Keep active competitive cards: numbered seasons, parent-linked child queues
    // (Open Queue), running event cards with maps, or rewarded competitive cards
    // backed by derived mode maps (e.g. Competitive CTF 0x01C3).
    specs.retain(|s| {
        (s.running && (s.season > 0 || s.parent != 0 || !s.maps.is_empty()))
            || (!s.tier_rewards.is_empty() && !s.maps.is_empty())
    });
    specs.sort_by(|a, b| {
        b.season
            .cmp(&a.season)
            .then_with(|| a.card_id.cmp(&b.card_id))
    });
    if specs.is_empty() {
        return Err(asset_error(
            "no competitive season cards derived from 0x0C7",
        ));
    }
    Ok(specs)
}

fn load_or_derive(
    install: &Install,
    out: &Path,
    relative: &str,
    fallback: fn(&Install, &Path) -> Result<Vec<Output>>,
) -> Result<JsonValue> {
    let path = out.join(relative);
    if path.is_file() {
        let text = fs::read_to_string(&path)?;
        let clean = text.strip_prefix('\u{feff}').unwrap_or(&text);
        return serde_json::from_str(clean).map_err(|e| asset_error(format!("{relative}: {e}")));
    }
    for item in fallback(install, out)? {
        if item.path == relative {
            return serde_json::from_slice(&item.bytes)
                .map_err(|e| asset_error(format!("{relative}: {e}")));
        }
    }
    Err(asset_error(format!(
        "fallback derivation did not produce {relative}"
    )))
}

pub fn derive(install: &Install, out: &Path) -> Result<Vec<Output>> {
    let schemas = load_or_derive(install, out, client::LOBBY_SCHEMAS, client::derive)?;
    let extracted_heroes = load_or_derive(install, out, lists::EXTRACTED_HEROES, lists::derive)?;
    let extracted_maps = load_or_derive(install, out, lists::EXTRACTED_MAPS, lists::derive)?;
    let extracted_items = load_or_derive(install, out, lists::EXTRACTED_ITEMS, lists::derive)?;
    let extracted_general = load_or_derive(
        install,
        out,
        lists::EXTRACTED_GENERAL_UNLOCKS,
        lists::derive,
    )?;
    let game_heroes = load_or_derive(install, out, heroes::GAME_HEROES, heroes::derive)?;
    let arcade_cards_doc = load_or_derive(
        install,
        out,
        arcade_cards::ARCADE_CARDS,
        arcade_cards::derive,
    )?;

    let (heroes_preload, skins_preload, maps_preload) = preload_guids(
        install,
        &extracted_heroes,
        &extracted_maps,
        &extracted_items,
        &game_heroes,
    );

    let mut arcade_39802 = schema_msg(&schemas, ARCADE, 39802);
    let arcade_inner = field_by_off(&schemas[ARCADE]["39802"], 0x78)
        .and_then(|f| f.get("fields"))
        .and_then(JsonValue::as_array)
        .ok_or_else(|| asset_error("missing ARCADE:39802 +0x78 fields"))?;
    let comp_card_schema = field_by_off_slice(arcade_inner, 0xD0)
        .and_then(|f| f.get("fields"))
        .and_then(JsonValue::as_array)
        .ok_or_else(|| asset_error("missing ARCADE:39802 +0xD0 fields"))?;

    let mut quick_play_card = default_struct(comp_card_schema);
    quick_play_card.insert("+0x0".into(), json!(QUICK_PLAY));
    for flag in ["+0xA8", "+0xAB", "+0xAC", "+0xAD", "+0xAE", "+0xAF"] {
        if quick_play_card.contains_key(flag) {
            quick_play_card.insert(flag.into(), json!(true));
        }
    }
    if let Some(inner_obj) = arcade_39802
        .get_mut("+0x78")
        .and_then(JsonValue::as_object_mut)
    {
        inner_obj.insert("+0x18".into(), JsonValue::Object(quick_play_card));
        let mut main_comp_card = default_struct(comp_card_schema);
        main_comp_card.insert("+0x0".into(), json!(ROLE_QUEUE));
        main_comp_card.insert("+0x88".into(), json!([OPEN_QUEUE]));
        for flag in ["+0xA8", "+0xA9"] {
            if main_comp_card.contains_key(flag) {
                main_comp_card.insert(flag.into(), json!(true));
            }
        }
        let mut open_comp_card = default_struct(comp_card_schema);
        open_comp_card.insert("+0x0".into(), json!(OPEN_QUEUE));
        open_comp_card.insert("+0x80".into(), json!(ROLE_QUEUE));
        inner_obj.insert(
            "+0xD0".into(),
            JsonValue::Array(vec![
                JsonValue::Object(main_comp_card),
                JsonValue::Object(open_comp_card),
            ]),
        );
    }

    let mut lobby_20814 = schema_msg(&schemas, LOBBY, 20814);
    if lobby_20814.contains_key("+0x79") {
        lobby_20814.insert("+0x79".into(), json!(true));
    }

    let mut lobby_20813 = schema_msg(&schemas, LOBBY, 20813);
    if lobby_20813.contains_key("+0x80") {
        lobby_20813.insert("+0x80".into(), json!(20));
    }
    if lobby_20813.contains_key("+0x88") {
        lobby_20813.insert("+0x88".into(), json!(0.3));
    }
    if lobby_20813.contains_key("+0x90") {
        lobby_20813.insert("+0x90".into(), json!(0.2));
    }

    let prog_24300 = build_progression(&schemas, &extracted_general)?;
    let hero_24900 =
        build_hero_catalog(&schemas, &game_heroes, &extracted_heroes, &extracted_items)?;
    let custom_23301 = build_custom_games_maps(&extracted_maps)?;
    let ranked_36300 = build_ranked_state(install, &schemas, &arcade_cards_doc, &extracted_maps)?;
    let config_36600 = json!({"+0x78": [
        {"+0x0": SUPPORTED_BUILDS_KEY, "+0x8": format!("[{CLIENT_BUILD}]")},
        {"+0x0": SHOW_CLOSED_CAPTION_OPTION_KEY, "+0x8": "true"},
    ]});

    let mut server: Vec<JsonValue> = vec![
        json!([IN_CONNECT, 20504, {"+0x78": [], "+0x90": []}]),
        json!([IN_CONNECT, 20505, {
            "+0x78": heroes_preload,
            "+0x90": skins_preload,
            "+0xA8": maps_preload,
            "+0xC0": [PRELOAD_SHARED_ASSET],
        }]),
        json!([PROGRESSION, 24300, prog_24300]),
        json!([HERO_CATALOG, 24900, hero_24900]),
    ];
    if let Some(custom) = custom_23301 {
        server.push(json!([CUSTOM_GAMES, 23301, custom]));
    }
    server.extend([
        json!([MODE_RULES, 27202, {"+0x78": [], "+0x90": [], "+0xA8": [], "+0xC0": []}]),
        json!([LOBBY, 20814, JsonValue::Object(lobby_20814)]),
        json!([
            LOBBY,
            20806,
            JsonValue::Object(schema_msg(&schemas, LOBBY, 20806))
        ]),
        json!([LOBBY, 20813, JsonValue::Object(lobby_20813)]),
        json!([
            LOBBY,
            20821,
            JsonValue::Object(schema_msg(&schemas, LOBBY, 20821))
        ]),
        json!([ARCADE, 39802, JsonValue::Object(arcade_39802)]),
        json!([ARCADE, 39804, {"+0x78": arcade_busy(&arcade_cards_doc)}]),
        json!([CONFIG, 36600, config_36600]),
        json!([
            CONFIG,
            36603,
            JsonValue::Object(schema_msg(&schemas, CONFIG, 36603))
        ]),
        json!([CONFIG, 36602, {"+0x78": 1_700_000_000u64}]),
        json!([
            LOBBY,
            20805,
            JsonValue::Object(schema_msg(&schemas, LOBBY, 20805))
        ]),
        json!([RANKED, 36300, ranked_36300]),
    ]);
    server.extend(build_presence_messages());

    let corpus = json!({
        "format": 1,
        "description": "Clean-room synthesized 104319 lobby message templates derived from local schemas and catalogs.",
        "server": server,
    });

    Ok(vec![Output::json_compact(RETAIL_TEMPLATES, &corpus)])
}

fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let chunk = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            out.push(chunk | 0x80);
        } else {
            out.push(chunk);
            return out;
        }
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn pb_field_key(group: u64, field_id: u64) -> String {
    let mut buf = Vec::new();
    for (num, val) in [(1u64, PRESENCE_PROGRAM), (2, group), (3, field_id), (4, 0)] {
        buf.extend(varint(num << 3));
        buf.extend(varint(val));
    }
    hex_lower(&buf)
}

fn pb_bool_variant(flag: bool) -> String {
    hex_lower(&[0x10, u8::from(flag)])
}

fn pb_int_variant(val: u64) -> String {
    let mut buf = vec![0x18];
    buf.extend(varint(val));
    hex_lower(&buf)
}

fn pb_str_variant(text: &str) -> String {
    let raw = text.as_bytes();
    let mut buf = vec![0x2A];
    buf.extend(varint(raw.len() as u64));
    buf.extend_from_slice(raw);
    hex_lower(&buf)
}

fn pb_entity_variant(high: u64, low: u64) -> String {
    let mut inner = Vec::with_capacity(18);
    inner.push(0x09);
    inner.extend_from_slice(&high.to_le_bytes());
    inner.push(0x11);
    inner.extend_from_slice(&low.to_le_bytes());
    let mut buf = vec![0x4A];
    buf.extend(varint(inner.len() as u64));
    buf.extend_from_slice(&inner);
    hex_lower(&buf)
}

fn presence_field(group: u64, field_id: u64, value_hex: String) -> JsonValue {
    json!({
        "+0x0": 0,
        "+0x8": { "$bytes": pb_field_key(group, field_id) },
        "+0x30": { "$bytes": value_hex },
    })
}

fn build_presence_messages() -> Vec<JsonValue> {
    let now_us = 1_700_000_000u64 * 1_000_000;
    let account_record = json!({
        "+0x0": {"+0x0": RETAIL_ACCOUNT, "+0x8": ACCOUNT_HIGH},
        "+0x10": {"+0x0": 0, "+0x8": 0},
        "+0x20": [
            presence_field(1, 1, pb_str_variant("ExampleUser")),
            presence_field(1, 4, pb_str_variant(&format!("{REDACTED_NAME}#0001"))),
            presence_field(1, 7, pb_bool_variant(false)),
            presence_field(1, 11, pb_bool_variant(false)),
            presence_field(1, 12, pb_bool_variant(false)),
            presence_field(1, 6, pb_int_variant(now_us)),
        ],
    });
    let app_record = json!({
        "+0x0": {"+0x0": RETAIL_APP_ACCOUNT, "+0x8": GAME_ACCOUNT_HIGH},
        "+0x10": {"+0x0": 0, "+0x8": 0},
        "+0x20": [
            presence_field(2, 1, pb_bool_variant(true)),
            presence_field(2, 2, pb_bool_variant(false)),
            presence_field(2, 3, pb_int_variant(now_us)),
            presence_field(2, 5, pb_entity_variant(ACCOUNT_HIGH, RETAIL_ACCOUNT)),
        ],
    });
    let pro_record = json!({
        "+0x0": {"+0x0": RETAIL_PRO_ACCOUNT, "+0x8": GAME_ACCOUNT_HIGH},
        "+0x10": {"+0x0": 0, "+0x8": 0},
        "+0x20": [
            presence_field(2, 1, pb_bool_variant(true)),
            presence_field(2, 2, pb_bool_variant(false)),
            presence_field(2, 3, pb_int_variant(now_us)),
            presence_field(2, 5, pb_entity_variant(ACCOUNT_HIGH, RETAIL_ACCOUNT)),
        ],
    });
    vec![
        json!([FRIENDS, 27113, {"+0x78": [account_record]}]),
        json!([FRIENDS, 27113, {"+0x78": [app_record]}]),
        json!([FRIENDS, 27113, {"+0x78": [pro_record]}]),
    ]
}

fn default_value(field: &JsonValue) -> JsonValue {
    let typ = field.get("type").and_then(JsonValue::as_u64).unwrap_or(0);
    if field
        .get("array")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false)
    {
        return JsonValue::Array(Vec::new());
    }
    let count = field.get("count").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
    if count > 1 {
        let mut single_field = field.clone();
        if let Some(obj) = single_field.as_object_mut() {
            obj.insert("count".into(), json!(0));
            obj.insert("array".into(), json!(false));
        }
        let single = default_value(&single_field);
        return JsonValue::Array(vec![single; count]);
    }
    match typ {
        0 => json!(false),
        1..=9 => json!(0),
        10 | 11 => json!(0.0),
        12 | 13 => json!(""),
        14 => {
            let fields = field
                .get("fields")
                .and_then(JsonValue::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            JsonValue::Object(default_struct(fields))
        }
        15 => json!({"$bytes": ""}),
        _ => json!(0),
    }
}

fn default_struct(fields: &[JsonValue]) -> JsonMap<String, JsonValue> {
    let mut out = JsonMap::new();
    for f in fields {
        let off = f.get("off").and_then(JsonValue::as_u64).unwrap_or(0);
        out.insert(format!("+0x{off:X}"), default_value(f));
    }
    out
}

fn schema_msg(schemas: &JsonValue, crc: &str, msg_id: u32) -> JsonMap<String, JsonValue> {
    let Some(fields) = schemas
        .get(crc)
        .and_then(|p| p.get(msg_id.to_string()))
        .and_then(JsonValue::as_array)
    else {
        return JsonMap::new();
    };
    default_struct(fields)
}

fn field_by_off(arr_val: &JsonValue, off: u64) -> Option<&JsonValue> {
    field_by_off_slice(arr_val.as_array()?, off)
}

fn field_by_off_slice(fields: &[JsonValue], off: u64) -> Option<&JsonValue> {
    fields
        .iter()
        .find(|f| f.get("off").and_then(JsonValue::as_u64) == Some(off))
}

fn parse_guid(text: &str) -> Option<u64> {
    let s = text.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u64::from_str_radix(hex, 16).ok();
    }
    let (idx, kind) = s.split_once('.')?;
    let kind_num = u16::from_str_radix(kind, 16).ok()?;
    let idx_num = u64::from_str_radix(idx, 16).ok()?;
    Some(guid_from_parts(kind_num, idx_num))
}

fn collect_skin_themes_from_stu_object(obj: &Object, skins: &mut BTreeSet<u64>) {
    for (_, val) in &obj.fields {
        collect_skin_themes_from_stu_value(val, skins);
    }
}

fn collect_skin_themes_from_stu_value(val: &Value, skins: &mut BTreeSet<u64>) {
    match val {
        Value::Guid(g) if (*g >> 48) == 0x0A50 => {
            skins.insert(*g);
        }
        Value::Object(obj) => collect_skin_themes_from_stu_object(obj, skins),
        Value::Array(items) => {
            for item in items {
                collect_skin_themes_from_stu_value(item, skins);
            }
        }
        _ => {}
    }
}

fn collect_unlock_skin_themes(node: &JsonValue, skins: &mut BTreeSet<u64>) {
    match node {
        JsonValue::Array(items) => {
            for entry in items {
                collect_unlock_skin_themes(entry, skins);
            }
        }
        JsonValue::Object(map) => {
            if map.contains_key("GUID") || map.contains_key("SkinThemeGUID") {
                if let Some(theme) = map.get("SkinThemeGUID").and_then(JsonValue::as_str) {
                    if let Some(g) = parse_guid(theme) {
                        if (g >> 48) == 0x0A50 {
                            skins.insert(g);
                        }
                    }
                }
            } else {
                for value in map.values() {
                    if value.is_array() || value.is_object() {
                        collect_unlock_skin_themes(value, skins);
                    }
                }
            }
        }
        _ => {}
    }
}

fn playable_heroes(game_heroes: &JsonValue, extracted_heroes: &JsonValue) -> Vec<u64> {
    if let Some(map) = game_heroes.as_object() {
        let guids: BTreeSet<u64> = map.keys().filter_map(|k| parse_guid(k)).collect();
        if !guids.is_empty() {
            return guids.into_iter().collect();
        }
    }
    if let Some(map) = extracted_heroes.as_object() {
        let guids: BTreeSet<u64> = map
            .iter()
            .filter_map(|(k, item)| {
                if !item
                    .get("IsHero")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false)
                {
                    return None;
                }
                let raw = item.get("GUID").and_then(JsonValue::as_str).unwrap_or(k);
                parse_guid(raw)
            })
            .collect();
        return guids.into_iter().collect();
    }
    Vec::new()
}

fn all_heroes(extracted_heroes: &JsonValue, game_heroes: &JsonValue) -> Vec<u64> {
    let mut guids = BTreeSet::new();
    if let Some(map) = extracted_heroes.as_object() {
        for (key, item) in map {
            let raw = item.get("GUID").and_then(JsonValue::as_str).unwrap_or(key);
            if let Some(g) = parse_guid(raw) {
                if (g >> 48) == 0x02E0 {
                    guids.insert(g);
                }
            }
        }
    }
    if guids.is_empty() {
        guids.extend(playable_heroes(game_heroes, extracted_heroes));
    }
    guids.into_iter().collect()
}

fn preload_guids(
    install: &Install,
    extracted_heroes: &JsonValue,
    extracted_maps: &JsonValue,
    extracted_items: &JsonValue,
    game_heroes: &JsonValue,
) -> (Vec<u64>, Vec<u64>, Vec<u64>) {
    let heroes = all_heroes(extracted_heroes, game_heroes);
    let mut maps = BTreeSet::new();
    if let Some(map) = extracted_maps.as_object() {
        for key in map.keys() {
            if let Some(g) = parse_guid(key) {
                if (g >> 48) == 0x0790 {
                    maps.insert(g);
                }
            }
        }
    }
    let mut skins = BTreeSet::new();
    collect_unlock_skin_themes(extracted_items, &mut skins);
    let hero_guids = install.guids(HERO_TYPE);
    for (_guid, result) in install.stu_all(&hero_guids) {
        let Ok(asset) = result else {
            continue;
        };
        for inst in asset.instances.iter().flatten() {
            collect_skin_themes_from_stu_object(inst, &mut skins);
        }
    }
    (
        heroes,
        skins.into_iter().collect(),
        maps.into_iter().collect(),
    )
}

fn arcade_busy(arcade_cards_doc: &JsonValue) -> Vec<JsonValue> {
    let Some(map) = arcade_cards_doc.as_object() else {
        return Vec::new();
    };
    let sorted_keys: BTreeSet<&str> = map.keys().map(String::as_str).collect();
    sorted_keys
        .into_iter()
        .filter_map(|key| {
            let stripped = key
                .strip_prefix("0x")
                .or_else(|| key.strip_prefix("0X"))
                .unwrap_or(key);
            let idx = u64::from_str_radix(stripped, 16).ok()?;
            Some(json!({"+0x0": CARD_BASE | idx, "+0x8": 0.5}))
        })
        .collect()
}

fn ranked_rating_entry(role: u64) -> JsonValue {
    json!({
        "+0x0": role,
        "+0x8": 0.0,
        "+0x10": PC_PLATFORM,
        "+0x14": PC_POOL,
        "+0x18": 0,
        "+0x1A": 0,
        "+0x1C": 0,
        "+0x1E": 0,
        "+0x20": 0,
        "+0x22": 0,
        "+0x23": 0,
        "+0x28": [],
        "+0x40": false,
    })
}

fn ranked_card(card_id: u64, roles: &[u64]) -> JsonValue {
    let ratings: Vec<JsonValue> = roles.iter().map(|&r| ranked_rating_entry(r)).collect();
    json!({
        "+0x0": ratings,
        "+0x18": card_id,
        "+0x20": 0.0,
        "+0x28": 0,
        "+0x2C": false,
    })
}

fn ranked_season_entry(schemas: &JsonValue, spec: &SeasonSpec) -> Result<JsonValue> {
    let hist_schema = field_by_off(&schemas[RANKED]["36300"], 0x98)
        .and_then(|f| f.get("fields"))
        .and_then(JsonValue::as_array)
        .ok_or_else(|| asset_error("missing RANKED:36300 +0x98 schema"))?;
    let mut entry = default_struct(hist_schema);
    let tiers: Vec<JsonValue> = spec
        .tier_rewards
        .iter()
        .zip(SR_TIER_RANGES.iter())
        .map(|(&reward, &(lo, hi))| json!({"+0x0": [reward], "+0x18": lo, "+0x1C": hi}))
        .collect();
    entry.insert("+0x0".into(), JsonValue::Array(tiers));
    entry.insert("+0x18".into(), json!(spec.card_id));
    entry.insert("+0x20".into(), json!({"+0x0": spec.dates[0]}));
    entry.insert("+0x28".into(), json!({"+0x0": spec.dates[1]}));
    entry.insert("+0x30".into(), json!({"+0x0": spec.dates[2]}));
    entry.insert("+0x38".into(), json!({"+0x0": spec.dates[3]}));
    entry.insert("+0x40".into(), json!(spec.title));
    entry.insert("+0x48".into(), json!(spec.subtitle));
    entry.insert("+0x50".into(), json!(spec.placement_rewards));
    entry.insert("+0x68".into(), json!(spec.top500_rewards));
    entry.insert("+0xB8".into(), json!(spec.banner));
    entry.insert("+0xD8".into(), json!(spec.maps));
    entry.insert("+0xF0".into(), json!(spec.parent));
    entry.insert("+0xF8".into(), json!(spec.children));
    entry.insert("+0x110".into(), json!(spec.top500_min));
    entry.insert("+0x114".into(), json!(spec.placements));
    entry.insert("+0x118".into(), json!(spec.season));
    entry.insert("+0x11C".into(), json!(true));
    Ok(JsonValue::Object(entry))
}

fn build_ranked_state_from_specs(schemas: &JsonValue, specs: &[SeasonSpec]) -> Result<JsonValue> {
    let cards: Vec<JsonValue> = specs
        .iter()
        .filter(|s| s.running)
        .map(|s| ranked_card(s.card_id, &s.roles))
        .collect();
    let history: Vec<JsonValue> = specs
        .iter()
        .map(|s| ranked_season_entry(schemas, s))
        .collect::<Result<_>>()?;
    let running: Vec<JsonValue> = specs
        .iter()
        .filter(|s| s.running)
        .map(|s| {
            let duration_secs = if s.dates[1] > s.dates[0] {
                (s.dates[1] - s.dates[0]) as f64
            } else {
                0.0
            };
            json!({"+0x0": s.card_id, "+0x8": duration_secs, "+0xC": true})
        })
        .collect();
    let all_ids: Vec<u64> = specs.iter().map(|s| s.card_id).collect();
    let primary = specs
        .iter()
        .filter(|s| s.running)
        .max_by_key(|s| (s.season, s.card_id))
        .map(|s| s.card_id)
        .ok_or_else(|| asset_error("no running competitive season card derived from 0x0C7"))?;
    Ok(json!({
        "+0x78": primary,
        "+0x80": {"+0x0": cards},
        "+0x98": history,
        "+0xB0": running,
        "+0xC8": all_ids,
    }))
}

fn build_ranked_state(
    install: &Install,
    schemas: &JsonValue,
    arcade_cards_doc: &JsonValue,
    extracted_maps: &JsonValue,
) -> Result<JsonValue> {
    let specs = derive_season_specs(install, arcade_cards_doc, extracted_maps)?;
    build_ranked_state_from_specs(schemas, &specs)
}

fn store_price(unlock: &JsonValue, source: &str) -> u64 {
    let item_type = unlock.get("Type").and_then(JsonValue::as_str).unwrap_or("");
    let rarity = unlock
        .get("Rarity")
        .and_then(JsonValue::as_str)
        .unwrap_or("Common");
    let has_owl_cat = unlock
        .get("Categories")
        .and_then(JsonValue::as_array)
        .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some("OWL")));
    if source == "LevelUnlocks" {
        return 0;
    }
    if item_type == "WeaponSkin" {
        return 3000;
    }
    if unlock
        .get("EsportsTeam")
        .and_then(JsonValue::as_str)
        .is_some_and(|s| !s.is_empty())
        || has_owl_cat
    {
        return 100;
    }
    if source == "LootBoxesUnlocks" {
        if item_type == "Icon" {
            return 0;
        }
        return match rarity {
            "Common" => 25,
            "Rare" => 75,
            "Epic" => 250,
            "Legendary" => 1000,
            _ => 0,
        };
    }
    0
}

fn store_entry(
    guid: u64,
    unlock_level: u64,
    price: u64,
    starter: bool,
    lootbox_type: i64,
) -> JsonValue {
    json!({
        "+0x0": guid,
        "+0x8": 0,
        "+0x10": unlock_level,
        "+0x14": price,
        "+0x16": lootbox_type,
        "+0x17": starter,
    })
}

fn lootbox_type_id(entry: &JsonValue) -> Result<i64> {
    let Some(lb_type) = entry.get("LootBoxType").and_then(JsonValue::as_str) else {
        return Ok(-1);
    };
    if lb_type.is_empty() {
        return Ok(-1);
    }
    match lb_type {
        "Base" => Ok(0),
        "SummerGames" => Ok(1),
        "Halloween" => Ok(2),
        "Winter" => Ok(3),
        "LunarNewYear" => Ok(4),
        "Archives" => Ok(5),
        "Anniversary" => Ok(6),
        "Internal" => Ok(8),
        other => Err(asset_error(format!(
            "unknown LootBoxType {other:?} in LootBoxesUnlocks"
        ))),
    }
}

fn build_custom_games_maps(extracted_maps: &JsonValue) -> Result<Option<JsonValue>> {
    let Some(raw) = extracted_maps.as_object() else {
        return Err(asset_error("expected JSON object in extracted_maps.json"));
    };
    let mut by_key: HashMap<(String, Option<String>), u64> = HashMap::new();
    let mut practice_maps: BTreeSet<u64> = BTreeSet::new();
    for item in raw.values() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(map_guid) = obj.get("MapGUID").and_then(JsonValue::as_str) else {
            continue;
        };
        if !map_guid.contains('.') {
            continue;
        }
        let Some(modes) = obj.get("GameModes").and_then(JsonValue::as_array) else {
            continue;
        };
        if modes.is_empty() {
            continue;
        }
        let disabled = obj.get("State").and_then(JsonValue::as_str) == Some("Disabled");
        let has_celebration = obj
            .get("CelebrationVariants")
            .and_then(JsonValue::as_array)
            .is_some_and(|a| !a.is_empty());
        if disabled && !has_celebration {
            continue;
        }
        let name = obj.get("Name").and_then(JsonValue::as_str).unwrap_or("");
        if name.is_empty() || name.starts_with("Menu/") {
            continue;
        }
        let mode_guids: HashSet<String> = modes
            .iter()
            .filter_map(|m| {
                m.get("GUID")
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_ascii_uppercase)
            })
            .collect();
        if mode_guids.is_empty()
            || (mode_guids.len() == 1 && mode_guids.contains(TUTORIAL_MODE_GUID))
        {
            continue;
        }
        let Some(g) = parse_guid(map_guid) else {
            continue;
        };
        if (g >> 48) != 0x0800 {
            continue;
        }
        if mode_guids.contains(PRACTICE_RANGE_MODE_GUID) {
            practice_maps.insert(g);
        }
        let variant = obj
            .get("VariantName")
            .and_then(JsonValue::as_str)
            .map(str::to_owned);
        let key = (name.to_owned(), variant);
        by_key
            .entry(key)
            .and_modify(|prev| {
                if g < *prev {
                    *prev = g;
                }
            })
            .or_insert(g);
    }
    if by_key.is_empty() {
        return Err(asset_error(
            "extracted_maps.json produced no selectable custom-game maps",
        ));
    }
    let mut maps: Vec<u64> = by_key.into_values().collect();
    maps.sort_unstable();
    let practice: Vec<u64> = practice_maps.into_iter().collect();
    Ok(Some(json!({"+0x78": maps, "+0x90": practice})))
}

fn pick_default_unlock(candidates: &[(u64, String)]) -> u64 {
    // Prefer the first non-zero unlock GUID deterministically without branching
    // on localized display text.
    candidates
        .iter()
        .find(|(guid, _)| *guid != 0)
        .map_or(0, |(guid, _)| *guid)
}

fn build_hero_catalog(
    schemas: &JsonValue,
    game_heroes: &JsonValue,
    extracted_heroes: &JsonValue,
    extracted_items: &JsonValue,
) -> Result<JsonValue> {
    let mut msg = schema_msg(schemas, HERO_CATALOG, 24900);
    let heroes = playable_heroes(game_heroes, extracted_heroes);
    let mut hero_names: HashMap<u64, String> = HashMap::new();
    if let Some(map) = extracted_heroes.as_object() {
        for (key, item) in map {
            let Some(name) = item.get("Name").and_then(JsonValue::as_str) else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let raw = item.get("GUID").and_then(JsonValue::as_str).unwrap_or(key);
            if let Some(g) = parse_guid(raw) {
                hero_names.insert(g, name.to_owned());
            }
        }
    }

    let mut hero_records = Vec::new();
    let mut store_records = Vec::new();
    for hero in heroes {
        let groups = hero_names
            .get(&hero)
            .and_then(|name| extracted_items.get(name))
            .and_then(JsonValue::as_object);

        let mut defaults_guids: Vec<u64> = Vec::new();
        let mut by_type: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
        let mut store_entries: Vec<JsonValue> = Vec::new();
        let mut seen_store: HashSet<u64> = HashSet::new();

        if let Some(groups) = groups {
            if let Some(level_unlocks) = groups.get("LevelUnlocks").and_then(JsonValue::as_array) {
                for grp in level_unlocks {
                    let level = grp.get("Level").and_then(JsonValue::as_u64).unwrap_or(0);
                    if let Some(ulist) = grp.get("Unlocks").and_then(JsonValue::as_array) {
                        for u in ulist {
                            let Some(g) = u
                                .get("GUID")
                                .and_then(JsonValue::as_str)
                                .and_then(parse_guid)
                            else {
                                continue;
                            };
                            if (g >> 48) != 0x0250 {
                                continue;
                            }
                            if level == 0 {
                                if !defaults_guids.contains(&g) {
                                    defaults_guids.push(g);
                                }
                                let ty = u
                                    .get("Type")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("")
                                    .to_owned();
                                let name = u
                                    .get("Name")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("")
                                    .to_owned();
                                by_type.entry(ty).or_default().push((g, name));
                            }
                            if seen_store.insert(g) {
                                store_entries.push(store_entry(g, level, 0, level == 0, -1));
                            }
                        }
                    }
                }
            }
            for source in ["LootBoxesUnlocks", "OtherUnlocks", "UnknownUnlocks"] {
                let Some(entries) = groups.get(source).and_then(JsonValue::as_array) else {
                    continue;
                };
                for entry in entries {
                    let lb_type = if source == "LootBoxesUnlocks" {
                        lootbox_type_id(entry)?
                    } else {
                        -1
                    };
                    let ulist: Vec<&JsonValue> = match entry.get("Unlocks") {
                        Some(JsonValue::Array(arr)) => arr.iter().collect(),
                        Some(_) => Vec::new(),
                        None => vec![entry],
                    };
                    for u in ulist {
                        let Some(g) = u
                            .get("GUID")
                            .and_then(JsonValue::as_str)
                            .and_then(parse_guid)
                        else {
                            continue;
                        };
                        if (g >> 48) != 0x0250 {
                            continue;
                        }
                        if seen_store.insert(g) {
                            store_entries.push(store_entry(
                                g,
                                NO_UNLOCK_LEVEL,
                                store_price(u, source),
                                false,
                                lb_type,
                            ));
                        }
                    }
                }
            }
        }

        let default_skin =
            pick_default_unlock(by_type.get("Skin").map(Vec::as_slice).unwrap_or(&[]));
        let default_intro = pick_default_unlock(
            by_type
                .get("HighlightIntro")
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        );
        let default_pose =
            pick_default_unlock(by_type.get("VictoryPose").map(Vec::as_slice).unwrap_or(&[]));
        let default_weapon =
            pick_default_unlock(by_type.get("WeaponSkin").map(Vec::as_slice).unwrap_or(&[]));
        let default_voice =
            pick_default_unlock(by_type.get("VoiceLine").map(Vec::as_slice).unwrap_or(&[]));
        let default_emote =
            pick_default_unlock(by_type.get("Emote").map(Vec::as_slice).unwrap_or(&[]));

        defaults_guids.sort_unstable();
        let defaults_json: Vec<JsonValue> = defaults_guids
            .iter()
            .map(|&g| json!({"+0x0": g, "+0x8": true}))
            .collect();
        hero_records.push(json!({
            "+0x0": defaults_json,
            "+0x18": [],
            "+0x30": hero,
            "+0x38": default_skin,
            "+0x40": default_intro,
            "+0x48": default_pose,
            "+0x50": default_weapon,
            "+0x58": if !defaults_guids.is_empty() { json!([DEFAULT_SPRAY]) } else { json!([]) },
            "+0x70": if default_voice != 0 { json!([default_voice]) } else { json!([]) },
            "+0x88": if default_emote != 0 { json!([default_emote]) } else { json!([]) },
        }));
        store_records.push(json!({"+0x0": store_entries, "+0x18": hero}));
    }

    msg.insert("+0x78".into(), json!(1));
    msg.insert("+0x80".into(), JsonValue::Array(hero_records));
    msg.insert("+0x98".into(), JsonValue::Array(store_records));
    msg.insert("+0xB0".into(), json!([]));
    Ok(JsonValue::Object(msg))
}

fn build_progression(schemas: &JsonValue, extracted_general: &JsonValue) -> Result<JsonValue> {
    let mut prog = schema_msg(schemas, PROGRESSION, 24300);
    if prog.contains_key("+0x110") {
        prog.insert("+0x110".into(), json!(3000));
    }
    if prog.contains_key("+0x114") {
        prog.insert("+0x114".into(), json!(6000));
    }
    let Some(raw) = extracted_general.as_object() else {
        return Ok(JsonValue::Object(prog));
    };

    let mut default_account: Vec<u64> = Vec::new();
    let mut store_entries: Vec<JsonValue> = Vec::new();
    let mut seen_store: HashSet<u64> = HashSet::new();

    if let Some(additional) = raw.get("AdditionalUnlocks").and_then(JsonValue::as_array) {
        for grp in additional {
            let level = grp.get("Level").and_then(JsonValue::as_u64).unwrap_or(0);
            if let Some(ulist) = grp.get("Unlocks").and_then(JsonValue::as_array) {
                for u in ulist {
                    let Some(g) = u
                        .get("GUID")
                        .and_then(JsonValue::as_str)
                        .and_then(parse_guid)
                    else {
                        continue;
                    };
                    if (g >> 48) != 0x0250 {
                        continue;
                    }
                    if level == 0 && !default_account.contains(&g) {
                        default_account.push(g);
                    }
                    if seen_store.insert(g) {
                        store_entries.push(store_entry(g, level, 0, level == 0, -1));
                    }
                }
            }
        }
    }

    for source in ["LootBoxesUnlocks", "OtherUnlocks"] {
        let Some(entries) = raw.get(source).and_then(JsonValue::as_array) else {
            continue;
        };
        for entry in entries {
            let lb_type = if source == "LootBoxesUnlocks" {
                lootbox_type_id(entry)?
            } else {
                -1
            };
            let ulist: Vec<&JsonValue> = match entry.get("Unlocks") {
                Some(JsonValue::Array(arr)) => arr.iter().collect(),
                Some(_) => Vec::new(),
                None => vec![entry],
            };
            for u in ulist {
                let Some(g) = u
                    .get("GUID")
                    .and_then(JsonValue::as_str)
                    .and_then(parse_guid)
                else {
                    continue;
                };
                if (g >> 48) != 0x0250 {
                    continue;
                }
                if seen_store.insert(g) {
                    store_entries.push(store_entry(
                        g,
                        NO_UNLOCK_LEVEL,
                        store_price(u, source),
                        false,
                        lb_type,
                    ));
                }
            }
        }
    }

    default_account.sort_unstable();
    if let Some(inner) = prog.get_mut("+0x78").and_then(JsonValue::as_object_mut) {
        if inner.contains_key("+0x30") {
            let rows: Vec<JsonValue> = default_account
                .iter()
                .map(|&g| json!({"+0x0": g, "+0x8": true}))
                .collect();
            inner.insert("+0x30".into(), JsonValue::Array(rows));
        }
    }
    if let Some(inner) = prog.get_mut("+0xF8").and_then(JsonValue::as_object_mut) {
        if inner.contains_key("+0x0") {
            inner.insert("+0x0".into(), JsonValue::Array(store_entries));
        }
    }

    Ok(JsonValue::Object(prog))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranked_state_builds_from_arbitrary_derived_season_specs() {
        let schemas = json!({
            "2372A2E8": {
                "36300": [
                    { "type": 14, "off": 0x98, "count": -1, "array": true, "fields": [] }
                ]
            }
        });
        let specs = vec![SeasonSpec {
            card_id: CARD_BASE | 0x999,
            season: 41,
            parent: 0,
            children: Vec::new(),
            roles: vec![TANK, DAMAGE, SUPPORT],
            running: true,
            title: 0x1111,
            subtitle: 0x2222,
            banner: 0x3333,
            tier_rewards: vec![1, 2, 3],
            placement_rewards: vec![4],
            top500_rewards: vec![5],
            maps: vec![0x0800_0000_0000_00D4],
            dates: [10, 20, 30, 40],
            top500_min: 25,
            placements: 5,
        }];
        let ranked = build_ranked_state_from_specs(&schemas, &specs).unwrap();
        assert_eq!(ranked["+0x78"], json!(CARD_BASE | 0x999));
        assert_eq!(ranked["+0x98"][0]["+0x118"], json!(41));
        assert_eq!(
            ranked["+0x98"][0]["+0xD8"],
            json!([0x0800_0000_0000_00D4u64])
        );
        assert_eq!(ranked["+0xC8"], json!([CARD_BASE | 0x999]));
    }
}
