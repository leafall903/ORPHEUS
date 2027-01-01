//! Bilingual game mode catalog loaded from `data/game_modes_174.json`.

use std::{collections::BTreeMap, fs, io, path::Path};

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct GameMode {
    pub name: String,
    #[serde(default)]
    pub en_name: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GameModeCatalog {
    by_guid: BTreeMap<u64, GameMode>,
}

fn parse_guid(text: &str) -> Option<u64> {
    let hex = text
        .trim()
        .strip_prefix("0x")
        .or_else(|| text.trim().strip_prefix("0X"))?;
    u64::from_str_radix(hex, 16).ok()
}

impl GameModeCatalog {
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        Self::from_json(&text)
    }

    pub fn from_json(text: &str) -> io::Result<Self> {
        let raw: BTreeMap<String, GameMode> = serde_json::from_str(text)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut by_guid = BTreeMap::new();
        for (key, mode) in raw {
            let guid = parse_guid(&key).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid mode GUID {key:?}"),
                )
            })?;
            if mode.name.trim().is_empty() {
                continue;
            }
            by_guid.insert(guid, mode);
        }
        Ok(Self { by_guid })
    }

    pub fn get(&self, mode_guid: u64) -> Option<&GameMode> {
        self.by_guid.get(&mode_guid)
    }

    pub fn by_mode_guid(&self, mode_guid: orpheus_core::ModeGuid) -> Option<&GameMode> {
        self.by_guid.get(&mode_guid.raw())
    }

    pub fn localized_name(
        &self,
        mode_guid: orpheus_core::ModeGuid,
    ) -> Option<orpheus_core::LocalizedText> {
        self.by_mode_guid(mode_guid)
            .map(|m| orpheus_core::LocalizedText::new(m.name.clone()))
    }

    pub fn display_name(&self, mode_guid: u64) -> Option<&str> {
        self.get(mode_guid).map(|m| m.name.as_str())
    }

    pub fn english_name(&self, mode_guid: u64) -> Option<&str> {
        let mode = self.get(mode_guid)?;
        mode.en_name.as_deref().or(Some(mode.name.as_str()))
    }

    pub fn len(&self) -> usize {
        self.by_guid.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_guid.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_bilingual_game_modes_by_guid() {
        let catalog = GameModeCatalog::from_json(
            r#"{
                "0x0230000000000016": { "name": "混合", "en_name": "Hybrid" },
                "0x0230000000000017": { "name": "Control" }
            }"#,
        )
        .unwrap();
        assert_eq!(catalog.len(), 2);
        assert_eq!(catalog.display_name(0x0230_0000_0000_0016), Some("混合"));
        assert_eq!(catalog.english_name(0x0230_0000_0000_0016), Some("Hybrid"));
        assert_eq!(catalog.english_name(0x0230_0000_0000_0017), Some("Control"));
        assert_eq!(catalog.display_name(0x0230_0000_0000_9999), None);
    }

    #[test]
    fn mode_lookup_by_typed_guid_is_locale_invariant() {
        let en = GameModeCatalog::from_json(
            r#"{ "0x0230000000000016": { "name": "Hybrid", "en_name": "Hybrid" } }"#,
        )
        .unwrap();
        let stress = GameModeCatalog::from_json(
            r#"{ "0x0230000000000016": { "name": "__LOCALE_STRESS_001__", "en_name": "__LOCALE_STRESS_002__" } }"#,
        )
        .unwrap();
        let guid = orpheus_core::ModeGuid::new(0x0230_0000_0000_0016);
        assert!(en.by_mode_guid(guid).is_some());
        assert!(stress.by_mode_guid(guid).is_some());
        assert_eq!(
            stress.localized_name(guid).unwrap().into_display_string(),
            "__LOCALE_STRESS_001__"
        );
    }
}
