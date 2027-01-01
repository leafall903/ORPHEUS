//! Workshop scripts from disk, in any language of the game.

use std::{collections::BTreeMap, fs, io, path::Path};

use orpheus_workshop::{ScriptName, ScriptNames, WorkshopProgram, parse_workshop};

/// Every language's Workshop words from the runtime pack's `data` directory.
pub(super) fn load_names(data: &Path) -> io::Result<ScriptNames> {
    let path = data.join("workshop_names_174.json");
    if !path.is_file() {
        orpheus_core::log_warn!(
            "workshop",
            "missing {}; only English scripts can be read",
            path.display()
        );
        return Ok(ScriptNames::default());
    }
    let names: BTreeMap<String, Vec<ScriptName>> = serde_json::from_slice(&fs::read(path)?)?;
    Ok(ScriptNames::new(names))
}

pub(super) fn read_script(path: &Path, names: &ScriptNames) -> io::Result<WorkshopProgram> {
    let source = fs::read_to_string(path)?;
    // Some editors mark a UTF-8 file with a leading byte order mark.
    let source = source.strip_prefix('\u{FEFF}').unwrap_or(&source);
    parse_workshop(&names.to_english(source))
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}
