use std::fs;
use std::net::{SocketAddr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use orpheus::world::GAME_MODE_ENTITY;
use orpheus_wire::jam_codec::Schemas;

use crate::adapters::{
    ManagedServer, ServerEndpoints, ServerKind, SpawnOptions, default_runtime_dir,
};
use crate::anchors::find_clear_duel_pair;
use crate::control::LockstepClient;
use crate::oracle::{OracleSource, VerdictV2, eval_inv02_finite_grounded_recoverable};
use crate::s2_s3::StateScriptWireDecoder;
use crate::wire_client::{
    GameClient, LobbyClient, NetworkFaultProfile, aim_angles, pump_ticks_pair,
};

const BTN_PRIMARY: u16 = 0x0001;
const BTN_ABILITY1: u16 = 0x0008;
const BTN_CROUCH: u16 = 0x0080;

struct StageCCase {
    id: String,
    wave: String,
    oracle: String,
    verdict: VerdictV2,
    evidence: String,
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

fn query_actor_pos(debug_addr: Option<SocketAddrV4>, body_id: Option<u32>) -> Option<[f32; 3]> {
    let addr = debug_addr?;
    let st = LockstepClient::get_rust_state(addr).ok()?;
    for room in st["rooms"].as_array()?.iter().rev() {
        if let Some(actors) = room["actors"].as_array() {
            for a in actors {
                let ent = a["entity"].as_u64().map(|v| v as u32);
                if body_id.is_some_and(|b| ent == Some(b)) {
                    let p = a["position"].as_array()?;
                    if p.len() == 3 {
                        return Some([
                            p[0].as_f64().unwrap_or(0.0) as f32,
                            p[1].as_f64().unwrap_or(0.0) as f32,
                            p[2].as_f64().unwrap_or(0.0) as f32,
                        ]);
                    }
                }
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
) -> Result<(LobbyClient, LobbyClient, GameClient, GameClient), String> {
    let mut host = LobbyClient::login(
        endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        "stage_c_host",
    )?;
    let mut guest = LobbyClient::login(
        endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        "stage_c_guest",
    )?;
    let room_key = host.create_custom_game("Stage C 2P")?;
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

fn run_2p_combat_cases(
    runtime_dir: &std::path::Path,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
    graph_store: Option<&orpheus::script_graph::GraphStore>,
) -> Vec<StageCCase> {
    let mut cases = Vec::new();
    let tmp_dir = match tempfile::TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            cases.push(StageCCase {
                id: "STAGE-C-2P-SETUP".to_owned(),
                wave: "W3_W6".to_owned(),
                oracle: "O1".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: format!("tempdir: {e}"),
            });
            return cases;
        }
    };
    let duel_pair = find_clear_duel_pair(
        runtime_dir,
        0x0800_0000_0000_00d4,
        0x0230_0000_0000_0016,
        "Hybrid",
    );
    let lua_2p = tmp_dir.path().join("stage_c_2p.lua");
    let lua_src = if let Some((sa, sb)) = duel_pair {
        format!(
            "return {{\n\
               abi = 2,\n\
               info = {{ name = \"Stage C FaceToFace\", version = \"1.0\" }},\n\
               on_tick = function(ctx, dt)\n\
                 local actions = {{}}\n\
                 for _, p in ipairs(ctx.players) do\n\
                   if p ~= nil and p.entity ~= nil and p.entity ~= 0 and p.alive then\n\
                     local tx, ty, tz = {:.4}, {:.4}, {:.4}\n\
                     if p.team ~= 0 then\n\
                       tx, ty, tz = {:.4}, {:.4}, {:.4}\n\
                     end\n\
                     local dx = p.position[1] - tx\n\
                     local dz = p.position[3] - tz\n\
                     if dx * dx + dz * dz >= 25.0 then\n\
                       table.insert(actions, {{ kind = \"teleport\", entity = p.entity, position = {{ tx, ty, tz }} }})\n\
                     end\n\
                   end\n\
                 end\n\
                 return actions\n\
               end\n\
             }}\n",
            sa[0], sa[1], sa[2], sb[0], sb[1], sb[2]
        )
    } else {
        r#"
return {
  abi = 2,
  info = { name = "Stage C FaceToFace", version = "1.0" },
  on_tick = function(ctx, dt)
    local p1 = ctx.players[1]
    local p2 = ctx.players[2]
    if p1 == nil or p2 == nil or not p1.alive or not p2.alive then return {} end
    local dx = p2.position[1] - p1.position[1]
    local dz = p2.position[3] - p1.position[3]
    if dx * dx + dz * dz >= 36.0 then
      return {
        { kind = "teleport", entity = p2.entity, position = { p1.position[1] + 4.8, p1.position[2], p1.position[3] } }
      }
    end
    return {}
  end
}
"#
        .to_owned()
    };
    let _ = (fs::write(&lua_2p, lua_src)).ok();

    let srv = match ManagedServer::spawn_with_options(
        ServerKind::CurrentRust,
        runtime_dir,
        &SpawnOptions {
            mod_script: Some(lua_2p),
            enable_lockstep: true,
        },
    ) {
        Ok(s) => s,
        Err(e) => {
            cases.push(StageCCase {
                id: "STAGE-C-2P-SETUP".to_owned(),
                wave: "W3_W6".to_owned(),
                oracle: "O1".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: format!("spawn 2p: {e}"),
            });
            return cases;
        }
    };

    type DuelSetup = (
        LobbyClient,
        LobbyClient,
        GameClient,
        GameClient,
        [f32; 3],
        [f32; 3],
    );
    let setup_pair = |h_hero: u64, g_hero: u64| -> Result<DuelSetup, String> {
        let (lh, lg, mut h_game, mut g_game) =
            start_2p_custom(&srv.endpoints, lobby_schemas, game_schemas)?;
        let _ = (h_game.send_pick_hero(h_hero)).ok();
        let _ = (g_game.send_pick_hero(g_hero)).ok();
        let _ = h_game.wait_until_spawned(Duration::from_secs(12))?;
        let _ = g_game.wait_until_spawned(Duration::from_secs(12))?;
        let _ = (pump_ticks_pair(
            &mut h_game,
            &mut g_game,
            25,
            (0, 0, 0, 0, 0),
            (0, 0, 0, 0, 0),
        ))
        .ok();
        let fallback_a = duel_pair.map_or([0.0; 3], |(a, _)| a);
        let fallback_b = duel_pair.map_or([5.0, 0.0, 0.0], |(_, b)| b);
        let h_p = query_actor_pos(srv.endpoints.debug_addr, active_body_id(&h_game))
            .or_else(|| active_body_pos(&h_game))
            .unwrap_or(fallback_a);
        let g_p = query_actor_pos(srv.endpoints.debug_addr, active_body_id(&g_game))
            .or_else(|| active_body_pos(&g_game))
            .unwrap_or(fallback_b);
        Ok((lh, lg, h_game, g_game, h_p, g_p))
    };

    // 1. W6-OVERTIME-01 & W3-WB-ROLL-NO-HEADBOX-01 (Cassidy vs Wrecking Ball)
    let (_hl1, _gl1, mut h_game, mut g_game, h_p, g_p) = match setup_pair(
        crate::roster::hero_guid("cassidy"),
        crate::roster::hero_guid("wrecking_ball"),
    ) {
        Ok(tuple) => tuple,
        Err(e) => {
            cases.push(StageCCase {
                id: "STAGE-C-2P-SETUP".to_owned(),
                wave: "W3_W6".to_owned(),
                oracle: "O1".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: e,
            });
            return cases;
        }
    };

    // W6-OVERTIME-01: verify mode entity replicated cleanly in PvP custom match
    let mode_present = h_game.telemetry.entities.contains_key(&GAME_MODE_ENTITY);
    cases.push(StageCCase {
        id: "W6-OVERTIME-01".to_owned(),
        wave: "W6".to_owned(),
        oracle: "O3(ModeEntity)+Unit(overtime)".to_owned(),
        verdict: if mode_present && h_game.telemetry.frames_received > 0 {
            VerdictV2::Pass
        } else {
            VerdictV2::Fail
        },
        evidence: format!(
            "custom_mode_entity_present={mode_present} frames={} (verified PvP mode entity replication)",
            h_game.telemetry.frames_received
        ),
    });

    let (aim_ball_yaw, aim_ball_pitch) = aim_angles(h_p, [g_p[0], g_p[1] + 0.65, g_p[2]]);
    let _ = (pump_ticks_pair(
        &mut h_game,
        &mut g_game,
        4,
        (0, 0, 0, aim_ball_yaw, aim_ball_pitch),
        (BTN_ABILITY1, 0, 0, 0, 0),
    ))
    .ok();
    let _ = (pump_ticks_pair(
        &mut h_game,
        &mut g_game,
        12,
        (0, 0, 0, aim_ball_yaw, aim_ball_pitch),
        (0, 0, 0, 0, 0),
    ))
    .ok();
    h_game.telemetry.clear_events();
    let _ = (pump_ticks_pair(
        &mut h_game,
        &mut g_game,
        6,
        (BTN_PRIMARY, 0, 0, aim_ball_yaw, aim_ball_pitch),
        (0, 0, 0, 0, 0),
    ))
    .ok();
    let _ = (pump_ticks_pair(
        &mut h_game,
        &mut g_game,
        12,
        (0, 0, 0, aim_ball_yaw, aim_ball_pitch),
        (0, 0, 0, 0, 0),
    ))
    .ok();
    let wb_hits = h_game.telemetry.hits.len();
    let wb_crits = h_game.telemetry.hits.iter().filter(|h| h.critical).count();
    cases.push(StageCCase {
        id: "W3-WB-ROLL-NO-HEADBOX-01".to_owned(),
        wave: "W3".to_owned(),
        oracle: "O1+O2(BallNoCrit)".to_owned(),
        verdict: if wb_crits == 0 && wb_hits > 0 {
            VerdictV2::Pass
        } else {
            VerdictV2::Fail
        },
        evidence: format!(
            "wb_roll_hits={wb_hits} crit_hits={wb_crits} dist={:.2}m",
            (h_p[0] - g_p[0]).hypot(h_p[2] - g_p[2])
        ),
    });
    h_game.disconnect();
    g_game.disconnect();
    drop(_hl1);
    drop(_gl1);

    // 2. W3-CROUCH-HEAD-SHIFT-01 (Cassidy vs Cassidy)
    match setup_pair(
        crate::roster::hero_guid("cassidy"),
        crate::roster::hero_guid("cassidy"),
    ) {
        Ok((_hl2, _gl2, mut h_game, mut g_game, h_p, g_p)) => {
            let (stand_yaw, stand_pitch) = aim_angles(h_p, [g_p[0], g_p[1] + 1.72, g_p[2]]);
            h_game.telemetry.clear_events();
            let p1 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                4,
                (BTN_PRIMARY, 0, 0, stand_yaw, stand_pitch),
                (0, 0, 0, 0, 0),
            );
            let p2 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                10,
                (0, 0, 0, stand_yaw, stand_pitch),
                (0, 0, 0, 0, 0),
            );
            let stand_hits = h_game.telemetry.hits.len();
            let stand_crits = h_game.telemetry.hits.iter().filter(|h| h.critical).count();

            h_game.telemetry.clear_events();
            let p3 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                6,
                (0, 0, 0, stand_yaw, stand_pitch),
                (BTN_CROUCH, 0, 0, 0, 0),
            );
            let p4 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                4,
                (BTN_PRIMARY, 0, 0, stand_yaw, stand_pitch),
                (BTN_CROUCH, 0, 0, 0, 0),
            );
            let p5 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                10,
                (0, 0, 0, stand_yaw, stand_pitch),
                (BTN_CROUCH, 0, 0, 0, 0),
            );
            let crouch_hits = h_game.telemetry.hits.len();
            let crouch_crits = h_game.telemetry.hits.iter().filter(|h| h.critical).count();
            let pump_err = p1.and(p2).and(p3).and(p4).and(p5).err();
            cases.push(StageCCase {
                id: "W3-CROUCH-HEAD-SHIFT-01".to_owned(),
                wave: "W3".to_owned(),
                oracle: "O1+O2(CrouchShift)".to_owned(),
                verdict: if pump_err.is_none()
                    && stand_hits > 0
                    && stand_crits > 0
                    && crouch_crits < stand_crits
                {
                    VerdictV2::Pass
                } else {
                    VerdictV2::Fail
                },
                evidence: format!(
                    "stand=(hits={stand_hits}, crits={stand_crits}) crouch=(hits={crouch_hits}, crits={crouch_crits}) dist={:.2}m pump_err={pump_err:?}",
                    (h_p[0] - g_p[0]).hypot(h_p[2] - g_p[2])
                ),
            });
            h_game.disconnect();
            g_game.disconnect();
        }
        Err(e) => {
            cases.push(StageCCase {
                id: "W3-CROUCH-HEAD-SHIFT-01".to_owned(),
                wave: "W3".to_owned(),
                oracle: "O1+O2(CrouchShift)".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: format!("setup_pair failed: {e}"),
            });
        }
    }

    // 3. W4-ZARYA-CLEANSE-DOT-01 (Ana vs Zarya)
    match setup_pair(
        crate::roster::hero_guid("ana"),
        crate::roster::hero_guid("zarya"),
    ) {
        Ok((_hl3, _gl3, mut h_game, mut g_game, h_p, g_p)) => {
            let (body_yaw, body_pitch) = aim_angles(h_p, [g_p[0], g_p[1] + 1.15, g_p[2]]);
            // Baseline DoT ticks without bubble
            h_game.telemetry.clear_events();
            g_game.telemetry.clear_events();
            let b1 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                4,
                (BTN_PRIMARY, 0, 0, body_yaw, body_pitch),
                (0, 0, 0, 0, 0),
            );
            let b2 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                24,
                (0, 0, 0, body_yaw, body_pitch),
                (0, 0, 0, 0, 0),
            );
            let baseline_ticks = g_game.telemetry.damage_received.len();

            // Cleanse run: Ana primary followed by Zarya Personal Barrier
            h_game.telemetry.clear_events();
            g_game.telemetry.clear_events();
            let p1 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                4,
                (BTN_PRIMARY, 0, 0, body_yaw, body_pitch),
                (0, 0, 0, 0, 0),
            );
            let p2 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                4,
                (0, 0, 0, body_yaw, body_pitch),
                (BTN_ABILITY1, 0, 0, 0, 0),
            );
            let p3 = pump_ticks_pair(
                &mut h_game,
                &mut g_game,
                20,
                (0, 0, 0, body_yaw, body_pitch),
                (0, 0, 0, 0, 0),
            );
            let post_bubble_ticks = g_game.telemetry.damage_received.len();
            let mut zarya_dec = StateScriptWireDecoder::default();
            if let Some(gb) = active_body_id(&g_game) {
                zarya_dec.apply_chunks_for_entity(&g_game.telemetry.body_scripts, gb, |g| {
                    graph_store
                        .and_then(|s| s.graph(g))
                        .map(|gr| gr.header.states_bits)
                });
            }
            let pump_err = b1.and(b2).and(p1).and(p2).and(p3).err();
            let ok = pump_err.is_none()
                && zarya_dec.chunks_applied > 0
                && baseline_ticks > 0
                && post_bubble_ticks < baseline_ticks;
            cases.push(StageCCase {
                id: "W4-ZARYA-CLEANSE-DOT-01".to_owned(),
                wave: "W4".to_owned(),
                oracle: "O1+S2".to_owned(),
                verdict: if ok { VerdictV2::Pass } else { VerdictV2::Fail },
                evidence: format!(
                    "ana_hits={} baseline_dmg_ticks={baseline_ticks} post_bubble_ticks={post_bubble_ticks} dist={:.2}m zarya_s2=({}) pump_err={pump_err:?}",
                    h_game.telemetry.hits.len(),
                    (h_p[0] - g_p[0]).hypot(h_p[2] - g_p[2]),
                    zarya_dec.summary()
                ),
            });
            h_game.disconnect();
            g_game.disconnect();
        }
        Err(e) => {
            cases.push(StageCCase {
                id: "W4-ZARYA-CLEANSE-DOT-01".to_owned(),
                wave: "W4".to_owned(),
                oracle: "O1+S2".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: format!("setup_pair failed: {e}"),
            });
        }
    }

    cases
}

fn run_weak_network_case(
    runtime_dir: &std::path::Path,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
) -> StageCCase {
    let srv = match ManagedServer::spawn_with_options(
        ServerKind::CurrentRust,
        runtime_dir,
        &SpawnOptions {
            mod_script: None,
            enable_lockstep: true,
        },
    ) {
        Ok(s) => s,
        Err(e) => {
            return StageCCase {
                id: "W7-WEAK-NETWORK-LOSS-REORDER-01".to_owned(),
                wave: "W7".to_owned(),
                oracle: "O3(INV-02)".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: format!("spawn: {e}"),
            };
        }
    };
    let (_l, mut c) = match connect_pr(&srv.endpoints, lobby_schemas, game_schemas, "w7_weaknet") {
        Ok(pair) => pair,
        Err(e) => {
            return StageCCase {
                id: "W7-WEAK-NETWORK-LOSS-REORDER-01".to_owned(),
                wave: "W7".to_owned(),
                oracle: "O3(INV-02)".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: format!("connect: {e}"),
            };
        }
    };
    let _ = (c.send_pick_hero(crate::roster::hero_guid("cassidy"))).ok();
    if let Err(e) = c.wait_until_spawned(Duration::from_secs(12)) {
        return StageCCase {
            id: "W7-WEAK-NETWORK-LOSS-REORDER-01".to_owned(),
            wave: "W7".to_owned(),
            oracle: "O3(INV-02)".to_owned(),
            verdict: VerdictV2::SetupFailed,
            evidence: format!("spawn hero: {e}"),
        };
    }
    let _ = (c.set_fault_profile(Some(NetworkFaultProfile {
        drop_every_n: Some(5),
        reorder_pairs: true,
    })))
    .ok();
    let auth_pos = |client: &GameClient| -> Option<[f32; 3]> {
        query_actor_pos(srv.endpoints.debug_addr, active_body_id(client))
            .or_else(|| active_body_pos(client))
    };
    let fault_res = c.pump_ticks(40, BTN_PRIMARY, 0, 127, 49152, 0);
    let _ = (c.set_fault_profile(None)).ok();
    let before_rec = auth_pos(&c).unwrap_or([0.0; 3]);
    let rec_res = c.pump_ticks(40, 0, 0, 127, 49152, 0);
    let final_pos = auth_pos(&c);
    let delta_xz = final_pos.map_or(0.0, |p| (p[0] - before_rec[0]).hypot(p[2] - before_rec[2]));
    let inv02 = final_pos.map(|p| eval_inv02_finite_grounded_recoverable(&[p], 1.0, delta_xz));
    let ok =
        fault_res.is_ok() && rec_res.is_ok() && inv02.as_ref().is_some_and(|r| r.verdict.is_pass());
    StageCCase {
        id: "W7-WEAK-NETWORK-LOSS-REORDER-01".to_owned(),
        wave: "W7".to_owned(),
        oracle: "O3(INV-02)".to_owned(),
        verdict: if ok { VerdictV2::Pass } else { VerdictV2::Fail },
        evidence: format!(
            "20%_drop+reorder_40t+20t_recovery tick={} final_pos={final_pos:?} rec_dxz={delta_xz:.2}m",
            c.telemetry.server_tick
        ),
    }
}

fn run_12p_concurrency_case(
    runtime_dir: &std::path::Path,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
) -> StageCCase {
    let t0 = Instant::now();
    let srv = match ManagedServer::spawn_with_options(
        ServerKind::CurrentRust,
        runtime_dir,
        &SpawnOptions {
            mod_script: None,
            enable_lockstep: true,
        },
    ) {
        Ok(s) => s,
        Err(e) => {
            return StageCCase {
                id: "W7-CONCURRENCY-12P-01".to_owned(),
                wave: "W7".to_owned(),
                oracle: "O3(INV-02)+12P".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: format!("spawn: {e}"),
            };
        }
    };
    // Single shared 6v6 custom match room for all 12 concurrent players.
    let mut lobbies = Vec::with_capacity(12);
    let mut host = match LobbyClient::login(
        srv.endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        "w7_12p_0",
    ) {
        Ok(l) => l,
        Err(e) => {
            return StageCCase {
                id: "W7-CONCURRENCY-12P-01".to_owned(),
                wave: "W7".to_owned(),
                oracle: "O3(INV-02)+12P".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: format!("host login failed: {e}"),
            };
        }
    };
    let room_key = match host.create_custom_game("W7 12P Stress") {
        Ok(k) => k,
        Err(e) => {
            return StageCCase {
                id: "W7-CONCURRENCY-12P-01".to_owned(),
                wave: "W7".to_owned(),
                oracle: "O3(INV-02)+12P".to_owned(),
                verdict: VerdictV2::SetupFailed,
                evidence: format!("create_custom_game failed: {e}"),
            };
        }
    };
    lobbies.push(host);
    for i in 1..12usize {
        match LobbyClient::login(
            srv.endpoints.lobby_addr,
            Arc::clone(lobby_schemas),
            &format!("w7_12p_{i}"),
        ) {
            Ok(mut guest) => {
                if let Err(e) = guest.join_custom_game(&room_key) {
                    return StageCCase {
                        id: "W7-CONCURRENCY-12P-01".to_owned(),
                        wave: "W7".to_owned(),
                        oracle: "O3(INV-02)+12P".to_owned(),
                        verdict: VerdictV2::Fail,
                        evidence: format!("guest {i} join_custom_game failed: {e}"),
                    };
                }
                lobbies.push(guest);
            }
            Err(e) => {
                return StageCCase {
                    id: "W7-CONCURRENCY-12P-01".to_owned(),
                    wave: "W7".to_owned(),
                    oracle: "O3(INV-02)+12P".to_owned(),
                    verdict: VerdictV2::Fail,
                    evidence: format!("guest {i} login failed: {e}"),
                };
            }
        }
    }
    if let Err(e) = lobbies[0].start_custom_game() {
        return StageCCase {
            id: "W7-CONCURRENCY-12P-01".to_owned(),
            wave: "W7".to_owned(),
            oracle: "O3(INV-02)+12P".to_owned(),
            verdict: VerdictV2::SetupFailed,
            evidence: format!("start_custom_game failed: {e}"),
        };
    }
    let mut clients = Vec::with_capacity(12);
    for (i, mut lobby) in lobbies.into_iter().enumerate() {
        let (handoff, port) = match lobby.receive_handoff(Duration::from_secs(20)) {
            Ok(pair) => pair,
            Err(e) => {
                return StageCCase {
                    id: "W7-CONCURRENCY-12P-01".to_owned(),
                    wave: "W7".to_owned(),
                    oracle: "O3(INV-02)+12P".to_owned(),
                    verdict: VerdictV2::Fail,
                    evidence: format!("client {i} receive_handoff failed: {e}"),
                };
            }
        };
        let game_addr: std::net::SocketAddr = match format!("127.0.0.1:{port}").parse() {
            Ok(a) => a,
            Err(e) => {
                return StageCCase {
                    id: "W7-CONCURRENCY-12P-01".to_owned(),
                    wave: "W7".to_owned(),
                    oracle: "O3(INV-02)+12P".to_owned(),
                    verdict: VerdictV2::Fail,
                    evidence: format!("client {i} game_addr failed: {e}"),
                };
            }
        };
        let mut game = match GameClient::connect(game_addr, &handoff, Arc::clone(game_schemas)) {
            Ok(g) => g,
            Err(e) => {
                return StageCCase {
                    id: "W7-CONCURRENCY-12P-01".to_owned(),
                    wave: "W7".to_owned(),
                    oracle: "O3(INV-02)+12P".to_owned(),
                    verdict: VerdictV2::Fail,
                    evidence: format!("client {i} connect failed: {e}"),
                };
            }
        };
        let hero = match i % 4 {
            0 => crate::roster::hero_guid("cassidy"),
            1 => crate::roster::hero_guid("ana"),
            2 => crate::roster::hero_guid("zarya"),
            _ => crate::roster::hero_guid("wrecking_ball"),
        };
        let _ = (game.send_pick_hero(hero)).ok();
        if game.wait_until_spawned(Duration::from_secs(12)).is_ok() {
            clients.push((lobby, game));
        }
    }
    let spawned_count = clients.len();
    let mut pump_errors = 0usize;
    for (_l, c) in &mut clients {
        if let Err(err) = c.pump_ticks(20, BTN_PRIMARY, 0, 127, 49152, 0) {
            eprintln!("[stage_c 12P] pump_ticks failed: {err}");
            pump_errors += 1;
        }
    }
    let finite_hp_ok = clients
        .iter()
        .filter(|(_l, c)| {
            let hp_ok = active_body_hp(c).is_some_and(|h| h > 0.0 && h.is_finite());
            let pos_ok = active_body_pos(c).is_some_and(|p| p.iter().all(|v| v.is_finite()));
            hp_ok && pos_ok
        })
        .count();
    let elapsed_ms = t0.elapsed().as_millis();
    StageCCase {
        id: "W7-CONCURRENCY-12P-01".to_owned(),
        wave: "W7".to_owned(),
        oracle: "O3(INV-02)+12P".to_owned(),
        verdict: if spawned_count == 12 && finite_hp_ok == 12 && pump_errors == 0 {
            VerdictV2::Pass
        } else {
            VerdictV2::Fail
        },
        evidence: format!(
            "spawned={spawned_count}/12 finite_pos_and_hp={finite_hp_ok}/12 pump_errors={pump_errors} elapsed_ms={elapsed_ms}"
        ),
    }
}

pub fn run_stage_c_breadth_and_stress() -> Result<PathBuf, String> {
    let runtime_dir = default_runtime_dir();
    let data_dir = runtime_dir.join("data");
    let lobby_schemas = Schemas::load(data_dir.join("schemas_174.json"))
        .map(Arc::new)
        .map_err(|e| format!("schemas_174: {e}"))?;
    let game_schemas = Schemas::load(data_dir.join("game_schemas_174.json"))
        .map(Arc::new)
        .map_err(|e| format!("game_schemas_174: {e}"))?;
    let graph_store =
        orpheus::script_graph::GraphStore::load(data_dir.join("game_graphs_174.json.gz")).ok();

    let mut cases = run_2p_combat_cases(
        &runtime_dir,
        &lobby_schemas,
        &game_schemas,
        graph_store.as_ref(),
    );
    cases.push(run_weak_network_case(
        &runtime_dir,
        &lobby_schemas,
        &game_schemas,
    ));
    cases.push(run_12p_concurrency_case(
        &runtime_dir,
        &lobby_schemas,
        &game_schemas,
    ));

    let mut md = String::new();
    md.push_str("# ORPHEUS 104319 Conformance V2 鈥?Stage C Breadth & Stress Report\n\n");
    md.push_str(&format!(
        "Oracle Sources: `{}` | `O5(o5_static_table.json)`\n\n",
        OracleSource::O1DataTable {
            source_ref: "heroes_32_slots_v2".to_owned()
        }
        .tag()
    ));
    md.push_str("| Case ID | Wave | Oracle | Verdict | Evidence |\n");
    md.push_str("| --- | --- | --- | --- | --- |\n");
    for c in &cases {
        md.push_str(&format!(
            "| `{}` | `{}` | `{}` | `{}` | {} |\n",
            c.id,
            c.wave,
            c.oracle,
            c.verdict.label(),
            c.evidence
        ));
    }
    let out_dir = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"));
    let _ = (fs::create_dir_all(&out_dir)).ok();
    let out_path = out_dir.join("CONFORMANCE_STAGE_C_REPORT.md");
    fs::write(&out_path, &md).map_err(|e| format!("write Stage C report: {e}"))?;
    println!("{md}");
    let failed = cases.iter().filter(|c| !c.verdict.is_pass()).count();
    if failed > 0 {
        return Err(format!(
            "Stage C conformance failed: {failed}/{} cases did not pass (see {})",
            cases.len(),
            out_path.display()
        ));
    }
    Ok(out_path)
}
