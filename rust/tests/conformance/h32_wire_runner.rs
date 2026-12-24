use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::adapters::{ManagedServer, ServerKind, SpawnOptions, default_runtime_dir};
use crate::schema::{AllCorpora, HeroSpec, load_all_corpora, parse_hex_guid};
use crate::v2_cases::{CasePolarity, V2Case, load_all_v2_cases};
use crate::w1_w2_runner::{
    active_body_hp, active_body_id, authoritative_body_pos, connect_practice_range,
};
use crate::wire_client::{GameClient, LobbyClient, aim_angles};

const BTN_PRIMARY: u16 = 0x0001;
const BTN_SECONDARY: u16 = 0x0002;
const BTN_ABILITY1: u16 = 0x0008;
const BTN_ABILITY2: u16 = 0x0010;
const BTN_ULTIMATE: u16 = 0x0020;
const BTN_JUMP: u16 = 0x0040;
const BTN_CROUCH: u16 = 0x0080;

const VANTAGE_POS: [f32; 3] = [83.88965, -2.0, -8.325195];
const SPAWN_POS: [f32; 3] = [54.56507, 1.0, 42.14788];
const BOT_TARGET_POS: [f32; 3] = [82.359375, -1.1, -12.020508];

pub fn slot_to_wire_button(slot: &str) -> Option<u16> {
    match slot {
        "primary" => Some(BTN_PRIMARY),
        "secondary" => Some(BTN_SECONDARY),
        "ability1" => Some(BTN_ABILITY1),
        "ability2" => Some(BTN_ABILITY2),
        "ultimate" => Some(BTN_ULTIMATE),
        "jump" => Some(BTN_JUMP),
        "crouch" => Some(BTN_CROUCH),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SlotProbeMetrics {
    pub slot: String,
    pub pos_case_id: String,
    pub neg_case_id: String,
    pub chunks: usize,
    pub dxz: f32,
    pub dy: f32,
    pub created: usize,
    pub destroyed: usize,
    pub proj_launches: usize,
    pub voices: usize,
    pub hits: usize,
    pub alive: bool,
    pub neg_chunks: usize,
    pub neg_dxz: f32,
    pub neg_created: usize,
    pub neg_hits: usize,
    pub neg_proj: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HeroWireSummary {
    pub hero_id: String,
    pub hero_name: String,
    pub hero_guid: String,
    pub expected_hp: f64,
    pub spawn_hp: Option<f32>,
    pub hp_ok: bool,
    pub spawn_voices: usize,
    pub slots: Vec<SlotProbeMetrics>,
    pub cleanup_destroyed: usize,
    pub reconnected: bool,
    pub bot_hits: usize,
    pub bot_crits: usize,
    pub bot_dmg_notices: usize,
    pub bot_proj: usize,
    pub bot_chunks: usize,
    pub bot_vantage_ok: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerH32Report {
    pub server_id: String,
    pub server_name: String,
    pub startup_err: Option<String>,
    pub heroes: Vec<HeroWireSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct H32ThreeWaySuite {
    pub total_v2_cases: usize,
    pub servers: Vec<ServerH32Report>,
}

fn dist_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

fn is_finite_pos(p: Option<[f32; 3]>) -> bool {
    p.is_some_and(|v| v.iter().all(|c| c.is_finite()))
}

fn pump_slot_positive(client: &mut GameClient, slot: &str, btn: u16) -> Result<(), String> {
    match slot {
        "primary" => {
            client.pump_ticks(8, btn, 0, 0, 16384, 0)?;
            client.pump_ticks(8, 0, 0, 0, 16384, 0)?;
        }
        "secondary" => {
            client.pump_ticks(12, btn, 0, 127, 16384, 0)?;
            client.pump_ticks(8, 0, 0, 0, 16384, 0)?;
        }
        "ability1" | "ability2" => {
            client.pump_ticks(8, btn, 0, 127, 16384, 0)?;
            client.pump_ticks(22, 0, 0, 0, 16384, 0)?;
        }
        "jump" => {
            client.pump_ticks(4, BTN_JUMP, 0, 127, 16384, 0)?;
            client.pump_ticks(4, 0, 0, 127, 16384, 0)?;
            client.pump_ticks(6, BTN_JUMP, 0, 127, 16384, 0)?;
            client.pump_ticks(14, 0, 0, 0, 16384, 0)?;
        }
        "crouch" => {
            client.pump_ticks(4, BTN_JUMP, 0, 127, 16384, 0)?;
            client.pump_ticks(8, BTN_CROUCH, 0, 127, 16384, 0)?;
            client.pump_ticks(16, 0, 0, 0, 16384, 0)?;
        }
        "ultimate" => {
            client.pump_ticks(8, BTN_ULTIMATE, 0, 127, 16384, 0)?;
            client.pump_ticks(10, BTN_PRIMARY, 0, 127, 16384, 0)?;
            client.pump_ticks(16, 0, 0, 0, 16384, 0)?;
        }
        _ => {
            client.pump_ticks(8, btn, 0, 0, 16384, 0)?;
            client.pump_ticks(8, 0, 0, 0, 16384, 0)?;
        }
    }
    Ok(())
}

fn spawn_and_pick_hero(client: &mut GameClient, guid: u64) -> Result<(), String> {
    client.send_open_or_close_hero_select(true)?;
    client.send_pick_hero(guid)?;
    client.send_open_or_close_hero_select(false)?;
    client.pump_ticks(14, 0, 0, 0, 0, 0)?;
    Ok(())
}

fn run_pass1_for_server(
    kind: ServerKind,
    runtime_dir: &std::path::Path,
    corpora: &AllCorpora,
    cases_by_hero: &BTreeMap<String, Vec<(String, String, String)>>,
    lobby_schemas: &Arc<orpheus_wire::jam_codec::Schemas>,
    game_schemas: &Arc<orpheus_wire::jam_codec::Schemas>,
) -> ServerH32Report {
    let mut report = ServerH32Report {
        server_id: kind.short_id().to_owned(),
        server_name: kind.display_name().to_owned(),
        startup_err: None,
        heroes: Vec::new(),
    };
    let tmp_dir = match tempfile::TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            report.startup_err = Some(format!("tempdir: {e}"));
            return report;
        }
    };
    let lua_path = tmp_dir.path().join("h32_spawn_ult.lua");
    let lua_src = "local seen = {}\nreturn {\n  abi = 2,\n  info = { name = \"H32 Spawn Ult\", version = \"1.0\" },\n  on_tick = function(ctx, dt)\n    local p = ctx.players[1]\n    if p == nil or p.entity == nil or p.entity == 0 or not p.alive then return {} end\n    local actions = {}\n    if not seen[p.entity] then\n      seen[p.entity] = true\n      table.insert(actions, { kind = \"set_ult_charge\", entity = p.entity, percent = 100.0 })\n    end\n    if p.position[1] < 48.0 or p.position[1] > 58.0 then\n      table.insert(actions, { kind = \"teleport\", entity = p.entity, position = { 54.56507, 1.0, 42.14788 } })\n    end\n    return actions\n  end\n}\n";
    if let Err(e) = fs::write(&lua_path, lua_src) {
        report.startup_err = Some(format!("write lua: {e}"));
        return report;
    }

    let opts = if kind == ServerKind::PythonZxym {
        SpawnOptions::default()
    } else {
        SpawnOptions {
            mod_script: Some(lua_path),
            seed: Some(7101),
            enable_lockstep: true,
        }
    };
    let srv = match ManagedServer::spawn_with_options(kind, runtime_dir, &opts) {
        Ok(s) => s,
        Err(e) => {
            report.startup_err = Some(e);
            return report;
        }
    };

    let mut conn: Option<(LobbyClient, GameClient)> = match connect_practice_range(
        &srv.endpoints,
        lobby_schemas,
        game_schemas,
        &format!("h32_p1_{}", kind.short_id()),
    ) {
        Ok((l, mut c)) => {
            let _ = c.send_pick_hero(0x02E0_0000_0000_0042);
            if let Err(e) = c.wait_until_spawned(Duration::from_secs(12)) {
                report.startup_err = Some(format!("initial spawn: {e}"));
                return report;
            }
            let _ = c.pump_ticks(10, 0, 0, 0, 0, 0);
            Some((l, c))
        }
        Err(e) => {
            report.startup_err = Some(e);
            return report;
        }
    };

    for hero in &corpora.tier1.heroes {
        let mut hs = HeroWireSummary {
            hero_id: hero.id.clone(),
            hero_name: hero.name.clone(),
            hero_guid: hero.hero_guid.clone(),
            expected_hp: hero.base_max_hp,
            ..HeroWireSummary::default()
        };
        let guid = match parse_hex_guid(&hero.hero_guid) {
            Ok(g) => g,
            Err(e) => {
                hs.error = Some(e);
                report.heroes.push(hs);
                continue;
            }
        };

        let (mut lobby, mut client) = match conn.take() {
            Some(pair) => pair,
            None => match connect_practice_range(
                &srv.endpoints,
                lobby_schemas,
                game_schemas,
                &format!("h32_p1f_{}_{}", kind.short_id(), hero.id),
            ) {
                Ok((l2, mut c2)) => {
                    let _ = c2.send_open_or_close_hero_select(true);
                    let _ = c2.send_pick_hero(guid);
                    let _ = c2.send_open_or_close_hero_select(false);
                    if c2.wait_until_spawned(Duration::from_secs(12)).is_ok()
                        && c2.pump_ticks(10, 0, 0, 0, 0, 0).is_ok()
                    {
                        (l2, c2)
                    } else {
                        hs.error = Some("fresh connection spawn failed".to_owned());
                        report.heroes.push(hs);
                        continue;
                    }
                }
                Err(e) => {
                    hs.error = Some(format!("fresh connection failed: {e}"));
                    report.heroes.push(hs);
                    continue;
                }
            },
        };

        client.telemetry.clear_events();
        let prev_body = active_body_id(&client);
        let mut pick_ok =
            spawn_and_pick_hero(&mut client, guid).is_ok() && active_body_id(&client) != prev_body;
        if !pick_ok {
            let _ = client.pump_ticks(15, 0, 0, 0, 0, 0);
            let prev2 = active_body_id(&client);
            pick_ok =
                spawn_and_pick_hero(&mut client, guid).is_ok() && active_body_id(&client) != prev2;
        }
        if !pick_ok {
            drop(client);
            drop(lobby);
            hs.reconnected = true;
            if let Ok((l2, mut c2)) = connect_practice_range(
                &srv.endpoints,
                lobby_schemas,
                game_schemas,
                &format!("h32_p1r_{}_{}", kind.short_id(), hero.id),
            ) {
                let _ = c2.send_open_or_close_hero_select(true);
                let _ = c2.send_pick_hero(guid);
                let _ = c2.send_open_or_close_hero_select(false);
                if c2.wait_until_spawned(Duration::from_secs(12)).is_ok()
                    && c2.pump_ticks(10, 0, 0, 0, 0, 0).is_ok()
                {
                    lobby = l2;
                    client = c2;
                } else {
                    let _ = c2.send_pick_hero(guid);
                    if c2.wait_until_spawned(Duration::from_secs(12)).is_ok()
                        && c2.pump_ticks(10, 0, 0, 0, 0, 0).is_ok()
                    {
                        lobby = l2;
                        client = c2;
                    } else {
                        hs.error = Some("reconnect spawn failed".to_owned());
                        report.heroes.push(hs);
                        continue;
                    }
                }
            } else {
                hs.error = Some("reconnect failed".to_owned());
                report.heroes.push(hs);
                continue;
            }
        }

        hs.spawn_hp = active_body_hp(&client);
        hs.hp_ok = hs
            .spawn_hp
            .is_some_and(|hp| (f64::from(hp) - hero.base_max_hp).abs() <= 5.0);
        hs.spawn_voices = client.telemetry.voices.len();

        let slot_pairs = cases_by_hero
            .get(&hero.hero_guid.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default();

        for (slot, pos_id, neg_id) in slot_pairs {
            let Some(btn) = slot_to_wire_button(&slot) else {
                continue;
            };
            let mut sm = SlotProbeMetrics {
                slot: slot.clone(),
                pos_case_id: pos_id,
                neg_case_id: neg_id,
                ..SlotProbeMetrics::default()
            };

            let s0 = authoritative_body_pos(&client, srv.endpoints.debug_addr).unwrap_or([0.0; 3]);
            client.telemetry.clear_events();
            if let Err(e) = pump_slot_positive(&mut client, &slot, btn) {
                hs.error = Some(format!("slot {slot} pos: {e}"));
                break;
            }
            let s1 = authoritative_body_pos(&client, srv.endpoints.debug_addr);
            sm.chunks = client.telemetry.script_chunk_count;
            sm.dxz = s1.map_or(0.0, |p| dist_xz(s0, p));
            sm.dy = s1.map_or(0.0, |p| p[1] - s0[1]);
            sm.created = client.telemetry.created_events.len();
            sm.destroyed = client.telemetry.destroyed_events.len();
            sm.proj_launches = client.telemetry.projectile_launch_count;
            sm.voices = client.telemetry.voices.len();
            sm.hits = client.telemetry.hits.len();
            sm.alive = is_finite_pos(s1);

            // Counter-proof recast: aim into empty sky (-8000 pitch) immediately after POS
            let n0 = authoritative_body_pos(&client, srv.endpoints.debug_addr).unwrap_or([0.0; 3]);
            client.telemetry.clear_events();
            if client.pump_ticks(6, btn, 0, 0, 16384, -8000).is_ok()
                && client.pump_ticks(8, 0, 0, 0, 16384, -8000).is_ok()
            {
                let n1 = authoritative_body_pos(&client, srv.endpoints.debug_addr);
                sm.neg_chunks = client.telemetry.script_chunk_count;
                sm.neg_dxz = n1.map_or(0.0, |p| dist_xz(n0, p));
                sm.neg_created = client.telemetry.created_events.len();
                sm.neg_hits = client.telemetry.hits.len();
                sm.neg_proj = client.telemetry.projectile_launch_count;
            }
            hs.slots.push(sm);
        }

        // Check deployable cleanup when swapping away (avoid picking same hero as next iteration)
        let cleanup_guid = if guid == 0x02E0_0000_0000_0042 {
            0x02E0_0000_0000_0040
        } else {
            0x02E0_0000_0000_0042
        };
        client.telemetry.clear_events();
        let _ = spawn_and_pick_hero(&mut client, cleanup_guid);
        hs.cleanup_destroyed = client.telemetry.destroyed_events.len();

        eprintln!(
            "[H32] {} {}/32 {} ok (hp={:?}, slots={}, bot_pending)",
            kind.short_id(),
            report.heroes.len() + 1,
            hero.id,
            hs.spawn_hp,
            hs.slots.len()
        );
        report.heroes.push(hs);
        conn = Some((lobby, client));
    }

    report
}

fn run_pass2_bot_vantage(
    kind: ServerKind,
    runtime_dir: &std::path::Path,
    corpora: &AllCorpora,
    lobby_schemas: &Arc<orpheus_wire::jam_codec::Schemas>,
    game_schemas: &Arc<orpheus_wire::jam_codec::Schemas>,
    heroes_out: &mut [HeroWireSummary],
) -> Result<(), String> {
    if kind == ServerKind::PythonZxym {
        return Ok(());
    }
    let tmp_dir = tempfile::TempDir::new().map_err(|e| format!("tempdir: {e}"))?;
    let lua_path = tmp_dir.path().join("h32_vantage_cycle.lua");
    let lua_src = r#"local age = {}
local returned = {}
return {
  abi = 2,
  info = { name = "H32 Vantage Cycle", version = "1.0" },
  on_tick = function(ctx, dt)
    local p = ctx.players[1]
    if p == nil or p.entity == nil or p.entity == 0 or not p.alive or p.hero_guid == 0 then return {} end
    local e = p.entity
    local a = age[e] or 0
    age[e] = a + 1
    local actions = {}
    if a == 0 then
      table.insert(actions, { kind = "set_ult_charge", entity = e, percent = 100.0 })
    elseif a == 3 then
      table.insert(actions, { kind = "teleport", entity = e, position = { 83.88965, -2.0, -8.325195 } })
    elseif a >= 34 and not returned[e] then
      returned[e] = true
      table.insert(actions, { kind = "teleport", entity = e, position = { 54.56507, 1.0, 42.14788 } })
    end
    return actions
  end
}
"#;
    fs::write(&lua_path, lua_src).map_err(|e| format!("write vantage lua: {e}"))?;

    let srv = ManagedServer::spawn_with_options(
        kind,
        runtime_dir,
        &SpawnOptions {
            mod_script: Some(lua_path),
            seed: Some(7102),
            enable_lockstep: true,
        },
    )?;

    let (_lobby, mut client) = connect_practice_range(
        &srv.endpoints,
        lobby_schemas,
        game_schemas,
        &format!("h32_p2_{}", kind.short_id()),
    )?;
    client.send_pick_hero(0x02E0_0000_0000_0042)?;
    client.wait_until_spawned(Duration::from_secs(12))?;
    // Let initial Cassidy cycle back to spawn
    for _ in 0..42 {
        client.pump_ticks(1, 0, 0, 0, 0, 0)?;
        if let Some(pos) = authoritative_body_pos(&client, srv.endpoints.debug_addr) {
            if dist_xz(pos, SPAWN_POS) < 3.0 && client.telemetry.frames_received > 36 {
                break;
            }
        }
    }

    for (idx, hero) in corpora.tier1.heroes.iter().enumerate() {
        let Ok(guid) = parse_hex_guid(&hero.hero_guid) else {
            continue;
        };
        let prev_body = active_body_id(&client);
        client.send_open_or_close_hero_select(true)?;
        client.send_pick_hero(guid)?;
        client.send_open_or_close_hero_select(false)?;
        for _ in 0..16 {
            client.pump_ticks(1, 0, 0, 0, 0, 0)?;
            if active_body_id(&client) != prev_body {
                if let Some(pos) = authoritative_body_pos(&client, srv.endpoints.debug_addr) {
                    if dist_xz(pos, VANTAGE_POS) < 2.5 {
                        break;
                    }
                }
            }
        }
        let pos_now = authoritative_body_pos(&client, srv.endpoints.debug_addr).unwrap_or([0.0; 3]);
        let at_vantage = dist_xz(pos_now, VANTAGE_POS) < 3.0;
        let (yaw, pitch) = aim_angles(pos_now, BOT_TARGET_POS);
        client.telemetry.clear_events();
        client.pump_ticks(14, BTN_PRIMARY, 0, 0, yaw, pitch)?;
        client.pump_ticks(8, 0, 0, 0, yaw, pitch)?;

        if let Some(hs) = heroes_out.get_mut(idx) {
            hs.bot_hits = client.telemetry.hits.len();
            hs.bot_crits = client.telemetry.hits.iter().filter(|h| h.critical).count();
            hs.bot_dmg_notices = client.telemetry.damage_received.len();
            hs.bot_proj = client.telemetry.projectile_launch_count;
            hs.bot_chunks = client.telemetry.script_chunk_count;
            hs.bot_vantage_ok = at_vantage;
        }

        // Wait for Lua return-to-spawn teleport so KB-07 never blocks next pick
        for _ in 0..25 {
            client.pump_ticks(1, 0, 0, 0, 0, 0)?;
            if let Some(p) = authoritative_body_pos(&client, srv.endpoints.debug_addr) {
                if dist_xz(p, SPAWN_POS) < 3.0 {
                    break;
                }
            }
        }
    }
    Ok(())
}

type SlotPairMap = BTreeMap<String, BTreeMap<String, (Option<String>, Option<String>)>>;

fn collect_cases_by_hero(cases: &[V2Case]) -> BTreeMap<String, Vec<(String, String, String)>> {
    let mut temp: SlotPairMap = BTreeMap::new();
    for c in cases {
        let Some(hero) = &c.hero else {
            continue;
        };
        let Some(slot) = &c.slot else {
            continue;
        };
        let entry = temp
            .entry(hero.to_ascii_lowercase())
            .or_default()
            .entry(slot.clone())
            .or_default();
        match c.polarity {
            CasePolarity::Positive => entry.0 = Some(c.id.clone()),
            CasePolarity::CounterProof => entry.1 = Some(c.id.clone()),
        }
    }
    temp.into_iter()
        .map(|(hero, slots)| {
            let pairs = slots
                .into_iter()
                .map(|(slot, (pos, neg))| (slot, pos.unwrap_or_default(), neg.unwrap_or_default()))
                .collect();
            (hero, pairs)
        })
        .collect()
}

pub fn run_live_h32_three_way_all_slots() -> Result<PathBuf, String> {
    let corpora = load_all_corpora()?;
    let v2_files = load_all_v2_cases()?;
    let mut h32_cases = Vec::new();
    for f in v2_files {
        if f.wave == "HEROES_32" {
            h32_cases.extend(f.cases);
        }
    }
    let cases_by_hero = collect_cases_by_hero(&h32_cases);

    let runtime_dir = default_runtime_dir();
    let data_dir = runtime_dir.join("data");
    let lobby_schemas = Arc::new(
        orpheus_wire::jam_codec::Schemas::load(data_dir.join("schemas_174.json"))
            .map_err(|e| format!("load lobby schemas: {e}"))?,
    );
    let game_schemas = Arc::new(
        orpheus_wire::jam_codec::Schemas::load(data_dir.join("game_schemas_174.json"))
            .map_err(|e| format!("load game schemas: {e}"))?,
    );

    let mut servers = Vec::new();
    for kind in [
        ServerKind::CurrentRust,
        ServerKind::MemcpyRust,
        ServerKind::PythonZxym,
    ] {
        let mut rep = run_pass1_for_server(
            kind,
            &runtime_dir,
            &corpora,
            &cases_by_hero,
            &lobby_schemas,
            &game_schemas,
        );
        if rep.startup_err.is_none() && kind != ServerKind::PythonZxym {
            if let Err(e) = run_pass2_bot_vantage(
                kind,
                &runtime_dir,
                &corpora,
                &lobby_schemas,
                &game_schemas,
                &mut rep.heroes,
            ) {
                rep.startup_err = Some(format!("pass2 vantage err: {e}"));
            }
        }
        servers.push(rep);
    }

    let suite = H32ThreeWaySuite {
        total_v2_cases: h32_cases.len(),
        servers,
    };

    let out_dir = PathBuf::from(
        r"C:\Users\dongl\.gemini\antigravity\brain\e45f5f04-724e-40e6-8070-9f3acfb3359b",
    );
    let scratch_dir = out_dir.join("scratch");
    let _ = fs::create_dir_all(&scratch_dir);
    let json_path = scratch_dir.join("h32_three_way_results.json");
    let json = serde_json::to_string_pretty(&suite).map_err(|e| format!("serialize h32: {e}"))?;
    fs::write(&json_path, json).map_err(|e| format!("write {}: {e}", json_path.display()))?;

    let md = render_h32_report(&suite, &corpora.tier1.heroes);
    let out_path = out_dir.join("CONFORMANCE_H32_THREE_WAY_REPORT.md");
    fs::write(&out_path, &md).map_err(|e| format!("write {}: {e}", out_path.display()))?;
    println!("{md}");
    Ok(out_path)
}

fn render_h32_report(suite: &H32ThreeWaySuite, heroes: &[HeroSpec]) -> String {
    let mut md = format!(
        "# ORPHEUS 104319 Conformance V2 - Full 32-Hero x All-Slots 3-Way Wire Report\n\n\
         - Total `HEROES_32` V2 Cases: `{}` ({} Positive + {} Counter-Proof)\n\n\
         ## 1. Per-Server Summary\n\n\
         | Server | Startup | HP Match | Zero-Voice Heroes | Dead Slots (`chunks=0`) | Bot Vantage Hits (>0) |\n\
         | --- | --- | --- | --- | --- | --- |\n",
        suite.total_v2_cases,
        suite.total_v2_cases / 2,
        suite.total_v2_cases / 2
    );
    for s in &suite.servers {
        let hp_ok = s.heroes.iter().filter(|h| h.hp_ok).count();
        let zero_v = s.heroes.iter().filter(|h| h.spawn_voices == 0).count();
        let dead_slots: usize = s
            .heroes
            .iter()
            .map(|h| h.slots.iter().filter(|sl| sl.chunks == 0).count())
            .sum();
        let bot_hits_ok = s.heroes.iter().filter(|h| h.bot_hits > 0).count();
        md.push_str(&format!(
            "| {} | {} | {hp_ok}/{} | {zero_v} | {dead_slots} | {bot_hits_ok}/{} |\n",
            s.server_name,
            s.startup_err.as_deref().unwrap_or("OK"),
            s.heroes.len(),
            s.heroes.len()
        ));
    }

    md.push_str("\n## 2. Discrepancies Across Current Rust, Memcpy Rust, and Python ZXYM12.11\n\n");
    md.push_str("| Hero | Slot / Check | Current Rust | Memcpy Rust | Python ZXYM12.11 | Diff Note |\n| --- | --- | --- | --- | --- | --- |\n");

    let cur = suite.servers.first();
    let mem = suite.servers.get(1);
    let py = suite.servers.get(2);

    for (idx, h) in heroes.iter().enumerate() {
        let ch = cur.and_then(|s| s.heroes.get(idx));
        let mh = mem.and_then(|s| s.heroes.get(idx));
        let ph = py.and_then(|s| s.heroes.get(idx));

        let cur_hp_ok = ch.is_some_and(|x| x.hp_ok);
        let mem_hp_ok = mh.is_some_and(|x| x.hp_ok);
        let py_hp_ok = ph.is_some_and(|x| x.hp_ok);
        if !cur_hp_ok || !mem_hp_ok || !py_hp_ok {
            md.push_str(&format!(
                "| `{}` | Spawn HP (exp `{:.0}`) | `{:?}` | `{:?}` | `{:?}` | HP mismatch |\n",
                h.id,
                h.base_max_hp,
                ch.and_then(|x| x.spawn_hp),
                mh.and_then(|x| x.spawn_hp),
                ph.and_then(|x| x.spawn_hp),
            ));
        }

        if let (Some(c), Some(m)) = (ch, mh) {
            if (c.bot_hits == 0) != (m.bot_hits == 0) || (c.bot_hits == 0 && m.bot_hits == 0) {
                md.push_str(&format!(
                    "| `{}` | Bot Vantage Primary | hits={} crits={} proj={} | hits={} crits={} proj={} | N/A | {} |\n",
                    h.id,
                    c.bot_hits,
                    c.bot_crits,
                    c.bot_proj,
                    m.bot_hits,
                    m.bot_crits,
                    m.bot_proj,
                    if c.bot_hits == 0 && m.bot_hits == 0 {
                        "Both 0 hits (beam/melee/projectile range or LOS)"
                    } else {
                        "Current vs Memcpy hit parity diff"
                    }
                ));
            }
            for (si, cs) in c.slots.iter().enumerate() {
                let ms = m.slots.get(si);
                let ps = ph.and_then(|p| p.slots.get(si));
                let m_dxz = ms.map_or(0.0, |x| x.dxz);
                let m_dy = ms.map_or(0.0, |x| x.dy);
                let m_chunks = ms.map_or(0, |x| x.chunks);
                let p_dxz = ps.map_or(0.0, |x| x.dxz);
                let p_chunks = ps.map_or(0, |x| x.chunks);
                let mut notes = Vec::new();
                if cs.chunks == 0 || m_chunks == 0 {
                    notes.push("dead_chunks=0");
                }
                if (cs.dxz - m_dxz).abs() > 0.75 || (cs.dy - m_dy).abs() > 0.40 {
                    notes.push("cur_vs_memcpy_disp");
                }
                if (cs.dxz - p_dxz).abs() > 1.0 && p_chunks > 0 {
                    notes.push("cur_vs_py_disp");
                }
                if cs.created != ms.map_or(0, |x| x.created) {
                    notes.push("entity_create_diff");
                }
                if !notes.is_empty() {
                    md.push_str(&format!(
                        "| `{}` | `{}` | ch={} xz={:.2} dy={:.2} ent={} | ch={} xz={:.2} dy={:.2} ent={} | ch={} xz={:.2} | {} |\n",
                        h.id,
                        cs.slot,
                        cs.chunks,
                        cs.dxz,
                        cs.dy,
                        cs.created,
                        m_chunks,
                        m_dxz,
                        m_dy,
                        ms.map_or(0, |x| x.created),
                        p_chunks,
                        p_dxz,
                        notes.join(", ")
                    ));
                }
            }
        }
    }
    md
}
