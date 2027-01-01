//! CLI entrypoint for deriving Overwatch 1.74.0.0.104319 runtime files in pure Rust:
//!
//! ```text
//! orpheus_derive <overwatch-install> <output-dir> [--only name1,name2,...] [--full] [--threads <N>] [--aux-wheel <dir>] [--aux-models <dir>] [--aux-map-roots <dir>]
//! ```

#![forbid(unsafe_code)]

use std::{env, path::PathBuf, process::ExitCode, time::Instant};

use orpheus_assets::{
    Install, TerminalProgress, build_incremental_with_progress, build_selected, cache, client,
    enriched, locate_client_program, maps, model, parallel,
    state::{self, DerivedState},
    write_output,
};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("orpheus_derive: {message}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let usage = "usage: orpheus_derive <install> <output-dir> [--only name1,name2,...] [--full] [--threads <N>] [--aux-wheel <dir>] [--aux-models <dir>] [--aux-map-roots <dir>]";
    let Some(install) = args.next().map(PathBuf::from) else {
        return Err(usage.into());
    };
    let Some(output) = args.next().map(PathBuf::from) else {
        return Err(usage.into());
    };
    let mut only: Option<Vec<String>> = None;
    let mut full = false;
    let mut aux_wheel: Option<PathBuf> = None;
    let mut aux_models: Option<PathBuf> = None;
    let mut aux_map_roots: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        if arg == "--only" {
            let value = args
                .next()
                .ok_or_else(|| "--only requires a comma-separated derivation list".to_owned())?;
            only = Some(
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect(),
            );
        } else if arg == "--full" || arg == "--force" {
            full = true;
        } else if arg == "--threads" {
            let raw = args
                .next()
                .ok_or_else(|| "--threads requires a positive integer".to_owned())?;
            let count: usize = raw
                .parse()
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| format!("invalid --threads value: {raw}"))?;
            parallel::set_threads(count);
        } else if arg == "--aux-wheel" {
            let dir = args
                .next()
                .ok_or_else(|| "--aux-wheel requires a directory".to_owned())?;
            aux_wheel = Some(PathBuf::from(dir));
        } else if arg == "--aux-models" {
            let dir = args
                .next()
                .ok_or_else(|| "--aux-models requires a directory".to_owned())?;
            aux_models = Some(PathBuf::from(dir));
        } else if arg == "--aux-map-roots" {
            let dir = args
                .next()
                .ok_or_else(|| "--aux-map-roots requires a directory".to_owned())?;
            aux_map_roots = Some(PathBuf::from(dir));
        } else {
            return Err(format!("unexpected argument: {arg}"));
        }
    }

    if aux_wheel.is_none() && aux_models.is_none() && aux_map_roots.is_none() {
        if let Some(ref names) = only {
            if names.len() == 1 && names[0] == "client" {
                let program = locate_client_program(&install);
                let outputs =
                    client::derive_from_program(&program).map_err(|error| error.to_string())?;
                for item in &outputs {
                    write_output(&output, item).map_err(|error| error.to_string())?;
                }
                return Ok(());
            }
        }
    }

    let started = Instant::now();
    let opened = Install::open_any_locale(&install).map_err(|error| error.to_string())?;
    match only {
        Some(ref names) => {
            if !names.is_empty() {
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                build_selected(&opened, &output, &refs).map_err(|error| error.to_string())?;
            }
        }
        None if aux_wheel.is_none() && aux_models.is_none() && aux_map_roots.is_none() => {
            let (version, build_config) =
                cache::read_build_identity(&install).map_err(|error| error.to_string())?;
            let prev_state = if full {
                None
            } else {
                state::load(&output).filter(|s| {
                    s.is_compatible(
                        &version,
                        &build_config,
                        opened.locale(),
                        opened.speech_locale(),
                        cache::DERIVATIONS_VERSION,
                    )
                })
            };
            let progress = TerminalProgress::stderr();
            let summary = build_incremental_with_progress(
                &opened,
                &output,
                prev_state.as_ref(),
                full || prev_state.is_none(),
                &progress,
            )
            .map_err(|error| error.to_string())?;
            let new_state = DerivedState::new(
                &version,
                &build_config,
                opened.locale(),
                opened.speech_locale(),
                cache::DERIVATIONS_VERSION,
                summary.derivation_records,
            );
            state::save_atomic(&output, &new_state).map_err(|error| error.to_string())?;
            let stamp = cache::format_stamp(
                &version,
                &build_config,
                opened.locale(),
                opened.speech_locale(),
            );
            state::write_atomic_bytes(&output.join(cache::STAMP), stamp.as_bytes())
                .map_err(|error| error.to_string())?;
            let elapsed = started.elapsed().as_secs_f64();
            let msg = format!(
                "updated {}/{} derivations ({} cached, {} threads) in {elapsed:.2}s",
                summary.updated_derivations.len(),
                summary.total_derivations,
                summary.reused_derivations.len(),
                parallel::configured_threads(),
            );
            progress.finish(&msg);
            eprintln!("orpheus_derive: {msg}");
        }
        None => {}
    }

    if let Some(wheel_dir) = aux_wheel {
        for item in enriched::derive_wheel_assets(&opened).map_err(|error| error.to_string())? {
            write_output(&wheel_dir, &item).map_err(|error| error.to_string())?;
        }
    }
    if let Some(models_dir) = aux_models {
        for item in model::derive_stock_models(&opened).map_err(|error| error.to_string())? {
            write_output(&models_dir, &item).map_err(|error| error.to_string())?;
        }
    }
    if let Some(roots_dir) = aux_map_roots {
        let item = maps::derive_map_graph_roots(&opened).map_err(|error| error.to_string())?;
        write_output(&roots_dir, &item).map_err(|error| error.to_string())?;
    }
    Ok(())
}
