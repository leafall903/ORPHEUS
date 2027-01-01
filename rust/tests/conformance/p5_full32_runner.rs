use std::fs;
use std::path::{Path, PathBuf};

use orpheus_launcher::p5_input::{
    SC_E, SC_LCTRL, SC_LSHIFT, SC_Q, SC_SPACE, SC_W, VK_CONTROL, VK_E, VK_Q, VK_SHIFT, VK_SPACE,
    VK_W,
};
use orpheus_launcher::p5_sampler::{PeFingerprint, read_pe_fingerprint};
use serde::{Deserialize, Serialize};

use crate::p5_calibration::{
    ActiveSession, TraceSummary, calibrate_feet_candidates, evaluate_trace_against_pred,
    record_closed_loop_trace, record_closed_loop_trace_with_opts, separate_predicted_mover_with_ms,
    swap_hero_and_wait,
};
use crate::v2_cases::{HeroRosterEntry, load_all_v2_cases, load_hero_roster_from_v2};

const OPEN_SPOT: [f32; 3] = [54.565, 1.0, 42.148];
const PR_WAYPOINTS: [[f32; 3]; 3] = [
    [46.565, 1.0, 42.148],
    [58.565, 1.0, 44.148],
    [60.565, 2.720, 20.148],
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SlotPredictionMetrics {
    pub slot: String,
    pub client_xz: f32,
    pub server_xz: f32,
    pub client_peak_dy: f32,
    pub server_peak_dy: f32,
    pub matched_samples: usize,
    pub best_lag_ticks: i32,
    pub raw_mean_cm: f64,
    pub aligned_mean_cm: f64,
    pub aligned_p95_cm: f64,
    pub aligned_max_cm: f64,
    pub verdict: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HeroLiveP5Summary {
    pub hero_id: String,
    pub hero_name: String,
    pub hero_guid: String,
    pub pred_count: usize,
    pub repl_count: usize,
    pub open_walk_xz: f32,
    pub vel_offset: Option<i64>,
    pub slots: Vec<SlotPredictionMetrics>,
    pub max_aligned_mean_cm: f64,
    pub max_aligned_max_cm: f64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P5Full32Suite {
    pub client_exe: String,
    pub pe_time_date_stamp: u32,
    pub pe_size_of_image: u32,
    pub heroes: Vec<HeroLiveP5Summary>,
}

fn summarize_slot(slot: &str, sum: &TraceSummary) -> SlotPredictionMetrics {
    SlotPredictionMetrics {
        slot: slot.to_owned(),
        client_xz: sum.client_xz,
        server_xz: sum.server_xz,
        client_peak_dy: sum.client_peak_dy,
        server_peak_dy: sum.server_peak_dy,
        matched_samples: sum.aligned_o4.matched_samples,
        best_lag_ticks: sum.best_lag_ticks,
        raw_mean_cm: sum.raw_o4.mean_err_cm,
        aligned_mean_cm: sum.aligned_o4.mean_err_cm,
        aligned_p95_cm: sum.aligned_o4.p95_err_cm,
        aligned_max_cm: sum.aligned_o4.max_err_cm,
        verdict: sum.aligned_o4.verdict.label().to_owned(),
    }
}

fn hero_guid_hex(id: &str) -> String {
    format!("0x{:016X}", crate::roster::hero_guid(id))
}

fn probe_single_hero_live(
    sess: &mut ActiveSession,
    hero: &HeroRosterEntry,
    idx_in_batch: usize,
    fp: &PeFingerprint,
) -> Result<HeroLiveP5Summary, String> {
    if !hero
        .hero_guid
        .eq_ignore_ascii_case(&hero_guid_hex("cassidy"))
        || idx_in_batch > 0
    {
        sess.cur_entity = swap_hero_and_wait(
            sess.debug_addr,
            &sess.lua_path,
            &hero.hero_guid,
            sess.cur_entity,
        )?;
    }

    let cands = calibrate_feet_candidates(
        &sess.sampler,
        sess.debug_addr,
        &sess.lua_path,
        &PR_WAYPOINTS,
    )?;

    // Slot 1: Walk + Jump (double-jump only when hero V2 spec declares a lunge/double_jump slot)
    let has_double_jump = hero
        .slots
        .iter()
        .any(|s| s == "lunge" || s == "double_jump");
    let mut w_dn = false;
    let mut j1_dn = false;
    let mut j2_dn = false;
    let walk_trace = record_closed_loop_trace(sess, &cands, OPEN_SPOT, 1050, |ms, g| {
        if !w_dn {
            let _ = (g.press_key(VK_W, SC_W)).ok();
            w_dn = true;
        }
        if (200..280).contains(&ms) && !j1_dn {
            let _ = (g.press_key(VK_SPACE, SC_SPACE)).ok();
            j1_dn = true;
        } else if ms >= 280 && j1_dn {
            let _ = (g.release_key(VK_SPACE, SC_SPACE)).ok();
            j1_dn = false;
        }
        if has_double_jump {
            if (340..420).contains(&ms) && !j2_dn {
                let _ = (g.press_key(VK_SPACE, SC_SPACE)).ok();
                j2_dn = true;
            } else if ms >= 420 && j2_dn {
                let _ = (g.release_key(VK_SPACE, SC_SPACE)).ok();
                j2_dn = false;
            }
        }
        if ms >= 600 && w_dn {
            let _ = (g.release_key(VK_W, SC_W)).ok();
            w_dn = false;
        }
    })?;

    // Separate G2_PRED with 240ms (~15 frames) pause while hero is guaranteed mobile
    let (pred_addrs, repl_addrs, open_walk_xz, vel_offset) = separate_predicted_mover_with_ms(
        &sess.sampler,
        sess.mod_info.pid,
        sess.debug_addr,
        &sess.lockstep,
        &sess.lua_path,
        &cands,
        240,
    )?;

    let mut slots = Vec::new();
    let walk_sum = evaluate_trace_against_pred(
        &walk_trace,
        &pred_addrs,
        fp.time_date_stamp,
        fp.size_of_image,
    );
    slots.push(summarize_slot("walk_jump", &walk_sum));

    // Slot 2: RMB (Secondary)
    let mut r_w = false;
    let mut r_m = false;
    let rmb_trace = record_closed_loop_trace(sess, &cands, OPEN_SPOT, 1150, |ms, g| {
        if !r_w {
            let _ = (g.press_key(VK_W, SC_W)).ok();
            r_w = true;
        }
        if (80..620).contains(&ms) && !r_m {
            let _ = (g.press_mouse(true)).ok();
            r_m = true;
        } else if ms >= 620 && r_m {
            let _ = (g.release_mouse(true)).ok();
            r_m = false;
        }
        if ms >= 700 && r_w {
            let _ = (g.release_key(VK_W, SC_W)).ok();
            r_w = false;
        }
    })?;
    let rmb_sum = evaluate_trace_against_pred(
        &rmb_trace,
        &pred_addrs,
        fp.time_date_stamp,
        fp.size_of_image,
    );
    slots.push(summarize_slot("secondary_rmb", &rmb_sum));

    // When a hero's V2 slots declare a form toggle on secondary, exit back to
    // primary form via LShift before measuring E.
    let secondary_toggles_form = hero.slots.iter().any(|s| s == "form_toggle_secondary");
    if secondary_toggles_form {
        let mut exit_dn = false;
        let _ = (record_closed_loop_trace(sess, &cands, OPEN_SPOT, 550, |ms, g| {
            if (60..180).contains(&ms) && !exit_dn {
                let _ = (g.press_key(VK_SHIFT, SC_LSHIFT)).ok();
                exit_dn = true;
            } else if ms >= 180 && exit_dn {
                let _ = (g.release_key(VK_SHIFT, SC_LSHIFT)).ok();
                exit_dn = false;
            }
        }))
        .ok();
    }

    // Slot 3: E (Ability 2)
    let mut e_w = false;
    let mut e_k = false;
    let e_trace = record_closed_loop_trace(sess, &cands, OPEN_SPOT, 1300, |ms, g| {
        if !e_w {
            let _ = (g.press_key(VK_W, SC_W)).ok();
            e_w = true;
        }
        if (80..200).contains(&ms) && !e_k {
            let _ = (g.press_key(VK_E, SC_E)).ok();
            e_k = true;
        } else if ms >= 200 && e_k {
            let _ = (g.release_key(VK_E, SC_E)).ok();
            e_k = false;
        }
        if ms >= 850 && e_w {
            let _ = (g.release_key(VK_W, SC_W)).ok();
            e_w = false;
        }
    })?;
    let e_sum =
        evaluate_trace_against_pred(&e_trace, &pred_addrs, fp.time_date_stamp, fp.size_of_image);
    slots.push(summarize_slot("ability2_e", &e_sum));

    // Slot 4: LShift (Ability 1)
    let mut s_w = false;
    let mut s_k = false;
    let shift_trace = record_closed_loop_trace(sess, &cands, OPEN_SPOT, 1300, |ms, g| {
        if !s_w {
            let _ = (g.press_key(VK_W, SC_W)).ok();
            s_w = true;
        }
        if (80..200).contains(&ms) && !s_k {
            let _ = (g.press_key(VK_SHIFT, SC_LSHIFT)).ok();
            s_k = true;
        } else if ms >= 200 && s_k {
            let _ = (g.release_key(VK_SHIFT, SC_LSHIFT)).ok();
            s_k = false;
        }
        if ms >= 850 && s_w {
            let _ = (g.release_key(VK_W, SC_W)).ok();
            s_w = false;
        }
    })?;
    let shift_sum = evaluate_trace_against_pred(
        &shift_trace,
        &pred_addrs,
        fp.time_date_stamp,
        fp.size_of_image,
    );
    slots.push(summarize_slot("ability1_lshift", &shift_sum));

    // Wrecking Ball extra Crouch Piledriver probe
    if hero
        .hero_guid
        .eq_ignore_ascii_case(&hero_guid_hex("wrecking_ball"))
    {
        let mut c_w = false;
        let mut c_sp = false;
        let mut c_ctrl = false;
        let pd_trace = record_closed_loop_trace(sess, &cands, OPEN_SPOT, 1200, |ms, g| {
            if !c_w {
                let _ = (g.press_key(VK_W, SC_W)).ok();
                let _ = (g.press_key(VK_SPACE, SC_SPACE)).ok();
                c_w = true;
                c_sp = true;
            }
            if ms >= 80 && c_sp {
                let _ = (g.release_key(VK_SPACE, SC_SPACE)).ok();
                c_sp = false;
            }
            if (120..240).contains(&ms) && !c_ctrl {
                let _ = (g.press_key(VK_CONTROL, SC_LCTRL)).ok();
                c_ctrl = true;
            } else if ms >= 240 && c_ctrl {
                let _ = (g.release_key(VK_CONTROL, SC_LCTRL)).ok();
                c_ctrl = false;
            }
            if ms >= 700 && c_w {
                let _ = (g.release_key(VK_W, SC_W)).ok();
                c_w = false;
            }
        })?;
        let pd_sum = evaluate_trace_against_pred(
            &pd_trace,
            &pred_addrs,
            fp.time_date_stamp,
            fp.size_of_image,
        );
        slots.push(summarize_slot("crouch_piledriver", &pd_sum));
    }

    // Slot 5: Q (Ultimate) strictly LAST so eject/transform/self-damage never affects earlier slots
    let mut q_k = false;
    let mut q_w = false;
    let mut q_lmb = false;
    let q_trace = record_closed_loop_trace_with_opts(
        sess,
        &cands,
        OPEN_SPOT,
        Some(100.0),
        true,
        1400,
        |ms, g| {
            if ms < 120 && !q_k {
                let _ = (g.press_key(VK_Q, SC_Q)).ok();
                q_k = true;
            } else if ms >= 120 && q_k {
                let _ = (g.release_key(VK_Q, SC_Q)).ok();
                q_k = false;
            }
            if (150..850).contains(&ms) && !q_w {
                let _ = (g.press_key(VK_W, SC_W)).ok();
                q_w = true;
            } else if ms >= 850 && q_w {
                let _ = (g.release_key(VK_W, SC_W)).ok();
                q_w = false;
            }
            if (550..630).contains(&ms) && !q_lmb {
                let _ = (g.press_mouse(false)).ok();
                q_lmb = true;
            } else if ms >= 630 && q_lmb {
                let _ = (g.release_mouse(false)).ok();
                q_lmb = false;
            }
        },
    )?;
    let q_sum =
        evaluate_trace_against_pred(&q_trace, &pred_addrs, fp.time_date_stamp, fp.size_of_image);
    slots.push(summarize_slot("ultimate_q", &q_sum));

    let max_aligned_mean_cm = slots
        .iter()
        .map(|s| s.aligned_mean_cm)
        .fold(0.0_f64, f64::max);
    let max_aligned_max_cm = slots
        .iter()
        .map(|s| s.aligned_max_cm)
        .fold(0.0_f64, f64::max);

    Ok(HeroLiveP5Summary {
        hero_id: hero.id.clone(),
        hero_name: hero.name.clone(),
        hero_guid: hero.hero_guid.clone(),
        pred_count: pred_addrs.len(),
        repl_count: repl_addrs.len(),
        open_walk_xz,
        vel_offset,
        slots,
        max_aligned_mean_cm,
        max_aligned_max_cm,
        error: None,
    })
}

fn save_checkpoint(path: &Path, suite: &P5Full32Suite) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = (fs::create_dir_all(parent)).ok();
    }
    let json = serde_json::to_string_pretty(suite).map_err(|e| format!("serialize p5: {e}"))?;
    fs::write(path, json).map_err(|e| format!("write {}: {e}", path.display()))
}

pub fn run_live_p5_full_32_heroes_prediction_scan() -> Result<PathBuf, String> {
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
    let v2_files = load_all_v2_cases()?;
    let hero_roster = load_hero_roster_from_v2(&v2_files)?;

    let out_dir = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"));
    let _ = (fs::create_dir_all(&out_dir)).ok();
    let json_path = out_dir.join("scratch").join("p5_full32_results.json");
    let filter_ids: Option<Vec<String>> = std::env::var("ORPHEUS_P5_HERO_FILTER")
        .ok()
        .map(|raw| {
            raw.split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty());
    let mut suite = if filter_ids.is_some() {
        fs::read_to_string(&json_path)
            .ok()
            .and_then(|s| serde_json::from_str::<P5Full32Suite>(&s).ok())
            .unwrap_or_else(|| P5Full32Suite {
                client_exe: exe_path.display().to_string(),
                pe_time_date_stamp: fp.time_date_stamp,
                pe_size_of_image: fp.size_of_image,
                heroes: Vec::new(),
            })
    } else {
        P5Full32Suite {
            client_exe: exe_path.display().to_string(),
            pe_time_date_stamp: fp.time_date_stamp,
            pe_size_of_image: fp.size_of_image,
            heroes: Vec::new(),
        }
    };
    let upsert_hero = |suite: &mut P5Full32Suite, summary: HeroLiveP5Summary| -> usize {
        if let Some(pos) = suite
            .heroes
            .iter()
            .position(|h| h.hero_id.eq_ignore_ascii_case(&summary.hero_id))
        {
            suite.heroes[pos] = summary;
            pos
        } else {
            let pos = suite.heroes.len();
            suite.heroes.push(summary);
            pos
        }
    };
    let selected_heroes: Vec<&HeroRosterEntry> = hero_roster
        .iter()
        .filter(|h| {
            filter_ids
                .as_ref()
                .is_none_or(|ids| ids.iter().any(|id| id == &h.id.to_ascii_lowercase()))
        })
        .collect();

    let mut failed_indices: Vec<(usize, usize)> = Vec::new();
    for (batch_idx, batch) in selected_heroes.chunks(1).enumerate() {
        eprintln!(
            "[P5-32] Starting batch {} ({} heroes)",
            batch_idx + 1,
            batch.len()
        );
        match ActiveSession::start(&exe_path, 5000 + batch_idx as u64) {
            Ok(mut sess) => {
                for (i, hero) in batch.iter().enumerate() {
                    let sel_idx = batch_idx + i;
                    match probe_single_hero_live(&mut sess, hero, i, &fp) {
                        Ok(summary) => {
                            eprintln!(
                                "[P5-32] {} ok: max_mean={:.1}cm max_err={:.1}cm",
                                summary.hero_id,
                                summary.max_aligned_mean_cm,
                                summary.max_aligned_max_cm
                            );
                            let _ = upsert_hero(&mut suite, summary);
                        }
                        Err(e) => {
                            eprintln!("[P5-32] {} failed in batch: {e}", hero.id);
                            let global_idx = upsert_hero(
                                &mut suite,
                                HeroLiveP5Summary {
                                    hero_id: hero.id.clone(),
                                    hero_name: hero.name.clone(),
                                    hero_guid: hero.hero_guid.clone(),
                                    error: Some(e),
                                    ..HeroLiveP5Summary::default()
                                },
                            );
                            failed_indices.push((sel_idx, global_idx));
                        }
                    }
                }
            }
            Err(e) => {
                for (i, hero) in batch.iter().enumerate() {
                    let sel_idx = batch_idx + i;
                    let global_idx = upsert_hero(
                        &mut suite,
                        HeroLiveP5Summary {
                            hero_id: hero.id.clone(),
                            hero_name: hero.name.clone(),
                            hero_guid: hero.hero_guid.clone(),
                            error: Some(format!("batch session start: {e}")),
                            ..HeroLiveP5Summary::default()
                        },
                    );
                    failed_indices.push((sel_idx, global_idx));
                }
            }
        }
        save_checkpoint(&json_path, &suite)?;
    }

    // Isolated 1-hero fallback retry for any failed heroes
    for (retry_i, (sel_idx, global_idx)) in failed_indices.into_iter().enumerate() {
        let Some(hero) = selected_heroes.get(sel_idx) else {
            continue;
        };
        eprintln!("[P5-32] Isolated retry for {}", hero.id);
        match ActiveSession::start(&exe_path, 6000 + retry_i as u64) {
            Ok(mut sess) => match probe_single_hero_live(&mut sess, hero, 0, &fp) {
                Ok(summary) => {
                    suite.heroes[global_idx] = summary;
                    save_checkpoint(&json_path, &suite)?;
                }
                Err(e) => {
                    suite.heroes[global_idx].error = Some(format!("isolated retry probe: {e}"));
                    save_checkpoint(&json_path, &suite)?;
                }
            },
            Err(e) => {
                suite.heroes[global_idx].error = Some(format!("isolated retry start: {e}"));
                save_checkpoint(&json_path, &suite)?;
            }
        }
    }

    let p5_md = render_p5_full32_report(&suite);
    let p5_report_path = out_dir.join("CONFORMANCE_P5_FULL32_REPORT.md");
    fs::write(&p5_report_path, &p5_md)
        .map_err(|e| format!("write {}: {e}", p5_report_path.display()))?;

    let diff_path = write_unified_diff_report(&out_dir, &suite)?;
    println!("{p5_md}");
    let mut failures = Vec::new();
    for h in &suite.heroes {
        if let Some(err) = &h.error {
            failures.push(format!("{}: error={err}", h.hero_name));
            continue;
        }
        if h.slots.is_empty() {
            failures.push(format!("{}: no slots measured", h.hero_name));
            continue;
        }
        for s in &h.slots {
            if s.verdict == "SETUP_FAILED" || s.matched_samples == 0 {
                failures.push(format!(
                    "{}/{}: {} (matched={})",
                    h.hero_name, s.slot, s.verdict, s.matched_samples
                ));
            } else if s.aligned_mean_cm > 20.0 || s.aligned_max_cm > 50.0 {
                failures.push(format!(
                    "{}/{}: O4 exceeded (mean={:.1}cm > 20.0cm or max={:.1}cm > 50.0cm)",
                    h.hero_name, s.slot, s.aligned_mean_cm, s.aligned_max_cm
                ));
            }
        }
    }
    if !failures.is_empty() {
        return Err(format!(
            "P5 full-32 scan failed ({} failures, see {}):\n{}",
            failures.len(),
            p5_report_path.display(),
            failures.join("\n")
        ));
    }
    Ok(diff_path)
}

fn render_p5_full32_report(suite: &P5Full32Suite) -> String {
    let mut ranked: Vec<&HeroLiveP5Summary> = suite.heroes.iter().collect();
    ranked.sort_by(|a, b| b.max_aligned_mean_cm.total_cmp(&a.max_aligned_mean_cm));
    let ok_count = suite.heroes.iter().filter(|h| h.error.is_none()).count();

    let mut md = format!(
        "# ORPHEUS 104319 Conformance V2 - Live Overwatch.exe Full 32-Hero Prediction Scan\n\n\
         - Client PE: `{}` (`TimeDateStamp=0x{:08X}`, `SizeOfImage=0x{:08X}`)\n\
         - Heroes Completed: `{ok_count}/{}`\n\n\
         ## Ranked by Worst Lag-Aligned Mean Prediction Error\n\n\
         | Hero | `G2_PRED` | Walk+Jump (`mean/max`) | `RMB` (`mean/max`) | `E` (`mean/max`) | `LShift` (`mean/max`) | `Q` (`mean/max`) | Status |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- |\n",
        suite.client_exe,
        suite.pe_time_date_stamp,
        suite.pe_size_of_image,
        suite.heroes.len()
    );
    for h in ranked {
        let fmt_slot = |name: &str| -> String {
            h.slots.iter().find(|s| s.slot == name).map_or_else(
                || "-".to_owned(),
                |s| {
                    if s.verdict == "SETUP_FAILED" || s.matched_samples == 0 {
                        "SETUP_FAILED".to_owned()
                    } else {
                        format!(
                            "{:.1}/{:.1}cm (c={:.2} s={:.2})",
                            s.aligned_mean_cm, s.aligned_max_cm, s.client_xz, s.server_xz
                        )
                    }
                },
            )
        };
        md.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} | {} | {} |\n",
            h.hero_id,
            h.pred_count,
            fmt_slot("walk_jump"),
            fmt_slot("secondary_rmb"),
            fmt_slot("ability2_e"),
            fmt_slot("ability1_lshift"),
            fmt_slot("ultimate_q"),
            h.error.as_deref().unwrap_or("OK"),
        ));
    }
    md
}

pub fn write_unified_diff_report(out_dir: &Path, p5: &P5Full32Suite) -> Result<PathBuf, String> {
    let mut md = String::from(
        "# ORPHEUS 104319 Full 32-Hero Unified Conformance & Prediction Difference Report\n\n",
    );
    md.push_str(&format!(
        "- Retail Client P5 Coverage: `{}/{}` heroes scanned against live `Overwatch.exe (104319)`\n\n",
        p5.heroes.iter().filter(|h| h.error.is_none()).count(),
        p5.heroes.len()
    ));

    md.push_str(
        "## 1. Top Retail `104319` Client-vs-Server Prediction Divergences (All 32 Heroes)\n\n",
    );
    md.push_str("| Rank | Hero | Worst Slot | Client XZ | Server XZ | Client dY | Server dY | Lag-Aligned Mean | Lag-Aligned Max |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    let mut ranked: Vec<&HeroLiveP5Summary> = p5.heroes.iter().collect();
    ranked.sort_by(|a, b| b.max_aligned_mean_cm.total_cmp(&a.max_aligned_mean_cm));
    for (rank, h) in ranked.iter().enumerate() {
        if let Some(worst) = h
            .slots
            .iter()
            .max_by(|a, b| a.aligned_mean_cm.total_cmp(&b.aligned_mean_cm))
        {
            md.push_str(&format!(
                "| {} | `{}` | `{}` | {:.2}m | {:.2}m | {:.2}m | {:.2}m | {:.1}cm | {:.1}cm |\n",
                rank + 1,
                h.hero_id,
                worst.slot,
                worst.client_xz,
                worst.server_xz,
                worst.client_peak_dy,
                worst.server_peak_dy,
                worst.aligned_mean_cm,
                worst.aligned_max_cm,
            ));
        } else {
            md.push_str(&format!(
                "| {} | `{}` | `ERROR` | - | - | - | - | - | {} |\n",
                rank + 1,
                h.hero_id,
                h.error.as_deref().unwrap_or("unknown"),
            ));
        }
    }

    let out_path = out_dir.join("CONFORMANCE_FULL_32_HERO_DIFF_REPORT.md");
    fs::write(&out_path, &md).map_err(|e| format!("write {}: {e}", out_path.display()))?;
    Ok(out_path)
}
