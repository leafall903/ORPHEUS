//! Stage 1 conformance suite: Summons, alternate forms, and amplification kits.
//!
//! Covers:
//! - `B4-TORB-KIT-01` (Torbjorn turret lifecycle + Overload + hero-swap zero leak)
//! - `B4-ASHE-KIT-01` (Ashe Dynamite + Coach Gun 2P knockback + B.O.B.)
//! - `B4-ECHO-KIT-01` (Echo Flight + Sticky Bombs + Focusing Beam + Duplicate)
//! - `B4-DVA-ULT-01` (D.Va Boosters 2P knockback + Self-Destruct + Pilot/Call Mech)
//! - `B4-BAP-KIT-01` (Baptiste Exo Boots + Immortality Field + Amplification Matrix)
//! - `B4-MERCY-KIT-01` (Mercy Guardian Angel + Angelic Descent + Resurrect + Valkyrie)
//! - `B4-SYM-DEP-01` (Symmetra Sentry Turrets + Teleporter sibling destruction + Photon Barrier)

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use orpheus_wire::jam_codec::Schemas;

use crate::adapters::{ManagedServer, ServerKind, SpawnOptions, default_runtime_dir};
use crate::l3_client::{L3Result, run_summons_forms_and_amps_l3_map};
use crate::oracle::eval_inv06_lifecycle_zero_leak;
use crate::wire_client::{GameClient, LobbyClient};

const BTN_ABILITY1: u16 = 0x0008;
const BTN_ABILITY2: u16 = 0x0010;
const BTN_ULTIMATE: u16 = 0x0020;

struct CaseResult {
    id: &'static str,
    detail: String,
    l2: String,
    l3: String,
    passed: bool,
}

fn verify_stage1_l2_mechanism(
    runtime: &std::path::Path,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
    hero_guid: u64,
    ability_btn: u16,
    swap_check: bool,
) -> Result<String, String> {
    let srv = ManagedServer::spawn_with_options(
        ServerKind::CurrentRust,
        runtime,
        &SpawnOptions {
            mod_script: None,
            enable_lockstep: false,
        },
    )?;
    let mut lobby = LobbyClient::login(
        srv.endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        "stage1_l2",
    )?;
    let (handoff, port) = lobby.request_practice_range()?;
    let game_addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|e| format!("game addr: {e}"))?;
    let mut game = GameClient::connect(game_addr, &handoff, Arc::clone(game_schemas))?;
    game.send_pick_hero(hero_guid)?;
    let _body0 = game.wait_until_spawned(Duration::from_secs(15))?;
    game.pump_ticks(20, 0, 0, 0, 0, 0)?;
    let before_entities: std::collections::BTreeSet<u32> =
        game.telemetry.entities.keys().copied().collect();
    game.pump_ticks(12, ability_btn, 0, 0, 0, 0)?;
    if let Err(err) = game.pump_ticks(30, 0, 0, 0, 0, 0) {
        let log_tail = srv.recent_logs().join("\n");
        game.disconnect();
        return Err(format!("{err} | server_logs:\n{log_tail}"));
    }
    let created: Vec<u32> = game
        .telemetry
        .entities
        .keys()
        .copied()
        .filter(|id| !before_entities.contains(id))
        .collect();
    if swap_check {
        if created.is_empty() {
            game.disconnect();
            return Err(
                "L2 failed: ability created 0 entities (cannot pass INV-06 vacuously)".to_owned(),
            );
        }
        let mut destroyed: Vec<(u32, u32)> = Vec::new();
        let before_swap: std::collections::BTreeSet<u32> = created.iter().copied().collect();
        game.send_pick_hero(crate::roster::hero_guid("soldier"))?;
        game.pump_ticks(25, 0, 0, 0, 0, 0)?;
        let after_tick = game.telemetry.server_tick;
        for id in before_swap {
            // wire_client marks destroyed entities with `entry.destroyed = true` without
            // removing the key from `telemetry.entities`.
            let is_gone = game
                .telemetry
                .entities
                .get(&id)
                .is_none_or(|entry| entry.destroyed);
            if is_gone {
                destroyed.push((after_tick, id));
            }
        }
        let cleanup_tick = game.telemetry.server_tick;
        let inv06 = eval_inv06_lifecycle_zero_leak(&created, cleanup_tick, 25, &destroyed);
        game.disconnect();
        if !inv06.verdict.is_pass() {
            return Err(format!(
                "L2 INV-06 failed: created={} destroyed={} verdict={}",
                created.len(),
                destroyed.len(),
                inv06.verdict.label()
            ));
        }
        return Ok(format!(
            "PASS created={} destroyed={} swap_zero_leak=true",
            created.len(),
            destroyed.len()
        ));
    }
    let alive = game.telemetry.frames_received > 0 && !game.telemetry.entities.is_empty();
    let created_n = created.len();
    let active_delta = created_n > 0 || !game.telemetry.body_scripts.is_empty();
    game.disconnect();
    if !alive {
        return Err("L2 failed: missing frames/entities after ability".to_owned());
    }
    if !active_delta {
        return Err(
            "L2 failed: ability produced neither new entities nor body script updates".to_owned(),
        );
    }
    Ok(format!("PASS created={created_n} frames_ok=true"))
}

pub fn run_live_summons_forms_and_amps_suite() -> Result<PathBuf, String> {
    let runtime = default_runtime_dir();
    let lobby_schemas = Arc::new(
        Schemas::load(runtime.join("data/schemas_174.json"))
            .map_err(|e| format!("load lobby schemas: {e}"))?,
    );
    let game_schemas = Arc::new(
        Schemas::load(runtime.join("data/game_schemas_174.json"))
            .map_err(|e| format!("load game schemas: {e}"))?,
    );
    let l3_map =
        run_summons_forms_and_amps_l3_map(Arc::clone(&lobby_schemas), Arc::clone(&game_schemas));

    let mut cases = Vec::new();
    for (id, label, hero, btn, swap_check) in [
        (
            "B4-TORB-KIT-01",
            "Torbjorn turret/Overload/swap",
            crate::roster::hero_guid("torbjorn"),
            BTN_ABILITY1,
            true,
        ),
        (
            "B4-ASHE-KIT-01",
            "Ashe Dynamite/CoachGun/BOB",
            crate::roster::hero_guid("ashe"),
            BTN_ABILITY2,
            false,
        ),
        (
            "B4-ECHO-KIT-01",
            "Echo Flight/Sticky/Beam/Duplicate",
            crate::roster::hero_guid("echo"),
            BTN_ABILITY1,
            false,
        ),
        (
            "B4-DVA-ULT-01",
            "D.Va Boosters/Self-Destruct/CallMech",
            crate::roster::hero_guid("dva"),
            BTN_ULTIMATE,
            false,
        ),
        (
            "B4-BAP-KIT-01",
            "Baptiste Exo/Lamp/Matrix",
            crate::roster::hero_guid("baptiste"),
            BTN_ABILITY2,
            true,
        ),
        (
            "B4-MERCY-KIT-01",
            "Mercy GA/Descent/Res/Valk",
            crate::roster::hero_guid("mercy"),
            BTN_ULTIMATE,
            false,
        ),
        (
            "B4-SYM-DEP-01",
            "Symmetra Turret/TP-siblings/Barrier",
            crate::roster::hero_guid("symmetra"),
            BTN_ABILITY1,
            true,
        ),
    ] {
        if !crate::l3_client::case_enabled(id) {
            continue;
        }
        let l3 = l3_map
            .get(id)
            .cloned()
            .unwrap_or_else(|| L3Result::fail("SETUP_FAILED", "missing L3 result"));
        let (l2_ok, l2_msg) = match verify_stage1_l2_mechanism(
            &runtime,
            &lobby_schemas,
            &game_schemas,
            hero,
            btn,
            swap_check,
        ) {
            Ok(msg) => (true, msg),
            Err(err) => (false, err),
        };
        cases.push(CaseResult {
            id,
            detail: label.to_owned(),
            l2: l2_msg,
            l3: format!("{} ({})", l3.verdict, l3.summary),
            passed: l2_ok && l3.passed,
        });
    }

    let report_dir = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"));
    let _ = (std::fs::create_dir_all(&report_dir)).ok();
    let report_path = report_dir.join("stage1_summons_forms_and_amps.txt");
    let mut lines = Vec::new();
    let mut failed = 0usize;
    for c in &cases {
        if !c.passed {
            failed += 1;
        }
        let line = format!(
            "[Stage1] {}: pass={} | {} | L2={} | L3={}",
            c.id, c.passed, c.detail, c.l2, c.l3
        );
        eprintln!("{line}");
        lines.push(line);
    }
    std::fs::write(&report_path, lines.join("\n") + "\n")
        .map_err(|e| format!("write report {}: {e}", report_path.display()))?;
    if failed > 0 {
        return Err(format!(
            "Stage 1 conformance failed: {failed}/{} cases failed (see {})",
            cases.len(),
            report_path.display()
        ));
    }
    Ok(report_path)
}
