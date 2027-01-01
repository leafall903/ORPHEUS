//! Headless T3a 32-hero automatic spatial property fuzzer (§9.3).
//!
//! Usage:
//!   `cargo xtask fuzz-spatial [--maps 0x0688,0x00D4] [--heroes tracer,doomfist] [--max-per-cat N] [--full] [--out DIR]`

#![forbid(unsafe_code)]

#[path = "fuzz_spatial/miner.rs"]
mod miner;
#[path = "fuzz_spatial/oracles.rs"]
mod oracles;
#[path = "fuzz_spatial/report.rs"]
mod report;
#[path = "fuzz_spatial/runner.rs"]
mod runner;

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use orpheus_sim::game_content::MapCatalog;
use orpheus_sim::map_environment::EnvironmentCatalog;
use orpheus_sim::scene_assets::SceneAssets;

use miner::{TARGET_MAPS, load_game_map, mine_map_hazards};
use oracles::cluster_hits;
use report::write_reports;
use runner::{FuzzConfig, FuzzStats, fuzz_mined_map};

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut map_filter: Option<Vec<String>> = None;
    let mut hero_filter: Option<Vec<String>> = None;
    let mut max_per_cat = 2usize;
    let mut full_angles = false;
    let mut out_dir = env::temp_dir().join("orpheus-fuzz-spatial");

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--maps" => {
                if let Some(v) = args.get(i + 1) {
                    map_filter = Some(v.split(',').map(|s| s.trim().to_owned()).collect());
                    i += 1;
                }
            }
            "--heroes" => {
                if let Some(v) = args.get(i + 1) {
                    hero_filter = Some(v.split(',').map(|s| s.trim().to_owned()).collect());
                    i += 1;
                }
            }
            "--max-per-cat" => {
                if let Some(v) = args.get(i + 1) {
                    max_per_cat = v
                        .parse::<usize>()
                        .map_err(|e| format!("invalid --max-per-cat '{v}': {e}"))?
                        .max(1);
                    i += 1;
                }
            }
            "--full" => full_angles = true,
            "--out" => {
                if let Some(v) = args.get(i + 1) {
                    out_dir = PathBuf::from(v);
                    i += 1;
                }
            }
            other => return Err(format!("unknown flag '{other}'")),
        }
        i += 1;
    }

    let runtime_dir = env::var_os("ORPHEUS_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| "ORPHEUS_RUNTIME_DIR is required".to_owned())?;
    let assets = SceneAssets::load(&runtime_dir)
        .map_err(|e| format!("SceneAssets::load({}): {e}", runtime_dir.display()))?;
    let map_catalog = MapCatalog::load(runtime_dir.join("data/game_maps_174.json"))
        .map_err(|e| format!("MapCatalog::load: {e}"))?;
    let env_catalog = EnvironmentCatalog::load(runtime_dir.join("data/map_environment_174.json"))
        .map_err(|e| format!("EnvironmentCatalog::load: {e}"))?;

    let selected: Vec<_> = TARGET_MAPS
        .iter()
        .copied()
        .filter(|spec| {
            map_filter.as_ref().is_none_or(|filters| {
                filters.iter().any(|f| {
                    spec.tag.eq_ignore_ascii_case(f)
                        || format!("0x{:016X}", spec.map_guid).eq_ignore_ascii_case(f)
                })
            })
        })
        .collect();
    if selected.is_empty() {
        return Err("no target maps matched --maps filter".to_owned());
    }

    let cfg = FuzzConfig {
        full_angles,
        hero_filter,
    };
    let mut mined_maps = Vec::new();
    let mut all_hits = Vec::new();
    let mut total_stats = FuzzStats::default();

    for spec in selected {
        let Some(map) = load_game_map(&map_catalog, spec) else {
            println!("Skip map {} (not present in MapCatalog)", spec.tag);
            continue;
        };
        println!("Mining hazards on map {} ...", spec.tag);
        let mined = mine_map_hazards(spec, map, &assets, &env_catalog, max_per_cat)?;
        println!(
            "  scanned {} samples -> {} anchors across 8 categories",
            mined.samples_scanned,
            mined.anchors.len()
        );
        let (hits, stats) = fuzz_mined_map(&mined, &assets, &cfg)?;
        println!(
            "  fuzzed {} heroes x {} anchors = {} runs ({} ticks, {:.2}s) -> {} alarm hits",
            stats.heroes_run,
            mined.anchors.len(),
            stats.total_runs,
            stats.total_ticks,
            stats.elapsed_secs,
            hits.len()
        );
        total_stats.maps_run += stats.maps_run;
        total_stats.heroes_run = total_stats.heroes_run.max(stats.heroes_run);
        total_stats.total_runs += stats.total_runs;
        total_stats.total_ticks += stats.total_ticks;
        total_stats.elapsed_secs += stats.elapsed_secs;
        all_hits.extend(hits);
        mined_maps.push(mined);
    }

    let clusters = cluster_hits(all_hits);
    write_reports(&out_dir, &mined_maps, &clusters, &total_stats)?;
    println!(
        "Done: {} clusters from {} runs ({:.2}s).",
        clusters.len(),
        total_stats.total_runs,
        total_stats.elapsed_secs
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            orpheus_core::log_warn!("fuzz_spatial", "{msg}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::miner::HazardCategory;
    use super::oracles::{AlarmHit, AlarmKind, ReproSeed, cluster_hits, evaluate_pred_diverge};

    fn seed(hero: &str, alarm: AlarmKind, root: &str, steps: usize) -> AlarmHit {
        AlarmHit {
            seed: ReproSeed {
                map_guid: "0x0800000000000688".to_owned(),
                mode_guid: "0x0C50000000000018".to_owned(),
                hero_guid: "0x0000000000000001".to_owned(),
                hero_name: hero.to_owned(),
                category: HazardCategory::UnbreakableRailing,
                start_position: [0.0, 0.0, 0.0],
                yaw: 0,
                pitch: 0,
                input_timeline: vec![(0, 1, 127); steps],
                alarm,
                root_cause: root.to_owned(),
                detail: "unit".to_owned(),
            },
        }
    }

    #[test]
    fn cluster_hits_groups_by_alarm_and_root_cause_and_keeps_minimal_seed() {
        let clusters = cluster_hits(vec![
            seed("Doomfist", AlarmKind::Tunnel, "railing_gap", 5),
            seed("Reaper", AlarmKind::Tunnel, "railing_gap", 2),
            seed("Mei", AlarmKind::Breakable, "ground_wave", 3),
        ]);
        assert_eq!(clusters.len(), 2);
        assert_eq!(clusters[0].alarm, AlarmKind::Tunnel);
        assert_eq!(clusters[0].unique_heroes.len(), 2);
        assert_eq!(clusters[0].minimal_seed.input_timeline.len(), 2);
        assert_eq!(clusters[1].alarm, AlarmKind::Breakable);
    }

    #[test]
    fn evaluate_pred_diverge_detects_threshold_exceeded() {
        let client = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let server_ok = [[0.0, 0.0, 0.0], [1.1, 0.0, 0.0]];
        let server_bad = [[0.0, 0.0, 0.0], [1.5, 0.0, 0.0]];
        assert_eq!(evaluate_pred_diverge(&client, &server_ok, 30.0), None);
        let peak = evaluate_pred_diverge(&client, &server_bad, 30.0).expect("divergence");
        assert!((peak - 50.0).abs() < 1e-6);
    }
}
