//! Extended ORPHEUS CLI subcommands (`host`, `join`, `script-query`, `test-affected`).

use std::{
    collections::{BTreeSet, VecDeque},
    env,
    ffi::OsString,
    io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::Command,
};

use orpheus::{
    script_graph::GraphStore,
    server::{Server, ServerConfig, bind_host, bind_host_or_wildcard, validate_game_host},
};
use orpheus_assets::{
    cache::{default_state_dir, discover_game_install, save_game_path},
    locate_client_program,
};
use orpheus_launcher::{
    LaunchOptions, MAX_174_FPS, build_client_args, detect_tank_locale, find_existing_relay_dll,
    launch_and_inject_client,
};

use crate::{
    init_server_log_file, parse_max_fps, parse_port, print_server_banner, resolve_runtime_pack,
    run_interactive_loop, usage_error, validate_inspector_flags,
};

pub(crate) const HOST_USAGE: &str =
    "Usage: orpheus host [--game <ow1-dir-or-exe>] [--runtime <dir>] [--data-dir <dir>]
       [--locale <tag>] [--host <ipv4>] [--game-host <host>] [--lobby-port <port>] [--game-port <port>]
       [--stall-port <port>] [--rpc-port <port>] [--debug-port <port>] [--debug-control] [--gm-events]
       [--log-level <level>] [--workshop-script <ow-file>] [--mod-script <lua-file>] [--dry-run]

Dedicated LAN/host server launcher. Defaults --host to 0.0.0.0 so LAN players can
connect with `orpheus join <host-ip>:<stall-port>`.";

pub(crate) const JOIN_USAGE: &str =
    "Usage: orpheus join [<host>[:<stall-port>]] [--host <ipv4>] [--stall-port <port>]
       [--rpc-port <port>] [--lobby-port <port>] [--game <ow1-dir-or-exe>] [--relay-dll <dll>]
       [--locale <tag|auto|none>] [--region <XX>] [--windowed] [--unlimited-fps]
       [--max-fps <30..=300>] [--tournament] [--dry-run]

Connects a local Overwatch 1.74 client to a local or LAN ORPHEUS server using the
pure-Rust owwfd_relay.dll. Pass --dry-run to inspect resolved launch arguments
without spawning Overwatch.exe.";

pub(crate) const SCRIPT_QUERY_USAGE: &str =
    "Usage: orpheus script-query [--runtime <dir>] [--game <ow1-dir-or-exe>]
       [--graph <id-or-0xHEX>] [--class <STU-substring>] [--hero <name-or-guid>]
       [--limit <n>]

Queries retail 104319 StateScript graphs, nodes, and hero body bindings from
data/game_graphs_174.json.gz.";

pub(crate) const TEST_AFFECTED_USAGE: &str =
    "Usage: orpheus test-affected [--base <git-ref>] [--files <path1,path2,...>] [--run]

Maps modified files across the ORPHEUS Cargo workspace DAG to the minimal set of
affected crates. Prints the resulting `cargo test` command and executes it when
--run is supplied.";

pub(crate) fn cmd_host(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let mut config = ServerConfig::new(
        env::var_os("ORPHEUS_RUNTIME_DIR").map_or_else(PathBuf::new, PathBuf::from),
        PathBuf::new(),
    );
    config.host = Ipv4Addr::UNSPECIFIED;
    config.allow_wildcard_bind = true;
    let mut explicit_game: Option<PathBuf> = None;
    let mut locale: Option<String> = None;
    let mut dry_run = false;

    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            println!("{HOST_USAGE}");
            return Ok(());
        }
        if arg == "--debug-control" {
            config.debug_control = true;
            continue;
        }
        if arg == "--gm-events" {
            config.gm_events = true;
            continue;
        }
        if arg == "--dry-run" {
            dry_run = true;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| usage_error("missing option value", HOST_USAGE))?;
        match arg.to_str() {
            Some("--runtime") => config.runtime = PathBuf::from(value),
            Some("--game") => explicit_game = Some(PathBuf::from(value)),
            Some("--data-dir") => config.data = PathBuf::from(value),
            Some("--locale") => {
                locale = Some(
                    value
                        .into_string()
                        .map_err(|_| usage_error("invalid --locale", HOST_USAGE))?,
                );
            }
            Some("--host") => {
                let raw = value
                    .into_string()
                    .map_err(|_| usage_error("invalid --host", HOST_USAGE))?;
                config.host = bind_host_or_wildcard(&raw)
                    .map_err(|err| usage_error(&err.to_string(), HOST_USAGE))?;
            }
            Some("--game-host") => {
                let raw = value
                    .into_string()
                    .map_err(|_| usage_error("invalid --game-host", HOST_USAGE))?;
                config.game_host = Some(
                    validate_game_host(&raw)
                        .map_err(|err| usage_error(&err.to_string(), HOST_USAGE))?,
                );
            }
            Some("--lobby-port") => config.lobby_port = parse_port(value, HOST_USAGE)?,
            Some("--game-port") => config.game_port = parse_port(value, HOST_USAGE)?,
            Some("--stall-port") => config.stall_port = parse_port(value, HOST_USAGE)?,
            Some("--rpc-port") => config.rpc_port = parse_port(value, HOST_USAGE)?,
            Some("--debug-port") => {
                config.debug_port = Some(parse_port(value, HOST_USAGE)?);
            }
            Some("--log-level") => {
                let raw = value
                    .into_string()
                    .map_err(|_| usage_error("invalid --log-level", HOST_USAGE))?;
                let level = raw
                    .parse::<orpheus_core::log::LogLevel>()
                    .map_err(|msg| usage_error(&msg, HOST_USAGE))?;
                orpheus_core::log::set_log_level(level);
            }
            Some("--workshop-script") => config.workshop_script = Some(PathBuf::from(value)),
            Some("--mod-script") => {
                if !cfg!(feature = "lua-mods") {
                    return Err(usage_error(
                        "--mod-script requires a build with --features lua-mods",
                        HOST_USAGE,
                    ));
                }
                let path = PathBuf::from(value);
                if config.mod_script.is_none() {
                    config.mod_script = Some(path.clone());
                }
                config.mod_scripts.push(path);
            }
            _ => return Err(usage_error("unknown option", HOST_USAGE)),
        }
    }

    validate_inspector_flags(&config, HOST_USAGE)?;
    if dry_run {
        println!(
            "ORPHEUS host plan: bind={} game_host={} lobby={} game={} stall={} rpc={}",
            config.host,
            config.game_host.as_deref().unwrap_or("<auto>"),
            config.lobby_port,
            config.game_port,
            config.stall_port,
            config.rpc_port
        );
        println!(
            "Clients can join via: orpheus join <your-lan-ip>:{} --rpc-port {}",
            config.stall_port, config.rpc_port
        );
        return Ok(());
    }

    let auto_derived = resolve_runtime_pack(
        &mut config.runtime,
        explicit_game.as_deref(),
        locale.as_deref(),
        HOST_USAGE,
    )?;
    if config.data.as_os_str().is_empty() {
        if let Some(state) = default_state_dir() {
            config.data = state;
        } else if !auto_derived {
            return Err(usage_error("--data-dir is required", HOST_USAGE));
        }
    }
    let ai_script_configured = config.ai_script.is_some();
    let mod_script_configured = config.mod_script.is_some();
    let debug_control_enabled = config.debug_control;
    let gm_events_enabled = config.gm_events;
    let stall_port = config.stall_port;
    let rpc_port = config.rpc_port;
    init_server_log_file();
    let mut server = Server::start(config)?;
    print_server_banner(
        &server,
        debug_control_enabled,
        gm_events_enabled,
        ai_script_configured,
    )?;
    println!("LAN join command: orpheus join <your-lan-ip>:{stall_port} --rpc-port {rpc_port}");
    run_interactive_loop(&server, ai_script_configured, mod_script_configured)?;
    server.stop()
}

pub(crate) fn cmd_join(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let mut host = "127.0.0.1".to_owned();
    let mut stall_port: u16 = 1119;
    let mut rpc_port: u16 = 21119;
    let mut lobby_port: u16 = 3724;
    let mut explicit_game: Option<PathBuf> = None;
    let mut relay_dll: Option<PathBuf> = None;
    let mut locale: Option<String> = None;
    let mut region: Option<String> = None;
    let mut windowed = false;
    let mut max_fps: Option<u16> = None;
    let mut tournament = false;
    let mut dry_run = false;

    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            println!("{JOIN_USAGE}");
            return Ok(());
        }
        if arg == "--windowed" {
            windowed = true;
            continue;
        }
        if arg == "--unlimited-fps" {
            max_fps = Some(MAX_174_FPS);
            continue;
        }
        if arg == "--tournament" {
            tournament = true;
            continue;
        }
        if arg == "--dry-run" {
            dry_run = true;
            continue;
        }
        if let Some(s) = arg.to_str() {
            if !s.starts_with('-') {
                let (parsed_host, parsed_port) = parse_host_port(s, stall_port, JOIN_USAGE)?;
                host = parsed_host;
                stall_port = parsed_port;
                continue;
            }
        }
        let value = args
            .next()
            .ok_or_else(|| usage_error("missing option value", JOIN_USAGE))?;
        match arg.to_str() {
            Some("--host") => {
                let raw = value
                    .into_string()
                    .map_err(|_| usage_error("invalid --host", JOIN_USAGE))?;
                let ip = bind_host(&raw).map_err(|e| usage_error(&e.to_string(), JOIN_USAGE))?;
                host = ip.to_string();
            }
            Some("--stall-port") => stall_port = parse_port(value, JOIN_USAGE)?,
            Some("--rpc-port") => rpc_port = parse_port(value, JOIN_USAGE)?,
            Some("--lobby-port") => lobby_port = parse_port(value, JOIN_USAGE)?,
            Some("--game") => explicit_game = Some(PathBuf::from(value)),
            Some("--relay-dll") => relay_dll = Some(PathBuf::from(value)),
            Some("--locale") => {
                locale = Some(
                    value
                        .into_string()
                        .map_err(|_| usage_error("invalid --locale", JOIN_USAGE))?,
                );
            }
            Some("--region") => {
                region = Some(
                    value
                        .into_string()
                        .map_err(|_| usage_error("invalid --region", JOIN_USAGE))?,
                );
            }
            Some("--max-fps") => max_fps = Some(parse_max_fps(value, JOIN_USAGE)?),
            _ => return Err(usage_error("unknown option", JOIN_USAGE)),
        }
    }

    let game_install = discover_game_install(explicit_game.as_deref()).ok_or_else(|| {
        usage_error(
            "Overwatch 1.74 installation not found; pass --game <Overwatch-1.74-dir>",
            JOIN_USAGE,
        )
    })?;
    let repo_root = env::current_dir()
        .ok()
        .filter(|dir| dir.join("relay").is_dir() || dir.join("rust/crates/relay").is_dir());
    let resolved_locale = detect_tank_locale(&game_install, locale.as_deref());

    let launch_opts = LaunchOptions {
        game_install: game_install.clone(),
        relay_dll: relay_dll.clone(),
        server_host: Some(host.clone()),
        stall_port,
        rpc_port,
        lobby_port: Some(lobby_port),
        locale: locale.clone(),
        region: region.clone(),
        windowed,
        max_fps,
        tournament,
        repo_root: repo_root.clone(),
    };

    if dry_run {
        let exe = locate_client_program(&game_install);
        let relay = find_existing_relay_dll(relay_dll.as_deref(), repo_root.as_deref());
        println!("ORPHEUS join dry-run:");
        println!("  exe: {}", exe.display());
        for arg in build_client_args(&launch_opts, resolved_locale.as_deref()) {
            println!("  arg: {arg}");
        }
        if let Some(fps) = max_fps {
            println!("  max_fps: {fps}");
        }
        println!("  env: ORPHEUS_RELAY_HOST={host}");
        println!("  env: ORPHEUS_RELAY_RPC_PORT={rpc_port}");
        println!(
            "  relay_dll: {}",
            relay
                .as_deref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "<will build pure-Rust orpheus-relay on launch>".into())
        );
        return Ok(());
    }

    if let Err(err) = save_game_path(&game_install) {
        orpheus_core::log_warn!("cli", "failed to save game path: {err}");
    }
    let mut child = launch_and_inject_client(&launch_opts)?;
    println!(
        "Overwatch.exe (PID {}) launched targeting {host}:{stall_port} (RPC {rpc_port}).",
        child.id()
    );
    if let Err(err) = child.wait() {
        orpheus_core::log_warn!("cli", "failed waiting for child process: {err}");
    }
    Ok(())
}

fn parse_host_port(raw: &str, default_port: u16, usage: &str) -> io::Result<(String, u16)> {
    if let Some((h, p)) = raw.rsplit_once(':') {
        let ip = bind_host(h).map_err(|e| usage_error(&e.to_string(), usage))?;
        let port: u16 = p
            .parse()
            .map_err(|_| usage_error("invalid target port", usage))?;
        Ok((ip.to_string(), port))
    } else {
        let ip = bind_host(raw).map_err(|e| usage_error(&e.to_string(), usage))?;
        Ok((ip.to_string(), default_port))
    }
}

pub(crate) fn cmd_script_query(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let mut runtime = env::var_os("ORPHEUS_RUNTIME_DIR").map_or_else(PathBuf::new, PathBuf::from);
    let mut explicit_game: Option<PathBuf> = None;
    let mut graph_filter: Option<u32> = None;
    let mut class_filter: Option<String> = None;
    let mut hero_filter: Option<String> = None;
    let mut limit: usize = 50;

    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            println!("{SCRIPT_QUERY_USAGE}");
            return Ok(());
        }
        let value = args
            .next()
            .ok_or_else(|| usage_error("missing option value", SCRIPT_QUERY_USAGE))?;
        match arg.to_str() {
            Some("--runtime") => runtime = PathBuf::from(value),
            Some("--game") => explicit_game = Some(PathBuf::from(value)),
            Some("--graph") => {
                let text = value
                    .into_string()
                    .map_err(|_| usage_error("invalid --graph", SCRIPT_QUERY_USAGE))?;
                graph_filter = Some(parse_graph_id(&text).ok_or_else(|| {
                    usage_error(
                        "invalid --graph (expected decimal or 0xHEX)",
                        SCRIPT_QUERY_USAGE,
                    )
                })?);
            }
            Some("--class") => {
                class_filter = Some(
                    value
                        .into_string()
                        .map_err(|_| usage_error("invalid --class", SCRIPT_QUERY_USAGE))?,
                );
            }
            Some("--hero") => {
                hero_filter = Some(
                    value
                        .into_string()
                        .map_err(|_| usage_error("invalid --hero", SCRIPT_QUERY_USAGE))?,
                );
            }
            Some("--limit") => {
                let text = value
                    .into_string()
                    .map_err(|_| usage_error("invalid --limit", SCRIPT_QUERY_USAGE))?;
                limit = text
                    .parse()
                    .map_err(|_| usage_error("invalid --limit", SCRIPT_QUERY_USAGE))?;
            }
            _ => return Err(usage_error("unknown option", SCRIPT_QUERY_USAGE)),
        }
    }

    resolve_runtime_pack(
        &mut runtime,
        explicit_game.as_deref(),
        None,
        SCRIPT_QUERY_USAGE,
    )?;
    let graphs_path = runtime.join("data/game_graphs_174.json.gz");
    let store = GraphStore::load(&graphs_path)?;

    let mut hero_graphs: Option<BTreeSet<u32>> = None;
    if let Some(hero_query) = &hero_filter {
        let needle = hero_query.to_ascii_lowercase();
        let mut matched_graphs = BTreeSet::new();
        let mut matched_bodies = 0usize;
        for (&body_guid, body) in store.bodies() {
            let hero_guid_str = body.hero.as_deref().unwrap_or("");
            if body.name.to_ascii_lowercase().contains(&needle)
                || hero_guid_str.to_ascii_lowercase().contains(&needle)
                || format!("0x{body_guid:016x}").contains(&needle)
            {
                matched_bodies += 1;
                let mut gids = Vec::new();
                for binding in body.graphs.iter().chain(body.server_graphs.iter()) {
                    if let Some(g) = binding.graph {
                        matched_graphs.insert(g);
                        gids.push(format!("{g} (0x{g:04X})"));
                    }
                }
                println!(
                    "Body 0x{body_guid:016X} name={:?} hero={} graphs=[{}]",
                    body.name,
                    hero_guid_str,
                    gids.join(", ")
                );
            }
        }
        if matched_bodies == 0 {
            println!("No hero/body matched {hero_query:?}.");
        }
        hero_graphs = Some(matched_graphs);
    }

    if let Some(graph_id) = graph_filter {
        let Some(graph) = store.graph(graph_id) else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("graph {graph_id} (0x{graph_id:04X}) not found in store"),
            ));
        };
        println!(
            "Graph {graph_id} (0x0580{:012X}): {} nodes",
            graph_id,
            graph.nodes.len()
        );
        let needle = class_filter.as_deref().map(str::to_ascii_lowercase);
        let mut printed = 0usize;
        for node in &graph.nodes {
            if let Some(ref c) = needle {
                if !node.class.to_ascii_lowercase().contains(c) {
                    continue;
                }
            }
            if printed >= limit {
                println!("... (truncated at --limit {limit})");
                break;
            }
            let scope = if node.client_only {
                "client"
            } else if node.server_only {
                "server"
            } else {
                "shared"
            };
            println!(
                "  node {:>4} uid=0x{:08X} state={:?} [{}] {}",
                node.pos, node.uid, node.state, scope, node.class
            );
            printed += 1;
        }
        return Ok(());
    }

    if let Some(class_query) = &class_filter {
        let needle = class_query.to_ascii_lowercase();
        let mut printed = 0usize;
        for gid in store.graph_indexes() {
            if let Some(ref allowed) = hero_graphs {
                if !allowed.contains(&gid) {
                    continue;
                }
            }
            let Some(graph) = store.graph(gid) else {
                continue;
            };
            for node in &graph.nodes {
                if node.class.to_ascii_lowercase().contains(&needle) {
                    if printed >= limit {
                        println!("... (truncated at --limit {limit})");
                        return Ok(());
                    }
                    println!(
                        "graph {:>5} (0x{:04X}) node {:>4} {}",
                        gid, gid, node.pos, node.class
                    );
                    printed += 1;
                }
            }
        }
        println!("Matched {printed} node(s) for class filter {class_query:?}.");
        return Ok(());
    }

    if hero_filter.is_none() {
        let total_graphs = store.graph_indexes().count();
        println!(
            "GraphStore {}: {} graphs, {} bodies, {} missing.",
            graphs_path.display(),
            total_graphs,
            store.bodies().len(),
            store.missing().len()
        );
    }
    Ok(())
}

fn parse_graph_id(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        let full = u64::from_str_radix(hex, 16).ok()?;
        u32::try_from(full & 0x0000_FFFF_FFFF_FFFF).ok()
    } else {
        trimmed.parse::<u32>().ok()
    }
}

pub(crate) fn cmd_test_affected(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let mut base_ref: Option<String> = None;
    let mut explicit_files: Option<Vec<String>> = None;
    let mut run_tests = false;

    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            println!("{TEST_AFFECTED_USAGE}");
            return Ok(());
        }
        if arg == "--run" {
            run_tests = true;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| usage_error("missing option value", TEST_AFFECTED_USAGE))?;
        match arg.to_str() {
            Some("--base") => {
                base_ref = Some(
                    value
                        .into_string()
                        .map_err(|_| usage_error("invalid --base", TEST_AFFECTED_USAGE))?,
                );
            }
            Some("--files") => {
                let raw = value
                    .into_string()
                    .map_err(|_| usage_error("invalid --files", TEST_AFFECTED_USAGE))?;
                explicit_files = Some(
                    raw.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect(),
                );
            }
            _ => return Err(usage_error("unknown option", TEST_AFFECTED_USAGE)),
        }
    }

    let files = match explicit_files {
        Some(list) => list,
        None => collect_git_changed_files(base_ref.as_deref())?,
    };
    let affected = affected_crates_for_paths(&files);
    if affected.is_empty() {
        println!(
            "No workspace Rust crates affected by {} changed file(s).",
            files.len()
        );
        return Ok(());
    }

    let mut cargo_args = vec![
        "test".to_owned(),
        "--locked".to_owned(),
        "--profile".to_owned(),
        "playtest".to_owned(),
    ];
    for &crate_name in &affected {
        cargo_args.push("-p".to_owned());
        cargo_args.push(crate_name.to_owned());
    }
    println!(
        "Affected crates ({}): {}",
        affected.len(),
        affected.iter().copied().collect::<Vec<_>>().join(", ")
    );
    println!("Command: cargo {}", cargo_args.join(" "));

    if run_tests {
        let status = Command::new("cargo").args(&cargo_args).status()?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "affected test run failed (exit {:?})",
                status.code()
            )));
        }
    }
    Ok(())
}

fn collect_git_changed_files(base_ref: Option<&str>) -> io::Result<Vec<String>> {
    let mut files = BTreeSet::new();
    let mut diff_cmd = Command::new("git");
    diff_cmd.args(["diff", "--name-only"]);
    if let Some(base) = base_ref {
        diff_cmd.arg(base);
    }
    let out = diff_cmd.output()?;
    if out.status.success() {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                files.insert(trimmed.to_owned());
            }
        }
    }
    if base_ref.is_none() {
        let status_out = Command::new("git")
            .args(["status", "--porcelain"])
            .output()?;
        if status_out.status.success() {
            for line in String::from_utf8_lossy(&status_out.stdout).lines() {
                if let Some(path) = line.get(3..) {
                    let trimmed = path.trim();
                    if !trimmed.is_empty() {
                        files.insert(trimmed.to_owned());
                    }
                }
            }
        }
    }
    Ok(files.into_iter().collect())
}

/// Map changed repository paths through the ORPHEUS Cargo workspace DAG to the
/// transitive closure of affected workspace crate names.
pub(crate) fn affected_crates_for_paths(paths: &[String]) -> BTreeSet<&'static str> {
    const REVERSE_EDGES: &[(&str, &[&str])] = &[
        (
            "orpheus-casc",
            &["orpheus-assets", "orpheus-launcher", "orpheus"],
        ),
        ("orpheus-stu", &["orpheus-assets"]),
        (
            "orpheus-core",
            &[
                "orpheus-bnet",
                "orpheus-inspector",
                "orpheus-lobby",
                "orpheus",
            ],
        ),
        (
            "orpheus-wire",
            &["orpheus-statescript", "orpheus-sim", "orpheus"],
        ),
        (
            "orpheus-runtime",
            &[
                "orpheus-assets",
                "orpheus-collision",
                "orpheus-content",
                "orpheus-physics",
                "orpheus-statescript",
                "orpheus-sim",
                "orpheus",
            ],
        ),
        ("orpheus-collision", &["orpheus-physics", "orpheus"]),
        ("orpheus-content", &["orpheus-lobby", "orpheus"]),
        ("orpheus-physics", &["orpheus-sim", "orpheus"]),
        ("orpheus-statescript", &["orpheus-sim", "orpheus"]),
        ("orpheus-sim", &["orpheus"]),
        ("orpheus-lobby", &["orpheus"]),
        ("orpheus-bnet", &["orpheus"]),
        ("orpheus-workshop", &["orpheus"]),
        ("orpheus-lua-mod", &["orpheus"]),
        ("orpheus-assets", &["orpheus-launcher", "orpheus"]),
        ("orpheus-inspector", &["orpheus"]),
        ("orpheus-launcher", &["orpheus"]),
        ("orpheus-relay", &[]),
        ("orpheus-golden-trace", &[]),
        ("orpheus", &[]),
    ];

    let mut seeds = BTreeSet::new();
    for raw in paths {
        let norm = raw.replace('\\', "/");
        if norm == "Cargo.toml" || norm == "Cargo.lock" {
            for &(crate_name, _) in REVERSE_EDGES {
                seeds.insert(crate_name);
            }
            continue;
        }
        if let Some(rest) = norm.strip_prefix("rust/crates/") {
            let dir = rest.split('/').next().unwrap_or("");
            let mapped = match dir {
                "assets" => Some("orpheus-assets"),
                "bnet" => Some("orpheus-bnet"),
                "casc" => Some("orpheus-casc"),
                "collision" => Some("orpheus-collision"),
                "content" => Some("orpheus-content"),
                "core" => Some("orpheus-core"),
                "golden-trace" => Some("orpheus-golden-trace"),
                "inspector" => Some("orpheus-inspector"),
                "launcher" => Some("orpheus-launcher"),
                "lobby" => Some("orpheus-lobby"),
                "lua-mod" => Some("orpheus-lua-mod"),
                "physics" => Some("orpheus-physics"),
                "relay" => Some("orpheus-relay"),
                "runtime" => Some("orpheus-runtime"),
                "sim" => Some("orpheus-sim"),
                "statescript" => Some("orpheus-statescript"),
                "stu" => Some("orpheus-stu"),
                "wire" => Some("orpheus-wire"),
                "workshop" => Some("orpheus-workshop"),
                _ => None,
            };
            if let Some(name) = mapped {
                seeds.insert(name);
            }
        } else if norm.starts_with("rust/") || norm.starts_with("fixtures/behavior/gallery-preview")
        {
            if norm.contains("gallery-preview-policy") {
                seeds.insert("orpheus-relay");
            }
            if norm.starts_with("rust/") {
                seeds.insert("orpheus");
            }
        } else if Path::new(&norm).extension().is_some_and(|e| e == "rs") {
            seeds.insert("orpheus");
        }
    }

    let mut visited = BTreeSet::new();
    let mut queue: VecDeque<&'static str> = seeds.into_iter().collect();
    while let Some(current) = queue.pop_front() {
        if !visited.insert(current) {
            continue;
        }
        if let Some(&(_, dependents)) = REVERSE_EDGES.iter().find(|&&(k, _)| k == current) {
            for &dep in dependents {
                if !visited.contains(dep) {
                    queue.push_back(dep);
                }
            }
        }
    }
    visited
}

pub(crate) fn cmd_dump_repro(args: impl IntoIterator<Item = std::ffi::OsString>) -> io::Result<()> {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let mut port: u16 = 3726;
    let mut note: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.to_str() {
            Some("--port") => {
                let val = iter.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "missing --port value")
                })?;
                port = val.to_string_lossy().parse::<u16>().map_err(|e| {
                    io::Error::new(io::ErrorKind::InvalidInput, format!("invalid --port: {e}"))
                })?;
            }
            Some("--note") => {
                let val = iter.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "missing --note value")
                })?;
                note = Some(val.to_string_lossy().into_owned());
            }
            Some("--out") => {
                let val = iter.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "missing --out value")
                })?;
                out_path = Some(val.to_string_lossy().into_owned());
            }
            Some("-h" | "--help") => {
                println!(
                    "Usage: orpheus dump-repro [--port <3726>] [--note <text>] [--out <file>]"
                );
                return Ok(());
            }
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown dump-repro argument {other:?}"),
                ));
            }
        }
    }
    let body = match note {
        Some(n) => {
            serde_json::to_string(&serde_json::json!({ "note": n })).map_err(io::Error::other)?
        }
        None => "{}".to_owned(),
    };
    let addr = format!("127.0.0.1:{port}");
    let mut stream = TcpStream::connect(&addr)?;
    write!(
        stream,
        "POST /debug/dump-repro HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    let mut resp = String::new();
    stream.read_to_string(&mut resp)?;
    let (head, json_body) = resp
        .split_once("\r\n\r\n")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "malformed HTTP response"))?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        let status = head.lines().next().unwrap_or("HTTP error");
        return Err(io::Error::other(format!("dump-repro failed: {status}")));
    }
    if let Some(path) = out_path {
        std::fs::write(&path, json_body)?;
        println!("Saved repro snapshot ({} bytes) to {path}", json_body.len());
    } else {
        println!("{json_body}");
    }
    Ok(())
}
