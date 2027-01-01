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

fn active_controller_id(client: &GameClient) -> Option<u32> {
    client.telemetry.local_controller
}

fn barrier_belongs_to_player(b: &serde_json::Value, body: u32, controller: Option<u32>) -> bool {
    let owner = b["owner"].as_u64();
    let parent = b["parent_entity"].as_u64();
    parent == Some(u64::from(body))
        || owner == Some(u64::from(body))
        || controller.is_some_and(|c| owner == Some(u64::from(c)))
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

fn query_defense_events(debug_addr: SocketAddrV4) -> Vec<serde_json::Value> {
    room_snapshot(debug_addr)
        .and_then(|r| r["recent_defense_events"].as_array().cloned())
        .unwrap_or_default()
}

fn query_actor_val(debug_addr: SocketAddrV4, entity: u32) -> Option<serde_json::Value> {
    query_actors(debug_addr)
        .into_iter()
        .find(|a| a["entity"].as_u64() == Some(u64::from(entity)))
}

fn actor_pos(v: &serde_json::Value) -> [f32; 3] {
    let p = v["position"].as_array();
    match p {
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
        &format!("b2_{tag}_h"),
    )?;
    let mut guest = LobbyClient::login(
        endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        &format!("b2_{tag}_g"),
    )?;
    let room_key = host.create_custom_game(&format!("Batch2 {tag}"))?;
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
           info = {{ name = \"Batch2 2P Duel\", version = \"1.0\" }},\n\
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
    let lua = tmp.path().join(format!("b2_{tag}.lua"));
    write_duel_lua(&lua, sa, sb, grant_ult)?;
    let mut last_err = String::new();
    let mut connected = None;
    for attempt in 1..=3 {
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
                eprintln!("  [SETUP:{tag}] attempt {attempt}/3 spawn failed: {e}");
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
                let logs = server.recent_logs();
                let tail = if logs.len() > 20 {
                    &logs[logs.len() - 20..]
                } else {
                    &logs[..]
                };
                eprintln!(
                    "  [SETUP:{tag}] attempt {attempt}/3 start_2p_custom failed: {e}\n  [SERVER_LOGS:{tag}] {}",
                    tail.join("\n    ")
                );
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
            "spawn_duel {tag} failed to converge players: dist={d_pair:.2}m > {:.2}m (sa={sa:?}, sb={sb:?})",
            dist_m + 2.5
        ));
    }
    Ok((server, dbg, (hl, gl), host, guest, h_body, g_body, hp, gp))
}

pub fn run_live_barriers_and_absorbs_suite() -> Result<PathBuf, String> {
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

    // 1. B2-REIN-SHIELD-01
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, _g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "rein_sh",
            2001,
            6.0,
            crate::roster::hero_guid("reinhardt"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        let (yaw_g, pitch_g) = aim_angles(gp, [hp[0], hp[1] + 1.2, hp[2]]);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            25,
            (BTN_SECONDARY, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        let h_ctrl = active_controller_id(&host);
        let bars = query_barriers(dbg);
        let rein_bar = bars
            .iter()
            .find(|b| barrier_belongs_to_player(b, h_body, h_ctrl));
        let bar_id = rein_bar.and_then(|b| b["entity"].as_u64()).unwrap_or(0) as u32;
        let bone = rein_bar
            .and_then(|b| b["parent_bone"].as_u64())
            .unwrap_or(0);
        let bar_hp0 = rein_bar.and_then(|b| b["health"].as_f64()).unwrap_or(0.0);
        let h_hp0 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(500.0);
        // Check wire parent bone on owner & guest
        let wire_bone = host
            .telemetry
            .entities
            .get(&bar_id)
            .and_then(|e| e.movement.or(e.create_movement))
            .and_then(|m| m.parent)
            .map(|(_, b)| b)
            .unwrap_or(0);
        // Guest shoots center of shield
        pump_ticks_pair(
            &mut host,
            &mut guest,
            25,
            (BTN_SECONDARY, 0, 0, yaw_h, 0),
            (BTN_PRIMARY, 0, 0, yaw_g, pitch_g),
        )?;
        let bar_hp1 = query_barriers(dbg)
            .into_iter()
            .find(|b| b["entity"].as_u64() == Some(u64::from(bar_id)))
            .and_then(|b| b["health"].as_f64())
            .unwrap_or(bar_hp0);
        let h_hp1 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(h_hp0);
        let blocked = bar_hp0 > 0.0 && bar_hp1 < bar_hp0 && (h_hp0 - h_hp1).abs() < 1.0;
        let bone_ok = bone != 0 && wire_bone != 0;
        let pass = bar_id != 0 && bone_ok && blocked;
        let verdict = if !blocked {
            "LOGIC_FAIL"
        } else if !bone_ok {
            "WIRE_CONTRACT_FAIL"
        } else {
            "PASS"
        };
        let note = format!(
            "bar={bar_id:08x} bone={bone} wire_bone={wire_bone} bar_hp={bar_hp0:.0}->{bar_hp1:.0} rein_hp={h_hp0:.0}->{h_hp1:.0}"
        );
        eprintln!("[Batch2] B2-REIN-SHIELD-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-REIN-SHIELD-01",
            hero: "reinhardt",
            l1: format!("wire_bone={wire_bone}"),
            l2: format!("bar_hp={bar_hp0:.0}->{bar_hp1:.0} rein_hp={h_hp0:.0}->{h_hp1:.0}"),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 2. B2-REIN-KIT-01 (Fire Strike pierces enemy Rein shield + Earthshatter stunned unshielded)
    {
        let (server, dbg, _lob, mut host, mut guest, _h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "rein_kit",
            2002,
            6.0,
            crate::roster::hero_guid("reinhardt"),
            crate::roster::hero_guid("reinhardt"),
            true,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        let (yaw_g, _) = aim_angles(gp, hp);
        // Guest holds shield up
        pump_ticks_pair(
            &mut host,
            &mut guest,
            25,
            (0, 0, 0, yaw_h, 0),
            (BTN_SECONDARY, 0, 0, yaw_g, 0),
        )?;
        let g_hp0 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(500.0);
        // Host casts Fire Strike (E) -> should pierce shield and deal 100 dmg
        pump_ticks_pair(
            &mut host,
            &mut guest,
            5,
            (BTN_ABILITY2, 0, 0, yaw_h, 0),
            (BTN_SECONDARY, 0, 0, yaw_g, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            45,
            (0, 0, 0, yaw_h, 0),
            (BTN_SECONDARY, 0, 0, yaw_g, 0),
        )?;
        let g_hp1 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(g_hp0);
        let fs_pierced = g_hp0 - g_hp1 >= 90.0;
        // Host casts Earthshatter (Q) against shielded guest -> must be blocked
        pump_ticks_pair(
            &mut host,
            &mut guest,
            5,
            (BTN_ULTIMATE, 0, 0, yaw_h, 0),
            (BTN_SECONDARY, 0, 0, yaw_g, 0),
        )?;
        let mut shatter_stunned_shielded = false;
        for _ in 0..12 {
            pump_ticks_pair(
                &mut host,
                &mut guest,
                4,
                (0, 0, 0, yaw_h, 0),
                (BTN_SECONDARY, 0, 0, yaw_g, 0),
            )?;
            if query_actor_val(dbg, g_body).is_some_and(|a| a["stunned"].as_bool() == Some(true)) {
                shatter_stunned_shielded = true;
            }
        }
        let pass = fs_pierced && !shatter_stunned_shielded;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!(
            "fire_strike_dmg={:.1} pierced={fs_pierced} shatter_stunned_shielded={shatter_stunned_shielded}",
            g_hp0 - g_hp1
        );
        eprintln!("[Batch2] B2-REIN-KIT-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-REIN-KIT-01",
            hero: "reinhardt",
            l1: format!("guest_hp={g_hp1:.0}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 3. B2-BRIG-SHIELD-01 (250HP shield, bone != 0, blocks center shot)
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, _g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "brig_sh",
            2003,
            6.0,
            crate::roster::hero_guid("brigitte"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        let (yaw_g, pitch_g) = aim_angles(gp, [hp[0], hp[1] + 1.1, hp[2]]);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            25,
            (BTN_SECONDARY, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        let h_ctrl = active_controller_id(&host);
        let bar = query_barriers(dbg);
        let bar = bar
            .into_iter()
            .find(|b| barrier_belongs_to_player(b, h_body, h_ctrl));
        let bar_id = bar.as_ref().and_then(|b| b["entity"].as_u64()).unwrap_or(0) as u32;
        let bar_hp0 = bar
            .as_ref()
            .and_then(|b| b["health"].as_f64())
            .unwrap_or(0.0);
        let bone = bar
            .as_ref()
            .and_then(|b| b["parent_bone"].as_u64())
            .unwrap_or(0);
        let h_hp0 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(250.0);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            25,
            (BTN_SECONDARY, 0, 0, yaw_h, 0),
            (BTN_PRIMARY, 0, 0, yaw_g, pitch_g),
        )?;
        let bar_hp1 = query_barriers(dbg)
            .into_iter()
            .find(|b| b["entity"].as_u64() == Some(u64::from(bar_id)))
            .and_then(|b| b["health"].as_f64())
            .unwrap_or(bar_hp0);
        let h_hp1 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(h_hp0);
        let pass = bar_id != 0 && bone != 0 && bar_hp1 < bar_hp0 && (h_hp0 - h_hp1).abs() < 1.0;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!(
            "bar={bar_id:08x} bone={bone} bar_hp={bar_hp0:.0}->{bar_hp1:.0} brig_hp={h_hp0:.0}->{h_hp1:.0}"
        );
        eprintln!("[Batch2] B2-BRIG-SHIELD-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-BRIG-SHIELD-01",
            hero: "brigitte",
            l1: format!("bar={bar_id:08x}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 4. B2-WINSTON-DOME-01 (700HP sphere blocks enemy shots)
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, _g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "win_dome",
            2004,
            8.0,
            crate::roster::hero_guid("winston"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        let (yaw_g, pitch_g) = aim_angles(gp, [hp[0], hp[1] + 1.2, hp[2]]);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            5,
            (BTN_ABILITY2, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            20,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        let h_ctrl = active_controller_id(&host);
        let bar = query_barriers(dbg);
        let bar = bar
            .into_iter()
            .find(|b| barrier_belongs_to_player(b, h_body, h_ctrl));
        let bar_id = bar.as_ref().and_then(|b| b["entity"].as_u64()).unwrap_or(0) as u32;
        let bar_hp0 = bar
            .as_ref()
            .and_then(|b| b["health"].as_f64())
            .unwrap_or(0.0);
        let h_hp0 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(500.0);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            25,
            (0, 0, 0, yaw_h, 0),
            (BTN_PRIMARY, 0, 0, yaw_g, pitch_g),
        )?;
        let bar_hp1 = query_barriers(dbg)
            .into_iter()
            .find(|b| b["entity"].as_u64() == Some(u64::from(bar_id)))
            .and_then(|b| b["health"].as_f64())
            .unwrap_or(bar_hp0);
        let h_hp1 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(h_hp0);
        let pass = bar_id != 0 && bar_hp0 >= 650.0 && bar_hp1 < bar_hp0 && (h_hp0 - h_hp1) < 1.0;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!(
            "dome={bar_id:08x} hp={bar_hp0:.0}->{bar_hp1:.0} winston_hp={h_hp0:.0}->{h_hp1:.0}"
        );
        eprintln!("[Batch2] B2-WINSTON-DOME-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-WINSTON-DOME-01",
            hero: "winston",
            l1: format!("dome={bar_id:08x}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 5. B2-ORISA-BARRIER-01 (600HP barrier + Fortify 40% DR)
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, _g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "orisa",
            2005,
            8.0,
            crate::roster::hero_guid("orisa"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        let (yaw_g, pitch_g) = aim_angles(gp, [hp[0], hp[1] + 1.2, hp[2]]);
        // Deploy barrier E
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY2, 0, 0, yaw_h, 2000),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            100,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        let h_ctrl = active_controller_id(&host);
        let all_bars = query_barriers(dbg);
        let bar = all_bars
            .iter()
            .find(|b| barrier_belongs_to_player(b, h_body, h_ctrl))
            .cloned();
        if bar.is_none() {
            eprintln!(
                "[Batch2][diag] ORISA h_body={h_body:#x} h_ctrl={h_ctrl:?} all_bars={all_bars:?}"
            );
        }
        let bar_def = bar
            .as_ref()
            .and_then(|b| b["definition"].as_u64())
            .unwrap_or(0);
        let bar_hp0 = bar
            .as_ref()
            .and_then(|b| b["health"].as_f64())
            .unwrap_or(0.0);
        // Fortify LShift
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY1, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            10,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        let orisa_state = query_actor_val(dbg, h_body);
        let in_mult = orisa_state
            .as_ref()
            .and_then(|a| a["incoming_damage_mult"].as_f64())
            .unwrap_or(1.0);
        let cc_imm = orisa_state
            .as_ref()
            .and_then(|a| a["cc_immune"].as_bool())
            .unwrap_or(false);
        const ORISA_BARRIER_DEF: u64 = 0x0400_0000_0000_14A1;
        let def_ok = bar_def == ORISA_BARRIER_DEF;
        let pass = def_ok && bar_hp0 >= 550.0 && in_mult <= 0.65 && cc_imm;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!(
            "def=0x{bar_def:x} bar_hp={bar_hp0:.0} in_dmg_mult={in_mult:.2} cc_immune={cc_imm}"
        );
        eprintln!("[Batch2] B2-ORISA-BARRIER-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-ORISA-BARRIER-01",
            hero: "orisa",
            l1: format!("bar_hp={bar_hp0:.0}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 6. B2-SIGMA-BARRIER-01 (RMB barrier + LShift Kinetic Grasp absorbs shots)
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, _g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "sigma",
            2006,
            6.0,
            crate::roster::hero_guid("sigma"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        let (yaw_g, pitch_g) = aim_angles(gp, [hp[0], hp[1] + 1.2, hp[2]]);
        // Phase 1: Deploy Experimental Barrier (RMB) and verify barrier entity spawns.
        let barriers_before = query_barriers(dbg).len();
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_SECONDARY, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            8,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        let barrier_deployed = query_barriers(dbg).len() > barriers_before
            || query_barriers(dbg)
                .iter()
                .any(|b| barrier_belongs_to_player(b, h_body, active_controller_id(&host)));

        // Phase 2: Kinetic Grasp (LShift) absorbs incoming shots.
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY1, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            10,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        let grasp_deflect =
            query_actor_val(dbg, h_body).and_then(|a| a["deflect"].as_object().cloned());
        let grasp_absorb = grasp_deflect
            .as_ref()
            .is_some_and(|d| d.get("reflect").and_then(|v| v.as_bool()) == Some(false));
        let ev_before = query_defense_events(dbg).len();
        pump_ticks_pair(
            &mut host,
            &mut guest,
            30,
            (0, 0, 0, yaw_h, 0),
            (BTN_PRIMARY, 0, 0, yaw_g, pitch_g),
        )?;
        let g_ev = query_defense_events(dbg);
        let absorbed = g_ev
            .into_iter()
            .skip(ev_before)
            .any(|e| e["kind"].as_str() == Some("absorbed"));
        let pass = barrier_deployed && grasp_absorb && absorbed;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!(
            "barrier_deployed={barrier_deployed} grasp_absorb={grasp_absorb} absorbed_event={absorbed}"
        );
        eprintln!("[Batch2] B2-SIGMA-BARRIER-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-SIGMA-BARRIER-01",
            hero: "sigma",
            l1: format!("grasp={grasp_absorb}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 7. B2-SYM-WALL-01 (4000HP Photon Barrier stays stationary, not B.O.B.)
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "sym_wall",
            2007,
            10.0,
            crate::roster::hero_guid("symmetra"),
            crate::roster::hero_guid("soldier"),
            true,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        // Q enter placement, LMB confirm (aim downward at verified floor like B2-MEI-WALL-01)
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ULTIMATE, 0, 0, yaw_h, 2500),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            18,
            (0, 0, 0, yaw_h, 2500),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            6,
            (BTN_PRIMARY, 0, 0, yaw_h, 2500),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            30,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, 0, 0),
        )?;
        let h_ctrl = active_controller_id(&host);
        let all_bars = query_barriers(dbg);
        let w0 = all_bars
            .into_iter()
            .find(|b| barrier_belongs_to_player(b, h_body, h_ctrl));
        let p0 = w0.as_ref().map(actor_pos).unwrap_or([0.0; 3]);
        let hp0 = w0
            .as_ref()
            .and_then(|b| b["max_health"].as_f64())
            .unwrap_or(0.0);
        let g_hp0 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(200.0);
        // Wait 1.5s 鈥?Photon Barrier must NOT charge forward or shoot Soldier like B.O.B.
        pump_ticks_pair(
            &mut host,
            &mut guest,
            90,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, 0, 0),
        )?;
        let w1 = query_barriers(dbg)
            .into_iter()
            .find(|b| barrier_belongs_to_player(b, h_body, h_ctrl));
        let p1 = w1.as_ref().map(actor_pos).unwrap_or(p0);
        let g_hp1 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(g_hp0);
        let drift = dist_xz(p0, p1);
        let pass = w0.is_some() && hp0 >= 3500.0 && drift < 0.25 && (g_hp0 - g_hp1).abs() < 1.0;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!("max_hp={hp0:.0} drift={drift:.2} soldier_hp={g_hp0:.0}->{g_hp1:.0}");
        eprintln!("[Batch2] B2-SYM-WALL-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-SYM-WALL-01",
            hero: "symmetra",
            l1: format!("max_hp={hp0:.0}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 8. B2-MEI-WALL-01 (5x400HP pillars + Cryo-Freeze invulnerability)
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, _g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "mei",
            2008,
            8.0,
            crate::roster::hero_guid("mei"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        // E enter Ice Wall placement, LMB confirm
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY2, 0, 0, yaw_h, 2500),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            10,
            (0, 0, 0, yaw_h, 2500),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_PRIMARY, 0, 0, yaw_h, 2500),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            25,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, 0, 0),
        )?;
        let mei_bars = query_barriers(dbg);
        let h_ctrl = active_controller_id(&host);
        let pillars = mei_bars
            .into_iter()
            .filter(|b| {
                barrier_belongs_to_player(b, h_body, h_ctrl)
                    && b["solid_wall"].as_bool() == Some(true)
            })
            .count();
        // LShift Cryo-Freeze
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY1, 0, 0, yaw_h, 0),
            (0, 0, 0, 0, 0),
        )?;
        let mut invuln = false;
        for _ in 0..8 {
            pump_ticks_pair(
                &mut host,
                &mut guest,
                5,
                (0, 0, 0, yaw_h, 0),
                (0, 0, 0, 0, 0),
            )?;
            if query_actor_val(dbg, h_body)
                .and_then(|a| a["invulnerable"].as_bool())
                .unwrap_or(false)
            {
                invuln = true;
                break;
            }
        }
        let pass = pillars == 5 && invuln;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!("pillars={pillars} cryo_invuln={invuln}");
        eprintln!("[Batch2] B2-MEI-WALL-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-MEI-WALL-01",
            hero: "mei",
            l1: format!("pillars={pillars}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 9. B2-DVA-DM-01 (RMB Defense Matrix deletes enemy hitscan)
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, _g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "dva_dm",
            2009,
            6.0,
            crate::roster::hero_guid("dva"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        let (yaw_g, pitch_g) = aim_angles(gp, [hp[0], hp[1] + 1.2, hp[2]]);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            15,
            (BTN_SECONDARY, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        let h_hp0 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(600.0);
        let ev_before = query_defense_events(dbg).len();
        pump_ticks_pair(
            &mut host,
            &mut guest,
            30,
            (BTN_SECONDARY, 0, 0, yaw_h, 0),
            (BTN_PRIMARY, 0, 0, yaw_g, pitch_g),
        )?;
        let h_hp1 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(h_hp0);
        let absorbed = query_defense_events(dbg)
            .into_iter()
            .skip(ev_before)
            .any(|e| e["kind"].as_str() == Some("absorbed"));
        let pass = absorbed && (h_hp0 - h_hp1).abs() < 1.0;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!("absorbed={absorbed} dva_hp={h_hp0:.0}->{h_hp1:.0}");
        eprintln!("[Batch2] B2-DVA-DM-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-DVA-DM-01",
            hero: "dva",
            l1: format!("absorbed={absorbed}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 10. B2-GENJI-DEFLECT-01 (E reflects enemy hitscan back toward shooter)
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "genji_def",
            2010,
            6.0,
            crate::roster::hero_guid("genji"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, pitch_h) = aim_angles(hp, [gp[0], gp[1] + 1.2, gp[2]]);
        let (yaw_g, pitch_g) = aim_angles(gp, [hp[0], hp[1] + 1.2, hp[2]]);
        let h_hp0 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(200.0);
        let g_hp0 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(200.0);
        let ev_before = query_defense_events(dbg).len();
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY2, 0, 0, yaw_h, pitch_h),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            30,
            (0, 0, 0, yaw_h, pitch_h),
            (BTN_PRIMARY, 0, 0, yaw_g, pitch_g),
        )?;
        let h_hp1 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(h_hp0);
        let g_hp1 = query_actor_val(dbg, g_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(g_hp0);
        let deflected = query_defense_events(dbg)
            .into_iter()
            .skip(ev_before)
            .any(|e| e["kind"].as_str() == Some("deflected"));
        let pass = deflected && g_hp1 < g_hp0 && (h_hp0 - h_hp1).abs() < 1.0;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!(
            "deflected={deflected} genji_hp={h_hp0:.0}->{h_hp1:.0} soldier_hp={g_hp0:.0}->{g_hp1:.0}"
        );
        eprintln!("[Batch2] B2-GENJI-DEFLECT-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-GENJI-DEFLECT-01",
            hero: "genji",
            l1: format!("deflected={deflected}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // 11. B2-ZARYA-BUBBLE-01 (LShift self bubble 200HP blocks damage without bleeding HP)
    {
        let (server, dbg, _lob, mut host, mut guest, h_body, _g_body, hp, gp) = spawn_duel(
            &tmp,
            &runtime_dir,
            &lobby_schemas,
            &game_schemas,
            "zarya",
            2011,
            6.0,
            crate::roster::hero_guid("zarya"),
            crate::roster::hero_guid("soldier"),
            false,
        )?;
        let (yaw_h, _) = aim_angles(hp, gp);
        let (yaw_g, pitch_g) = aim_angles(gp, [hp[0], hp[1] + 1.2, hp[2]]);
        let h_hp0 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(400.0);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY1, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            8,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, pitch_g),
        )?;
        let h_ctrl = active_controller_id(&host);
        let bub = query_barriers(dbg)
            .into_iter()
            .find(|b| barrier_belongs_to_player(b, h_body, h_ctrl));
        let bub_hp0 = bub
            .as_ref()
            .and_then(|b| b["health"].as_f64())
            .unwrap_or(0.0);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            25,
            (0, 0, 0, yaw_h, 0),
            (BTN_PRIMARY, 0, 0, yaw_g, pitch_g),
        )?;
        let h_hp1 = query_actor_val(dbg, h_body)
            .and_then(|a| a["health"].as_f64())
            .unwrap_or(h_hp0);
        let bub_hp1 = query_barriers(dbg)
            .into_iter()
            .find(|b| barrier_belongs_to_player(b, h_body, h_ctrl))
            .and_then(|b| b["health"].as_f64())
            .unwrap_or(0.0);
        let pass = bub.is_some() && bub_hp0 >= 190.0 && bub_hp1 < bub_hp0 && (h_hp0 - h_hp1) < 1.0;
        let verdict = if pass { "PASS" } else { "LOGIC_FAIL" };
        let note = format!("bubble_hp={bub_hp0:.0}->{bub_hp1:.0} zarya_hp={h_hp0:.0}->{h_hp1:.0}");
        eprintln!("[Batch2] B2-ZARYA-BUBBLE-01: {verdict} {note}");
        results.push(CaseResult {
            id: "B2-ZARYA-BUBBLE-01",
            hero: "zarya",
            l1: format!("bubble_hp={bub_hp0:.0}->{bub_hp1:.0}"),
            l2: note.clone(),
            verdict,
            note,
            passed: pass,
        });
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    let _ = PR_OPEN_SPOT;
    results.retain(|r| crate::l3_client::case_enabled(r.id));
    let l3_map = crate::l3_client::run_batch2_l3_map();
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
        .join("CONFORMANCE_BARRIERS_AND_ABSORBS_REPORT.md");
    if let Some(parent) = report_path.parent() {
        let _ = (std::fs::create_dir_all(parent)).ok();
    }
    let passed = results.iter().filter(|r| r.passed).count();
    let total = results.len();
    let mut md = String::from(
        "# Batch 2 (灞忛殰銆佸疄蹇冨銆佸惛鏀朵笌鍙嶅脊鏈哄埗鏃? 鍥涘眰闂幆楠屾敹鎶ュ憡\n\n\
         - **Server**: `C:\\ORPHEUS\\target\\playtest\\orpheus.exe` (`--profile playtest --features \"inspector,lua-mods\"`)\n\
         - **Branch**: `feat/memcpy-unified`\n\
         - **Mode**: Current Rust Only (no MemcpyRust / PythonZxym); no visible game window.\n\n\
         | Case ID | Hero | L1 鍗忚 | L2 鎴块棿璋冭瘯蹇収 | L3 瀹炴満/3D | L4 缁堝 | 鏈€缁堢粨璁?| 璇佹嵁/澶囨敞 |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for (r, l3_txt) in results.iter().zip(l3_col.iter()) {
        md.push_str(&format!(
            "| `{}` | `{}` | {} | {} | {} | L1+L2+L3 | **{}** | {} |\n",
            r.id, r.hero, r.l1, r.l2, l3_txt, r.verdict, r.note
        ));
    }
    md.push_str(&format!("\n**Summary**: {passed}/{total} PASS\n"));
    if !crate::l3_client::has_case_filter() {
        fs::write(&report_path, &md).map_err(|e| format!("write report: {e}"))?;
        eprintln!("[Batch2] Report written to {}\n{md}", report_path.display());
    } else {
        eprintln!("[Batch2] Filtered run:\n{md}");
    }

    assert_eq!(
        passed, total,
        "Batch 2 closed-loop had failures: {passed}/{total}"
    );
    Ok(report_path)
}
