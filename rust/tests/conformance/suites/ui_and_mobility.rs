use std::fs;
use std::net::{SocketAddr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use orpheus_wire::jam_codec::Schemas;

use crate::adapters::{
    ManagedServer, ServerEndpoints, ServerKind, SpawnOptions, default_runtime_dir,
};
use crate::anchors::find_clear_duel_pair;
use crate::control::LockstepClient;
use crate::p5_calibration::{read_room_explosions, read_room_pets};
use crate::s2_s3::{OPEN_SELECT_VAR, StateScriptWireDecoder};
use crate::wire_client::{GameClient, LobbyClient, aim_angles, pump_ticks_pair};

const BTN_PRIMARY: u16 = 0x0001;
const BTN_SECONDARY: u16 = 0x0002;
const BTN_ABILITY1: u16 = 0x0008;
const BTN_ABILITY2: u16 = 0x0010;
const BTN_ULTIMATE: u16 = 0x0020;

// Inside spawn room (used for open-ground abilities)
const PR_OPEN_SPOT: [f32; 3] = [54.565, 1.0, 42.148];
// Verified Practice Range anchor OUTSIDE all 3 spawn room trigger boxes and clear of bots
const PR_OUTSIDE_SPAWN: [f32; 3] = [40.0, 2.0, 18.0];
// Open 20m -X lane with both +Z and -Z clearance for Reinhardt Charge steering
const PR_REIN_STEER_SPOT: [f32; 3] = PR_OPEN_SPOT;

struct CaseResult {
    id: &'static str,
    l1: String,
    l2: String,
    l3: String,
    l4: String,
    passed: bool,
}

fn active_body_id(client: &GameClient) -> Option<u32> {
    client
        .telemetry
        .local_controller
        .and_then(|c| client.telemetry.entities.get(&c))
        .and_then(|e| e.possessed_body)
}

fn active_body_pos(client: &GameClient) -> Option<[f32; 3]> {
    active_body_id(client)
        .and_then(|id| client.telemetry.entities.get(&id))
        .and_then(|e| e.pos)
}

fn active_body_hp(client: &GameClient) -> Option<f32> {
    active_body_id(client)
        .and_then(|id| client.telemetry.entities.get(&id))
        .and_then(|e| e.total_health)
}

fn dist_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

fn query_actors(debug_addr: SocketAddrV4) -> Vec<serde_json::Value> {
    LockstepClient::get_rust_state(debug_addr)
        .ok()
        .and_then(|s| s["rooms"].as_array().cloned())
        .into_iter()
        .flatten()
        .flat_map(|r| r["actors"].as_array().cloned().unwrap_or_default())
        .collect()
}

fn query_actor_info(debug_addr: SocketAddrV4, entity: u32) -> Option<([f32; 3], f32, u8)> {
    for a in query_actors(debug_addr) {
        if a["entity"].as_u64() == Some(u64::from(entity)) {
            let p = a["position"].as_array()?;
            if p.len() == 3 {
                let pos = [
                    p[0].as_f64()? as f32,
                    p[1].as_f64()? as f32,
                    p[2].as_f64()? as f32,
                ];
                let hp = a["health"].as_f64().unwrap_or(200.0) as f32;
                let team = a["team"].as_u64().unwrap_or(0) as u8;
                return Some((pos, hp, team));
            }
        }
    }
    None
}

fn query_actor_pos(debug_addr: SocketAddrV4, entity: u32) -> Option<[f32; 3]> {
    query_actor_info(debug_addr, entity).map(|(p, _, _)| p)
}

fn query_actor_hp(debug_addr: SocketAddrV4, entity: u32) -> Option<f32> {
    query_actor_info(debug_addr, entity).map(|(_, h, _)| h)
}

fn query_pet_pos(debug_addr: SocketAddrV4, entity: u32) -> Option<[f32; 3]> {
    for pet in read_room_pets(debug_addr) {
        if pet["entity"].as_u64() == Some(u64::from(entity)) {
            let p = pet["position"].as_array()?;
            if p.len() == 3 {
                return Some([
                    p[0].as_f64()? as f32,
                    p[1].as_f64()? as f32,
                    p[2].as_f64()? as f32,
                ]);
            }
        }
    }
    None
}

fn connect_pr(
    endpoints: &ServerEndpoints,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
    tag: &str,
) -> Result<(LobbyClient, GameClient), String> {
    let mut lobby = LobbyClient::login(endpoints.lobby_addr, Arc::clone(lobby_schemas), tag)?;
    let (handoff, port) = lobby.request_practice_range()?;
    let game_addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|e| format!("game addr: {e}"))?;
    let game = GameClient::connect(game_addr, &handoff, Arc::clone(game_schemas))?;
    Ok((lobby, game))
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
        &format!("{tag}_h"),
    )?;
    let mut guest = LobbyClient::login(
        endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        &format!("{tag}_g"),
    )?;
    let room_key = host.create_custom_game(&format!("Batch1 {tag}"))?;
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

fn write_teleport_once_lua(
    path: &std::path::Path,
    target: [f32; 3],
    grant_ult: bool,
) -> Result<(), String> {
    let ult_line = if grant_ult {
        "table.insert(actions, { kind = \"set_ult_charge\", entity = p.entity, percent = 100.0 })\n"
    } else {
        ""
    };
    let lua = format!(
        "local done = {{}}\n\
         return {{\n\
           abi = 2,\n\
           info = {{ name = \"Batch1 Teleport\", version = \"1.0\" }},\n\
           on_tick = function(ctx, dt)\n\
             local actions = {{}}\n\
             for _, p in ipairs(ctx.players) do\n\
               if p ~= nil and p.entity ~= nil and p.entity ~= 0 and p.alive and not done[p.entity] then\n\
                 done[p.entity] = true\n\
                 table.insert(actions, {{ kind = \"teleport\", entity = p.entity, position = {{ {:.4}, {:.4}, {:.4} }} }})\n\
                 {ult_line}\
               end\n\
             end\n\
             return actions\n\
           end\n\
         }}\n",
        target[0], target[1], target[2]
    );
    fs::write(path, lua).map_err(|e| format!("write lua {}: {e}", path.display()))
}

fn write_duel_lua(path: &std::path::Path, a: [f32; 3], b: [f32; 3]) -> Result<(), String> {
    // Pull players out of spawn until they settle near their duel anchor for 10 ticks,
    // then stop teleporting so abilities like Reinhardt Charge can travel > 15m into walls.
    let lua = format!(
        "local stable = {{}}\n\
         local settled = {{}}\n\
         return {{\n\
           abi = 2,\n\
           info = {{ name = \"Batch1 2P Duel\", version = \"1.0\" }},\n\
           on_tick = function(ctx, dt)\n\
             local actions = {{}}\n\
             for _, p in ipairs(ctx.players) do\n\
               if p ~= nil and p.entity ~= nil and p.entity ~= 0 and p.alive and not settled[p.entity] then\n\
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
) -> ([f32; 3], [f32; 3], u8, u8, f32) {
    let mut last = ([0.0; 3], [0.0; 3], 0u8, 1u8, f32::INFINITY);
    for _ in 0..90 {
        let _ = (pump_ticks_pair(host, guest, 5, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))).ok();
        if let (Some((hp, _, ht)), Some((gp, _, gt))) = (
            query_actor_info(debug_addr, h_body),
            query_actor_info(debug_addr, g_body),
        ) {
            let d = dist_xz(hp, gp);
            last = (hp, gp, ht, gt, d);
            if d < max_dist {
                return last;
            }
        }
    }
    last
}

fn pick_hero_and_settle(client: &mut GameClient, hero_guid: u64) -> Result<u32, String> {
    client.send_pick_hero(hero_guid)?;
    let _ = client.wait_until_spawned(Duration::from_secs(15))?;
    client.pump_ticks(30, 0, 0, 0, 0, 0)?;
    active_body_id(client).ok_or_else(|| "missing active body after hero pick".to_owned())
}

fn apply_controller_chunks(
    decoder: &mut StateScriptWireDecoder,
    client: &GameClient,
    graph_store: &orpheus::script_graph::GraphStore,
) -> (usize, usize) {
    let Some(ctrl) = client.telemetry.local_controller else {
        return (0, 0);
    };
    let mut ok = 0usize;
    let mut err = 0usize;
    for chunk in &client.telemetry.controller_scripts {
        if chunk.entity != ctrl {
            continue;
        }
        match decoder.apply_chunk(chunk, |g| {
            graph_store.graph(g).map(|gr| gr.header.states_bits)
        }) {
            Ok(()) => ok += 1,
            Err(e) => {
                err += 1;
                eprintln!(
                    "[Batch1] apply_chunk err tick={} first={} span={} err={e}",
                    chunk.tick, chunk.first, chunk.span
                );
            }
        }
    }
    (ok, err)
}

fn duel_pair_close(runtime_dir: &std::path::Path, dist_m: f32) -> ([f32; 3], [f32; 3]) {
    if let Some((a, b)) = find_clear_duel_pair(
        runtime_dir,
        0x0800_0000_0000_00d4,
        0x0230_0000_0000_0016,
        "Hybrid",
    ) {
        let dx = b[0] - a[0];
        let dz = b[2] - a[2];
        let len = dx.hypot(dz).max(0.001);
        let b_close = [a[0] + dx / len * dist_m, a[1], a[2] + dz / len * dist_m];
        (a, b_close)
    } else {
        ([54.0, 1.0, 42.0], [54.0, 1.0, 42.0 + dist_m])
    }
}

pub fn run_live_ui_and_mobility_suite() -> Result<PathBuf, String> {
    let runtime_dir = default_runtime_dir();
    let lobby_schemas = Arc::new(
        Schemas::load(runtime_dir.join("data/schemas_174.json")).map_err(|e| format!("{e}"))?,
    );
    let game_schemas = Arc::new(
        Schemas::load(runtime_dir.join("data/game_schemas_174.json"))
            .map_err(|e| format!("{e}"))?,
    );
    let graph_store =
        orpheus::script_graph::GraphStore::load(runtime_dir.join("data/game_graphs_174.json.gz"))
            .map_err(|e| format!("load graph store: {e}"))?;

    let mut results: Vec<CaseResult> = Vec::new();
    let tmp = tempfile::TempDir::new().map_err(|e| format!("tempdir: {e}"))?;

    // ------------------------------------------------------------------
    // Case 1: B1-UI-HSEL-01 (H-key OUTSIDE spawn room binds OPEN_SELECT=false)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-UI-HSEL-01") {
        let lua_path = tmp.path().join("b1_hsel.lua");
        write_teleport_once_lua(&lua_path, PR_OUTSIDE_SPAWN, false)?;
        let server = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua_path),
                enable_lockstep: true,
            },
        )?;
        let debug_addr = server.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_lobby, mut client) =
            connect_pr(&server.endpoints, &lobby_schemas, &game_schemas, "b1_hsel")?;
        let body = pick_hero_and_settle(&mut client, crate::roster::hero_guid("soldier"))?;
        // Close the initial spawn-room picker just like clicking "Select" in retail
        client.send_open_or_close_hero_select(false)?;
        client.pump_ticks(30, 0, 0, 0, 0, 0)?;
        let pos = query_actor_pos(debug_addr, body).unwrap_or([0.0; 3]);

        let mut decoder = StateScriptWireDecoder::default();
        let (base_ok, base_err) = apply_controller_chunks(&mut decoder, &client, &graph_store);
        client.send_open_or_close_hero_select(true)?;
        client.pump_ticks(20, 0, 0, 0, 0, 0)?;
        let (post_ok, post_err) = apply_controller_chunks(&mut decoder, &client, &graph_store);
        let open_val = decoder.bool_var(OPEN_SELECT_VAR);
        let bound = decoder.has_binding(OPEN_SELECT_VAR);
        let pass = open_val == Some(false) && bound;
        eprintln!(
            "[Batch1] B1-UI-HSEL-01: pass={pass} pos={pos:?} base={base_ok}(err={base_err}) post={post_ok}(err={post_err}) open={open_val:?} bound={bound}"
        );
        results.push(CaseResult {
            id: "B1-UI-HSEL-01",
            l1: format!(
                "base={base_ok}/{base_err} post={post_ok}/{post_err} open_select={open_val:?} bound={bound}"
            ),
            l2: format!("body={body:#x} pos={pos:?}"),
            l3: "N/A (wire-only)".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
        client.disconnect();
        drop(server);
    }

    // ------------------------------------------------------------------
    // Case 2: B1-DF-SLAM-GND-01 (Doomfist grounded E on flat Practice Range)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-DF-SLAM-GND-01") {
        let lua_path = tmp.path().join("b1_df_slam.lua");
        write_teleport_once_lua(&lua_path, PR_OPEN_SPOT, false)?;
        let server = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua_path),
                enable_lockstep: true,
            },
        )?;
        let debug_addr = server.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_lobby, mut client) = connect_pr(
            &server.endpoints,
            &lobby_schemas,
            &game_schemas,
            "b1_df_slam",
        )?;
        let body = pick_hero_and_settle(&mut client, crate::roster::hero_guid("doomfist"))?;
        let start = query_actor_pos(debug_addr, body).unwrap_or(PR_OPEN_SPOT);
        client.pump_ticks(6, BTN_ABILITY2, 0, 0, 0, 0)?;
        let mut peak_y = start[1];
        for _ in 0..80 {
            client.pump_ticks(1, 0, 0, 0, 0, 0)?;
            if let Some(p) = query_actor_pos(debug_addr, body) {
                peak_y = peak_y.max(p[1]);
            }
        }
        let end = query_actor_pos(debug_addr, body).unwrap_or(start);
        let disp_xz = dist_xz(start, end);
        let landed = (end[1] - start[1]).abs() < 1.5 && end[1] > -5.0;
        let pass = disp_xz > 1.0 && landed && end.iter().all(|v| v.is_finite());
        eprintln!(
            "[Batch1] B1-DF-SLAM-GND-01: pass={pass} start={start:?} peak_y={peak_y:.2} end={end:?} disp_xz={disp_xz:.2}"
        );
        results.push(CaseResult {
            id: "B1-DF-SLAM-GND-01",
            l1: format!("wire_pos={:?}", active_body_pos(&client)),
            l2: format!("start={start:?} peak_y={peak_y:.2} end={end:?} disp_xz={disp_xz:.2}"),
            l3: "N/A".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
        client.disconnect();
        drop(server);
    }

    // ------------------------------------------------------------------
    // Case 3: B1-DF-PUNCH-KB-01 (2P Doomfist charged RMB hits & knocks back Soldier)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-DF-PUNCH-KB-01") {
        let (sa, sb) = duel_pair_close(&runtime_dir, 4.5);
        let lua_path = tmp.path().join("b1_df_punch.lua");
        write_duel_lua(&lua_path, sa, sb)?;
        let server = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua_path),
                enable_lockstep: true,
            },
        )?;
        let debug_addr = server.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_hl, _gl, mut host, mut guest) =
            start_2p_custom(&server.endpoints, &lobby_schemas, &game_schemas, "df_kb")?;
        host.send_pick_hero(crate::roster::hero_guid("doomfist"))?;
        guest.send_pick_hero(crate::roster::hero_guid("soldier"))?;
        let _ = host.wait_until_spawned(Duration::from_secs(15))?;
        let _ = guest.wait_until_spawned(Duration::from_secs(15))?;
        pump_ticks_pair(&mut host, &mut guest, 25, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))?;

        let h_body = active_body_id(&host).ok_or("missing host body")?;
        let g_body = active_body_id(&guest).ok_or("missing guest body")?;
        let (h_pos, g_start, h_team, g_team, d_pair) =
            wait_for_duel_close(&mut host, &mut guest, debug_addr, h_body, g_body, 8.0);
        let g_hp0 = query_actor_hp(debug_addr, g_body).unwrap_or(200.0);
        // aim_angles already adds +1.5m eye height to from[1]
        let (yaw, pitch) = aim_angles(h_pos, [g_start[0], g_start[1] + 1.0, g_start[2]]);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            35,
            (BTN_SECONDARY, 0, 0, yaw, pitch),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            50,
            (0, 0, 0, yaw, pitch),
            (0, 0, 0, 0, 0),
        )?;
        let h_end = query_actor_pos(debug_addr, h_body).unwrap_or(h_pos);
        let g_end = query_actor_pos(debug_addr, g_body).unwrap_or(g_start);
        let g_hp1 = query_actor_hp(debug_addr, g_body).unwrap_or(g_hp0);
        let disp = dist_xz(g_start, g_end);
        let dmg = g_hp0 - g_hp1;
        let pass = dmg > 0.0 && disp > 0.5;
        eprintln!(
            "[Batch1] B1-DF-PUNCH-KB-01: pass={pass} teams=({h_team},{g_team}) dist={d_pair:.2} dmg={dmg:.1} disp_xz={disp:.2} atk={h_pos:?}->{h_end:?} vic={g_start:?}->{g_end:?}"
        );
        results.push(CaseResult {
            id: "B1-DF-PUNCH-KB-01",
            l1: format!("guest_wire_hp={:?}", active_body_hp(&guest)),
            l2: format!(
                "teams=({h_team},{g_team}) dist={d_pair:.2} hp={g_hp0:.1}->{g_hp1:.1} (dmg={dmg:.1}) disp_xz={disp:.2}"
            ),
            l3: "N/A".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
        if !pass {
            for line in server.recent_logs() {
                eprintln!("  [LOG:DF-PUNCH] {line}");
            }
        }
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // ------------------------------------------------------------------
    // Case 4: B1-REIN-PIN-01 (Reinhardt Charge A vs D steering + 2P pin/carry)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-REIN-PIN-01") {
        let yaw_init = 49_152u16; // -X into open courtyard; lateral deviation is Z
        let run_steer = |move_x: i8, _seed: u64, tag: &str| -> Result<(f32, f32), String> {
            let lua_steer = tmp.path().join(format!("b1_rein_{tag}.lua"));
            write_teleport_once_lua(&lua_steer, PR_REIN_STEER_SPOT, false)?;
            let srv = ManagedServer::spawn_with_options(
                ServerKind::CurrentRust,
                &runtime_dir,
                &SpawnOptions {
                    mod_script: Some(lua_steer),
                    enable_lockstep: true,
                },
            )?;
            let dbg = srv.endpoints.debug_addr.ok_or("missing debug_addr")?;
            let (_l, mut c) = connect_pr(&srv.endpoints, &lobby_schemas, &game_schemas, tag)?;
            let body = pick_hero_and_settle(&mut c, crate::roster::hero_guid("reinhardt"))?;
            let start = query_actor_pos(dbg, body).unwrap_or(PR_REIN_STEER_SPOT);
            c.pump_ticks(4, BTN_ABILITY1, 0, 0, yaw_init, 0)?;
            c.pump_ticks(95, 0, move_x, 0, yaw_init, 0)?;
            let end = query_actor_pos(dbg, body).unwrap_or(start);
            let disp = dist_xz(start, end);
            let dz = end[2] - start[2];
            c.disconnect();
            drop(srv);
            Ok((disp, dz))
        };
        let (disp_a, dz_a) = run_steer(-127, 1004, "rein_a")?;
        let (disp_d, dz_d) = run_steer(127, 1008, "rein_d")?;
        let steered =
            disp_a > 5.0 && disp_d > 5.0 && (dz_a - dz_d).abs() > 0.5 && (dz_a * dz_d) < 0.0;

        // 4b: 2P Pin/Carry vs Soldier 4.5m straight ahead
        let (sa, sb) = duel_pair_close(&runtime_dir, 4.5);
        let lua_pin = tmp.path().join("b1_rein_pin.lua");
        write_duel_lua(&lua_pin, sa, sb)?;
        let server_p = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua_pin),
                enable_lockstep: true,
            },
        )?;
        let dbg_p = server_p.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_hl, _gl, mut host, mut guest) =
            start_2p_custom(&server_p.endpoints, &lobby_schemas, &game_schemas, "rein_p")?;
        host.send_pick_hero(crate::roster::hero_guid("reinhardt"))?;
        guest.send_pick_hero(crate::roster::hero_guid("soldier"))?;
        let _ = host.wait_until_spawned(Duration::from_secs(15))?;
        let _ = guest.wait_until_spawned(Duration::from_secs(15))?;
        pump_ticks_pair(&mut host, &mut guest, 25, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))?;
        let h_body = active_body_id(&host).ok_or("missing rein body")?;
        let g_body = active_body_id(&guest).ok_or("missing target body")?;
        let (h_pos, g_start, h_team, g_team, d_pair) =
            wait_for_duel_close(&mut host, &mut guest, dbg_p, h_body, g_body, 8.0);
        let g_hp0 = query_actor_hp(dbg_p, g_body).unwrap_or(200.0);
        let (yaw, pitch) = aim_angles(h_pos, [g_start[0], g_start[1] + 1.0, g_start[2]]);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY1, 0, 0, yaw, pitch),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            200,
            (0, 0, 0, yaw, pitch),
            (0, 0, 0, 0, 0),
        )?;
        let g_end = query_actor_pos(dbg_p, g_body).unwrap_or(g_start);
        let g_hp1 = query_actor_hp(dbg_p, g_body).unwrap_or(g_hp0);
        let g_disp = dist_xz(g_start, g_end);
        let dmg = g_hp0 - g_hp1;
        let pinned = g_disp > 1.5 && dmg >= 40.0;
        let pass = steered && pinned;
        eprintln!(
            "[Batch1] B1-REIN-PIN-01: pass={pass} steer=(disp_a={disp_a:.2} dz_a={dz_a:.2} disp_d={disp_d:.2} dz_d={dz_d:.2} ok={steered}) teams=({h_team},{g_team}) dist={d_pair:.2} pin=(dmg={dmg:.1} disp={g_disp:.2} ok={pinned})"
        );
        results.push(CaseResult {
            id: "B1-REIN-PIN-01",
            l1: format!("guest_wire_hp={:?}", active_body_hp(&guest)),
            l2: format!(
                "A(disp={disp_a:.2},dz={dz_a:.2}) D(disp={disp_d:.2},dz={dz_d:.2}) ok={steered}; teams=({h_team},{g_team}) dist={d_pair:.2} pin_dmg={dmg:.1} disp={g_disp:.2} ok={pinned}"
            ),
            l3: "N/A".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
        if !pinned {
            for line in server_p.recent_logs() {
                eprintln!("  [LOG:REIN-PIN] {line}");
            }
        }
        host.disconnect();
        guest.disconnect();
        drop(server_p);
    }

    // ------------------------------------------------------------------
    // Cases 5 & 8: Junkrat Frag + RIP-Tire (with 100% ult granted via Lua)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-JUNK-FRAG-01")
        || crate::l3_client::case_enabled("B1-JUNK-TIRE-01")
    {
        let lua_path = tmp.path().join("b1_junk.lua");
        write_teleport_once_lua(&lua_path, PR_OPEN_SPOT, true)?;
        let server = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua_path),
                enable_lockstep: true,
            },
        )?;
        let debug_addr = server.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_lobby, mut client) =
            connect_pr(&server.endpoints, &lobby_schemas, &game_schemas, "b1_junk")?;
        let body = pick_hero_and_settle(&mut client, crate::roster::hero_guid("junkrat"))?;

        // Case 5 (part A): solo explosion check 鈥?run Case 8 (RIP-Tire) back-to-back
        // before spawning the 2P splash room so the solo client never hits SILENCE_TIME (10s)!
        let exp_before = read_room_explosions(debug_addr).len();
        client.telemetry.clear_events();
        client.pump_ticks(3, BTN_PRIMARY, 0, 0, 0, 3000)?;
        client.pump_ticks(130, 0, 0, 0, 0, 3000)?;
        let exp_after = read_room_explosions(debug_addr).len();
        let world_releases = client
            .telemetry
            .projectile_releases
            .iter()
            .filter(|r| !r.is_hidden_position())
            .count();
        let total_releases = client.telemetry.projectile_releases.len();

        // Case 8: B1-JUNK-TIRE-01 (drive -X down open lane for 160 ticks past 1.6s arming, then LMB + 110 ticks)
        let tire_pos0 = query_actor_pos(debug_addr, body).unwrap_or(PR_OPEN_SPOT);
        let pets_q0 = read_room_pets(debug_addr).len();
        client.pump_ticks(6, BTN_ULTIMATE, 0, 0, 49_152, 0)?;
        let mut saw_switch = false;
        let mut tire_entity: Option<u32> = None;
        for _ in 0..16 {
            client.pump_ticks(5, 0, 0, 0, 49_152, 0)?;
            if let Some(cur) = active_body_id(&client) {
                if cur != body {
                    saw_switch = true;
                    tire_entity = Some(cur);
                    break;
                }
            }
        }
        let mut min_tire_y = f32::INFINITY;
        let mut first_tire_pos: Option<[f32; 3]> = None;
        let mut last_tire_pos: Option<[f32; 3]> = None;
        if saw_switch {
            // Drive forward (-X open lane) 160 ticks (8 chunks of 20) 鈥?past 563:73 (1.4s) + 563:25 (0.2s)
            for _ in 0..8 {
                client.pump_ticks(20, 0, 0, 127, 49_152, 0)?;
                if let Some(te) = tire_entity {
                    if let Some(p) = query_pet_pos(debug_addr, te) {
                        min_tire_y = min_tire_y.min(p[1]);
                        first_tire_pos.get_or_insert(p);
                        last_tire_pos = Some(p);
                    }
                }
            }
        }
        client.pump_ticks(6, BTN_PRIMARY, 0, 0, 49_152, 0)?;
        client.pump_ticks(110, 0, 0, 0, 49_152, 0)?;
        let after_body = active_body_id(&client);
        let pets_q1 = read_room_pets(debug_addr).len();
        let tire_disp = match (first_tire_pos, last_tire_pos) {
            (Some(a), Some(b)) => dist_xz(a, b),
            _ => 0.0,
        };
        let floor_ok = min_tire_y.is_finite() && min_tire_y >= tire_pos0[1] - 1.0;
        let returned = saw_switch && after_body == Some(body);
        let pass_tire = saw_switch && floor_ok && tire_disp > 1.0 && returned;
        eprintln!(
            "[Batch1] B1-JUNK-TIRE-01: pass={pass_tire} switch={saw_switch} floor_ok={floor_ok} min_y={min_tire_y:.2} base_y={:.2} disp={tire_disp:.2} returned={returned} after_body={after_body:?} orig={body:#x} pets={pets_q0}->{pets_q1}",
            tire_pos0[1]
        );
        if !pass_tire {
            for line in server
                .recent_logs()
                .into_iter()
                .filter(|l| !l.contains("temporary control initial projection skipped"))
                .take(40)
            {
                eprintln!("  [LOG:JUNK-TIRE] {line}");
            }
        }
        client.disconnect();
        drop(server);

        // Case 5 (part B): 2P PURE indirect explosion splash damage check (aim 1.5m laterally off target
        // on the floor so a 120 direct body hit cannot mask broken splash damage!)
        let (
            splash_dmg,
            splash_hp0,
            splash_hp1,
            splash_teams,
            splash_dist,
            exp_2p_before,
            exp_2p_after,
        ) = {
            let (pos_a, pos_b) = crate::anchors::find_clear_duel_pair_at(
                &runtime_dir,
                0x0800_0000_0000_00d4,
                0x0230_0000_0000_0016,
                "Hybrid",
                &[10.5, 10.0, 9.5, 9.0, 8.5],
            )
            .unwrap_or_else(|| duel_pair_close(&runtime_dir, 4.5));
            let s_lua = tmp.path().join("b1_junk_frag_splash.lua");
            write_duel_lua(&s_lua, pos_a, pos_b)?;
            let s_srv = ManagedServer::spawn_with_options(
                ServerKind::CurrentRust,
                &runtime_dir,
                &SpawnOptions {
                    mod_script: Some(s_lua),
                    enable_lockstep: true,
                },
            )?;
            let s_dbg = s_srv.endpoints.debug_addr.ok_or("missing debug_addr")?;
            let (_hl, _gl, mut host, mut guest) = start_2p_custom(
                &s_srv.endpoints,
                &lobby_schemas,
                &game_schemas,
                "frag_splash",
            )?;
            host.send_pick_hero(crate::roster::hero_guid("junkrat"))?;
            guest.send_pick_hero(crate::roster::hero_guid("soldier"))?;
            let _ = host.wait_until_spawned(Duration::from_secs(15))?;
            let _ = guest.wait_until_spawned(Duration::from_secs(15))?;
            pump_ticks_pair(&mut host, &mut guest, 25, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))?;
            let h_body = active_body_id(&host).ok_or("missing junk splash body")?;
            let g_body = active_body_id(&guest).ok_or("missing soldier splash body")?;
            let (h_pos, g_pos, h_team, g_team, d_pair) =
                wait_for_duel_close(&mut host, &mut guest, s_dbg, h_body, g_body, 12.0);
            let hp0 = query_actor_hp(s_dbg, g_body).unwrap_or(200.0);
            let exp_2p_0 = read_room_explosions(s_dbg).len();
            let dx = g_pos[0] - h_pos[0];
            let dz = g_pos[2] - h_pos[2];
            let len = dx.hypot(dz).max(0.001);
            let (ux, uz) = (dx / len, dz / len);
            let aim_pt = [g_pos[0] + (-uz) * 1.1, g_pos[1], g_pos[2] + ux * 1.1];
            let (yaw_h, _pitch_flat) = aim_angles([h_pos[0], h_pos[1] + 1.4, h_pos[2]], aim_pt);
            // At ~10.5m, aiming ~+22掳 down bounces low and detonates at ~11.0m
            // (measured from h_pos), within Soldier's 2.0m blast radius without hitting directly.
            let pitch_h = ((22.0_f64 / 180.0) * 32768.0).round() as i16;
            host.pump_ticks(4, BTN_PRIMARY, 0, 0, yaw_h, pitch_h)?;
            pump_ticks_pair(
                &mut host,
                &mut guest,
                120,
                (0, 0, 0, yaw_h, pitch_h),
                (0, 0, 0, 0, 0),
            )?;
            let hp1 = query_actor_hp(s_dbg, g_body).unwrap_or(hp0);
            let exp_2p_1_vec = read_room_explosions(s_dbg);
            let exp_2p_1 = exp_2p_1_vec.len();
            if exp_2p_1 > exp_2p_0 {
                let last_exp = exp_2p_1_vec.last().cloned().unwrap_or_default();
                eprintln!(
                    "  [DIAG:JUNK-FRAG] h_pos={h_pos:?} g_pos={g_pos:?} aim_pt={aim_pt:?} pitch_h={pitch_h} last_exp={last_exp}"
                );
            }
            host.disconnect();
            guest.disconnect();
            drop(s_srv);
            (
                hp0 - hp1,
                hp0,
                hp1,
                (h_team, g_team),
                d_pair,
                exp_2p_0,
                exp_2p_1,
            )
        };
        let pass_frag = exp_after > exp_before
            && world_releases > 0
            && exp_2p_after > exp_2p_before
            && (15.0..119.0).contains(&splash_dmg);
        eprintln!(
            "[Batch1] B1-JUNK-FRAG-01: pass={pass_frag} exp={exp_before}->{exp_after} exp2p={exp_2p_before}->{exp_2p_after} rel={total_releases} world_xyz={world_releases} splash_teams={splash_teams:?} dist={splash_dist:.2} hp={splash_hp0:.1}->{splash_hp1:.1} (splash_dmg={splash_dmg:.1})"
        );
        results.push(CaseResult {
            id: "B1-JUNK-FRAG-01",
            l1: format!(
                "releases={total_releases} world_xyz_releases={world_releases} splash_dmg={splash_dmg:.1} exp2p={exp_2p_before}->{exp_2p_after}"
            ),
            l2: format!(
                "explosions={exp_before}->{exp_after} teams={splash_teams:?} dist={splash_dist:.2} hp={splash_hp0:.1}->{splash_hp1:.1}"
            ),
            l3: "N/A".to_owned(),
            l4: if pass_frag { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass_frag,
        });
        results.push(CaseResult {
            id: "B1-JUNK-TIRE-01",
            l1: format!("saw_switch={saw_switch} after_body={after_body:?} (orig={body:#x})"),
            l2: format!(
                "pets={pets_q0}->{pets_q1} min_y={min_tire_y:.2} base_y={:.2} disp_xz={tire_disp:.2} returned={returned}",
                tire_pos0[1]
            ),
            l3: "N/A".to_owned(),
            l4: if pass_tire { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass_tire,
        });
    }

    // ------------------------------------------------------------------
    // Case 6: B1-JUNK-MINE-01 (2P Concussion Mine stick without self-detonate, RMB detonate dmg+KB)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-JUNK-MINE-01") {
        let (sa, sb) = duel_pair_close(&runtime_dir, 4.0);
        let lua_mine = tmp.path().join("b1_junk_mine.lua");
        write_duel_lua(&lua_mine, sa, sb)?;
        let server = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua_mine),
                enable_lockstep: true,
            },
        )?;
        let dbg = server.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_hl, _gl, mut host, mut guest) =
            start_2p_custom(&server.endpoints, &lobby_schemas, &game_schemas, "mine")?;
        host.send_pick_hero(crate::roster::hero_guid("junkrat"))?;
        guest.send_pick_hero(crate::roster::hero_guid("soldier"))?;
        let _ = host.wait_until_spawned(Duration::from_secs(15))?;
        let _ = guest.wait_until_spawned(Duration::from_secs(15))?;
        pump_ticks_pair(&mut host, &mut guest, 25, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))?;
        let h_body = active_body_id(&host).ok_or("missing junk body")?;
        let g_body = active_body_id(&guest).ok_or("missing soldier body")?;
        let (h_pos, g_pos0, h_team, g_team, d_pair) =
            wait_for_duel_close(&mut host, &mut guest, dbg, h_body, g_body, 8.0);
        let g_hp0 = query_actor_hp(dbg, g_body).unwrap_or(200.0);
        // Positive pitch aims DOWN toward the floor between Junkrat and Soldier
        let (yaw_h, _) = aim_angles(h_pos, g_pos0);
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_ABILITY1, 0, 0, yaw_h, 6000),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            55,
            (0, 0, 0, yaw_h, 6000),
            (0, 0, 0, 0, 0),
        )?;
        let g_hp_mid = query_actor_hp(dbg, g_body).unwrap_or(g_hp0);
        // RMB detonate
        pump_ticks_pair(
            &mut host,
            &mut guest,
            4,
            (BTN_SECONDARY, 0, 0, yaw_h, 6000),
            (0, 0, 0, 0, 0),
        )?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            45,
            (0, 0, 0, yaw_h, 6000),
            (0, 0, 0, 0, 0),
        )?;
        let g_hp1 = query_actor_hp(dbg, g_body).unwrap_or(g_hp0);
        let g_pos1 = query_actor_pos(dbg, g_body).unwrap_or(g_pos0);
        let disp = dist_xz(g_pos0, g_pos1);
        let dmg = g_hp0 - g_hp1;
        let pass = (g_hp_mid - g_hp0).abs() < 1.0 && dmg > 20.0 && disp > 0.5;
        eprintln!(
            "[Batch1] B1-JUNK-MINE-01: pass={pass} teams=({h_team},{g_team}) dist={d_pair:.2} hp={g_hp0:.1}->{g_hp_mid:.1}->{g_hp1:.1} (dmg={dmg:.1}) disp={disp:.2}"
        );
        results.push(CaseResult {
            id: "B1-JUNK-MINE-01",
            l1: format!("guest_wire_hp={:?}", active_body_hp(&guest)),
            l2: format!(
                "teams=({h_team},{g_team}) dist={d_pair:.2} hp={g_hp0:.1}->{g_hp_mid:.1}->{g_hp1:.1} (dmg={dmg:.1}) disp={disp:.2}"
            ),
            l3: "N/A".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
        if !pass {
            for line in server.recent_logs() {
                eprintln!("  [LOG:JUNK-MINE] {line}");
            }
        }
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // ------------------------------------------------------------------
    // Case 7: B1-JUNK-TRAP-01 (2P Steel Trap deploy -> Soldier walks in -> 80 dmg + root)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-JUNK-TRAP-01") {
        let (sa, sb) = duel_pair_close(&runtime_dir, 4.5);
        let lua_trap = tmp.path().join("b1_junk_trap.lua");
        write_duel_lua(&lua_trap, sa, sb)?;
        let server = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua_trap),
                enable_lockstep: true,
            },
        )?;
        let dbg = server.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_hl, _gl, mut host, mut guest) =
            start_2p_custom(&server.endpoints, &lobby_schemas, &game_schemas, "trap")?;
        host.send_pick_hero(crate::roster::hero_guid("junkrat"))?;
        guest.send_pick_hero(crate::roster::hero_guid("soldier"))?;
        let _ = host.wait_until_spawned(Duration::from_secs(15))?;
        let _ = guest.wait_until_spawned(Duration::from_secs(15))?;
        pump_ticks_pair(&mut host, &mut guest, 25, (0, 0, 0, 0, 0), (0, 0, 0, 0, 0))?;
        let h_body = active_body_id(&host).ok_or("missing junk body")?;
        let g_body = active_body_id(&guest).ok_or("missing soldier body")?;
        let (h_pos, g_pos0, h_team, g_team, d_pair) =
            wait_for_duel_close(&mut host, &mut guest, dbg, h_body, g_body, 8.0);
        let g_hp0 = query_actor_hp(dbg, g_body).unwrap_or(200.0);
        let (yaw_h, _) = aim_angles(h_pos, g_pos0);
        let (yaw_g, _) = aim_angles(g_pos0, h_pos);
        // Positive pitch aims DOWN toward the floor between Junkrat & Soldier
        host.pump_ticks(4, BTN_ABILITY2, 0, 0, yaw_h, 3500)?;
        pump_ticks_pair(
            &mut host,
            &mut guest,
            55,
            (0, 0, 0, yaw_h, 0),
            (0, 0, 0, yaw_g, 0),
        )?;
        let mut hit_pos: Option<[f32; 3]> = None;
        let mut g_hp1 = g_hp0;
        for _ in 0..80 {
            let _ = (host.pump_ticks(1, 0, 0, 0, yaw_h, 0)).ok();
            let _ = (guest.pump_ticks(1, 0, 0, 127, yaw_g, 0)).ok();
            if let Some(hp) = query_actor_hp(dbg, g_body) {
                g_hp1 = hp;
                if hp <= g_hp0 - 70.0 && hit_pos.is_none() {
                    hit_pos = query_actor_pos(dbg, g_body);
                    break;
                }
            }
        }
        let mut rooted_disp = f32::INFINITY;
        let mut was_rooted = false;
        if let Some(hp_at) = hit_pos {
            was_rooted = query_actors(dbg)
                .into_iter()
                .find(|a| a["entity"].as_u64() == Some(u64::from(g_body)))
                .and_then(|a| a["rooted"].as_bool())
                .unwrap_or(false);
            // Step past the 0.2s retail 2492:7 + 2492:6 snap-to-trap pull before measuring rooted hold.
            let _ = (pump_ticks_pair(
                &mut host,
                &mut guest,
                16,
                (0, 0, 0, yaw_h, 0),
                (0, 0, 0, yaw_g, 0),
            ))
            .ok();
            let rooted_pos0 = query_actor_pos(dbg, g_body).unwrap_or(hp_at);
            let was_rooted_hold = query_actors(dbg)
                .into_iter()
                .find(|a| a["entity"].as_u64() == Some(u64::from(g_body)))
                .and_then(|a| a["rooted"].as_bool())
                .unwrap_or(false);
            was_rooted = was_rooted || was_rooted_hold;
            let _ = (pump_ticks_pair(
                &mut host,
                &mut guest,
                25,
                (0, 0, 0, yaw_h, 0),
                (0, 0, 127, yaw_g, 0),
            ))
            .ok();
            if let Some(after) = query_actor_pos(dbg, g_body) {
                rooted_disp = dist_xz(rooted_pos0, after);
                eprintln!(
                    "  [DIAG:JUNK-TRAP] was_rooted={was_rooted} hp_at={hp_at:?} rooted_pos0={rooted_pos0:?} after={after:?} rooted_disp={rooted_disp:.2}"
                );
            }
        }
        let dmg = g_hp0 - g_hp1;
        let pass = dmg >= 70.0 && was_rooted && rooted_disp < 0.2;
        eprintln!(
            "[Batch1] B1-JUNK-TRAP-01: pass={pass} teams=({h_team},{g_team}) dist={d_pair:.2} hp={g_hp0:.1}->{g_hp1:.1} (dmg={dmg:.1}) rooted_disp={rooted_disp:.2}"
        );
        results.push(CaseResult {
            id: "B1-JUNK-TRAP-01",
            l1: format!("guest_wire_hp={:?}", active_body_hp(&guest)),
            l2: format!(
                "teams=({h_team},{g_team}) dist={d_pair:.2} hp={g_hp0:.1}->{g_hp1:.1} (dmg={dmg:.1}) rooted_disp={rooted_disp:.2}"
            ),
            l3: "N/A".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
        if !pass {
            for line in server.recent_logs() {
                eprintln!("  [LOG:JUNK-TRAP] {line}");
            }
        }
        host.disconnect();
        guest.disconnect();
        drop(server);
    }

    // ------------------------------------------------------------------
    // Case 9: B1-AUDIO-BOT-HIT-01 (Training Bot death/hurt voice contract)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-AUDIO-BOT-HIT-01") {
        let voice_path = runtime_dir.join("data").join("combat_voice_174.json");
        let parsed: serde_json::Value = fs::read_to_string(&voice_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(serde_json::Value::Null);
        let entry = &parsed["hurt_by_body"]["0x0400000000001403"];
        let death_lines: Vec<&str> = entry["bot_death"]["lines"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let has_bot_death = death_lines.contains(&"0x076000000000819E")
            && death_lines.contains(&"0x076000000000819F");
        let has_human_hurt = entry.get("hurt").is_some() || entry.get("death").is_some();
        let pass = has_bot_death && !has_human_hurt;
        eprintln!(
            "[Batch1] B1-AUDIO-BOT-HIT-01: pass={pass} bot_death={death_lines:?} human_hurt={has_human_hurt}"
        );
        results.push(CaseResult {
            id: "B1-AUDIO-BOT-HIT-01",
            l1: "data_contract".to_owned(),
            l2: format!("bot_death={death_lines:?} human_hurt={has_human_hurt}"),
            l3: "N/A (CASC voice catalog)".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
    }

    // ------------------------------------------------------------------
    // Case 10: B1-UI-HSEL-02 (Practice Range 2F spawn room hero swap)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-UI-HSEL-02") {
        let server0 = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: None,
                enable_lockstep: true,
            },
        )?;
        let dbg0 = server0.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_l0, mut c0) = connect_pr(
            &server0.endpoints,
            &lobby_schemas,
            &game_schemas,
            "b1_hsel2f_0",
        )?;
        let body_1f = pick_hero_and_settle(&mut c0, crate::roster::hero_guid("tracer"))?;
        let pos0 = query_actor_pos(dbg0, body_1f).unwrap_or([0.0; 3]);
        c0.disconnect();
        drop(server0);

        let pos_2f = [pos0[0], pos0[1] + 4.8, pos0[2]];
        let lua_2f = tmp.path().join("b1_hsel_2f.lua");
        write_teleport_once_lua(&lua_2f, pos_2f, false)?;
        let server = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: Some(lua_2f),
                enable_lockstep: true,
            },
        )?;
        let dbg = server.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_lobby, mut client) = connect_pr(
            &server.endpoints,
            &lobby_schemas,
            &game_schemas,
            "b1_hsel2f",
        )?;
        let body0 = pick_hero_and_settle(&mut client, crate::roster::hero_guid("tracer"))?;
        let pos1 = query_actor_pos(dbg, body0).unwrap_or(pos0);
        let at_2f = pos1[1] >= pos0[1] + 2.0;
        let hp_before = active_body_hp(&client).unwrap_or(0.0);
        let _ = (client.send_open_or_close_hero_select(true)).ok();
        client.pump_ticks(10, 0, 0, 0, 0, 0)?;
        client.send_pick_hero(crate::roster::hero_guid("soldier"))?;
        client.pump_ticks(40, 0, 0, 0, 0, 0)?;
        let body1 = active_body_id(&client);
        let max_hp1 = body1
            .and_then(|b| client.telemetry.entities.get(&b))
            .and_then(|e| e.total_max_health);
        let def1 = body1
            .and_then(|b| client.telemetry.entities.get(&b))
            .and_then(|e| e.definition);
        let swapped = body1.is_some()
            && body1 != Some(body0)
            && max_hp1.is_some_and(|h| (h - 200.0).abs() < 1.0);
        let pass = at_2f && swapped;
        eprintln!(
            "[Batch1] B1-UI-HSEL-02: pass={pass} pos0={pos0:?} pos1={pos1:?} at_2f={at_2f} body0={body0:#x}({hp_before:.0}) body1={body1:?}(max_hp={max_hp1:?} def={def1:?})"
        );
        results.push(CaseResult {
            id: "B1-UI-HSEL-02",
            l1: format!("body0={body0:#x} body1={body1:?} def1={def1:?}"),
            l2: format!(
                "pos0_y={:.2} pos1_y={:.2} at_2f={at_2f} max_hp1={max_hp1:?}",
                pos0[1], pos1[1]
            ),
            l3: "N/A (PR 2F spawn OBB/swap)".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
        client.disconnect();
        drop(server);
    }

    // ------------------------------------------------------------------
    // Case 11: B1-PR-TARGET-SWAP-01 (PR default target is Tracer, not Reaper)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-PR-TARGET-SWAP-01") {
        let server = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: None,
                enable_lockstep: true,
            },
        )?;
        let dbg = server.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_lobby, mut client) = connect_pr(
            &server.endpoints,
            &lobby_schemas,
            &game_schemas,
            "b1_pr_target",
        )?;
        let my_body = pick_hero_and_settle(&mut client, crate::roster::hero_guid("soldier"))?;
        let tracer_guid = crate::roster::hero_guid("tracer");
        let reaper_guid = crate::roster::hero_guid("reaper");
        let bot_heroes: Vec<(u32, Option<u64>)> = query_actors(dbg)
            .into_iter()
            .filter(|a| a["entity"].as_u64() != Some(u64::from(my_body)))
            .map(|a| {
                let guid = a["hero_guid"]
                    .as_u64()
                    .or_else(|| a["hero_guid"].as_str().and_then(orpheus_core::parse_guid));
                (a["entity"].as_u64().unwrap_or(0) as u32, guid)
            })
            .collect();
        // Verify the Practice Range hero-swap target spawns with Tracer's real CASC hero GUID,
        // NOT Reaper's GUID (no 150HP/250HP guessing).
        let has_tracer_default = bot_heroes.iter().any(|&(_, g)| g == Some(tracer_guid));
        let has_reaper_default = bot_heroes.iter().any(|&(_, g)| g == Some(reaper_guid));
        let pass = has_tracer_default && !has_reaper_default;
        eprintln!(
            "[Batch1] B1-PR-TARGET-SWAP-01: pass={pass} tracer_default={has_tracer_default} reaper_default={has_reaper_default} bot_count={} hero_guids={:?}",
            bot_heroes.len(),
            bot_heroes.iter().map(|(_, g)| *g).collect::<Vec<_>>()
        );
        results.push(CaseResult {
            id: "B1-PR-TARGET-SWAP-01",
            l1: format!("bot_count={}", bot_heroes.len()),
            l2: format!("tracer_default={has_tracer_default} reaper_default={has_reaper_default}"),
            l3: "N/A (PR target contract)".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
        client.disconnect();
        drop(server);
    }

    // ------------------------------------------------------------------
    // Case 12: B1-JUNK-MINE-WALL-01 (Concussion Mine sticky, Comp 26/51/72)
    // ------------------------------------------------------------------
    if crate::l3_client::case_enabled("B1-JUNK-MINE-WALL-01") {
        const MINE_DEF: u64 = 0x0400_0000_0000_0F9B;
        let mirror_ok = graph_store.entity_mirror_components(MINE_DEF) == Some((true, true));
        let pet_ok = graph_store.entity_create_components(MINE_DEF).has_pet;
        let server = ManagedServer::spawn_with_options(
            ServerKind::CurrentRust,
            &runtime_dir,
            &SpawnOptions {
                mod_script: None,
                enable_lockstep: true,
            },
        )?;
        let _dbg = server.endpoints.debug_addr.ok_or("missing debug_addr")?;
        let (_lobby, mut client) = connect_pr(
            &server.endpoints,
            &lobby_schemas,
            &game_schemas,
            "b1_junk_mine",
        )?;
        let _body = pick_hero_and_settle(&mut client, crate::roster::hero_guid("junkrat"))?;
        let pitch_down = ((45.0_f64 / 180.0) * 32768.0).round() as i16;
        client.pump_ticks(4, BTN_ABILITY1, 0, 0, 0, pitch_down)?;
        client.pump_ticks(60, 0, 0, 0, 0, pitch_down)?;
        let mine_id_pos = client
            .telemetry
            .entities
            .iter()
            .find(|(_, e)| e.definition == Some(MINE_DEF as u32))
            .map(|(&id, e)| (id, e.pos.or(e.create_pos)));
        client.pump_ticks(20, 0, 0, 0, 0, pitch_down)?;
        let (mine_seen, drift) = if let Some((id, Some(p0))) = mine_id_pos {
            match client
                .telemetry
                .entities
                .get(&id)
                .filter(|e| !e.destroyed)
                .and_then(|e| e.pos.or(e.create_pos))
            {
                Some(p1) => {
                    let d = (p1[0] - p0[0]).hypot(p1[1] - p0[1]).hypot(p1[2] - p0[2]);
                    (true, d)
                }
                None => (false, f32::INFINITY),
            }
        } else {
            (false, f32::INFINITY)
        };
        let pass = mirror_ok && pet_ok && mine_seen && drift < 0.05;
        eprintln!(
            "[Batch1] B1-JUNK-MINE-WALL-01: pass={pass} mirror_ok={mirror_ok} pet_ok={pet_ok} mine_seen={mine_seen} drift={drift:.3}"
        );
        results.push(CaseResult {
            id: "B1-JUNK-MINE-WALL-01",
            l1: format!("mine_seen={mine_seen} drift={drift:.3}"),
            l2: format!("casc_mirror={mirror_ok} casc_pet={pet_ok}"),
            l3: "N/A (sticky mine contract)".to_owned(),
            l4: if pass { "PASS" } else { "FAIL" }.to_owned(),
            passed: pass,
        });
        client.disconnect();
        drop(server);
    }

    // Run real L3 (`Overwatch.exe` 104319) probes across all 8 original Batch 1 cases
    // (including real-client victim displacement prediction for Doomfist Punch & Rein Pin).
    let l3_map =
        crate::l3_client::run_batch1_l3_map(Arc::clone(&lobby_schemas), Arc::clone(&game_schemas));
    for r in &mut results {
        if matches!(
            r.id,
            "B1-AUDIO-BOT-HIT-01"
                | "B1-UI-HSEL-02"
                | "B1-PR-TARGET-SWAP-01"
                | "B1-JUNK-MINE-WALL-01"
        ) {
            continue;
        }
        if let Some(l3) = l3_map.get(r.id) {
            r.l3 = l3.summary.clone();
            if !l3.passed {
                r.passed = false;
                if r.l4 == "PASS" {
                    r.l4 = l3.verdict.to_owned();
                }
            }
        } else {
            r.l3 = "SETUP_FAILED: missing L3 result".to_owned();
            r.passed = false;
            r.l4 = "SETUP_FAILED".to_owned();
        }
    }

    // Write Batch 1 Report
    let report_path = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"))
        .join("CONFORMANCE_UI_AND_MOBILITY_REPORT.md");
    if let Some(parent) = report_path.parent() {
        let _ = (std::fs::create_dir_all(parent)).ok();
    }
    let mut md = String::from(
        "# Batch 0 + Batch 1 Conformance Closed-Loop Report (Current Rust Only)\n\n\
         - **Server**: `C:\\ORPHEUS\\target\\playtest\\orpheus.exe` (`--profile playtest --features \"inspector,lua-mods\"`)\n\
         - **Branch**: `feat/memcpy-unified`\n\
         - **Mode**: Current Rust Only (no MemcpyRust / PythonZxym); no visible game window.\n\n\
         | Case | L1 (Wire) | L2 (Room Debug) | L3 (Client Mem) | Final Verdict |\n\
         |---|---|---|---|---|\n",
    );
    results.retain(|r| crate::l3_client::case_enabled(r.id));
    let mut passed_count = 0usize;
    for r in &results {
        if r.passed {
            passed_count += 1;
        }
        md.push_str(&format!(
            "| `{}` | {} | {} | {} | **{}** |\n",
            r.id, r.l1, r.l2, r.l3, r.l4
        ));
    }
    md.push_str(&format!(
        "\n**Summary**: {passed_count}/{} PASS\n",
        results.len()
    ));
    if !crate::l3_client::has_case_filter() {
        fs::write(&report_path, &md).map_err(|e| format!("write report: {e}"))?;
        eprintln!(
            "[Batch1] Report written to {}\n{}",
            report_path.display(),
            md
        );
    } else {
        eprintln!("[Batch1] Filtered run:\n{md}");
    }
    assert_eq!(
        passed_count,
        results.len(),
        "Batch 1 closed-loop had failures: {passed_count}/{}",
        results.len()
    );
    Ok(report_path)
}
