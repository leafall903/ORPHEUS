//! Pure-Rust bilingual game mode catalog (`data/game_modes_174.json`)
//! derived from CASC `0x0C5` (`STUGameMode`) assets.

use std::{collections::BTreeMap, path::Path};

use serde::Serialize;

use crate::{Install, Output, Result, asset_error, guid_hex};

pub const GAME_MODES: &str = "data/game_modes_174.json";

const GAMEMODE_TYPE: u16 = 0x0C5;
const STU_GAME_MODE: u32 = 0x39AB_401C;

#[derive(Serialize)]
struct GameModeEntry {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    en_name: Option<String>,
}

pub fn derive(install: &Install, _out: &Path) -> Result<Vec<Output>> {
    let guids = install.guids(GAMEMODE_TYPE);
    let mut modes = BTreeMap::new();
    for (guid, result) in install.stu_all(&guids) {
        let Ok(asset) = result else {
            continue;
        };
        let Some(root) = asset.instance(STU_GAME_MODE).or_else(|| asset.root()) else {
            continue;
        };
        let display = root.guid("m_displayName");
        if display == 0 {
            continue;
        }
        let localized = install.string(display);
        let en_name = install.english_string(display);
        let Some(name) = localized.or_else(|| en_name.clone()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        modes.insert(
            guid_hex(guid & 0x0FFF_FFFF_FFFF_FFFF),
            GameModeEntry {
                name,
                en_name: en_name.filter(|s| !s.is_empty()),
            },
        );
    }
    if modes.is_empty() {
        return Err(asset_error("no 0x0C5 game modes derived"));
    }
    Ok(vec![Output::json_typed(GAME_MODES, &modes)])
}
