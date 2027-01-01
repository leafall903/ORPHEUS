//! Unified developer & CI task runner for ORPHEUS (`cargo xtask ...`).
//!
//! Subcommands:
//! - `cargo xtask test fast [crate]`
//! - `cargo xtask test t0`
//! - `cargo xtask test t1`
//! - `cargo xtask test t2`
//! - `cargo xtask test t3a [filter]`
//! - `cargo xtask test t3b`
//! - `cargo xtask test t4 <suite> [--only ID]`
//! - `cargo xtask test pre-merge`
//! - `cargo xtask gen-anchors`
//! - `cargo xtask gen-v2-catalog`
//! - `cargo xtask gen-o5-table`
//! - `cargo xtask fuzz-spatial [--maps ...] [--heroes ...] [--out DIR]`

#![forbid(unsafe_code)]

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            orpheus_core::log_warn!("xtask", "{msg}");
            ExitCode::from(1)
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("rust/xtask lives two levels below repo root")
        .to_path_buf()
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        print_help();
        return Ok(());
    };
    match cmd {
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        "test" => run_test(&args[1..]),
        "gen-anchors" => run_generator("anchors"),
        "gen-v2-catalog" => run_generator("v2-catalog"),
        "gen-o5-table" => run_generator("o5-table"),
        "fuzz-spatial" => run_fuzz_spatial(&args[1..]),
        other => Err(format!("unknown xtask command '{other}'; run with --help")),
    }
}

fn print_help() {
    println!(
        "ORPHEUS xtask runner\n\
         \n\
         USAGE:\n\
         \tcargo xtask test fast [crate]\n\
         \tcargo xtask test t0\n\
         \tcargo xtask test t1\n\
         \tcargo xtask test t2\n\
         \tcargo xtask test t3a [filter]\n\
         \tcargo xtask test t3b\n\
         \tcargo xtask test t4 <suite> [--only ID]\n\
         \tcargo xtask test pre-merge\n\
         \tcargo xtask gen-anchors\n\
         \tcargo xtask gen-v2-catalog\n\
         \tcargo xtask gen-o5-table\n\
         \tcargo xtask fuzz-spatial [--maps ...] [--heroes ...] [--out DIR] [--max-per-cat N] [--full]"
    );
}

fn cargo_cmd(root: &Path, args: &[&str], envs: &[(&str, &str)]) -> Result<(), String> {
    let started = Instant::now();
    let mut cmd = Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()));
    cmd.current_dir(root).args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    println!("> cargo {}", args.join(" "));
    let status = cmd
        .status()
        .map_err(|err| format!("failed to spawn cargo {}: {err}", args.join(" ")))?;
    let elapsed = started.elapsed().as_secs_f64();
    if !status.success() {
        return Err(format!(
            "cargo {} exited with {status} after {elapsed:.2}s",
            args.join(" ")
        ));
    }
    println!("  ok ({elapsed:.2}s)");
    Ok(())
}

fn resolve_runtime_dir() -> Result<String, String> {
    if let Ok(val) = env::var("ORPHEUS_RUNTIME_DIR") {
        if !val.trim().is_empty() {
            return Ok(val);
        }
    }
    if let Ok(local) = env::var("LOCALAPPDATA") {
        for cand in ["runtime-104319-fresh", "runtime-104319"] {
            let p = PathBuf::from(&local).join("ORPHEUS").join(cand);
            if p.join("data/game_maps_174.json").is_file() {
                return Ok(p.to_string_lossy().into_owned());
            }
        }
    }
    Err("ORPHEUS_RUNTIME_DIR is not set and no default runtime-104319 directory was found".into())
}

fn resolve_game_dir() -> Result<String, String> {
    if let Ok(val) = env::var("ORPHEUS_GAME_DIR") {
        if !val.trim().is_empty() {
            return Ok(val);
        }
    }
    if let Ok(local) = env::var("LOCALAPPDATA") {
        let hint = PathBuf::from(local).join("ORPHEUS").join("game_path.txt");
        if let Ok(raw) = std::fs::read_to_string(&hint) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && Path::new(trimmed).exists() {
                return Ok(trimmed.to_owned());
            }
        }
    }
    Err(
        "ORPHEUS_GAME_DIR is not set and %LOCALAPPDATA%\\ORPHEUS\\game_path.txt was not found"
            .into(),
    )
}

fn run_test(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("missing test tier (fast|t0|t1|t2|t3a|t3b|t4|pre-merge)".into());
    };
    match sub {
        "fast" => {
            let pkg = args.get(1).map_or("orpheus-sim", String::as_str);
            let pkg_full = if pkg.starts_with("orpheus") || pkg == "xtask" {
                pkg.to_owned()
            } else {
                format!("orpheus-{pkg}")
            };
            cargo_cmd(&root, &["test", "-p", &pkg_full, "--lib"], &[])
        }
        "t0" => {
            cargo_cmd(&root, &["fmt", "--all", "--", "--check"], &[])?;
            cargo_cmd(&root, &["test", "--test", "code_quality_gates"], &[])?;
            cargo_cmd(
                &root,
                &[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
                &[],
            )?;
            cargo_cmd(
                &root,
                &[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--features",
                    "inspector,lua-mods",
                    "--",
                    "-D",
                    "warnings",
                ],
                &[],
            )
        }
        "t1" => cargo_cmd(&root, &["test", "--workspace", "--lib"], &[]),
        "t2" => {
            cargo_cmd(&root, &["test", "--test", "conformance"], &[])?;
            cargo_cmd(&root, &["test", "--test", "cli_unified"], &[])?;
            cargo_cmd(&root, &["test", "--test", "protocol"], &[])?;
            cargo_cmd(&root, &["test", "--test", "runtime_preflight"], &[])
        }
        "t3a" => {
            let runtime = resolve_runtime_dir()?;
            let envs = [("ORPHEUS_RUNTIME_DIR", runtime.as_str())];
            let filter = args.get(1).map(String::as_str);
            let started = Instant::now();
            let crates = [
                "orpheus-statescript",
                "orpheus-sim",
                "orpheus-lobby",
                "orpheus-physics",
                "orpheus-content",
                "orpheus-bnet",
                "orpheus-wire",
            ];
            for pkg in crates {
                let mut cmd_args = vec!["test", "--release", "-p", pkg, "--lib", "--", "--ignored"];
                if let Some(f) = filter {
                    cmd_args.push(f);
                }
                cargo_cmd(&root, &cmd_args, &envs)?;
            }
            println!(
                "T3a total elapsed: {:.2}s (runtime={runtime})",
                started.elapsed().as_secs_f64()
            );
            Ok(())
        }
        "t3b" => {
            let game = resolve_game_dir()?;
            let runtime = resolve_runtime_dir()?;
            let envs = [
                ("ORPHEUS_GAME_DIR", game.as_str()),
                ("ORPHEUS_RUNTIME_DIR", runtime.as_str()),
            ];
            cargo_cmd(
                &root,
                &[
                    "test",
                    "--release",
                    "-p",
                    "orpheus-assets",
                    "--test",
                    "live_104319",
                    "--",
                    "--ignored",
                ],
                &envs,
            )
        }
        "t4" => {
            let Some(suite) = args.get(1) else {
                return Err(
                    "usage: cargo xtask test t4 <suite> [--only ID] [--export-trace [DIR]]".into(),
                );
            };
            let runtime = resolve_runtime_dir()?;
            let game = resolve_game_dir()?;
            println!("Ensuring up-to-date playtest orpheus.exe before T4 live run...");
            cargo_cmd(
                &root,
                &[
                    "build",
                    "--profile",
                    "playtest",
                    "--features",
                    "inspector,lua-mods",
                    "--bin",
                    "orpheus",
                ],
                &[],
            )?;
            let mut envs = vec![
                ("ORPHEUS_RUNTIME_DIR", runtime.clone()),
                ("ORPHEUS_GAME_DIR", game),
            ];
            if let Some(pos) = args.iter().position(|a| a == "--only") {
                if let Some(id) = args.get(pos + 1) {
                    envs.push(("ORPHEUS_CONFORMANCE_ONLY", id.clone()));
                }
            }
            if let Some(pos) = args.iter().position(|a| a == "--export-trace") {
                let trace_dir = args
                    .get(pos + 1)
                    .filter(|next| !next.starts_with("--"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| root.join("fixtures/conformance/golden_traces"));
                envs.push((
                    "ORPHEUS_EXPORT_GOLDEN_TRACE_DIR",
                    trace_dir.display().to_string(),
                ));
            }
            let env_refs: Vec<(&str, &str)> = envs.iter().map(|(k, v)| (*k, v.as_str())).collect();
            cargo_cmd(
                &root,
                &[
                    "test",
                    "--release",
                    "--test",
                    "conformance",
                    suite,
                    "--",
                    "--ignored",
                ],
                &env_refs,
            )
        }
        "pre-merge" => {
            run_test(&["t0".to_owned()])?;
            run_test(&["t1".to_owned()])?;
            run_test(&["t2".to_owned()])?;
            run_test(&["t3a".to_owned()])
        }
        other => Err(format!(
            "unknown test tier '{other}'; expected fast|t0|t1|t2|t3a|t3b|t4|pre-merge"
        )),
    }
}

fn run_generator(kind: &str) -> Result<(), String> {
    let root = repo_root();
    match kind {
        "anchors" | "o5-table" => {
            let runtime = resolve_runtime_dir()?;
            println!(
                "Note: offline generator '{kind}' writes repository artifacts (runtime={runtime})."
            );
            cargo_cmd(
                &root,
                &[
                    "run",
                    "--release",
                    "--example",
                    "conformance_gen",
                    "--",
                    kind,
                ],
                &[("ORPHEUS_RUNTIME_DIR", runtime.as_str())],
            )
        }
        "v2-catalog" => {
            println!("Note: offline generator '{kind}' writes docs/CONFORMANCE_V2_CATALOG.md.");
            cargo_cmd(
                &root,
                &[
                    "run",
                    "--release",
                    "--example",
                    "conformance_gen",
                    "--",
                    kind,
                ],
                &[],
            )
        }
        _ => Err(format!("unknown generator '{kind}'")),
    }
}

fn run_fuzz_spatial(extra_args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let runtime = resolve_runtime_dir()?;
    println!("Running headless T3a spatial fuzzer (runtime={runtime})...");
    let mut cmd_args = vec!["run", "--release", "--example", "fuzz_spatial", "--"];
    for a in extra_args {
        cmd_args.push(a.as_str());
    }
    cargo_cmd(
        &root,
        &cmd_args,
        &[("ORPHEUS_RUNTIME_DIR", runtime.as_str())],
    )
}
