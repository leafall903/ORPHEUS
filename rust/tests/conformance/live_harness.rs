//! Reusable public harness for local hidden-window `Overwatch.exe` (104319) L3
//! verification and pure-data Golden Trace export / offline CI replay.
//!
//! All live-client tests depend on a local retail `Overwatch.exe` install and
//! MUST carry `#[ignore = "tier:t3a-runtime: requires prepared 104319 runtime"]` so GitHub Actions CI never launches a game client.
//! Developers without a local client still get hard regression coverage through
//! `fixtures/conformance/golden_traces/*.json` via `replay_golden_trace`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[allow(unused_imports)]
pub use crate::l3_client::{
    L3DuelSession as LiveDuelSession, L3Result as LiveProbeResult,
    L3SoloSession as LiveSoloSession, case_enabled, has_case_filter,
};
use crate::p5_calibration::{O4CalibrationResult, P5TapeSample};

/// Per-tick deterministic input/modifier frame driving production `Mover::step`
/// during offline Golden Trace replay (`C-12`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GoldenCommandFrame {
    pub tick: u32,
    pub forward: i8,
    pub right: i8,
    pub yaw: i32,
    pub pitch: i32,
    pub buttons: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gravity_scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub velocity_impulse: Option<[f64; 3]>,
}

/// Pure-data snapshot of a verified client-vs-server trajectory (no copyright
/// assets, no binary dumps, only numeric ticks, `[x, y, z]` coordinates, and
/// strict O4 thresholds).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GoldenClientTrace {
    pub schema_version: u32,
    pub case_id: String,
    pub hero: String,
    pub mechanic: String,
    pub build: u32,
    pub inputs: Vec<String>,
    pub command_tape: Vec<GoldenCommandFrame>,
    pub max_mean_err_cm: f64,
    pub max_peak_err_cm: f64,
    pub lag_ticks: i32,
    pub server_samples: Vec<P5TapeSample>,
    pub samples: Vec<P5TapeSample>,
}

pub fn golden_traces_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("conformance")
        .join("golden_traces")
}

pub fn synthetic_physics_traces_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("conformance")
        .join("synthetic_physics_traces")
}

/// Optional export hook: when `ORPHEUS_EXPORT_GOLDEN_TRACE_DIR` is set, writes
/// a compact pure-data JSON trace file suitable for committing into CI.
pub fn export_golden_trace(trace: &GoldenClientTrace) -> Result<Option<PathBuf>, String> {
    let Some(dir) = std::env::var_os("ORPHEUS_EXPORT_GOLDEN_TRACE_DIR") else {
        return Ok(None);
    };
    let dir = PathBuf::from(dir);
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let slug = trace.case_id.to_ascii_lowercase().replace(['-', ' '], "_");
    let path = dir.join(format!("{slug}.json"));
    let mut json = serde_json::to_string_pretty(trace)
        .map_err(|e| format!("serialize golden trace {}: {e}", trace.case_id))?;
    json.push('\n');
    fs::write(&path, json).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(Some(path))
}

pub fn load_golden_trace(path: &Path) -> Result<GoldenClientTrace, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))
}

fn load_traces_from_dir(dir: &Path) -> Result<Vec<(PathBuf, GoldenClientTrace)>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    if paths.is_empty() {
        return Err(format!("no traces found in {}", dir.display()));
    }
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let trace = load_golden_trace(&path)?;
        out.push((path, trace));
    }
    Ok(out)
}

pub fn load_all_golden_traces() -> Result<Vec<(PathBuf, GoldenClientTrace)>, String> {
    load_traces_from_dir(&golden_traces_dir())
}

pub fn load_all_synthetic_physics_traces() -> Result<Vec<(PathBuf, GoldenClientTrace)>, String> {
    load_traces_from_dir(&synthetic_physics_traces_dir())
}

/// Replays a pure-data Golden Trace through the production `orpheus::mover::Mover`
/// physics step (with real ground geometry) AND the exact same O4 centimeter
/// comparator used by live `Overwatch.exe` calibration sessions.
pub fn replay_golden_trace(trace: &GoldenClientTrace) -> Result<O4CalibrationResult, String> {
    replay_golden_trace_with_settings(trace, orpheus::mover_settings::MoverSettings::default())
}

/// Execute production `orpheus::mover::Mover::step` across `trace.command_tape`
/// on a flat walkable `ContactWorld` + `TriangleIndex` ground plane anchored at
/// `trace.samples[0].position`.
pub fn simulate_golden_trace_samples(
    trace: &GoldenClientTrace,
    settings: orpheus::mover_settings::MoverSettings,
) -> Result<Vec<P5TapeSample>, String> {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use orpheus::commands::Command;
    use orpheus::mover::{Mover, VelocityChange};
    use orpheus::mover_modifiers::{Modifier, ModifierKey, Operation, SPEED_SLOT};
    use orpheus_collision::collision_cache::{Mesh, Triangle};
    use orpheus_collision::collision_index::{SceneTriangle, TriangleIndex};
    use orpheus_collision::contact_mesh::ContactMesh;
    use orpheus_collision::contact_world::{ContactWorld, StaticGeometry, StaticShape};

    const GRAVITY_SLOT: u8 = 11;

    if trace.schema_version != 1 {
        return Err(format!(
            "{}: unsupported schema_version {}",
            trace.case_id, trace.schema_version
        ));
    }
    if trace.samples.len() < 15 || trace.command_tape.len() < 15 {
        return Err(format!(
            "{}: golden trace requires >= 15 client samples and command frames (samples={}, command_tape={})",
            trace.case_id,
            trace.samples.len(),
            trace.command_tape.len()
        ));
    }

    let start = trace.samples[0].position;
    let gy = f64::from(start[1]);
    let gx = f64::from(start[0]);
    let gz = f64::from(start[2]);
    let half = 128.0_f64;
    let gy32 = gy as f32;
    let gx32 = gx as f32;
    let gz32 = gz as f32;
    let half32 = half as f32;
    let ground_tris = vec![
        SceneTriangle {
            vertices: [
                [gx - half, gy, gz - half],
                [gx - half, gy, gz + half],
                [gx + half, gy, gz + half],
            ],
            mask: 0x18,
            surface: 0,
        },
        SceneTriangle {
            vertices: [
                [gx - half, gy, gz - half],
                [gx + half, gy, gz + half],
                [gx + half, gy, gz - half],
            ],
            mask: 0x18,
            surface: 0,
        },
    ];
    let static_mesh = Mesh {
        vertices: vec![
            [gx32 - half32, gy32, gz32 - half32],
            [gx32 - half32, gy32, gz32 + half32],
            [gx32 + half32, gy32, gz32 - half32],
            [gx32 + half32, gy32, gz32 + half32],
        ],
        triangles: vec![
            Triangle {
                corners: [0, 1, 2],
                wings: [-1, 3, -1],
                mask: 0x18,
                surface: 0,
            },
            Triangle {
                corners: [3, 2, 1],
                wings: [-1, 0, -1],
                mask: 0x18,
                surface: 0,
            },
        ],
    };
    let geometry = StaticGeometry::Mesh(Arc::new(
        ContactMesh::new(static_mesh, [1.0; 3], 0x18).map_err(|e| format!("contact mesh: {e}"))?,
    ));
    let rays = TriangleIndex::new(ground_tris).map_err(|e| format!("ground index: {e}"))?;
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(geometry, None).map_err(|e| format!("static shape: {e}"))?,
        ])
        .map_err(|e| format!("contact world: {e}"))?,
    );
    let initial_yaw = trace.command_tape[0].yaw;
    let mut mover = Mover::new(
        settings,
        Arc::clone(&world),
        [gx, gy, gz],
        initial_yaw,
        orpheus_collision::surface_mask::MOVER_CATEGORY,
    )
    .map_err(|e| format!("mover init: {e}"))?;

    let dt = 0.016_f64;
    let mut sim_samples: Vec<P5TapeSample> = Vec::with_capacity(trace.command_tape.len());
    for frame_cmd in &trace.command_tape {
        let mut active_mods: BTreeMap<ModifierKey, Modifier> = BTreeMap::new();
        if let Some(speed_scale) = frame_cmd.speed_scale {
            active_mods.insert(
                ModifierKey {
                    instance: 0,
                    state: 0,
                    slot: 0,
                },
                Modifier {
                    index: SPEED_SLOT,
                    operation: Operation::Multiply,
                    value: speed_scale,
                    priority: 0.0,
                },
            );
        }
        if let Some(gravity_scale) = frame_cmd.gravity_scale {
            active_mods.insert(
                ModifierKey {
                    instance: 0,
                    state: 0,
                    slot: 1,
                },
                Modifier {
                    index: GRAVITY_SLOT,
                    operation: Operation::Multiply,
                    value: gravity_scale,
                    priority: 0.0,
                },
            );
        }
        mover.track_modifiers(frame_cmd.tick, &active_mods);
        if let Some(impulse) = frame_cmd.velocity_impulse {
            mover.queue_velocity_change(frame_cmd.tick, VelocityChange::Impulse(impulse));
        }
        let cmd = Command {
            frame: frame_cmd.tick,
            forward: frame_cmd.forward,
            right: frame_cmd.right,
            yaw: frame_cmd.yaw,
            pitch: frame_cmd.pitch,
            buttons: frame_cmd.buttons,
            ..Command::default()
        };
        mover.step(&rays, cmd, dt, |_, _| {}).map_err(|e| {
            format!(
                "{}: production Mover::step failed at frame {}: {e}",
                trace.case_id, frame_cmd.tick
            )
        })?;
        let pos = mover.pose().position;
        if !pos.into_iter().all(f64::is_finite) {
            return Err(format!(
                "{}: production Mover produced non-finite position {pos:?} at frame {}",
                trace.case_id, frame_cmd.tick
            ));
        }
        sim_samples.push(P5TapeSample {
            tick: frame_cmd.tick,
            position: [pos[0] as f32, pos[1] as f32, pos[2] as f32],
            velocity: None,
            reticle: None,
        });
    }
    Ok(sim_samples)
}

/// Variant of [`replay_golden_trace`] accepting explicit [`MoverSettings`] so
/// negative mutation checks can verify gravity and movement speed perturbations
/// deterministically fail replay.
pub fn replay_golden_trace_with_settings(
    trace: &GoldenClientTrace,
    settings: orpheus::mover_settings::MoverSettings,
) -> Result<O4CalibrationResult, String> {
    let sim_samples = simulate_golden_trace_samples(trace, settings)?;

    // Compare the recorded client trajectory DIRECTLY against the live
    // production `sim_samples` produced by `Mover::step` above (never against
    // static `trace.server_samples`).
    let shifted_client: Vec<P5TapeSample> = trace
        .samples
        .iter()
        .map(|s| P5TapeSample {
            tick: (i64::from(s.tick) + i64::from(trace.lag_ticks)).max(0) as u32,
            ..*s
        })
        .collect();
    let res = compare_o4_trajectory_raw(&shifted_client, &sim_samples);
    if res.matched_samples < 15 {
        return Err(format!(
            "{}: matched_samples={} < 15 (sim_samples={})",
            trace.case_id,
            res.matched_samples,
            sim_samples.len()
        ));
    }
    if res.mean_err_cm > trace.max_mean_err_cm || res.max_err_cm > trace.max_peak_err_cm {
        return Err(format!(
            "{}: O4 threshold exceeded: mean={:.2}cm (limit {:.2}cm) max={:.2}cm (limit {:.2}cm)",
            trace.case_id,
            res.mean_err_cm,
            trace.max_mean_err_cm,
            res.max_err_cm,
            trace.max_peak_err_cm
        ));
    }
    Ok(res)
}

fn compare_o4_trajectory_raw(
    client: &[P5TapeSample],
    server: &[P5TapeSample],
) -> O4CalibrationResult {
    let by_tick: std::collections::BTreeMap<u32, [f32; 3]> =
        server.iter().map(|s| (s.tick, s.position)).collect();
    let mut errs_cm = Vec::new();
    for s in client {
        if let Some(&sp) = by_tick.get(&s.tick) {
            let dx = f64::from(s.position[0] - sp[0]);
            let dy = f64::from(s.position[1] - sp[1]);
            let dz = f64::from(s.position[2] - sp[2]);
            errs_cm.push((dx * dx + dy * dy + dz * dz).sqrt() * 100.0);
        }
    }
    if errs_cm.is_empty() {
        return O4CalibrationResult {
            oracle: "O4".to_owned(),
            verdict: crate::oracle::VerdictV2::NotObservable {
                capability: "o4_trajectory".to_owned(),
            },
            matched_samples: 0,
            mean_err_cm: f64::INFINITY,
            p95_err_cm: f64::INFINITY,
            max_err_cm: f64::INFINITY,
        };
    }
    errs_cm.sort_by(|a, b| a.total_cmp(b));
    let matched_samples = errs_cm.len();
    let mean_err_cm = errs_cm.iter().sum::<f64>() / matched_samples as f64;
    let p95_idx = ((matched_samples as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(matched_samples - 1);
    let p95_err_cm = errs_cm[p95_idx];
    let max_err_cm = errs_cm[matched_samples - 1];
    let verdict = if max_err_cm <= 1.0 {
        crate::oracle::VerdictV2::ExactParity
    } else if max_err_cm <= 5.0 {
        crate::oracle::VerdictV2::Divergence(crate::oracle::DivergenceSeverity::Low)
    } else if max_err_cm <= 20.0 {
        crate::oracle::VerdictV2::Divergence(crate::oracle::DivergenceSeverity::Medium)
    } else {
        crate::oracle::VerdictV2::Divergence(crate::oracle::DivergenceSeverity::High)
    };
    O4CalibrationResult {
        oracle: "O4".to_owned(),
        matched_samples,
        mean_err_cm,
        p95_err_cm,
        max_err_cm,
        verdict,
    }
}

/// Semantic role assigned to each pure-Rust Wire peer in a `HybridLiveRig` (1+N) room.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WirePeerRole {
    AllyWounded,
    AllyFullHp,
    EnemyShielded,
    EnemyTarget,
    Spectator,
}

impl WirePeerRole {
    pub fn default_team(self) -> u8 {
        match self {
            Self::AllyWounded | Self::AllyFullHp => 0,
            Self::EnemyShielded | Self::EnemyTarget => 1,
            Self::Spectator => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AllyWounded => "ally_wounded",
            Self::AllyFullHp => "ally_full",
            Self::EnemyShielded => "enemy_shielded",
            Self::EnemyTarget => "enemy_target",
            Self::Spectator => "spectator",
        }
    }
}

/// Compact `(entity, position, health, team)` summary for player actors in a `HybridLiveRig` room.
pub type PlayerActorSummary = (u32, [f32; 3], f32, u8);

/// Connected pure-Rust Wire peer sharing the same custom room as the hidden `Overwatch.exe`.
pub struct WirePeerSlot {
    pub role: WirePeerRole,
    pub name: String,
    pub team: u8,
    pub lobby: crate::wire_client::LobbyClient,
    pub game: crate::wire_client::GameClient,
    pub entity_wire: Option<u32>,
}

struct RigClientGuard(Option<std::process::Child>);

impl Drop for RigClientGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _kill = child.kill();
            let _wait = child.wait();
        }
    }
}

/// Real hybrid live test rig (§2.2): 1 hidden retail `Overwatch.exe` protagonist plus
/// `N` pure-Rust `LobbyClient` + `GameClient` peers sharing the same custom room.
/// Never launched during offline CI; gated strictly behind `tier:t4-live-l3`.
pub struct HybridLiveRig {
    server: crate::adapters::ManagedServer,
    client_pid: u32,
    _client_guard: RigClientGuard,
    _lua_temp: Option<tempfile::TempDir>,
    lua_path: PathBuf,
    pub wire_peers: Vec<WirePeerSlot>,
    pub server_log_cursor: usize,
}

impl HybridLiveRig {
    /// Spawn a `playtest` `orpheus.exe` custom room, launch 1 hidden `Overwatch.exe`,
    /// and connect `roles.len()` controllable pure-Rust Wire peers into the same room.
    pub fn start(seed: u64, roles: &[WirePeerRole]) -> Result<Self, String> {
        Self::start_with_options(seed, roles, None)
    }

    /// Variant of [`Self::start`] allowing a Lua mod script to be mounted on startup
    /// (for deterministic anchor placement, ult charging, and Stage 2 probes).
    pub fn start_with_options(
        seed: u64,
        roles: &[WirePeerRole],
        mod_script: Option<PathBuf>,
    ) -> Result<Self, String> {
        use std::net::SocketAddr;
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        use orpheus_launcher::p5_input::hide_process_window;
        use orpheus_launcher::p5_sampler::find_process_module;
        use orpheus_launcher::{LaunchOptions, launch_and_inject_client_with_extra_args};
        use orpheus_wire::jam_codec::Schemas;

        use crate::adapters::{ManagedServer, ServerKind, SpawnOptions, default_runtime_dir};
        use crate::l3_client::resolve_retail_overwatch_exe;
        use crate::wire_client::{GameClient, LobbyClient};

        if roles.is_empty() {
            return Err("HybridLiveRig::start requires at least one WirePeerRole".to_owned());
        }
        let (_lua_temp, lua_path) = match mod_script {
            Some(path) => (None, path),
            None => {
                let dir =
                    tempfile::TempDir::new().map_err(|e| format!("hybrid rig lua tempdir: {e}"))?;
                let path = dir.path().join("hybrid_rig.lua");
                fs::write(
                    &path,
                    "return { abi = 2, info = { name = \"HybridRigNoop\", version = \"1.0\" }, on_tick = function() return {} end }\n",
                )
                .map_err(|e| format!("write hybrid rig noop lua: {e}"))?;
                (Some(dir), path)
            }
        };
        let runtime_dir = default_runtime_dir();
        let lobby_schemas = Arc::new(
            Schemas::load(runtime_dir.join("data/schemas_174.json"))
                .map_err(|e| format!("load lobby schemas: {e}"))?,
        );
        let game_schemas = Arc::new(
            Schemas::load(runtime_dir.join("data/game_schemas_174.json"))
                .map_err(|e| format!("load game schemas: {e}"))?,
        );
        let (exe_path, _fp) = resolve_retail_overwatch_exe()?;
        let game_install = exe_path
            .parent()
            .and_then(Path::parent)
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();

        let server = ManagedServer::spawn_with_env(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua_path.clone()),
                enable_lockstep: true,
            },
            &[("ORPHEUS_AUTO_JOIN_CUSTOM", "1")],
        )?;

        // Peer 0 creates the custom room; peers 1..N join it over LobbyClient.
        let mut lobbies: Vec<(WirePeerRole, String, LobbyClient)> = Vec::with_capacity(roles.len());
        let host_name = format!("rig_{seed:x}_0_{}", roles[0].label());
        let mut host_lobby = LobbyClient::login(
            server.endpoints.lobby_addr,
            Arc::clone(&lobby_schemas),
            &host_name,
        )?;
        let room_key = host_lobby.create_custom_game(&format!("HybridRig {seed:x}"))?;
        host_lobby.set_start_immediately()?;
        lobbies.push((roles[0], host_name, host_lobby));

        for (idx, &role) in roles.iter().enumerate().skip(1) {
            let name = format!("rig_{seed:x}_{idx}_{}", role.label());
            let mut guest = LobbyClient::login(
                server.endpoints.lobby_addr,
                Arc::clone(&lobby_schemas),
                &name,
            )?;
            guest.join_custom_game(&room_key)?;
            lobbies.push((role, name, guest));
        }

        // Record log cursor BEFORE launching Overwatch.exe so we strictly match
        // Overwatch.exe's own auto-join line rather than Wire peer logins.
        let pre_launch_logs = server.recent_logs().len();

        // Launch 1 hidden Overwatch.exe pointing at the ManagedServer.
        let launch_opts = LaunchOptions {
            game_install,
            relay_dll: None,
            server_host: Some("127.0.0.1".to_owned()),
            stall_port: server.endpoints.stall_port,
            rpc_port: server.endpoints.rpc_port,
            lobby_port: Some(server.endpoints.lobby_addr.port()),
            locale: None,
            region: None,
            windowed: true,
            max_fps: Some(62),
            tournament: false,
            repo_root: Some(PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
        };
        let extra_args = [
            "--QuickLogin".to_owned(),
            "--tank_windowResX=320".to_owned(),
            "--tank_windowResY=240".to_owned(),
            "--tank_windowPosX=-32000".to_owned(),
            "--tank_windowPosY=-32000".to_owned(),
        ];
        let child = launch_and_inject_client_with_extra_args(&launch_opts, &extra_args)
            .map_err(|e| format!("launch hidden Overwatch.exe: {e}"))?;
        let client_guard = RigClientGuard(Some(child));

        let mod_deadline = Instant::now() + Duration::from_secs(15);
        let client_pid = loop {
            match find_process_module("Overwatch.exe") {
                Ok(Some(info)) => break info.pid,
                Ok(None) | Err(_) if Instant::now() < mod_deadline => {
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(e) => return Err(format!("find Overwatch.exe module: {e}")),
                Ok(None) => return Err("timed out waiting for Overwatch.exe module".to_owned()),
            }
        };

        let auto_join_deadline = Instant::now() + Duration::from_secs(45);
        let mut auto_joined = false;
        while Instant::now() < auto_join_deadline {
            let _hide = hide_process_window(client_pid);
            let logs = server.recent_logs();
            let slice = logs.get(pre_launch_logs..).unwrap_or(&logs);
            if slice.iter().any(|l| {
                l.contains("ORPHEUS_AUTO_JOIN_CUSTOM joined open custom room for ")
                    && !l.contains("rig_")
            }) {
                auto_joined = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        if !auto_joined {
            let tail = server.recent_logs().join("\n");
            return Err(format!(
                "Overwatch.exe did not auto-join custom room before deadline:\n{tail}"
            ));
        }

        // Start match (with retry) and connect all N pure-Rust GameClients into the same room.
        let mut wire_peers = Vec::with_capacity(lobbies.len());
        let mut host_started = false;
        let handoff_deadline = Instant::now() + Duration::from_secs(35);
        let mut iter = lobbies.into_iter();
        if let Some((role, name, mut host_lobby)) = iter.next() {
            let mut handoff_opt = None;
            while Instant::now() < handoff_deadline {
                let _hide = hide_process_window(client_pid);
                if !host_started {
                    let _s = host_lobby.start_custom_game();
                    host_started = true;
                }
                if let Ok(h) = host_lobby.receive_handoff(Duration::from_secs(2)) {
                    handoff_opt = Some(h);
                    break;
                }
                let _s = host_lobby.start_custom_game();
                std::thread::sleep(Duration::from_millis(500));
            }
            let (handoff, port) = handoff_opt
                .ok_or_else(|| "timed out waiting for host custom game handoff".to_owned())?;
            let game_addr: SocketAddr = format!("127.0.0.1:{port}")
                .parse()
                .map_err(|e| format!("parse game addr: {e}"))?;
            let game = GameClient::connect(game_addr, &handoff, Arc::clone(&game_schemas))?;
            let entity_wire = game
                .telemetry
                .local_controller
                .and_then(|c| game.telemetry.entities.get(&c))
                .and_then(|e| e.possessed_body);
            wire_peers.push(WirePeerSlot {
                role,
                name,
                team: role.default_team(),
                lobby: host_lobby,
                game,
                entity_wire,
            });
        }
        for (role, name, mut lobby) in iter {
            let _hide = hide_process_window(client_pid);
            let (handoff, port) = lobby.receive_handoff(Duration::from_secs(25))?;
            let game_addr: SocketAddr = format!("127.0.0.1:{port}")
                .parse()
                .map_err(|e| format!("parse game addr: {e}"))?;
            let game = GameClient::connect(game_addr, &handoff, Arc::clone(&game_schemas))?;
            let entity_wire = game
                .telemetry
                .local_controller
                .and_then(|c| game.telemetry.entities.get(&c))
                .and_then(|e| e.possessed_body);
            wire_peers.push(WirePeerSlot {
                role,
                name,
                team: role.default_team(),
                lobby,
                game,
                entity_wire,
            });
        }

        let server_log_cursor = server.recent_logs().len();
        Ok(Self {
            server,
            client_pid,
            _client_guard: client_guard,
            _lua_temp,
            lua_path,
            wire_peers,
            server_log_cursor,
        })
    }

    pub fn client_pid(&self) -> u32 {
        self.client_pid
    }

    pub fn debug_addr(&self) -> Result<std::net::SocketAddrV4, String> {
        self.server
            .endpoints
            .debug_addr
            .ok_or_else(|| "HybridLiveRig server started without debug_addr".to_owned())
    }

    pub fn apply_lua_mod(&self, script: &str) -> Result<String, String> {
        let debug_addr = self.debug_addr()?;
        fs::write(&self.lua_path, script)
            .map_err(|e| format!("write hybrid rig lua {}: {e}", self.lua_path.display()))?;
        crate::p5_calibration::reload_mods(debug_addr)
    }

    pub fn clear_lua_mod(&self) -> Result<(), String> {
        let debug_addr = self.debug_addr()?;
        fs::write(
            &self.lua_path,
            "return { abi = 2, info = { name = \"HybridRigNoop\", version = \"1.0\" }, on_tick = function() return {} end }\n",
        )
        .map_err(|e| format!("clear hybrid rig lua {}: {e}", self.lua_path.display()))?;
        let _reloaded = crate::p5_calibration::reload_mods(debug_addr)?;
        Ok(())
    }

    pub fn find_peer_by_role(&self, role: WirePeerRole) -> Option<usize> {
        self.wire_peers.iter().position(|p| p.role == role)
    }

    pub fn read_actors_json(&self) -> Result<serde_json::Value, String> {
        crate::control::LockstepClient::get_rust_actors(self.debug_addr()?)
    }

    pub fn read_actor(&self, entity: u32) -> Option<([f32; 3], f32, u8)> {
        let addr = self.debug_addr().ok()?;
        crate::l3_client::read_actor_by_entity(addr, entity)
    }

    /// Wait until every connected Wire peer has resolved its possessed body wire entity.
    pub fn wait_for_all_wire_entities(
        &mut self,
        timeout: std::time::Duration,
    ) -> Result<(), String> {
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline {
            self.poll_all_peers(2)?;
            if self.wire_peers.iter().all(|p| p.entity_wire.is_some()) {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let missing: Vec<&str> = self
            .wire_peers
            .iter()
            .filter(|p| p.entity_wire.is_none())
            .map(|p| p.name.as_str())
            .collect();
        Err(format!(
            "timed out waiting for wire peer entity IDs (missing={missing:?})"
        ))
    }

    /// Wait until the hidden `Overwatch.exe` protagonist spawns a player body
    /// distinct from every connected Wire peer.
    pub fn wait_for_protagonist_entity(
        &mut self,
        timeout: std::time::Duration,
    ) -> Result<u32, String> {
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline {
            let _hide = orpheus_launcher::p5_input::hide_process_window(self.client_pid);
            let _polled = self.poll_all_peers(2);
            let wire_set: std::collections::BTreeSet<u32> = self
                .wire_peers
                .iter()
                .filter_map(|p| p.entity_wire)
                .collect();
            if let Ok(players) = self.list_player_actors() {
                if let Some(&(ent, _, _, _)) = players
                    .iter()
                    .find(|(ent, _, _, _)| !wire_set.contains(ent))
                {
                    return Ok(ent);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let players = self.list_player_actors().unwrap_or_default();
        let wire_ids: Vec<Option<u32>> = self.wire_peers.iter().map(|p| p.entity_wire).collect();
        let tail = self.server_log_tail();
        Err(format!(
            "timed out waiting for protagonist entity (players={players:?} wire_ids={wire_ids:?})\n{tail}"
        ))
    }

    /// Find all player actors in the room as `(entity, position, health, team)`.
    pub fn list_player_actors(&self) -> Result<Vec<PlayerActorSummary>, String> {
        let st = self.read_actors_json()?;
        let mut out = Vec::new();
        let Some(rooms) = st["rooms"].as_array() else {
            return Ok(out);
        };
        for room in rooms {
            let Some(actors) = room["actors"].as_array() else {
                continue;
            };
            for actor in actors {
                let is_player = actor["is_player"].as_bool().unwrap_or(false)
                    || actor["player"].as_bool().unwrap_or(false)
                    || actor["kind"].as_str() == Some("player");
                if !is_player {
                    continue;
                }
                if let (Some(ent), Some(p)) =
                    (actor["entity"].as_u64(), actor["position"].as_array())
                {
                    if p.len() == 3 {
                        let pos = [
                            p[0].as_f64().unwrap_or(0.0) as f32,
                            p[1].as_f64().unwrap_or(0.0) as f32,
                            p[2].as_f64().unwrap_or(0.0) as f32,
                        ];
                        let hp = actor["health"].as_f64().unwrap_or(200.0) as f32;
                        let team = actor["team"].as_u64().unwrap_or(0) as u8;
                        out.push((ent as u32, pos, hp, team));
                    }
                }
            }
        }
        Ok(out)
    }

    /// Return the live server log lines appended since `HybridLiveRig::start` finished.
    pub fn server_log_tail(&self) -> String {
        let logs = self.server.recent_logs();
        let slice = logs.get(self.server_log_cursor..).unwrap_or(&logs);
        slice.join("\n")
    }

    /// Fail if the live server log stream emitted any VM kill / incomplete snapshot marker.
    pub fn assert_zero_vm_kills(&self) -> Result<(), String> {
        let tail = self.server_log_tail();
        assert_zero_vm_kills(&tail)
    }

    /// Pump `rounds` UDP poll iterations across every connected Wire peer.
    pub fn poll_all_peers(&mut self, rounds: usize) -> Result<(), String> {
        for _ in 0..rounds {
            for peer in &mut self.wire_peers {
                if let Err(err) = peer.game.send_frame_with_messages(0, 0, 0, 0, 0) {
                    eprintln!("[HybridLiveRig] peer keepalive send failed: {err}");
                }
                let _polled = peer.game.poll_once()?;
                if peer.entity_wire.is_none() {
                    peer.entity_wire = peer
                        .game
                        .telemetry
                        .local_controller
                        .and_then(|c| peer.game.telemetry.entities.get(&c))
                        .and_then(|e| e.possessed_body);
                }
            }
        }
        Ok(())
    }

    /// Return decoded `CombatNotice::Voice` line GUIDs observed by Wire peer `idx`.
    pub fn voice_cues_for_peer(&self, idx: usize) -> Vec<u64> {
        self.wire_peers
            .get(idx)
            .map(|p| p.game.telemetry.voices.iter().map(|v| v.line).collect())
            .unwrap_or_default()
    }

    /// Assert three-perspective voice delivery matrix from real `WireTelemetry` queues.
    pub fn assert_three_way_voice_matrix(
        &self,
        caster_idx: usize,
        ally_idx: usize,
        enemy_idx: usize,
        expected: VoiceMatrixExpectation,
    ) -> Result<(), String> {
        let caster = self.voice_cues_for_peer(caster_idx);
        let ally = self.voice_cues_for_peer(ally_idx);
        let enemy = self.voice_cues_for_peer(enemy_idx);
        assert_three_way_voice_matrix(&caster, &ally, &enemy, expected)
    }

    /// Assert Component 26 team coloring observed by Wire peer `viewer_idx`.
    pub fn assert_team_coloring(
        &self,
        viewer_idx: usize,
        expected_team0: &[u32],
        expected_team1: &[u32],
    ) -> Result<(), String> {
        let viewer = self
            .wire_peers
            .get(viewer_idx)
            .ok_or_else(|| format!("viewer peer index {viewer_idx} out of range"))?;
        assert_component26_team_coloring(&viewer.game.telemetry, expected_team0, expected_team1)
    }
}

/// Fail if a server log slice contains any VM kill / incomplete snapshot / unsupported node marker.
pub fn assert_zero_vm_kills(server_log: &str) -> Result<(), String> {
    const FORBIDDEN_MARKERS: &[&str] = &[
        "SnapshotError::Incomplete",
        "cancel_body_script",
        "runtime_halted",
        "UnsupportedState",
        "UnsupportedAction",
    ];
    let mut hits = Vec::new();
    for (idx, line) in server_log.lines().enumerate() {
        for marker in FORBIDDEN_MARKERS {
            if line.contains(marker) {
                hits.push(format!("line {}: `{marker}` -> {}", idx + 1, line.trim()));
            }
        }
    }
    if !hits.is_empty() {
        return Err(format!("VM kill/incomplete detected:\n{}", hits.join("\n")));
    }
    Ok(())
}

/// Expected delivery matrix across caster, ally, and enemy perspectives (§2.2 / §3).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VoiceMatrixExpectation {
    pub caster_expected: bool,
    pub ally_expected: bool,
    pub enemy_expected: bool,
}

/// Verify three-perspective voice cue delivery strictly matches `expected`.
pub fn assert_three_way_voice_matrix(
    caster_cues: &[u64],
    ally_cues: &[u64],
    enemy_cues: &[u64],
    expected: VoiceMatrixExpectation,
) -> Result<(), String> {
    let checks = [
        ("caster", !caster_cues.is_empty(), expected.caster_expected),
        ("ally", !ally_cues.is_empty(), expected.ally_expected),
        ("enemy", !enemy_cues.is_empty(), expected.enemy_expected),
    ];
    let mut errs = Vec::new();
    for (role, actual, want) in checks {
        if actual != want {
            errs.push(format!("{role}: expected delivered={want}, got {actual}"));
        }
    }
    if !errs.is_empty() {
        return Err(format!(
            "three-way voice matrix mismatch: {}",
            errs.join("; ")
        ));
    }
    Ok(())
}

/// Verify Component 26 team coloring for every listed entity with zero cross-team mis-coloring.
pub fn assert_component26_team_coloring(
    telemetry: &crate::wire_client::WireTelemetry,
    expected_team0: &[u32],
    expected_team1: &[u32],
) -> Result<(), String> {
    let mut errs = Vec::new();
    for &wire in expected_team0 {
        match telemetry.entities.get(&wire).and_then(|e| e.team) {
            Some(0) => {}
            other => errs.push(format!(
                "entity {wire:#x}: expected team Some(0), got {other:?}"
            )),
        }
    }
    for &wire in expected_team1 {
        match telemetry.entities.get(&wire).and_then(|e| e.team) {
            Some(1) => {}
            other => errs.push(format!(
                "entity {wire:#x}: expected team Some(1), got {other:?}"
            )),
        }
    }
    if !errs.is_empty() {
        return Err(format!(
            "Component 26 team coloring mismatch:\n{}",
            errs.join("\n")
        ));
    }
    Ok(())
}
