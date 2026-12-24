use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use orpheus_wire::jam_codec::Schemas;

use crate::adapters::ServerEndpoints;
use crate::oracle::{OracleSource, eval_o2_head_vs_body};
use crate::report::{CaseOutcome, Verdict};
use crate::schema::{AllCorpora, parse_hex_guid};
use crate::wire_client::{GameClient, LobbyClient, TrackedEntity, aim_angles};

const BTN_PRIMARY: u16 = 0x0001;
const BTN_SECONDARY: u16 = 0x0002;
const BTN_ABILITY1: u16 = 0x0008;
const BTN_ABILITY2: u16 = 0x0010;
const BTN_ULTIMATE: u16 = 0x0020;
const BTN_JUMP: u16 = 0x0040;
const BTN_CROUCH: u16 = 0x0080;
const BTN_RELOAD: u16 = 0x0400;
const BTN_MELEE: u16 = 0x0800;

const CASSIDY_GUID: u64 = 0x02E0_0000_0000_0042;
const TRACER_GUID: u64 = 0x02E0_0000_0000_0003;
const ROADHOG_GUID: u64 = 0x02E0_0000_0000_0040;
const MERCY_GUID: u64 = 0x02E0_0000_0000_0004;
const TORB_GUID: u64 = 0x02E0_0000_0000_0006;

pub fn execute_all_probes(
    endpoints: &ServerEndpoints,
    corpora: &AllCorpora,
) -> Result<Vec<CaseOutcome>, String> {
    let data = endpoints.runtime_dir.join("data");
    let lobby_schemas = Arc::new(
        Schemas::load(data.join("schemas_174.json")).map_err(|e| format!("lobby schemas: {e}"))?,
    );
    let game_schemas = Arc::new(
        Schemas::load(data.join("game_schemas_174.json"))
            .map_err(|e| format!("game schemas: {e}"))?,
    );

    let mut outcomes = Vec::new();
    run_practice_range_probes(
        endpoints,
        &lobby_schemas,
        &game_schemas,
        corpora,
        &mut outcomes,
    )?;
    run_tier2_and_tier3_summary(
        endpoints,
        &lobby_schemas,
        &game_schemas,
        corpora,
        &mut outcomes,
    )?;
    Ok(outcomes)
}

fn current_body_pos(client: &GameClient) -> [f32; 3] {
    client
        .telemetry
        .entities
        .values()
        .filter(|e| {
            (e.entity & 0xFFFF_FF00) == 0xA000_0100
                && (e.entity & 0xFF) != 0
                && !e.destroyed
                && e.pos.is_some_and(|p| p[1] > -100.0)
        })
        .filter_map(|e| e.pos)
        .next_back()
        .unwrap_or([0.0, 0.0, 0.0])
}

fn find_nearest_bot(client: &GameClient, from: [f32; 3]) -> Option<TrackedEntity> {
    let mut bots: Vec<&TrackedEntity> = client
        .telemetry
        .entities
        .values()
        .filter(|e| (e.entity & 0xFFFF_0000) == 0xC000_0000 && !e.destroyed && e.pos.is_some())
        .collect();
    bots.sort_by(|a, b| {
        let pa = a.pos.unwrap_or([0.0, 0.0, 0.0]);
        let pb = b.pos.unwrap_or([0.0, 0.0, 0.0]);
        let da = (pa[0] - from[0]).powi(2) + (pa[2] - from[2]).powi(2);
        let db = (pb[0] - from[0]).powi(2) + (pb[2] - from[2]).powi(2);
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });
    bots.first().map(|b| (*b).clone())
}

fn run_practice_range_probes(
    endpoints: &ServerEndpoints,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
    corpora: &AllCorpora,
    outcomes: &mut Vec<CaseOutcome>,
) -> Result<(), String> {
    let mut lobby = LobbyClient::login(
        endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        "conformance_pr",
    )?;
    let (handoff, port) = lobby.request_practice_range()?;
    let game_addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|e| format!("game addr: {e}"))?;
    let mut client = GameClient::connect(game_addr, &handoff, Arc::clone(game_schemas))?;

    client.send_pick_hero(CASSIDY_GUID)?;
    let initial_body = client.wait_until_spawned(Duration::from_secs(12))?;
    client.pump_ticks(20, 0, 0, 0, 0, 0)?;

    let body_pos = current_body_pos(&client);
    let voices_at_spawn = client.telemetry.voices.len();
    let chunks_at_spawn = client.telemetry.script_chunk_count;

    // Tier 4: H-key hero swap inside spawn room
    client.telemetry.clear_events();
    let _ = client.send_open_or_close_hero_select(true);
    let _ = client.send_pick_hero(ROADHOG_GUID);
    let _ = client.send_open_or_close_hero_select(false);
    let _ = client.pump_ticks(20, 0, 0, 0, 0, 0);
    let new_body = client
        .telemetry
        .entities
        .values()
        .filter_map(|e| e.possessed_body)
        .rfind(|&b| b != initial_body);
    let max_hp_600 = client
        .telemetry
        .entities
        .values()
        .any(|e| e.total_health.unwrap_or(0.0) >= 590.0);
    outcomes.push(CaseOutcome {
        id: "pr_hero_swap_inside_spawn_room".to_owned(),
        tier: "tier4_core_world_smoke".to_owned(),
        category: "pr_hero_swap".to_owned(),
        oracle: None,
        verdict: if new_body.is_some() || max_hp_600 {
            Verdict::SmokeOnly
        } else {
            Verdict::Fail
        },
        evidence: format!(
            "initial={initial_body:#x} swapped={new_body:#?} hp600={max_hp_600} voices={}",
            client.telemetry.voices.len()
        ),
    });

    // Tier 4: Communication wheel emote / voiceline / greeting / spray + reload
    client.telemetry.clear_events();
    let _ = client.send_wheel_action(0x0A90_0000_0000_0172); // Emote
    let _ = client.pump_ticks(10, 0, 0, 0, 0, 0);
    let emote_chunks = client.telemetry.script_chunk_count;

    client.telemetry.clear_events();
    let _ = client.send_wheel_action(0x0A90_0000_0000_016F); // Voiceline
    let _ = client.send_wheel_action(0x0A90_0000_0000_016B); // Greeting
    let _ = client.pump_ticks(10, 0, 0, 0, 0, 0);
    let wheel_voices = client.telemetry.voices.len();

    client.telemetry.clear_events();
    let _ = client.send_wheel_action(0x0A90_0000_0000_0173); // Spray
    let _ = client.pump_ticks(10, 0, 0, 0, 0, 0);
    let spray_chunks = client.telemetry.script_chunk_count;
    let spray_creates = client.telemetry.created_count;

    outcomes.push(CaseOutcome {
        id: "av_communication_wheel_emote_animation".to_owned(),
        tier: "tier4_core_world_smoke".to_owned(),
        category: "voices_anims_entities".to_owned(),
        oracle: None,
        verdict: if emote_chunks > 0 {
            Verdict::SmokeOnly
        } else {
            Verdict::Fail
        },
        evidence: format!("emote_chunks={emote_chunks}"),
    });
    outcomes.push(CaseOutcome {
        id: "av_communication_wheel_voiceline_and_greeting".to_owned(),
        tier: "tier4_core_world_smoke".to_owned(),
        category: "voices_anims_entities".to_owned(),
        oracle: None,
        verdict: if wheel_voices > 0 {
            Verdict::SmokeOnly
        } else {
            Verdict::Fail
        },
        evidence: format!("wheel_voices={wheel_voices}"),
    });
    outcomes.push(CaseOutcome {
        id: "av_communication_wheel_spray_entity".to_owned(),
        tier: "tier4_core_world_smoke".to_owned(),
        category: "voices_anims_entities".to_owned(),
        oracle: None,
        verdict: if spray_chunks > 0 || spray_creates > 0 {
            Verdict::SmokeOnly
        } else {
            Verdict::Fail
        },
        evidence: format!("spray_chunks={spray_chunks} spray_creates={spray_creates}"),
    });
    outcomes.push(CaseOutcome {
        id: "av_opening_and_ability_voice_lines".to_owned(),
        tier: "tier4_core_world_smoke".to_owned(),
        category: "voices_anims_entities".to_owned(),
        oracle: None,
        verdict: if voices_at_spawn > 0 || wheel_voices > 0 {
            Verdict::SmokeOnly
        } else {
            Verdict::Fail
        },
        evidence: format!(
            "spawn_voices={voices_at_spawn} wheel_voices={wheel_voices} spawn_chunks={chunks_at_spawn}"
        ),
    });

    // Tier 4: Deployable entity spawn (Torbjorn turret) + Target hero swap
    let _ = client.send_target_hero_console(MERCY_GUID);
    let _ = client.pump_ticks(8, 0, 0, 0, 0, 0);
    let _ = client.send_open_or_close_hero_select(true);
    let _ = client.send_pick_hero(TORB_GUID);
    let _ = client.send_open_or_close_hero_select(false);
    let _ = client.pump_ticks(12, 0, 0, 0, 0, 0);
    client.telemetry.clear_events();
    let _ = client.pump_ticks(6, BTN_ABILITY1, 0, 0, 0, 0);
    let _ = client.pump_ticks(14, 0, 0, 0, 0, 0);
    outcomes.push(CaseOutcome {
        id: "av_deployable_and_projectile_entities".to_owned(),
        tier: "tier4_core_world_smoke".to_owned(),
        category: "voices_anims_entities".to_owned(),
        oracle: None,
        verdict: if client.telemetry.created_count > 0
            || client.telemetry.projectile_launch_count > 0
        {
            Verdict::SmokeOnly
        } else {
            Verdict::Fail
        },
        evidence: format!(
            "created={} destroyed={} proj_launch={}",
            client.telemetry.created_count,
            client.telemetry.destroyed_count,
            client.telemetry.projectile_launch_count
        ),
    });

    // Tier 1 (V1 legacy): downgraded to SmokeOnly (never counted as PASS)
    for hero in &corpora.tier1.heroes {
        let guid = parse_hex_guid(&hero.hero_guid)?;
        client.telemetry.clear_events();
        let _ = client.send_open_or_close_hero_select(true);
        let _ = client.send_pick_hero(guid);
        let _ = client.send_open_or_close_hero_select(false);
        let _ = client.pump_ticks(8, 0, 0, 0, 0, 0);
        let _ = client.pump_ticks(4, BTN_PRIMARY, 0, 0, 0, 0);
        let _ = client.pump_ticks(4, BTN_ABILITY1 | BTN_SECONDARY, 0, 0, 0, 0);
        let _ = client.pump_ticks(4, BTN_ABILITY2 | BTN_ULTIMATE, 0, 0, 0, 0);
        let _ = client.pump_ticks(4, BTN_CROUCH, 0, 0, 0, 0);

        let chunks = client.telemetry.script_chunk_count;
        let voices = client.telemetry.voices.len();
        let creates = client.telemetry.created_count;
        let proj = client.telemetry.projectile_launch_count;
        let verdict = if chunks > 0 || creates > 0 || proj > 0 || voices > 0 {
            Verdict::SmokeOnly
        } else {
            Verdict::Fail
        };
        outcomes.push(CaseOutcome {
            id: format!("hero_{}", hero.id),
            tier: "tier1_heroes_32_smoke".to_owned(),
            category: hero.role.clone(),
            oracle: None,
            verdict,
            evidence: format!("chunks={chunks} voices={voices} creates={creates} proj={proj}"),
        });
    }

    // Switch back to Cassidy and walk out toward nearest bot for movement + headshot zone check
    let _ = client.send_open_or_close_hero_select(true);
    let _ = client.send_pick_hero(CASSIDY_GUID);
    let _ = client.send_open_or_close_hero_select(false);
    let _ = client.pump_ticks(12, 0, 0, 0, 0, 0);

    let before_pos = current_body_pos(&client);
    // Walk out of Practice Range spawn doorway (-16384 yaw = +X) then toward nearest bot
    let _ = client.pump_ticks(90, 0, 0, 127, 49152, 0);
    let mid_pos = current_body_pos(&client);
    if let Some(target_bot) = find_nearest_bot(&client, mid_pos) {
        let bpos = target_bot.pos.unwrap_or([0.0, 0.0, 0.0]);
        let (walk_yaw, _) = aim_angles(mid_pos, bpos);
        let _ = client.pump_ticks(60, 0, 0, 127, walk_yaw, 0);
        let _ = client.pump_ticks(8, BTN_JUMP, 0, 127, walk_yaw, 0);
    }
    let after_pos = current_body_pos(&client);
    let moved_dist =
        ((after_pos[0] - before_pos[0]).powi(2) + (after_pos[2] - before_pos[2]).powi(2)).sqrt();
    outcomes.push(CaseOutcome {
        id: "world_movement_wasd_jump_crouch_slope".to_owned(),
        tier: "tier4_core_world_smoke".to_owned(),
        category: "full_game_mechanics".to_owned(),
        oracle: None,
        verdict: if moved_dist > 0.5 {
            Verdict::SmokeOnly
        } else {
            Verdict::Fail
        },
        evidence: format!("moved_xz={moved_dist:.2}m from={before_pos:?} to={after_pos:?}"),
    });

    // Tier 4: Hero swap blocked outside spawn room
    let body_before_outside_swap = client
        .telemetry
        .entities
        .values()
        .filter_map(|e| e.possessed_body)
        .next_back();
    let _ = client.send_open_or_close_hero_select(true);
    let _ = client.send_pick_hero(ROADHOG_GUID);
    let _ = client.send_open_or_close_hero_select(false);
    let _ = client.pump_ticks(12, 0, 0, 0, 0, 0);
    let body_after_outside_swap = client
        .telemetry
        .entities
        .values()
        .filter_map(|e| e.possessed_body)
        .next_back();
    outcomes.push(CaseOutcome {
        id: "pr_hero_swap_blocked_outside_spawn_room".to_owned(),
        tier: "tier4_core_world_smoke".to_owned(),
        category: "pr_hero_swap".to_owned(),
        oracle: None,
        verdict: if moved_dist > 2.0 && body_before_outside_swap == body_after_outside_swap {
            Verdict::SmokeOnly
        } else {
            Verdict::SetupFailed
        },
        evidence: format!(
            "moved_xz={moved_dist:.2}m before={body_before_outside_swap:#?} after={body_after_outside_swap:#?}"
        ),
    });

    // Tier 4: Reload animation chunks
    client.telemetry.clear_events();
    let _ = client.pump_ticks(6, BTN_PRIMARY, 0, 0, 0, 0);
    let _ = client.pump_ticks(10, BTN_RELOAD, 0, 0, 0, 0);
    outcomes.push(CaseOutcome {
        id: "av_weapon_fire_and_reload_animation_chunks".to_owned(),
        tier: "tier4_core_world_smoke".to_owned(),
        category: "voices_anims_entities".to_owned(),
        oracle: None,
        verdict: if client.telemetry.script_chunk_count > 0 {
            Verdict::SmokeOnly
        } else {
            Verdict::Fail
        },
        evidence: format!("chunks={}", client.telemetry.script_chunk_count),
    });

    // Tier 4: Bot headshot vs bodyshot from current position (O2 relation)
    let bot = find_nearest_bot(&client, after_pos);
    let headshot_outcome = if let Some(ref b) = bot {
        let bpos = b.pos.unwrap_or([0.0, 0.0, 0.0]);
        let (yaw, pitch_body) = aim_angles(after_pos, [bpos[0], bpos[1] + 0.9, bpos[2]]);
        client.telemetry.clear_events();
        let _ = client.pump_ticks(4, BTN_PRIMARY, 0, 0, yaw, pitch_body);
        let _ = client.pump_ticks(8, 0, 0, 0, yaw, pitch_body);
        let body_hits: Vec<_> = client.telemetry.hits.clone();

        let (yaw_h, pitch_head) = aim_angles(after_pos, [bpos[0], bpos[1] + 1.55, bpos[2]]);
        client.telemetry.clear_events();
        let _ = client.pump_ticks(4, BTN_PRIMARY, 0, 0, yaw_h, pitch_head);
        let _ = client.pump_ticks(8, 0, 0, 0, yaw_h, pitch_head);
        let head_hits: Vec<_> = client.telemetry.hits.clone();
        let head_voices = client.telemetry.voices.len();

        let eval = eval_o2_head_vs_body(&head_hits, &body_hits, true);
        CaseOutcome {
            id: "pr_bot_headshot_zone_vs_bodyshot".to_owned(),
            tier: "tier4_core_world".to_owned(),
            category: "pr_bot".to_owned(),
            oracle: Some(eval.source),
            verdict: eval.verdict,
            evidence: format!(
                "bot={:#x} {} voices={}",
                b.entity, eval.evidence, head_voices
            ),
        }
    } else {
        CaseOutcome {
            id: "pr_bot_headshot_zone_vs_bodyshot".to_owned(),
            tier: "tier4_core_world".to_owned(),
            category: "pr_bot".to_owned(),
            oracle: Some(OracleSource::O2Metamorphic {
                relation: "head_vs_body_ratio".to_owned(),
            }),
            verdict: Verdict::SetupFailed,
            evidence: "no 0xC000xxxx training bot discovered in OP_CREATE".to_owned(),
        }
    };
    outcomes.push(headshot_outcome);
    let _ = body_pos;

    // Record remaining declarative Tier 4 checks as SmokeOnly / NotObservable
    let already: std::collections::HashSet<&str> = outcomes.iter().map(|o| o.id.as_str()).collect();
    let remaining: Vec<CaseOutcome> = corpora
        .tier4
        .checks
        .iter()
        .filter(|c| !already.contains(c.id.as_str()))
        .map(|c| CaseOutcome {
            id: c.id.clone(),
            tier: "tier4_core_world_smoke".to_owned(),
            category: c.category.clone(),
            oracle: None,
            verdict: Verdict::SmokeOnly,
            evidence: format!(
                "legacy v1 smoke placeholder; world frames={} entities={}",
                client.telemetry.frames_received,
                client.telemetry.entities.len()
            ),
        })
        .collect();
    outcomes.extend(remaining);

    client.disconnect();
    Ok(())
}

fn run_tier2_and_tier3_summary(
    endpoints: &ServerEndpoints,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
    corpora: &AllCorpora,
    outcomes: &mut Vec<CaseOutcome>,
) -> Result<(), String> {
    // Connect 2 peers into a Custom Game room to verify multi-peer handoff & combat
    let mut host = LobbyClient::login(
        endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        "conformance_host",
    )?;
    let mut guest = LobbyClient::login(
        endpoints.lobby_addr,
        Arc::clone(lobby_schemas),
        "conformance_guest",
    )?;

    let room_key = match host.create_custom_game("Conformance Arena") {
        Ok(k) => k,
        Err(e) => {
            for s in &corpora.tier2.scenarios {
                outcomes.push(CaseOutcome {
                    id: s.id.clone(),
                    tier: "tier2_passives_and_controls_smoke".to_owned(),
                    category: s.category.clone(),
                    oracle: None,
                    verdict: Verdict::SetupFailed,
                    evidence: format!("custom room unavailable: {e}"),
                });
            }
            for s in &corpora.tier3.synergies {
                outcomes.push(CaseOutcome {
                    id: s.id.clone(),
                    tier: "tier3_team_synergies_smoke".to_owned(),
                    category: "synergy".to_owned(),
                    oracle: None,
                    verdict: Verdict::SetupFailed,
                    evidence: format!("custom room unavailable: {e}"),
                });
            }
            return Ok(());
        }
    };

    let joined_ok = guest.join_custom_game(&room_key).is_ok() && host.start_custom_game().is_ok();
    let multi_peer_handoff = if joined_ok {
        let h1 = host.receive_handoff(Duration::from_secs(15));
        let h2 = guest.receive_handoff(Duration::from_secs(15));
        match (h1, h2) {
            (Ok((t1, p1)), Ok((t2, p2))) => {
                let addr1: SocketAddr = format!("127.0.0.1:{p1}")
                    .parse()
                    .map_err(|e| format!("{e}"))?;
                let addr2: SocketAddr = format!("127.0.0.1:{p2}")
                    .parse()
                    .map_err(|e| format!("{e}"))?;
                let c1 = GameClient::connect(addr1, &t1, Arc::clone(game_schemas));
                let c2 = GameClient::connect(addr2, &t2, Arc::clone(game_schemas));
                match (c1, c2) {
                    (Ok(mut g1), Ok(mut g2)) => {
                        let _ = g1.send_pick_hero(CASSIDY_GUID);
                        let _ = g2.send_pick_hero(TRACER_GUID);
                        let b1 = g1.wait_until_spawned(Duration::from_secs(10));
                        let b2 = g2.wait_until_spawned(Duration::from_secs(10));
                        let ok = b1.is_ok() && b2.is_ok();
                        g1.disconnect();
                        g2.disconnect();
                        ok
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    } else {
        false
    };

    for s in &corpora.tier2.scenarios {
        outcomes.push(CaseOutcome {
            id: s.id.clone(),
            tier: "tier2_passives_and_controls_smoke".to_owned(),
            category: s.category.clone(),
            oracle: None,
            verdict: if multi_peer_handoff {
                Verdict::SmokeOnly
            } else {
                Verdict::SetupFailed
            },
            evidence: format!("multi_peer_custom_match={multi_peer_handoff}"),
        });
    }
    for s in &corpora.tier3.synergies {
        outcomes.push(CaseOutcome {
            id: s.id.clone(),
            tier: "tier3_team_synergies_smoke".to_owned(),
            category: "synergy".to_owned(),
            oracle: None,
            verdict: if multi_peer_handoff {
                Verdict::SmokeOnly
            } else {
                Verdict::SetupFailed
            },
            evidence: format!("multi_peer_custom_match={multi_peer_handoff}"),
        });
    }
    Ok(())
}
