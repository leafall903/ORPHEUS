//! Per-derivation incremental state (`derived_state.json`) and dependency-aware
//! dirty-set computation for 104319 runtime packs.

#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{DERIVATIONS, Result, asset_error};

include!(concat!(env!("OUT_DIR"), "/derivation_keys.rs"));

pub const DERIVED_STATE_FILE: &str = "derived_state.json";
pub const DERIVED_STATE_SCHEMA: &str = "orpheus-derived-state-v1";

/// Lookup the build-time 16-hex SHA-256 code key for a derivation name.
pub fn derivation_code_key(name: &str) -> &'static str {
    DERIVATION_CODE_KEYS
        .iter()
        .find(|&&(entry, _)| entry == name)
        .map(|&(_, key)| key)
        .unwrap_or("")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    pub sha256: String,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivationRecord {
    pub code_key: String,
    pub files: BTreeMap<String, FileRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedState {
    pub schema: String,
    pub build: String,
    pub build_config: String,
    pub locale: String,
    pub speech_locale: String,
    pub derivations_version: u32,
    pub derivations: BTreeMap<String, DerivationRecord>,
}

impl DerivedState {
    pub fn new(
        build: impl Into<String>,
        build_config: impl Into<String>,
        locale: impl Into<String>,
        speech_locale: impl Into<String>,
        derivations_version: u32,
        derivations: BTreeMap<String, DerivationRecord>,
    ) -> Self {
        Self {
            schema: DERIVED_STATE_SCHEMA.to_owned(),
            build: build.into(),
            build_config: build_config.into(),
            locale: locale.into(),
            speech_locale: speech_locale.into(),
            derivations_version,
            derivations,
        }
    }

    pub fn is_compatible(
        &self,
        build: &str,
        build_config: &str,
        locale: &str,
        speech_locale: &str,
        derivations_version: u32,
    ) -> bool {
        self.schema == DERIVED_STATE_SCHEMA
            && self.build == build
            && self.build_config == build_config
            && self.locale == locale
            && self.speech_locale == speech_locale
            && self.derivations_version == derivations_version
    }
}

/// Load `derived_state.json` if present and valid.
pub fn load(pack: &Path) -> Option<DerivedState> {
    let raw = fs::read_to_string(pack.join(DERIVED_STATE_FILE)).ok()?;
    let state: DerivedState = serde_json::from_str(&raw).ok()?;
    (state.schema == DERIVED_STATE_SCHEMA).then_some(state)
}

/// Atomically persist `derived_state.json` in `pack`.
pub fn save_atomic(pack: &Path, state: &DerivedState) -> Result<()> {
    fs::create_dir_all(pack)?;
    let mut bytes = serde_json::to_vec_pretty(state)
        .map_err(|e| asset_error(format!("serialize {DERIVED_STATE_FILE}: {e}")))?;
    bytes.push(b'\n');
    let target = pack.join(DERIVED_STATE_FILE);
    write_atomic_bytes(&target, &bytes)
}

/// Write `bytes` to `target` via a unique sibling temp file and rename.
pub fn write_atomic_bytes(target: &Path, bytes: &[u8]) -> Result<()> {
    let Some(parent) = target.parent() else {
        return Err(asset_error(format!(
            "target path has no parent directory: {}",
            target.display()
        )));
    };
    fs::create_dir_all(parent)?;
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "out".to_owned());
    let temp = parent.join(format!(
        ".{file_name}.tmp.{}.{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    if let Err(err) = fs::write(&temp, bytes) {
        drop(fs::remove_file(&temp));
        return Err(err.into());
    }
    if let Err(err) = rename_with_retry(&temp, target) {
        drop(fs::remove_file(&temp));
        return Err(err.into());
    }
    Ok(())
}

fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    for attempt in 0..5 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied && attempt < 4 => {
                std::thread::sleep(std::time::Duration::from_millis(15 * (attempt + 1)));
            }
            Err(err) => return Err(err),
        }
    }
    fs::rename(from, to)
}

/// Compute the subset of `requested` derivations that must be re-run because:
/// - there is no previous state or no record for the derivation,
/// - the derivation's own code key changed,
/// - any recorded output file is missing on disk or its length changed, or
/// - any upstream dependency in `d.deps` is dirty.
pub fn compute_dirty_derivations(
    pack: &Path,
    prev: Option<&DerivedState>,
    requested: &[&str],
) -> BTreeSet<&'static str> {
    let wanted: BTreeSet<&str> = requested.iter().copied().collect();
    let mut dirty: BTreeSet<&'static str> = BTreeSet::new();

    for derivation in DERIVATIONS {
        if !wanted.contains(derivation.name) {
            continue;
        }
        let dep_dirty = derivation.deps.iter().any(|dep| dirty.contains(dep));
        let needs_rebuild = if dep_dirty {
            true
        } else {
            let Some(prev_state) = prev else {
                dirty.insert(derivation.name);
                continue;
            };
            let Some(record) = prev_state.derivations.get(derivation.name) else {
                dirty.insert(derivation.name);
                continue;
            };
            let expected_key = derivation_code_key(derivation.name);
            if expected_key.is_empty() || record.code_key != expected_key {
                true
            } else {
                record.files.iter().any(|(rel, meta)| {
                    let path = pack.join(rel);
                    match fs::metadata(path) {
                        Ok(fs_meta) => !fs_meta.is_file() || fs_meta.len() != meta.len,
                        Err(_) => true,
                    }
                })
            }
        };
        if needs_rebuild {
            dirty.insert(derivation.name);
        }
    }

    dirty
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_clean_state(pack: &Path) -> DerivedState {
        let mut records = BTreeMap::new();
        for d in DERIVATIONS {
            let rel = format!("data/{}.json", d.name);
            let full = pack.join(&rel);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            let payload = format!("{{\"d\":\"{}\"}}\n", d.name);
            fs::write(&full, payload.as_bytes()).unwrap();
            let mut files = BTreeMap::new();
            files.insert(
                rel,
                FileRecord {
                    sha256: "deadbeef".to_owned(),
                    len: payload.len() as u64,
                },
            );
            records.insert(
                d.name.to_owned(),
                DerivationRecord {
                    code_key: derivation_code_key(d.name).to_owned(),
                    files,
                },
            );
        }
        DerivedState::new("1.74.0.0.104319", "cfg", "enUS", "enUS", 5, records)
    }

    #[test]
    fn clean_state_produces_empty_dirty_set() {
        let dir = tempfile::tempdir().unwrap();
        let state = make_clean_state(dir.path());
        let all: Vec<&str> = DERIVATIONS.iter().map(|d| d.name).collect();
        let dirty = compute_dirty_derivations(dir.path(), Some(&state), &all);
        assert!(dirty.is_empty(), "expected no dirty derivations: {dirty:?}");
    }

    #[test]
    fn mutating_leaf_derivation_only_dirties_itself() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = make_clean_state(dir.path());
        state.derivations.get_mut("enriched").unwrap().code_key = "0000000000000000".to_owned();
        let all: Vec<&str> = DERIVATIONS.iter().map(|d| d.name).collect();
        let dirty = compute_dirty_derivations(dir.path(), Some(&state), &all);
        let expected: BTreeSet<&str> = ["enriched"].into_iter().collect();
        assert_eq!(dirty, expected);
    }

    #[test]
    fn mutating_maps_cascades_to_exact_downstream_set() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = make_clean_state(dir.path());
        state.derivations.get_mut("maps").unwrap().code_key = "1111111111111111".to_owned();
        let all: Vec<&str> = DERIVATIONS.iter().map(|d| d.name).collect();
        let dirty = compute_dirty_derivations(dir.path(), Some(&state), &all);
        let expected: BTreeSet<&str> = [
            "maps",
            "collision",
            "graphs",
            "pve_voice",
            "npc_profiles",
            "movers",
            "enriched",
            "codecs",
        ]
        .into_iter()
        .collect();
        assert_eq!(dirty, expected);
    }

    #[test]
    fn deleting_or_truncating_output_file_dirties_owner_and_dependents() {
        let dir = tempfile::tempdir().unwrap();
        let state = make_clean_state(dir.path());
        fs::remove_file(dir.path().join("data/heroes.json")).unwrap();
        let all: Vec<&str> = DERIVATIONS.iter().map(|d| d.name).collect();
        let dirty = compute_dirty_derivations(dir.path(), Some(&state), &all);
        let expected: BTreeSet<&str> = [
            "heroes",
            "lobby_templates",
            "graphs",
            "pve_voice",
            "npc_profiles",
            "movers",
            "enriched",
            "codecs",
        ]
        .into_iter()
        .collect();
        assert_eq!(dirty, expected);

        // Restoring heroes and truncating modes only dirties modes.
        let payload = "{\"d\":\"heroes\"}\n";
        fs::write(dir.path().join("data/heroes.json"), payload).unwrap();
        fs::write(dir.path().join("data/modes.json"), "{}").unwrap();
        let dirty2 = compute_dirty_derivations(dir.path(), Some(&state), &all);
        let expected2: BTreeSet<&str> = ["modes"].into_iter().collect();
        assert_eq!(dirty2, expected2);
    }
}
