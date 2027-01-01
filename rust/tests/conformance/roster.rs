//! Centralized runtime-roster hero GUID resolver for conformance tests.
//!
//! Resolves hero GUIDs from `ORPHEUS_RUNTIME_DIR/data/game_heroes_174.json` when
//! available, falling back to this single canonical table only so offline
//! headless compilation and unit checks work without a local game install.

use std::{collections::BTreeMap, sync::OnceLock};

fn canonical_table() -> &'static BTreeMap<String, u64> {
    static TABLE: OnceLock<BTreeMap<String, u64>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut map = BTreeMap::new();
        for (slug, guid) in [
            ("reaper", 0x02E0_0000_0000_0002),
            ("tracer", 0x02E0_0000_0000_0003),
            ("mercy", 0x02E0_0000_0000_0004),
            ("hanzo", 0x02E0_0000_0000_0005),
            ("torbjorn", 0x02E0_0000_0000_0006),
            ("reinhardt", 0x02E0_0000_0000_0007),
            ("pharah", 0x02E0_0000_0000_0008),
            ("winston", 0x02E0_0000_0000_0009),
            ("widowmaker", 0x02E0_0000_0000_000A),
            ("bastion", 0x02E0_0000_0000_0015),
            ("symmetra", 0x02E0_0000_0000_0016),
            ("zenyatta", 0x02E0_0000_0000_0020),
            ("genji", 0x02E0_0000_0000_0029),
            ("roadhog", 0x02E0_0000_0000_0040),
            ("cassidy", 0x02E0_0000_0000_0042),
            ("junkrat", 0x02E0_0000_0000_0065),
            ("zarya", 0x02E0_0000_0000_0068),
            ("soldier", 0x02E0_0000_0000_006E),
            ("lucio", 0x02E0_0000_0000_0079),
            ("dva", 0x02E0_0000_0000_007A),
            ("mei", 0x02E0_0000_0000_00DD),
            ("sombra", 0x02E0_0000_0000_012E),
            ("doomfist", 0x02E0_0000_0000_012F),
            ("ana", 0x02E0_0000_0000_013B),
            ("orisa", 0x02E0_0000_0000_013E),
            ("brigitte", 0x02E0_0000_0000_0195),
            ("moira", 0x02E0_0000_0000_01A2),
            ("wrecking_ball", 0x02E0_0000_0000_01CA),
            ("ashe", 0x02E0_0000_0000_0200),
            ("echo", 0x02E0_0000_0000_0206),
            ("baptiste", 0x02E0_0000_0000_0221),
            ("sigma", 0x02E0_0000_0000_023B),
        ] {
            map.insert(slug.to_owned(), guid);
        }
        if let Some(runtime) = std::env::var_os("ORPHEUS_RUNTIME_DIR") {
            let path = std::path::Path::new(&runtime).join("data/game_heroes_174.json");
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(obj) = doc.as_object() {
                        for (guid_str, entry) in obj {
                            if let (Some(guid), Some(name)) = (
                                orpheus_core::parse_guid(guid_str),
                                entry
                                    .get("en_name")
                                    .or_else(|| entry.get("name"))
                                    .and_then(serde_json::Value::as_str),
                            ) {
                                let normalized = name
                                    .to_ascii_lowercase()
                                    .replace(['.', ':'], "")
                                    .replace(' ', "_");
                                map.entry(normalized).or_insert(guid);
                            }
                        }
                    }
                }
            }
        }
        map
    })
}

pub fn hero_guid(id: &str) -> u64 {
    let key = id.trim().to_ascii_lowercase();
    *canonical_table()
        .get(&key)
        .unwrap_or_else(|| panic!("unknown conformance hero roster id: {id:?}"))
}

#[cfg(test)]
pub fn hero_guid_hex(id: &str) -> String {
    format!("0x{:016X}", hero_guid(id))
}
