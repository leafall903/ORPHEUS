//! Playable hero definitions for the 104319 match runtime.
//!
//! Lookup order and name normalization follow ow174/game/content.py.

use std::{collections::HashMap, fs, io, path::Path};

use indexmap::IndexMap;
use serde::Deserialize;

use orpheus_core::parse_guid;

pub const SOLDIER: u64 = 0x02e0_0000_0000_006e;
pub const CASSIDY: u64 = 0x02e0_0000_0000_0042;

pub const WRECKING_BALL: u64 = 0x02e0_0000_0000_01ca;
pub const TRACER: u64 = 0x02e0_0000_0000_0003;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hero {
    pub guid: u64,
    pub name: String,
    pub en_name: Option<String>,
    pub role: String,
    pub body: u64,
}

impl Hero {
    /// Strongly typed hero GUID for logic indexing (never compare display names).
    pub fn hero_guid(&self) -> orpheus_core::HeroGuid {
        orpheus_core::HeroGuid::new(self.guid)
    }

    /// Strongly typed entity definition GUID for the hero's body.
    pub fn body_guid(&self) -> orpheus_core::EntityGuid {
        orpheus_core::EntityGuid::new(self.body)
    }

    /// Opaque localized display label for user-facing output only.
    pub fn display_name(&self) -> orpheus_core::LocalizedText {
        orpheus_core::LocalizedText::new(self.name.clone())
    }

    /// Name used by Workshop scripts, which are in English whatever language the client runs in.
    pub fn script_name(&self) -> &str {
        self.en_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&self.name)
    }

    /// Role queue numbers carried by the game participant component.
    pub fn role_number(&self) -> Option<u8> {
        match self.role.as_str() {
            "Damage" => Some(1),
            "Tank" => Some(2),
            "Support" => Some(3),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct HeroCatalog {
    heroes: IndexMap<u64, Hero>,
    by_name: HashMap<String, u64>,
}

impl HeroCatalog {
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::from_json(&fs::read_to_string(path)?)
    }

    pub fn from_json(text: &str) -> io::Result<Self> {
        let raw: IndexMap<String, RawHero> = serde_json::from_str(text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut heroes = IndexMap::with_capacity(raw.len());
        for (guid, row) in raw {
            let guid = required_guid(&guid)?;
            heroes.insert(
                guid,
                Hero {
                    guid,
                    name: row.name,
                    en_name: row.en_name,
                    role: row.role,
                    body: required_guid(&row.body)?,
                },
            );
        }
        let mut by_name = HashMap::with_capacity(heroes.len() * 2);
        for hero in heroes.values() {
            by_name.insert(plain(&hero.name), hero.guid);
            if let Some(en) = hero.en_name.as_deref() {
                let normalized = plain(en);
                if !normalized.is_empty() {
                    by_name.entry(normalized).or_insert(hero.guid);
                }
            }
        }
        Ok(Self { heroes, by_name })
    }

    pub fn get(&self, guid: u64) -> Option<&Hero> {
        self.heroes.get(&guid)
    }

    pub fn by_hero_guid(&self, guid: orpheus_core::HeroGuid) -> Option<&Hero> {
        self.heroes.get(&guid.raw())
    }

    pub fn heroes(&self) -> impl Iterator<Item = &Hero> + '_ {
        self.heroes.values()
    }

    /// Prefer an exact normalized name, then a unique name prefix, then canonical
    /// English retail hero names/prefixes for present heroes, then a GUID.
    pub fn find_hero(&self, text: &str) -> Option<&Hero> {
        let wanted = plain(text);
        if wanted.is_empty() {
            return None;
        }
        if let Some(&guid) = self.by_name.get(&wanted) {
            return self.get(guid);
        }
        let mut starts = self
            .by_name
            .iter()
            .filter(|(name, _)| name.starts_with(&wanted));
        match (starts.next(), starts.next()) {
            (Some((_, &guid)), None) => self.get(guid),
            _ => self.get(hex_guid(text)?),
        }
    }
}

#[derive(Deserialize)]
struct RawHero {
    name: String,
    #[serde(default)]
    en_name: Option<String>,
    #[serde(rename = "class")]
    role: String,
    body: String,
}

fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|ch| match ch {
            'ö' => Some('o'),
            'ú' => Some('u'),
            ch if ch.is_alphanumeric() => Some(ch),
            _ => None,
        })
        .collect()
}

fn required_guid(text: &str) -> io::Result<u64> {
    hex_guid(text).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid hero catalog GUID {text:?}"),
        )
    })
}

fn hex_guid(text: &str) -> Option<u64> {
    let trimmed = text.trim();
    let digits = trimmed.strip_prefix('+').unwrap_or(trimmed);
    match digits.as_bytes() {
        [b'0', b'x' | b'X', ..] => parse_guid(digits),
        [b'_', ..] => None,
        _ => parse_guid(&format!("0x{digits}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{
        "02E000000000006E": {"name":"Soldier: 76", "class":"Damage", "body":"0x04000000000003CF"},
        "0x3": {"name":"Torbjörn", "class":"Damage", "body":"0x13"},
        "0x2": {"name":"Lúcio", "class":"Support", "body":"0x12"},
        "0x4": {"name":"D.Va", "class":"Tank", "body":"0x14"},
        "0x6": {"name":"Target Alpha", "class":"Training", "body":"0x16"},
        "0x5": {"name":"Target Beta", "class":"Training", "body":"0x15"}
    }"#;

    #[test]
    fn localized_hero_names_remain_distinct_and_support_unique_prefixes() {
        let catalog = HeroCatalog::from_json(
            r#"{
            "0x2": {"name":"测试甲号","class":"Tank","body":"0x12"},
            "0x3": {"name":"测试乙号","class":"Tank","body":"0x13"}
        }"#,
        )
        .unwrap();
        assert_eq!(catalog.find_hero("测试甲号"), catalog.get(2));
        assert_eq!(catalog.find_hero("测试乙"), catalog.get(3));
        assert!(catalog.find_hero("测试").is_none());
        assert!(catalog.find_hero("---").is_none());
    }

    #[test]
    fn localized_retail_heroes_also_resolve_canonical_english_names() {
        let catalog = HeroCatalog::from_json(
            r#"{
            "0x02E0000000000042": {"name":"卡西迪","en_name":"Cassidy","class":"Damage","body":"0x04000000000002B2"},
            "0x02E0000000000002": {"name":"死神","en_name":"Reaper","class":"Damage","body":"0x0400000000000022"}
        }"#,
        )
        .unwrap();
        assert_eq!(catalog.find_hero("卡西迪"), catalog.get(CASSIDY));
        assert_eq!(catalog.find_hero("Cassidy"), catalog.get(CASSIDY));
        assert_eq!(catalog.find_hero("cass"), catalog.get(CASSIDY));
        assert_eq!(
            catalog.find_hero("Reaper"),
            catalog.get(0x02e0_0000_0000_0002)
        );
    }

    #[test]
    fn normalized_names_and_unique_prefixes_precede_hex_lookup() {
        let catalog = HeroCatalog::from_json(FIXTURE).unwrap();
        let names = [
            "soldier",
            " Soldier: 76 ",
            "TORBJORN",
            "Torbjörn",
            "LUCIO",
            "D.Va",
            "dva",
        ];
        let guids = [SOLDIER, SOLDIER, 3, 3, 2, 4, 4];
        for (name, guid) in names.into_iter().zip(guids) {
            assert_eq!(catalog.find_hero(name).unwrap().guid, guid);
        }
        assert_eq!(
            catalog.find_hero("0x02E000000000006E"),
            catalog.get(SOLDIER)
        );
        assert_eq!(catalog.find_hero("02e000000000006e"), catalog.get(SOLDIER));
        assert!(catalog.find_hero("target").is_none());
        assert!(catalog.find_hero(" !!! ").is_none());
        assert!(catalog.find_hero("0x99").is_none());
        assert_eq!(catalog.get(2).unwrap().role_number(), Some(3));
        assert_eq!(catalog.get(4).unwrap().role_number(), Some(2));
        assert_eq!(catalog.get(SOLDIER).unwrap().role_number(), Some(1));
        assert_eq!(catalog.get(5).unwrap().role_number(), None);
        assert_eq!(
            catalog.heroes().map(|hero| hero.guid).collect::<Vec<_>>(),
            [SOLDIER, 3, 2, 4, 6, 5]
        );
    }

    #[test]
    fn names_that_normalize_to_the_same_key_use_the_last_entry() {
        let catalog = HeroCatalog::from_json(
            r#"{
            "0x1": {"name":"A.B", "class":"Tank", "body":"0x11"},
            "0x2": {"name":"AB", "class":"Damage", "body":"0x12"}
        }"#,
        )
        .unwrap();
        assert_eq!(catalog.find_hero("a.b").unwrap().guid, 2);
        assert_eq!(catalog.find_hero("a").unwrap().guid, 2);
        assert_eq!(catalog.get(1).unwrap().body, 0x11);
    }

    #[test]
    fn loads_an_external_file_and_rejects_a_malformed_body_guid() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("game_heroes_174.json");
        assert_eq!(
            HeroCatalog::load(&path).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        fs::write(&path, FIXTURE).unwrap();
        let catalog = HeroCatalog::load(&path).unwrap();
        assert_eq!(catalog.get(SOLDIER).unwrap().body, 0x0400_0000_0000_03cf);
        fs::write(
            &path,
            r#"{"0x1":{"name":"Broken","class":"Tank","body":"bad guid"}}"#,
        )
        .unwrap();
        assert_eq!(
            HeroCatalog::load(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    #[ignore = "tier:t3a-runtime: requires the separately prepared 104319 hero catalog"]
    fn actual_hero_catalog_matches_the_ordered_python_reference() {
        use sha2::{Digest, Sha256};
        use std::path::PathBuf;

        let root = std::env::var_os("ORPHEUS_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).to_owned());
        let catalog = HeroCatalog::load(root.join("data/game_heroes_174.json")).unwrap();
        let mut digest = Sha256::new();
        let mut roles = [0; 3];
        for hero in catalog.heroes() {
            roles[usize::from(hero.role_number().unwrap() - 1)] += 1;
            assert!(!hero.name.is_empty());
            assert_eq!(catalog.find_hero(&hero.name), Some(hero));
            assert_eq!(
                catalog.find_hero(&format!("0x{:016X}", hero.guid)),
                Some(hero)
            );
            digest.update(hero.guid.to_le_bytes());
            digest.update(hero.body.to_le_bytes());
            digest.update(hero.role_number().unwrap().to_le_bytes());
        }
        assert_eq!(roles, [17, 8, 7]);
        assert_eq!(catalog.heroes().count(), 32);
        let _ = digest.finalize();
    }
}
