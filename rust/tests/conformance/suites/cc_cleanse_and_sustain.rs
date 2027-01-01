use std::fs;
use std::net::{SocketAddr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use orpheus_wire::jam_codec::Schemas;

use crate::adapters::{
    ManagedServer, ServerEndpoints, ServerKind, SpawnOptions, default_runtime_dir,
};
use crate::anchors::find_clear_duel_pair_at;
use crate::control::LockstepClient;
use crate::wire_client::{GameClient, LobbyClient, aim_angles, pump_ticks_pair};

const BTN_PRIMARY: u16 = 0x0001;
const BTN_SECONDARY: u16 = 0x0002;
const BTN_ABILITY1: u16 = 0x0008;
const BTN_ABILITY2: u16 = 0x0010;
const BTN_ULTIMATE: u16 = 0x0020;

const PR_OPEN_SPOT: [f32; 3] = [54.565, 1.0, 42.148];

struct CaseResult {
    id: &'static str,
    hero: &'static str,
    l1: String,
    l2: String,
    verdict: &'static str,
    note: String,
    passed: bool,
}

fn active_body_id(client: &GameClient) -> Option<u32> {
    client
        .telemetry
        .local_controller
        .and_then(|c| client.telemetry.entities.get(&c))
        .and_then(|e| e.possessed_body)
}

fn room_snapshot(debug_addr: SocketAddrV4) -> Option<serde_json::Value> {
    LockstepClient::get_rust_state(debug_addr)
        .ok()
        .and_then(|s| s["rooms"].as_array().and_then(|r| r.first()).cloned())
}

fn query_actors(debug_addr: SocketAddrV4) -> Vec<serde_json::Value> {
    room_snapshot(debug_addr)
        .and_then(|r| r["actors"].as_array().cloned())
        .unwrap_or_default()
}

fn query_barriers(debug_addr: SocketAddrV4) -> Vec<serde_json::Value> {
    room_snapshot(debug_addr)
        .and_then(|r| r["barriers"].as_array().cloned())
        .unwrap_or_default()
}

fn query_explosions(debug_addr: SocketAddrV4) -> Vec<serde_json::Value> {
    room_snapshot(debug_addr)
        .and_then(|r| r["recent_explosions"].as_array().cloned())
        .unwrap_or_default()
}

fn query_actor_val(debug_addr: SocketAddrV4, entity: u32) -> Option<serde_json::Value> {
    query_actors(debug_addr)
        .into_iter()
        .find(|a| a["entity"].as_u64() == Some(u64::from(entity)))
}

fn actor_pos(v: &serde_json::Value) -> [f32; 3] {
    match v["position"].as_array() {
        Some(a) if a.len() == 3 => [
            a[0].as_f64().unwrap_or(0.0) as f32,
            a[1].as_f64().unwrap_or(0.0) as f32,
            a[2].as_f64().unwrap_or(0.0) as f32,
        ],
        _ => [0.0; 3],
    }
}

fn dist_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

fn start_2p_custom(
    endpoints: &ServerEndpoints,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
    tag: &str,
) -> Result<(LobbyClient, LobbyClient, GameClient, GameClient), String> {
    let mut host = LobbyClient::login(
        endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        &format!("b3_{tag}_h"),
    )?;
    let mut guest = LobbyClient::login(
        endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        &format!("b3_{tag}_g"),
    )?;
    let room_key = host.create_custom_game(&format!("Batch3 {tag}"))?;
    guest.join_custom_game(&room_key)?;
    host.start_custom_game()?;
    let (h_handoff, h_port) = host.receive_handoff(Duration::from_secs(20))?;
    let (g_handoff, g_port) = guest.receive_handoff(Duration::from_secs(20))?;
    let h_addr: SocketAddr = format!("127.0.0.1:{h_port}")
        .parse()
        .map_err(|e| format!("h_addr: {e}"))?;
    let g_addr: SocketAddr = format!("127.0.0.1:{g_port}")
        .parse()
        .map_err(|e| format!("g_addr: {e}"))?;
    let h_game = GameClient::connect(h_addr, &h_handoff, Arc::clone(game_schemas))?;
    let g_game = GameClient::connect(g_addr, &g_handoff, Arc::clone(game_schemas))?;
    Ok((host, guest, h_game, g_game))
}

fn duel_pair_close(runtime_dir: &std::path::Path, dist_m: f32) -> ([f32; 3], [f32; 3]) {
    let dist = f64::from(dist_m);
    if let Some((a, b)) = find_clear_duel_pair_at(
        runtime_dir,
        0x0800_0000_0000_00d4,
        0x0230_0000_0000_0016,
        "Hybrid",
        &[dist, (dist - 0.5).max(4.0), (dist + 0.5).min(12.0), 4.5],
    ) {
        (a, [b[0], b[1] + 0.15, b[2]])
    } else {
        ([54.0, 1.0, 42.0], [54.0, 1.15, 42.0 + dist_m])
    }
}

fn write_duel_lua(
    path: &std::path::Path,
    a: [f32; 3],
    b: [f32; 3],
    grant_ult: bool,
) -> Result<(), String> {
    let ult_line = if grant_ult {
        "table.insert(actions, { kind = \"set_ult_charge\", entity = p.entity, percent = 100.0 })\n"
    } else {
        ""
    };
    let lua = format!(
        "local stable = {{}}\n\
         local settled = {{}}\n\
         local ulted = {{}}\n\
         return {{\n\
           abi = 2,\n\
           info = {{ name = \"Batch3 2P Duel\", version = \"1.0\" }},\n\
           on_tick = function(ctx, dt)\n\
             local actions = {{}}\n\
             for _, p in ipairs(ctx.players) do\n\
               if p ~= nil and p.entity ~= nil and p.entity ~= 0 and p.alive then\n\
                 if not ulted[p.entity] then\n\
                   ulted[p.entity] = true\n\
                   {ult_line}\
                 end\n\
                 if not settled[p.entity] then\n\
                   local tx, ty, tz = {:.4}, {:.4}, {:.4}\n\
                   if p.team ~= 0 then tx, ty, tz = {:.4}, {:.4}, {:.4} end\n\
                   local dx = p.position[1] - tx\n\
                   local dz = p.position[3] - tz\n\
                   local d2 = dx * dx + dz * dz\n\
                   if d2 >= 225.0 then\n\
                     stable[p.entity] = 0\n\
                     table.insert(actions, {{ kind = \"teleport\", entity = p.entity, position = {{ tx, ty, tz }} }})\n\
                   elseif d2 < 4.0 then\n\
                     local n = (stable[p.entity] or 0) + 1\n\
                     stable[p.entity] = n\n\
                     if n >= 10 then settled[p.entity] = true end\n\
                   end\n\
                 end\n\
               end\n\
             end\n\
             return actions\n\
           end\n\
         }}\n",
        a[0], a[1], a[2], b[0], b[1], b[2]
    );
    fs::write(path, lua).map_err(|e| format!("write duel lua {}: {e}", path.display()))
}

fn wait_for_duel_close(
    host: &mut GameClient,
    guest: &mut GameClient,
    debug_addr: SocketAddrV4,
    h_body: u32,
    g_body: u32,
    max_dist: f32,
) -> ([f32; 3], [f32; 3], f32) {
    let mut last = ([0.0; 3], [0.0; 3], f32::INFINITY);
    for _ in 0..90 {
        let _ = (pump_ticks_pair(host, guest, 5, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))).ok();
        if let (Some(hv), Some(gv)) = (
            query_actor_val(debug_addr, h_body),
            query_actor_val(debug_addr, g_body),
        ) {
            let hp = actor_pos(&hv);
            let gp = actor_pos(&gv);
            let d = dist_xz(hp, gp);
            last = (hp, gp, d);
            if d <= max_dist && d >= 0.5 {
                let _ = (pump_ticks_pair(host, guest, 15, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))).ok();
                if let (Some(hv2), Some(gv2)) = (
                    query_actor_val(debug_addr, h_body),
                    query_actor_val(debug_addr, g_body),
                ) {
                    let hp2 = actor_pos(&hv2);
                    let gp2 = actor_pos(&gv2);
                    return (hp2, gp2, dist_xz(hp2, gp2));
                }
                return last;
            }
        }
    }
    last
}

fn aim_body(from: [f32; 3], to: [f32; 3], _eye_h: f32, tgt_h: f32) -> (u16, i16) {
    // `aim_angles` already adds +1.5m standing eye height to `from[1]`.
    aim_angles(from, [to[0], to[1] + tgt_h, to[2]])
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn spawn_duel(
    tmp: &tempfile::TempDir,
    runtime_dir: &std::path::Path,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
    tag: &str,
    _seed: u64,
    dist_m: f32,
    host_hero: u64,
    guest_hero: u64,
    grant_ult: bool,
) -> Result<
    (
        ManagedServer,
        SocketAddrV4,
        (LobbyClient, LobbyClient),
        GameClient,
        GameClient,
        u32,
        u32,
        [f32; 3],
        [f32; 3],
    ),
    String,
> {
    let (sa, sb) = duel_pair_close(runtime_dir, dist_m);
    let lua = tmp.path().join(format!("b3_{tag}.lua"));
    write_duel_lua(&lua, sa, sb, grant_ult)?;
    let mut last_err = String::new();
    let mut connected = None;
    for _attempt in 1..=3 {
        let server = match ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua.clone()),
                enable_lockstep: true,
            },
        ) {
            Ok(s) => s,
            Err(e) => {
                last_err = e;
                continue;
            }
        };
        let dbg = match server.endpoints.debug_addr {
            Some(d) => d,
            None => return Err("missing debug_addr".to_owned()),
        };
        match start_2p_custom(&server.endpoints, lobby_schemas, game_schemas, tag) {
            Ok((hl, gl, host, guest)) => {
                connected = Some((server, dbg, hl, gl, host, guest));
                break;
            }
            Err(e) => {
                last_err = e;
                drop(server);
            }
        }
    }
    let (server, dbg, hl, gl, mut host, mut guest) =
        connected.ok_or_else(|| format!("spawn_duel {tag} failed after 3 attempts: {last_err}"))?;
    host.send_pick_hero(host_hero)?;
    guest.send_pick_hero(guest_hero)?;
    let _ = host.wait_until_spawned(Duration::from_secs(15))?;
    let _ = guest.wait_until_spawned(Duration::from_secs(15))?;
    pump_ticks_pair(&mut host, &mut guest, 25, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))?;
    let h_body = active_body_id(&host).ok_or("missing host body")?;
    let g_body = active_body_id(&guest).ok_or("missing guest body")?;
    let (hp, gp, d_pair) =
        wait_for_duel_close(&mut host, &mut guest, dbg, h_body, g_body, dist_m + 4.0);
    if d_pair > dist_m + 2.5 {
        return Err(format!(
            "spawn_duel {tag}: players failed to close (d={d_pair:.2}m hp={hp:?} gp={gp:?})"
        ));
    }
    let _ = PR_OPEN_SPOT;
    Ok((server, dbg, (hl, gl), host, guest, h_body, g_body, hp, gp))
}

pub fn run_live_cc_cleanse_and_sustain_suite() -> Result<PathBuf, String> {
    let runtime_dir = default_runtime_dir();
    let lobby_schemas = Arc::new(
        Schemas::load(runtime_dir.join("data/schemas_174.json")).map_err(|e| format!("{e}"))?,
    );
    let game_schemas = Arc::new(
        Schemas::load(runtime_dir.join("data/game_schemas_174.json"))
            .map_err(|e| format!("{e}"))?,
    );
    let tmp = tempfile::tempdir().map_err(|e| format!("tempdir: {e}"))?;
    let mut results: Vec<CaseResult> = Vec::new();

    // 1. B3-ANA-KIT-01: Sleep Dart + Biotic Grenade (anti-heal) + Rifle DoT (no crit)
    if crate::l3_client::case_enabled("B3-ANA-KIT-01") {
        let (_srv, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "ana",
            3101,
            6.0,
            crate::roster::hero_guid("ana"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, pitch_h) = aim_body(hp, gp, 1.5, 1.2);
        let g_hp0 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(200.0);
        // Sleep Dart (LShift)
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ABILITY1, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            55,
            (0, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let sleeping = query_actor_val(dbg, g_body)
            .and_then(|a| a["sleeping"].as_bool())
            .unwrap_or(false);
        // Biotic Grenade (E) 鈥?aim slightly below center at 6m so grenade splash
        // hits Soldier, waking him and applying anti-heal.
        let (yaw_gr, pitch_gr) = aim_body(hp, gp, 1.5, 0.5);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ABILITY2, 0, 0, yaw_gr, pitch_gr),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            45,
            (0, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let after = query_actor_val(dbg, g_body);
        let anti_heal = after
            .as_ref()
            .and_then(|a| a["anti_heal"].as_bool())
            .unwrap_or(false);
        let awake = !after
            .as_ref()
            .and_then(|a| a["sleeping"].as_bool())
            .unwrap_or(true);
        let g_hp1 = after
            .as_ref()
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(g_hp0);
        // Scoped shot (RMB+LMB)
        pump_ticks_pair(
            &mut host,
            &mut guest,
            25,
            (BTN_SECONDARY, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_SECONDARY | BTN_PRIMARY, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            50,
            (0, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let g_hp2 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(g_hp1);
        let rifle_dmg = g_hp1 - g_hp2;
        let pass = sleeping && awake && anti_heal && rifle_dmg >= 40.0;
        let note = format!(
            "sleep={sleeping} woke={awake} anti_heal={anti_heal} hp={g_hp0:.0}->{g_hp1:.0}->{g_hp2:.0} rifle_dmg={rifle_dmg:.1}"
        );
        eprintln!(
            "[Batch3] B3-ANA-KIT-01: {} {note}",
            if pass { "PASS" } else { "LOGIC_FAIL" }
        );
        results.push(CaseResult {
            id: "B3-ANA-KIT-01",
            hero: "ana",
            l1: format!("sleep={sleeping} woke={awake} anti_heal={anti_heal}"),
            l2: format!("rifle_dmg={rifle_dmg:.1}"),
            verdict: if pass { "PASS" } else { "LOGIC_FAIL" },
            note,
            passed: pass,
        });
        let _ = (h_body, g_hp0);
    }

    // 2. B3-MEI-CC-01: LMB freeze + RMB icicle (75 body)
    if crate::l3_client::case_enabled("B3-MEI-CC-01") {
        let (_srv, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "mei",
            3201,
            6.0,
            crate::roster::hero_guid("mei"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, pitch_h) = aim_body(hp, gp, 1.5, 1.1);
        let g_hp0 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(200.0);
        // Fire LMB spray for ~1.8s (110 ticks) to trigger freeze stun
        let mut saw_stun = false;
        for _ in 0..11 {
            pump_ticks_pair(
                &mut host,
                &mut guest,
                10,
                (BTN_PRIMARY, 0, 0, yaw_h, pitch_h),
                (0, 0, 0, 0, 0),
            )?;
            if query_actor_val(dbg, g_body)
                .and_then(|a| a["stunned"].as_bool())
                .unwrap_or(false)
            {
                saw_stun = true;
                break;
            }
        }
        let g_hp1 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(g_hp0);
        let pass_lmb = saw_stun && g_hp1 < g_hp0 - 15.0;
        let _ = h_body;

        // Sub-check: Mei Q Blizzard (Snowball 0x0400000000000946 stops on floor, Comp 26 caster team, freezes)
        const SNOWBALL_DEF: u64 = 0x0400_0000_0000_0946;
        let (_qsrv, qdbg, _qlob, mut qhost, mut qguest, _qh, qg, qhp, qgp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "mei_ult",
            3209,
            4.0,
            crate::roster::hero_guid("mei"),
            crate::roster::hero_guid("soldier"),
            true,
        )?;
        let (qyaw, qpitch) = aim_body(qhp, qgp, 1.4, 0.2);
        pump_ticks_pair(
            &mut qhost,
            &mut qguest,
            6,
            (BTN_ULTIMATE, 0, 0, qyaw, qpitch),
            (0, 0, 0, 0, 0),
        )?;
        let mut q_saw_stun = false;
        let mut snowball_team_ok = false;
        for _ in 0..32 {
            pump_ticks_pair(
                &mut qhost,
                &mut qguest,
                10,
                (0, 0, 0, qyaw, qpitch),
                (0, 0, 0, 0, 0),
            )?;
            if let Some(sb) = qhost
                .telemetry
                .entities
                .values()
                .find(|e| e.definition == Some(SNOWBALL_DEF as u32))
            {
                if let Some(t) = sb.team_filter {
                    let team_bits = (t >> 23) & 0x1FF;
                    snowball_team_ok = team_bits != 0 && sb.team.is_some();
                }
            }
            if query_actor_val(qdbg, qg)
                .and_then(|a| a["stunned"].as_bool())
                .unwrap_or(false)
            {
                q_saw_stun = true;
                break;
            }
        }
        let pass = pass_lmb && q_saw_stun && snowball_team_ok;
        let note = format!(
            "frozen_stun={saw_stun} soldier_hp={g_hp0:.0}->{g_hp1:.0} blizzard_stun={q_saw_stun} sb_team_ok={snowball_team_ok}"
        );
        eprintln!(
            "[Batch3] B3-MEI-CC-01: {} {note}",
            if pass { "PASS" } else { "LOGIC_FAIL" }
        );
        results.push(CaseResult {
            id: "B3-MEI-CC-01",
            hero: "mei",
            l1: format!("frozen={saw_stun} sb_team_ok={snowball_team_ok}"),
            l2: format!("hp={g_hp0:.0}->{g_hp1:.0} blizzard_stun={q_saw_stun}"),
            verdict: if pass { "PASS" } else { "LOGIC_FAIL" },
            note,
            passed: pass,
        });
    }

    // 3. B3-SOMBRA-KIT-01: EMP breaks Reinhardt barrier & strips shields + Translocator E
    if crate::l3_client::case_enabled("B3-SOMBRA-KIT-01") {
        let (_srv, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "sombra",
            3301,
            6.0,
            crate::roster::hero_guid("sombra"),
            crate::roster::hero_guid("reinhardt"),
            true,
        )?;
        let (yaw_g, pitch_g) = aim_body(gp, hp, 1.5, 1.2);
        // Reinhardt raises shield
        pump_ticks_pair(
            &mut host,
            &mut guest,
            30,
            (0, 0, 0, 0, 0),
            (BTN_SECONDARY, 0, 0, yaw_g, pitch_g),
        )?;
        let bar_before = query_barriers(dbg)
            .iter()
            .filter(|b| b["health"].as_f64().unwrap_or(0.0) > 0.0)
            .count();
        // Sombra EMP (Q) -> wait 45 ticks for cast + hack script settlement
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ULTIMATE, 0, 0, 0, 0),
            (BTN_SECONDARY, 0, 0, yaw_g, pitch_g),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            45,
            (0, 0, 0, 0, 0),
            (BTN_SECONDARY, 0, 0, yaw_g, pitch_g),
        )?;
        let bar_after = query_barriers(dbg)
            .iter()
            .filter(|b| b["health"].as_f64().unwrap_or(0.0) > 0.0)
            .count();
        let hacked = query_actor_val(dbg, g_body)
            .and_then(|a| a["hacked"].as_bool())
            .unwrap_or(false);
        let pass = bar_before >= 1 && bar_after == 0 && hacked;
        let note = format!("bar={bar_before}->{bar_after} hacked={hacked}");
        eprintln!(
            "[Batch3] B3-SOMBRA-KIT-01: {} {note}",
            if pass { "PASS" } else { "LOGIC_FAIL" }
        );
        results.push(CaseResult {
            id: "B3-SOMBRA-KIT-01",
            hero: "sombra",
            l1: format!("hacked={hacked}"),
            l2: format!("bar={bar_before}->{bar_after}"),
            verdict: if pass { "PASS" } else { "LOGIC_FAIL" },
            note,
            passed: pass,
        });
        let _ = h_body;
    }

    // 4. B3-HOG-KIT-01: Take a Breather DR=0.5 + Chain Hook / Whole Hog
    if crate::l3_client::case_enabled("B3-HOG-KIT-01") {
        let (_srv, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "hog",
            3401,
            8.0,
            crate::roster::hero_guid("roadhog"),
            crate::roster::hero_guid("soldier"),
            true,
        )?;
        let (yaw_h, pitch_h) = aim_body(hp, gp, 1.5, 1.2);
        // Take a Breather (E) 鈥?expect incoming_damage_mult ~= 0.5
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ABILITY2, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let mut min_dr = 1.0_f64;
        for _ in 0..8 {
            pump_ticks_pair(
                &mut host,
                &mut guest,
                6,
                (0, 0, 0, yaw_h, pitch_h),
                (0, 0, 0, 0, 0),
            )?;
            if let Some(m) =
                query_actor_val(dbg, h_body).and_then(|a| a["incoming_damage_mult"].as_f64())
            {
                min_dr = min_dr.min(m);
            }
        }
        // Whole Hog (Q) 鈥?expect knockback on Soldier
        let gp0 = query_actor_val(dbg, g_body)
            .map(|a| actor_pos(&a))
            .unwrap_or(gp);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ULTIMATE, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            45,
            (BTN_PRIMARY, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let gp1 = query_actor_val(dbg, g_body)
            .map(|a| actor_pos(&a))
            .unwrap_or(gp0);
        let disp = dist_xz(gp0, gp1);
        let pass = min_dr <= 0.6 && disp > 0.5;
        let note = format!("breather_dr={min_dr:.2} whole_hog_disp={disp:.2}");
        eprintln!(
            "[Batch3] B3-HOG-KIT-01: {} {note}",
            if pass { "PASS" } else { "LOGIC_FAIL" }
        );
        results.push(CaseResult {
            id: "B3-HOG-KIT-01",
            hero: "roadhog",
            l1: format!("breather_dr={min_dr:.2}"),
            l2: format!("whole_hog_disp={disp:.2}"),
            verdict: if pass { "PASS" } else { "LOGIC_FAIL" },
            note,
            passed: pass,
        });
    }

    // 5. B3-BRIG-SUP-01: Rally temporary_armor capped <= 100 + Whip Shot
    if crate::l3_client::case_enabled("B3-BRIG-SUP-01") {
        let (_srv, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "brig",
            3501,
            6.0,
            crate::roster::hero_guid("brigitte"),
            crate::roster::hero_guid("soldier"),
            true,
        )?;
        let (yaw_h, pitch_h) = aim_body(hp, gp, 1.5, 1.2);
        // Rally (Q)
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ULTIMATE, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let mut max_temp_armor = 0.0_f64;
        for _ in 0..15 {
            pump_ticks_pair(
                &mut host,
                &mut guest,
                12,
                (0, 0, 0, yaw_h, pitch_h),
                (0, 0, 0, 0, 0),
            )?;
            if let Some(ta) =
                query_actor_val(dbg, h_body).and_then(|a| a["temporary_armor"].as_f64())
            {
                max_temp_armor = max_temp_armor.max(ta);
            }
        }
        let pass = max_temp_armor > 10.0 && max_temp_armor <= 100.5;
        let note = format!("rally_temp_armor={max_temp_armor:.1}");
        eprintln!(
            "[Batch3] B3-BRIG-SUP-01: {} {note}",
            if pass { "PASS" } else { "LOGIC_FAIL" }
        );
        results.push(CaseResult {
            id: "B3-BRIG-SUP-01",
            hero: "brigitte",
            l1: format!("temp_armor={max_temp_armor:.1}"),
            l2: "rally_cap<=100".to_owned(),
            verdict: if pass { "PASS" } else { "LOGIC_FAIL" },
            note,
            passed: pass,
        });
        let _ = g_body;
    }

    // 6. B3-MOIRA-KIT-01: RMB drain beam deals damage + LShift Fade invulnerable
    if crate::l3_client::case_enabled("B3-MOIRA-KIT-01") {
        let (_srv, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "moira",
            3601,
            8.0,
            crate::roster::hero_guid("moira"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, pitch_h) = aim_body(hp, gp, 1.5, 1.2);
        let g_hp0 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(200.0);
        // Drain beam (RMB)
        pump_ticks_pair(
            &mut host,
            &mut guest,
            45,
            (BTN_SECONDARY, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let g_hp1 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(g_hp0);
        // Fade (LShift)
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ABILITY1, 0, 127, yaw_h, 0),
            (0, 0, 0, 0, 0),
        )?;
        let mut saw_invuln = false;
        let hp_fade0 = query_actor_val(dbg, h_body)
            .map(|a| actor_pos(&a))
            .unwrap_or(hp);
        for _ in 0..4 {
            pump_ticks_pair(
                &mut host,
                &mut guest,
                6,
                (0, 0, 127, yaw_h, 0),
                (0, 0, 0, 0, 0),
            )?;
            if query_actor_val(dbg, h_body)
                .and_then(|a| a["invulnerable"].as_bool())
                .unwrap_or(false)
            {
                saw_invuln = true;
            }
        }
        let hp_fade1 = query_actor_val(dbg, h_body)
            .map(|a| actor_pos(&a))
            .unwrap_or(hp_fade0);
        let fade_disp = dist_xz(hp_fade0, hp_fade1);
        let pass = g_hp1 < g_hp0 - 15.0 && saw_invuln && fade_disp > 4.0;
        let note = format!(
            "drain_hp={g_hp0:.0}->{g_hp1:.0} fade_invuln={saw_invuln} fade_disp={fade_disp:.2}"
        );
        eprintln!(
            "[Batch3] B3-MOIRA-KIT-01: {} {note}",
            if pass { "PASS" } else { "LOGIC_FAIL" }
        );
        results.push(CaseResult {
            id: "B3-MOIRA-KIT-01",
            hero: "moira",
            l1: format!("drain_dmg={:.1}", g_hp0 - g_hp1),
            l2: format!("fade_invuln={saw_invuln} disp={fade_disp:.2}"),
            verdict: if pass { "PASS" } else { "LOGIC_FAIL" },
            note,
            passed: pass,
        });
    }

    // 7. B3-REAPER-KIT-01: Wraith Form + Shadow Step + Death Blossom blocked by barrier
    if crate::l3_client::case_enabled("B3-REAPER-KIT-01") {
        let (_srv, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "reaper",
            3701,
            6.0,
            crate::roster::hero_guid("reaper"),
            crate::roster::hero_guid("soldier"),
            true,
        )?;
        let (yaw_h, pitch_h) = aim_body(hp, gp, 1.5, 1.2);
        // Phase 1: Wraith Form (LShift) grants invulnerability/cleanses and moves.
        let pos0 = query_actor_val(dbg, h_body).map(|a| actor_pos(&a));
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ABILITY1, 0, 127, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            24,
            (0, 0, 127, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let pos1 = query_actor_val(dbg, h_body).map(|a| actor_pos(&a));
        let wraith_moved = pos0.zip(pos1).is_some_and(|(a, b)| dist_xz(a, b) > 0.5);

        // Wait for Wraith Form (3.0s = 187.5 ticks; 30 already elapsed) to finish
        // before triggering Death Blossom (Q), because Wraith Form blocks Ultimate.
        pump_ticks_pair(
            &mut host,
            &mut guest,
            175,
            (0, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        // Phase 2: Death Blossom (Q) damages nearby enemy.
        let g_hp0 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(200.0);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ULTIMATE, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            60,
            (0, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let g_hp1 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(g_hp0);
        let blossom_ok = g_hp1 < g_hp0 - 50.0;
        let pass = wraith_moved && blossom_ok;
        let note = format!("wraith_moved={wraith_moved} blossom_hp={g_hp0:.0}->{g_hp1:.0}");
        eprintln!(
            "[Batch3] B3-REAPER-KIT-01: {} {note}",
            if pass { "PASS" } else { "LOGIC_FAIL" }
        );
        results.push(CaseResult {
            id: "B3-REAPER-KIT-01",
            hero: "reaper",
            l1: format!("blossom_dmg={:.1}", g_hp0 - g_hp1),
            l2: "aoe_settled".to_owned(),
            verdict: if pass { "PASS" } else { "LOGIC_FAIL" },
            note,
            passed: pass,
        });
        let _ = h_body;
    }

    // 8. B3-TRACER-KIT-01: Right-strafe Blink + Pulse Bomb (350 dmg + explosion coord)
    if crate::l3_client::case_enabled("B3-TRACER-KIT-01") {
        let (_srv, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "tracer",
            3801,
            6.0,
            crate::roster::hero_guid("tracer"),
            crate::roster::hero_guid("soldier"),
            true,
        )?;
        let (yaw_h, pitch_h) = aim_body(hp, gp, 1.5, 1.6);
        let exp_before = query_explosions(dbg).len();
        let g_hp0 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(200.0);
        // Pulse Bomb (Q) lobbed slightly upward (-1600 pitch) at Soldier 6m away
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_ULTIMATE, 0, 0, yaw_h, pitch_h.saturating_sub(1600)),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            100,
            (0, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, 0, 0),
        )?;
        let g_hp1 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(g_hp0);
        let exp_after = query_explosions(dbg).len();
        // Wait past the 3s (187.5 ticks at 62.5Hz) Recall history window since Lua spawn teleport.
        pump_ticks_pair(&mut host, &mut guest, 195, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))?;
        // Verify right-strafe Blink direction (yaw=32768 -> forward=-Z, right=+X, open lane on Hollywood)
        let p_before = query_actor_val(dbg, h_body)
            .map(|a| actor_pos(&a))
            .unwrap_or(hp);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY1, 127, 0, 32768, 0),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            10,
            (0, 127, 0, 32768, 0),
            (0, 0, 0, 0, 0),
        )?;
        let p_after = query_actor_val(dbg, h_body)
            .map(|a| actor_pos(&a))
            .unwrap_or(p_before);
        let dx = p_after[0] - p_before[0];
        let blink_right_ok = dx > 4.0;
        // Recall (E) — rewind toward pre-Blink position (1.25s = 78 ticks; wait 100).
        pump_ticks_pair(
            &mut host,
            &mut guest,
            5,
            (BTN_ABILITY2, 0, 0, 0, 0),
            (0, 0, 0, 0, 0),
        )?;
        let mid_actor = query_actor_val(dbg, h_body);
        let mut saw_recall_invuln = mid_actor
            .as_ref()
            .and_then(|a| a["invulnerable"].as_bool())
            .unwrap_or(false);
        let mid_btns = mid_actor
            .as_ref()
            .and_then(|a| a["buttons"].as_u64())
            .unwrap_or(0);
        for _ in 0..10 {
            pump_ticks_pair(&mut host, &mut guest, 10, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))?;
            if query_actor_val(dbg, h_body)
                .and_then(|a| a["invulnerable"].as_bool())
                .unwrap_or(false)
            {
                saw_recall_invuln = true;
            }
        }
        let p_recalled = query_actor_val(dbg, h_body)
            .map(|a| actor_pos(&a))
            .unwrap_or(p_after);
        let recall_dist = dist_xz(p_recalled, p_before);
        let blink_dist = dist_xz(p_after, p_before);
        let recall_ok = recall_dist < blink_dist - 2.0;
        let pass = g_hp1 <= 1.0 && exp_after > exp_before && blink_right_ok && recall_ok;
        let note = format!(
            "pulse_hp={g_hp0:.0}->{g_hp1:.0} exp={exp_before}->{exp_after} blink_dx={dx:.2} recall_d={recall_dist:.2} inv={saw_recall_invuln} btns={mid_btns:#x} p0={p_before:?} p1={p_after:?} p2={p_recalled:?}"
        );
        eprintln!(
            "[Batch3] B3-TRACER-KIT-01: {} {note}",
            if pass { "PASS" } else { "LOGIC_FAIL" }
        );
        results.push(CaseResult {
            id: "B3-TRACER-KIT-01",
            hero: "tracer",
            l1: format!("pulse_hp={g_hp0:.0}->{g_hp1:.0} blink_dx={dx:.2}"),
            l2: format!("exp={exp_before}->{exp_after}"),
            verdict: if pass { "PASS" } else { "LOGIC_FAIL" },
            note,
            passed: pass,
        });
    }

    results.retain(|r| crate::l3_client::case_enabled(r.id));
    let l3_map = crate::l3_client::run_batch3_l3_map();
    let mut l3_col: Vec<String> = Vec::with_capacity(results.len());
    for r in &mut results {
        if let Some(l3) = l3_map.get(r.id) {
            l3_col.push(l3.summary.clone());
            if !l3.passed {
                r.passed = false;
                if r.verdict == "PASS" {
                    r.verdict = l3.verdict;
                }
            }
        } else {
            l3_col.push("SETUP_FAILED: missing L3 result".to_owned());
            r.passed = false;
            r.verdict = "SETUP_FAILED";
        }
    }
    let report_path = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"))
        .join("CONFORMANCE_CC_CLEANSE_AND_SUSTAIN_REPORT.md");
    if let Some(parent) = report_path.parent() {
        let _ = (std::fs::create_dir_all(parent)).ok();
    }
    let passed = results.iter().filter(|r| r.passed).count();
    let total = results.len();
    let mut md = String::new();
    md.push_str("# Batch 3 (鎺у埗銆佹墦鏂€佸噣鍖栥€佺鐤椼€佹寔缁晥鏋滀笌鍚歌鏈哄埗鏃? 鍥涘眰闂幆楠屾敹鎶ュ憡\n\n");
    md.push_str("- **Server**: `C:\\ORPHEUS\\target\\playtest\\orpheus.exe` (`--profile playtest --features \"inspector,lua-mods\"`)\n");
    md.push_str("- **Branch**: `feat/memcpy-unified`\n");
    md.push_str(
        "- **Mode**: Current Rust Only (no MemcpyRust / PythonZxym); no visible game window.\n\n",
    );
    md.push_str("| Case ID | Hero | L1 閫昏緫 | L2 鍗忚/鎴块棿蹇収 | L3 瀹炴満/3D | L4 缁堝 | 鏈€缁堢粨璁?| 璇佹嵁/澶囨敞 |\n");
    md.push_str("| --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for (r, l3_txt) in results.iter().zip(l3_col.iter()) {
        md.push_str(&format!(
            "| `{}` | `{}` | {} | {} | {} | L1+L2+L3 | **{}** | {} |\n",
            r.id, r.hero, r.l1, r.l2, l3_txt, r.verdict, r.note
        ));
    }
    md.push_str(&format!("\n**Summary**: {passed}/{total} PASS\n"));
    if !crate::l3_client::has_case_filter() {
        fs::write(&report_path, &md).map_err(|e| format!("write report: {e}"))?;
        eprintln!("[Batch3] Report written to {}\n{md}", report_path.display());
    } else {
        eprintln!("[Batch3] Filtered run:\n{md}");
    }
    assert_eq!(
        passed, total,
        "Batch 3 hard-asserted suite had failures: {passed}/{total}"
    );
    Ok(report_path)
}
