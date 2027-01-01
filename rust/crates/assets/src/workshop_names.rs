//! The words of a Workshop script in every language of the install and in English
//! (`data/workshop_names_174.json`).
//!
//! The client exports a script in its own language. The names come from the client's Workshop
//! catalogue (`0x054`) and from its heroes, maps and game modes. The few words the catalogue does
//! not list, such as `rule`, are found through their English text.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::Path,
};

use orpheus_casc::{Game, Storage};
use orpheus_stu::{Asset, Object, Value};
use serde::Serialize;

use crate::{Install, Output, Result, asset_error, install::read_strings};

pub const WORKSHOP_NAMES: &str = "data/workshop_names_174.json";

const ENGLISH: &str = "enUS";

const GENERIC_SETTINGS_TYPE: u16 = 0x054;
const STRING_TYPE: u16 = 0x07C;
const HERO_TYPE: u16 = 0x075;
const MAP_HEADER_TYPE: u16 = 0x09F;
const GAMEMODE_TYPE: u16 = 0x0C5;

const STU_WORKSHOP_VALUES: u32 = 0xA21A_7043;
const STU_WORKSHOP_ACTIONS: u32 = 0xB85A_66BB;
const DISPLAY_NAME: u32 = 0x5DB9_1CE2;
const VALUE_PARAMETERS: u32 = 0xCF17_DD30;
const ACTION_PARAMETERS: u32 = 0xBC2A_8DA3;

/// The words that open a block or a list, and the settings the server shows.
const BLOCK_WORDS: &[&str] = &[
    "settings",
    "variables",
    "global",
    "player",
    "subroutines",
    "disabled",
    "rule",
    "event",
    "conditions",
    "actions",
    "Mode Name",
    "Description",
];

/// Events, their filters and the ways to wait.
const EVENT_WORDS: &[&str] = &[
    "Ongoing - Global",
    "Ongoing - Each Player",
    "Player Earned Elimination",
    "Player Dealt Final Blow",
    "Player Dealt Damage",
    "Player Took Damage",
    "Player Died",
    "Player Dealt Healing",
    "Player Received Healing",
    "Player Joined Match",
    "Player Left Match",
    "Player Dealt Knockback",
    "Player Received Knockback",
    "Subroutine",
    "All",
    "Team 1",
    "Team 2",
    "Ignore Condition",
    "Abort When False",
    "Restart When True",
];

/// Colors, which other screens word their own way.
const COLORS: &[&str] = &[
    "White",
    "Yellow",
    "Green",
    "Purple",
    "Red",
    "Blue",
    "Aqua",
    "Orange",
    "Sky Blue",
    "Turquoise",
    "Lime Green",
    "Black",
    "Gray",
    "Violet",
    "Rose",
];

/// How a script uses a word; it tells two meanings of one localized word apart.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
enum Use {
    /// Opens a block or a list: `rule`, `actions`.
    Block,
    /// Takes arguments: `Health(...)`.
    Call,
    /// Stands alone: `Event Player`, `Team 1`.
    Plain,
}

#[derive(Debug, Serialize)]
struct WorkshopName {
    name: String,
    english: String,
    r#use: Use,
}

/// The texts a script can use, in the order in which their meanings are preferred.
#[derive(Default)]
struct Words {
    seen: BTreeSet<(u64, Use)>,
    listed: BTreeSet<String>,
    words: Vec<(u64, String, Use)>,
}

impl Words {
    fn add(&mut self, install: &Install, text: u64, used: Use) {
        let Some(english) = install.english_string(text) else {
            return;
        };
        let english = english.trim();
        if !english.is_empty() && self.seen.insert((text, used)) {
            self.listed.insert(english.to_owned());
            self.words.push((text, english.to_owned(), used));
        }
    }

    /// Every English word, also those no language translates.
    fn english(&self) -> Vec<WorkshopName> {
        let mut seen = BTreeSet::new();
        self.words
            .iter()
            .filter(|(_, english, used)| seen.insert((english, *used)))
            .map(|(_, english, used)| WorkshopName {
                name: english.clone(),
                english: english.clone(),
                r#use: *used,
            })
            .collect()
    }

    /// The words that `texts`, the strings of one language, word differently from English.
    fn localized(&self, texts: &HashMap<u64, String>) -> Vec<WorkshopName> {
        let mut seen = BTreeSet::new();
        // The words the language takes over from English.
        let mut same = HashSet::new();
        let mut names = Vec::new();
        for (text, english, used) in &self.words {
            let Some(name) = texts.get(text).map(|name| name.trim()) else {
                continue;
            };
            if name == english {
                same.insert(name);
            } else if !name.is_empty() && seen.insert((name, english, *used)) {
                names.push((name, english, *used));
            }
        }
        // The German client gives two actions one name, the English name of the first.
        names.retain(|(name, ..)| !same.contains(name));
        names
            .into_iter()
            .map(|(name, english, used)| WorkshopName {
                name: name.to_owned(),
                english: english.clone(),
                r#use: used,
            })
            .collect()
    }
}

pub fn derive(install: &Install, _out: &Path) -> Result<Vec<Output>> {
    let words = script_words(install)?;
    let texts: Vec<u64> = words.words.iter().map(|(text, ..)| *text).collect();
    let casc = |error| asset_error(format!("{}: {error}", install.root().display()));
    let storage = Storage::open(install.root()).map_err(casc)?;
    let (locales, _) = Game::available_locales(&storage).map_err(casc)?;
    let mut languages = BTreeMap::from([(ENGLISH.to_owned(), words.english())]);
    for locale in locales.into_iter().filter(|locale| locale != ENGLISH) {
        let game =
            Game::open_locales(install.root(), &locale, install.speech_locale()).map_err(casc)?;
        let names = words.localized(&read_strings(&game, &texts));
        if !names.is_empty() {
            languages.insert(locale, names);
        }
    }
    Ok(vec![Output::json_typed(WORKSHOP_NAMES, &languages)])
}

fn script_words(install: &Install) -> Result<Words> {
    let mut words = Words::default();
    let mut catalogues = 0;
    for (_, asset) in install.stu_all(&install.guids(GENERIC_SETTINGS_TYPE)) {
        let Ok(asset) = asset else {
            continue;
        };
        let Some(root) = asset.root() else {
            continue;
        };
        if matches!(root.class, STU_WORKSHOP_VALUES | STU_WORKSHOP_ACTIONS) {
            catalogues += 1;
            // Values and actions before the choices of their arguments.
            for choices in [false, true] {
                catalogue_words(install, &asset, root, choices, &mut words);
            }
        }
    }
    if catalogues != 2 {
        return Err(asset_error(format!(
            "expected the Workshop's two catalogues, found {catalogues}"
        )));
    }
    // Other screens word a choice their own way; the catalogue's wording is the script's.
    let listed = words.listed.clone();
    for text in install.guids(STRING_TYPE) {
        let Some(english) = install.english_string(text) else {
            continue;
        };
        if BLOCK_WORDS.contains(&english.as_str()) {
            words.add(install, text, Use::Block);
        } else if EVENT_WORDS.contains(&english.as_str())
            || (COLORS.contains(&english.as_str()) && !listed.contains(&english))
        {
            words.add(install, text, Use::Plain);
        }
    }
    for (kind, field) in [
        (HERO_TYPE, "m_0EDCE350"),
        (MAP_HEADER_TYPE, "m_displayName"),
        (GAMEMODE_TYPE, "m_displayName"),
    ] {
        for (_, asset) in install.stu_all(&install.guids(kind)) {
            if let Some(text) = asset
                .ok()
                .and_then(|asset| asset.root().map(|root| root.guid(field)))
            {
                words.add(install, text, Use::Plain);
            }
        }
    }
    Ok(words)
}

fn field(object: &Object, hash: u32) -> Option<&Value> {
    let mut fields = object.fields.iter();
    fields
        .find(|(field, _)| *field == hash)
        .map(|(_, value)| value)
}

/// The named entries of one catalogue: its values and actions, or their arguments' choices.
fn catalogue_words(
    install: &Install,
    asset: &Asset,
    entry: &Object,
    choices: bool,
    words: &mut Words,
) {
    for (_, value) in &entry.fields {
        let Value::Array(items) = value else {
            continue;
        };
        for item in items.iter().filter_map(|item| asset.resolve(item)) {
            let text = match field(item, DISPLAY_NAME) {
                Some(Value::Guid(text)) => *text,
                _ => 0,
            };
            // Only values and actions have a parameter list, possibly an empty one.
            let arguments = field(item, VALUE_PARAMETERS)
                .or_else(|| field(item, ACTION_PARAMETERS))
                .map(|list| matches!(list, Value::Array(list) if !list.is_empty()));
            if text != 0 && arguments.is_none() == choices {
                let used = if arguments == Some(true) {
                    Use::Call
                } else {
                    Use::Plain
                };
                words.add(install, text, used);
            }
            if arguments.is_none() {
                catalogue_words(install, asset, item, choices, words);
            }
        }
    }
}
