//! Computes per-derivation SHA-256 code keys (`$OUT_DIR/derivation_keys.rs`)
//! and the aggregate `ORPHEUS_DERIVATIONS_KEY` fingerprint over the derivation
//! library sources in `assets`, `casc`, and `stu`.
//!
//! Non-derivation files (`src/bin/**`, `cache.rs`, `progress.rs`, `parallel.rs`,
//! `pipeline.rs`, `state.rs`, `*_tests.rs`, `tests.rs`) are excluded so editing
//! CLI/progress/cache/tests does not invalidate cached runtime packs.

#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

const SHARED_CRATES: &[&str] = &["casc", "stu"];
const SHARED_CRATE_PARTS: &[&str] = &["Cargo.toml", "build.rs", "src", "data"];
const SHARED_ASSETS_FILES: &[&str] = &[
    "Cargo.toml",
    "build.rs",
    "src/lib.rs",
    "src/install.rs",
    "src/guid_names.rs",
];

const EXCLUDED_ASSETS_FILES: &[&str] = &[
    "src/cache.rs",
    "src/progress.rs",
    "src/parallel.rs",
    "src/pipeline.rs",
    "src/state.rs",
];

/// Exact per-derivation source mappings (relative to `rust/crates/assets/`).
const DERIVATION_SOURCES: &[(&str, &[&str])] = &[
    ("client", &["src/client.rs"]),
    ("resource_keys", &["src/resource_keys.rs"]),
    ("status_scripts", &["src/status_scripts.rs"]),
    ("lists", &["src/lists.rs"]),
    ("arcade_cards", &["src/arcade_cards.rs"]),
    ("heroes", &["src/heroes.rs"]),
    ("modes", &["src/modes.rs"]),
    ("workshop_names", &["src/workshop_names.rs"]),
    ("voice", &["src/voice.rs"]),
    (
        "lobby_templates",
        &[
            "src/lobby_templates.rs",
            "src/client.rs",
            "src/lists.rs",
            "src/heroes.rs",
            "src/arcade_cards.rs",
        ],
    ),
    (
        "maps",
        &[
            "src/maps",
            "src/prop_shapes.rs",
            "src/model.rs",
            "src/graphs/area_placements.rs",
            "src/graphs/mod.rs",
            "src/graphs/target_tags_sync.rs",
            "src/voice.rs",
        ],
    ),
    (
        "collision",
        &[
            "src/collision.rs",
            "src/prop_shapes.rs",
            "src/model.rs",
            "src/maps",
        ],
    ),
    ("navigation", &["src/navigation.rs"]),
    ("spawners", &["src/spawners.rs", "src/maps"]),
    ("queues", &["src/queues.rs", "src/lobby_templates.rs"]),
    ("junkenstein", &["src/junkenstein.rs"]),
    (
        "graphs",
        &[
            "src/graphs",
            "src/maps",
            "src/model.rs",
            "src/prop_shapes.rs",
            "src/possession.rs",
            "src/raycast_receivers.rs",
            "src/enriched/details.rs",
            "src/heroes.rs",
            "src/spawners.rs",
            "src/status_scripts.rs",
            "src/junkenstein.rs",
        ],
    ),
    ("pve_voice", &["src/pve_voice.rs", "src/voice.rs"]),
    ("npc_profiles", &["src/npc_profiles.rs"]),
    ("movers", &["src/movers.rs", "src/possession.rs"]),
    (
        "enriched",
        &["src/enriched", "src/model.rs", "src/prop_shapes.rs"],
    ),
    ("codecs", &["src/codecs.rs"]),
    ("game_params", &["src/game_params.rs"]),
];

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let crates = manifest.parent().expect("assets is in rust/crates/");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));

    // Watch all relevant directories and files reliably on Windows.
    let mut watched_files: BTreeSet<PathBuf> = BTreeSet::new();
    let mut shared_files: BTreeSet<PathBuf> = BTreeSet::new();
    for name in SHARED_CRATES {
        for part in SHARED_CRATE_PARTS {
            let path = crates.join(name).join(part);
            if path.exists() {
                watch_and_collect(&path, &mut shared_files);
            }
        }
    }
    for rel in SHARED_ASSETS_FILES {
        let path = manifest.join(rel);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
            shared_files.insert(path);
        }
    }
    watched_files.extend(shared_files.iter().cloned());

    // Hash shared base once.
    let shared_base = hash_files(crates, &shared_files);

    // Collect every derivation's source files and compute its 16-hex key.
    let mut covered_assets_rs: BTreeSet<PathBuf> = shared_files
        .iter()
        .filter(|p| p.starts_with(&manifest) && p.extension().is_some_and(|ext| ext == "rs"))
        .cloned()
        .collect();
    let mut per_derivation: BTreeMap<&'static str, String> = BTreeMap::new();

    for &(name, paths) in DERIVATION_SOURCES {
        let mut files: BTreeSet<PathBuf> = BTreeSet::new();
        for rel in paths {
            let path = manifest.join(rel);
            assert!(
                path.exists(),
                "assets/build.rs: mapped source {} for derivation {name:?} does not exist",
                path.display()
            );
            watch_and_collect(&path, &mut files);
        }
        // Exclude test files from derivation hashes.
        files.retain(|p| !is_excluded_source(&manifest, p));
        for file in &files {
            if file.extension().is_some_and(|ext| ext == "rs") {
                covered_assets_rs.insert(file.clone());
            }
        }
        watched_files.extend(files.iter().cloned());

        let mut hasher = Sha256::new();
        hasher.update(shared_base.as_slice());
        let deriv_hash = hash_files(crates, &files);
        hasher.update(deriv_hash.as_slice());
        let digest = hasher.finalize();
        let key = hex8(&digest);
        per_derivation.insert(name, key);
    }

    // Completeness check: every non-excluded `.rs` file under `assets/src/` must be mapped.
    let assets_src = manifest.join("src");
    println!("cargo:rerun-if-changed={}", assets_src.display());
    let mut all_assets_rs: BTreeSet<PathBuf> = BTreeSet::new();
    collect_files(&assets_src, &mut all_assets_rs);
    let mut unmapped = Vec::new();
    for file in all_assets_rs {
        if file.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        if is_excluded_source(&manifest, &file) {
            continue;
        }
        if !covered_assets_rs.contains(&file) {
            let rel = file
                .strip_prefix(&manifest)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");
            unmapped.push(rel);
        }
    }
    assert!(
        unmapped.is_empty(),
        "assets/build.rs: unmapped source file(s) under src/ (add to SHARED_ASSETS_FILES, EXCLUDED_ASSETS_FILES, or DERIVATION_SOURCES): {unmapped:?}"
    );

    // Aggregate ORPHEUS_DERIVATIONS_KEY over the sorted `(name, code_key)` table.
    let mut agg = Sha256::new();
    for (name, key) in &per_derivation {
        agg.update((name.len() as u64).to_le_bytes());
        agg.update(name.as_bytes());
        agg.update((key.len() as u64).to_le_bytes());
        agg.update(key.as_bytes());
    }
    let agg_digest = agg.finalize();
    let agg_key = hex8(&agg_digest);
    println!("cargo:rustc-env=ORPHEUS_DERIVATIONS_KEY={agg_key}");

    // Emit `$OUT_DIR/derivation_keys.rs` only when contents change to preserve incremental builds.
    let mut generated = String::from(
        "// Auto-generated by rust/crates/assets/build.rs.\npub const DERIVATION_CODE_KEYS: &[(&str, &str)] = &[\n",
    );
    for &(name, _) in DERIVATION_SOURCES {
        let key = &per_derivation[name];
        generated.push_str(&format!("    (\"{name}\", \"{key}\"),\n"));
    }
    generated.push_str("];\n");

    let target = out_dir.join("derivation_keys.rs");
    let unchanged = fs::read_to_string(&target).is_ok_and(|existing| existing == generated);
    if !unchanged {
        fs::write(&target, generated).expect("write derivation_keys.rs");
    }

    // Touch check: ensure deterministic rerun tracking for all watched files.
    if watched_files.is_empty() {
        println!("cargo:warning=no watched derivation files found");
    }
}

fn is_excluded_source(manifest: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(manifest) else {
        return false;
    };
    let norm = rel.to_string_lossy().replace('\\', "/");
    if norm.starts_with("src/bin/") {
        return true;
    }
    if EXCLUDED_ASSETS_FILES.contains(&norm.as_str()) {
        return true;
    }
    norm.ends_with("_tests.rs") || norm.ends_with("/tests.rs") || norm == "src/tests.rs"
}

fn watch_and_collect(path: &Path, files: &mut BTreeSet<PathBuf>) {
    println!("cargo:rerun-if-changed={}", path.display());
    if path.is_dir() {
        for entry in fs::read_dir(path).expect("source directory is readable") {
            watch_and_collect(&entry.expect("directory entry is readable").path(), files);
        }
    } else {
        files.insert(path.to_path_buf());
    }
}

fn collect_files(path: &Path, files: &mut BTreeSet<PathBuf>) {
    if path.is_dir() {
        for entry in fs::read_dir(path).expect("source directory is readable") {
            collect_files(&entry.expect("directory entry is readable").path(), files);
        }
    } else {
        files.insert(path.to_path_buf());
    }
}

fn hash_files(crates: &Path, files: &BTreeSet<PathBuf>) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for file in files {
        let relative = file
            .strip_prefix(crates)
            .expect("collected under rust/crates/");
        let normalized_name = relative.to_string_lossy().replace('\\', "/");
        let bytes = fs::read(file).expect("source file is readable");
        let bytes = String::from_utf8(bytes)
            .map(|text| text.replace("\r\n", "\n").into_bytes())
            .unwrap_or_else(|error| error.into_bytes());
        hasher.update((normalized_name.len() as u64).to_le_bytes());
        hasher.update(normalized_name.as_bytes());
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    hasher.finalize().into()
}

fn hex8(digest: &[u8]) -> String {
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
