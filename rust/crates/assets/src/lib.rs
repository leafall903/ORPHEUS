//! Pure-Rust Overwatch 1.74.0.0.104319 runtime asset derivations and cache manager.
//!
//! Each derivation reads assets directly through [`Install`] (`orpheus-casc` +
//! `orpheus-stu` + PE `.rdata`) and emits runtime pack files in ORPHEUS's exact
//! pack layout. [`diff`] compares derived outputs against an existing prepared
//! runtime pack oracle (JSON by value, binary by exact bytes).

#![forbid(unsafe_code)]

pub mod arcade_cards;
pub mod cache;
pub mod client;
pub mod codecs;
pub mod collision;
pub mod enriched;
pub mod game_params;
pub mod graphs;
pub mod guid_names;
pub mod heroes;
mod install;
pub mod junkenstein;
pub mod lists;
pub mod lobby_templates;
pub mod maps;
pub mod model;
pub mod modes;
pub mod movers;
pub mod navigation;
pub mod npc_profiles;
pub mod parallel;
pub mod pipeline;
mod possession;
pub mod progress;
pub mod prop_shapes;
pub mod pve_voice;
pub mod queues;
pub mod raycast_receivers;
pub mod resource_keys;
pub mod spawners;
pub mod state;
pub mod status_scripts;
pub mod voice;
pub mod workshop_names;

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};

pub use install::{
    Install, detect_preferred_locales, guid_from_parts, guid_hex, guid_name, guid_type,
    install_root, locate_client_program,
};
pub use pipeline::BuildSummary;
pub use progress::{
    NoopProgress, ProgressEvent, ProgressSink, RenderMode, StageProgress, TerminalProgress,
};

/// Scoped context passed to derivations that report fine-grained sub-item progress.
#[derive(Clone, Copy)]
pub struct ProgressCtx<'a> {
    pub step_index: usize,
    pub total_steps: usize,
    pub step_name: &'static str,
    pub sink: &'a dyn ProgressSink,
}

impl<'a> ProgressCtx<'a> {
    pub fn report(&self, sub_done: usize, sub_total: usize, detail: impl Into<String>) {
        self.sink.on_progress(ProgressEvent {
            step_index: self.step_index,
            total_steps: self.total_steps,
            step_name: self.step_name,
            sub_done,
            sub_total,
            detail: detail.into(),
        });
    }
}

/// One derived file: its relative path inside the runtime pack and its bytes.
pub struct Output {
    pub path: String,
    pub bytes: Vec<u8>,
}

impl Output {
    pub fn json(path: impl Into<String>, value: &serde_json::Value) -> Self {
        let mut bytes = serde_json::to_vec_pretty(value).expect("JSON values serialize");
        bytes.push(b'\n');
        Self {
            path: path.into(),
            bytes,
        }
    }

    pub fn json_typed<T: serde::Serialize>(path: impl Into<String>, value: &T) -> Self {
        let mut bytes = serde_json::to_vec_pretty(value).expect("typed JSON values serialize");
        bytes.push(b'\n');
        Self {
            path: path.into(),
            bytes,
        }
    }

    pub fn json_compact<T: serde::Serialize>(path: impl Into<String>, value: &T) -> Self {
        let bytes = serde_json::to_vec(value).expect("typed JSON values serialize");
        Self {
            path: path.into(),
            bytes,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Asset(String),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(reason) => f.write_str(reason),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn asset_error(reason: impl Into<String>) -> Error {
    Error::Asset(reason.into())
}

/// One step in the dependency-ordered derivation pipeline.
pub struct Derivation {
    pub name: &'static str,
    pub deps: &'static [&'static str],
    pub derive: fn(&Install, &Path) -> Result<Vec<Output>>,
}

/// Registered derivations in topological dependency order.
pub const DERIVATIONS: &[Derivation] = &[
    Derivation {
        name: "client",
        deps: &[],
        derive: client::derive,
    },
    Derivation {
        name: "resource_keys",
        deps: &[],
        derive: resource_keys::derive,
    },
    Derivation {
        name: "status_scripts",
        deps: &[],
        derive: status_scripts::derive,
    },
    Derivation {
        name: "lists",
        deps: &[],
        derive: lists::derive,
    },
    Derivation {
        name: "arcade_cards",
        deps: &[],
        derive: arcade_cards::derive,
    },
    Derivation {
        name: "heroes",
        deps: &[],
        derive: heroes::derive,
    },
    Derivation {
        name: "modes",
        deps: &[],
        derive: modes::derive,
    },
    Derivation {
        name: "workshop_names",
        deps: &[],
        derive: workshop_names::derive,
    },
    Derivation {
        name: "voice",
        deps: &[],
        derive: voice::derive,
    },
    Derivation {
        name: "lobby_templates",
        deps: &["client", "lists", "heroes", "arcade_cards"],
        derive: lobby_templates::derive,
    },
    Derivation {
        name: "maps",
        deps: &[],
        derive: maps::derive,
    },
    Derivation {
        name: "collision",
        deps: &["maps"],
        derive: collision::derive,
    },
    Derivation {
        name: "navigation",
        deps: &[],
        derive: navigation::derive,
    },
    Derivation {
        name: "spawners",
        deps: &[],
        derive: spawners::derive,
    },
    Derivation {
        name: "queues",
        deps: &[],
        derive: queues::derive,
    },
    Derivation {
        name: "junkenstein",
        deps: &[],
        derive: junkenstein::derive,
    },
    Derivation {
        name: "graphs",
        deps: &[
            "heroes",
            "maps",
            "spawners",
            "status_scripts",
            "junkenstein",
        ],
        derive: graphs::derive,
    },
    Derivation {
        name: "pve_voice",
        deps: &["graphs"],
        derive: pve_voice::derive,
    },
    Derivation {
        name: "npc_profiles",
        deps: &["graphs", "junkenstein"],
        derive: npc_profiles::derive,
    },
    Derivation {
        name: "movers",
        deps: &["heroes", "spawners", "graphs", "junkenstein"],
        derive: movers::derive,
    },
    Derivation {
        name: "enriched",
        deps: &["movers"],
        derive: enriched::derive,
    },
    Derivation {
        name: "codecs",
        deps: &["graphs"],
        derive: codecs::derive,
    },
    Derivation {
        name: "game_params",
        deps: &[],
        derive: game_params::derive,
    },
];

pub const OUTPUTS: &str = "outputs.txt";
pub const MANIFEST: &str = "manifest.json";

/// Run every registered derivation in parallel DAG order, write its outputs
/// under `out`, and emit `manifest.json` (`orpheus-runtime-copy-v1`) covering
/// every written payload.
pub fn build(install: &Install, out: &Path) -> Result<Vec<PathBuf>> {
    build_with_progress(install, out, &NoopProgress)
}

/// Run every registered derivation in parallel DAG order with live progress
/// reporting to `sink`, write outputs under `out`, and emit `manifest.json`.
pub fn build_with_progress(
    install: &Install,
    out: &Path,
    sink: &dyn ProgressSink,
) -> Result<Vec<PathBuf>> {
    let names: Vec<&str> = DERIVATIONS.iter().map(|d| d.name).collect();
    let summary = pipeline::execute_incremental(install, out, &names, None, true, true, sink)?;
    Ok(summary.written)
}

/// Incrementally update `out` using `prev_state`, running only derivations whose
/// code key changed, whose recorded outputs are missing/truncated, or whose
/// upstream dependencies are dirty.
pub fn build_incremental_with_progress(
    install: &Install,
    out: &Path,
    prev_state: Option<&state::DerivedState>,
    force_full: bool,
    sink: &dyn ProgressSink,
) -> Result<BuildSummary> {
    let names: Vec<&str> = DERIVATIONS.iter().map(|d| d.name).collect();
    pipeline::execute_incremental(install, out, &names, prev_state, force_full, true, sink)
}

/// Run only the named derivations in parallel dependency order and write their outputs under `out`.
pub fn build_selected(install: &Install, out: &Path, names: &[&str]) -> Result<Vec<PathBuf>> {
    let summary =
        pipeline::execute_incremental(install, out, names, None, true, false, &NoopProgress)?;
    Ok(summary.written)
}

pub fn write_output(out: &Path, output: &Output) -> Result<PathBuf> {
    let path = out.join(&output.path);
    state::write_atomic_bytes(&path, &output.bytes)?;
    Ok(path)
}

#[derive(Debug, PartialEq)]
pub enum Difference {
    Same,
    Missing,
    Differs(String),
}

/// Compare a derived output with the oracle file in `pack`: JSON/gzip-JSON by
/// value, everything else by exact bytes.
pub fn diff(output: &Output, pack: &Path) -> Result<Difference> {
    let oracle = match fs::read(pack.join(&output.path)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Difference::Missing),
        Err(error) => return Err(error.into()),
    };
    let decode = |bytes: &[u8]| -> Result<Option<serde_json::Value>> {
        let text = if output.path.ends_with(".json.gz") {
            let mut text = Vec::new();
            io::Read::read_to_end(&mut flate2::read::GzDecoder::new(bytes), &mut text)?;
            text
        } else if output.path.ends_with(".json") {
            bytes.to_vec()
        } else {
            return Ok(None);
        };
        serde_json::from_slice(&text)
            .map(Some)
            .map_err(|error| asset_error(format!("{}: {error}", output.path)))
    };
    Ok(match (decode(&output.bytes)?, decode(&oracle)?) {
        (Some(derived), Some(oracle)) => match first_difference(&derived, &oracle, "") {
            None => Difference::Same,
            Some(path) => Difference::Differs(path),
        },
        _ if output.bytes == oracle => Difference::Same,
        _ => Difference::Differs("bytes".into()),
    })
}

/// The first JSON path where two values differ.
pub fn first_difference(a: &serde_json::Value, b: &serde_json::Value, at: &str) -> Option<String> {
    use serde_json::Value::{Array, Object};
    match (a, b) {
        (Object(a), Object(b)) => {
            for (key, value) in a {
                let path = format!("{at}.{key}");
                match b.get(key) {
                    None => return Some(format!("{path} (only derived)")),
                    Some(other) => {
                        if let Some(found) = first_difference(value, other, &path) {
                            return Some(found);
                        }
                    }
                }
            }
            b.keys()
                .find(|key| !a.contains_key(*key))
                .map(|key| format!("{at}.{key} (only in the pack)"))
        }
        (Array(a), Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{at} (length {} vs {})", a.len(), b.len()));
            }
            a.iter()
                .zip(b)
                .enumerate()
                .find_map(|(index, (a, b))| first_difference(a, b, &format!("{at}[{index}]")))
        }
        _ if numbers_equal(a, b) || a == b => None,
        _ => Some(format!("{at} ({a} vs {b})")),
    }
}

fn numbers_equal(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn derivations_dag_is_topological_unique_and_hashed() {
        let mut seen = std::collections::BTreeSet::new();
        for d in DERIVATIONS {
            assert!(seen.insert(d.name), "duplicate derivation {}", d.name);
            let key = state::derivation_code_key(d.name);
            assert_eq!(key.len(), 16, "derivation {} missing 16-hex key", d.name);
            for dep in d.deps {
                assert!(
                    seen.contains(dep),
                    "derivation {} depends on {dep} which is not listed earlier",
                    d.name
                );
            }
        }
    }

    #[test]
    fn diff_compares_json_by_value_and_binary_by_bytes() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("data")).unwrap();
        fs::write(
            dir.path().join("data/sample.json"),
            r#"{"a":1.0,"b":[2,3]}"#,
        )
        .unwrap();
        let same = Output::json("data/sample.json", &json!({"b": [2, 3], "a": 1}));
        assert_eq!(diff(&same, dir.path()).unwrap(), Difference::Same);

        let changed = Output::json("data/sample.json", &json!({"a": 2, "b": [2, 3]}));
        assert!(matches!(
            diff(&changed, dir.path()).unwrap(),
            Difference::Differs(path) if path.starts_with(".a ")
        ));

        fs::write(dir.path().join("data/key.bin"), [1u8, 2, 3]).unwrap();
        let bin_same = Output {
            path: "data/key.bin".into(),
            bytes: vec![1, 2, 3],
        };
        let bin_diff = Output {
            path: "data/key.bin".into(),
            bytes: vec![1, 2, 4],
        };
        assert_eq!(diff(&bin_same, dir.path()).unwrap(), Difference::Same);
        assert_eq!(
            diff(&bin_diff, dir.path()).unwrap(),
            Difference::Differs("bytes".into())
        );
    }
}
