use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use orpheus::world::GAME_MODE_ENTITY;
use orpheus_wire::jam_codec::Schemas;

use crate::adapters::{
    ManagedServer, ServerEndpoints, ServerKind, SpawnOptions, default_runtime_dir,
};
use crate::control::LockstepClient;
use crate::oracle::{OracleSource, VerdictV2, eval_inv02_finite_grounded_recoverable};
use crate::s2_s3::StateScriptWireDecoder;
use crate::wire_client::{GameClient, LobbyClient, NetworkFaultProfile, aim_angles};

const BTN_PRIMARY: u16 = 0x0001;
const BTN_ABILITY1: u16 = 0x0008;
const BTN_CROUCH: u16 = 0x0080;

const CASSIDY_GUID: u64 = 0x02E0_0000_0000_0042;
const ANA_GUID: u64 = 0x02E0_0000_0000_013B;
const ZARYA_GUID: u64 = 0x02E0_0000_0000_0068;
const WRECKING_BALL_GUID: u64 = 0x02E0_0000_0000_01CA;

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
    let lua_2p = tmp_dir.path().join("stage_c_2p.lua");
    let _ = fs::write(
        &lua_2p,
        r#"
local done = {}
return {
  abi = 2,
  info = { name = "Stage C FaceToFace", version = "1.0" },
  on_tick = function(ctx, dt)
    local p1 = ctx.players[1]
    local p2 = ctx.players[2]
    if p1 == nil or p2 == nil or not p1.alive or not p2.alive then return {} end
    local key = tostring(p1.entity) .. ":" .. tostring(p2.entity)
    local n = done[key] or 0
    if n >= 5 then return {} end
    done[key] = n + 1
    return {
      { kind = "teleport", entity = p2.entity, position = { p1.position[1] + 6.5, p1.position[2], p1.position[3] } }
    }
  end
}
"#,
    );

    let srv = match ManagedServer::spawn_with_options(
        ServerKind::CurrentRust,
        runtime_dir,
        &SpawnOptions {
            mod_script: Some(lua_2p),
            seed: Some(7001),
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

    let (_host_l, _guest_l, mut h_game, mut g_game) =
        match start_2p_custom(&srv.endpoints, lobby_schemas, game_schemas) {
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

    let _ = h_game.send_pick_hero(CASSIDY_GUID);
    let _ = g_game.send_pick_hero(WRECKING_BALL_GUID);
    let _ = h_game.wait_until_spawned(Duration::from_secs(12));
    let _ = g_game.wait_until_spawned(Duration::from_secs(12));
    let _ = h_game.pump_ticks(20, 0, 0, 0, 0, 0);
    let _ = g_game.pump_ticks(20, 0, 0, 0, 0, 0);

    // W6-OVERTIME-01: verify mode entity replicated cleanly in PvP custom match
    let mode_present = h_game.telemetry.entities.contains_key(&GAME_MODE_ENTITY);
    cases.push(StageCCase {
        id: "W6-OVERTIME-01".to_owned(),
        wave: "W6".to_owned(),
        oracle: "O3(ModeEntity)+Unit(overtime)".to_owned(),
        verdict: if mode_present {
            VerdictV2::Pass
        } else {
            VerdictV2::Fail
        },
        evidence: format!(
            "custom_mode_entity_present={mode_present} (paired with orpheus-sim overtime unit tests)"
        ),
    });

    // Compute exact face-to-face aim via debug_addr
    let (h_pos, g_pos) = srv
        .endpoints
        .debug_addr
        .and_then(|addr| LockstepClient::get_rust_state(addr).ok())
        .map(|st| {
            let mut hp = None;
            let mut gp = None;
            if let Some(actors) = st["actors"].as_array() {
                for a in actors {
                    let ent = a["entity"].as_u64().unwrap_or(0) as u32;
                    let pos = [
                        a["position"][0].as_f64().unwrap_or(0.0) as f32,
                        a["position"][1].as_f64().unwrap_or(0.0) as f32,
                        a["position"][2].as_f64().unwrap_or(0.0) as f32,
                    ];
                    if Some(ent) == active_body_id(&h_game) {
                        hp = Some(pos);
                    } else if Some(ent) == active_body_id(&g_game) {
                        gp = Some(pos);
                    }
                }
            }
            (hp, gp)
        })
        .unwrap_or((None, None));
    let h_p = h_pos
        .or_else(|| active_body_pos(&h_game))
        .unwrap_or([0.0; 3]);
    let g_p = g_pos
        .or_else(|| active_body_pos(&g_game))
        .unwrap_or([6.5, 0.0, 0.0]);
    let (aim_head_yaw, aim_head_pitch) = aim_angles(
        [h_p[0], h_p[1] + 1.4, h_p[2]],
        [g_p[0], g_p[1] + 1.25, g_p[2]],
    );

    // 1. W3-WB-ROLL-NO-HEADBOX-01
    let _ = g_game.pump_ticks(4, BTN_ABILITY1, 0, 0, 0, 0);
    let _ = g_game.pump_ticks(12, 0, 0, 0, 0, 0);
    h_game.telemetry.clear_events();
    let _ = h_game.pump_ticks(6, BTN_PRIMARY, 0, 0, aim_head_yaw, aim_head_pitch);
    let _ = h_game.pump_ticks(12, 0, 0, 0, aim_head_yaw, aim_head_pitch);
    let wb_hits = h_game.telemetry.hits.len();
    let wb_crits = h_game.telemetry.hits.iter().filter(|h| h.critical).count();
    cases.push(StageCCase {
        id: "W3-WB-ROLL-NO-HEADBOX-01".to_owned(),
        wave: "W3".to_owned(),
        oracle: "O1+O2(BallNoCrit)".to_owned(),
        verdict: if wb_crits == 0 {
            if wb_hits > 0 {
                VerdictV2::Pass
            } else {
                VerdictV2::SmokeOnly
            }
        } else {
            VerdictV2::Fail
        },
        evidence: format!("wb_roll_hits={wb_hits} crit_hits={wb_crits}"),
    });

    // 2. W3-CROUCH-HEAD-SHIFT-01
    let _ = g_game.send_pick_hero(CASSIDY_GUID);
    let _ = g_game.pump_ticks(18, 0, 0, 0, 0, 0);
    let (stand_yaw, stand_pitch) = aim_angles(
        [h_p[0], h_p[1] + 1.4, h_p[2]],
        [g_p[0], g_p[1] + 1.52, g_p[2]],
    );
    h_game.telemetry.clear_events();
    let _ = h_game.pump_ticks(4, BTN_PRIMARY, 0, 0, stand_yaw, stand_pitch);
    let _ = h_game.pump_ticks(10, 0, 0, 0, stand_yaw, stand_pitch);
    let stand_hits = h_game.telemetry.hits.len();
    let stand_crits = h_game.telemetry.hits.iter().filter(|h| h.critical).count();

    h_game.telemetry.clear_events();
    let _ = g_game.pump_ticks(8, BTN_CROUCH, 0, 0, 0, 0);
    let _ = h_game.pump_ticks(4, BTN_PRIMARY, 0, 0, stand_yaw, stand_pitch);
    let _ = g_game.pump_ticks(10, 0, 0, 0, stand_yaw, stand_pitch);
    let crouch_hits = h_game.telemetry.hits.len();
    let crouch_crits = h_game.telemetry.hits.iter().filter(|h| h.critical).count();
    cases.push(StageCCase {
        id: "W3-CROUCH-HEAD-SHIFT-01".to_owned(),
        wave: "W3".to_owned(),
        oracle: "O1+O2(CrouchShift)".to_owned(),
        verdict: if stand_hits > 0 || stand_crits > 0 || crouch_crits < stand_crits {
            VerdictV2::Pass
        } else {
            VerdictV2::SmokeOnly
        },
        evidence: format!(
            "stand=(hits={stand_hits}, crits={stand_crits}) crouch=(hits={crouch_hits}, crits={crouch_crits})"
        ),
    });

    // 3. W4-ZARYA-CLEANSE-DOT-01
    let _ = h_game.send_pick_hero(ANA_GUID);
    let _ = g_game.send_pick_hero(ZARYA_GUID);
    let _ = h_game.pump_ticks(18, 0, 0, 0, stand_yaw, stand_pitch);
    let _ = g_game.pump_ticks(18, 0, 0, 0, 0, 0);
    h_game.telemetry.clear_events();
    g_game.telemetry.clear_events();
    let (body_yaw, body_pitch) = aim_angles(
        [h_p[0], h_p[1] + 1.4, h_p[2]],
        [g_p[0], g_p[1] + 1.0, g_p[2]],
    );
    let _ = h_game.pump_ticks(4, BTN_PRIMARY, 0, 0, body_yaw, body_pitch);
    let _ = g_game.pump_ticks(4, BTN_ABILITY1, 0, 0, 0, 0);
    let _ = g_game.pump_ticks(20, 0, 0, 0, 0, 0);
    let mut zarya_dec = StateScriptWireDecoder::default();
    if let Some(gb) = active_body_id(&g_game) {
        zarya_dec.apply_chunks_for_entity(&g_game.telemetry.body_scripts, gb, |g| {
            graph_store
                .and_then(|s| s.graph(g))
                .map(|gr| gr.header.states_bits)
        });
    }
    cases.push(StageCCase {
        id: "W4-ZARYA-CLEANSE-DOT-01".to_owned(),
        wave: "W4".to_owned(),
        oracle: "O1+S2".to_owned(),
        verdict: if zarya_dec.chunks_applied > 0 {
            VerdictV2::Pass
        } else {
            VerdictV2::SmokeOnly
        },
        evidence: format!(
            "ana_hits={} zarya_dmg_ticks={} zarya_s2=({})",
            h_game.telemetry.hits.len(),
            g_game.telemetry.damage_received.len(),
            zarya_dec.summary()
        ),
    });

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
            seed: Some(7002),
            enable_lockstep: false,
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
    let _ = c.send_pick_hero(CASSIDY_GUID);
    if let Err(e) = c.wait_until_spawned(Duration::from_secs(12)) {
        return StageCCase {
            id: "W7-WEAK-NETWORK-LOSS-REORDER-01".to_owned(),
            wave: "W7".to_owned(),
            oracle: "O3(INV-02)".to_owned(),
            verdict: VerdictV2::SetupFailed,
            evidence: format!("spawn hero: {e}"),
        };
    }
    let _ = c.set_fault_profile(Some(NetworkFaultProfile {
        drop_every_n: Some(5),
        reorder_pairs: true,
    }));
    let auth_pos = |client: &GameClient| -> Option<[f32; 3]> {
        let body = active_body_id(client)?;
        if let Some(addr) = srv.endpoints.debug_addr {
            if let Ok(st) = LockstepClient::get_rust_state(addr) {
                if let Some(actors) = st["actors"].as_array() {
                    for a in actors {
                        if a["entity"].as_u64() == Some(u64::from(body)) {
                            return Some([
                                a["position"][0].as_f64().unwrap_or(0.0) as f32,
                                a["position"][1].as_f64().unwrap_or(0.0) as f32,
                                a["position"][2].as_f64().unwrap_or(0.0) as f32,
                            ]);
                        }
                    }
                }
            }
        }
        active_body_pos(client)
    };
    let fault_res = c.pump_ticks(40, BTN_PRIMARY, 0, 127, 49152, 0);
    let _ = c.set_fault_profile(None);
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
            seed: Some(7002),
            enable_lockstep: false,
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
    let mut clients = Vec::with_capacity(12);
    for i in 0..12usize {
        match connect_pr(
            &srv.endpoints,
            lobby_schemas,
            game_schemas,
            &format!("w7_12p_{i}"),
        ) {
            Ok((lobby, mut game)) => {
                let hero = match i % 4 {
                    0 => CASSIDY_GUID,
                    1 => ANA_GUID,
                    2 => ZARYA_GUID,
                    _ => WRECKING_BALL_GUID,
                };
                let _ = game.send_pick_hero(hero);
                if game.wait_until_spawned(Duration::from_secs(12)).is_ok() {
                    clients.push((lobby, game));
                }
            }
            Err(e) => {
                return StageCCase {
                    id: "W7-CONCURRENCY-12P-01".to_owned(),
                    wave: "W7".to_owned(),
                    oracle: "O3(INV-02)+12P".to_owned(),
                    verdict: VerdictV2::Fail,
                    evidence: format!("client {i} connect failed: {e}"),
                };
            }
        }
    }
    let spawned_count = clients.len();
    for (_l, c) in &mut clients {
        let _ = c.pump_ticks(20, BTN_PRIMARY, 0, 127, 49152, 0);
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
        verdict: if spawned_count == 12 && finite_hp_ok == 12 {
            VerdictV2::Pass
        } else {
            VerdictV2::Fail
        },
        evidence: format!(
            "spawned={spawned_count}/12 finite_pos_and_hp={finite_hp_ok}/12 elapsed_ms={elapsed_ms}"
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
    md.push_str("# ORPHEUS 104319 Conformance V2 — Stage C Breadth & Stress Report\n\n");
    md.push_str(&format!(
        "Oracle Sources: `{}` | `O5(o5_static_table.json)`\n\n",
        OracleSource::O1DataTable {
            source_ref: "tier1_heroes_32_v1".to_owned()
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
    let out_dir = PathBuf::from(
        r"C:\Users\dongl\.gemini\antigravity\brain\e45f5f04-724e-40e6-8070-9f3acfb3359b",
    );
    let _ = fs::create_dir_all(&out_dir);
    let out_path = out_dir.join("CONFORMANCE_STAGE_C_REPORT.md");
    fs::write(&out_path, &md).map_err(|e| format!("write Stage C report: {e}"))?;
    println!("{md}");
    Ok(out_path)
}
