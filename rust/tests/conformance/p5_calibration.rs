use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, SocketAddrV4, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant};

use orpheus_launcher::p5_input::{
    SC_A, SC_D, SC_E, SC_LSHIFT, SC_Q, SC_S, SC_SPACE, SC_W, VK_A, VK_D, VK_E, VK_Q, VK_S,
    VK_SHIFT, VK_SPACE, VK_W, WindowInputGuard, hide_process_window, post_mouse_to_process_window,
};
use orpheus_launcher::p5_sampler::{
    PointerChain, ProcessModuleInfo, ReadOnlyProcessSampler, find_process_module,
    read_pe_fingerprint,
};
use orpheus_launcher::{LaunchOptions, launch_and_inject_client_with_extra_args};
use serde::{Deserialize, Serialize};

use crate::adapters::{ManagedServer, ServerKind, SpawnOptions, default_runtime_dir};
use crate::control::LockstepClient;
use crate::oracle::{DivergenceSeverity, OracleSource, VerdictV2};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PointerChainSpec {
    pub base_rva: u64,
    pub offsets: Vec<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct P5SamplerProfile {
    pub schema_version: u32,
    pub build: u32,
    pub calibration_status: String,
    pub sample_hz: u32,
    pub pe_time_date_stamp: Option<u32>,
    pub pe_size_of_image: Option<u32>,
    pub g2_pos_chain: Option<PointerChainSpec>,
    pub g2_vel_chain: Option<PointerChainSpec>,
    pub g3_reticle_chain: Option<PointerChainSpec>,
    pub notes: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct P5TapeSample {
    pub tick: u32,
    pub position: [f32; 3],
    pub velocity: Option<[f32; 3]>,
    pub reticle: Option<[f32; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct O4CalibrationResult {
    pub oracle: String,
    pub verdict: VerdictV2,
    pub matched_samples: usize,
    pub mean_err_cm: f64,
    pub p95_err_cm: f64,
    pub max_err_cm: f64,
}

pub fn default_p5_profile_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("conformance")
        .join("v2")
        .join("p5_sampler_profile_104319.json")
}

pub fn load_p5_profile(path: &Path) -> Result<P5SamplerProfile, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))
}

pub fn format_jsonl_tape(samples: &[P5TapeSample]) -> Result<String, String> {
    let mut out = String::new();
    for s in samples {
        let line = serde_json::to_string(s).map_err(|e| format!("serialize sample: {e}"))?;
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

pub fn parse_jsonl_tape(raw: &str) -> Result<Vec<P5TapeSample>, String> {
    let mut samples = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let s: P5TapeSample =
            serde_json::from_str(trimmed).map_err(|e| format!("parse tape line: {e}"))?;
        samples.push(s);
    }
    Ok(samples)
}

pub fn compare_o4_trajectory(
    client_tape: &[P5TapeSample],
    server_tape: &[P5TapeSample],
    profile: &P5SamplerProfile,
) -> O4CalibrationResult {
    let oracle = OracleSource::O4RetailClient.tag();
    if profile.calibration_status != "verified"
        || profile.g2_pos_chain.is_none()
        || profile.pe_time_date_stamp.is_none()
    {
        return O4CalibrationResult {
            oracle,
            verdict: VerdictV2::NotObservable {
                capability: "cap.p5_o4_calibrated_offsets".to_owned(),
            },
            matched_samples: 0,
            mean_err_cm: 0.0,
            p95_err_cm: 0.0,
            max_err_cm: 0.0,
        };
    }

    let mut errs_cm = Vec::new();
    for c in client_tape {
        if let Some(s) = server_tape.iter().find(|s| s.tick == c.tick) {
            let dx = f64::from(c.position[0] - s.position[0]);
            let dy = f64::from(c.position[1] - s.position[1]);
            let dz = f64::from(c.position[2] - s.position[2]);
            let dist_cm = (dx * dx + dy * dy + dz * dz).sqrt() * 100.0;
            errs_cm.push(dist_cm);
        }
    }
    if errs_cm.is_empty() {
        return O4CalibrationResult {
            oracle,
            verdict: VerdictV2::SetupFailed,
            matched_samples: 0,
            mean_err_cm: 0.0,
            p95_err_cm: 0.0,
            max_err_cm: 0.0,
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
        VerdictV2::ExactParity
    } else if max_err_cm <= 5.0 {
        VerdictV2::Divergence(DivergenceSeverity::Low)
    } else if max_err_cm <= 20.0 {
        VerdictV2::Divergence(DivergenceSeverity::Medium)
    } else {
        VerdictV2::Divergence(DivergenceSeverity::High)
    };

    O4CalibrationResult {
        oracle,
        verdict,
        matched_samples,
        mean_err_cm,
        p95_err_cm,
        max_err_cm,
    }
}

pub fn check_g4_determinism(tape_a: &[P5TapeSample], tape_b: &[P5TapeSample]) -> bool {
    if tape_a.len() != tape_b.len() {
        return false;
    }
    tape_a.iter().zip(tape_b.iter()).all(|(a, b)| {
        a.tick == b.tick
            && a.position.map(f32::to_bits) == b.position.map(f32::to_bits)
            && a.reticle.map(|r| r.map(f32::to_bits)) == b.reticle.map(|r| r.map(f32::to_bits))
    })
}

pub fn run_p5_readiness_probe() -> Result<PathBuf, String> {
    let profile = load_p5_profile(&default_p5_profile_path())?;
    let game_path_file = std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("ORPHEUS").join("game_path.txt"));

    let game_exe = game_path_file
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| PathBuf::from(s.trim()));

    let pe_summary = match game_exe.as_ref().filter(|p| p.is_file()) {
        Some(exe) => match orpheus_launcher::p5_sampler::read_pe_fingerprint(exe) {
            Ok(fp) => format!(
                "FOUND `{}` (`TimeDateStamp=0x{:08X}`, `SizeOfImage=0x{:08X}`)",
                exe.display(),
                fp.time_date_stamp,
                fp.size_of_image
            ),
            Err(e) => format!("ERROR reading `{}`: {e}", exe.display()),
        },
        None => format!("NOT_FOUND ({game_exe:?})"),
    };

    let self_attach_ok =
        orpheus_launcher::p5_sampler::ReadOnlyProcessSampler::attach_readonly(std::process::id())
            .is_ok();

    let o4 = compare_o4_trajectory(&[], &[], &profile);
    let mut md = String::new();
    md.push_str("# ORPHEUS 104319 Conformance V2 閳?Stage D P5 Passive Sampler Readiness\n\n");
    md.push_str(&format!(
        "- Profile: `calibration_status={}`, `build={}`, `sample_hz={}`\n",
        profile.calibration_status, profile.build, profile.sample_hz
    ));
    md.push_str(&format!("- Client PE Probe: {pe_summary}\n"));
    md.push_str(&format!(
        "- Win32 Read-Only Self-Process Attach (`PROCESS_VM_READ | PROCESS_QUERY_INFORMATION`): `{self_attach_ok}`\n"
    ));
    md.push_str(&format!(
        "- O4 Degradation Verdict (while uncalibrated): `{}`\n",
        o4.verdict.label()
    ));

    let out_dir = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"));
    let _ = (fs::create_dir_all(&out_dir)).ok();
    let out_path = out_dir.join("CONFORMANCE_STAGE_D_P5_REPORT.md");
    fs::write(&out_path, &md).map_err(|e| format!("write Stage D report: {e}"))?;
    println!("{md}");
    if pe_summary.starts_with("NOT_FOUND") || pe_summary.starts_with("ERROR") {
        return Err(format!("P5 readiness probe failed: {pe_summary}"));
    }
    if !self_attach_ok {
        return Err("P5 readiness probe failed: self-process read-only attach failed".to_owned());
    }
    Ok(out_path)
}

struct ChildGuard(Option<Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = (child.kill()).ok();
            let _ = (child.wait()).ok();
        }
    }
}

fn read_first_player_actor(debug_addr: SocketAddrV4) -> Option<([f32; 3], [f32; 3])> {
    let state = LockstepClient::get_rust_state(debug_addr).ok()?;
    for room in state["rooms"].as_array()? {
        if let Some(actors) = room["actors"].as_array() {
            for actor in actors {
                if actor["kind"].as_str() == Some("player") {
                    let pos = actor["position"].as_array()?;
                    if pos.len() == 3 {
                        let p = [
                            pos[0].as_f64().unwrap_or(0.0) as f32,
                            pos[1].as_f64().unwrap_or(0.0) as f32,
                            pos[2].as_f64().unwrap_or(0.0) as f32,
                        ];
                        let vel = actor["velocity"]
                            .as_array()
                            .filter(|v| v.len() == 3)
                            .map(|v| {
                                [
                                    v[0].as_f64().unwrap_or(0.0) as f32,
                                    v[1].as_f64().unwrap_or(0.0) as f32,
                                    v[2].as_f64().unwrap_or(0.0) as f32,
                                ]
                            })
                            .unwrap_or([0.0; 3]);
                        return Some((p, vel));
                    }
                }
            }
        }
    }
    None
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub(crate) fn reload_mods(debug_addr: SocketAddrV4) -> Result<String, String> {
    let mut stream =
        TcpStream::connect_timeout(&SocketAddr::V4(debug_addr), Duration::from_secs(3))
            .map_err(|e| format!("connect {debug_addr}: {e}"))?;
    let _ = (stream.set_read_timeout(Some(Duration::from_secs(3)))).ok();
    let req = format!(
        "POST /api/control/reload-mods HTTP/1.1\r\nHost: {debug_addr}\r\nOrigin: http://{debug_addr}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write reload-mods: {e}"))?;
    let mut resp = String::new();
    let _ = (stream.read_to_string(&mut resp)).ok();
    if !resp.starts_with("HTTP/1.1 200") && !resp.starts_with("HTTP/1.0 200") {
        return Err(format!("reload-mods failed: {resp}"));
    }
    Ok(resp)
}

pub fn run_p5_live_retail_calibration() -> Result<PathBuf, String> {
    let profile_path = default_p5_profile_path();
    let mut profile = load_p5_profile(&profile_path)?;
    let game_path_file = std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("ORPHEUS").join("game_path.txt"))
        .ok_or_else(|| "LOCALAPPDATA unset".to_owned())?;
    let exe_path = PathBuf::from(
        fs::read_to_string(&game_path_file)
            .map_err(|e| format!("read {}: {e}", game_path_file.display()))?
            .trim()
            .trim_start_matches('\u{feff}')
            .trim_matches('"'),
    );
    if !exe_path.is_file() {
        return Err(format!("Overwatch.exe not found at {}", exe_path.display()));
    }
    let fp = read_pe_fingerprint(&exe_path).map_err(|e| format!("read PE: {e}"))?;
    let game_install = exe_path
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();

    let out_dir = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"));
    let _ = (fs::create_dir_all(&out_dir)).ok();
    let out_path = out_dir.join("CONFORMANCE_STAGE_D_P5_REPORT.md");

    let mut _srv_guard: Option<ManagedServer> = None;
    let mut _client_guard = ChildGuard(None);
    let mut relay_rpc_port: Option<u16> = None;
    let _tmp_dir = tempfile::TempDir::new().map_err(|e| format!("tempdir: {e}"))?;
    let lua_path = _tmp_dir.path().join("p5_calibrate.lua");

    let debug_addr: SocketAddrV4 = if let Ok(raw) = std::env::var("ORPHEUS_P5_DEBUG_ADDR") {
        raw.parse()
            .map_err(|e| format!("ORPHEUS_P5_DEBUG_ADDR: {e}"))?
    } else {
        let lua_src = r#"
return {
  abi = 2,
  info = { name = "P5 Calibration", version = "1.0" },
  on_tick = function(ctx, dt) return {} end
}
"#;
        fs::write(&lua_path, lua_src).map_err(|e| format!("write lua: {e}"))?;
        let srv = ManagedServer::spawn_with_env(
            ServerKind::CurrentRust,
            &default_runtime_dir(),
            &SpawnOptions {
                mod_script: Some(lua_path.clone()),
                enable_lockstep: true,
            },
            &[("ORPHEUS_AUTO_PRACTICE", "1")],
        )?;
        let d_addr = srv
            .endpoints
            .debug_addr
            .ok_or_else(|| "ManagedServer missing debug_addr".to_owned())?;
        let launch_opts = LaunchOptions {
            game_install,
            relay_dll: None,
            server_host: Some("127.0.0.1".to_owned()),
            stall_port: srv.endpoints.stall_port,
            rpc_port: srv.endpoints.rpc_port,
            lobby_port: Some(srv.endpoints.lobby_addr.port()),
            locale: None,
            region: None,
            windowed: true,
            max_fps: Some(62),
            tournament: false,
            repo_root: Some(PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
        };
        relay_rpc_port = Some(srv.endpoints.rpc_port);
        let extra_args = vec![
            "--QuickLogin".to_owned(),
            "--tank_windowResX=320".to_owned(),
            "--tank_windowResY=240".to_owned(),
            "--tank_windowPosX=-32000".to_owned(),
            "--tank_windowPosY=-32000".to_owned(),
        ];
        let child = launch_and_inject_client_with_extra_args(&launch_opts, &extra_args)
            .map_err(|e| format!("launch_and_inject_client_with_extra_args: {e}"))?;
        _client_guard = ChildGuard(Some(child));
        _srv_guard = Some(srv);
        d_addr
    };

    let mod_deadline = Instant::now() + Duration::from_secs(15);
    let mod_info = loop {
        match find_process_module("Overwatch.exe") {
            Ok(Some(info)) => break info,
            Ok(None) if Instant::now() < mod_deadline => {
                std::thread::sleep(Duration::from_millis(250));
            }
            Ok(None) => return Err("Overwatch.exe process/module not found within 15s".to_owned()),
            Err(e) if Instant::now() < mod_deadline => {
                let _ = e;
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(e) => return Err(format!("find_process_module: {e}")),
        }
    };

    let sampler = ReadOnlyProcessSampler::attach_readonly(mod_info.pid)
        .map_err(|e| format!("attach_readonly(pid={}): {e}", mod_info.pid))?;
    let regions = sampler
        .enumerate_readable_regions()
        .map_err(|e| format!("enumerate_readable_regions: {e}"))?;
    eprintln!(
        "[P5] Attached read-only to Overwatch.exe PID={} base=0x{:X} size=0x{:X} readable_regions={}",
        mod_info.pid,
        mod_info.module_base,
        mod_info.module_size,
        regions.len()
    );

    let wait_secs: u64 = std::env::var("ORPHEUS_P5_WAIT_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let wait_start = Instant::now();
    let mut last_log = Instant::now();
    let spawn_deadline = wait_start + Duration::from_secs(wait_secs);
    let summarize_state = || -> String {
        LockstepClient::get_rust_state(debug_addr)
            .map(|st| {
                let rooms = st["rooms"].as_array().map_or(0, Vec::len);
                let actors: Vec<String> = st["rooms"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(|r| r["actors"].as_array().into_iter().flatten())
                    .filter_map(|a| a["kind"].as_str().map(str::to_owned))
                    .collect();
                format!("rooms={rooms} actors={actors:?}")
            })
            .unwrap_or_else(|e| format!("state_err={e}"))
    };
    let (p0, _) = loop {
        if let Some(actor) = read_first_player_actor(debug_addr) {
            break actor;
        }
        if last_log.elapsed() >= Duration::from_secs(5) {
            eprintln!(
                "[P5] wait={}s {}",
                wait_start.elapsed().as_secs(),
                summarize_state()
            );
            last_log = Instant::now();
        }
        if Instant::now() >= spawn_deadline {
            let state_summary = summarize_state();
            let logs_tail: Vec<String> = _srv_guard
                .as_ref()
                .map(|s| s.recent_logs().into_iter().rev().take(10).collect())
                .unwrap_or_default();
            let wfd_tail: Vec<String> = relay_rpc_port
                .and_then(|port| {
                    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("target")
                        .join("playtest")
                        .join("log")
                        .join(format!("wfd-{port}.log"));
                    fs::read_to_string(p).ok()
                })
                .map(|raw| raw.lines().rev().take(12).map(str::to_owned).collect())
                .unwrap_or_default();
            let md = format!(
                "# ORPHEUS 104319 Conformance V2 閳?Stage D P5 Live Calibration\n\n\
                 - Client PE: `{}` (`TimeDateStamp=0x{:08X}`, `SizeOfImage=0x{:08X}`)\n\
                 - Read-Only Attach: `true` (`PID={}`, `module_base=0x{:X}`, `readable_regions={}`)\n\
                 - Status: `AWAITING_UI_PRACTICE_RANGE_ENTRY` ({state_summary}; wait={wait_secs}s)\n",
                exe_path.display(),
                fp.time_date_stamp,
                fp.size_of_image,
                mod_info.pid,
                mod_info.module_base,
                regions.len()
            );
            let _ = (fs::write(&out_path, &md)).ok();
            return Err(format!(
                "AWAITING_UI_PRACTICE_RANGE_ENTRY: Overwatch.exe attached read-only cleanly (PID={}, regions={}), {state_summary}, logs_tail={logs_tail:?}, wfd_tail={wfd_tail:?}",
                mod_info.pid,
                regions.len()
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    };

    std::thread::sleep(Duration::from_millis(1500));
    let p0 = read_first_player_actor(debug_addr)
        .map(|(p, _)| p)
        .unwrap_or(p0);
    let scan_targets = [
        (p0, 0.50_f32),
        ([p0[0], p0[1] + 0.85, p0[2]], 0.50),
        ([p0[0], p0[1] + 1.50, p0[2]], 0.50),
        ([p0[0], p0[2], p0[1]], 0.50),
        ([-p0[0], p0[1], p0[2]], 0.50),
    ];
    let mut buckets = sampler
        .scan_vec3_multi(&scan_targets, 16384)
        .map_err(|e| format!("scan_vec3_multi P0: {e}"))?;
    let counts0: Vec<usize> = buckets.iter().map(Vec::len).collect();
    eprintln!("[P5] stage=0 server_pos={p0:?} counts={counts0:?}");

    let mut stage_counts = vec![counts0];
    let targets = [
        [46.565_f32, 1.0, 42.148],
        [58.565_f32, 1.0, 44.148],
        [60.565_f32, 2.720, 20.148],
    ];
    let mut last_server_p = p0;
    for (idx, tgt) in targets.into_iter().enumerate() {
        let tp_lua = format!(
            "return {{\n  abi = 2,\n  info = {{ name = \"P5 Calibration\", version = \"1.0\" }},\n  on_tick = function(ctx, dt)\n    local p = ctx.players[1]\n    if p == nil or p.entity == nil or p.entity == 0 or not p.alive then return {{}} end\n    local dx = p.position[1] - ({:.4})\n    local dz = p.position[3] - ({:.4})\n    if dx * dx + dz * dz > 0.25 then\n      return {{ {{ kind = \"teleport\", entity = p.entity, position = {{ {:.4}, {:.4}, {:.4} }} }} }}\n    end\n    return {{}}\n  end\n}}\n",
            tgt[0], tgt[2], tgt[0], tgt[1], tgt[2]
        );
        fs::write(&lua_path, tp_lua).map_err(|e| format!("write tp lua: {e}"))?;
        reload_mods(debug_addr)?;

        let stage_deadline = Instant::now() + Duration::from_secs(6);
        let cur_p = loop {
            if let Some((pos, _)) = read_first_player_actor(debug_addr) {
                if dist3(pos, tgt) < 2.0 {
                    break pos;
                }
            }
            if Instant::now() >= stage_deadline {
                break tgt;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        last_server_p = cur_p;
        std::thread::sleep(Duration::from_millis(700));
        let filter_targets = [
            cur_p,
            [cur_p[0], cur_p[1] + 0.85, cur_p[2]],
            [cur_p[0], cur_p[1] + 1.50, cur_p[2]],
            [cur_p[0], cur_p[2], cur_p[1]],
            [-cur_p[0], cur_p[1], cur_p[2]],
        ];
        for (b_idx, f_tgt) in filter_targets.into_iter().enumerate() {
            buckets[b_idx] = sampler.filter_vec3_candidates(&buckets[b_idx], f_tgt, 0.55);
        }
        let counts_n: Vec<usize> = buckets.iter().map(Vec::len).collect();
        eprintln!(
            "[P5] stage={} server_pos={cur_p:?} counts={counts_n:?}",
            idx + 1
        );
        stage_counts.push(counts_n);
    }

    let bucket_names = ["feet_xyz", "center_xyz", "eye_xyz", "feet_xzy", "neg_x_xyz"];
    let mut chosen_idx = 0usize;
    for (idx, b) in buckets.iter().enumerate() {
        if !b.is_empty() {
            chosen_idx = idx;
            break;
        }
    }
    let bucket_label = bucket_names[chosen_idx];
    let survivors = std::mem::take(&mut buckets[chosen_idx]);
    let remap = |raw: [f32; 3]| -> [f32; 3] {
        match chosen_idx {
            3 => [raw[0], raw[2], raw[1]],
            4 => [-raw[0], raw[1], raw[2]],
            _ => raw,
        }
    };
    for &addr in survivors.iter().take(8) {
        if let Ok(v) = sampler.read_vec3(addr) {
            eprintln!(
                "[P5] survivor[{bucket_label}] 0x{addr:X} client={v:?} server_p3={last_server_p:?}"
            );
        }
    }

    // Dynamic impulse arc to distinguish live mover from static caches and measure O4 error
    let probe_addrs: Vec<u64> = survivors.iter().copied().take(16).collect();
    let y_biases: Vec<f32> = probe_addrs
        .iter()
        .map(|&addr| {
            sampler
                .read_vec3(addr)
                .ok()
                .map_or(0.0, |v| remap(v)[1] - last_server_p[1])
        })
        .collect();
    if !probe_addrs.is_empty() {
        let imp_lua = r#"
local start_tick = nil
local did_1 = false
local did_2 = false
return {
  abi = 2,
  info = { name = "P5 Impulse", version = "1.0" },
  on_tick = function(ctx, dt)
    local p = ctx.players[1]
    if p == nil or p.entity == nil or p.entity == 0 or not p.alive then return {} end
    if start_tick == nil then start_tick = ctx.tick end
    local elapsed = ctx.tick - start_tick
    if not did_1 then
      did_1 = true
      return { { kind = "apply_impulse", entity = p.entity, velocity = { 6.0, 4.0, -3.0 } } }
    elseif elapsed >= 90 and not did_2 then
      did_2 = true
      return { { kind = "apply_impulse", entity = p.entity, velocity = { -5.0, 3.0, 4.0 } } }
    end
    return {}
  end
}
"#;
        let _ = (fs::write(&lua_path, imp_lua)).ok();
        let _ = (reload_mods(debug_addr)).ok();
    }

    let mut per_addr_samples: Vec<Vec<(u32, [f32; 3])>> = vec![Vec::new(); probe_addrs.len()];
    let mut server_tape = Vec::new();
    let mut server_travel_m: f32 = 0.0;
    if !probe_addrs.is_empty() {
        for tick in 0..250u32 {
            if let Some((s_pos, s_vel)) = read_first_player_actor(debug_addr) {
                server_travel_m = server_travel_m.max(dist3(s_pos, last_server_p));
                server_tape.push(P5TapeSample {
                    tick,
                    position: s_pos,
                    velocity: Some(s_vel),
                    reticle: None,
                });
                for (i, &addr) in probe_addrs.iter().enumerate() {
                    if let Ok(raw) = sampler.read_vec3(addr) {
                        let mut c_pos = remap(raw);
                        c_pos[1] -= y_biases[i];
                        per_addr_samples[i].push((tick, c_pos));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    let mut best_i = 0usize;
    let mut best_score = f64::INFINITY;
    let mut best_moved_i: Option<usize> = None;
    let mut best_moved_score = f64::INFINITY;
    for (i, samples) in per_addr_samples.iter().enumerate() {
        if samples.is_empty() {
            continue;
        }
        let start_c = samples[0].1;
        let travel = samples
            .iter()
            .map(|&(_, p)| dist3(p, start_c))
            .fold(0.0_f32, f32::max);
        let mut sum_cm = 0.0_f64;
        let mut count = 0usize;
        for &(tick, c_pos) in samples {
            if let Some(s) = server_tape.iter().find(|s| s.tick == tick) {
                sum_cm += f64::from(dist3(c_pos, s.position)) * 100.0;
                count += 1;
            }
        }
        if count == 0 {
            continue;
        }
        let mean_cm = sum_cm / count as f64;
        if mean_cm < best_score {
            best_score = mean_cm;
            best_i = i;
        }
        if travel >= 0.5 && mean_cm < best_moved_score {
            best_moved_score = mean_cm;
            best_moved_i = Some(i);
        }
    }
    let chosen_addr_idx = best_moved_i.unwrap_or(best_i);
    let y_bias = y_biases.get(chosen_addr_idx).copied().unwrap_or(0.0);
    let best_addr = probe_addrs.get(chosen_addr_idx).copied();
    let client_tape: Vec<P5TapeSample> = per_addr_samples
        .get(chosen_addr_idx)
        .map(|samples| {
            samples
                .iter()
                .map(|&(tick, position)| P5TapeSample {
                    tick,
                    position,
                    velocity: None,
                    reticle: None,
                })
                .collect()
        })
        .unwrap_or_default();

    let mut vel_offset: Option<i64> = None;
    if let (Some(addr), Some((_, s_vel))) = (best_addr, read_first_player_actor(debug_addr)) {
        if (s_vel[0] * s_vel[0] + s_vel[1] * s_vel[1] + s_vel[2] * s_vel[2]) > 1.0 {
            for rel in (-0x80i64..=0x80i64).step_by(4) {
                if rel == 0 {
                    continue;
                }
                if let Some(probe_addr) = addr.checked_add_signed(rel) {
                    if let Ok(pv) = sampler.read_vec3(probe_addr) {
                        if dist3(pv, s_vel) < 1.5 {
                            vel_offset = Some(rel);
                            break;
                        }
                    }
                }
            }
        }
    }

    let mut ranked_addrs = probe_addrs.clone();
    if let Some(ba) = best_addr {
        ranked_addrs.retain(|&a| a != ba);
        ranked_addrs.insert(0, ba);
    }
    let chains: Vec<PointerChain> = if ranked_addrs.is_empty() {
        Vec::new()
    } else {
        sampler
            .find_static_pointer_chains(
                mod_info.module_base,
                mod_info.module_size,
                &ranked_addrs[..ranked_addrs.len().min(8)],
                0x2000,
                3,
                16,
            )
            .unwrap_or_default()
    };

    if let Some(first_chain) = chains.first() {
        profile.calibration_status = "verified".to_owned();
        profile.pe_time_date_stamp = Some(fp.time_date_stamp);
        profile.pe_size_of_image = Some(fp.size_of_image);
        profile.g2_pos_chain = Some(PointerChainSpec {
            base_rva: first_chain.base_rva,
            offsets: first_chain.offsets.clone(),
        });
        if let Ok(json) = serde_json::to_string_pretty(&profile) {
            let _ = (fs::write(&profile_path, json)).ok();
        }
    }

    let o4 = compare_o4_trajectory(&client_tape, &server_tape, &profile);

    let md = format!(
        "# ORPHEUS 104319 Conformance V2 閳?Stage D P5 Live Calibration & Prediction Error\n\n\
         - Client PE: `{}` (`TimeDateStamp=0x{:08X}`, `SizeOfImage=0x{:08X}`)\n\
         - Read-Only Attach: `true` (`PID={}`, `module_base=0x{:X}`, `readable_regions={}`)\n\
         - 4-Point Stage Counts `(feet_xyz, center_xyz, eye_xyz, feet_xzy, neg_x_xyz)`: `{stage_counts:?}`\n\
         - Surviving `g2_pos` Addresses (`bucket={bucket_label}`, `best_addr={best_addr:?}`, `y_bias={y_bias:.4}`, `vel_offset={vel_offset:?}`, `server_travel_m={server_travel_m:.2}`): `{}`\n\
         - Static Pointer Chains Discovered: `{}` (`{chains:?}`)\n\
         - Live 62 Hz `O4` Comparison: `verdict={}` `matched_samples={}` `mean_err_cm={:.2}` `p95_err_cm={:.2}` `max_err_cm={:.2}`\n",
        exe_path.display(),
        fp.time_date_stamp,
        fp.size_of_image,
        mod_info.pid,
        mod_info.module_base,
        regions.len(),
        survivors.len(),
        chains.len(),
        o4.verdict.label(),
        o4.matched_samples,
        o4.mean_err_cm,
        o4.p95_err_cm,
        o4.max_err_cm
    );
    fs::write(&out_path, &md).map_err(|e| format!("write Stage D report: {e}"))?;
    println!("{md}");
    if survivors.is_empty() || chains.is_empty() {
        return Err(format!(
            "P5 live calibration failed: survivors={} chains={} (see {})",
            survivors.len(),
            chains.len(),
            out_path.display()
        ));
    }
    if matches!(
        o4.verdict,
        VerdictV2::SetupFailed
            | VerdictV2::NotObservable { .. }
            | VerdictV2::Divergence(DivergenceSeverity::High)
    ) {
        return Err(format!(
            "P5 live calibration O4 failed: verdict={} matched={} mean={:.2}cm max={:.2}cm (see {})",
            o4.verdict.label(),
            o4.matched_samples,
            o4.mean_err_cm,
            o4.max_err_cm,
            out_path.display()
        ));
    }
    Ok(out_path)
}

pub(crate) type PlayerActorWithTick = (u64, [f32; 3], [f32; 3], String, u32);

pub(crate) fn read_first_player_actor_with_tick(
    debug_addr: SocketAddrV4,
) -> Option<PlayerActorWithTick> {
    let state = LockstepClient::get_rust_actors(debug_addr).ok()?;
    for room in state["rooms"].as_array()? {
        let room_hex = room["id"].as_str()?.to_owned();
        let sim_tick = room["sim_tick"].as_u64().unwrap_or(0) as u32;
        if let Some(actors) = room["actors"].as_array() {
            for actor in actors {
                if actor["kind"].as_str() == Some("player") {
                    let ent = actor["entity"].as_u64().unwrap_or(0);
                    let pos = actor["position"].as_array()?;
                    if pos.len() == 3 {
                        let p = [
                            pos[0].as_f64().unwrap_or(0.0) as f32,
                            pos[1].as_f64().unwrap_or(0.0) as f32,
                            pos[2].as_f64().unwrap_or(0.0) as f32,
                        ];
                        let vel = actor["velocity"]
                            .as_array()
                            .filter(|v| v.len() == 3)
                            .map(|v| {
                                [
                                    v[0].as_f64().unwrap_or(0.0) as f32,
                                    v[1].as_f64().unwrap_or(0.0) as f32,
                                    v[2].as_f64().unwrap_or(0.0) as f32,
                                ]
                            })
                            .unwrap_or([0.0; 3]);
                        return Some((ent, p, vel, room_hex, sim_tick));
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn read_first_player_actor_full(
    debug_addr: SocketAddrV4,
) -> Option<(u64, [f32; 3], [f32; 3], String)> {
    read_first_player_actor_with_tick(debug_addr).map(|(e, p, v, h, _)| (e, p, v, h))
}

pub(crate) fn read_room_pets(debug_addr: SocketAddrV4) -> Vec<serde_json::Value> {
    LockstepClient::get_rust_state(debug_addr)
        .ok()
        .and_then(|s| s["rooms"].as_array().cloned())
        .into_iter()
        .flatten()
        .flat_map(|r| r["pets"].as_array().cloned().unwrap_or_default())
        .collect()
}

pub(crate) fn read_room_barriers(debug_addr: SocketAddrV4) -> Vec<serde_json::Value> {
    LockstepClient::get_rust_state(debug_addr)
        .ok()
        .and_then(|s| s["rooms"].as_array().cloned())
        .into_iter()
        .flatten()
        .flat_map(|r| r["barriers"].as_array().cloned().unwrap_or_default())
        .collect()
}

pub(crate) fn read_room_explosions(debug_addr: SocketAddrV4) -> Vec<serde_json::Value> {
    LockstepClient::get_rust_state(debug_addr)
        .ok()
        .and_then(|s| s["rooms"].as_array().cloned())
        .into_iter()
        .flatten()
        .flat_map(|r| {
            r["recent_explosions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .collect()
}

pub(crate) fn dist_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

pub(crate) fn is_sane_world_pos(p: [f32; 3], anchor: [f32; 3], max_dist: f32) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() < 500.0) && dist3(p, anchor) <= max_dist
}

fn clear_mod_to_noop(debug_addr: SocketAddrV4, lua_path: &Path) -> Result<(), String> {
    let noop = r#"
return {
  abi = 2,
  info = { name = "P5 Noop", version = "1.0" },
  on_tick = function(ctx, dt) return {} end
}
"#;
    fs::write(lua_path, noop).map_err(|e| format!("write noop lua: {e}"))?;
    reload_mods(debug_addr)?;
    Ok(())
}

pub(crate) fn teleport_and_clear(
    debug_addr: SocketAddrV4,
    lua_path: &Path,
    tgt: [f32; 3],
    ult_percent: Option<f64>,
    reset_cooldowns: bool,
) -> Result<[f32; 3], String> {
    teleport_and_clear_entity(
        debug_addr,
        lua_path,
        tgt,
        ult_percent,
        reset_cooldowns,
        None,
    )
}

pub(crate) fn teleport_and_clear_entity(
    debug_addr: SocketAddrV4,
    lua_path: &Path,
    tgt: [f32; 3],
    ult_percent: Option<f64>,
    reset_cooldowns: bool,
    target_entity: Option<u32>,
) -> Result<[f32; 3], String> {
    let ult_line = ult_percent
        .map(|u| format!("table.insert(actions, {{ kind = \"set_ult_charge\", entity = p.entity, percent = {u:.1} }})\n"))
        .unwrap_or_default();
    let cd_line = if reset_cooldowns {
        "table.insert(actions, { kind = \"reset_cooldowns\", entity = p.entity })\n"
    } else {
        ""
    };
    let select_player = if let Some(ent) = target_entity {
        format!(
            "local p = nil\n    for _, pl in ipairs(ctx.players) do\n      if pl ~= nil and pl.entity == {ent} then p = pl break end\n    end"
        )
    } else {
        "local p = ctx.players[1]".to_owned()
    };
    let tp_lua = format!(
        "local did_extra = false\nreturn {{\n  abi = 2,\n  info = {{ name = \"P5 Teleport\", version = \"1.0\" }},\n  on_tick = function(ctx, dt)\n    {select_player}\n    if p == nil or p.entity == nil or p.entity == 0 or not p.alive then return {{}} end\n    local actions = {{}}\n    local dx = p.position[1] - ({:.4})\n    local dy = p.position[2] - ({:.4})\n    local dz = p.position[3] - ({:.4})\n    if dx * dx + dy * dy + dz * dz > 0.25 then\n      table.insert(actions, {{ kind = \"teleport\", entity = p.entity, position = {{ {:.4}, {:.4}, {:.4} }} }})\n    end\n    if not did_extra then\n      did_extra = true\n      {ult_line}{cd_line}    end\n    return actions\n  end\n}}\n",
        tgt[0], tgt[1], tgt[2], tgt[0], tgt[1], tgt[2]
    );
    let read_target = || {
        if let Some(ent) = target_entity {
            crate::l3_client::read_actor_by_entity(debug_addr, ent).map(|(p, _, _)| p)
        } else {
            read_first_player_actor_full(debug_addr).map(|(_, p, _, _)| p)
        }
    };
    let mut last_actual = tgt;
    let mut last_err = 0.0f32;
    for attempt in 0..8 {
        fs::write(lua_path, &tp_lua).map_err(|e| format!("write tp lua: {e}"))?;
        reload_mods(debug_addr)?;
        let deadline = Instant::now() + Duration::from_secs(12);
        let cur_p = loop {
            if let Some(pos) = read_target() {
                if dist3(pos, tgt) < 0.55 {
                    break pos;
                }
            }
            if Instant::now() >= deadline {
                break read_target().unwrap_or(tgt);
            }
            std::thread::sleep(Duration::from_millis(80));
        };
        std::thread::sleep(Duration::from_millis(40));
        clear_mod_to_noop(debug_addr, lua_path)?;
        std::thread::sleep(Duration::from_millis(450));
        let mut actual_pos = read_target().unwrap_or(cur_p);
        let mut err = dist3(actual_pos, tgt);
        if err < 2.0 {
            // Confirm position has settled (no lingering Charge/Boosters momentum).
            std::thread::sleep(Duration::from_millis(150));
            let settled_pos = read_target().unwrap_or(actual_pos);
            if dist3(settled_pos, actual_pos) < 0.05 && dist3(settled_pos, tgt) < 2.0 {
                return Ok(settled_pos);
            }
            actual_pos = settled_pos;
            err = dist3(actual_pos, tgt);
        }
        last_actual = actual_pos;
        last_err = err;
        if attempt + 1 < 8 {
            eprintln!(
                "[P5] teleport retry {}/8: target={tgt:?} actual={actual_pos:?} dist={err:.3}m",
                attempt + 1
            );
            std::thread::sleep(Duration::from_millis(600));
        }
    }
    Err(format!(
        "TELEPORT_FAILED: target={tgt:?} actual={last_actual:?} dist={last_err:.3}m"
    ))
}

pub(crate) fn swap_hero_and_wait(
    debug_addr: SocketAddrV4,
    lua_path: &Path,
    hero_name: &str,
    prev_entity: u64,
) -> Result<u64, String> {
    let swap_lua = format!(
        "local done = false\nreturn {{\n  abi = 2,\n  info = {{ name = \"P5 Swap\", version = \"1.0\" }},\n  on_tick = function(ctx, dt)\n    local p = ctx.players[1]\n    if p == nil or p.entity == nil or p.entity == 0 or done then return {{}} end\n    done = true\n    return {{ {{ kind = \"set_hero\", entity = p.entity, hero = \"{hero_name}\" }} }}\n  end\n}}\n"
    );
    fs::write(lua_path, swap_lua).map_err(|e| format!("write swap lua: {e}"))?;
    reload_mods(debug_addr)?;
    let deadline = Instant::now() + Duration::from_secs(6);
    let new_ent = loop {
        if let Some((ent, _, _, _)) = read_first_player_actor_full(debug_addr) {
            if ent != 0 && ent != prev_entity {
                break ent;
            }
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "set_hero({hero_name}) timed out waiting for new entity (prev={prev_entity})"
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    clear_mod_to_noop(debug_addr, lua_path)?;
    std::thread::sleep(Duration::from_millis(1200));
    Ok(new_ent)
}

pub(crate) fn calibrate_feet_candidates(
    sampler: &ReadOnlyProcessSampler,
    debug_addr: SocketAddrV4,
    lua_path: &Path,
    waypoints: &[[f32; 3]],
) -> Result<Vec<u64>, String> {
    std::thread::sleep(Duration::from_millis(450));
    let p0 = read_first_player_actor_full(debug_addr)
        .map(|(_, p, _, _)| p)
        .ok_or_else(|| "missing player actor for P0 scan".to_owned())?;
    eprintln!("[P5] scanning P0={p0:?}...");
    let mut cands = sampler
        .scan_vec3_candidates(p0, 0.55, 65536)
        .map_err(|e| format!("scan_vec3_candidates P0: {e}"))?;
    eprintln!("[P5] calibrate P0={p0:?} initial_cands={}", cands.len());
    if cands.is_empty() {
        return Err(format!("CALIBRATE_EMPTY: P0={p0:?} initial_cands=0"));
    }
    for (idx, &wp) in waypoints.iter().enumerate() {
        let cur_p = teleport_and_clear(debug_addr, lua_path, wp, None, false)?;
        std::thread::sleep(Duration::from_millis(450));
        let mut next = sampler.filter_vec3_candidates(&cands, cur_p, 0.65);
        if next.is_empty() {
            std::thread::sleep(Duration::from_millis(600));
            next = sampler.filter_vec3_candidates(&cands, cur_p, 0.65);
        }
        cands = next;
        eprintln!(
            "[P5] calibrate wp[{idx}]={cur_p:?} remaining={}",
            cands.len()
        );
        if cands.is_empty() {
            return Err(format!("CALIBRATE_EMPTY: wp[{idx}]={cur_p:?} remaining=0"));
        }
    }
    if let Some(&last_wp) = waypoints.last() {
        let last_p = read_first_player_actor_full(debug_addr)
            .map(|(_, p, _, _)| p)
            .unwrap_or(last_wp);
        let exact_y: Vec<u64> = cands
            .iter()
            .copied()
            .filter(|&addr| {
                sampler
                    .read_vec3(addr)
                    .is_ok_and(|p| (p[1] - last_p[1]).abs() <= 0.15 && dist3(p, last_p) <= 0.25)
            })
            .collect();
        if !exact_y.is_empty() {
            eprintln!(
                "[P5] calibrate exact_y tighten: {} -> {} (last_p={last_p:?})",
                cands.len(),
                exact_y.len()
            );
            cands = exact_y;
        }
    }
    Ok(cands)
}

pub(crate) type SeparatedMover = (Vec<u64>, Vec<u64>, f32, Option<i64>);

pub(crate) fn separate_predicted_mover(
    sampler: &ReadOnlyProcessSampler,
    pid: u32,
    debug_addr: SocketAddrV4,
    lockstep: &LockstepClient,
    lua_path: &Path,
    cands: &[u64],
) -> Result<SeparatedMover, String> {
    separate_predicted_mover_with_ms(sampler, pid, debug_addr, lockstep, lua_path, cands, 350)
}

pub(crate) fn separate_predicted_mover_with_ms(
    sampler: &ReadOnlyProcessSampler,
    pid: u32,
    debug_addr: SocketAddrV4,
    lockstep: &LockstepClient,
    lua_path: &Path,
    cands: &[u64],
    pause_ms: u64,
) -> Result<SeparatedMover, String> {
    separate_predicted_mover_with_ms_at(
        sampler,
        pid,
        debug_addr,
        lockstep,
        lua_path,
        cands,
        pause_ms,
        [54.565_f32, 1.0, 42.148],
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn separate_predicted_mover_with_ms_at(
    sampler: &ReadOnlyProcessSampler,
    pid: u32,
    debug_addr: SocketAddrV4,
    lockstep: &LockstepClient,
    lua_path: &Path,
    cands: &[u64],
    pause_ms: u64,
    open_spot: [f32; 3],
    target_entity: Option<u32>,
) -> Result<SeparatedMover, String> {
    let attempts = [pause_ms, pause_ms.max(320), pause_ms.max(400)];
    let mut last_err = String::new();
    for (idx, ms) in attempts.into_iter().enumerate() {
        match separate_predicted_mover_once(
            sampler,
            pid,
            debug_addr,
            lockstep,
            lua_path,
            cands,
            ms,
            open_spot,
            target_entity,
        ) {
            Ok(res) => return Ok(res),
            Err(err) if err.starts_with("G2_PRED_EMPTY") && idx + 1 < attempts.len() => {
                eprintln!(
                    "[P5] retrying G2_PRED separation ({}/3) after: {err}",
                    idx + 2
                );
                let _ = (hide_process_window(pid)).ok();
                std::thread::sleep(Duration::from_millis(400));
                {
                    let mut guard = WindowInputGuard::new(pid);
                    let _ = (guard.press_key(VK_W, SC_W)).ok();
                    std::thread::sleep(Duration::from_millis(200));
                    let _ = (guard.release_key(VK_W, SC_W)).ok();
                }
                std::thread::sleep(Duration::from_millis(350));
                last_err = err;
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_err)
}

#[allow(clippy::too_many_arguments)]
fn separate_predicted_mover_once(
    sampler: &ReadOnlyProcessSampler,
    pid: u32,
    debug_addr: SocketAddrV4,
    lockstep: &LockstepClient,
    lua_path: &Path,
    cands: &[u64],
    pause_ms: u64,
    open_spot: [f32; 3],
    target_entity: Option<u32>,
) -> Result<SeparatedMover, String> {
    let base_s =
        teleport_and_clear_entity(debug_addr, lua_path, open_spot, None, false, target_entity)?;
    let min_exact = cands.len().div_ceil(4).max(1);
    let mut probe = Vec::new();
    let mut base_c = Vec::new();
    let mut exact_probe = Vec::new();
    let mut exact_base_c = Vec::new();
    for settle_try in 0..16 {
        probe.clear();
        base_c.clear();
        exact_probe.clear();
        exact_base_c.clear();
        for &addr in cands.iter() {
            if let Ok(v) = sampler.read_vec3(addr) {
                if is_sane_world_pos(v, base_s, 0.50) {
                    if (v[1] - base_s[1]).abs() <= 0.20 {
                        exact_probe.push(addr);
                        exact_base_c.push(v);
                    }
                    probe.push(addr);
                    base_c.push(v);
                }
            }
        }
        if exact_probe.len() >= min_exact || (settle_try >= 6 && !exact_probe.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if !exact_probe.is_empty() {
        probe = exact_probe;
        base_c = exact_base_c;
    }
    if probe.is_empty() {
        return Err(format!(
            "G2_PRED_EMPTY: no sane candidates within 0.50m of {base_s:?} (raw_cands={})",
            cands.len()
        ));
    }

    let mut max_paused_xz = vec![0.0_f32; probe.len()];
    let mut best_paused_pos = base_c.clone();
    let mut last_paused_pos = base_c.clone();
    let mut update_counts = vec![0u32; probe.len()];
    let mut sane_reads = vec![true; probe.len()];
    let mut vel_offset = None;

    let steps = (pause_ms / 10).max(15);
    let probe_step = (steps * 2) / 3;
    // Single <=pause_ms (<< MAX_INPUT_LEAD=96) pause for both G2_PRED separation and g2_vel_offset probe.
    lockstep.pause()?;
    {
        let mut guard = WindowInputGuard::new(pid);
        guard
            .press_key(VK_W, SC_W)
            .map_err(|e| format!("press VK_W: {e}"))?;
        for step in 0..steps {
            if step > 0 && step % 4 == 0 {
                let _ = (guard.press_key(VK_W, SC_W)).ok();
            }
            for (i, &addr) in probe.iter().enumerate() {
                if !sane_reads[i] {
                    continue;
                }
                if let Ok(cur) = sampler.read_vec3(addr) {
                    if !is_sane_world_pos(cur, base_s, 15.0) {
                        sane_reads[i] = false;
                        continue;
                    }
                    if dist3(last_paused_pos[i], cur) > 1e-4 {
                        update_counts[i] += 1;
                        last_paused_pos[i] = cur;
                    }
                    let d = dist_xz(base_c[i], cur);
                    if d > max_paused_xz[i] {
                        max_paused_xz[i] = d;
                        best_paused_pos[i] = cur;
                    }
                }
            }
            if step == probe_step {
                let top_moving = max_paused_xz
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|&(i, d)| sane_reads[i] && (0.35..=12.0).contains(&d))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| probe[i]);
                if let Some(target_addr) = top_moving {
                    for rel in (-0x80i64..=0x80i64).step_by(4) {
                        if rel == 0 || (rel > -12 && rel < 12) {
                            continue;
                        }
                        if let Some(va) = target_addr.checked_add_signed(rel) {
                            if let Ok(v) = sampler.read_vec3(va) {
                                let hspeed = v[0].hypot(v[2]);
                                if (4.0..=11.0).contains(&hspeed) && v[1].abs() < 1.0 {
                                    vel_offset = Some(rel);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = (guard.release_key(VK_W, SC_W)).ok();
    }
    let after_s = target_entity
        .and_then(|ent| crate::l3_client::read_actor_by_entity(debug_addr, ent).map(|(p, _, _)| p))
        .or_else(|| read_first_player_actor_full(debug_addr).map(|(_, p, _, _)| p))
        .unwrap_or(base_s);
    let paused_server_xz = dist_xz(base_s, after_s);
    lockstep.resume()?;

    let mut ranked_disp: Vec<(f32, u64)> = max_paused_xz
        .iter()
        .copied()
        .zip(probe.iter().copied())
        .enumerate()
        .filter(|&(i, _)| sane_reads[i])
        .map(|(_, pair)| pair)
        .collect();
    ranked_disp.sort_by(|a, b| b.0.total_cmp(&a.0));
    eprintln!(
        "[P5] top paused displacements: {:?}",
        &ranked_disp[..ranked_disp.len().min(5)]
    );

    // Verify forward walk direction (~spawn yaw -170.343 deg) and bounded vertical drift
    // to reject unrelated/reused heap addresses (e.g. D.Va dy=13m false positives).
    let (fwd_x, fwd_z) = (-0.16775_f32, -0.98583_f32);
    let mut pred_addrs = Vec::new();
    let mut repl_addrs = Vec::new();
    let mut best_open_xz = 0.0_f32;
    // Filter out 64-frame prediction ring-buffer slots (update <=1x per pause)
    // by preferring live movers that update continuously (>=5 transitions).
    let mut live_pred_addrs = Vec::new();
    for (i, &addr) in probe.iter().enumerate() {
        if !sane_reads[i] {
            continue;
        }
        let d = max_paused_xz[i];
        let dx = best_paused_pos[i][0] - base_c[i][0];
        let dy = best_paused_pos[i][1] - base_c[i][1];
        let dz = best_paused_pos[i][2] - base_c[i][2];
        let dir_ok = (dx * fwd_x + dz * fwd_z) > 0.25 && dy.abs() < 1.5;
        if (0.35..=12.0).contains(&d) && dir_ok {
            if update_counts[i] >= 5 {
                live_pred_addrs.push(addr);
            }
            pred_addrs.push(addr);
            best_open_xz = best_open_xz.max(d);
        } else if d < 0.10 {
            repl_addrs.push(addr);
        }
    }
    if !live_pred_addrs.is_empty() {
        pred_addrs = live_pred_addrs;
    }
    if pred_addrs.is_empty() {
        for (i, &addr) in probe.iter().enumerate() {
            if !sane_reads[i] {
                continue;
            }
            let d = max_paused_xz[i];
            let dy = best_paused_pos[i][1] - base_c[i][1];
            if (0.35..=12.0).contains(&d) && dy.abs() < 1.5 {
                pred_addrs.push(addr);
                best_open_xz = best_open_xz.max(d);
            }
        }
    }
    eprintln!(
        "[P5] G2_PRED separation: probe={} pred={} repl={} paused_server_xz={paused_server_xz:.3}m max_client_xz={best_open_xz:.3}m vel_off={vel_offset:?}",
        probe.len(),
        pred_addrs.len(),
        repl_addrs.len()
    );
    if pred_addrs.is_empty() {
        let top_d = ranked_disp.first().map_or(0.0, |p| p.0);
        return Err(format!(
            "G2_PRED_EMPTY: probe={} paused_server_xz={paused_server_xz:.3} max_paused_xz={top_d:.3}",
            probe.len()
        ));
    }

    Ok((pred_addrs, repl_addrs, best_open_xz, vel_offset))
}

pub(crate) struct ActiveSession {
    _tmp_dir: tempfile::TempDir,
    pub(crate) lua_path: PathBuf,
    _srv: ManagedServer,
    pub(crate) debug_addr: SocketAddrV4,
    _client_guard: ChildGuard,
    pub(crate) mod_info: ProcessModuleInfo,
    pub(crate) sampler: ReadOnlyProcessSampler,
    pub(crate) lockstep: LockstepClient,
    pub(crate) cur_entity: u64,
}

impl ActiveSession {
    pub(crate) fn start(exe_path: &Path, seed: u64) -> Result<Self, String> {
        let mut last_err = String::new();
        for attempt in 0..3u64 {
            match Self::start_once(exe_path, seed.wrapping_add(attempt * 100_000)) {
                Ok(sess) => return Ok(sess),
                Err(err) => {
                    eprintln!(
                        "[P5] ActiveSession::start attempt {}/3 failed: {err}",
                        attempt + 1
                    );
                    last_err = err;
                    let exit_deadline = Instant::now() + Duration::from_secs(6);
                    while Instant::now() < exit_deadline {
                        if matches!(find_process_module("Overwatch.exe"), Ok(None)) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        }
        Err(last_err)
    }

    fn start_once(exe_path: &Path, _seed: u64) -> Result<Self, String> {
        let exit_deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < exit_deadline {
            if matches!(find_process_module("Overwatch.exe"), Ok(None)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }

        let game_install = exe_path
            .parent()
            .and_then(Path::parent)
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let tmp_dir = tempfile::TempDir::new().map_err(|e| format!("tempdir: {e}"))?;
        let lua_path = tmp_dir.path().join("p5_active.lua");
        let noop = "return { abi = 2, info = { name = \"P5 Active\", version = \"1.0\" }, on_tick = function(ctx, dt) return {} end }\n";
        fs::write(&lua_path, noop).map_err(|e| format!("write lua: {e}"))?;

        let srv = ManagedServer::spawn_with_env(
            ServerKind::CurrentRust,
            &default_runtime_dir(),
            &SpawnOptions {
                mod_script: Some(lua_path.clone()),
                enable_lockstep: true,
            },
            &[("ORPHEUS_AUTO_PRACTICE", "1")],
        )?;
        let debug_addr = srv
            .endpoints
            .debug_addr
            .ok_or_else(|| "ManagedServer missing debug_addr".to_owned())?;
        let launch_opts = LaunchOptions {
            game_install,
            relay_dll: None,
            server_host: Some("127.0.0.1".to_owned()),
            stall_port: srv.endpoints.stall_port,
            rpc_port: srv.endpoints.rpc_port,
            lobby_port: Some(srv.endpoints.lobby_addr.port()),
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
            .map_err(|e| format!("launch_and_inject_client_with_extra_args: {e}"))?;
        let client_guard = ChildGuard(Some(child));

        let mod_deadline = Instant::now() + Duration::from_secs(15);
        let mod_info = loop {
            match find_process_module("Overwatch.exe") {
                Ok(Some(info)) => break info,
                Ok(None) if Instant::now() < mod_deadline => {
                    std::thread::sleep(Duration::from_millis(250));
                }
                Ok(None) => return Err("Overwatch.exe module not found".to_owned()),
                Err(_) if Instant::now() < mod_deadline => {
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(e) => return Err(format!("find_process_module: {e}")),
            }
        };
        let sampler = ReadOnlyProcessSampler::attach_readonly(mod_info.pid)
            .map_err(|e| format!("attach_readonly: {e}"))?;

        let spawn_deadline = Instant::now() + Duration::from_secs(60);
        let mut window_hidden = false;
        let (cur_entity, _, _, room_hex) = loop {
            if let Ok(true) = hide_process_window(mod_info.pid) {
                window_hidden = true;
            }
            if let Some(actor) = read_first_player_actor_full(debug_addr) {
                break actor;
            }
            if Instant::now() >= spawn_deadline {
                return Err("timed out waiting for Practice Range player spawn".to_owned());
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        if let Ok(true) = hide_process_window(mod_info.pid) {
            window_hidden = true;
        }
        eprintln!("[P5] spawned entity={cur_entity} window_hidden={window_hidden}");
        let lockstep = LockstepClient::new(debug_addr, room_hex);

        Ok(Self {
            _tmp_dir: tmp_dir,
            lua_path,
            _srv: srv,
            debug_addr,
            _client_guard: client_guard,
            mod_info,
            sampler,
            lockstep,
            cur_entity,
        })
    }
}

pub(crate) struct MultiCandTrace {
    pub(crate) addrs: Vec<u64>,
    pub(crate) client_samples: Vec<Vec<(u32, [f32; 3])>>,
    pub(crate) server_samples: Vec<(u32, [f32; 3])>,
    pub(crate) server_meta: Vec<(u32, u64, u32, [f32; 3])>,
    pub(crate) server_start: [f32; 3],
    pub(crate) server_end: [f32; 3],
    pub(crate) server_peak_dy: f32,
    pub(crate) server_peak_xz: f32,
}

pub(crate) struct TraceSummary {
    pub(crate) best_addr: u64,
    pub(crate) client_xz: f32,
    pub(crate) client_peak_xz: f32,
    pub(crate) client_peak_dy: f32,
    pub(crate) server_xz: f32,
    pub(crate) server_peak_xz: f32,
    pub(crate) server_peak_dy: f32,
    pub(crate) raw_o4: O4CalibrationResult,
    pub(crate) best_lag_ticks: i32,
    pub(crate) aligned_o4: O4CalibrationResult,
}

pub(crate) fn record_closed_loop_trace(
    sess: &ActiveSession,
    cands: &[u64],
    start_pos: [f32; 3],
    total_ms: u64,
    on_ms: impl FnMut(u64, &mut WindowInputGuard),
) -> Result<MultiCandTrace, String> {
    record_closed_loop_trace_with_opts(sess, cands, start_pos, None, true, total_ms, on_ms)
}

pub(crate) fn record_closed_loop_trace_with_opts(
    sess: &ActiveSession,
    cands: &[u64],
    start_pos: [f32; 3],
    ult_percent: Option<f64>,
    reset_cooldowns: bool,
    total_ms: u64,
    mut on_ms: impl FnMut(u64, &mut WindowInputGuard),
) -> Result<MultiCandTrace, String> {
    let s0 = teleport_and_clear(
        sess.debug_addr,
        &sess.lua_path,
        start_pos,
        ult_percent,
        reset_cooldowns,
    )?;
    let addrs: Vec<u64> = cands.to_vec();
    let required_settled = addrs.len().div_ceil(2);
    let mut settled_streak = 0u8;
    for _ in 0..40 {
        let settled_count = addrs
            .iter()
            .filter(|&&addr| {
                sess.sampler
                    .read_vec3(addr)
                    .is_ok_and(|cp| dist3(cp, s0) <= 0.55)
            })
            .count();
        if !addrs.is_empty() && settled_count >= required_settled {
            settled_streak += 1;
            if settled_streak >= 2 {
                break;
            }
        } else {
            settled_streak = 0;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let mut client_samples: Vec<Vec<(u32, [f32; 3])>> = vec![Vec::new(); addrs.len()];
    let mut server_samples: Vec<(u32, [f32; 3])> = Vec::new();
    let mut server_meta: Vec<(u32, u64, u32, [f32; 3])> = Vec::new();
    let mut server_peak_dy = 0.0_f32;
    let mut server_peak_xz = 0.0_f32;

    let t0 = Instant::now();
    {
        let mut guard = WindowInputGuard::new(sess.mod_info.pid);
        let ticks = (total_ms / 16).max(1) as u32;
        for tick in 0..ticks {
            let elapsed_ms = t0.elapsed().as_millis() as u64;
            on_ms(elapsed_ms, &mut guard);
            if let Some((_, sp, vel, _, sim_tick)) =
                read_first_player_actor_with_tick(sess.debug_addr)
            {
                server_peak_dy = server_peak_dy.max(sp[1] - s0[1]);
                server_peak_xz = server_peak_xz.max(dist_xz(s0, sp));
                server_samples.push((tick, sp));
                server_meta.push((tick, elapsed_ms, sim_tick, vel));
            }
            for (i, &addr) in addrs.iter().enumerate() {
                if let Ok(mut cp) = sess.sampler.read_vec3(addr) {
                    if let Some(&(_, prev_cp)) = client_samples[i].last() {
                        if dist3(cp, prev_cp) > 2.5 {
                            std::thread::sleep(Duration::from_millis(2));
                            if let Ok(cp2) = sess.sampler.read_vec3(addr) {
                                cp = cp2;
                            }
                        }
                    }
                    if is_sane_world_pos(cp, s0, 40.0) {
                        client_samples[i].push((tick, cp));
                    }
                }
            }
            let next_target = Duration::from_millis(u64::from(tick + 1) * 16);
            let now_elapsed = t0.elapsed();
            if next_target > now_elapsed {
                std::thread::sleep(next_target - now_elapsed);
            }
        }
    }
    std::thread::sleep(Duration::from_millis(120));
    let server_end = read_first_player_actor_full(sess.debug_addr)
        .map(|(_, p, _, _)| p)
        .unwrap_or(s0);
    server_peak_dy = server_peak_dy.max(server_end[1] - s0[1]);
    server_peak_xz = server_peak_xz.max(dist_xz(s0, server_end));
    Ok(MultiCandTrace {
        addrs,
        client_samples,
        server_samples,
        server_meta,
        server_start: s0,
        server_end,
        server_peak_dy,
        server_peak_xz,
    })
}

pub(crate) fn evaluate_trace_against_pred(
    trace: &MultiCandTrace,
    pred_addrs: &[u64],
    fp_stamp: u32,
    fp_size: u32,
) -> TraceSummary {
    let mut best_addr = pred_addrs.first().copied().unwrap_or(0);
    let mut best_idx = 0usize;
    let mut found = false;
    let mut best_score = f64::INFINITY;
    let mut best_lag = 0i32;
    let mut best_raw = eval_o4_samples(&[], &trace.server_samples, fp_stamp, fp_size);
    let mut best_aligned = best_raw.clone();

    let has_exact_y = trace.addrs.iter().enumerate().any(|(i, addr)| {
        pred_addrs.contains(addr)
            && trace.client_samples[i]
                .first()
                .is_some_and(|&(_, c0)| (c0[1] - trace.server_start[1]).abs() <= 0.15)
    });
    let min_samples = ((trace.server_samples.len() * 4) / 5).max(1);
    let has_high_cov = trace.addrs.iter().enumerate().any(|(i, addr)| {
        pred_addrs.contains(addr)
            && trace.client_samples[i].len() >= min_samples
            && trace.client_samples[i].first().is_some_and(|&(_, c0)| {
                dist3(c0, trace.server_start) <= 0.55
                    && (!has_exact_y || (c0[1] - trace.server_start[1]).abs() <= 0.25)
            })
    });

    for (i, &addr) in trace.addrs.iter().enumerate() {
        if !pred_addrs.contains(&addr) || trace.client_samples[i].is_empty() {
            continue;
        }
        if has_high_cov && trace.client_samples[i].len() < min_samples {
            continue;
        }
        let c0 = trace.client_samples[i][0].1;
        if dist3(c0, trace.server_start) > 0.55 {
            continue;
        }
        if has_exact_y && (c0[1] - trace.server_start[1]).abs() > 0.25 {
            continue;
        }
        let raw_o4 = eval_o4_samples(
            &trace.client_samples[i],
            &trace.server_samples,
            fp_stamp,
            fp_size,
        );
        if raw_o4.matched_samples == 0 {
            continue;
        }
        let mut local_best_lag = 0i32;
        let mut local_best_o4 = raw_o4.clone();
        let mut local_best_score = raw_o4.mean_err_cm + 0.1 * raw_o4.max_err_cm;
        for lag in -2..=2i32 {
            let shifted: Vec<(u32, [f32; 3])> = trace.client_samples[i]
                .iter()
                .filter_map(|&(t, p)| {
                    let st = i64::from(t) + i64::from(lag);
                    u32::try_from(st).ok().map(|nt| (nt, p))
                })
                .collect();
            let o4 = eval_o4_samples(&shifted, &trace.server_samples, fp_stamp, fp_size);
            let score = o4.mean_err_cm + 0.1 * o4.max_err_cm;
            if o4.matched_samples >= 10 && score < local_best_score {
                local_best_score = score;
                local_best_lag = lag;
                local_best_o4 = o4;
            }
        }
        if local_best_score < best_score {
            best_score = local_best_score;
            best_addr = addr;
            best_idx = i;
            found = true;
            best_lag = local_best_lag;
            best_raw = raw_o4;
            best_aligned = local_best_o4;
        }
    }

    let (client_xz, client_peak_xz, client_peak_dy) = if found {
        let samples = &trace.client_samples[best_idx];
        if let (Some(&(_, c0)), Some(&(_, c1))) = (samples.first(), samples.last()) {
            let peak_dy = samples
                .iter()
                .map(|&(_, p)| p[1] - c0[1])
                .fold(0.0_f32, f32::max);
            let peak_xz = samples
                .iter()
                .map(|&(_, p)| dist_xz(c0, p))
                .fold(0.0_f32, f32::max);
            (dist_xz(c0, c1), peak_xz, peak_dy)
        } else {
            (0.0, 0.0, 0.0)
        }
    } else {
        (0.0, 0.0, 0.0)
    };
    TraceSummary {
        best_addr,
        client_xz,
        client_peak_xz,
        client_peak_dy,
        server_xz: dist_xz(trace.server_start, trace.server_end),
        server_peak_xz: trace.server_peak_xz,
        server_peak_dy: trace.server_peak_dy,
        raw_o4: best_raw,
        best_lag_ticks: best_lag,
        aligned_o4: best_aligned,
    }
}

pub(crate) fn run_open_loop_window(
    sess: &ActiveSession,
    pred_addr: u64,
    start_pos: [f32; 3],
    duration_ms: u64,
    mut on_ms: impl FnMut(u64, &mut WindowInputGuard),
) -> Result<(f32, f32, f32), String> {
    let s0 = teleport_and_clear(sess.debug_addr, &sess.lua_path, start_pos, None, true)?;
    let start_c = sess
        .sampler
        .read_vec3(pred_addr)
        .ok()
        .filter(|&p| is_sane_world_pos(p, s0, 2.0))
        .unwrap_or(s0);
    let mut end_c = start_c;
    let mut max_xz = 0.0_f32;
    let mut peak_dy = 0.0_f32;

    sess.lockstep.pause()?;
    let t0 = Instant::now();
    {
        let mut guard = WindowInputGuard::new(sess.mod_info.pid);
        while t0.elapsed().as_millis() as u64 <= duration_ms {
            let elapsed_ms = t0.elapsed().as_millis() as u64;
            on_ms(elapsed_ms, &mut guard);
            if let Ok(p) = sess.sampler.read_vec3(pred_addr) {
                if is_sane_world_pos(p, start_c, 35.0) {
                    end_c = p;
                    max_xz = max_xz.max(dist_xz(start_c, p));
                    peak_dy = peak_dy.max(p[1] - start_c[1]);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    sess.lockstep.resume()?;
    Ok((dist_xz(start_c, end_c), max_xz, peak_dy))
}

pub(crate) fn eval_o4_samples(
    client_samples: &[(u32, [f32; 3])],
    server_samples: &[(u32, [f32; 3])],
    fp_stamp: u32,
    fp_size: u32,
) -> O4CalibrationResult {
    let client_tape: Vec<P5TapeSample> = client_samples
        .iter()
        .map(|&(tick, position)| P5TapeSample {
            tick,
            position,
            velocity: None,
            reticle: None,
        })
        .collect();
    let server_tape: Vec<P5TapeSample> = server_samples
        .iter()
        .map(|&(tick, position)| P5TapeSample {
            tick,
            position,
            velocity: None,
            reticle: None,
        })
        .collect();
    let status = if fp_stamp != 0
        && fp_size != 0
        && !client_samples.is_empty()
        && !server_samples.is_empty()
    {
        "verified"
    } else {
        "uncalibrated"
    };
    let synth = P5SamplerProfile {
        schema_version: 1,
        build: 104319,
        calibration_status: status.to_owned(),
        sample_hz: 62,
        pe_time_date_stamp: Some(fp_stamp),
        pe_size_of_image: Some(fp_size),
        g2_pos_chain: Some(PointerChainSpec {
            base_rva: 0,
            offsets: vec![0],
        }),
        g2_vel_chain: None,
        g3_reticle_chain: None,
        notes: String::new(),
    };
    compare_o4_trajectory(&client_tape, &server_tape, &synth)
}

pub fn run_p5_active_prediction_and_kb_arbitration() -> Result<PathBuf, String> {
    let game_path_file = std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("ORPHEUS").join("game_path.txt"))
        .ok_or_else(|| "LOCALAPPDATA unset".to_owned())?;
    let exe_path = PathBuf::from(
        fs::read_to_string(&game_path_file)
            .map_err(|e| format!("read {}: {e}", game_path_file.display()))?
            .trim()
            .trim_start_matches('\u{feff}')
            .trim_matches('"'),
    );
    if !exe_path.is_file() {
        return Err(format!("Overwatch.exe not found at {}", exe_path.display()));
    }
    let fp = read_pe_fingerprint(&exe_path).map_err(|e| format!("read PE: {e}"))?;
    let open_spot = [54.565_f32, 1.0, 42.148];
    let pr_waypoints = [
        [46.565_f32, 1.0, 42.148],
        [58.565_f32, 1.0, 44.148],
        [60.565_f32, 2.720, 20.148],
    ];

    // =========================================================================
    // Session 1: Cassidy (Exp A Walk + Jump, WindowInputGuard verify, G2_PRED)
    // =========================================================================
    let (
        cassidy_pid,
        cassidy_pred,
        cassidy_repl,
        cassidy_open_walk_xz,
        cassidy_vel_off,
        pred_chains_len,
        verify_xz,
        verify_dy,
        walk_summary,
        blizzard_walk_end_xz,
        blizzard_walk_max_xz,
        blizzard_walk_peak_dy,
    ) = {
        let sess = ActiveSession::start(&exe_path, 4042)?;
        let pid = sess.mod_info.pid;
        let cassidy_cands = calibrate_feet_candidates(
            &sess.sampler,
            sess.debug_addr,
            &sess.lua_path,
            &pr_waypoints,
        )?;

        let _ = teleport_and_clear(sess.debug_addr, &sess.lua_path, open_spot, None, false)?;
        std::thread::sleep(Duration::from_millis(150));
        let p_before = read_first_player_actor_full(sess.debug_addr)
            .map(|(_, p, _, _)| p)
            .unwrap_or(open_spot);
        let mut verify_xz = 0.0_f32;
        let mut verify_dy = 0.0_f32;
        {
            let mut guard = WindowInputGuard::new(pid);
            let _ = (guard.press_key(VK_W, SC_W)).ok();
            let _ = (guard.press_key(VK_SPACE, SC_SPACE)).ok();
            for step in 0..20 {
                if step == 5 {
                    let _ = (guard.release_key(VK_SPACE, SC_SPACE)).ok();
                }
                if let Some((_, cur, _, _)) = read_first_player_actor_full(sess.debug_addr) {
                    verify_xz = verify_xz.max(dist_xz(p_before, cur));
                    verify_dy = verify_dy.max(cur[1] - p_before[1]);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = (guard.release_key(VK_W, SC_W)).ok();
        }
        std::thread::sleep(Duration::from_millis(120));
        if let Some((_, cur, _, _)) = read_first_player_actor_full(sess.debug_addr) {
            verify_xz = verify_xz.max(dist_xz(p_before, cur));
            verify_dy = verify_dy.max(cur[1] - p_before[1]);
        }
        eprintln!(
            "[P5] WindowInputGuard verify: verify_xz={verify_xz:.3}m verify_dy={verify_dy:.3}m"
        );
        if verify_xz < 0.5 && verify_dy < 0.2 {
            return Err(format!(
                "WINDOW_INPUT_NOT_RECEIVED: pid={pid} verify_xz={verify_xz:.3}m verify_dy={verify_dy:.3}m"
            ));
        }

        // Closed-loop Exp A BEFORE any lockstep.pause() (0ms prior pause)
        let mut w_pressed = false;
        let mut j_pressed = false;
        let walk_trace =
            record_closed_loop_trace(&sess, &cassidy_cands, open_spot, 1100, |ms, g| {
                if !w_pressed {
                    let _ = (g.press_key(VK_W, SC_W)).ok();
                    w_pressed = true;
                }
                if (200..280).contains(&ms) && !j_pressed {
                    let _ = (g.press_key(VK_SPACE, SC_SPACE)).ok();
                    j_pressed = true;
                } else if ms >= 280 && j_pressed {
                    let _ = (g.release_key(VK_SPACE, SC_SPACE)).ok();
                    j_pressed = false;
                }
                if ms >= 600 && w_pressed {
                    let _ = (g.release_key(VK_W, SC_W)).ok();
                    w_pressed = false;
                }
            })?;

        // Single 350ms (~22 frames << 96) pause for G2_PRED separation
        let (cassidy_pred, cassidy_repl, open_walk_xz, cassidy_vel_off) = separate_predicted_mover(
            &sess.sampler,
            pid,
            sess.debug_addr,
            &sess.lockstep,
            &sess.lua_path,
            &cassidy_cands,
        )?;
        let pred_chains = sess
            .sampler
            .find_static_pointer_chains(
                sess.mod_info.module_base,
                sess.mod_info.module_size,
                &cassidy_pred[..cassidy_pred.len().min(8)],
                0x2000,
                3,
                16,
            )
            .unwrap_or_default();

        let walk_summary = evaluate_trace_against_pred(
            &walk_trace,
            &cassidy_pred,
            fp.time_date_stamp,
            fp.size_of_image,
        );

        // Final Open-loop Blizzard Exp A
        let mut ow = false;
        let mut oj = false;
        let (bliz_end_xz, bliz_max_xz, bliz_dy) =
            run_open_loop_window(&sess, walk_summary.best_addr, open_spot, 1000, |ms, g| {
                if !ow {
                    let _ = (g.press_key(VK_W, SC_W)).ok();
                    ow = true;
                }
                if (200..280).contains(&ms) && !oj {
                    let _ = (g.press_key(VK_SPACE, SC_SPACE)).ok();
                    oj = true;
                } else if ms >= 280 && oj {
                    let _ = (g.release_key(VK_SPACE, SC_SPACE)).ok();
                    oj = false;
                }
                if ms >= 600 && ow {
                    let _ = (g.release_key(VK_W, SC_W)).ok();
                    ow = false;
                }
            })?;

        (
            pid,
            cassidy_pred,
            cassidy_repl,
            open_walk_xz,
            cassidy_vel_off,
            pred_chains.len(),
            verify_xz,
            verify_dy,
            walk_summary,
            bliz_end_xz,
            bliz_max_xz,
            bliz_dy,
        )
    };

    // =========================================================================
    // Session 2: Doomfist (Exp B1/B2 KB-03 Seismic Slam + Exp C KB-02 Q)
    // =========================================================================
    let (
        df_pid,
        df_pred,
        df_repl,
        df_vel_off,
        slam_air_summary,
        slam_gnd_summary,
        bliz_slam_end_xz,
        bliz_slam_max_xz,
        bliz_slam_dy,
        g3_count,
        g3_y_min,
        g3_y_max,
        g3_dir_ys,
        q_land_client_y,
        q_land_server_y,
    ) = {
        let mut sess = ActiveSession::start(&exe_path, 4043)?;
        let pid = sess.mod_info.pid;
        sess.cur_entity =
            swap_hero_and_wait(sess.debug_addr, &sess.lua_path, "Doomfist", sess.cur_entity)?;
        let df_cands = calibrate_feet_candidates(
            &sess.sampler,
            sess.debug_addr,
            &sess.lua_path,
            &pr_waypoints,
        )?;

        // Closed-loop Exp B1: KB-03 Airborne Space + E (0ms prior pause)
        let mut b1_w = false;
        let mut b1_sp = false;
        let mut b1_e = false;
        let slam_air_trace =
            record_closed_loop_trace(&sess, &df_cands, open_spot, 1450, |ms, g| {
                if !b1_w {
                    let _ = (g.press_key(VK_W, SC_W)).ok();
                    let _ = (g.press_key(VK_SPACE, SC_SPACE)).ok();
                    b1_w = true;
                    b1_sp = true;
                }
                if ms >= 80 && b1_sp {
                    let _ = (g.release_key(VK_SPACE, SC_SPACE)).ok();
                    let _ = (g.press_key(VK_E, SC_E)).ok();
                    b1_sp = false;
                    b1_e = true;
                }
                if ms >= 200 && b1_e {
                    let _ = (g.release_key(VK_E, SC_E)).ok();
                    b1_e = false;
                }
                if ms >= 950 && b1_w {
                    let _ = (g.release_key(VK_W, SC_W)).ok();
                    b1_w = false;
                }
            })?;

        // Closed-loop Exp B2: KB-03 Grounded E (0ms prior pause)
        let mut b2_w = false;
        let mut b2_e = false;
        let slam_gnd_trace =
            record_closed_loop_trace(&sess, &df_cands, open_spot, 1450, |ms, g| {
                if !b2_w {
                    let _ = (g.press_key(VK_W, SC_W)).ok();
                    b2_w = true;
                }
                if (50..170).contains(&ms) && !b2_e {
                    let _ = (g.press_key(VK_E, SC_E)).ok();
                    b2_e = true;
                } else if ms >= 170 && b2_e {
                    let _ = (g.release_key(VK_E, SC_E)).ok();
                    b2_e = false;
                }
                if ms >= 950 && b2_w {
                    let _ = (g.release_key(VK_W, SC_W)).ok();
                    b2_w = false;
                }
            })?;

        // Closed-loop Exp C: KB-02 Doomfist Q under T1-PR-01 + 4-dir G3 Reticle scan
        let t1_anchor = [46.565_f32, 1.0, 42.148];
        let _ = teleport_and_clear(
            sess.debug_addr,
            &sess.lua_path,
            t1_anchor,
            Some(100.0),
            true,
        )?;
        {
            let mut guard = WindowInputGuard::new(pid);
            let _ = (guard.press_key(VK_Q, SC_Q)).ok();
            std::thread::sleep(Duration::from_millis(120));
            let _ = (guard.release_key(VK_Q, SC_Q)).ok();
        }
        std::thread::sleep(Duration::from_millis(900));
        let q_boxes = [
            ([46.565_f32, 1.0, 42.148], 10.0_f32),
            ([46.565_f32, 10.75, 42.148], 10.0_f32),
        ];
        let q_scan = sess
            .sampler
            .scan_vec3_multi(&q_boxes, 16384)
            .unwrap_or_default();
        let mut g3_before: Vec<(u64, [f32; 3])> = Vec::new();
        for bucket in q_scan {
            for addr in bucket {
                if let Ok(v) = sess.sampler.read_vec3(addr) {
                    if is_sane_world_pos(v, t1_anchor, 20.0) {
                        g3_before.push((addr, v));
                    }
                }
            }
        }
        {
            let mut guard = WindowInputGuard::new(pid);
            let _ = (guard.press_key(VK_W, SC_W)).ok();
            std::thread::sleep(Duration::from_millis(400));
            let _ = (guard.release_key(VK_W, SC_W)).ok();
        }
        let mut g3_tracked: Vec<u64> = Vec::new();
        let mut g3_y_min = f32::INFINITY;
        let mut g3_y_max = f32::NEG_INFINITY;
        let mut w_y_max = f32::NEG_INFINITY;
        for (addr, before) in g3_before {
            if let Ok(after) = sess.sampler.read_vec3(addr) {
                let d_xz = dist_xz(before, after);
                if (0.5..=15.0).contains(&d_xz)
                    && is_sane_world_pos(after, t1_anchor, 25.0)
                    && (-5.0..=25.0).contains(&after[1])
                {
                    g3_tracked.push(addr);
                    g3_y_min = g3_y_min.min(after[1]);
                    g3_y_max = g3_y_max.max(after[1]);
                    w_y_max = w_y_max.max(after[1]);
                }
            }
        }
        let mut g3_dir_ys = vec![("W", w_y_max)];
        for (dir_name, vk, sc) in [("D", VK_D, SC_D), ("S", VK_S, SC_S), ("A", VK_A, SC_A)] {
            let mut guard = WindowInputGuard::new(pid);
            let _ = (guard.press_key(vk, sc)).ok();
            std::thread::sleep(Duration::from_millis(400));
            let _ = (guard.release_key(vk, sc)).ok();
            let mut dir_max = f32::NEG_INFINITY;
            for &addr in &g3_tracked {
                if let Ok(after) = sess.sampler.read_vec3(addr) {
                    if is_sane_world_pos(after, t1_anchor, 25.0)
                        && (-5.0..=25.0).contains(&after[1])
                    {
                        g3_y_min = g3_y_min.min(after[1]);
                        g3_y_max = g3_y_max.max(after[1]);
                        dir_max = dir_max.max(after[1]);
                    }
                }
            }
            g3_dir_ys.push((dir_name, dir_max));
        }

        let _ = (post_mouse_to_process_window(pid, false, true)).ok();
        std::thread::sleep(Duration::from_millis(60));
        let _ = (post_mouse_to_process_window(pid, false, false)).ok();
        std::thread::sleep(Duration::from_millis(1600));
        let q_land_server_y =
            read_first_player_actor_full(sess.debug_addr).map_or(0.0, |(_, p, _, _)| p[1]);
        let q_land_cands: Vec<(u64, [f32; 3])> = df_cands
            .iter()
            .take(64)
            .filter_map(|&a| {
                sess.sampler
                    .read_vec3(a)
                    .ok()
                    .filter(|&p| is_sane_world_pos(p, t1_anchor, 35.0))
                    .map(|p| (a, p))
            })
            .collect();

        // Single 350ms (~22 frames << 96) pause for Doomfist G2_PRED separation
        let (df_pred, df_repl, _, df_vel_off) = separate_predicted_mover(
            &sess.sampler,
            pid,
            sess.debug_addr,
            &sess.lockstep,
            &sess.lua_path,
            &df_cands,
        )?;
        let slam_air_summary = evaluate_trace_against_pred(
            &slam_air_trace,
            &df_pred,
            fp.time_date_stamp,
            fp.size_of_image,
        );
        let slam_gnd_summary = evaluate_trace_against_pred(
            &slam_gnd_trace,
            &df_pred,
            fp.time_date_stamp,
            fp.size_of_image,
        );
        let q_land_client_y = q_land_cands
            .iter()
            .find(|&&(a, _)| a == slam_air_summary.best_addr)
            .map(|&(_, p)| p[1])
            .or_else(|| {
                q_land_cands
                    .iter()
                    .find(|&&(a, _)| df_pred.contains(&a))
                    .map(|&(_, p)| p[1])
            })
            .unwrap_or(0.0);

        // Final Open-loop Blizzard Exp B1 (KB-03 Airborne Space + E)
        let mut ob_w = false;
        let mut ob_sp = false;
        let mut ob_e = false;
        let (bliz_slam_end_xz, bliz_slam_max_xz, bliz_slam_dy) = run_open_loop_window(
            &sess,
            slam_air_summary.best_addr,
            open_spot,
            1100,
            |ms, g| {
                if !ob_w {
                    let _ = (g.press_key(VK_W, SC_W)).ok();
                    let _ = (g.press_key(VK_SPACE, SC_SPACE)).ok();
                    ob_w = true;
                    ob_sp = true;
                }
                if ms >= 80 && ob_sp {
                    let _ = (g.release_key(VK_SPACE, SC_SPACE)).ok();
                    let _ = (g.press_key(VK_E, SC_E)).ok();
                    ob_sp = false;
                    ob_e = true;
                }
                if ms >= 200 && ob_e {
                    let _ = (g.release_key(VK_E, SC_E)).ok();
                    ob_e = false;
                }
                if ms >= 950 && ob_w {
                    let _ = (g.release_key(VK_W, SC_W)).ok();
                    ob_w = false;
                }
            },
        )?;

        (
            pid,
            df_pred,
            df_repl,
            df_vel_off,
            slam_air_summary,
            slam_gnd_summary,
            bliz_slam_end_xz,
            bliz_slam_max_xz,
            bliz_slam_dy,
            g3_tracked.len(),
            g3_y_min,
            g3_y_max,
            g3_dir_ys,
            q_land_client_y,
            q_land_server_y,
        )
    };

    // =========================================================================
    // Session 3: Wrecking Ball (Exp D1 Pure Roll + Exp D2 Roll + Grapple)
    // =========================================================================
    let (
        wb_pid,
        wb_pred,
        wb_repl,
        wb_vel_off,
        wb_roll_summary,
        wb_grapple_summary,
        bliz_wb_end_xz,
        bliz_wb_max_xz,
        bliz_wb_dy,
    ) = {
        let mut sess = ActiveSession::start(&exe_path, 4044)?;
        let pid = sess.mod_info.pid;
        sess.cur_entity = swap_hero_and_wait(
            sess.debug_addr,
            &sess.lua_path,
            "Wrecking Ball",
            sess.cur_entity,
        )?;
        let wb_cands = calibrate_feet_candidates(
            &sess.sampler,
            sess.debug_addr,
            &sess.lua_path,
            &pr_waypoints,
        )?;

        // Closed-loop Exp D1: Pure Ball Roll (LShift toggle + W)
        let mut d1_sh = false;
        let mut d1_w = false;
        let wb_roll_trace =
            record_closed_loop_trace(&sess, &wb_cands, open_spot, 1350, |ms, g| {
                if !d1_sh {
                    let _ = (g.press_key(VK_SHIFT, SC_LSHIFT)).ok();
                    d1_sh = true;
                }
                if ms >= 80 && d1_sh {
                    let _ = (g.release_key(VK_SHIFT, SC_LSHIFT)).ok();
                    let _ = (g.press_key(VK_W, SC_W)).ok();
                    d1_sh = false;
                    d1_w = true;
                }
                if ms >= 880 && d1_w {
                    let _ = (g.release_key(VK_W, SC_W)).ok();
                    d1_w = false;
                }
            })?;
        // Toggle back out of Ball form
        {
            let mut guard = WindowInputGuard::new(pid);
            let _ = (guard.press_key(VK_SHIFT, SC_LSHIFT)).ok();
            std::thread::sleep(Duration::from_millis(80));
            let _ = (guard.release_key(VK_SHIFT, SC_LSHIFT)).ok();
        }
        std::thread::sleep(Duration::from_millis(250));

        // Closed-loop Exp D2: Ball Roll + Grapple near wall T5-PR-02
        let t5_anchor = [48.565_f32, 1.0, 44.148];
        let mut d2_sh = false;
        let mut d2_w = false;
        let mut d2_rmb = false;
        let wb_grapple_trace =
            record_closed_loop_trace(&sess, &wb_cands, t5_anchor, 1350, |ms, g| {
                if !d2_sh {
                    let _ = (g.press_key(VK_SHIFT, SC_LSHIFT)).ok();
                    d2_sh = true;
                }
                if ms >= 80 && d2_sh {
                    let _ = (g.release_key(VK_SHIFT, SC_LSHIFT)).ok();
                    let _ = (g.press_key(VK_W, SC_W)).ok();
                    let _ = (g.press_mouse(true)).ok();
                    d2_sh = false;
                    d2_w = true;
                    d2_rmb = true;
                }
                if ms >= 880 {
                    if d2_rmb {
                        let _ = (g.release_mouse(true)).ok();
                        d2_rmb = false;
                    }
                    if d2_w {
                        let _ = (g.release_key(VK_W, SC_W)).ok();
                        d2_w = false;
                    }
                }
            })?;
        // Toggle back out of Ball form before separation & open-loop
        {
            let mut guard = WindowInputGuard::new(pid);
            let _ = (guard.press_key(VK_SHIFT, SC_LSHIFT)).ok();
            std::thread::sleep(Duration::from_millis(80));
            let _ = (guard.release_key(VK_SHIFT, SC_LSHIFT)).ok();
        }
        std::thread::sleep(Duration::from_millis(250));

        // Single 350ms (~22 frames << 96) pause for Wrecking Ball G2_PRED separation
        let (wb_pred, wb_repl, _, wb_vel_off) = separate_predicted_mover(
            &sess.sampler,
            pid,
            sess.debug_addr,
            &sess.lockstep,
            &sess.lua_path,
            &wb_cands,
        )?;
        let wb_roll_summary = evaluate_trace_against_pred(
            &wb_roll_trace,
            &wb_pred,
            fp.time_date_stamp,
            fp.size_of_image,
        );
        let wb_grapple_summary = evaluate_trace_against_pred(
            &wb_grapple_trace,
            &wb_pred,
            fp.time_date_stamp,
            fp.size_of_image,
        );

        // Final Open-loop Blizzard Exp D1 (Pure Ball Roll LShift + W)
        let mut owb_sh = false;
        let mut owb_w = false;
        let (bliz_wb_end_xz, bliz_wb_max_xz, bliz_wb_dy) =
            run_open_loop_window(&sess, wb_roll_summary.best_addr, open_spot, 950, |ms, g| {
                if !owb_sh {
                    let _ = (g.press_key(VK_SHIFT, SC_LSHIFT)).ok();
                    owb_sh = true;
                }
                if ms >= 80 && owb_sh {
                    let _ = (g.release_key(VK_SHIFT, SC_LSHIFT)).ok();
                    let _ = (g.press_key(VK_W, SC_W)).ok();
                    owb_sh = false;
                    owb_w = true;
                }
                if ms >= 880 && owb_w {
                    let _ = (g.release_key(VK_W, SC_W)).ok();
                    owb_w = false;
                }
            })?;

        (
            pid,
            wb_pred,
            wb_repl,
            wb_vel_off,
            wb_roll_summary,
            wb_grapple_summary,
            bliz_wb_end_xz,
            bliz_wb_max_xz,
            bliz_wb_dy,
        )
    };

    let out_dir = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"));
    let _ = (fs::create_dir_all(&out_dir)).ok();
    let out_path = out_dir.join("CONFORMANCE_STAGE_D_P5_REPORT.md");
    let g3_dirs_str = g3_dir_ys
        .iter()
        .map(|(d, y)| format!("{d}={y:.3}"))
        .collect::<Vec<_>>()
        .join(", ");
    let md = format!(
        "# ORPHEUS 104319 Conformance V2 - Stage D P5 Active Prediction & KB Arbitration\n\n\
         - Client PE: `{}` (`TimeDateStamp=0x{:08X}`, `SizeOfImage=0x{:08X}`)\n\
         - `WindowInputGuard` Verify (Cassidy): `verify_xz={verify_xz:.3}m`, `verify_dy={verify_dy:.3}m`\n\
         - `G2_PRED` Separation (350ms paused `W`, single-pause per session < `MAX_INPUT_LEAD=96`):\n\
           - Cassidy (`PID={cassidy_pid}`): `pred_addrs={}` (`0x{:X}`), `repl_addrs={}`, `open_walk_xz={cassidy_open_walk_xz:.3}m`, `g2_vel_offset={cassidy_vel_off:?}`, `pred_static_chains={pred_chains_len}`\n\
           - Doomfist (`PID={df_pid}`): `pred_addrs={}` (`0x{:X}`), `repl_addrs={}`, `g2_vel_offset={df_vel_off:?}`\n\
           - Wrecking Ball (`PID={wb_pid}`): `pred_addrs={}` (`0x{:X}`), `repl_addrs={}`, `g2_vel_offset={wb_vel_off:?}`\n\n\
         ## Experiments\n\
         - **Exp A - Cassidy Active Walk + Jump (600ms `W` + `Space` @ 200..280ms)**:\n\
           - Blizzard `104319` Open-Loop: `end_xz={blizzard_walk_end_xz:.3}m`, `max_xz={blizzard_walk_max_xz:.3}m`, `peak_dy={blizzard_walk_peak_dy:.3}m`\n\
           - Current Rust Closed-Loop: `client_xz={:.3}m`, `server_xz={:.3}m`, `client_peak_dy={:.3}m`, `server_peak_dy={:.3}m`\n\
           - Raw `O4`: `{}` (`matched={}`, `mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\
           - Lag-Aligned `O4` (`best_lag_ticks={}`): `{}` (`matched={}`, `mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\
         - **Exp B1 - `KB-03` Doomfist Airborne `Space + E` (Seismic Slam)**:\n\
           - Blizzard `104319` Open-Loop: `end_xz={bliz_slam_end_xz:.3}m`, `max_xz={bliz_slam_max_xz:.3}m`, `peak_dy={bliz_slam_dy:.3}m`\n\
           - Current Rust Closed-Loop: `client_xz={:.3}m`, `server_xz={:.3}m`, `client_peak_dy={:.3}m`, `server_peak_dy={:.3}m`\n\
           - Raw `O4`: `{}` (`mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\
           - Lag-Aligned `O4` (`best_lag_ticks={}`): `{}` (`mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\
         - **Exp B2 - `KB-03` Doomfist Grounded `E` (Seismic Slam)**:\n\
           - Current Rust Closed-Loop: `client_xz={:.3}m`, `server_xz={:.3}m`, `client_peak_dy={:.3}m`, `server_peak_dy={:.3}m`\n\
           - Raw `O4`: `{}` (`mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\
           - Lag-Aligned `O4` (`best_lag_ticks={}`): `{}` (`mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\
         - **Exp C - `KB-02` Doomfist `Q` (`T1-PR-01` Low Ceiling + 4-dir `G3` Reticle)**:\n\
           - `G3` Reticle Candidates: `count={g3_count}`, `y_range=[{g3_y_min:.3}, {g3_y_max:.3}]`, `per_dir=[{g3_dirs_str}]`\n\
           - Landing Y: `land_client_y={q_land_client_y:.3}m`, `land_server_y={q_land_server_y:.3}m` (`upper_walkable_y=10.750m`)\n\
         - **Exp D1 - `KB-04` Wrecking Ball Pure Roll (`LShift + W`)**:\n\
           - Blizzard `104319` Open-Loop: `end_xz={bliz_wb_end_xz:.3}m`, `max_xz={bliz_wb_max_xz:.3}m`, `peak_dy={bliz_wb_dy:.3}m`\n\
           - Current Rust Closed-Loop: `client_xz={:.3}m`, `server_xz={:.3}m`, `client_peak_dy={:.3}m`, `server_peak_dy={:.3}m`\n\
           - Raw `O4`: `{}` (`mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\
           - Lag-Aligned `O4` (`best_lag_ticks={}`): `{}` (`mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\
         - **Exp D2 - `KB-04` Wrecking Ball Roll + Grapple (`LShift + RMB + W` @ `T5-PR-02`)**:\n\
           - Current Rust Closed-Loop: `client_xz={:.3}m`, `server_xz={:.3}m`, `client_peak_dy={:.3}m`, `server_peak_dy={:.3}m`\n\
           - Raw `O4`: `{}` (`mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\
           - Lag-Aligned `O4` (`best_lag_ticks={}`): `{}` (`mean={:.2}cm`, `p95={:.2}cm`, `max={:.2}cm`)\n\n\
         ## KB-02 / KB-03 / KB-04 Arbitration Summary\n\
         | Seed | Blizzard `104319` Open-Loop | Current Rust Closed-Loop | W2 Synthetic Wire Ref (Current vs Memcpy, `CONFORMANCE_W1_W2_REPORT.md`) |\n\
         | --- | --- | --- | --- |\n\
         | `KB-02` (Doomfist `Q` @ `T1-PR-01`) | `G3` `y=[{g3_y_min:.3}, {g3_y_max:.3}]` | `land_y={q_land_server_y:.3}m` (client `{q_land_client_y:.3}m`) | `Current max_end_y=1.00m` vs `Memcpy max_end_y=1.00m` |\n\
         | `KB-03` (Doomfist `E` Slam) | `end_xz={bliz_slam_end_xz:.3}m`, `peak_dy={bliz_slam_dy:.3}m` | Air `xz={:.3}m dy={:.3}m`; Gnd `xz={:.3}m dy={:.3}m` | `Current xz=7.60m dy=0.12m` vs `Memcpy xz=8.08m dy=0.02m` |\n\
         | `KB-04` (Wrecking Ball Roll/Grapple) | Roll `end_xz={bliz_wb_end_xz:.3}m` | Roll `xz={:.3}m`; Grapple `xz={:.3}m` | `Current xz=4.37m` vs `Memcpy xz=5.17m` |\n",
        exe_path.display(),
        fp.time_date_stamp,
        fp.size_of_image,
        cassidy_pred.len(),
        walk_summary.best_addr,
        cassidy_repl.len(),
        df_pred.len(),
        slam_air_summary.best_addr,
        df_repl.len(),
        wb_pred.len(),
        wb_roll_summary.best_addr,
        wb_repl.len(),
        // Exp A
        walk_summary.client_xz,
        walk_summary.server_xz,
        walk_summary.client_peak_dy,
        walk_summary.server_peak_dy,
        walk_summary.raw_o4.verdict.label(),
        walk_summary.raw_o4.matched_samples,
        walk_summary.raw_o4.mean_err_cm,
        walk_summary.raw_o4.p95_err_cm,
        walk_summary.raw_o4.max_err_cm,
        walk_summary.best_lag_ticks,
        walk_summary.aligned_o4.verdict.label(),
        walk_summary.aligned_o4.matched_samples,
        walk_summary.aligned_o4.mean_err_cm,
        walk_summary.aligned_o4.p95_err_cm,
        walk_summary.aligned_o4.max_err_cm,
        // Exp B1
        slam_air_summary.client_xz,
        slam_air_summary.server_xz,
        slam_air_summary.client_peak_dy,
        slam_air_summary.server_peak_dy,
        slam_air_summary.raw_o4.verdict.label(),
        slam_air_summary.raw_o4.mean_err_cm,
        slam_air_summary.raw_o4.p95_err_cm,
        slam_air_summary.raw_o4.max_err_cm,
        slam_air_summary.best_lag_ticks,
        slam_air_summary.aligned_o4.verdict.label(),
        slam_air_summary.aligned_o4.mean_err_cm,
        slam_air_summary.aligned_o4.p95_err_cm,
        slam_air_summary.aligned_o4.max_err_cm,
        // Exp B2
        slam_gnd_summary.client_xz,
        slam_gnd_summary.server_xz,
        slam_gnd_summary.client_peak_dy,
        slam_gnd_summary.server_peak_dy,
        slam_gnd_summary.raw_o4.verdict.label(),
        slam_gnd_summary.raw_o4.mean_err_cm,
        slam_gnd_summary.raw_o4.p95_err_cm,
        slam_gnd_summary.raw_o4.max_err_cm,
        slam_gnd_summary.best_lag_ticks,
        slam_gnd_summary.aligned_o4.verdict.label(),
        slam_gnd_summary.aligned_o4.mean_err_cm,
        slam_gnd_summary.aligned_o4.p95_err_cm,
        slam_gnd_summary.aligned_o4.max_err_cm,
        // Exp D1
        wb_roll_summary.client_xz,
        wb_roll_summary.server_xz,
        wb_roll_summary.client_peak_dy,
        wb_roll_summary.server_peak_dy,
        wb_roll_summary.raw_o4.verdict.label(),
        wb_roll_summary.raw_o4.mean_err_cm,
        wb_roll_summary.raw_o4.p95_err_cm,
        wb_roll_summary.raw_o4.max_err_cm,
        wb_roll_summary.best_lag_ticks,
        wb_roll_summary.aligned_o4.verdict.label(),
        wb_roll_summary.aligned_o4.mean_err_cm,
        wb_roll_summary.aligned_o4.p95_err_cm,
        wb_roll_summary.aligned_o4.max_err_cm,
        // Exp D2
        wb_grapple_summary.client_xz,
        wb_grapple_summary.server_xz,
        wb_grapple_summary.client_peak_dy,
        wb_grapple_summary.server_peak_dy,
        wb_grapple_summary.raw_o4.verdict.label(),
        wb_grapple_summary.raw_o4.mean_err_cm,
        wb_grapple_summary.raw_o4.p95_err_cm,
        wb_grapple_summary.raw_o4.max_err_cm,
        wb_grapple_summary.best_lag_ticks,
        wb_grapple_summary.aligned_o4.verdict.label(),
        wb_grapple_summary.aligned_o4.mean_err_cm,
        wb_grapple_summary.aligned_o4.p95_err_cm,
        wb_grapple_summary.aligned_o4.max_err_cm,
        // Table
        slam_air_summary.server_xz,
        slam_air_summary.server_peak_dy,
        slam_gnd_summary.server_xz,
        slam_gnd_summary.server_peak_dy,
        wb_roll_summary.server_xz,
        wb_grapple_summary.server_xz,
    );
    fs::write(&out_path, &md).map_err(|e| format!("write Stage D report: {e}"))?;
    println!("{md}");
    let all_summaries = [
        ("slam_air", &slam_air_summary.aligned_o4.verdict),
        ("slam_gnd", &slam_gnd_summary.aligned_o4.verdict),
        ("wb_roll", &wb_roll_summary.aligned_o4.verdict),
        ("wb_grapple", &wb_grapple_summary.aligned_o4.verdict),
    ];
    let failing: Vec<String> = all_summaries
        .iter()
        .filter(|(_, v)| !matches!(v, VerdictV2::ExactParity | VerdictV2::Pass))
        .map(|(name, v)| format!("{name}={}", v.label()))
        .collect();
    if !failing.is_empty() {
        return Err(format!(
            "P5 active prediction & KB arbitration failed ({}, see {})",
            failing.join(", "),
            out_path.display()
        ));
    }
    Ok(out_path)
}
