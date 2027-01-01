//! Shared L3 real-client (`Overwatch.exe` 104319) harness for mechanism batch conformance.
//!
//! Zero visible windows: launches `Overwatch.exe` offscreen and immediately hides it via
//! `hide_process_window`. Reuses `p5_calibration` and `orpheus_launcher::p5_sampler`/`p5_input`.
//! Hard gates: never fakes `0.0cm` on `matched < 15` (`SETUP_FAILED`), and never allows
//! stationary `0.00m` false greens on mobility/input cases (`CLIENT_USABILITY_FAIL` / `CAMERA_OR_UI_FAIL`).

use std::collections::BTreeMap;
use std::fs;
use std::net::{SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::Arc;
use std::time::{Duration, Instant};

use orpheus_launcher::p5_input::{
    SC_A, SC_D, SC_E, SC_H, SC_LSHIFT, SC_Q, SC_V, SC_W, VK_A, VK_D, VK_E, VK_H, VK_Q, VK_SHIFT,
    VK_V, VK_W, WindowInputGuard, hide_process_window,
};
use orpheus_launcher::p5_sampler::{
    PeFingerprint, ProcessModuleInfo, ReadOnlyProcessSampler, find_process_module,
    read_pe_fingerprint,
};
use orpheus_launcher::{LaunchOptions, launch_and_inject_client_with_extra_args};
use orpheus_wire::jam_codec::Schemas;

use crate::adapters::{ManagedServer, ServerKind, SpawnOptions, default_runtime_dir};
use crate::anchors::{find_clear_duel_pair, find_clear_duel_pair_at};
use crate::control::LockstepClient;
use crate::p5_calibration::{
    ActiveSession, calibrate_feet_candidates, evaluate_trace_against_pred, is_sane_world_pos,
    read_first_player_actor_full, read_room_barriers, read_room_pets,
    record_closed_loop_trace_with_opts, reload_mods, separate_predicted_mover_with_ms,
    swap_hero_and_wait,
};
use crate::wire_client::{GameClient, LobbyClient, aim_angles};

pub const PR_DEFAULT_OPEN_SPOT: [f32; 3] = [54.565, 1.0, 42.148];
pub const PR_OUTSIDE_SPAWN: [f32; 3] = [40.0, 2.0, 18.0];
pub const PR_DEFAULT_WAYPOINTS: [[f32; 3]; 3] = [
    [46.565, 1.0, 42.148],
    [58.565, 1.0, 44.148],
    [60.565, 2.720, 20.148],
];
const MIN_MATCHED_SAMPLES: usize = 15;

#[derive(Clone, Copy, Debug)]
pub struct GoldenExportSpec {
    pub case_id: &'static str,
    pub hero: &'static str,
    pub mechanic: &'static str,
    pub inputs: &'static [&'static str],
}

struct LocalChildGuard(Option<Child>);

impl Drop for LocalChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = (child.kill()).ok();
            let _ = (child.wait()).ok();
        }
        if let Ok(Some(info)) = find_process_module("Overwatch.exe") {
            let _ = (std::process::Command::new("taskkill")
                .args(["/F", "/PID", &info.pid.to_string()])
                .output())
            .ok();
        }
    }
}

#[derive(Clone, Debug)]
pub struct L3Result {
    pub verdict: &'static str,
    pub passed: bool,
    pub summary: String,
}

impl L3Result {
    pub fn pass(summary: impl Into<String>) -> Self {
        Self {
            verdict: "PASS",
            passed: true,
            summary: summary.into(),
        }
    }

    pub fn fail(verdict: &'static str, summary: impl Into<String>) -> Self {
        Self {
            verdict,
            passed: false,
            summary: summary.into(),
        }
    }
}

pub fn hero_guid_hex(guid: u64) -> String {
    format!("0x{guid:016X}")
}

pub fn resolve_retail_overwatch_exe() -> Result<(PathBuf, PeFingerprint), String> {
    let local_app_data =
        std::env::var("LOCALAPPDATA").map_err(|e| format!("LOCALAPPDATA unset: {e}"))?;
    let game_path_file = PathBuf::from(local_app_data)
        .join("ORPHEUS")
        .join("game_path.txt");
    let raw = fs::read_to_string(&game_path_file)
        .map_err(|e| format!("read {}: {e}", game_path_file.display()))?;
    let exe_path = PathBuf::from(raw.trim());
    if !exe_path.is_file() {
        return Err(format!("Overwatch.exe not found at {}", exe_path.display()));
    }
    let fp = read_pe_fingerprint(&exe_path)
        .map_err(|e| format!("read_pe_fingerprint({}): {e}", exe_path.display()))?;
    Ok((exe_path, fp))
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn dist_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

pub(crate) type ActorSnapshotWithTick = ([f32; 3], [f32; 3], f32, u8, u32);

pub(crate) fn read_actor_with_tick(
    debug_addr: SocketAddrV4,
    entity: u32,
) -> Option<ActorSnapshotWithTick> {
    let st = LockstepClient::get_rust_actors(debug_addr).ok()?;
    for room in st["rooms"].as_array()? {
        let sim_tick = room["sim_tick"].as_u64().unwrap_or(0) as u32;
        for actor in room["actors"].as_array()? {
            if actor["entity"].as_u64() == Some(u64::from(entity)) {
                let p = actor["position"].as_array()?;
                if p.len() == 3 {
                    let pos = [
                        p[0].as_f64()? as f32,
                        p[1].as_f64()? as f32,
                        p[2].as_f64()? as f32,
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
                    let hp = actor["health"].as_f64().unwrap_or(200.0) as f32;
                    let team = actor["team"].as_u64().unwrap_or(0) as u8;
                    return Some((pos, vel, hp, team, sim_tick));
                }
            }
        }
    }
    None
}

pub(crate) fn read_actor_by_entity(
    debug_addr: SocketAddrV4,
    entity: u32,
) -> Option<([f32; 3], f32, u8)> {
    read_actor_with_tick(debug_addr, entity).map(|(p, _, hp, team, _)| (p, hp, team))
}

fn read_all_player_entities(debug_addr: SocketAddrV4) -> Vec<(u32, [f32; 3], f32, u8)> {
    let mut out = Vec::new();
    let Ok(st) = LockstepClient::get_rust_actors(debug_addr) else {
        return out;
    };
    let Some(rooms) = st["rooms"].as_array() else {
        return out;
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
            if let (Some(ent), Some(p)) = (actor["entity"].as_u64(), actor["position"].as_array()) {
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
    out
}

pub struct L3SoloSession {
    sess: Option<ActiveSession>,
    pub exe_path: PathBuf,
    pub base_seed: u64,
    pub restarts: u64,
    pub swaps_in_session: usize,
    pub has_paused_in_session: bool,
    pub fp: PeFingerprint,
    pub feet_cands: Vec<u64>,
    pub pred_addrs: Vec<u64>,
    pub repl_addrs: Vec<u64>,
    pub current_hero_guid: Option<String>,
    pub waypoints: [[f32; 3]; 3],
}

impl L3SoloSession {
    pub fn start(seed: u64) -> Result<Self, String> {
        let (exe_path, fp) = resolve_retail_overwatch_exe()?;
        let sess = ActiveSession::start(&exe_path, seed)?;
        Ok(Self {
            sess: Some(sess),
            exe_path,
            base_seed: seed,
            restarts: 0,
            swaps_in_session: 0,
            has_paused_in_session: false,
            fp,
            feet_cands: Vec::new(),
            pred_addrs: Vec::new(),
            repl_addrs: Vec::new(),
            current_hero_guid: None,
            waypoints: PR_DEFAULT_WAYPOINTS,
        })
    }

    fn sess(&self) -> &ActiveSession {
        self.sess
            .as_ref()
            .expect("L3SoloSession active session missing")
    }

    fn sess_mut(&mut self) -> &mut ActiveSession {
        self.sess
            .as_mut()
            .expect("L3SoloSession active session missing")
    }

    fn restart_session(&mut self) -> Result<(), String> {
        eprintln!(
            "[L3Solo] restarting Overwatch.exe session (restarts={} swaps_in_session={})",
            self.restarts + 1,
            self.swaps_in_session
        );
        // Drop old ActiveSession BEFORE starting the next so zero Overwatch.exe overlap.
        let _ = self.sess.take();
        let exit_deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < exit_deadline {
            if matches!(find_process_module("Overwatch.exe"), Ok(None)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        self.restarts += 1;
        let next_seed = self.base_seed.wrapping_add(self.restarts * 1000);
        let sess = ActiveSession::start(&self.exe_path, next_seed)?;
        self.sess = Some(sess);
        self.feet_cands.clear();
        self.pred_addrs.clear();
        self.repl_addrs.clear();
        self.current_hero_guid = None;
        self.swaps_in_session = 0;
        self.has_paused_in_session = false;
        Ok(())
    }

    pub fn is_client_alive(&self) -> bool {
        let pid = self.sess().mod_info.pid;
        matches!(
            find_process_module("Overwatch.exe"),
            Ok(Some(info)) if info.pid == pid
        )
    }

    fn swap_to_hero(&mut self, hero_guid: u64) -> Result<(), String> {
        let hex = hero_guid_hex(hero_guid);
        let (debug_addr, lua_path, prev_ent) = {
            let s = self.sess();
            (s.debug_addr, s.lua_path.clone(), s.cur_entity)
        };
        let new_ent = swap_hero_and_wait(debug_addr, &lua_path, &hex, prev_ent)?;
        self.sess_mut().cur_entity = new_ent;
        self.current_hero_guid = Some(hex);
        self.swaps_in_session += 1;
        self.feet_cands.clear();
        self.pred_addrs.clear();
        self.repl_addrs.clear();
        Ok(())
    }

    fn ensure_hero_feet(&mut self, hero_guid: u64, force_zero_pause: bool) -> Result<(), String> {
        let hex = hero_guid_hex(hero_guid);
        if force_zero_pause && self.has_paused_in_session {
            self.restart_session()?;
        }
        let need_swap = self.current_hero_guid.as_deref() != Some(hex.as_str());
        if need_swap {
            if let Err(first_err) = self.swap_to_hero(hero_guid) {
                let faults = LockstepClient::get_rust_state(self.sess().debug_addr)
                    .ok()
                    .and_then(|s| s.get("faults").cloned())
                    .unwrap_or(serde_json::Value::Null);
                eprintln!(
                    "[L3Solo] swap failed ({first_err}) faults={faults}; restarting session once"
                );
                self.restart_session()?;
                self.swap_to_hero(hero_guid)?;
            }
        }
        if !self.feet_cands.is_empty() {
            return Ok(());
        }
        let (debug_addr, lua_path) = {
            let s = self.sess();
            (s.debug_addr, s.lua_path.clone())
        };
        match calibrate_feet_candidates(
            &self.sess().sampler,
            debug_addr,
            &lua_path,
            &self.waypoints,
        ) {
            Ok(cands) => {
                self.feet_cands = cands;
                Ok(())
            }
            Err(first_err) => {
                eprintln!("[L3Solo] feet calibrate failed ({first_err}); restarting session once");
                self.restart_session()?;
                self.swap_to_hero(hero_guid)?;
                let (debug_addr, lua_path) = {
                    let s = self.sess();
                    (s.debug_addr, s.lua_path.clone())
                };
                let cands = calibrate_feet_candidates(
                    &self.sess().sampler,
                    debug_addr,
                    &lua_path,
                    &self.waypoints,
                )?;
                self.feet_cands = cands;
                Ok(())
            }
        }
    }

    fn ensure_pred_after_trace(&mut self) -> Result<(), String> {
        if !self.pred_addrs.is_empty() {
            return Ok(());
        }
        let (debug_addr, lua_path, pid) = {
            let s = self.sess();
            (s.debug_addr, s.lua_path.clone(), s.mod_info.pid)
        };
        let cands = self.feet_cands.clone();
        self.has_paused_in_session = true;
        let (pred_addrs, repl_addrs, _, _) = separate_predicted_mover_with_ms(
            &self.sess().sampler,
            pid,
            debug_addr,
            &self.sess().lockstep,
            &lua_path,
            &cands,
            240,
        )?;
        if pred_addrs.is_empty() {
            return Err("separate_predicted_mover_with_ms returned 0 pred_addrs".to_owned());
        }
        self.pred_addrs = pred_addrs;
        self.repl_addrs = repl_addrs;
        Ok(())
    }

    fn active_trace_addrs(&self) -> Vec<u64> {
        if !self.pred_addrs.is_empty() {
            self.pred_addrs.clone()
        } else {
            self.feet_cands.clone()
        }
    }

    pub fn ensure_hero(&mut self, hero_guid: u64) -> Result<(), String> {
        self.ensure_hero_feet(hero_guid, false)?;
        if let Err(first_err) = self.ensure_pred_after_trace() {
            eprintln!(
                "[L3Solo] ensure_pred_after_trace failed ({first_err}); restarting session once"
            );
            self.restart_session()?;
            self.ensure_hero_feet(hero_guid, false)?;
            self.ensure_pred_after_trace()?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn probe_ability_trace_zero_pause(
        &mut self,
        hero_guid: u64,
        start_pos: [f32; 3],
        ult_percent: Option<f64>,
        total_ms: u64,
        min_srv_xz: f32,
        max_mean_cm: f64,
        max_max_cm: f64,
        on_ms: impl FnMut(u64, &mut WindowInputGuard),
    ) -> L3Result {
        self.probe_ability_trace_inner(
            hero_guid,
            start_pos,
            ult_percent,
            total_ms,
            min_srv_xz,
            max_mean_cm,
            max_max_cm,
            true,
            None,
            on_ms,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn probe_ability_trace_zero_pause_export(
        &mut self,
        hero_guid: u64,
        start_pos: [f32; 3],
        ult_percent: Option<f64>,
        total_ms: u64,
        min_srv_xz: f32,
        max_mean_cm: f64,
        max_max_cm: f64,
        export: GoldenExportSpec,
        on_ms: impl FnMut(u64, &mut WindowInputGuard),
    ) -> L3Result {
        self.probe_ability_trace_inner(
            hero_guid,
            start_pos,
            ult_percent,
            total_ms,
            min_srv_xz,
            max_mean_cm,
            max_max_cm,
            true,
            Some(export),
            on_ms,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn probe_ability_trace_export(
        &mut self,
        hero_guid: u64,
        start_pos: [f32; 3],
        ult_percent: Option<f64>,
        total_ms: u64,
        min_srv_xz: f32,
        max_mean_cm: f64,
        max_max_cm: f64,
        export: GoldenExportSpec,
        on_ms: impl FnMut(u64, &mut WindowInputGuard),
    ) -> L3Result {
        self.probe_ability_trace_inner(
            hero_guid,
            start_pos,
            ult_percent,
            total_ms,
            min_srv_xz,
            max_mean_cm,
            max_max_cm,
            false,
            Some(export),
            on_ms,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn probe_ability_trace_inner(
        &mut self,
        hero_guid: u64,
        start_pos: [f32; 3],
        ult_percent: Option<f64>,
        total_ms: u64,
        min_srv_xz: f32,
        max_mean_cm: f64,
        max_max_cm: f64,
        zero_pause: bool,
        export: Option<GoldenExportSpec>,
        mut on_ms: impl FnMut(u64, &mut WindowInputGuard),
    ) -> L3Result {
        assert!(
            max_mean_cm <= 20.0 && max_max_cm <= 50.0,
            "L3 O4 threshold must stay within <=20.0cm mean / <=50.0cm max, got mean={max_mean_cm} max={max_max_cm}"
        );
        let prep = if zero_pause {
            self.ensure_hero_feet(hero_guid, true)
        } else {
            self.ensure_hero(hero_guid)
        };
        if let Err(e) = prep {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let mut last_trace = None;
        let mut last_sum = None;
        for attempt in 0..2 {
            let cands = self.active_trace_addrs();
            let trace = match record_closed_loop_trace_with_opts(
                self.sess(),
                &cands,
                start_pos,
                ult_percent,
                true,
                total_ms,
                &mut on_ms,
            ) {
                Ok(t) => t,
                Err(e) => {
                    return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED trace: {e}"));
                }
            };
            if let Err(e) = self.ensure_pred_after_trace() {
                if attempt == 0 && self.restart_session().is_ok() {
                    let _ = (if zero_pause {
                        self.ensure_hero_feet(hero_guid, true)
                    } else {
                        self.ensure_hero(hero_guid)
                    })
                    .ok();
                    continue;
                }
                return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
            }
            let sum = evaluate_trace_against_pred(
                &trace,
                &self.pred_addrs,
                self.fp.time_date_stamp,
                self.fp.size_of_image,
            );
            let matched = sum.aligned_o4.matched_samples;
            last_trace = Some(trace);
            last_sum = Some(sum);
            if matched >= MIN_MATCHED_SAMPLES || !self.is_client_alive() || attempt == 1 {
                break;
            }
            if self.restart_session().is_ok() {
                let _ = (if zero_pause {
                    self.ensure_hero_feet(hero_guid, true)
                } else {
                    self.ensure_hero(hero_guid)
                })
                .ok();
            }
        }
        let (Some(trace), Some(sum)) = (last_trace, last_sum) else {
            return L3Result::fail("SETUP_FAILED", "SETUP_FAILED empty trace");
        };
        let alive = self.is_client_alive();
        if !alive {
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!("CLIENT_DEAD after input (srv_xz={:.2}m)", sum.server_xz),
            );
        }
        if sum.aligned_o4.matched_samples < MIN_MATCHED_SAMPLES {
            return L3Result::fail(
                "SETUP_FAILED",
                format!(
                    "SETUP_FAILED matched={} (<{MIN_MATCHED_SAMPLES}) srv_xz={:.2}m",
                    sum.aligned_o4.matched_samples, sum.server_xz
                ),
            );
        }
        let mut min_client_y = f32::INFINITY;
        if let Some(idx) = trace.addrs.iter().position(|&a| a == sum.best_addr) {
            for &(_, cp) in &trace.client_samples[idx] {
                min_client_y = min_client_y.min(cp[1]);
            }
        } else {
            for &addr in &self.pred_addrs {
                if let Some(idx) = trace.addrs.iter().position(|&a| a == addr) {
                    for &(_, cp) in &trace.client_samples[idx] {
                        min_client_y = min_client_y.min(cp[1]);
                    }
                }
            }
        }
        let summary = format!(
            "matched={} lag={} mean={:.1}cm max={:.1}cm cli_xz={:.2}m srv_xz={:.2}m min_y={:.2} alive=true",
            sum.aligned_o4.matched_samples,
            sum.best_lag_ticks,
            sum.aligned_o4.mean_err_cm,
            sum.aligned_o4.max_err_cm,
            sum.client_xz,
            sum.server_xz,
            if min_client_y.is_finite() {
                min_client_y
            } else {
                start_pos[1]
            },
        );
        if min_client_y.is_finite() && min_client_y < start_pos[1] - 3.0 {
            return L3Result::fail("CAMERA_OR_UI_FAIL", format!("SANK_UNDERGROUND {summary}"));
        }
        if min_srv_xz > 0.0
            && (sum.server_peak_xz < min_srv_xz || sum.client_peak_xz < min_srv_xz * 0.5)
        {
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!("INSUFFICIENT_DISP(min={min_srv_xz:.2}m) {summary}"),
            );
        }
        if sum.aligned_o4.mean_err_cm > max_mean_cm || sum.aligned_o4.max_err_cm > max_max_cm {
            if let Some(idx) = trace.addrs.iter().position(|&a| a == sum.best_addr) {
                let mut worst: Vec<(f32, u32, [f32; 3], [f32; 3])> = Vec::new();
                for &(ct, cp) in &trace.client_samples[idx] {
                    let Ok(st) = u32::try_from(i64::from(ct) + i64::from(sum.best_lag_ticks))
                    else {
                        continue;
                    };
                    if let Some(&(_, sp)) = trace.server_samples.iter().find(|&&(t, _)| t == st) {
                        worst.push((dist3(cp, sp) * 100.0, ct, sp, cp));
                    }
                }
                worst.sort_by(|a, b| b.0.total_cmp(&a.0));
                for (err_cm, ct, sp, cp) in worst.into_iter().take(3) {
                    eprintln!(
                        "  [DIAG:WORST] hero=0x{hero_guid:x} t={ct} lag={} err={err_cm:.1}cm srv={sp:?} cli={cp:?}",
                        sum.best_lag_ticks
                    );
                }
                let mut seq: Vec<(u32, [f32; 3], [f32; 3])> = Vec::new();
                for &(ct, cp) in &trace.client_samples[idx] {
                    let Ok(st) = u32::try_from(i64::from(ct) + i64::from(sum.best_lag_ticks))
                    else {
                        continue;
                    };
                    if let Some(&(_, sp)) = trace.server_samples.iter().find(|&&(t, _)| t == st) {
                        seq.push((ct, sp, cp));
                    }
                }
                seq.sort_by_key(|x| x.0);
                for (ct, sp, cp) in seq {
                    let err = dist3(cp, sp) * 100.0;
                    let st_target =
                        u32::try_from(i64::from(ct) + i64::from(sum.best_lag_ticks)).ok();
                    let meta = st_target
                        .and_then(|st| trace.server_meta.iter().find(|m| m.0 == st))
                        .map(|&(_, ms, st, v)| format!(" ms={ms} st={st} vz={:.2}", v[2]))
                        .unwrap_or_default();
                    eprintln!(
                        "  [DIAG:SEQ] t={ct:02} err={err:5.1}cm srv=({:.3},{:.3}) cli=({:.3},{:.3}){meta}",
                        sp[1], sp[2], cp[1], cp[2]
                    );
                }
            }
            return L3Result::fail("VISUAL_SPATIAL_MISMATCH", summary);
        }
        if let Some(spec) = export {
            let cli_samples = trace
                .addrs
                .iter()
                .position(|&a| a == sum.best_addr)
                .map(|idx| {
                    trace.client_samples[idx]
                        .iter()
                        .map(|&(tick, pos)| crate::p5_calibration::P5TapeSample {
                            tick,
                            position: pos,
                            velocity: None,
                            reticle: None,
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let srv_samples = trace
                .server_samples
                .iter()
                .map(|&(tick, pos)| crate::p5_calibration::P5TapeSample {
                    tick,
                    position: pos,
                    velocity: None,
                    reticle: None,
                })
                .collect::<Vec<_>>();
            let command_tape = if let Some(first_cli) = cli_samples.first() {
                reconstruct_command_tape_from_samples(first_cli.position, &srv_samples)
            } else {
                Vec::new()
            };
            let golden = crate::live_harness::GoldenClientTrace {
                schema_version: 1,
                case_id: spec.case_id.to_owned(),
                hero: spec.hero.to_owned(),
                mechanic: spec.mechanic.to_owned(),
                build: 104_319,
                inputs: spec.inputs.iter().map(|s| (*s).to_owned()).collect(),
                command_tape,
                max_mean_err_cm: max_mean_cm,
                max_peak_err_cm: max_max_cm,
                lag_ticks: sum.best_lag_ticks,
                server_samples: srv_samples,
                samples: cli_samples,
            };
            match crate::live_harness::replay_golden_trace(&golden) {
                Ok(replay_res) => match crate::live_harness::export_golden_trace(&golden) {
                    Ok(Some(path)) => eprintln!(
                        "[GoldenTrace] exported {} (replay mean={:.1}cm max={:.1}cm)",
                        path.display(),
                        replay_res.mean_err_cm,
                        replay_res.max_err_cm
                    ),
                    Ok(None) => {}
                    Err(e) => eprintln!("[GoldenTrace] export failed for {}: {e}", spec.case_id),
                },
                Err(e) => eprintln!(
                    "[GoldenTrace] skipped {} (reconstructed replay did not pass: {e})",
                    spec.case_id
                ),
            }
        }
        L3Result::pass(summary)
    }

    pub fn probe_junkrat_tire(&mut self, hero_guid: u64, start_pos: [f32; 3]) -> L3Result {
        if let Err(e) = self.ensure_hero(hero_guid) {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let debug_addr = self.sess().debug_addr;
        let pets_before = read_room_pets(debug_addr).len();
        let mut q_dn = false;
        let mut w_dn = false;
        let mut l_dn = false;
        let mut last_poll_ms = 0u64;
        let mut peak_pets = pets_before;
        let mut tire_start: Option<[f32; 3]> = None;
        let mut tire_max_disp_xz = 0.0_f32;
        let mut tire_min_y = f32::INFINITY;
        let cands = self.active_trace_addrs();
        let trace = match record_closed_loop_trace_with_opts(
            self.sess(),
            &cands,
            start_pos,
            Some(100.0),
            true,
            2800,
            |ms, g| {
                tap_key_once(g, ms, 80, 220, VK_Q, SC_Q, &mut q_dn);
                tap_key_once(g, ms, 1100, 2350, VK_W, SC_W, &mut w_dn);
                hold_mouse_once(g, ms, 2450, 2600, false, &mut l_dn);
                // Sample live RIP-Tire pet BEFORE LMB detonation at 2450ms.
                if (300..=2420).contains(&ms) && ms.saturating_sub(last_poll_ms) >= 80 {
                    last_poll_ms = ms;
                    let pets = read_room_pets(debug_addr);
                    if pets.len() > peak_pets {
                        peak_pets = pets.len();
                    }
                    if let Some(pet) = pets.last() {
                        if let Some(p) = pet["position"].as_array() {
                            if p.len() == 3 {
                                let pos = [
                                    p[0].as_f64().unwrap_or(0.0) as f32,
                                    p[1].as_f64().unwrap_or(0.0) as f32,
                                    p[2].as_f64().unwrap_or(0.0) as f32,
                                ];
                                let p0 = *tire_start.get_or_insert(pos);
                                tire_max_disp_xz = tire_max_disp_xz.max(dist_xz(p0, pos));
                                tire_min_y = tire_min_y.min(pos[1]);
                            }
                        }
                    }
                }
            },
        ) {
            Ok(t) => t,
            Err(e) => return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED trace: {e}")),
        };
        std::thread::sleep(Duration::from_millis(800));
        let pets_after = read_room_pets(debug_addr).len();
        let alive = self.is_client_alive();
        if !alive {
            return L3Result::fail("CLIENT_USABILITY_FAIL", "CLIENT_DEAD during RIP-Tire probe");
        }
        if let Err(e) = self.ensure_pred_after_trace() {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let sum = evaluate_trace_against_pred(
            &trace,
            &self.pred_addrs,
            self.fp.time_date_stamp,
            self.fp.size_of_image,
        );
        if sum.aligned_o4.matched_samples < MIN_MATCHED_SAMPLES {
            return L3Result::fail(
                "SETUP_FAILED",
                format!(
                    "SETUP_FAILED tire matched={} (<{MIN_MATCHED_SAMPLES})",
                    sum.aligned_o4.matched_samples
                ),
            );
        }
        let mut min_client_y = f32::INFINITY;
        if let Some(idx) = trace.addrs.iter().position(|&a| a == sum.best_addr) {
            for &(_, cp) in &trace.client_samples[idx] {
                min_client_y = min_client_y.min(cp[1]);
            }
        } else {
            for &addr in &self.pred_addrs {
                if let Some(idx) = trace.addrs.iter().position(|&a| a == addr) {
                    for &(_, cp) in &trace.client_samples[idx] {
                        min_client_y = min_client_y.min(cp[1]);
                    }
                }
            }
        }
        let tire_y_txt = if tire_min_y.is_finite() {
            format!("{tire_min_y:.2}")
        } else {
            "N/A".to_owned()
        };
        let summary = format!(
            "pets={pets_before}->{peak_pets}->{pets_after} tire_xz={tire_max_disp_xz:.2}m tire_min_y={tire_y_txt} matched={} mean={:.1}cm max={:.1}cm alive=true",
            sum.aligned_o4.matched_samples, sum.aligned_o4.mean_err_cm, sum.aligned_o4.max_err_cm,
        );
        if (tire_min_y.is_finite() && tire_min_y < start_pos[1] - 2.0)
            || (min_client_y.is_finite() && min_client_y < start_pos[1] - 3.0)
        {
            return L3Result::fail("CAMERA_OR_UI_FAIL", format!("SANK_UNDERGROUND {summary}"));
        }
        if peak_pets <= pets_before {
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!("TIRE_NEVER_SPAWNED {summary}"),
            );
        }
        if tire_max_disp_xz < 1.0 {
            return L3Result::fail("CLIENT_USABILITY_FAIL", format!("TIRE_NO_MOVE {summary}"));
        }
        if pets_after > pets_before {
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!("TIRE_FAILED_DETONATE {summary}"),
            );
        }
        L3Result::pass(summary)
    }

    pub fn probe_mei_wall(&mut self, hero_guid: u64, start_pos: [f32; 3]) -> L3Result {
        if let Err(e) = self.ensure_hero(hero_guid) {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let debug_addr = self.sess().debug_addr;
        let mut e_dn = false;
        let mut l_dn = false;
        let mut w_dn = false;
        let mut checked_preview = false;
        let mut preview_pillars = 0usize;
        let cands = self.active_trace_addrs();
        let trace = match record_closed_loop_trace_with_opts(
            self.sess(),
            &cands,
            start_pos,
            None,
            true,
            1650,
            |ms, g| {
                tap_key_once(g, ms, 80, 200, VK_E, SC_E, &mut e_dn);
                if ms >= 500 && !checked_preview {
                    checked_preview = true;
                    preview_pillars = read_room_barriers(debug_addr)
                        .iter()
                        .filter(|b| b["solid_wall"].as_bool() == Some(true))
                        .count();
                }
                hold_mouse_once(g, ms, 700, 860, false, &mut l_dn);
                tap_key_once(g, ms, 1050, 1450, VK_W, SC_W, &mut w_dn);
            },
        ) {
            Ok(t) => t,
            Err(e) => return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED trace: {e}")),
        };
        let alive = self.is_client_alive();
        if !alive {
            return L3Result::fail("CLIENT_USABILITY_FAIL", "CLIENT_DEAD during Mei Wall probe");
        }
        if let Err(e) = self.ensure_pred_after_trace() {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let sum = evaluate_trace_against_pred(
            &trace,
            &self.pred_addrs,
            self.fp.time_date_stamp,
            self.fp.size_of_image,
        );
        if sum.aligned_o4.matched_samples < MIN_MATCHED_SAMPLES {
            return L3Result::fail(
                "SETUP_FAILED",
                format!(
                    "SETUP_FAILED matched={} (<{MIN_MATCHED_SAMPLES}) during Mei Wall probe",
                    sum.aligned_o4.matched_samples
                ),
            );
        }
        let deployed_pillars = read_room_barriers(debug_addr)
            .iter()
            .filter(|b| b["solid_wall"].as_bool() == Some(true))
            .count();
        let summary = format!(
            "e_prev={preview_pillars} lmb_pillars={deployed_pillars} matched={} mean={:.1}cm max={:.1}cm srv_xz={:.2}m cli_xz={:.2}m alive=true",
            sum.aligned_o4.matched_samples,
            sum.aligned_o4.mean_err_cm,
            sum.aligned_o4.max_err_cm,
            sum.server_xz,
            sum.client_xz,
        );
        if preview_pillars > 0 {
            return L3Result::fail(
                "CAMERA_OR_UI_FAIL",
                format!("MEI_E_AUTO_DEPLOYED_NO_PREVIEW {summary}"),
            );
        }
        if deployed_pillars != 5 {
            let barriers = read_room_barriers(debug_addr);
            let pets = read_room_pets(debug_addr);
            let players = read_all_player_entities(debug_addr);
            eprintln!(
                "  [DIAG:MEI-WALL] start={start_pos:?} barriers={} pets={} players={players:?} raw_barriers={barriers:?}",
                barriers.len(),
                pets.len()
            );
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!(
                    "MEI_WALL_NOT_DEPLOYED(e_prev={preview_pillars},lmb={deployed_pillars},exp=5) {summary}"
                ),
            );
        }
        if sum.aligned_o4.mean_err_cm > 20.0 || sum.aligned_o4.max_err_cm > 20.0 {
            return L3Result::fail("VISUAL_SPATIAL_MISMATCH", summary);
        }
        if sum.server_xz < 0.8 {
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!("MEI_STUCK_AFTER_E {summary}"),
            );
        }
        L3Result::pass(summary)
    }

    pub fn probe_barrier_3d(
        &mut self,
        hero_guid: u64,
        start_pos: [f32; 3],
        ult_percent: Option<f64>,
        total_ms: u64,
        mut on_ms: impl FnMut(u64, &mut WindowInputGuard),
        check_barrier: impl FnOnce(
            &[serde_json::Value],
            [f32; 3],
        ) -> Result<String, (&'static str, String)>,
    ) -> L3Result {
        if let Err(e) = self.ensure_hero(hero_guid) {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let mut last_active_barriers: Vec<serde_json::Value> = Vec::new();
        let mut last_sum = None;
        for attempt in 0..2 {
            let debug_addr = self.sess().debug_addr;
            let mut active_barriers: Vec<serde_json::Value> = Vec::new();
            let mut sampled_mid = false;
            let mut sampled_late = false;
            let cands = self.active_trace_addrs();
            let trace = match record_closed_loop_trace_with_opts(
                self.sess(),
                &cands,
                start_pos,
                ult_percent,
                true,
                total_ms,
                |ms, g| {
                    on_ms(ms, g);
                    if !sampled_mid && ms >= 550 {
                        sampled_mid = true;
                        active_barriers = read_room_barriers(debug_addr);
                    }
                    if !sampled_late && ms >= total_ms.saturating_sub(150) {
                        sampled_late = true;
                        if active_barriers.is_empty() {
                            active_barriers = read_room_barriers(debug_addr);
                        }
                    }
                },
            ) {
                Ok(t) => t,
                Err(e) => {
                    return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED trace: {e}"));
                }
            };
            let alive = self.is_client_alive();
            if !alive {
                return L3Result::fail("CLIENT_USABILITY_FAIL", "CLIENT_DEAD during barrier probe");
            }
            if let Err(e) = self.ensure_pred_after_trace() {
                if attempt == 0 && self.restart_session().is_ok() {
                    let _ = (self.ensure_hero(hero_guid)).ok();
                    continue;
                }
                return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
            }
            let sum = evaluate_trace_against_pred(
                &trace,
                &self.pred_addrs,
                self.fp.time_date_stamp,
                self.fp.size_of_image,
            );
            let matched = sum.aligned_o4.matched_samples;
            last_active_barriers = active_barriers;
            last_sum = Some(sum);
            if matched >= MIN_MATCHED_SAMPLES || !self.is_client_alive() || attempt == 1 {
                break;
            }
            eprintln!(
                "[L3Solo] barrier probe matched={matched} (<{MIN_MATCHED_SAMPLES}); restarting session once"
            );
            if self.restart_session().is_ok() {
                let _ = (self.ensure_hero(hero_guid)).ok();
            }
        }
        let Some(sum) = last_sum else {
            return L3Result::fail("SETUP_FAILED", "SETUP_FAILED empty barrier trace");
        };
        if sum.aligned_o4.matched_samples < MIN_MATCHED_SAMPLES {
            return L3Result::fail(
                "SETUP_FAILED",
                format!(
                    "SETUP_FAILED matched={} (<{MIN_MATCHED_SAMPLES}) during barrier probe",
                    sum.aligned_o4.matched_samples
                ),
            );
        }
        if sum.aligned_o4.mean_err_cm > 20.0 || sum.aligned_o4.max_err_cm > 50.0 {
            return L3Result::fail(
                "VISUAL_SPATIAL_MISMATCH",
                format!(
                    "BARRIER_O4_MISMATCH matched={} mean={:.1}cm (>20.0) max={:.1}cm (>50.0)",
                    sum.aligned_o4.matched_samples,
                    sum.aligned_o4.mean_err_cm,
                    sum.aligned_o4.max_err_cm
                ),
            );
        }
        let debug_addr = self.sess().debug_addr;
        let barriers = if !last_active_barriers.is_empty() {
            last_active_barriers
        } else {
            read_room_barriers(debug_addr)
        };
        let server_end = read_first_player_actor_full(debug_addr)
            .map(|(_, p, _, _)| p)
            .unwrap_or(start_pos);
        match check_barrier(&barriers, server_end) {
            Ok(b_info) => L3Result::pass(format!(
                "{b_info} matched={} mean={:.1}cm max={:.1}cm alive=true",
                sum.aligned_o4.matched_samples,
                sum.aligned_o4.mean_err_cm,
                sum.aligned_o4.max_err_cm
            )),
            Err((verdict, b_err)) => L3Result::fail(
                verdict,
                format!(
                    "{b_err} matched={} mean={:.1}cm max={:.1}cm alive=true",
                    sum.aligned_o4.matched_samples,
                    sum.aligned_o4.mean_err_cm,
                    sum.aligned_o4.max_err_cm
                ),
            ),
        }
    }

    pub fn probe_h_outside_spawn(&mut self, hero_guid: u64, outside_pos: [f32; 3]) -> L3Result {
        if let Err(e) = self.ensure_hero(hero_guid) {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let debug_addr = self.sess().debug_addr;
        let mut h_sent = false;
        let mut w_sent = false;
        let cands = self.active_trace_addrs();
        let trace = match record_closed_loop_trace_with_opts(
            self.sess(),
            &cands,
            outside_pos,
            None,
            true,
            1300,
            |ms, g| {
                tap_key_once(g, ms, 120, 220, VK_H, SC_H, &mut h_sent);
                tap_key_once(g, ms, 450, 1000, VK_W, SC_W, &mut w_sent);
            },
        ) {
            Ok(t) => t,
            Err(e) => return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED trace: {e}")),
        };
        let alive = self.is_client_alive();
        if !alive {
            return L3Result::fail("CLIENT_USABILITY_FAIL", "CLIENT_DEAD after H outside spawn");
        }
        if let Err(e) = self.ensure_pred_after_trace() {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let sum = evaluate_trace_against_pred(
            &trace,
            &self.pred_addrs,
            self.fp.time_date_stamp,
            self.fp.size_of_image,
        );
        let actor_ok = read_first_player_actor_full(debug_addr).is_some();
        if !actor_ok {
            return L3Result::fail(
                "CAMERA_OR_UI_FAIL",
                "ACTOR_MISSING after H press outside spawn",
            );
        }
        if sum.aligned_o4.matched_samples < MIN_MATCHED_SAMPLES {
            return L3Result::fail(
                "SETUP_FAILED",
                format!(
                    "SETUP_FAILED matched={} (<{MIN_MATCHED_SAMPLES}) during H probe",
                    sum.aligned_o4.matched_samples
                ),
            );
        }
        if sum.server_xz < 1.5 || sum.client_xz < 1.5 {
            return L3Result::fail(
                "CAMERA_OR_UI_FAIL",
                format!(
                    "H_OUTSIDE_LOCKED_INPUT srv_xz={:.2}m cli_xz={:.2}m matched={} mean={:.1}cm",
                    sum.server_xz,
                    sum.client_xz,
                    sum.aligned_o4.matched_samples,
                    sum.aligned_o4.mean_err_cm
                ),
            );
        }
        L3Result::pass(format!(
            "h_outside_alive=true srv_xz={:.2}m cli_xz={:.2}m matched={} mean={:.1}cm max={:.1}cm",
            sum.server_xz,
            sum.client_xz,
            sum.aligned_o4.matched_samples,
            sum.aligned_o4.mean_err_cm,
            sum.aligned_o4.max_err_cm
        ))
    }

    pub fn probe_quick_melee(&mut self, hero_guid: u64, start_pos: [f32; 3]) -> L3Result {
        if let Err(e) = self.ensure_hero(hero_guid) {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let debug_addr = self.sess().debug_addr;
        let mut v_sent = false;
        let mut w_sent = false;
        let cands = self.active_trace_addrs();
        let trace = match record_closed_loop_trace_with_opts(
            self.sess(),
            &cands,
            start_pos,
            None,
            true,
            1300,
            |ms, g| {
                tap_key_once(g, ms, 120, 220, VK_V, SC_V, &mut v_sent);
                tap_key_once(g, ms, 450, 1000, VK_W, SC_W, &mut w_sent);
            },
        ) {
            Ok(t) => t,
            Err(e) => return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED trace: {e}")),
        };
        let alive = self.is_client_alive();
        let faults = LockstepClient::get_rust_state(debug_addr)
            .ok()
            .and_then(|s| s.get("faults").cloned())
            .unwrap_or(serde_json::Value::Null);
        if !alive {
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!("CLIENT_DEAD after quick melee faults={faults}"),
            );
        }
        if let Err(e) = self.ensure_pred_after_trace() {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}"));
        }
        let sum = evaluate_trace_against_pred(
            &trace,
            &self.pred_addrs,
            self.fp.time_date_stamp,
            self.fp.size_of_image,
        );
        if sum.aligned_o4.matched_samples < MIN_MATCHED_SAMPLES {
            return L3Result::fail(
                "SETUP_FAILED",
                format!(
                    "SETUP_FAILED matched={} (<{MIN_MATCHED_SAMPLES}) faults={faults}",
                    sum.aligned_o4.matched_samples
                ),
            );
        }
        if sum.server_xz < 1.5 || sum.client_xz < 1.5 {
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!(
                    "MELEE_LOCKED_INPUT srv_xz={:.2}m cli_xz={:.2}m matched={} mean={:.1}cm faults={faults}",
                    sum.server_xz,
                    sum.client_xz,
                    sum.aligned_o4.matched_samples,
                    sum.aligned_o4.mean_err_cm
                ),
            );
        }
        L3Result::pass(format!(
            "melee_alive=true srv_xz={:.2}m cli_xz={:.2}m matched={} mean={:.1}cm max={:.1}cm faults={faults}",
            sum.server_xz,
            sum.client_xz,
            sum.aligned_o4.matched_samples,
            sum.aligned_o4.mean_err_cm,
            sum.aligned_o4.max_err_cm
        ))
    }

    pub fn debug_addr(&self) -> SocketAddrV4 {
        self.sess().debug_addr
    }
}

pub struct L3DuelSession {
    _tmp_dir: tempfile::TempDir,
    pub lua_path: PathBuf,
    _srv: ManagedServer,
    pub debug_addr: SocketAddrV4,
    _client_guard: LocalChildGuard,
    pub mod_info: ProcessModuleInfo,
    pub sampler: ReadOnlyProcessSampler,
    pub lockstep: LockstepClient,
    pub _fp: PeFingerprint,
    pub _host_lobby: LobbyClient,
    pub wire_client: GameClient,
    pub wire_entity: u32,
    pub wire_spawn_pos: [f32; 3],
    pub client_entity: u32,
    pub feet_cands: Vec<u64>,
    pub pred_addrs: Vec<u64>,
    pub repl_addrs: Vec<u64>,
}

impl L3DuelSession {
    pub fn start(
        seed: u64,
        lobby_schemas: Arc<Schemas>,
        game_schemas: Arc<Schemas>,
    ) -> Result<Self, String> {
        match Self::start_once(seed, Arc::clone(&lobby_schemas), Arc::clone(&game_schemas)) {
            Ok(duel) => Ok(duel),
            Err(first_err) => {
                eprintln!("[L3Duel] start retry after: {first_err}");
                std::thread::sleep(Duration::from_secs(2));
                Self::start_once(seed.wrapping_add(100_000), lobby_schemas, game_schemas)
            }
        }
    }

    fn start_once(
        _seed: u64,
        lobby_schemas: Arc<Schemas>,
        game_schemas: Arc<Schemas>,
    ) -> Result<Self, String> {
        let exit_deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < exit_deadline {
            if matches!(find_process_module("Overwatch.exe"), Ok(None)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }

        let (spot_a, spot_b) = find_clear_duel_pair_at(
            &default_runtime_dir(),
            0x0800_0000_0000_00d4,
            0x0230_0000_0000_0016,
            "Hybrid",
            &[4.5, 5.0, 6.0],
        )
        .unwrap_or(([0.0, 1.0, 0.0], [4.5, 1.0, 0.0]));
        let (exe_path, fp) = resolve_retail_overwatch_exe()?;
        let game_install = exe_path
            .parent()
            .and_then(Path::parent)
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();

        let tmp_dir = tempfile::TempDir::new().map_err(|e| format!("tempdir: {e}"))?;
        let lua_path = tmp_dir.path().join("l3_duel.lua");
        let noop = "return { abi = 2, info = { name = \"L3 Duel\", version = \"1.0\" }, on_tick = function(ctx, dt) return {} end }\n";
        fs::write(&lua_path, noop).map_err(|e| format!("write lua: {e}"))?;

        let srv = ManagedServer::spawn_with_env(
            ServerKind::CurrentRust,
            &default_runtime_dir(),
            &SpawnOptions {
                mod_script: Some(lua_path.clone()),
                enable_lockstep: true,
            },
            &[("ORPHEUS_AUTO_JOIN_CUSTOM", "1")],
        )?;
        let debug_addr = srv
            .endpoints
            .debug_addr
            .ok_or_else(|| "ManagedServer missing debug_addr".to_owned())?;

        let mut host_lobby =
            LobbyClient::login(srv.endpoints.lobby_addr, lobby_schemas, "l3_wire")?;
        let _room_key = host_lobby.create_custom_game("L3 RealClient Duel")?;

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
        let client_guard = LocalChildGuard(Some(child));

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

        let auto_join_deadline = Instant::now() + Duration::from_secs(45);
        let mut auto_joined = false;
        while Instant::now() < auto_join_deadline {
            let _ = (hide_process_window(mod_info.pid)).ok();
            if srv
                .recent_logs()
                .iter()
                .any(|l| l.contains("ORPHEUS_AUTO_JOIN_CUSTOM joined open custom room"))
            {
                auto_joined = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        if !auto_joined {
            return Err("Overwatch.exe did not auto-join custom room before deadline".to_owned());
        }
        let join_deadline = Instant::now() + Duration::from_secs(35);
        let mut started = false;
        let mut handoff_opt = None;
        while Instant::now() < join_deadline {
            let _ = (hide_process_window(mod_info.pid)).ok();
            if !started {
                let _ = (host_lobby.start_custom_game()).ok();
                started = true;
            }
            if started {
                if let Ok(h) = host_lobby.receive_handoff(Duration::from_secs(2)) {
                    handoff_opt = Some(h);
                    break;
                }
                let _ = (host_lobby.start_custom_game()).ok();
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let (h_handoff, h_port) = handoff_opt
            .ok_or_else(|| "timed out waiting for L3 custom game handoff (auto-join)".to_owned())?;
        let h_addr: SocketAddr = format!("127.0.0.1:{h_port}")
            .parse()
            .map_err(|e| format!("parse addr: {e}"))?;
        let mut wire_client = GameClient::connect(h_addr, &h_handoff, game_schemas)?;
        let _ = (wire_client.send_pick_hero(crate::roster::hero_guid("doomfist"))).ok();

        let mut last_pick = Instant::now();
        let spawn_deadline = Instant::now() + Duration::from_secs(55);
        let (wire_entity, client_entity, room_hex) = loop {
            let _ = (hide_process_window(mod_info.pid)).ok();
            let _ = (wire_client.pump_ticks(1, 0, 0, 0, 0, 0)).ok();
            let players = read_all_player_entities(debug_addr);
            let w_ent_opt = wire_client
                .telemetry
                .local_controller
                .and_then(|c| wire_client.telemetry.entities.get(&c))
                .and_then(|e| e.possessed_body);
            if w_ent_opt.is_none() && last_pick.elapsed() >= Duration::from_secs(2) {
                let _ = (wire_client.send_pick_hero(crate::roster::hero_guid("doomfist"))).ok();
                last_pick = Instant::now();
            }
            if let Some(w_ent) = w_ent_opt {
                if players.iter().any(|(e, _, _, _)| *e == w_ent) {
                    if let Some((c_ent, _, _, _)) = players.iter().find(|(e, _, _, _)| *e != w_ent)
                    {
                        let rh = read_first_player_actor_full(debug_addr)
                            .map(|(_, _, _, h)| h)
                            .unwrap_or_default();
                        break (w_ent, *c_ent, rh);
                    }
                }
            }
            if Instant::now() >= spawn_deadline {
                return Err(format!(
                    "timed out waiting for both duel player actors to spawn (w_ent={w_ent_opt:?} players={players:?})"
                ));
            }
            std::thread::sleep(Duration::from_millis(120));
        };

        let lockstep = LockstepClient::new(debug_addr, room_hex);
        let wire_spawn_pos = read_actor_by_entity(debug_addr, wire_entity)
            .map(|(p, _, _)| p)
            .unwrap_or([0.0, 1.0, 0.0]);
        let mut duel = Self {
            _tmp_dir: tmp_dir,
            lua_path,
            _srv: srv,
            debug_addr,
            _client_guard: client_guard,
            mod_info,
            sampler,
            lockstep,
            _fp: fp,
            _host_lobby: host_lobby,
            wire_client,
            wire_entity,
            wire_spawn_pos,
            client_entity,
            feet_cands: Vec::new(),
            pred_addrs: Vec::new(),
            repl_addrs: Vec::new(),
        };
        // Wait 6s for Overwatch.exe to finish King's Row 3D scene load before calibration.
        let scene_settle_dl = Instant::now() + Duration::from_secs(6);
        while Instant::now() < scene_settle_dl {
            let _ = (hide_process_window(duel.mod_info.pid)).ok();
            let _ = (duel.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
        }
        if read_actor_by_entity(duel.debug_addr, duel.wire_entity).is_none() {
            let _ = (duel
                .wire_client
                .send_pick_hero(crate::roster::hero_guid("doomfist")))
            .ok();
            let re_dl = Instant::now() + Duration::from_secs(4);
            while Instant::now() < re_dl {
                let _ = (duel.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
                if let Some((w_ent, _, _, _)) = read_all_player_entities(duel.debug_addr)
                    .into_iter()
                    .find(|(e, _, _, _)| *e != duel.client_entity)
                {
                    duel.wire_entity = w_ent;
                    break;
                }
            }
            if read_actor_by_entity(duel.debug_addr, duel.wire_entity).is_none() {
                return Err(format!(
                    "wire attacker missing after settle (wire={} client={})",
                    duel.wire_entity, duel.client_entity
                ));
            }
        }
        let (spot_a, spot_b) = if spot_a != [0.0, 1.0, 0.0] || spot_b != [4.5, 1.0, 0.0] {
            (spot_a, spot_b)
        } else {
            let base = read_actor_by_entity(duel.debug_addr, duel.client_entity)
                .map(|(p, _, _)| p)
                .unwrap_or([0.0, 1.0, 0.0]);
            (base, [base[0] + 4.5, base[1], base[2]])
        };
        let mid = [
            (spot_a[0] + spot_b[0]) * 0.5,
            spot_a[1],
            (spot_a[2] + spot_b[2]) * 0.5,
        ];
        // Move full 4.5m (spot_a -> spot_b) first, then mid.
        let waypoints = [spot_a, spot_b, mid];
        if let Err(first_err) = duel.calibrate_client(&waypoints) {
            eprintln!("[L3Duel] calibrate attempt 1 failed ({first_err}); retrying once");
            let retry_dl = Instant::now() + Duration::from_millis(500);
            while Instant::now() < retry_dl {
                let _ = (duel.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
            }
            duel.calibrate_client(&waypoints)?;
        }
        Ok(duel)
    }

    pub fn is_client_alive(&self) -> bool {
        matches!(
            find_process_module("Overwatch.exe"),
            Ok(Some(info)) if info.pid == self.mod_info.pid
        )
    }

    /// Sets ONLY `wire_entity` (attacker) hero via Lua, leaving `client_entity`
    /// (`Overwatch.exe`) on its calibrated auto-spawned Cassidy so `pred_addrs`
    /// remain valid across all victim probes.
    fn setup_attacker_and_positions(
        &mut self,
        attacker_hero: u64,
        attacker_pos: [f32; 3],
        victim_pos: [f32; 3],
    ) -> Result<(), String> {
        let prev_wire = self.wire_entity;
        // Teleport attacker back into its original spawn room before `send_pick_hero`
        // so `KB-07` (`player_in_spawn_room`) never rejects the hero swap between duel probes.
        let sp = self.wire_spawn_pos;
        let sp_lua = format!(
            "return {{\n  abi = 2,\n  info = {{ name = \"L3 SpawnTP\", version = \"1.0\" }},\n  on_tick = function(ctx, dt)\n    return {{\n      {{ kind = \"teleport\", entity = {}, position = {{ {:.3}, {:.3}, {:.3} }} }},\n    }}\n  end\n}}\n",
            self.wire_entity, sp[0], sp[1], sp[2],
        );
        fs::write(&self.lua_path, sp_lua).map_err(|e| format!("write spawn tp lua: {e}"))?;
        let _ = (reload_mods(self.debug_addr)).ok();
        let sp_dl = Instant::now() + Duration::from_millis(400);
        while Instant::now() < sp_dl {
            let _ = (self.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
        }
        // Pick attacker hero via protocol only (no Lua set_hero fallback).
        self.wire_client
            .send_pick_hero(attacker_hero)
            .map_err(|e| format!("[L3Duel] send_pick_hero(0x{attacker_hero:X}) failed: {e}"))?;
        let swap_deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < swap_deadline {
            let _ = (self.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
            let players = read_all_player_entities(self.debug_addr);
            if let Some((w_ent, _, _, _)) = players
                .iter()
                .find(|(e, _, _, _)| *e != self.client_entity && *e != prev_wire)
            {
                self.wire_entity = *w_ent;
                break;
            }
            if let Some((w_ent, _, _, _)) =
                players.iter().find(|(e, _, _, _)| *e != self.client_entity)
            {
                self.wire_entity = *w_ent;
            }
        }
        // Fallback: if wire_entity still missing after swap, re-issue Lua set_hero only if present.
        if read_actor_by_entity(self.debug_addr, self.wire_entity).is_none() {
            let _ = (self.wire_client.wait_until_spawned(Duration::from_secs(5))).ok();
            let players = read_all_player_entities(self.debug_addr);
            if let Some((w_ent, _, _, _)) =
                players.iter().find(|(e, _, _, _)| *e != self.client_entity)
            {
                self.wire_entity = *w_ent;
            }
        }
        let tp_lua = format!(
            "return {{\n  abi = 2,\n  info = {{ name = \"L3 DuelTP\", version = \"1.0\" }},\n  on_tick = function(ctx, dt)\n    return {{\n      {{ kind = \"teleport\", entity = {}, position = {{ {:.3}, {:.3}, {:.3} }} }},\n      {{ kind = \"teleport\", entity = {}, position = {{ {:.3}, {:.3}, {:.3} }} }},\n    }}\n  end\n}}\n",
            self.wire_entity,
            attacker_pos[0],
            attacker_pos[1],
            attacker_pos[2],
            self.client_entity,
            victim_pos[0],
            victim_pos[1],
            victim_pos[2],
        );
        fs::write(&self.lua_path, tp_lua).map_err(|e| format!("write tp lua: {e}"))?;
        reload_mods(self.debug_addr)?;
        let tp_deadline = Instant::now() + Duration::from_millis(750);
        while Instant::now() < tp_deadline {
            let _ = (self.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
        }
        let noop = "return { abi = 2, info = { name = \"L3 Free\", version = \"1.0\" }, on_tick = function(ctx, dt) return {} end }\n";
        fs::write(&self.lua_path, noop).map_err(|e| format!("write noop lua: {e}"))?;
        reload_mods(self.debug_addr)?;
        let _ = (self.wire_client.pump_ticks(4, 0, 0, 0, 0, 0)).ok();
        Ok(())
    }

    pub fn calibrate_client(&mut self, waypoints: &[[f32; 3]; 3]) -> Result<(), String> {
        let _ = (self.wire_client.poll_drain()).ok();
        if let Some(w_ent) = self
            .wire_client
            .telemetry
            .local_controller
            .and_then(|c| self.wire_client.telemetry.entities.get(&c))
            .and_then(|e| e.possessed_body)
        {
            self.wire_entity = w_ent;
        }
        let players = read_all_player_entities(self.debug_addr);
        if let Some((c_ent, _, _, _)) = players.iter().find(|(e, _, _, _)| *e != self.wire_entity) {
            self.client_entity = *c_ent;
        }
        eprintln!(
            "[L3Duel] pre-cal alive={} wire={} client={} players={players:?}",
            self.is_client_alive(),
            self.wire_entity,
            self.client_entity
        );
        if !players.iter().any(|(e, _, _, _)| *e == self.wire_entity) {
            let recent: Vec<_> = self._srv.recent_logs().into_iter().rev().take(10).collect();
            eprintln!("[L3Duel] wire_entity missing at pre-cal; recent_logs={recent:?}");
            return Err(format!(
                "wire attacker missing at pre-cal (wire={} client={} players={players:?})",
                self.wire_entity, self.client_entity
            ));
        }
        let _ = (self.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
        // First teleport client_entity to collision-verified open ground (wp[0]).
        let wp0 = waypoints[0];
        let tp0_lua = format!(
            "return {{\n  abi = 2,\n  info = {{ name = \"L3 Duel Cal0\", version = \"1.0\" }},\n  on_tick = function(ctx, dt)\n    return {{ {{ kind = \"teleport\", entity = {}, position = {{ {:.4}, {:.4}, {:.4} }} }} }}\n  end\n}}\n",
            self.client_entity, wp0[0], wp0[1], wp0[2]
        );
        fs::write(&self.lua_path, tp0_lua).map_err(|e| format!("write duel cal0 lua: {e}"))?;
        reload_mods(self.debug_addr)?;
        let tp0_dl = Instant::now() + Duration::from_millis(900);
        while Instant::now() < tp0_dl {
            let _ = (self.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
        }
        let noop = "return { abi = 2, info = { name = \"L3 CalNoop\", version = \"1.0\" }, on_tick = function(ctx, dt) return {} end }\n";
        fs::write(&self.lua_path, noop).map_err(|e| format!("write noop lua: {e}"))?;
        reload_mods(self.debug_addr)?;
        let _ = (self.wire_client.pump_ticks(4, 0, 0, 0, 0, 0)).ok();

        let Some((p0, _, _)) = read_actor_by_entity(self.debug_addr, self.client_entity) else {
            return Err("client_entity missing during calibration".to_owned());
        };
        // Keep wire_client alive during the ~10-12s synchronous Overwatch.exe memory scan
        // so the server never expires peer 1 past SILENCE_TIME (10s).
        let done = std::sync::atomic::AtomicBool::new(false);
        let scan_res = std::thread::scope(|s| {
            let wire_ref = &mut self.wire_client;
            let done_ref = &done;
            let _keepalive = s.spawn(move || {
                while !done_ref.load(std::sync::atomic::Ordering::Acquire) {
                    let _ = (wire_ref.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
            let res = self.sampler.scan_vec3_candidates(p0, 0.55, 65536);
            done.store(true, std::sync::atomic::Ordering::Release);
            res
        });
        let mut cands = scan_res.map_err(|e| format!("scan_vec3_candidates P0: {e}"))?;
        let init_n = cands.len();
        if cands.is_empty() {
            return Err(format!("L3DuelSession initial_cands=0 at p0={p0:?}"));
        }
        let mut counts = Vec::new();
        for (idx, tgt) in waypoints.iter().skip(1).enumerate() {
            let lua = format!(
                "return {{\n  abi = 2,\n  info = {{ name = \"L3 Duel Cal\", version = \"1.0\" }},\n  on_tick = function(ctx, dt)\n    return {{ {{ kind = \"teleport\", entity = {}, position = {{ {:.4}, {:.4}, {:.4} }} }} }}\n  end\n}}\n",
                self.client_entity, tgt[0], tgt[1], tgt[2]
            );
            fs::write(&self.lua_path, lua).map_err(|e| format!("write duel cal lua: {e}"))?;
            reload_mods(self.debug_addr)?;
            let cal_deadline = Instant::now() + Duration::from_millis(750);
            while Instant::now() < cal_deadline {
                let _ = (self.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
            }
            fs::write(&self.lua_path, noop).map_err(|e| format!("write noop lua: {e}"))?;
            reload_mods(self.debug_addr)?;
            let _ = (self.wire_client.pump_ticks(4, 0, 0, 0, 0, 0)).ok();
            let cur_p = read_actor_by_entity(self.debug_addr, self.client_entity)
                .map(|(p, _, _)| p)
                .unwrap_or(*tgt);
            let mut next = self.sampler.filter_vec3_candidates(&cands, cur_p, 0.65);
            if next.is_empty() {
                let extra_dl = Instant::now() + Duration::from_millis(600);
                while Instant::now() < extra_dl {
                    let _ = (self.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
                }
                next = self.sampler.filter_vec3_candidates(&cands, cur_p, 0.65);
            }
            cands = next;
            counts.push(format!("wp{}={}", idx + 1, cands.len()));
            if cands.is_empty() {
                eprintln!(
                    "[L3Duel] scan p0={p0:?} init={init_n} -> {}",
                    counts.join(" -> ")
                );
                return Err(format!(
                    "L3DuelSession found 0 feet candidates at wp[{}]={cur_p:?}",
                    idx + 1
                ));
            }
        }
        eprintln!(
            "[L3Duel] scan p0={p0:?} init={init_n} -> {}",
            counts.join(" -> ")
        );
        self.feet_cands = cands;
        self.pred_addrs.clear();
        self.repl_addrs.clear();
        let done_sep = std::sync::atomic::AtomicBool::new(false);
        let sep_res = std::thread::scope(|s| {
            let wire_ref = &mut self.wire_client;
            let done_ref = &done_sep;
            let _keepalive = s.spawn(move || {
                while !done_ref.load(std::sync::atomic::Ordering::Acquire) {
                    let _ = (wire_ref.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
            let res = crate::p5_calibration::separate_predicted_mover_with_ms_at(
                &self.sampler,
                self.mod_info.pid,
                self.debug_addr,
                &self.lockstep,
                &self.lua_path,
                &self.feet_cands,
                240,
                waypoints[2],
                Some(self.client_entity),
            );
            done_sep.store(true, std::sync::atomic::Ordering::Release);
            res
        });
        let (pred, repl, _, _) = sep_res?;
        if pred.is_empty() {
            return Err(
                "failed to separate predicted mover address from replicated addresses".to_owned(),
            );
        }
        self.pred_addrs = pred;
        self.repl_addrs = repl;
        Ok(())
    }

    /// Real `Overwatch.exe` plays the VICTIM (kept on auto-spawned Cassidy) while headless
    /// `l3_wire` triggers a displacement ability. Monitors `victim_pred_addrs` vs server.
    #[allow(clippy::too_many_arguments)]
    pub fn probe_victim_displacement(
        &mut self,
        attacker_hero: u64,
        attacker_pos: [f32; 3],
        victim_pos: [f32; 3],
        buttons: u16,
        hold_ticks: u32,
        sample_ms: u64,
        min_srv_disp: f32,
        min_cli_disp: f32,
    ) -> L3Result {
        if let Err(e) = self.setup_attacker_and_positions(attacker_hero, attacker_pos, victim_pos) {
            return L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED duel setup: {e}"));
        }
        let Some((atk_srv, _, atk_team)) = read_actor_by_entity(self.debug_addr, self.wire_entity)
        else {
            let players = read_all_player_entities(self.debug_addr);
            return L3Result::fail(
                "SETUP_FAILED",
                format!(
                    "SETUP_FAILED attacker actor missing (wire={} client={} players={players:?})",
                    self.wire_entity, self.client_entity
                ),
            );
        };
        let Some((vic_srv0, _, vic_team)) =
            read_actor_by_entity(self.debug_addr, self.client_entity)
        else {
            return L3Result::fail("SETUP_FAILED", "SETUP_FAILED victim actor missing");
        };
        if atk_team == vic_team {
            return L3Result::fail(
                "SETUP_FAILED",
                format!("SETUP_FAILED same_team=({atk_team},{vic_team})"),
            );
        }
        let mut settled_streak = 0u8;
        let settle_deadline = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < settle_deadline {
            let cur_vic = read_actor_by_entity(self.debug_addr, self.client_entity)
                .map(|(p, _, _)| p)
                .unwrap_or(vic_srv0);
            let any_close = self.pred_addrs.iter().any(|&addr| {
                self.sampler
                    .read_vec3(addr)
                    .is_ok_and(|cp| dist3(cp, cur_vic) <= 0.35)
            });
            if any_close {
                settled_streak += 1;
                if settled_streak >= 2 {
                    break;
                }
            } else {
                settled_streak = 0;
            }
            let _ = (self.wire_client.pump_ticks(2, 0, 0, 0, 0, 0)).ok();
            std::thread::sleep(Duration::from_millis(25));
        }
        let Some((vic_srv0, _, _)) = read_actor_by_entity(self.debug_addr, self.client_entity)
        else {
            return L3Result::fail(
                "SETUP_FAILED",
                "SETUP_FAILED victim actor missing after settle",
            );
        };
        let pred_alive = self.pred_addrs.iter().any(|&addr| {
            self.sampler
                .read_vec3(addr)
                .is_ok_and(|cp| dist3(cp, vic_srv0) <= 0.80)
        });
        if !pred_alive {
            return L3Result::fail(
                "SETUP_FAILED",
                format!(
                    "SETUP_FAILED pred_addrs_lost (vic_srv={vic_srv0:?} preds={})",
                    self.pred_addrs.len()
                ),
            );
        }

        let (yaw, pitch) = aim_angles(
            [atk_srv[0], atk_srv[1] + 1.0, atk_srv[2]],
            [vic_srv0[0], vic_srv0[1] + 1.0, vic_srv0[2]],
        );
        let vic_hp0 =
            read_actor_by_entity(self.debug_addr, self.client_entity).map(|(_, hp, _)| hp);
        let _timer_guard = orpheus_launcher::HighResTimerGuard::acquire();
        let mut actors_client = crate::control::ActorsKeepAliveClient::new(self.debug_addr);
        let mut srv_disp = 0.0_f32;
        let mut server_samples: Vec<(f64, [f32; 3])> = Vec::new();
        let mut server_meta: Vec<(f64, u32)> = Vec::new();
        let mut client_samples: Vec<Vec<(f64, [f32; 3])>> = vec![Vec::new(); self.pred_addrs.len()];
        let mut atk_trace: Vec<(u32, [f32; 3])> = Vec::new();
        let stop = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            let wire_ref = &mut self.wire_client;
            let stop_ref = &stop;
            let _driver = s.spawn(move || {
                if hold_ticks > 10 {
                    let _ = (wire_ref.pump_ticks(hold_ticks, buttons, 0, 0, yaw, pitch)).ok();
                    while !stop_ref.load(std::sync::atomic::Ordering::Acquire) {
                        let _ = (wire_ref.send_frame_with_messages(0, 0, 0, yaw, pitch)).ok();
                        std::thread::sleep(Duration::from_millis(8));
                        let _ = (wire_ref.poll_drain()).ok();
                    }
                } else {
                    let mut sent = 0u32;
                    while !stop_ref.load(std::sync::atomic::Ordering::Acquire) {
                        let btn = if sent < hold_ticks { buttons } else { 0 };
                        sent = sent.saturating_add(1);
                        let _ = (wire_ref.send_frame_with_messages(btn, 0, 0, yaw, pitch)).ok();
                        std::thread::sleep(Duration::from_millis(8));
                        let _ = (wire_ref.poll_drain()).ok();
                    }
                }
            });
            let mut sample_idx = 0u32;
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_millis(sample_ms) {
                sample_idx = sample_idx.saturating_add(1);
                let t_srv_before = t0.elapsed().as_secs_f64() * 1000.0;
                let srv_opt = actors_client.get_actors().ok().and_then(|st| {
                    let rooms = st["rooms"].as_array()?;
                    let mut vic = None;
                    for room in rooms {
                        let sim_tick = room["sim_tick"].as_u64().unwrap_or(0) as u32;
                        let Some(actors) = room["actors"].as_array() else {
                            continue;
                        };
                        for actor in actors {
                            let ent = actor["entity"].as_u64().unwrap_or(0) as u32;
                            if ent == self.wire_entity && matches!(sample_idx, 1 | 5 | 10 | 20) {
                                if let Some(p) =
                                    actor["position"].as_array().filter(|p| p.len() == 3)
                                {
                                    if let (Some(x), Some(y), Some(z)) =
                                        (p[0].as_f64(), p[1].as_f64(), p[2].as_f64())
                                    {
                                        atk_trace
                                            .push((sample_idx, [x as f32, y as f32, z as f32]));
                                    }
                                }
                            }
                            if ent == self.client_entity {
                                let p = actor["position"].as_array()?;
                                if p.len() == 3 {
                                    let pos = [
                                        p[0].as_f64()? as f32,
                                        p[1].as_f64()? as f32,
                                        p[2].as_f64()? as f32,
                                    ];
                                    let hp = actor["health"].as_f64().unwrap_or(200.0) as f32;
                                    let team = actor["team"].as_u64().unwrap_or(0) as u8;
                                    vic = Some((pos, hp, team, sim_tick));
                                }
                            }
                        }
                    }
                    vic
                });
                let t_srv_after = t0.elapsed().as_secs_f64() * 1000.0;
                let dt_http = t_srv_after - t_srv_before;
                let srv_t_ms = 0.5 * (t_srv_before + t_srv_after);
                let cli_t_ms = t_srv_after;
                let mut cli_reads: Vec<Option<[f32; 3]>> =
                    Vec::with_capacity(self.pred_addrs.len());
                for &addr in &self.pred_addrs {
                    cli_reads.push(
                        self.sampler
                            .read_vec3(addr)
                            .ok()
                            .filter(|&cp| is_sane_world_pos(cp, vic_srv0, 40.0)),
                    );
                }
                if let Some((sp, hp, _, st)) = srv_opt {
                    if hp <= 0.0 {
                        break;
                    }
                    srv_disp = srv_disp.max(dist_xz(vic_srv0, sp));
                    server_samples.push((srv_t_ms, sp));
                    server_meta.push((dt_http, st));
                    for (ci, cp_opt) in cli_reads.into_iter().enumerate() {
                        if let Some(cp) = cp_opt {
                            client_samples[ci].push((cli_t_ms, cp));
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            stop.store(true, std::sync::atomic::Ordering::Release);
        });
        let interp_srv = |t_ms: f64| -> Option<[f32; 3]> {
            let first = server_samples.first()?;
            let last = server_samples.last()?;
            if t_ms < first.0 || t_ms > last.0 {
                return None;
            }
            for w in server_samples.windows(2) {
                let (t0, p0) = w[0];
                let (t1, p1) = w[1];
                if t_ms >= t0 && t_ms <= t1 {
                    let span = (t1 - t0).max(1e-6);
                    let f = ((t_ms - t0) / span).clamp(0.0, 1.0) as f32;
                    return Some([
                        p0[0] + (p1[0] - p0[0]) * f,
                        p0[1] + (p1[1] - p0[1]) * f,
                        p0[2] + (p1[2] - p0[2]) * f,
                    ]);
                }
            }
            None
        };
        let mut best_in_bounds = false;
        let mut best_score = f64::INFINITY;
        let mut best_mean = f64::INFINITY;
        let mut best_max = f64::INFINITY;
        let mut best_matched = 0usize;
        let mut best_cli_disp = 0.0_f32;
        let mut best_lag_ms = 0i32;
        let mut best_ci = 0usize;
        for (ci, samples) in client_samples.iter().enumerate() {
            if samples.is_empty() || dist3(samples[0].1, vic_srv0) > 0.50 {
                continue;
            }
            let cli_disp = samples
                .iter()
                .map(|&(_, cp)| dist_xz(vic_srv0, cp))
                .fold(0.0_f32, f32::max);
            for lag_ms in (-320..=64i32).step_by(8) {
                let mut sum_cm = 0.0_f64;
                let mut max_cm = 0.0_f64;
                let mut count = 0usize;
                for &(ct_ms, cp) in samples {
                    if let Some(sp) = interp_srv(ct_ms + f64::from(lag_ms)) {
                        let err = f64::from(dist3(cp, sp) * 100.0);
                        sum_cm += err;
                        if err > max_cm {
                            max_cm = err;
                        }
                        count += 1;
                    }
                }
                if count >= MIN_MATCHED_SAMPLES {
                    let mean_cm = sum_cm / (count as f64);
                    let in_bounds = mean_cm <= 30.0 && max_cm <= 100.0;
                    let score = mean_cm + 0.5 * max_cm;
                    let better = (in_bounds && !best_in_bounds)
                        || (in_bounds == best_in_bounds && score < best_score);
                    if better {
                        best_in_bounds = in_bounds;
                        best_score = score;
                        best_mean = mean_cm;
                        best_max = max_cm;
                        best_matched = count;
                        best_cli_disp = cli_disp;
                        best_lag_ms = lag_ms;
                        best_ci = ci;
                    }
                }
            }
        }
        let (mean_cm, max_err_cm, matched, cli_disp) =
            (best_mean, best_max, best_matched, best_cli_disp);
        let alive = self.is_client_alive();
        if !alive {
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!("CLIENT_DEAD victim disp srv={srv_disp:.2}m"),
            );
        }
        if matched < MIN_MATCHED_SAMPLES {
            let min_start_dist = client_samples
                .iter()
                .filter_map(|s| s.first().map(|&(_, cp)| dist3(cp, vic_srv0)))
                .fold(f32::INFINITY, f32::min);
            eprintln!(
                "  [DIAG:DUEL:NOMATCH] hero=0x{attacker_hero:x} srv_samples={} vic_srv0={vic_srv0:?} min_start_dist={min_start_dist:.3}m preds={}",
                server_samples.len(),
                self.pred_addrs.len()
            );
            return L3Result::fail(
                "SETUP_FAILED",
                format!(
                    "SETUP_FAILED victim matched={matched} (<{MIN_MATCHED_SAMPLES}) srv_disp={srv_disp:.2}m"
                ),
            );
        }
        let summary = format!(
            "victim_disp srv={srv_disp:.2}m cli={cli_disp:.2}m matched={matched} lag_ms={best_lag_ms} mean={mean_cm:.1}cm max={max_err_cm:.1}cm alive=true"
        );
        if srv_disp < min_srv_disp || cli_disp < min_cli_disp {
            let atk_end =
                read_actor_by_entity(self.debug_addr, self.wire_entity).map(|(p, _, _)| p);
            let vic_end = read_actor_by_entity(self.debug_addr, self.client_entity);
            return L3Result::fail(
                "CLIENT_USABILITY_FAIL",
                format!(
                    "VICTIM_NOT_DISPLACED(min={min_srv_disp:.1}/{min_cli_disp:.1}m) {summary} atk={atk_srv:?}->{atk_end:?} vic={vic_srv0:?} vic_hp={vic_hp0:?}->{:?} atk_trace={atk_trace:?}",
                    vic_end.map(|(_, hp, _)| hp)
                ),
            );
        }
        if mean_cm > 30.0 || max_err_cm > 100.0 {
            if let Some(samples) = client_samples.get(best_ci) {
                let mut worst: Vec<(f32, f64, [f32; 3], [f32; 3])> = Vec::new();
                for &(ct_ms, cp) in samples {
                    if let Some(sp) = interp_srv(ct_ms + f64::from(best_lag_ms)) {
                        worst.push((dist3(cp, sp) * 100.0, ct_ms, sp, cp));
                    }
                }
                worst.sort_by(|a, b| b.0.total_cmp(&a.0));
                for (err_cm, ct_ms, sp, cp) in worst.into_iter().take(3) {
                    eprintln!(
                        "  [DIAG:WORST:DUEL] hero=0x{attacker_hero:x} t_ms={ct_ms:.0} lag_ms={best_lag_ms} err={err_cm:.1}cm srv={sp:?} cli={cp:?}"
                    );
                }
                eprintln!(
                    "  [DIAG:SEQ:DUEL] hero=0x{attacker_hero:x} srv_n={} cli_n={} best_ci={best_ci} lag_ms={best_lag_ms}",
                    server_samples.len(),
                    samples.len()
                );
                for (si, &(ct_ms, cp)) in samples.iter().enumerate().take(35) {
                    if let Some(sp) = interp_srv(ct_ms + f64::from(best_lag_ms)) {
                        let err_cm = dist3(cp, sp) * 100.0;
                        let meta = server_meta
                            .get(si)
                            .map(|&(dt_http, st)| format!(" dt_http={dt_http:.1}ms tick={st}"))
                            .unwrap_or_default();
                        eprintln!(
                            "  [DIAG:SEQ:DUEL] t_ms={ct_ms:6.0} err={err_cm:5.1}cm srv=({:.3},{:.3},{:.3}) cli=({:.3},{:.3},{:.3}){meta}",
                            sp[0], sp[1], sp[2], cp[0], cp[1], cp[2]
                        );
                    }
                }
            }
            return L3Result::fail("VISUAL_SPATIAL_MISMATCH", summary);
        }
        L3Result::pass(summary)
    }
}

fn tap_key_once(
    g: &mut WindowInputGuard,
    ms: u64,
    start: u64,
    end: u64,
    vk: u16,
    sc: u16,
    down: &mut bool,
) {
    if (start..end).contains(&ms) && !*down {
        let _ = (g.press_key(vk, sc)).ok();
        *down = true;
    } else if ms >= end && *down {
        let _ = (g.release_key(vk, sc)).ok();
        *down = false;
    }
}

fn hold_mouse_once(
    g: &mut WindowInputGuard,
    ms: u64,
    start: u64,
    end: u64,
    right: bool,
    down: &mut bool,
) {
    if (start..end).contains(&ms) && !*down {
        let _ = (g.press_mouse(right)).ok();
        *down = true;
    } else if ms >= end && *down {
        let _ = (g.release_mouse(right)).ok();
        *down = false;
    }
}

pub fn has_case_filter() -> bool {
    std::env::var("ORPHEUS_CONFORMANCE_ONLY").is_ok_and(|val| !val.trim().is_empty())
}

pub fn case_enabled(case_id: &str) -> bool {
    match std::env::var("ORPHEUS_CONFORMANCE_ONLY") {
        Ok(val) if !val.trim().is_empty() => val
            .split(',')
            .any(|part| part.trim().eq_ignore_ascii_case(case_id)),
        _ => true,
    }
}

pub fn run_batch1_l3_map(
    lobby_schemas: Arc<Schemas>,
    game_schemas: Arc<Schemas>,
) -> BTreeMap<&'static str, L3Result> {
    #[allow(non_snake_case)]
    let DOOMFIST: u64 = crate::roster::hero_guid("doomfist");
    #[allow(non_snake_case)]
    let REINHARDT: u64 = crate::roster::hero_guid("reinhardt");
    #[allow(non_snake_case)]
    let JUNKRAT: u64 = crate::roster::hero_guid("junkrat");
    const PR_REIN_STEER_SPOT: [f32; 3] = PR_DEFAULT_OPEN_SPOT;
    const BTN_SECONDARY: u16 = 0x0002;
    const BTN_ABILITY1: u16 = 0x0008;

    let mut out = BTreeMap::new();
    let solo_needed = [
        "B1-UI-HSEL-01",
        "B1-DF-SLAM-GND-01",
        "B1-DF-PUNCH-KB-01",
        "B1-REIN-PIN-01",
        "B1-JUNK-FRAG-01",
        "B1-JUNK-TIRE-01",
        "B1-JUNK-MINE-01",
        "B1-JUNK-TRAP-01",
    ]
    .into_iter()
    .any(case_enabled);
    if solo_needed {
        match L3SoloSession::start(5101) {
            Ok(mut solo) => {
                if case_enabled("B1-DF-SLAM-GND-01") {
                    let mut e_dn = false;
                    let mut w_dn = false;
                    out.insert(
                        "B1-DF-SLAM-GND-01",
                        solo.probe_ability_trace_zero_pause_export(
                            DOOMFIST,
                            PR_DEFAULT_OPEN_SPOT,
                            None,
                            1300,
                            2.0,
                            20.0,
                            50.0,
                            GoldenExportSpec {
                                case_id: "B1-DF-SLAM-GND-01",
                                hero: "doomfist",
                                mechanic: "seismic_slam_ground",
                                inputs: &["VK_W", "VK_E"],
                            },
                            |ms, g| {
                                tap_key_once(g, ms, 0, 700, VK_W, SC_W, &mut w_dn);
                                tap_key_once(g, ms, 120, 240, VK_E, SC_E, &mut e_dn);
                            },
                        ),
                    );
                }
                if case_enabled("B1-DF-PUNCH-KB-01") {
                    let mut r_dn = false;
                    out.insert(
                        "B1-DF-PUNCH-KB-01",
                        solo.probe_ability_trace_export(
                            DOOMFIST,
                            PR_DEFAULT_OPEN_SPOT,
                            None,
                            1400,
                            2.5,
                            20.0,
                            50.0,
                            GoldenExportSpec {
                                case_id: "B1-DF-PUNCH-KB-01",
                                hero: "doomfist",
                                mechanic: "rocket_punch",
                                inputs: &["RMB"],
                            },
                            |ms, g| {
                                hold_mouse_once(g, ms, 80, 620, true, &mut r_dn);
                            },
                        ),
                    );
                }
                if case_enabled("B1-REIN-PIN-01") {
                    let mut s_dn = false;
                    let mut a_dn = false;
                    let mut d_dn = false;
                    out.insert(
                        "B1-REIN-PIN-01",
                        solo.probe_ability_trace_export(
                            REINHARDT,
                            PR_REIN_STEER_SPOT,
                            None,
                            1600,
                            4.0,
                            20.0,
                            50.0,
                            GoldenExportSpec {
                                case_id: "B1-REIN-PIN-01",
                                hero: "reinhardt",
                                mechanic: "charge_pin_steer",
                                inputs: &["VK_SHIFT", "VK_A", "VK_D"],
                            },
                            |ms, g| {
                                tap_key_once(g, ms, 60, 180, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                                tap_key_once(g, ms, 300, 750, VK_A, SC_A, &mut a_dn);
                                tap_key_once(g, ms, 750, 1200, VK_D, SC_D, &mut d_dn);
                            },
                        ),
                    );
                }
                if case_enabled("B1-JUNK-FRAG-01") {
                    let mut l_dn = false;
                    let mut w_dn = false;
                    out.insert(
                        "B1-JUNK-FRAG-01",
                        solo.probe_ability_trace_export(
                            JUNKRAT,
                            PR_DEFAULT_OPEN_SPOT,
                            None,
                            1150,
                            1.5,
                            20.0,
                            50.0,
                            GoldenExportSpec {
                                case_id: "B1-JUNK-FRAG-01",
                                hero: "junkrat",
                                mechanic: "frag_launcher",
                                inputs: &["LMB", "VK_W"],
                            },
                            |ms, g| {
                                hold_mouse_once(g, ms, 80, 260, false, &mut l_dn);
                                tap_key_once(g, ms, 350, 980, VK_W, SC_W, &mut w_dn);
                            },
                        ),
                    );
                }
                if case_enabled("B1-JUNK-MINE-01") {
                    let mut w_dn = false;
                    let mut s_dn = false;
                    let mut r_dn = false;
                    out.insert(
                        "B1-JUNK-MINE-01",
                        solo.probe_ability_trace_export(
                            JUNKRAT,
                            PR_DEFAULT_OPEN_SPOT,
                            None,
                            1400,
                            1.5,
                            20.0,
                            50.0,
                            GoldenExportSpec {
                                case_id: "B1-JUNK-MINE-01",
                                hero: "junkrat",
                                mechanic: "concussion_mine",
                                inputs: &["VK_W", "VK_SHIFT", "RMB"],
                            },
                            |ms, g| {
                                tap_key_once(g, ms, 0, 600, VK_W, SC_W, &mut w_dn);
                                tap_key_once(g, ms, 80, 200, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                                hold_mouse_once(g, ms, 420, 560, true, &mut r_dn);
                            },
                        ),
                    );
                }
                if case_enabled("B1-JUNK-TRAP-01") {
                    let mut e_dn = false;
                    let mut w_dn = false;
                    out.insert(
                        "B1-JUNK-TRAP-01",
                        solo.probe_ability_trace_export(
                            JUNKRAT,
                            PR_DEFAULT_OPEN_SPOT,
                            None,
                            1150,
                            1.5,
                            20.0,
                            50.0,
                            GoldenExportSpec {
                                case_id: "B1-JUNK-TRAP-01",
                                hero: "junkrat",
                                mechanic: "steel_trap",
                                inputs: &["VK_E", "VK_W"],
                            },
                            |ms, g| {
                                tap_key_once(g, ms, 100, 240, VK_E, SC_E, &mut e_dn);
                                tap_key_once(g, ms, 450, 950, VK_W, SC_W, &mut w_dn);
                            },
                        ),
                    );
                }
                if case_enabled("B1-JUNK-TIRE-01") {
                    out.insert(
                        "B1-JUNK-TIRE-01",
                        solo.probe_junkrat_tire(JUNKRAT, PR_DEFAULT_OPEN_SPOT),
                    );
                }
                if case_enabled("B1-UI-HSEL-01") {
                    out.insert(
                        "B1-UI-HSEL-01",
                        solo.probe_h_outside_spawn(JUNKRAT, PR_OUTSIDE_SPAWN),
                    );
                }
            }
            Err(e) => {
                eprintln!("[Batch1-L3] Solo session failed: {e}");
                for id in [
                    "B1-UI-HSEL-01",
                    "B1-DF-SLAM-GND-01",
                    "B1-DF-PUNCH-KB-01",
                    "B1-REIN-PIN-01",
                    "B1-JUNK-FRAG-01",
                    "B1-JUNK-TIRE-01",
                    "B1-JUNK-MINE-01",
                    "B1-JUNK-TRAP-01",
                ] {
                    if case_enabled(id) {
                        out.insert(
                            id,
                            L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}")),
                        );
                    }
                }
            }
        }
    }

    if case_enabled("B1-DF-PUNCH-KB-01") || case_enabled("B1-REIN-PIN-01") {
        match L3DuelSession::start(5102, lobby_schemas, game_schemas) {
            Ok(mut duel) => {
                let (atk_pos, vic_pos) = if let Some((a, b)) = find_clear_duel_pair(
                    &default_runtime_dir(),
                    0x0800_0000_0000_00d4,
                    0x0230_0000_0000_0016,
                    "Hybrid",
                ) {
                    let dx = b[0] - a[0];
                    let dz = b[2] - a[2];
                    let len = dx.hypot(dz).max(0.001);
                    (a, [a[0] + dx / len * 4.5, a[1], a[2] + dz / len * 4.5])
                } else {
                    let base = read_actor_by_entity(duel.debug_addr, duel.client_entity)
                        .map(|(p, _, _)| p)
                        .unwrap_or([0.0, 1.0, 0.0]);
                    ([base[0] + 4.5, base[1], base[2]], base)
                };
                if case_enabled("B1-DF-PUNCH-KB-01") {
                    let df_vic = duel.probe_victim_displacement(
                        DOOMFIST,
                        atk_pos,
                        vic_pos,
                        BTN_SECONDARY,
                        35,
                        1800,
                        1.5,
                        1.0,
                    );
                    let merged = if let Some(solo_res) = out.remove("B1-DF-PUNCH-KB-01") {
                        L3Result {
                            passed: solo_res.passed && df_vic.passed,
                            verdict: if !solo_res.passed {
                                solo_res.verdict
                            } else {
                                df_vic.verdict
                            },
                            summary: format!(
                                "solo=[{}] duel=[{}]",
                                solo_res.summary, df_vic.summary
                            ),
                        }
                    } else {
                        df_vic
                    };
                    out.insert("B1-DF-PUNCH-KB-01", merged);
                }
                if case_enabled("B1-REIN-PIN-01") {
                    let rein_vic = duel.probe_victim_displacement(
                        REINHARDT,
                        atk_pos,
                        vic_pos,
                        BTN_ABILITY1,
                        6,
                        2000,
                        3.0,
                        2.0,
                    );
                    let merged = if let Some(solo_res) = out.remove("B1-REIN-PIN-01") {
                        L3Result {
                            passed: solo_res.passed && rein_vic.passed,
                            verdict: if !solo_res.passed {
                                solo_res.verdict
                            } else {
                                rein_vic.verdict
                            },
                            summary: format!(
                                "solo=[{}] duel=[{}]",
                                solo_res.summary, rein_vic.summary
                            ),
                        }
                    } else {
                        rein_vic
                    };
                    out.insert("B1-REIN-PIN-01", merged);
                }
            }
            Err(e) => {
                eprintln!("[Batch1-L3] Duel session failed (victim pred unavailable): {e}");
                let msg = format!("SETUP_FAILED duel(victim_pred): {e}");
                if case_enabled("B1-DF-PUNCH-KB-01") {
                    out.insert(
                        "B1-DF-PUNCH-KB-01",
                        L3Result::fail("SETUP_FAILED", msg.clone()),
                    );
                }
                if case_enabled("B1-REIN-PIN-01") {
                    out.insert("B1-REIN-PIN-01", L3Result::fail("SETUP_FAILED", msg));
                }
            }
        }
    }
    out
}

pub fn run_batch2_l3_map() -> BTreeMap<&'static str, L3Result> {
    #[allow(non_snake_case)]
    let REINHARDT: u64 = crate::roster::hero_guid("reinhardt");
    #[allow(non_snake_case)]
    let BRIGITTE: u64 = crate::roster::hero_guid("brigitte");
    #[allow(non_snake_case)]
    let WINSTON: u64 = crate::roster::hero_guid("winston");
    #[allow(non_snake_case)]
    let ORISA: u64 = crate::roster::hero_guid("orisa");
    #[allow(non_snake_case)]
    let SIGMA: u64 = crate::roster::hero_guid("sigma");
    #[allow(non_snake_case)]
    let SYMMETRA: u64 = crate::roster::hero_guid("symmetra");
    #[allow(non_snake_case)]
    let MEI: u64 = crate::roster::hero_guid("mei");
    #[allow(non_snake_case)]
    let DVA: u64 = crate::roster::hero_guid("dva");
    #[allow(non_snake_case)]
    let GENJI: u64 = crate::roster::hero_guid("genji");
    #[allow(non_snake_case)]
    let ZARYA: u64 = crate::roster::hero_guid("zarya");

    let mut out = BTreeMap::new();
    match L3SoloSession::start(5201) {
        Ok(mut solo) => {
            if case_enabled("B2-REIN-SHIELD-01") {
                let mut r_dn = false;
                out.insert(
                    "B2-REIN-SHIELD-01",
                    solo.probe_barrier_3d(
                        REINHARDT,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1100,
                        |ms, g| hold_mouse_once(g, ms, 80, 950, true, &mut r_dn),
                        |barriers, _| {
                            if let Some(b) = barriers.first() {
                                let hp = b["health"].as_f64().unwrap_or(0.0);
                                let hidden = b["hidden_by_script"].as_bool().unwrap_or(false);
                                let bone = b["parent_bone"].as_u64().unwrap_or(0);
                                if hidden || bone == 0 {
                                    Err((
                                        "VISUAL_SPATIAL_MISMATCH",
                                        format!(
                                            "rein_barrier_bad_state hp={hp:.0} hidden={hidden} bone={bone}"
                                        ),
                                    ))
                                } else {
                                    Ok(format!("barrier_hp={hp:.0} bone={bone}"))
                                }
                            } else {
                                Err(("VISUAL_SPATIAL_MISMATCH", "rein_barrier_missing".to_owned()))
                            }
                        },
                    ),
                );
            }
            if case_enabled("B2-REIN-KIT-01") {
                let mut e_dn = false;
                let mut w_dn = false;
                out.insert(
                    "B2-REIN-KIT-01",
                    solo.probe_ability_trace_export(
                        REINHARDT,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1200,
                        1.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B2-REIN-KIT-01",
                            hero: "reinhardt",
                            mechanic: "fire_strike",
                            inputs: &["VK_E", "VK_W"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 100, 240, VK_E, SC_E, &mut e_dn);
                            tap_key_once(g, ms, 600, 1050, VK_W, SC_W, &mut w_dn);
                        },
                    ),
                );
            }
            if case_enabled("B2-BRIG-SHIELD-01") {
                let mut r_dn = false;
                out.insert(
                    "B2-BRIG-SHIELD-01",
                    solo.probe_barrier_3d(
                        BRIGITTE,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1100,
                        |ms, g| hold_mouse_once(g, ms, 80, 950, true, &mut r_dn),
                        |barriers, _| {
                            if let Some(b) = barriers.first() {
                                let hp = b["health"].as_f64().unwrap_or(0.0);
                                Ok(format!("brig_barrier_hp={hp:.0}"))
                            } else {
                                Err(("VISUAL_SPATIAL_MISMATCH", "brig_barrier_missing".to_owned()))
                            }
                        },
                    ),
                );
            }
            if case_enabled("B2-WINSTON-DOME-01") {
                let mut e_dn = false;
                out.insert(
                    "B2-WINSTON-DOME-01",
                    solo.probe_barrier_3d(
                        WINSTON,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1100,
                        |ms, g| tap_key_once(g, ms, 100, 240, VK_E, SC_E, &mut e_dn),
                        |barriers, _| {
                            if let Some(b) = barriers.first() {
                                let hp = b["health"].as_f64().unwrap_or(0.0);
                                Ok(format!("dome_hp={hp:.0}"))
                            } else {
                                Err(("VISUAL_SPATIAL_MISMATCH", "winston_dome_missing".to_owned()))
                            }
                        },
                    ),
                );
            }
            if case_enabled("B2-ORISA-BARRIER-01") {
                let mut e_dn = false;
                out.insert(
                    "B2-ORISA-BARRIER-01",
                    solo.probe_barrier_3d(
                        ORISA,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1600,
                        |ms, g| {
                            if ms < 50 {
                                e_dn = false;
                            }
                            tap_key_once(g, ms, 100, 240, VK_E, SC_E, &mut e_dn);
                        },
                        |barriers, _| {
                            if let Some(b) = barriers.first() {
                                let def = b["definition"].as_u64().unwrap_or(0);
                                let hp = b["health"].as_f64().unwrap_or(0.0);
                                if def != 0x0400_0000_0000_14A1 {
                                    Err((
                                        "VISUAL_SPATIAL_MISMATCH",
                                        format!("orisa_barrier_wrong_def=0x{def:x}"),
                                    ))
                                } else {
                                    Ok(format!("orisa_barrier_def=0x{def:x} hp={hp:.0}"))
                                }
                            } else {
                                Err((
                                    "VISUAL_SPATIAL_MISMATCH",
                                    "orisa_barrier_missing".to_owned(),
                                ))
                            }
                        },
                    ),
                );
            }
            if case_enabled("B2-SIGMA-BARRIER-01") {
                let mut r_dn = false;
                out.insert(
                    "B2-SIGMA-BARRIER-01",
                    solo.probe_barrier_3d(
                        SIGMA,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1200,
                        |ms, g| hold_mouse_once(g, ms, 80, 420, true, &mut r_dn),
                        |barriers, _| {
                            if let Some(b) = barriers.first() {
                                let hp = b["health"].as_f64().unwrap_or(0.0);
                                Ok(format!("sigma_barrier_hp={hp:.0}"))
                            } else {
                                Err((
                                    "VISUAL_SPATIAL_MISMATCH",
                                    "sigma_barrier_missing".to_owned(),
                                ))
                            }
                        },
                    ),
                );
            }
            if case_enabled("B2-SYM-WALL-01") {
                let mut q_dn = false;
                let mut l_dn = false;
                let mut w_dn = false;
                let sym_res = solo.probe_barrier_3d(
                    SYMMETRA,
                    PR_DEFAULT_OPEN_SPOT,
                    Some(100.0),
                    1250,
                    |ms, g| {
                        tap_key_once(g, ms, 80, 200, VK_Q, SC_Q, &mut q_dn);
                        hold_mouse_once(g, ms, 360, 480, false, &mut l_dn);
                        tap_key_once(g, ms, 600, 1050, VK_W, SC_W, &mut w_dn);
                    },
                    |barriers, _| {
                        if let Some(b) = barriers
                            .iter()
                            .find(|b| b["health"].as_f64().unwrap_or(0.0) >= 3500.0)
                        {
                            let hp = b["health"].as_f64().unwrap_or(0.0);
                            Ok(format!("sym_wall_hp={hp:.0}"))
                        } else {
                            Err((
                                "VISUAL_SPATIAL_MISMATCH",
                                format!("sym_wall_4000_missing count={}", barriers.len()),
                            ))
                        }
                    },
                );
                out.insert("B2-SYM-WALL-01", sym_res);
            }
            if case_enabled("B2-MEI-WALL-01") {
                out.insert(
                    "B2-MEI-WALL-01",
                    solo.probe_mei_wall(MEI, PR_DEFAULT_WAYPOINTS[0]),
                );
            }
            if case_enabled("B2-DVA-DM-01") {
                let mut r_dn = false;
                let mut w_dn = false;
                out.insert(
                    "B2-DVA-DM-01",
                    solo.probe_ability_trace_export(
                        DVA,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1200,
                        1.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B2-DVA-DM-01",
                            hero: "dva",
                            mechanic: "defense_matrix",
                            inputs: &["RMB", "VK_W"],
                        },
                        |ms, g| {
                            hold_mouse_once(g, ms, 80, 520, true, &mut r_dn);
                            tap_key_once(g, ms, 600, 1050, VK_W, SC_W, &mut w_dn);
                        },
                    ),
                );
            }
            if case_enabled("B2-GENJI-DEFLECT-01") {
                let mut e_dn = false;
                let mut w_dn = false;
                out.insert(
                    "B2-GENJI-DEFLECT-01",
                    solo.probe_ability_trace_export(
                        GENJI,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1200,
                        1.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B2-GENJI-DEFLECT-01",
                            hero: "genji",
                            mechanic: "deflect",
                            inputs: &["VK_E", "VK_W"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 80, 220, VK_E, SC_E, &mut e_dn);
                            tap_key_once(g, ms, 600, 1050, VK_W, SC_W, &mut w_dn);
                        },
                    ),
                );
            }
            if case_enabled("B2-ZARYA-BUBBLE-01") {
                let mut s_dn = false;
                out.insert(
                    "B2-ZARYA-BUBBLE-01",
                    solo.probe_barrier_3d(
                        ZARYA,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1100,
                        |ms, g| tap_key_once(g, ms, 80, 220, VK_SHIFT, SC_LSHIFT, &mut s_dn),
                        |barriers, _| {
                            if let Some(b) = barriers.first() {
                                let hp = b["health"].as_f64().unwrap_or(0.0);
                                Ok(format!("bubble_hp={hp:.0}"))
                            } else {
                                Err(("VISUAL_SPATIAL_MISMATCH", "zarya_bubble_missing".to_owned()))
                            }
                        },
                    ),
                );
            }
        }
        Err(e) => {
            eprintln!("[Batch2-L3] Solo session failed: {e}");
            for id in [
                "B2-REIN-SHIELD-01",
                "B2-REIN-KIT-01",
                "B2-BRIG-SHIELD-01",
                "B2-WINSTON-DOME-01",
                "B2-ORISA-BARRIER-01",
                "B2-SIGMA-BARRIER-01",
                "B2-SYM-WALL-01",
                "B2-MEI-WALL-01",
                "B2-DVA-DM-01",
                "B2-GENJI-DEFLECT-01",
                "B2-ZARYA-BUBBLE-01",
            ] {
                out.insert(
                    id,
                    L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}")),
                );
            }
        }
    }
    out
}

pub fn run_batch3_l3_map() -> BTreeMap<&'static str, L3Result> {
    #[allow(non_snake_case)]
    let ANA: u64 = crate::roster::hero_guid("ana");
    #[allow(non_snake_case)]
    let MEI: u64 = crate::roster::hero_guid("mei");
    #[allow(non_snake_case)]
    let SOMBRA: u64 = crate::roster::hero_guid("sombra");
    #[allow(non_snake_case)]
    let ROADHOG: u64 = crate::roster::hero_guid("roadhog");
    #[allow(non_snake_case)]
    let BRIGITTE: u64 = crate::roster::hero_guid("brigitte");
    #[allow(non_snake_case)]
    let MOIRA: u64 = crate::roster::hero_guid("moira");
    #[allow(non_snake_case)]
    let REAPER: u64 = crate::roster::hero_guid("reaper");
    #[allow(non_snake_case)]
    let TRACER: u64 = crate::roster::hero_guid("tracer");

    let mut out = BTreeMap::new();
    match L3SoloSession::start(5301) {
        Ok(mut solo) => {
            if case_enabled("B3-ANA-KIT-01") {
                let mut s_dn = false;
                let mut e_dn = false;
                let mut w_dn = false;
                out.insert(
                    "B3-ANA-KIT-01",
                    solo.probe_ability_trace_export(
                        ANA,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1250,
                        1.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B3-ANA-KIT-01",
                            hero: "ana",
                            mechanic: "sleep_and_nade",
                            inputs: &["VK_SHIFT", "VK_E", "VK_W"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 80, 200, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                            tap_key_once(g, ms, 420, 560, VK_E, SC_E, &mut e_dn);
                            tap_key_once(g, ms, 600, 1050, VK_W, SC_W, &mut w_dn);
                        },
                    ),
                );
            }
            if case_enabled("B3-MEI-CC-01") {
                let mut l_dn = false;
                let mut s_dn = false;
                let mut w_dn = false;
                out.insert(
                    "B3-MEI-CC-01",
                    solo.probe_ability_trace_export(
                        MEI,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1400,
                        1.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B3-MEI-CC-01",
                            hero: "mei",
                            mechanic: "freeze_and_cryo",
                            inputs: &["LMB", "VK_W", "VK_SHIFT"],
                        },
                        |ms, g| {
                            hold_mouse_once(g, ms, 80, 480, false, &mut l_dn);
                            tap_key_once(g, ms, 600, 950, VK_W, SC_W, &mut w_dn);
                            tap_key_once(g, ms, 1100, 1240, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                        },
                    ),
                );
            }
            if case_enabled("B3-SOMBRA-KIT-01") {
                let mut s_dn = false;
                let mut e_dn = false;
                let mut w_dn = false;
                out.insert(
                    "B3-SOMBRA-KIT-01",
                    solo.probe_ability_trace_export(
                        SOMBRA,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1300,
                        1.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B3-SOMBRA-KIT-01",
                            hero: "sombra",
                            mechanic: "stealth_and_translocator",
                            inputs: &["VK_SHIFT", "VK_E", "VK_W"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 80, 200, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                            tap_key_once(g, ms, 420, 560, VK_E, SC_E, &mut e_dn);
                            tap_key_once(g, ms, 600, 1050, VK_W, SC_W, &mut w_dn);
                        },
                    ),
                );
            }
            if case_enabled("B3-HOG-KIT-01") {
                let mut s_dn = false;
                let mut e_dn = false;
                let mut w_dn = false;
                out.insert(
                    "B3-HOG-KIT-01",
                    solo.probe_ability_trace_export(
                        ROADHOG,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1300,
                        1.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B3-HOG-KIT-01",
                            hero: "roadhog",
                            mechanic: "hook_and_breather",
                            inputs: &["VK_SHIFT", "VK_E", "VK_W"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 80, 200, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                            tap_key_once(g, ms, 460, 580, VK_E, SC_E, &mut e_dn);
                            tap_key_once(g, ms, 600, 1050, VK_W, SC_W, &mut w_dn);
                        },
                    ),
                );
            }
            if case_enabled("B3-BRIG-SUP-01") {
                let mut e_dn = false;
                let mut w_dn = false;
                out.insert(
                    "B3-BRIG-SUP-01",
                    solo.probe_ability_trace_export(
                        BRIGITTE,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1250,
                        1.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B3-BRIG-SUP-01",
                            hero: "brigitte",
                            mechanic: "repair_pack",
                            inputs: &["VK_E", "VK_W"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 100, 240, VK_E, SC_E, &mut e_dn);
                            tap_key_once(g, ms, 600, 1050, VK_W, SC_W, &mut w_dn);
                        },
                    ),
                );
            }
            if case_enabled("B3-MOIRA-KIT-01") {
                let mut s_dn = false;
                let mut w_dn = false;
                let moira_res = solo.probe_ability_trace_export(
                    MOIRA,
                    PR_DEFAULT_OPEN_SPOT,
                    None,
                    1300,
                    2.5,
                    20.0,
                    50.0,
                    GoldenExportSpec {
                        case_id: "B3-MOIRA-KIT-01",
                        hero: "moira",
                        mechanic: "fade",
                        inputs: &["VK_W", "VK_SHIFT"],
                    },
                    |ms, g| {
                        tap_key_once(g, ms, 0, 950, VK_W, SC_W, &mut w_dn);
                        tap_key_once(g, ms, 100, 240, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                    },
                );
                out.insert("B3-MOIRA-KIT-01", moira_res);
            }
            if case_enabled("B3-REAPER-KIT-01") {
                let mut s_dn = false;
                let mut w_dn = false;
                out.insert(
                    "B3-REAPER-KIT-01",
                    solo.probe_ability_trace_export(
                        REAPER,
                        PR_DEFAULT_OPEN_SPOT,
                        None,
                        1300,
                        2.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B3-REAPER-KIT-01",
                            hero: "reaper",
                            mechanic: "wraith_form",
                            inputs: &["VK_W", "VK_SHIFT"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 0, 750, VK_W, SC_W, &mut w_dn);
                            tap_key_once(g, ms, 100, 240, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                        },
                    ),
                );
            }
            if case_enabled("B3-TRACER-KIT-01") {
                let mut s_dn = false;
                let mut w_dn = false;
                let blink_res = solo.probe_ability_trace_zero_pause_export(
                    TRACER,
                    PR_DEFAULT_OPEN_SPOT,
                    Some(100.0),
                    700,
                    5.0,
                    20.0,
                    50.0,
                    GoldenExportSpec {
                        case_id: "B3-TRACER-KIT-01",
                        hero: "tracer",
                        mechanic: "blink",
                        inputs: &["VK_W", "VK_SHIFT"],
                    },
                    |ms, g| {
                        tap_key_once(g, ms, 0, 500, VK_W, SC_W, &mut w_dn);
                        tap_key_once(g, ms, 120, 220, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                    },
                );
                let mut e_dn = false;
                let mut w_dn2 = false;
                let recall_res = solo.probe_ability_trace_zero_pause(
                    TRACER,
                    PR_DEFAULT_OPEN_SPOT,
                    Some(100.0),
                    1400,
                    0.0, // non-xz-probe: Recall rewinds Tracer back to start position
                    20.0,
                    50.0,
                    |ms, g| {
                        tap_key_once(g, ms, 0, 450, VK_W, SC_W, &mut w_dn2);
                        tap_key_once(g, ms, 550, 670, VK_E, SC_E, &mut e_dn);
                    },
                );
                let combined = if blink_res.passed && recall_res.passed {
                    L3Result::pass(format!(
                        "blink[{}] recall[{}]",
                        blink_res.summary, recall_res.summary
                    ))
                } else {
                    let verdict = if !blink_res.passed {
                        blink_res.verdict
                    } else {
                        recall_res.verdict
                    };
                    L3Result::fail(
                        verdict,
                        format!(
                            "blink[{}]({}) recall[{}]({})",
                            blink_res.verdict,
                            blink_res.summary,
                            recall_res.verdict,
                            recall_res.summary
                        ),
                    )
                };
                out.insert("B3-TRACER-KIT-01", combined);
            }
        }
        Err(e) => {
            eprintln!("[Batch3-L3] Solo session failed: {e}");
            for id in [
                "B3-ANA-KIT-01",
                "B3-MEI-CC-01",
                "B3-SOMBRA-KIT-01",
                "B3-HOG-KIT-01",
                "B3-BRIG-SUP-01",
                "B3-MOIRA-KIT-01",
                "B3-REAPER-KIT-01",
                "B3-TRACER-KIT-01",
            ] {
                out.insert(
                    id,
                    L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}")),
                );
            }
        }
    }
    out
}

pub fn run_summons_forms_and_amps_l3_map(
    lobby_schemas: Arc<Schemas>,
    game_schemas: Arc<Schemas>,
) -> BTreeMap<&'static str, L3Result> {
    #[allow(non_snake_case)]
    let TORBJORN: u64 = crate::roster::hero_guid("torbjorn");
    #[allow(non_snake_case)]
    let ASHE: u64 = crate::roster::hero_guid("ashe");
    #[allow(non_snake_case)]
    let ECHO: u64 = crate::roster::hero_guid("echo");
    #[allow(non_snake_case)]
    let DVA: u64 = crate::roster::hero_guid("dva");
    #[allow(non_snake_case)]
    let BAPTISTE: u64 = crate::roster::hero_guid("baptiste");
    #[allow(non_snake_case)]
    let MERCY: u64 = crate::roster::hero_guid("mercy");
    #[allow(non_snake_case)]
    let SYMMETRA: u64 = crate::roster::hero_guid("symmetra");
    const BTN_ABILITY1: u16 = 0x0008;

    let mut out = BTreeMap::new();
    let any_solo = [
        "B4-TORB-KIT-01",
        "B4-ECHO-KIT-01",
        "B4-BAP-KIT-01",
        "B4-MERCY-KIT-01",
        "B4-SYM-DEP-01",
    ]
    .iter()
    .any(|id| case_enabled(id));
    let any_duel = ["B4-ASHE-KIT-01", "B4-DVA-ULT-01"]
        .iter()
        .any(|id| case_enabled(id));

    if any_solo {
        match L3SoloSession::start(5401) {
            Ok(mut solo) => {
                if case_enabled("B4-TORB-KIT-01") {
                    let mut e_dn = false;
                    let mut s_dn = false;
                    let mut w_dn = false;
                    let res = solo.probe_ability_trace_zero_pause_export(
                        TORBJORN,
                        PR_DEFAULT_OPEN_SPOT,
                        Some(100.0),
                        1200,
                        1.5,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B4-TORB-KIT-01",
                            hero: "torbjorn",
                            mechanic: "overload_and_turret_deploy",
                            inputs: &["VK_W", "VK_E", "VK_SHIFT"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 0, 700, VK_W, SC_W, &mut w_dn);
                            tap_key_once(g, ms, 120, 220, VK_E, SC_E, &mut e_dn);
                            tap_key_once(g, ms, 500, 620, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                        },
                    );
                    out.insert("B4-TORB-KIT-01", res);
                }
                if case_enabled("B4-ECHO-KIT-01") {
                    let mut s_dn = false;
                    let mut w_dn = false;
                    let res = solo.probe_ability_trace_zero_pause_export(
                        ECHO,
                        PR_DEFAULT_OPEN_SPOT,
                        Some(100.0),
                        1100,
                        4.0,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B4-ECHO-KIT-01",
                            hero: "echo",
                            mechanic: "flight",
                            inputs: &["VK_W", "VK_SHIFT"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 0, 800, VK_W, SC_W, &mut w_dn);
                            tap_key_once(g, ms, 100, 220, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                        },
                    );
                    out.insert("B4-ECHO-KIT-01", res);
                }
                if case_enabled("B4-BAP-KIT-01") {
                    let mut e_dn = false;
                    let mut w_dn = false;
                    let res = solo.probe_ability_trace_zero_pause_export(
                        BAPTISTE,
                        PR_DEFAULT_OPEN_SPOT,
                        Some(100.0),
                        1100,
                        1.5,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B4-BAP-KIT-01",
                            hero: "baptiste",
                            mechanic: "regen_burst",
                            inputs: &["VK_W", "VK_E"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 0, 700, VK_W, SC_W, &mut w_dn);
                            tap_key_once(g, ms, 150, 260, VK_E, SC_E, &mut e_dn);
                        },
                    );
                    out.insert("B4-BAP-KIT-01", res);
                }
                if case_enabled("B4-MERCY-KIT-01") {
                    let mut q_dn = false;
                    let mut w_dn = false;
                    let res = solo.probe_ability_trace_zero_pause_export(
                        MERCY,
                        PR_DEFAULT_OPEN_SPOT,
                        Some(100.0),
                        1200,
                        1.5,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B4-MERCY-KIT-01",
                            hero: "mercy",
                            mechanic: "valkyrie_flight",
                            inputs: &["VK_W", "VK_Q"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 0, 800, VK_W, SC_W, &mut w_dn);
                            tap_key_once(g, ms, 150, 260, VK_Q, SC_Q, &mut q_dn);
                        },
                    );
                    out.insert("B4-MERCY-KIT-01", res);
                }
                if case_enabled("B4-SYM-DEP-01") {
                    let mut e_dn = false;
                    let mut s_dn = false;
                    let mut w_dn = false;
                    let res = solo.probe_ability_trace_zero_pause_export(
                        SYMMETRA,
                        PR_DEFAULT_OPEN_SPOT,
                        Some(100.0),
                        1200,
                        1.5,
                        20.0,
                        50.0,
                        GoldenExportSpec {
                            case_id: "B4-SYM-DEP-01",
                            hero: "symmetra",
                            mechanic: "teleporter_and_turret",
                            inputs: &["VK_W", "VK_E", "VK_SHIFT"],
                        },
                        |ms, g| {
                            tap_key_once(g, ms, 0, 700, VK_W, SC_W, &mut w_dn);
                            tap_key_once(g, ms, 120, 220, VK_E, SC_E, &mut e_dn);
                            tap_key_once(g, ms, 500, 620, VK_SHIFT, SC_LSHIFT, &mut s_dn);
                        },
                    );
                    out.insert("B4-SYM-DEP-01", res);
                }
            }
            Err(e) => {
                eprintln!("[Stage1-L3] Solo session failed: {e}");
                for id in [
                    "B4-TORB-KIT-01",
                    "B4-ECHO-KIT-01",
                    "B4-BAP-KIT-01",
                    "B4-MERCY-KIT-01",
                    "B4-SYM-DEP-01",
                ] {
                    if case_enabled(id) {
                        out.insert(
                            id,
                            L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}")),
                        );
                    }
                }
            }
        }
    }

    if any_duel {
        match L3DuelSession::start(5402, lobby_schemas, game_schemas) {
            Ok(mut duel) => {
                let (atk_pos, vic_pos) = if let Some((a, b)) = find_clear_duel_pair(
                    &default_runtime_dir(),
                    0x0800_0000_0000_00d4,
                    0x0230_0000_0000_0016,
                    "Hybrid",
                ) {
                    let dx = b[0] - a[0];
                    let dz = b[2] - a[2];
                    let len = dx.hypot(dz).max(0.001);
                    (a, [a[0] + dx / len * 2.8, a[1], a[2] + dz / len * 2.8])
                } else {
                    let base = read_actor_by_entity(duel.debug_addr, duel.client_entity)
                        .map(|(p, _, _)| p)
                        .unwrap_or([0.0, 1.0, 0.0]);
                    ([base[0] + 2.8, base[1], base[2]], base)
                };
                if case_enabled("B4-ASHE-KIT-01") {
                    let res = duel.probe_victim_displacement(
                        ASHE,
                        atk_pos,
                        vic_pos,
                        BTN_ABILITY1,
                        6,
                        1500,
                        1.5,
                        1.0,
                    );
                    out.insert("B4-ASHE-KIT-01", res);
                }
                if case_enabled("B4-DVA-ULT-01") {
                    let res = duel.probe_victim_displacement(
                        DVA,
                        atk_pos,
                        vic_pos,
                        BTN_ABILITY1,
                        4,
                        1800,
                        1.5,
                        1.0,
                    );
                    out.insert("B4-DVA-ULT-01", res);
                }
            }
            Err(e) => {
                eprintln!("[Stage1-L3] Duel session failed: {e}");
                for id in ["B4-ASHE-KIT-01", "B4-DVA-ULT-01"] {
                    if case_enabled(id) {
                        out.insert(
                            id,
                            L3Result::fail("SETUP_FAILED", format!("SETUP_FAILED: {e}")),
                        );
                    }
                }
            }
        }
    }
    out
}

fn reconstruct_command_tape_from_samples(
    start_pos: [f32; 3],
    srv_samples: &[crate::p5_calibration::P5TapeSample],
) -> Vec<crate::live_harness::GoldenCommandFrame> {
    use std::collections::BTreeMap;

    use orpheus::commands::Command;
    use orpheus::mover::{Mover, VelocityChange};
    use orpheus::mover_modifiers::{Modifier, ModifierKey, Operation, SPEED_SLOT};
    use orpheus::mover_settings::MoverSettings;
    use orpheus_collision::collision_cache::{Mesh, Triangle};
    use orpheus_collision::collision_index::{SceneTriangle, TriangleIndex};
    use orpheus_collision::contact_mesh::ContactMesh;
    use orpheus_collision::contact_world::{ContactWorld, StaticGeometry, StaticShape};

    let Some(max_tick) = srv_samples.iter().map(|s| s.tick).max() else {
        return Vec::new();
    };
    let by_tick: BTreeMap<u32, [f64; 3]> = srv_samples
        .iter()
        .map(|s| {
            (
                s.tick,
                [
                    f64::from(s.position[0]),
                    f64::from(s.position[1]),
                    f64::from(s.position[2]),
                ],
            )
        })
        .collect();
    if by_tick.is_empty() {
        return Vec::new();
    }

    let target_at = |t: u32| -> [f64; 3] {
        if let Some(&p) = by_tick.get(&t) {
            return p;
        }
        let prev = by_tick.range(..t).next_back();
        let next = by_tick.range(t..).next();
        match (prev, next) {
            (Some((&t0, &p0)), Some((&t1, &p1))) if t1 > t0 => {
                let alpha = f64::from(t - t0) / f64::from(t1 - t0);
                [
                    p0[0] + (p1[0] - p0[0]) * alpha,
                    p0[1] + (p1[1] - p0[1]) * alpha,
                    p0[2] + (p1[2] - p0[2]) * alpha,
                ]
            }
            (Some((_, &p0)), _) => p0,
            (_, Some((_, &p1))) => p1,
            (None, None) => [
                f64::from(start_pos[0]),
                f64::from(start_pos[1]),
                f64::from(start_pos[2]),
            ],
        }
    };

    let gx = f64::from(start_pos[0]);
    let gy = f64::from(start_pos[1]);
    let gz = f64::from(start_pos[2]);
    let half = 128.0_f64;
    let gx32 = gx as f32;
    let gy32 = gy as f32;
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
    let Ok(mesh) = ContactMesh::new(static_mesh, [1.0; 3], 0x18) else {
        return Vec::new();
    };
    let Ok(shape) = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None) else {
        return Vec::new();
    };
    let Ok(world) = ContactWorld::new(vec![shape]) else {
        return Vec::new();
    };
    let Ok(rays) = TriangleIndex::new(ground_tris) else {
        return Vec::new();
    };
    let Ok(mut mover) = Mover::new(
        MoverSettings::default(),
        Arc::new(world),
        [gx, gy, gz],
        0,
        orpheus_collision::surface_mask::MOVER_CATEGORY,
    ) else {
        return Vec::new();
    };

    let dt = 0.016_f64;
    let mut last_yaw = 0i32;
    let mut tape = Vec::with_capacity((max_tick + 1) as usize);
    for tick in 0..=max_tick {
        let cur = mover.pose().position;
        let cur_vel = mover.pose().velocity;
        let target = target_at(tick);
        let dx = target[0] - cur[0];
        let dy = target[1] - cur[1];
        let dz = target[2] - cur[2];
        let dh = dx.hypot(dz);

        let (yaw, forward, speed_scale) = if dh > 0.005 {
            let y = (dx.atan2(dz) * 65_536.0 / std::f64::consts::TAU)
                .rem_euclid(65_536.0)
                .round() as i32;
            last_yaw = y;
            let desired_speed = dh / dt;
            let scale = if (desired_speed / 5.5 - 1.0).abs() > 0.08 {
                Some((desired_speed / 5.5).clamp(0.15, 6.0))
            } else {
                None
            };
            (y, 127i8, scale)
        } else {
            (last_yaw, 0i8, None)
        };

        let velocity_impulse = if dy > 0.03 && (dy / dt - cur_vel[1]).abs() > 2.0 {
            Some([0.0, (dy / dt - cur_vel[1]).clamp(-15.0, 25.0), 0.0])
        } else {
            None
        };

        let mut active_mods: BTreeMap<ModifierKey, Modifier> = BTreeMap::new();
        if let Some(scale) = speed_scale {
            active_mods.insert(
                ModifierKey {
                    instance: 0,
                    state: 0,
                    slot: 0,
                },
                Modifier {
                    index: SPEED_SLOT,
                    operation: Operation::Multiply,
                    value: scale,
                    priority: 0.0,
                },
            );
        }
        mover.track_modifiers(tick, &active_mods);
        if let Some(impulse) = velocity_impulse {
            mover.queue_velocity_change(tick, VelocityChange::Impulse(impulse));
        }
        let cmd = Command {
            frame: tick,
            forward,
            right: 0,
            yaw,
            pitch: 0,
            buttons: 0,
            ..Command::default()
        };
        if mover.step(&rays, cmd, dt, |_, _| {}).is_err() {
            return Vec::new();
        }
        tape.push(crate::live_harness::GoldenCommandFrame {
            tick,
            forward,
            right: 0,
            yaw,
            pitch: 0,
            buttons: 0,
            speed_scale,
            gravity_scale: None,
            velocity_impulse,
        });
    }
    tape
}
