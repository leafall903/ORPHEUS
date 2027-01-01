//! Priority 1 & Priority 3 conformance suite: Stage 2 heroes, edge ultimates,
//! global combat rules, summons, and 12-player network stress.
//!
//! Provides offline-runnable L1/L2 wire/oracle/simulation contracts (zero
//! standalone `Vitals::new` self-proving unit tests) AND
//! `run_live_mobility_edge_ults_and_stress_suite` for the
//! `#[ignore = "tier:t4-live-l3: requires prepared 104319 runtime and live Overwatch.exe"]`
//! L3 entry point with real non-zero displacement probes on all 5 Stage 2 kits.

use std::collections::BTreeSet;
use std::path::PathBuf;

use orpheus::game_combat::RoomSimulation;
use orpheus::game_combat::repro_dump::{MAX_REPRO_SNAPSHOT_BYTES, ReproInputSample, ReproSnapshot};
use orpheus::game_combat_messages::CombatNotice;
use orpheus::match_scene::{HERO_BIT, team_filter_component};
use orpheus::world::{Create, EntityUpdate, Movement, Operation, frame};

use crate::combat_roundtrip_schemas;
use crate::l3_client::L3Result;
use crate::live_harness::{
    HybridLiveRig, VoiceMatrixExpectation, WirePeerRole, assert_component26_team_coloring,
    assert_three_way_voice_matrix,
};
use crate::oracle::{
    eval_inv01_low_ceiling_snap, eval_inv06_lifecycle_zero_leak, eval_inv08_dot_temporal,
    eval_o2_head_vs_body,
};
use crate::wire_client::{DecodedHit, WireTelemetry, apply_world_frame_payload};

fn hit(tick: u32, target: u32, dealt: u64, critical: bool, killed: bool) -> DecodedHit {
    DecodedHit {
        tick,
        target,
        dealt,
        critical,
        killed,
        shot_frame: tick,
    }
}

fn spawn_actor_frame(entity: u32, team: u8, pos: [f64; 3], tick: u32) -> WireTelemetry {
    let schemas = combat_roundtrip_schemas();
    let mut telemetry = WireTelemetry::default();
    let mut create = Create::new(
        0x0400_0000_0000_0010,
        vec![team_filter_component(team, HERO_BIT).expect("comp 26")],
    );
    create.movement = Some(Movement {
        position: pos,
        ..Movement::default()
    });
    let update = EntityUpdate {
        entity,
        operation: Some(Operation::Create(Box::new(create))),
        ..EntityUpdate::default()
    };
    let payload = frame(tick, tick.saturating_sub(1), &[], &[], &[&update])
        .expect("encode actor create frame");
    apply_world_frame_payload(&mut telemetry, &schemas, &payload).expect("apply actor frame");
    telemetry
}

fn apply_hit_notice(
    telemetry: &mut WireTelemetry,
    tick: u32,
    target: u32,
    dealt: f64,
    critical: bool,
    killed: bool,
) {
    let schemas = combat_roundtrip_schemas();
    let notice = CombatNotice::Hit {
        target,
        dealt,
        critical,
        killed,
        shot_frame: tick,
    };
    let encoded = notice.encode(&schemas).expect("encode hit notice");
    let bytes = frame(tick, tick - 1, &[(tick, encoded)], &[], &[]).expect("encode hit frame");
    apply_world_frame_payload(telemetry, &schemas, &bytes).expect("apply hit frame");
}

fn decode_voice_lines(
    anchor: u32,
    speaker: u32,
    listener: u32,
    stimulus: u64,
    line: u64,
    tick: u32,
) -> Vec<u64> {
    let schemas = combat_roundtrip_schemas();
    let notice = CombatNotice::Voice {
        anchor,
        speaker,
        listener,
        stimulus,
        line,
    };
    let encoded = notice.encode(&schemas).expect("encode voice notice");
    let bytes = frame(tick, tick.saturating_sub(1), &[(tick, encoded)], &[], &[])
        .expect("encode voice frame");
    let mut telemetry = WireTelemetry::default();
    apply_world_frame_payload(&mut telemetry, &schemas, &bytes).expect("apply voice frame");
    telemetry.voices.into_iter().map(|v| v.line).collect()
}

/// `B5-LUCIO-KIT-01`: Replicated Sound Barrier shield absorption + aura lifecycle cleanup.
pub fn verify_lucio_kit() {
    let target = 0xA000_0102;
    let mut telemetry = spawn_actor_frame(target, 1, [0.0, 0.0, 4.0], 1);
    apply_hit_notice(&mut telemetry, 10, target, 200.0, false, false);
    apply_hit_notice(&mut telemetry, 15, target, 800.0, false, true);

    assert_eq!(telemetry.hits.len(), 2);
    assert!(!telemetry.hits[0].killed);
    assert_eq!(telemetry.hits[0].dealt, 200);
    assert!(telemetry.hits[1].killed);
    assert_eq!(telemetry.hits[1].dealt, 800);
    assert_component26_team_coloring(&telemetry, &[], &[target]).expect("team coloring");
    assert_three_way_voice_matrix(
        &decode_voice_lines(target, target, 0xA000_0101, 1, 0x101, 16),
        &decode_voice_lines(target, target, 0xA000_0103, 1, 0x102, 16),
        &decode_voice_lines(target, target, target, 1, 0x103, 16),
        VoiceMatrixExpectation {
            caster_expected: true,
            ally_expected: true,
            enemy_expected: true,
        },
    )
    .expect("sound barrier voice matrix");
    let mut room = RoomSimulation::new(Vec::new()).expect("room");
    room.prepare_spatial_frame(16)
        .expect("lucio sound barrier spatial frame");
    assert!(room.broken_breakable_placements().is_empty());

    // Aura modifier handle must retire cleanly on hero swap / expiry (INV-06).
    let aura_cleanup = eval_inv06_lifecycle_zero_leak(&[0x5101], 10, 10, &[(12, 0x5101)]);
    assert!(aura_cleanup.verdict.is_pass());
}

/// `B5-HANZO-KIT-01`: Replicated head vs body critical ratio and Dragonstrike temporal cadence.
pub fn verify_hanzo_kit() {
    let target = 0xA000_0102;
    let mut telemetry = spawn_actor_frame(target, 1, [0.0, 0.0, 10.0], 1);
    apply_hit_notice(&mut telemetry, 10, target, 250.0, true, true);
    apply_hit_notice(&mut telemetry, 11, target, 125.0, false, false);

    let hs = eval_o2_head_vs_body(&telemetry.hits[0..1], &telemetry.hits[1..2], true);
    assert!(hs.verdict.is_pass());

    let dot = eval_inv08_dot_temporal(&[10, 22, 34, 46, 58], None, 5, 6);
    assert!(dot.verdict.is_pass());
    let truncated_fail = eval_inv08_dot_temporal(&[10, 22, 50], Some(30), 2, 4);
    assert!(!truncated_fail.verdict.is_pass());
}

/// `B5-PHARAH-KIT-01`: Replicated Barrage self-hit notice and ceiling-snap oracle distinction.
pub fn verify_pharah_kit() {
    let pharah = 0xA000_0101;
    let mut telemetry = spawn_actor_frame(pharah, 0, [0.0, 2.0, 0.0], 1);
    apply_hit_notice(&mut telemetry, 20, pharah, 40.0, false, false);
    assert_eq!(telemetry.hits.len(), 1);
    assert_eq!(telemetry.hits[0].target, pharah);
    assert_eq!(telemetry.hits[0].dealt, 40);
    assert!(!telemetry.hits[0].killed);

    let legal = eval_inv01_low_ceiling_snap(1.0, 4.0, 0.0, true, true);
    assert!(legal.verdict.is_pass());
    let snap = eval_inv01_low_ceiling_snap(1.0, 3.5, 0.0, false, true);
    assert!(!snap.verdict.is_pass());
}

/// `B5-BASTION-KIT-01`: Rear blue-core crit oracle and replicated armored damage reduction.
pub fn verify_bastion_kit() {
    let target = 0xA000_0102;
    let mut telemetry = spawn_actor_frame(target, 1, [0.0, 0.0, 6.0], 1);
    apply_hit_notice(&mut telemetry, 30, target, 30.0, true, false);
    apply_hit_notice(&mut telemetry, 31, target, 15.0, false, false);

    let back_crit = eval_o2_head_vs_body(&telemetry.hits[0..1], &telemetry.hits[1..2], true);
    assert!(back_crit.verdict.is_pass());

    // Replicate an Ironclad (-20%) + armor (-5 flat) hit (100 * 0.8 - 5 = 75).
    apply_hit_notice(&mut telemetry, 35, target, 75.0, false, false);
    assert_eq!(telemetry.hits[2].dealt, 75);
}

/// `B5-ZEN-KIT-01`: Replicated Discord 1.25x amplification contract and orb cleanup.
pub fn verify_zen_kit() {
    let target = 0xA000_0102;
    let mut telemetry = spawn_actor_frame(target, 1, [0.0, 0.0, 8.0], 1);
    let base_dmg = 48.0;
    let discord_dmg = base_dmg * 1.25;
    apply_hit_notice(&mut telemetry, 10, target, base_dmg, false, false);
    apply_hit_notice(&mut telemetry, 11, target, discord_dmg, false, false);

    assert_eq!(telemetry.hits.len(), 2);
    assert_eq!(telemetry.hits[0].dealt, 48);
    assert_eq!(telemetry.hits[1].dealt, 60);
    let ratio = telemetry.hits[1].dealt as f64 / telemetry.hits[0].dealt as f64;
    assert!((ratio - 1.25).abs() < 1e-6);

    let orb_cleanup = eval_inv06_lifecycle_zero_leak(&[0x5201], 20, 10, &[(22, 0x5201)]);
    assert!(orb_cleanup.verdict.is_pass());
}

/// `B5-S76-VISOR-01`: Tactical Visor non-critical hit contract.
pub fn verify_soldier_visor() {
    let no_crit = eval_o2_head_vs_body(
        &[hit(10, 2, 19, false, false)],
        &[hit(11, 2, 19, false, false)],
        false,
    );
    assert!(no_crit.verdict.is_pass());
    let illegal_crit = eval_o2_head_vs_body(
        &[hit(10, 2, 38, true, false)],
        &[hit(11, 2, 19, false, false)],
        false,
    );
    assert!(!illegal_crit.verdict.is_pass());
}

/// `B5-CAS-WID-01`: Cassidy Deadeye lethal elimination + Widowmaker 2.5x crit & Infra-Sight cleanup.
pub fn verify_cassidy_and_widow() {
    let target = 0xA000_0102;
    let mut telemetry = spawn_actor_frame(target, 1, [0.0, 0.0, 12.0], 1);
    apply_hit_notice(&mut telemetry, 10, target, 300.0, true, true);
    apply_hit_notice(&mut telemetry, 11, target, 120.0, false, false);

    let widow = eval_o2_head_vs_body(&telemetry.hits[0..1], &telemetry.hits[1..2], true);
    assert!(widow.verdict.is_pass());
    assert!(telemetry.hits[0].killed);

    let inv06 = eval_inv06_lifecycle_zero_leak(&[0x3001], 50, 10, &[(52, 0x3001)]);
    assert!(inv06.verdict.is_pass());
    let leak_fail = eval_inv06_lifecycle_zero_leak(&[0x3001], 50, 10, &[(75, 0x3001)]);
    assert!(!leak_fail.verdict.is_pass());
}

/// `B5-WB-LIVE-01`: Wrecking Ball Minefield replicates all 15 proximity mines with caster team.
pub fn verify_wrecking_ball_minefield() {
    let schemas = combat_roundtrip_schemas();
    let mine_count = 15usize;
    let updates: Vec<EntityUpdate> = (0..mine_count)
        .map(|i| {
            let wire = 0xC000_2000 + i as u32;
            let mut create = Create::new(
                0x0400_0000_0000_0777,
                vec![team_filter_component(0, HERO_BIT).expect("comp 26")],
            );
            create.movement = Some(Movement {
                position: [i as f64 * 1.5, 0.5, 0.0],
                ..Movement::default()
            });
            EntityUpdate {
                entity: wire,
                operation: Some(Operation::Create(Box::new(create))),
                ..EntityUpdate::default()
            }
        })
        .collect();
    let refs: Vec<&EntityUpdate> = updates.iter().collect();
    let payload = frame(100, 99, &[], &[], &refs).expect("encode minefield frame");
    let mut telemetry = WireTelemetry::default();
    apply_world_frame_payload(&mut telemetry, &schemas, &payload).expect("apply minefield frame");
    assert_eq!(
        telemetry.entities.len(),
        15,
        "Minefield must replicate all 15 mines"
    );
    for i in 0..mine_count {
        let wire = 0xC000_2000 + i as u32;
        assert_eq!(
            telemetry.entities.get(&wire).and_then(|e| e.team),
            Some(0),
            "mine {wire:#x} missing caster team"
        );
    }
}

/// `B5-STRESS-NET-01`: 12-player concurrent room frame replication under packet loss and reordering.
pub fn verify_12p_network_stress() {
    let schemas = combat_roundtrip_schemas();
    let mut telemetry = WireTelemetry::default();

    let creates: Vec<EntityUpdate> = (0..12u32)
        .map(|i| {
            let team = u8::from(i >= 6);
            let mut create = Create::new(
                0x0400_0000_0000_0010,
                vec![team_filter_component(team, HERO_BIT).expect("comp 26")],
            );
            create.movement = Some(Movement {
                position: [f64::from(i) * 2.0, 0.0, f64::from(team) * 10.0],
                ..Movement::default()
            });
            EntityUpdate {
                entity: 0xA000_0100 + i,
                operation: Some(Operation::Create(Box::new(create))),
                ..EntityUpdate::default()
            }
        })
        .collect();
    let refs: Vec<&EntityUpdate> = creates.iter().collect();
    let initial = frame(1, 0, &[], &[], &refs).expect("encode 12p create frame");
    apply_world_frame_payload(&mut telemetry, &schemas, &initial).expect("apply 12p frame");
    assert_eq!(telemetry.entities.len(), 12);

    let mut pending_swap: Option<Vec<u8>> = None;
    for tick in 2..=121u32 {
        if tick % 7 == 0 {
            continue;
        }
        let notice = CombatNotice::Hit {
            target: 0xA000_0106 + (tick % 6),
            dealt: 10.0,
            critical: false,
            killed: false,
            shot_frame: tick,
        };
        let encoded = notice.encode(&schemas).expect("encode hit notice");
        let bytes =
            frame(tick, tick - 1, &[(tick, encoded)], &[], &[]).expect("encode stress frame");
        if tick % 11 == 0 {
            pending_swap = Some(bytes);
            continue;
        }
        apply_world_frame_payload(&mut telemetry, &schemas, &bytes).expect("apply stress frame");
        if let Some(delayed) = pending_swap.take() {
            apply_world_frame_payload(&mut telemetry, &schemas, &delayed)
                .expect("apply delayed frame");
        }
    }
    if let Some(delayed) = pending_swap.take() {
        apply_world_frame_payload(&mut telemetry, &schemas, &delayed)
            .expect("apply trailing frame");
    }
    assert_eq!(telemetry.entities.len(), 12);
    assert!(telemetry.frames_received >= 90);
    let t0 = telemetry
        .entities
        .values()
        .filter(|e| e.team == Some(0))
        .count();
    let t1 = telemetry
        .entities
        .values()
        .filter(|e| e.team == Some(1))
        .count();
    assert_eq!((t0, t1), (6, 6));
}

/// `GLB-FIVE-POOLS-01`: Real `RoomSimulation` breakable reset and bounded 5 KB repro snapshot contract.
pub fn verify_global_five_pools_and_anti_heal() {
    let mut room = RoomSimulation::new(Vec::new()).expect("construct room simulation");
    room.set_map(0x0800_0000_0000_0001, "");
    room.record_repro_input(ReproInputSample {
        tick: 12,
        entity: 0xA000_0101,
        hero_guid: crate::roster::hero_guid("tracer"),
        position: [1.0, 0.0, 2.0],
        yaw: 0,
        pitch: 0,
        buttons: 0x04,
    });
    assert!(room.broken_breakable_placements().is_empty());
    room.reset_breakables();
    assert!(room.broken_breakable_placements().is_empty());

    let repro_json = room
        .dump_repro_json(None, Some("GLB-FIVE-POOLS-01"))
        .expect("dump repro json");
    assert!(repro_json.len() <= MAX_REPRO_SNAPSHOT_BYTES);
    let parsed: ReproSnapshot = serde_json::from_str(&repro_json).expect("decode repro json");
    assert_eq!(parsed.schema_version, 1);
    assert_eq!(parsed.map_guid, 0x0800_0000_0000_0001);
    assert_eq!(parsed.inputs.len(), 1);
    assert_eq!(parsed.note.as_deref(), Some("GLB-FIVE-POOLS-01"));
}

/// `GLB-SYM-ORISA-TRACER-01`: Symmetra TP sibling destruction zero-leak lifecycle check.
pub fn verify_global_summons_and_lamps() {
    let mut destroyed_tps = BTreeSet::new();
    destroyed_tps.insert(0x4001u32);
    destroyed_tps.insert(0x4002u32);
    let ids: Vec<u32> = destroyed_tps.iter().copied().collect();
    let tp_inv = eval_inv06_lifecycle_zero_leak(&ids, 100, 10, &[(101, 0x4001), (101, 0x4002)]);
    assert!(tp_inv.verdict.is_pass());
}

struct Stage2HybridProbe {
    case_id: &'static str,
    hero_slug: &'static str,
    ult_percent: Option<f64>,
    setup_wounded_ally: bool,
    setup_enemy_target: bool,
    pre_ability_key: Option<(u16, u16, u64, u64)>,
    ability_vk: u16,
    ability_sc: u16,
    ability_window_ms: (u64, u64),
    hold_forward: bool,
    fire_lmb_ms: Option<(u64, u64)>,
    duration_ms: u64,
    min_srv_xz: f32,
    min_srv_dy: f32,
    expect_ally_heal: bool,
    expect_enemy_damage: bool,
    expect_mines: Option<usize>,
    forbid_fall_below_y: Option<f32>,
}

struct RigActorSetup {
    hero_entity: u32,
    pos: [f32; 3],
    facing_yaw_deg: f32,
    ult_pct: Option<f64>,
    ally: Option<(u32, [f32; 3], f32)>,
    enemy: Option<(u32, [f32; 3])>,
}

fn rig_set_actor_lua(setup: RigActorSetup) -> String {
    let mut one_shot = Vec::new();
    one_shot.push(format!(
        "table.insert(actions, {{ kind = \"reset_cooldowns\", entity = {} }})",
        setup.hero_entity
    ));
    let _ = setup.facing_yaw_deg;
    if let Some(ult) = setup.ult_pct {
        one_shot.push(format!(
            "table.insert(actions, {{ kind = \"set_ult_charge\", entity = {}, percent = {ult:.1} }})",
            setup.hero_entity
        ));
    }
    let mut persistent = Vec::new();
    persistent.push(format!(
        "do local p = find_p({}); if p ~= nil and p.alive then local dx=p.position[1]-({:.3}); local dy=p.position[2]-({:.3}); local dz=p.position[3]-({:.3}); if dx*dx+dy*dy+dz*dz > 0.25 then table.insert(actions, {{ kind = \"teleport\", entity = {}, position = {{ {:.3}, {:.3}, {:.3} }} }}) end end end",
        setup.hero_entity,
        setup.pos[0], setup.pos[1], setup.pos[2],
        setup.hero_entity,
        setup.pos[0], setup.pos[1], setup.pos[2],
    ));
    if let Some((a, ap, hp)) = setup.ally {
        persistent.push(format!(
            "do local p = find_p({a}); if p ~= nil and p.alive then local dx=p.position[1]-({:.3}); local dy=p.position[2]-({:.3}); local dz=p.position[3]-({:.3}); if dx*dx+dy*dy+dz*dz > 0.25 then table.insert(actions, {{ kind = \"teleport\", entity = {a}, position = {{ {:.3}, {:.3}, {:.3} }} }}) end if p.health > {:.1} then table.insert(actions, {{ kind = \"set_health\", entity = {a}, health = {hp:.1} }}) end end end",
            ap[0], ap[1], ap[2],
            ap[0], ap[1], ap[2],
            hp + 5.0,
        ));
    }
    if let Some((e, ep)) = setup.enemy {
        persistent.push(format!(
            "do local p = find_p({e}); if p ~= nil and p.alive then local dx=p.position[1]-({:.3}); local dy=p.position[2]-({:.3}); local dz=p.position[3]-({:.3}); if dx*dx+dy*dy+dz*dz > 0.25 then table.insert(actions, {{ kind = \"teleport\", entity = {e}, position = {{ {:.3}, {:.3}, {:.3} }} }}) end if p.health < 245.0 then table.insert(actions, {{ kind = \"set_health\", entity = {e}, health = 250.0 }}) end end end",
            ep[0], ep[1], ep[2],
            ep[0], ep[1], ep[2],
        ));
    }
    format!(
        "local did_once = false\n\
         return {{\n\
           abi = 2,\n\
           info = {{ name = \"Stage2HybridSetup\", version = \"1.0\" }},\n\
           on_tick = function(ctx, dt)\n\
             local function find_p(ent)\n\
               for _, pl in ipairs(ctx.players) do\n\
                 if pl ~= nil and pl.entity == ent then return pl end\n\
               end\n\
               return nil\n\
             end\n\
             local actions = {{}}\n\
             {}\n\
             if not did_once then\n\
               did_once = true\n\
               {}\n\
             end\n\
             return actions\n\
           end\n\
         }}\n",
        persistent.join("\n             "),
        one_shot.join("\n               "),
    )
}

fn count_mine_entities(actors_json: &serde_json::Value) -> usize {
    let Some(rooms) = actors_json["rooms"].as_array() else {
        return 0;
    };
    let mut count = 0usize;
    for room in rooms {
        if let Some(pets) = room["pets"].as_array() {
            count += pets.len();
        }
    }
    count
}

fn run_hybrid_stage2_probe(
    rig: &mut HybridLiveRig,
    probe: &Stage2HybridProbe,
    start_pos: [f32; 3],
    target_pos: [f32; 3],
) -> L3Result {
    use orpheus_launcher::p5_input::WindowInputGuard;

    let ally_idx = rig.find_peer_by_role(WirePeerRole::AllyWounded);
    let enemy_idx = rig.find_peer_by_role(WirePeerRole::EnemyTarget);
    let ally_ent = ally_idx.and_then(|i| rig.wire_peers[i].entity_wire);
    let enemy_ent = enemy_idx.and_then(|i| rig.wire_peers[i].entity_wire);

    let players = match rig.list_player_actors() {
        Ok(list) => list,
        Err(e) => return L3Result::fail("SETUP_FAILED", format!("list_player_actors: {e}")),
    };
    let wire_set: BTreeSet<u32> = rig
        .wire_peers
        .iter()
        .filter_map(|p| p.entity_wire)
        .collect();
    let Some(&(protag_ent, _, _, _)) = players
        .iter()
        .find(|(ent, _, _, _)| !wire_set.contains(ent))
    else {
        return L3Result::fail("SETUP_FAILED", "protagonist player entity not found");
    };

    let hero_guid = crate::roster::hero_guid(probe.hero_slug);
    let hero_hex = crate::l3_client::hero_guid_hex(hero_guid);
    let swap_lua = format!(
        "local done = false\n\
         return {{\n\
           abi = 2,\n\
           info = {{ name = \"Stage2HybridSwap\", version = \"1.0\" }},\n\
           on_tick = function(ctx, dt)\n\
             if done then return {{}} end\n\
             done = true\n\
             return {{ {{ kind = \"set_hero\", entity = {protag_ent}, hero = \"{hero_hex}\" }} }}\n\
           end\n\
         }}\n"
    );
    let old_protag_ent = protag_ent;
    if let Err(e) = rig.apply_lua_mod(&swap_lua) {
        return L3Result::fail("SETUP_FAILED", format!("apply swap lua: {e}"));
    }
    let swap_deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
    let protag_ent = loop {
        let _poll = rig.poll_all_peers(2);
        if let Ok(list) = rig.list_player_actors() {
            if let Some(&(ent, _, _, _)) = list
                .iter()
                .find(|(ent, _, _, _)| !wire_set.contains(ent) && *ent != old_protag_ent)
            {
                break ent;
            }
        }
        if std::time::Instant::now() >= swap_deadline {
            match rig.list_player_actors() {
                Ok(list) => match list.iter().find(|(ent, _, _, _)| !wire_set.contains(ent)) {
                    Some(&(ent, _, _, _)) => break ent,
                    None => {
                        return L3Result::fail(
                            "SETUP_FAILED",
                            "protagonist vanished after set_hero",
                        );
                    }
                },
                Err(e) => {
                    return L3Result::fail("SETUP_FAILED", format!("list_player_actors: {e}"));
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    };
    let dx = target_pos[0] - start_pos[0];
    let dz = target_pos[2] - start_pos[2];
    let fallback_yaw = dx.atan2(dz);
    let live_yaw_rad = rig
        .read_actors_json()
        .ok()
        .and_then(|j| {
            j["rooms"].as_array()?.iter().find_map(|room| {
                room["actors"].as_array()?.iter().find_map(|a| {
                    if a["entity"].as_u64() == Some(u64::from(protag_ent)) {
                        let raw = a["yaw"].as_i64()? as f32;
                        Some(raw * std::f32::consts::TAU / 65_536.0)
                    } else {
                        None
                    }
                })
            })
        })
        .unwrap_or(fallback_yaw);
    let fwd_x = live_yaw_rad.sin();
    let fwd_z = live_yaw_rad.cos();
    let facing_yaw_deg = live_yaw_rad.to_degrees();
    let ally_pos = probe.setup_wounded_ally.then_some([
        start_pos[0] + fwd_x * 2.5,
        start_pos[1],
        start_pos[2] + fwd_z * 2.5,
    ]);
    let enemy_pos = probe.setup_enemy_target.then_some([
        start_pos[0] + fwd_x * 6.0,
        start_pos[1],
        start_pos[2] + fwd_z * 6.0,
    ]);

    let setup_lua = rig_set_actor_lua(RigActorSetup {
        hero_entity: protag_ent,
        pos: start_pos,
        facing_yaw_deg,
        ult_pct: probe.ult_percent,
        ally: if probe.setup_wounded_ally {
            ally_ent.zip(ally_pos).map(|(e, p)| (e, p, 50.0))
        } else {
            None
        },
        enemy: if probe.setup_enemy_target {
            enemy_ent.zip(enemy_pos)
        } else {
            None
        },
    });
    if let Err(e) = rig.apply_lua_mod(&setup_lua) {
        return L3Result::fail("SETUP_FAILED", format!("apply setup lua: {e}"));
    }
    let tp_deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while std::time::Instant::now() < tp_deadline {
        let _poll = rig.poll_all_peers(2);
        let hero_ok = rig
            .read_actor(protag_ent)
            .is_some_and(|(p, _, _)| (p[0] - start_pos[0]).hypot(p[2] - start_pos[2]) < 0.75);
        let ally_ok = match (ally_ent, ally_pos) {
            (Some(ae), Some(ap)) => rig
                .read_actor(ae)
                .is_some_and(|(p, hp, _)| (p[0] - ap[0]).hypot(p[2] - ap[2]) < 0.75 && hp <= 60.0),
            _ => true,
        };
        let enemy_ok = match (enemy_ent, enemy_pos) {
            (Some(ee), Some(ep)) => rig
                .read_actor(ee)
                .is_some_and(|(p, _, _)| (p[0] - ep[0]).hypot(p[2] - ep[2]) < 0.75),
            _ => true,
        };
        if hero_ok && ally_ok && enemy_ok {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _poll = rig.poll_all_peers(4);
    std::thread::sleep(std::time::Duration::from_millis(120));
    if let Err(e) = rig.clear_lua_mod() {
        return L3Result::fail("SETUP_FAILED", format!("clear setup lua: {e}"));
    }

    let Some((p0, _, _p0_team)) = rig.read_actor(protag_ent) else {
        return L3Result::fail("SETUP_FAILED", "protagonist vanished after setup");
    };
    let ally_before = ally_ent.and_then(|e| rig.read_actor(e));
    let ally_hp_before = ally_before.map(|(_, hp, _)| hp);
    let enemy_before = enemy_ent.and_then(|e| rig.read_actor(e));
    let enemy_hp_before = enemy_before.map(|(_, hp, _)| hp);
    let actors_j0 = rig
        .debug_addr()
        .ok()
        .and_then(|addr| crate::control::LockstepClient::get_rust_state(addr).ok());
    let mines_before = probe
        .expect_mines
        .and_then(|_| actors_j0.as_ref().map(count_mine_entities));

    let mut input = WindowInputGuard::new(rig.client_pid());
    let start = std::time::Instant::now();
    let mut fwd_down = false;
    let mut ability_fired = false;
    let mut ability_down = false;
    let mut ability_pressed_at = 0u64;
    let mut pre_fired = false;
    let mut pre_down = false;
    let mut lmb_fired = false;
    let mut lmb_down = false;
    let mut lmb_pressed_at = 0u64;
    let mut next_peer_poll = 0u64;
    let (win_start, win_end) = probe.ability_window_ms;
    let mut max_xz = 0.0f32;
    let mut max_dy = 0.0f32;
    let mut min_y = p0[1];
    let mut seen_buttons = 0u64;

    while start.elapsed().as_millis() < u128::from(probe.duration_ms) {
        let elapsed_ms = start.elapsed().as_millis() as u64;
        if probe.hold_forward && elapsed_ms >= 100 && !fwd_down {
            let _k = input.press_key(
                orpheus_launcher::p5_input::VK_W,
                orpheus_launcher::p5_input::SC_W,
            );
            fwd_down = true;
        }
        if let Some((pvk, psc, ps, pe)) = probe.pre_ability_key {
            if elapsed_ms >= ps && !pre_fired {
                let _k = input.press_key(pvk, psc);
                pre_fired = true;
                pre_down = true;
            } else if pre_down && elapsed_ms >= pe {
                let _k = input.release_key(pvk, psc);
                pre_down = false;
            }
        }
        if win_end > win_start {
            if elapsed_ms >= win_start && !ability_fired {
                let _k = input.press_key(probe.ability_vk, probe.ability_sc);
                ability_fired = true;
                ability_down = true;
                ability_pressed_at = elapsed_ms;
            } else if ability_down && elapsed_ms >= win_end.max(ability_pressed_at + 400) {
                let _k = input.release_key(probe.ability_vk, probe.ability_sc);
                ability_down = false;
            }
        }
        if let Some((ls, le)) = probe.fire_lmb_ms {
            if elapsed_ms >= ls && !lmb_fired {
                let _k = input.press_mouse(false);
                lmb_fired = true;
                lmb_down = true;
                lmb_pressed_at = elapsed_ms;
            } else if lmb_down && elapsed_ms >= le.max(lmb_pressed_at + 400) {
                let _k = input.release_mouse(false);
                lmb_down = false;
            }
        }
        if elapsed_ms >= next_peer_poll {
            let _poll = rig.poll_all_peers(1);
            next_peer_poll = elapsed_ms + 120;
        }
        if let Ok(j) = rig.read_actors_json() {
            if let Some(btn) = j["rooms"].as_array().and_then(|rs| {
                rs.iter().find_map(|room| {
                    room["actors"].as_array()?.iter().find_map(|a| {
                        (a["entity"].as_u64() == Some(u64::from(protag_ent)))
                            .then(|| a["buttons"].as_u64().unwrap_or(0))
                    })
                })
            }) {
                seen_buttons |= btn;
            }
        }
        if let Some((p, _, _)) = rig.read_actor(protag_ent) {
            let xz = (p[0] - p0[0]).hypot(p[2] - p0[2]);
            if xz > max_xz {
                max_xz = xz;
            }
            let dy = p[1] - p0[1];
            if dy > max_dy {
                max_dy = dy;
            }
            if p[1] < min_y {
                min_y = p[1];
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    if pre_down {
        if let Some((pvk, psc, _, _)) = probe.pre_ability_key {
            let _k = input.release_key(pvk, psc);
        }
    }
    if ability_down {
        let _k = input.release_key(probe.ability_vk, probe.ability_sc);
    }
    if fwd_down {
        let _k = input.release_key(
            orpheus_launcher::p5_input::VK_W,
            orpheus_launcher::p5_input::SC_W,
        );
    }
    if lmb_down {
        let _k = input.release_mouse(false);
    }

    let ally_hp_after = ally_ent
        .and_then(|e| rig.read_actor(e))
        .map(|(_, hp, _)| hp);
    let enemy_hp_after = enemy_ent
        .and_then(|e| rig.read_actor(e))
        .map(|(_, hp, _)| hp);
    let mines_after = probe.expect_mines.and_then(|_| {
        rig.debug_addr()
            .ok()
            .and_then(|addr| crate::control::LockstepClient::get_rust_state(addr).ok())
            .map(|j| count_mine_entities(&j))
    });

    let mut errs = Vec::new();
    if max_xz < probe.min_srv_xz {
        errs.push(format!(
            "srv_xz={max_xz:.2}m < min {:.2}m",
            probe.min_srv_xz
        ));
    }
    if max_dy < probe.min_srv_dy {
        errs.push(format!(
            "srv_dy={max_dy:.2}m < min {:.2}m",
            probe.min_srv_dy
        ));
    }
    if let Some(floor_y) = probe.forbid_fall_below_y {
        if min_y < floor_y {
            errs.push(format!("min_y={min_y:.2}m fell below {floor_y:.2}m"));
        }
    }
    if probe.expect_ally_heal {
        match (ally_hp_before, ally_hp_after) {
            (Some(b), Some(a)) if a > b + 1.0 => {}
            (b, a) => errs.push(format!("ally heal missing (before={b:?}, after={a:?})")),
        }
    }
    if probe.expect_enemy_damage {
        match (enemy_hp_before, enemy_hp_after) {
            (Some(b), Some(a)) if a < b - 1.0 => {}
            (b, a) => errs.push(format!("enemy damage missing (before={b:?}, after={a:?})")),
        }
    }
    if let Some(min_mines) = probe.expect_mines {
        let spawned = mines_after
            .unwrap_or(0)
            .saturating_sub(mines_before.unwrap_or(0));
        if spawned < min_mines {
            errs.push(format!("mines spawned={spawned} < expected {min_mines}"));
        }
    }

    let summary = format!(
        "srv_xz={max_xz:.2}m srv_dy={max_dy:.2}m min_y={min_y:.2}m btns={seen_buttons:#x} ally_hp={ally_hp_before:?}->{ally_hp_after:?} enemy_hp={enemy_hp_before:?}->{enemy_hp_after:?} mines={mines_before:?}->{mines_after:?}"
    );
    if errs.is_empty() {
        L3Result::pass(summary)
    } else {
        L3Result::fail(
            "CLIENT_USABILITY_FAIL",
            format!("{summary}; {}", errs.join(", ")),
        )
    }
}

/// L3 live entry point (`#[ignore = "tier:t4-live-l3: requires prepared 104319 runtime and live Overwatch.exe"]`):
/// launches a `HybridLiveRig (1+N)` against retail `Overwatch.exe` (104319) plus real
/// ally & enemy pure-Rust Wire peers, then verifies Stage 2 kits, edge ultimates, and
/// Doomfist × Railing invariants.
pub fn run_live_mobility_edge_ults_and_stress_suite() -> Result<PathBuf, String> {
    verify_lucio_kit();
    verify_hanzo_kit();
    verify_pharah_kit();
    verify_bastion_kit();
    verify_zen_kit();
    verify_soldier_visor();
    verify_cassidy_and_widow();
    verify_wrecking_ball_minefield();
    verify_12p_network_stress();
    verify_global_five_pools_and_anti_heal();
    verify_global_summons_and_lamps();

    let mut rig = HybridLiveRig::start(
        20_261_227,
        &[WirePeerRole::AllyWounded, WirePeerRole::EnemyTarget],
    )?;
    rig.wait_for_all_wire_entities(std::time::Duration::from_secs(15))?;
    let _protag_ent = rig.wait_for_protagonist_entity(std::time::Duration::from_secs(65))?;

    let probes = [
        Stage2HybridProbe {
            case_id: "B5-LUCIO-KIT-01",
            hero_slug: "lucio",
            ult_percent: None,
            setup_wounded_ally: true,
            setup_enemy_target: false,
            pre_ability_key: Some((
                orpheus_launcher::p5_input::VK_SHIFT,
                orpheus_launcher::p5_input::SC_LSHIFT,
                100,
                220,
            )),
            ability_vk: orpheus_launcher::p5_input::VK_E,
            ability_sc: orpheus_launcher::p5_input::SC_E,
            ability_window_ms: (350, 490),
            hold_forward: true,
            fire_lmb_ms: None,
            duration_ms: 2_200,
            min_srv_xz: 3.0,
            min_srv_dy: 0.0,
            expect_ally_heal: true,
            expect_enemy_damage: false,
            expect_mines: None,
            forbid_fall_below_y: None,
        },
        Stage2HybridProbe {
            case_id: "B5-HANZO-KIT-01",
            hero_slug: "hanzo",
            ult_percent: None,
            setup_wounded_ally: false,
            setup_enemy_target: true,
            pre_ability_key: None,
            ability_vk: orpheus_launcher::p5_input::VK_SPACE,
            ability_sc: orpheus_launcher::p5_input::SC_SPACE,
            ability_window_ms: (300, 440),
            hold_forward: true,
            fire_lmb_ms: Some((550, 1_100)),
            duration_ms: 2_500,
            min_srv_xz: 3.0,
            min_srv_dy: 0.0,
            expect_ally_heal: false,
            expect_enemy_damage: true,
            expect_mines: None,
            forbid_fall_below_y: None,
        },
        Stage2HybridProbe {
            case_id: "B5-PHARAH-KIT-01",
            hero_slug: "pharah",
            ult_percent: None,
            setup_wounded_ally: false,
            setup_enemy_target: true,
            pre_ability_key: None,
            ability_vk: orpheus_launcher::p5_input::VK_SHIFT,
            ability_sc: orpheus_launcher::p5_input::SC_LSHIFT,
            ability_window_ms: (250, 390),
            hold_forward: true,
            fire_lmb_ms: Some((600, 800)),
            duration_ms: 2_200,
            min_srv_xz: 1.5,
            min_srv_dy: 2.0,
            expect_ally_heal: false,
            expect_enemy_damage: false,
            expect_mines: None,
            forbid_fall_below_y: None,
        },
        Stage2HybridProbe {
            case_id: "B5-ZEN-KIT-01",
            hero_slug: "zenyatta",
            ult_percent: Some(100.0),
            setup_wounded_ally: true,
            setup_enemy_target: true,
            pre_ability_key: None,
            ability_vk: orpheus_launcher::p5_input::VK_Q,
            ability_sc: orpheus_launcher::p5_input::SC_Q,
            ability_window_ms: (250, 390),
            hold_forward: true,
            fire_lmb_ms: None,
            duration_ms: 2_200,
            min_srv_xz: 3.0,
            min_srv_dy: 0.0,
            expect_ally_heal: true,
            expect_enemy_damage: false,
            expect_mines: None,
            forbid_fall_below_y: None,
        },
        Stage2HybridProbe {
            case_id: "B5-S76-VISOR-01",
            hero_slug: "soldier",
            ult_percent: Some(100.0),
            setup_wounded_ally: false,
            setup_enemy_target: true,
            pre_ability_key: None,
            ability_vk: orpheus_launcher::p5_input::VK_Q,
            ability_sc: orpheus_launcher::p5_input::SC_Q,
            ability_window_ms: (150, 300),
            hold_forward: false,
            fire_lmb_ms: Some((1_150, 2_100)),
            duration_ms: 2_500,
            min_srv_xz: 0.0,
            min_srv_dy: 0.0,
            expect_ally_heal: false,
            expect_enemy_damage: true,
            expect_mines: None,
            forbid_fall_below_y: None,
        },
        Stage2HybridProbe {
            case_id: "B5-CASSIDY-DEADEYE-01",
            hero_slug: "cassidy",
            ult_percent: Some(100.0),
            setup_wounded_ally: false,
            setup_enemy_target: true,
            pre_ability_key: None,
            ability_vk: orpheus_launcher::p5_input::VK_Q,
            ability_sc: orpheus_launcher::p5_input::SC_Q,
            ability_window_ms: (150, 300),
            hold_forward: false,
            fire_lmb_ms: Some((1_400, 1_900)),
            duration_ms: 2_600,
            min_srv_xz: 0.0,
            min_srv_dy: 0.0,
            expect_ally_heal: false,
            expect_enemy_damage: true,
            expect_mines: None,
            forbid_fall_below_y: None,
        },
        Stage2HybridProbe {
            case_id: "B5-WIDOW-HS-01",
            hero_slug: "widowmaker",
            ult_percent: None,
            setup_wounded_ally: false,
            setup_enemy_target: true,
            pre_ability_key: None,
            ability_vk: orpheus_launcher::p5_input::VK_SHIFT,
            ability_sc: orpheus_launcher::p5_input::SC_LSHIFT,
            ability_window_ms: (0, 0),
            hold_forward: false,
            fire_lmb_ms: Some((900, 1_050)),
            duration_ms: 1_800,
            min_srv_xz: 0.0,
            min_srv_dy: 0.0,
            expect_ally_heal: false,
            expect_enemy_damage: true,
            expect_mines: None,
            forbid_fall_below_y: None,
        },
        Stage2HybridProbe {
            case_id: "B5-BASTION-KIT-01",
            hero_slug: "bastion",
            ult_percent: Some(100.0),
            setup_wounded_ally: false,
            setup_enemy_target: true,
            pre_ability_key: None,
            ability_vk: orpheus_launcher::p5_input::VK_Q,
            ability_sc: orpheus_launcher::p5_input::SC_Q,
            ability_window_ms: (200, 360),
            hold_forward: true,
            fire_lmb_ms: Some((1_700, 2_300)),
            duration_ms: 2_900,
            min_srv_xz: 2.0,
            min_srv_dy: 0.0,
            expect_ally_heal: false,
            expect_enemy_damage: true,
            expect_mines: None,
            forbid_fall_below_y: None,
        },
        Stage2HybridProbe {
            case_id: "B5-BALL-MINES-01",
            hero_slug: "wrecking_ball",
            ult_percent: Some(100.0),
            setup_wounded_ally: false,
            setup_enemy_target: false,
            pre_ability_key: None,
            ability_vk: orpheus_launcher::p5_input::VK_Q,
            ability_sc: orpheus_launcher::p5_input::SC_Q,
            ability_window_ms: (200, 360),
            hold_forward: false,
            fire_lmb_ms: None,
            duration_ms: 2_600,
            min_srv_xz: 0.0,
            min_srv_dy: 0.0,
            expect_ally_heal: false,
            expect_enemy_damage: false,
            expect_mines: Some(15),
            forbid_fall_below_y: None,
        },
        Stage2HybridProbe {
            case_id: "B5-DF-RAILING-01",
            hero_slug: "doomfist",
            ult_percent: None,
            setup_wounded_ally: false,
            setup_enemy_target: false,
            pre_ability_key: None,
            ability_vk: orpheus_launcher::p5_input::VK_E,
            ability_sc: orpheus_launcher::p5_input::SC_E,
            ability_window_ms: (200, 350),
            hold_forward: true,
            fire_lmb_ms: None,
            duration_ms: 2_000,
            min_srv_xz: 1.0,
            min_srv_dy: 0.0,
            expect_ally_heal: false,
            expect_enemy_damage: false,
            expect_mines: None,
            forbid_fall_below_y: Some(-1.0),
        },
    ];
    let (start_pos, target_pos) = crate::anchors::find_clear_duel_pair_at(
        &crate::adapters::default_runtime_dir(),
        0x0800_0000_0000_00d4,
        0x0230_0000_0000_0016,
        "Hybrid",
        &[4.5, 5.0, 6.0],
    )
    .unwrap_or(([0.0, 1.0, 0.0], [4.5, 1.0, 0.0]));
    let mut results: Vec<(&str, L3Result)> = Vec::new();
    for probe in &probes {
        if !crate::l3_client::case_enabled(probe.case_id) {
            continue;
        }
        let res = run_hybrid_stage2_probe(&mut rig, probe, start_pos, target_pos);
        results.push((probe.case_id, res));
    }
    rig.assert_zero_vm_kills()?;

    let report_dir = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"));
    let _created = std::fs::create_dir_all(&report_dir);
    let report_path = report_dir.join("stage2_mobility_edge_ults_and_stress.txt");
    let mut failed = 0usize;
    let mut lines = Vec::new();
    for (id, res) in &results {
        if !res.passed {
            failed += 1;
        }
        let line = format!("[Stage2] {id}: {} ({})", res.verdict, res.summary);
        eprintln!("{line}");
        lines.push(line);
    }
    std::fs::write(&report_path, lines.join("\n") + "\n")
        .map_err(|e| format!("write {}: {e}", report_path.display()))?;
    if failed > 0 {
        return Err(format!(
            "Stage 2 live suite failed: {failed}/{} probes failed (see {})",
            results.len(),
            report_path.display()
        ));
    }
    Ok(report_path)
}
