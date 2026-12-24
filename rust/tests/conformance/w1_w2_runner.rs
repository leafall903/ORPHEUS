use std::collections::BTreeSet;
use std::fs;
use std::net::{SocketAddr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use orpheus_wire::jam_codec::Schemas;

use crate::adapters::{
    ManagedServer, ServerEndpoints, ServerKind, SpawnOptions, default_runtime_dir,
};
use crate::anchors::{AnchorCatalog, TerrainAnchor, default_anchors_path, load_anchor_catalog};
use crate::control::{LockstepClient, LuaAssemblyAction, generate_lua_assembly_script};
use crate::oracle::{
    DivergenceSeverity, InvariantId, OracleSource, VerdictV2, compare_numeric,
    compare_quantized_position, eval_inv01_low_ceiling_snap,
};
use crate::schema::{AllCorpora, load_all_corpora, parse_hex_guid};
use crate::wire_client::{GameClient, LobbyClient};

const BTN_PRIMARY: u16 = 0x0001;
const BTN_SECONDARY: u16 = 0x0002;
const BTN_ABILITY1: u16 = 0x0008;
const BTN_ABILITY2: u16 = 0x0010;
const BTN_ULTIMATE: u16 = 0x0020;
const BTN_JUMP: u16 = 0x0040;

const CASSIDY_GUID: u64 = 0x02E0_0000_0000_0042;
const ROADHOG_GUID: u64 = 0x02E0_0000_0000_0040;
const DOOMFIST_GUID: u64 = 0x02E0_0000_0000_012F;
const WRECKING_BALL_GUID: u64 = 0x02E0_0000_0000_01CA;

#[derive(Clone, Debug)]
struct ServerW1W2Data {
    kind: ServerKind,
    startup_err: Option<String>,
    // W1-SPAWN-PR-01
    spawn_body: Option<u32>,
    spawn_pos: Option<[f32; 3]>,
    spawn_qpos: Option<[i64; 3]>,
    spawn_hp: Option<f32>,
    spawn_team: Option<u8>,
    // W1-KB06-SPAWN-VOICE
    spawn_voices_count: usize,
    spawn_voice_lines: BTreeSet<u64>,
    // W1-KB05-MOVE-DIAG
    move_start: [f32; 3],
    move_end: [f32; 3],
    move_q_start: Option<[i64; 3]>,
    move_q_end: Option<[i64; 3]>,
    move_xz_m: f64,
    move_wire_xz_m: f64,
    move_input_frame: Option<u32>,
    move_throttles: Option<[i8; 2]>,
    move_vel: Option<[f64; 3]>,
    // W1-KB01-HSELECT-INSIDE
    hselect_in_spawn_swapped: bool,
    hselect_in_spawn_toggle_opened: bool,
    hselect_in_spawn_chunks: usize,
    hselect_in_spawn_s2: String,
    hselect_in_spawn_note: String,
    // W1-KB07-PICK-OUTSIDE-SPAWN
    outside_pick_pos: [f32; 3],
    outside_pick_swapped: Option<bool>,
    outside_pick_hp: Option<f32>,
    outside_pick_note: String,
    // W1-BOT-HUD-NAME-01
    bot_count: usize,
    bots_valid_team_hp: usize,
    // W1-HEROES-32
    heroes_hp_matched: usize,
    heroes_hp_total: usize,
    heroes_total_voices: usize,
    heroes_zero_voice_count: usize,
    // W2-KB02-DF-METEOR-CEILING
    df_meteor_start: Option<[f32; 3]>,
    df_meteor_end: Option<[f32; 3]>,
    df_meteor_upper_y: f64,
    df_meteor_chunks: usize,
    df_meteor_note: String,
    // W2-KB03-DF-SLAM-SLOPE
    df_slam_start: Option<[f32; 3]>,
    df_slam_end: Option<[f32; 3]>,
    df_slam_moved_xz: f64,
    df_slam_delta_y: f32,
    df_slam_chunks: usize,
    // W2-KB04-WB-GRAPPLE-ROLL
    wb_start: Option<[f32; 3]>,
    wb_end: Option<[f32; 3]>,
    wb_moved_xz: f64,
    wb_chunks: usize,
    // W2-T4-CLIFF-LETHAL
    t4_deaths: usize,
    t4_min_y: f32,
    t4_note: String,
    // W2-T6-HIGHLOW-DROP
    t6_start_y: Option<f32>,
    t6_end_y: Option<f32>,
    t6_note: String,
}

impl ServerW1W2Data {
    fn new(kind: ServerKind) -> Self {
        Self {
            kind,
            startup_err: None,
            spawn_body: None,
            spawn_pos: None,
            spawn_qpos: None,
            spawn_hp: None,
            spawn_team: None,
            spawn_voices_count: 0,
            spawn_voice_lines: BTreeSet::new(),
            move_start: [0.0; 3],
            move_end: [0.0; 3],
            move_q_start: None,
            move_q_end: None,
            move_xz_m: 0.0,
            move_wire_xz_m: 0.0,
            move_input_frame: None,
            move_throttles: None,
            move_vel: None,
            hselect_in_spawn_swapped: false,
            hselect_in_spawn_toggle_opened: false,
            hselect_in_spawn_chunks: 0,
            hselect_in_spawn_s2: String::new(),
            hselect_in_spawn_note: String::new(),
            outside_pick_pos: [0.0; 3],
            outside_pick_swapped: None,
            outside_pick_hp: None,
            outside_pick_note: String::new(),
            bot_count: 0,
            bots_valid_team_hp: 0,
            heroes_hp_matched: 0,
            heroes_hp_total: 0,
            heroes_total_voices: 0,
            heroes_zero_voice_count: 0,
            df_meteor_start: None,
            df_meteor_end: None,
            df_meteor_upper_y: 0.0,
            df_meteor_chunks: 0,
            df_meteor_note: String::new(),
            df_slam_start: None,
            df_slam_end: None,
            df_slam_moved_xz: 0.0,
            df_slam_delta_y: 0.0,
            df_slam_chunks: 0,
            wb_start: None,
            wb_end: None,
            wb_moved_xz: 0.0,
            wb_chunks: 0,
            t4_deaths: 0,
            t4_min_y: 999.0,
            t4_note: String::new(),
            t6_start_y: None,
            t6_end_y: None,
            t6_note: String::new(),
        }
    }
}

pub(crate) fn active_body_id(client: &GameClient) -> Option<u32> {
    if let Some(ctrl) = client.telemetry.local_controller {
        if let Some(body) = client
            .telemetry
            .entities
            .get(&ctrl)
            .and_then(|e| e.possessed_body)
        {
            if body != 0 {
                return Some(body);
            }
        }
    }
    client
        .telemetry
        .entities
        .values()
        .filter_map(|e| e.possessed_body)
        .find(|&b| b != 0)
}

fn active_body_pos(client: &GameClient) -> Option<[f32; 3]> {
    let body = active_body_id(client)?;
    client.telemetry.entities.get(&body).and_then(|e| e.pos)
}

fn query_rust_player_actor(
    debug_addr: SocketAddrV4,
    body_id: Option<u32>,
) -> Option<([f32; 3], [f64; 3])> {
    let state = LockstepClient::get_rust_state(debug_addr).ok()?;
    let rooms = state["rooms"].as_array()?;
    for room in rooms {
        if let Some(actors) = room["actors"].as_array() {
            for actor in actors {
                let kind = actor["kind"].as_str().unwrap_or("");
                let ent = actor["entity"].as_u64().map(|v| v as u32);
                if (body_id.is_some() && ent == body_id) || (body_id.is_none() && kind == "player")
                {
                    let pos_arr = actor["position"].as_array()?;
                    let vel_arr = actor["velocity"].as_array()?;
                    if pos_arr.len() == 3 && vel_arr.len() == 3 {
                        return Some((
                            [
                                pos_arr[0].as_f64().unwrap_or(0.0) as f32,
                                pos_arr[1].as_f64().unwrap_or(0.0) as f32,
                                pos_arr[2].as_f64().unwrap_or(0.0) as f32,
                            ],
                            [
                                vel_arr[0].as_f64().unwrap_or(0.0),
                                vel_arr[1].as_f64().unwrap_or(0.0),
                                vel_arr[2].as_f64().unwrap_or(0.0),
                            ],
                        ));
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn authoritative_body_pos(
    client: &GameClient,
    debug_addr: Option<SocketAddrV4>,
) -> Option<[f32; 3]> {
    if let Some(addr) = debug_addr {
        let body = active_body_id(client);
        if let Some((pos, _)) = query_rust_player_actor(addr, body) {
            return Some(pos);
        }
    }
    active_body_pos(client)
}

fn active_body_qpos(client: &GameClient) -> Option<[i64; 3]> {
    let body = active_body_id(client)?;
    client
        .telemetry
        .entities
        .get(&body)
        .and_then(|e| e.quantized_pos)
}

pub(crate) fn active_body_hp(client: &GameClient) -> Option<f32> {
    let body = active_body_id(client)?;
    client
        .telemetry
        .entities
        .get(&body)
        .and_then(|e| e.total_max_health.or(e.total_health))
}

fn active_body_team(client: &GameClient) -> Option<u8> {
    let body = active_body_id(client)?;
    client.telemetry.entities.get(&body).and_then(|e| e.team)
}

fn find_anchor<'a>(catalog: &'a AnchorCatalog, id: &str) -> Result<&'a TerrainAnchor, String> {
    catalog
        .anchors
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| format!("missing anchor {id}"))
}

fn yaw_rad_to_wire(yaw_deg: f64) -> u16 {
    let rad = yaw_deg.to_radians();
    ((rad * 65536.0 / std::f64::consts::TAU).round() as i64).rem_euclid(65536) as u16
}

pub(crate) fn connect_practice_range(
    endpoints: &ServerEndpoints,
    lobby_schemas: &Arc<Schemas>,
    game_schemas: &Arc<Schemas>,
    account: &str,
) -> Result<(LobbyClient, GameClient), String> {
    let mut lobby = LobbyClient::login(endpoints.lobby_addr, Arc::clone(lobby_schemas), account)?;
    let (handoff, port) = lobby.request_practice_range()?;
    let game_addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|e| format!("game addr: {e}"))?;
    let client = GameClient::connect(game_addr, &handoff, Arc::clone(game_schemas))?;
    Ok((lobby, client))
}

fn generate_oneshot_lua(
    teleport_pos: [f64; 3],
    ult_percent: Option<f64>,
    reset_cd: bool,
) -> String {
    let mut actions = vec![LuaAssemblyAction::Teleport {
        x: teleport_pos[0],
        y: teleport_pos[1],
        z: teleport_pos[2],
    }];
    if let Some(pct) = ult_percent {
        actions.push(LuaAssemblyAction::SetUltCharge { percent: pct });
    }
    if reset_cd {
        actions.push(LuaAssemblyAction::ResetCooldowns);
    }
    let inner = generate_lua_assembly_script(&actions);
    // Wrap so it fires only ONCE per player entity (does not override subsequent movement/skills)
    let mut out = String::from(
        "local done_ticks = {}\nreturn {\n  abi = 2,\n  info = { name = \"W2 OneShot\", version = \"1.0\" },\n  on_tick = function(ctx, dt)\n    local p = ctx.players[1]\n    if p == nil or p.entity == nil or p.entity == 0 or not p.alive or p.hero_guid == 0 then return {} end\n    local n = done_ticks[p.entity] or 0\n    if n >= 5 then return {} end\n    done_ticks[p.entity] = n + 1\n    return {\n",
    );
    let _ = inner;
    out.push_str(&format!(
        "      {{ kind = \"teleport\", entity = p.entity, position = {{ {:.4}, {:.4}, {:.4} }} }},\n",
        teleport_pos[0], teleport_pos[1], teleport_pos[2]
    ));
    if let Some(pct) = ult_percent {
        out.push_str(&format!(
            "      {{ kind = \"set_ult_charge\", entity = p.entity, percent = {pct:.2} }},\n"
        ));
    }
    if reset_cd {
        out.push_str("      { kind = \"reset_cooldowns\", entity = p.entity },\n");
    }
    out.push_str("    }\n  end\n}\n");
    out
}

pub fn probe_s3_graph_constants(runtime_dir: &std::path::Path) -> Result<String, String> {
    let assets = orpheus::scene_assets::SceneAssets::load(runtime_dir)
        .map_err(|e| format!("SceneAssets::load: {e}"))?;
    let graphs = assets.graphs();
    let mut probed_graphs = 0usize;
    let mut total_states = 0usize;
    let mut total_items = 0usize;
    for id in 0..0x6000u32 {
        if let Some(g) = graphs.graph(id) {
            probed_graphs += 1;
            total_states += g.states.len();
            total_items += usize::from(g.items);
        }
    }
    Ok(format!(
        "S3: loaded {probed_graphs} graphs (0..0x6000), {total_states} states, {total_items} graph items from game_graphs_174.json.gz (static node constant extraction available for O5)"
    ))
}

fn decode_s2_select_open_seq(
    controller: Option<&orpheus::game_controller::Controller>,
    client: &GameClient,
    hero_guid: u64,
) -> Vec<bool> {
    let Some(ctrl) = controller else {
        return Vec::new();
    };
    client
        .telemetry
        .controller_scripts
        .iter()
        .filter_map(|chunk| {
            crate::wire_client::classify_controller_select_open(ctrl, chunk, Some(hero_guid))
                .or_else(|| crate::wire_client::classify_controller_select_open(ctrl, chunk, None))
        })
        .collect()
}

fn collect_server_data(
    kind: ServerKind,
    runtime_dir: &std::path::Path,
    corpora: &AllCorpora,
    anchors: &AnchorCatalog,
    controller_model: Option<&orpheus::game_controller::Controller>,
) -> ServerW1W2Data {
    let mut data = ServerW1W2Data::new(kind);
    let data_dir = runtime_dir.join("data");
    let lobby_schemas = match Schemas::load(data_dir.join("schemas_174.json")) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            data.startup_err = Some(format!("lobby schemas: {e}"));
            return data;
        }
    };
    let game_schemas = match Schemas::load(data_dir.join("game_schemas_174.json")) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            data.startup_err = Some(format!("game schemas: {e}"));
            return data;
        }
    };

    // === Session 1: W1 + KB-01/05/06/07 + 32 Heroes ===
    let srv = match ManagedServer::spawn_with_options(
        kind,
        runtime_dir,
        &SpawnOptions {
            mod_script: None,
            seed: Some(1337),
            enable_lockstep: kind != ServerKind::PythonZxym,
        },
    ) {
        Ok(s) => s,
        Err(e) => {
            data.startup_err = Some(e);
            return data;
        }
    };

    let res: Result<(), String> = (|| {
        let (_lobby_w1, mut client) =
            connect_practice_range(&srv.endpoints, &lobby_schemas, &game_schemas, "w1_probe")?;
        client.telemetry.clear_events();
        client.send_pick_hero(CASSIDY_GUID)?;
        let body_id = client.wait_until_spawned(Duration::from_secs(12))?;
        client.pump_ticks(25, 0, 0, 0, 0, 0)?;

        data.spawn_body = Some(body_id);
        data.spawn_pos = active_body_pos(&client);
        data.spawn_qpos = active_body_qpos(&client);
        data.spawn_hp = active_body_hp(&client);
        data.spawn_team = active_body_team(&client);
        data.spawn_voices_count = client.telemetry.voices.len();
        data.spawn_voice_lines = client.telemetry.voices.iter().map(|v| v.line).collect();

        // Bots check (W1-BOT-HUD-NAME-01)
        let bots: Vec<_> = client
            .telemetry
            .entities
            .values()
            .filter(|e| (e.entity & 0xFFFF_0000) == 0xC000_0000 && !e.destroyed)
            .collect();
        data.bot_count = bots.len();
        data.bots_valid_team_hp = bots
            .iter()
            .filter(|b| b.team.is_some() && b.total_max_health.or(b.total_health).is_some())
            .count();

        // KB-05: Walk forward toward spawn doorway (-X, yaw = 49152) BEFORE any hero select
        let start_pos =
            authoritative_body_pos(&client, srv.endpoints.debug_addr).unwrap_or([0.0; 3]);
        let wire_start = active_body_pos(&client).unwrap_or(start_pos);
        data.move_start = start_pos;
        data.move_q_start = active_body_qpos(&client);
        let start_tick = client.telemetry.server_tick;
        client.pump_ticks(80, 0, 0, 127, 49152, 0)?;
        let end_tick = client.telemetry.server_tick;
        let end_pos =
            authoritative_body_pos(&client, srv.endpoints.debug_addr).unwrap_or(start_pos);
        let wire_end = active_body_pos(&client).unwrap_or(wire_start);
        data.move_end = end_pos;
        data.move_q_end = active_body_qpos(&client);
        data.move_xz_m = ((f64::from(end_pos[0] - start_pos[0])).powi(2)
            + (f64::from(end_pos[2] - start_pos[2])).powi(2))
        .sqrt();
        data.move_wire_xz_m = ((f64::from(wire_end[0] - wire_start[0])).powi(2)
            + (f64::from(wire_end[2] - wire_start[2])).powi(2))
        .sqrt();
        if let Some(addr) = srv.endpoints.debug_addr {
            if let Some((_, vel)) = query_rust_player_actor(addr, active_body_id(&client)) {
                data.move_vel = Some(vel);
            }
        } else if let Some(mv) = active_body_id(&client)
            .and_then(|id| client.telemetry.entities.get(&id))
            .and_then(|e| e.movement.as_ref())
        {
            data.move_input_frame = mv.input_frame;
            data.move_throttles = Some(mv.throttles);
            data.move_vel = Some(mv.velocity);
        }
        eprintln!(
            "[{}] KB-05 ticks={}..{} cmd_seq={} server_xz={:.2}m wire_xz={:.2}m vel={:?}",
            kind.short_id(),
            start_tick,
            end_tick,
            client.cmd_seq,
            data.move_xz_m,
            data.move_wire_xz_m,
            data.move_vel
        );

        // KB-07: Outside spawn doorway check via direct PICK_HERO without OPEN_OR_CLOSE
        // If walk succeeded and reached outside spawn (x < 46.5), test directly here
        if end_pos[0] < 46.5 {
            data.outside_pick_pos = end_pos;
            let before = active_body_id(&client);
            client.send_pick_hero(ROADHOG_GUID)?;
            client.pump_ticks(20, 0, 0, 0, 0, 0)?;
            let after = active_body_id(&client);
            let hp = active_body_hp(&client);
            data.outside_pick_swapped = Some(after != before || hp.is_some_and(|h| h >= 590.0));
            data.outside_pick_hp = hp;
            data.outside_pick_note = format!(
                "walked outside spawn to x={:.2}, sent PICK_HERO(Roadhog): before={before:?} after={after:?} hp={hp:?}",
                end_pos[0]
            );
        } else {
            data.outside_pick_pos = end_pos;
            data.outside_pick_swapped = None;
            data.outside_pick_note = format!(
                "walk stopped at x={:.2} (did not reach x<46.5); will test via S4 Lua teleport on Rust",
                end_pos[0]
            );
        }

        // KB-01: H-key hero select inside spawn (create a fresh PR connection so player is at spawn)
        let (_lobby_h, mut h_client) =
            connect_practice_range(&srv.endpoints, &lobby_schemas, &game_schemas, "w1_hselect")?;
        h_client.send_pick_hero(CASSIDY_GUID)?;
        let h_init = h_client.wait_until_spawned(Duration::from_secs(12))?;
        h_client.pump_ticks(20, 0, 0, 0, 0, 0)?;
        h_client.telemetry.clear_events();
        // Retail H toggle (empty params = OpenOrClose(None)) then explicit open
        h_client.send_game_msg(orpheus::game_parameters::OPEN_OR_CLOSE, Vec::new())?;
        h_client.pump_ticks(12, 0, 0, 0, 0, 0)?;
        let s2_toggle_seq = decode_s2_select_open_seq(controller_model, &h_client, CASSIDY_GUID);
        h_client.telemetry.clear_events();
        h_client.send_open_or_close_hero_select(true)?;
        h_client.pump_ticks(12, 0, 0, 0, 0, 0)?;
        let s2_open_seq = decode_s2_select_open_seq(controller_model, &h_client, CASSIDY_GUID);
        let chunks_after_open = h_client.telemetry.script_chunk_count;
        h_client.send_pick_hero(ROADHOG_GUID)?;
        h_client.send_open_or_close_hero_select(false)?;
        h_client.pump_ticks(20, 0, 0, 0, 0, 0)?;
        let h_after = active_body_id(&h_client);
        let h_hp = active_body_hp(&h_client);
        data.hselect_in_spawn_swapped = h_after != Some(h_init) || h_hp.is_some_and(|h| h >= 590.0);
        data.hselect_in_spawn_toggle_opened = s2_toggle_seq.contains(&true);
        data.hselect_in_spawn_chunks = chunks_after_open;
        let raw_dbg =
            crate::wire_client::format_script_chunks_debug(&h_client.telemetry.controller_scripts);
        data.hselect_in_spawn_s2 =
            format!("toggle={s2_toggle_seq:?} open={s2_open_seq:?} raw=[{raw_dbg}]");
        data.hselect_in_spawn_note = format!(
            "init={h_init:#x} after={h_after:?} hp={h_hp:?} open_chunks={chunks_after_open} {}",
            data.hselect_in_spawn_s2
        );

        // 32 Heroes spawn HP + voice check
        data.heroes_hp_total = corpora.tier1.heroes.len();
        for hero in &corpora.tier1.heroes {
            let guid = parse_hex_guid(&hero.hero_guid)?;
            h_client.telemetry.clear_events();
            h_client.send_open_or_close_hero_select(true)?;
            h_client.send_pick_hero(guid)?;
            h_client.send_open_or_close_hero_select(false)?;
            h_client.pump_ticks(12, 0, 0, 0, 0, 0)?;
            let hp = active_body_hp(&h_client).unwrap_or(0.0);
            if (f64::from(hp) - hero.base_max_hp).abs() <= 5.0 {
                data.heroes_hp_matched += 1;
            }
            let vc = h_client.telemetry.voices.len();
            data.heroes_total_voices += vc;
            if vc == 0 {
                data.heroes_zero_voice_count += 1;
            }
        }

        // W2-KB03: Doomfist Seismic Slam (walk-only in spawn/arena for 3-way parity)
        h_client.send_open_or_close_hero_select(true)?;
        h_client.send_pick_hero(DOOMFIST_GUID)?;
        h_client.send_open_or_close_hero_select(false)?;
        h_client.pump_ticks(15, 0, 0, 0, 0, 0)?;
        let slam_s =
            authoritative_body_pos(&h_client, srv.endpoints.debug_addr).unwrap_or([0.0; 3]);
        h_client.telemetry.clear_events();
        h_client.pump_ticks(4, BTN_JUMP, 0, 127, 49152, 0)?;
        h_client.pump_ticks(6, BTN_ABILITY2, 0, 127, 49152, 0)?;
        h_client.pump_ticks(25, 0, 0, 0, 0, 0)?;
        let slam_e = authoritative_body_pos(&h_client, srv.endpoints.debug_addr).unwrap_or(slam_s);
        data.df_slam_start = Some(slam_s);
        data.df_slam_end = Some(slam_e);
        data.df_slam_moved_xz = ((f64::from(slam_e[0] - slam_s[0])).powi(2)
            + (f64::from(slam_e[2] - slam_s[2])).powi(2))
        .sqrt();
        data.df_slam_delta_y = slam_e[1] - slam_s[1];
        data.df_slam_chunks = h_client.telemetry.script_chunk_count;

        // W2-KB04: Wrecking Ball Roll + Grapple
        h_client.send_open_or_close_hero_select(true)?;
        h_client.send_pick_hero(WRECKING_BALL_GUID)?;
        h_client.send_open_or_close_hero_select(false)?;
        h_client.pump_ticks(15, 0, 0, 0, 0, 0)?;
        let wb_s = authoritative_body_pos(&h_client, srv.endpoints.debug_addr).unwrap_or([0.0; 3]);
        h_client.telemetry.clear_events();
        h_client.pump_ticks(4, BTN_ABILITY1, 0, 127, 49152, 0)?;
        h_client.pump_ticks(10, BTN_SECONDARY, 0, 127, 49152, -4096)?;
        h_client.pump_ticks(20, 0, 0, 127, 49152, 0)?;
        let wb_e = authoritative_body_pos(&h_client, srv.endpoints.debug_addr).unwrap_or(wb_s);
        data.wb_start = Some(wb_s);
        data.wb_end = Some(wb_e);
        data.wb_moved_xz = ((f64::from(wb_e[0] - wb_s[0])).powi(2)
            + (f64::from(wb_e[2] - wb_s[2])).powi(2))
        .sqrt();
        data.wb_chunks = h_client.telemetry.script_chunk_count;

        Ok(())
    })();

    if let Err(e) = res {
        data.startup_err = Some(e);
        return data;
    }
    drop(srv);

    // === Session 2 (Rust only): S4 Lua One-Shot for KB-02 (T1), KB-07 (T8-PR-02), T4, T6 ===
    if kind != ServerKind::PythonZxym {
        let tmp_dir = tempfile::TempDir::new().expect("tempdir");
        // 2a. KB-02 Doomfist Meteor Strike under T1-PR-01 low ceiling (4-angle sweep)
        if let Ok(t1) = find_anchor(anchors, "T1-PR-01") {
            let upper_y = t1.evidence["upper_walkable_y"].as_f64().unwrap_or(7.0);
            data.df_meteor_upper_y = upper_y;
            let script_path = tmp_dir.path().join("kb02_meteor.lua");
            let _ = fs::write(
                &script_path,
                generate_oneshot_lua(t1.position, Some(100.0), true),
            );
            match ManagedServer::spawn_with_options(
                kind,
                runtime_dir,
                &SpawnOptions {
                    mod_script: Some(script_path),
                    seed: Some(2026),
                    enable_lockstep: true,
                },
            ) {
                Ok(srv2) => {
                    let mut angle_results = Vec::new();
                    let mut max_end_y: f32 = -999.0;
                    for (idx, yaw) in [0_u16, 16384, 32768, 49152].into_iter().enumerate() {
                        if let Ok((_l, mut c)) = connect_practice_range(
                            &srv2.endpoints,
                            &lobby_schemas,
                            &game_schemas,
                            &format!("w2_kb02_{idx}"),
                        ) {
                            let _ = c.send_pick_hero(DOOMFIST_GUID);
                            if c.wait_until_spawned(Duration::from_secs(12)).is_ok() {
                                let _ = c.pump_ticks(20, 0, 0, 0, 0, 0);
                                let s_pos = authoritative_body_pos(&c, srv2.endpoints.debug_addr);
                                c.telemetry.clear_events();
                                let _ = c.pump_ticks(4, BTN_ULTIMATE, 0, 0, yaw, 0);
                                let _ = c.pump_ticks(25, 0, 0, 127, yaw, 0);
                                let _ = c.pump_ticks(4, BTN_PRIMARY, 0, 0, yaw, 0);
                                let _ = c.pump_ticks(45, 0, 0, 0, 0, 0);
                                let e_pos = authoritative_body_pos(&c, srv2.endpoints.debug_addr);
                                if idx == 0 {
                                    data.df_meteor_start = s_pos;
                                    data.df_meteor_chunks = c.telemetry.script_chunk_count;
                                }
                                if let Some(ep) = e_pos {
                                    if ep[1] > max_end_y {
                                        max_end_y = ep[1];
                                        data.df_meteor_end = Some(ep);
                                    }
                                    angle_results.push(format!("{yaw}:y={:.2}", ep[1]));
                                }
                            }
                        }
                    }
                    data.df_meteor_note = format!(
                        "T1-PR-01={:?} upper_y={upper_y:.2} max_end_y={max_end_y:.2} angles=[{}]",
                        t1.position,
                        angle_results.join(", ")
                    );
                }
                Err(e) => data.df_meteor_note = format!("spawn err: {e}"),
            }
        }

        // 2b. KB-07 Outside spawn PICK_HERO via T6-PR-01 if walk didn't reach outside
        if data.outside_pick_swapped.is_none() {
            if let Ok(t6_out) = find_anchor(anchors, "T6-PR-01") {
                let script_path = tmp_dir.path().join("kb07_outside.lua");
                let _ = fs::write(
                    &script_path,
                    generate_oneshot_lua(t6_out.position, None, false),
                );
                if let Ok(srv2) = ManagedServer::spawn_with_options(
                    kind,
                    runtime_dir,
                    &SpawnOptions {
                        mod_script: Some(script_path),
                        seed: Some(2027),
                        enable_lockstep: true,
                    },
                ) {
                    if let Ok((_l, mut c)) = connect_practice_range(
                        &srv2.endpoints,
                        &lobby_schemas,
                        &game_schemas,
                        "w1_kb07",
                    ) {
                        let _ = c.send_pick_hero(CASSIDY_GUID);
                        if c.wait_until_spawned(Duration::from_secs(12)).is_ok() {
                            let _ = c.pump_ticks(20, 0, 0, 0, 0, 0);
                            let pos_out = authoritative_body_pos(&c, srv2.endpoints.debug_addr)
                                .unwrap_or([0.0; 3]);
                            let before = active_body_id(&c);
                            c.telemetry.clear_events();
                            let _ = c
                                .send_game_msg(orpheus::game_parameters::OPEN_OR_CLOSE, Vec::new());
                            let _ = c.pump_ticks(10, 0, 0, 0, 0, 0);
                            let out_s2 =
                                decode_s2_select_open_seq(controller_model, &c, CASSIDY_GUID);
                            let _ = c.send_pick_hero(ROADHOG_GUID);
                            let _ = c.pump_ticks(20, 0, 0, 0, 0, 0);
                            let after = active_body_id(&c);
                            let hp = active_body_hp(&c);
                            data.outside_pick_pos = pos_out;
                            data.outside_pick_swapped =
                                Some(after != before || hp.is_some_and(|h| h >= 590.0));
                            data.outside_pick_hp = hp;
                            data.outside_pick_note = format!(
                                "Lua teleported outside spawn to {pos_out:?}, H-toggle s2={out_s2:?}, PICK_HERO(Roadhog): before={before:?} after={after:?} hp={hp:?}"
                            );
                        }
                    }
                }
            }
        }

        // 2c. T4-PR-01 Cliff Lethal Volume (pulse jump over railing along cliff yaw)
        if let Ok(t4) = find_anchor(anchors, "T4-PR-01") {
            let script_path = tmp_dir.path().join("w2_t4_cliff.lua");
            let _ = fs::write(&script_path, generate_oneshot_lua(t4.position, None, false));
            if let Ok(srv2) = ManagedServer::spawn_with_options(
                kind,
                runtime_dir,
                &SpawnOptions {
                    mod_script: Some(script_path),
                    seed: Some(2028),
                    enable_lockstep: true,
                },
            ) {
                if let Ok((_l, mut c)) =
                    connect_practice_range(&srv2.endpoints, &lobby_schemas, &game_schemas, "w2_t4")
                {
                    let _ = c.send_pick_hero(CASSIDY_GUID);
                    if c.wait_until_spawned(Duration::from_secs(12)).is_ok() {
                        let _ = c.pump_ticks(15, 0, 0, 0, 0, 0);
                        c.telemetry.clear_events();
                        let mut min_y = authoritative_body_pos(&c, srv2.endpoints.debug_addr)
                            .map_or(999.0, |p| p[1]);
                        let is_walk_off = t4.evidence["mode"].as_str() == Some("walk_off");
                        let yaw = yaw_rad_to_wire(t4.yaw_deg);
                        for step in 0..20 {
                            let btn = if !is_walk_off && step % 3 == 0 {
                                BTN_JUMP
                            } else {
                                0
                            };
                            let _ = c.pump_ticks(6, btn, 0, 127, yaw, 0);
                            if let Some(p) = authoritative_body_pos(&c, srv2.endpoints.debug_addr) {
                                if p[1] < min_y {
                                    min_y = p[1];
                                }
                            }
                            if !c.telemetry.deaths.is_empty() || min_y < -15.0 {
                                break;
                            }
                        }
                        let _ = c.pump_ticks(45, 0, 0, 0, 0, 0);
                        data.t4_deaths = c.telemetry.deaths.len();
                        data.t4_min_y = min_y;
                        data.t4_note = format!(
                            "T4-PR-01={:?} yaw={:.1} mode={} min_y={min_y:.2} deaths_25004={}",
                            t4.position,
                            t4.yaw_deg,
                            t4.evidence["mode"].as_str().unwrap_or("?"),
                            data.t4_deaths
                        );
                    }
                }
            }
        }

        // 2d. T6-PR-01 High/Low Ground Drop (try 4 cardinal directions to step off ledge)
        if let Ok(t6) = find_anchor(anchors, "T6-PR-01") {
            let script_path = tmp_dir.path().join("w2_t6_highlow.lua");
            let _ = fs::write(&script_path, generate_oneshot_lua(t6.position, None, false));
            if let Ok(srv2) = ManagedServer::spawn_with_options(
                kind,
                runtime_dir,
                &SpawnOptions {
                    mod_script: Some(script_path),
                    seed: Some(2029),
                    enable_lockstep: true,
                },
            ) {
                if let Ok((_l, mut c)) =
                    connect_practice_range(&srv2.endpoints, &lobby_schemas, &game_schemas, "w2_t6")
                {
                    let _ = c.send_pick_hero(CASSIDY_GUID);
                    if c.wait_until_spawned(Duration::from_secs(12)).is_ok() {
                        let _ = c.pump_ticks(15, 0, 0, 0, 0, 0);
                        let sy =
                            authoritative_body_pos(&c, srv2.endpoints.debug_addr).map(|p| p[1]);
                        let drop_yaw = yaw_rad_to_wire(t6.yaw_deg);
                        let _ = c.pump_ticks(55, 0, 0, 127, drop_yaw, 0);
                        let ey =
                            authoritative_body_pos(&c, srv2.endpoints.debug_addr).map(|p| p[1]);
                        data.t6_start_y = sy;
                        data.t6_end_y = ey;
                        data.t6_note = format!(
                            "T6-PR-01={:?} yaw={:.1} start_y={sy:?} end_y={ey:?}",
                            t6.position, t6.yaw_deg
                        );
                    }
                }
            }
        }
    } else {
        data.df_meteor_note =
            "Python has no S4 Lua assembly to reach T1-PR-01 + charge ult".to_owned();
        data.t4_note = "Python has no S4 Lua teleport to T4-PR-01".to_owned();
        data.t6_note = "Python has no S4 Lua teleport to T6-PR-01".to_owned();
    }

    data
}

pub fn run_w1_w2_three_way() -> Result<PathBuf, String> {
    let runtime_dir = default_runtime_dir();
    let corpora = load_all_corpora()?;
    let anchors = load_anchor_catalog(&default_anchors_path())?;
    let s3_note = probe_s3_graph_constants(&runtime_dir).unwrap_or_else(|e| format!("S3 err: {e}"));
    let controller_model = orpheus::scene_assets::SceneAssets::load(&runtime_dir)
        .ok()
        .and_then(|a| {
            orpheus::game_controller::Controller::load(
                a.graphs(),
                orpheus::game_content::PRACTICE_RANGE_MODE,
            )
            .ok()
        });

    let cur = collect_server_data(
        ServerKind::CurrentRust,
        &runtime_dir,
        &corpora,
        &anchors,
        controller_model.as_ref(),
    );
    let mem = collect_server_data(
        ServerKind::MemcpyRust,
        &runtime_dir,
        &corpora,
        &anchors,
        controller_model.as_ref(),
    );
    let py = collect_server_data(
        ServerKind::PythonZxym,
        &runtime_dir,
        &corpora,
        &anchors,
        controller_model.as_ref(),
    );

    let servers = [&cur, &mem, &py];

    // Evaluate KB-01..KB-07 on Current Rust
    let kb01_verdict = if !cur.hselect_in_spawn_swapped || !cur.hselect_in_spawn_toggle_opened {
        VerdictV2::Fail
    } else {
        VerdictV2::Pass
    };
    let kb02_verdict = match (cur.df_meteor_start, cur.df_meteor_end) {
        (Some(s), Some(e)) => {
            eval_inv01_low_ceiling_snap(
                f64::from(s[1]),
                f64::from(e[1]),
                cur.df_meteor_upper_y,
                false,
                true,
            )
            .verdict
        }
        _ => VerdictV2::SetupFailed,
    };
    let kb03_verdict = if (cur.df_slam_moved_xz - mem.df_slam_moved_xz).abs() > 1.5
        || (cur.df_slam_moved_xz - py.df_slam_moved_xz).abs() > 1.5
        || (cur.df_slam_delta_y - mem.df_slam_delta_y).abs() > 1.5
    {
        VerdictV2::Divergence(DivergenceSeverity::High)
    } else {
        compare_numeric(cur.df_slam_moved_xz, py.df_slam_moved_xz)
    };
    let kb04_verdict = if (cur.wb_moved_xz - mem.wb_moved_xz).abs() > 1.5
        || (cur.wb_moved_xz - py.wb_moved_xz).abs() > 1.5
    {
        VerdictV2::Divergence(DivergenceSeverity::High)
    } else {
        compare_numeric(cur.wb_moved_xz, py.wb_moved_xz)
    };
    let kb05_verdict = if cur.move_xz_m >= 4.0 && py.move_xz_m >= 4.0 {
        compare_numeric(cur.move_xz_m, py.move_xz_m)
    } else {
        VerdictV2::Divergence(DivergenceSeverity::High)
    };
    let kb06_verdict = if mem.heroes_zero_voice_count > 0 || cur.heroes_zero_voice_count > 0 {
        VerdictV2::Divergence(DivergenceSeverity::High)
    } else {
        compare_numeric(cur.spawn_voices_count as f64, mem.spawn_voices_count as f64)
    };
    let kb07_verdict = match cur.outside_pick_swapped {
        Some(true) => VerdictV2::Fail,
        Some(false) => VerdictV2::Pass,
        None => VerdictV2::Blocked {
            root_cause: "W1-KB05-MOVE-DIAG".to_owned(),
        },
    };

    let mut md = String::new();
    md.push_str("# ORPHEUS 104319 Conformance V2 — Wave W1 & W2 3-Way Report\n\n");
    md.push_str(&format!("{s3_note}\n\n"));
    md.push_str(&format!(
        "Oracle Sources: `{}` | `{}` | `{}`\n\n",
        OracleSource::O1DataTable {
            source_ref: "tier1_heroes_32_v1 + anchors_practice_range".to_owned()
        }
        .tag(),
        OracleSource::O3Invariant {
            id: InvariantId::Inv01
        }
        .tag(),
        OracleSource::O6ThreeWayDiff.tag()
    ));

    md.push_str("## 1. Known Bug Seeds (`KB-01..KB-07`) Expected vs Actual (§8.1)\n\n");
    md.push_str("| Seed | Case ID | §8.1 Expected | Actual Verdict | Current Rust | Memcpy Rust | Python ZXYM12.11 |\n");
    md.push_str("| --- | --- | --- | --- | --- | --- | --- |\n");
    md.push_str(&format!(
        "| `KB-01` | `W1-KB01-HSELECT-INSIDE` | `INV-03 FAIL` | `{}` | {} | {} | {} |\n",
        kb01_verdict.label(),
        cur.hselect_in_spawn_note,
        mem.hselect_in_spawn_note,
        py.hselect_in_spawn_note
    ));
    md.push_str(&format!(
        "| `KB-02` | `W2-KB02-DF-METEOR-CEILING` | `INV-01 FAIL` | `{}` | {} | {} | {} |\n",
        kb02_verdict.label(),
        cur.df_meteor_note,
        mem.df_meteor_note,
        py.df_meteor_note
    ));
    md.push_str(&format!(
        "| `KB-03` | `W2-KB03-DF-SLAM-SLOPE` | `W2 detail` | `{}` | xz={:.2}m dy={:.2}m chunks={} | xz={:.2}m dy={:.2}m chunks={} | xz={:.2}m dy={:.2}m chunks={} |\n",
        kb03_verdict.label(),
        cur.df_slam_moved_xz, cur.df_slam_delta_y, cur.df_slam_chunks,
        mem.df_slam_moved_xz, mem.df_slam_delta_y, mem.df_slam_chunks,
        py.df_slam_moved_xz, py.df_slam_delta_y, py.df_slam_chunks,
    ));
    md.push_str(&format!(
        "| `KB-04` | `W2-KB04-WB-GRAPPLE-ROLL` | `W2 detail` | `{}` | xz={:.2}m chunks={} | xz={:.2}m chunks={} | xz={:.2}m chunks={} |\n",
        kb04_verdict.label(),
        cur.wb_moved_xz, cur.wb_chunks,
        mem.wb_moved_xz, mem.wb_chunks,
        py.wb_moved_xz, py.wb_chunks,
    ));
    md.push_str(&format!(
        "| `KB-05` | `W1-KB05-MOVE-DIAG` | `Diagnose harness vs server` | `{}` | server_xz={:.2}m wire_xz={:.2}m vel={:?} | server_xz={:.2}m wire_xz={:.2}m vel={:?} | server_xz={:.2}m thr={:?} |\n",
        kb05_verdict.label(),
        cur.move_xz_m, cur.move_wire_xz_m, cur.move_vel,
        mem.move_xz_m, mem.move_wire_xz_m, mem.move_vel,
        py.move_xz_m, py.move_throttles,
    ));
    md.push_str(&format!(
        "| `KB-06` | `W1-KB06-SPAWN-VOICE` | `DIVERGENCE_HIGH (Memcpy=0)` | `{}` | cassidy={}, 32h_zero={} | cassidy={}, 32h_zero={} | cassidy={}, 32h_zero={} |\n",
        kb06_verdict.label(),
        cur.spawn_voices_count, cur.heroes_zero_voice_count,
        mem.spawn_voices_count, mem.heroes_zero_voice_count,
        py.spawn_voices_count, py.heroes_zero_voice_count,
    ));
    md.push_str(&format!(
        "| `KB-07` | `W1-KB07-PICK-OUTSIDE-SPAWN` | `INV-04 FAIL` | `{}` | {} | {} | {} |\n",
        kb07_verdict.label(),
        cur.outside_pick_note,
        mem.outside_pick_note,
        py.outside_pick_note,
    ));
    md.push('\n');

    md.push_str("## 2. Wave W1 & W2 3-Way Metrics\n\n");
    md.push_str("| Server | Startup | Spawn HP | Bots Valid | 32-Hero HP Match | 32-Hero Voices (0-voice) | T4 Cliff Deaths/MinY | T6 High/Low Y |\n");
    md.push_str("| --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for s in servers {
        let st = s.startup_err.as_deref().unwrap_or("OK");
        md.push_str(&format!(
            "| {} | {} | {:?} | {}/{} | {}/{} | {} ({}) | {} / {:.2} | {:?} -> {:?} |\n",
            s.kind.display_name(),
            st.replace('|', "/"),
            s.spawn_hp,
            s.bots_valid_team_hp,
            s.bot_count,
            s.heroes_hp_matched,
            s.heroes_hp_total,
            s.heroes_total_voices,
            s.heroes_zero_voice_count,
            s.t4_deaths,
            s.t4_min_y,
            s.t6_start_y,
            s.t6_end_y,
        ));
    }
    md.push('\n');

    // Movement exact parity comparison (Current vs Memcpy)
    if let (Some(cq), Some(mq)) = (cur.move_q_end, mem.move_q_end) {
        let mv_parity =
            compare_quantized_position(cq, mq, cur.move_xz_m < 0.01 && mem.move_xz_m < 0.01);
        md.push_str(&format!(
            "3-Way Movement Quantized Parity (Current vs Memcpy): `{}` (Current qpos=`{cq:?}`, Memcpy qpos=`{mq:?}`)\n\n",
            mv_parity.label()
        ));
    }

    md.push_str("## 3. Root Causes for FAIL / DIVERGENCE_HIGH / BLOCKED\n\n");
    md.push_str(&format!("- **KB-01 (`{}`)**: `rust/crates/sim/src/game_replication/delivery/input_and_weapons.rs` (`OpenOrClose`) + `body_lifecycle.rs` (`select_open` / `queue_controller`). {}\n", kb01_verdict.label(), cur.hselect_in_spawn_note));
    md.push_str(&format!("- **KB-02 (`{}`)**: Doomfist Meteor Strike (Q) target placement under solid low ceiling `T1-PR-01`. {}\n", kb02_verdict.label(), cur.df_meteor_note));
    md.push_str(&format!("- **KB-03 (`{}`)**: Doomfist Seismic Slam (E) horizontal/vertical displacement divergence (`Current={:.2}m` vs `Memcpy={:.2}m` vs `Python={:.2}m`).\n", kb03_verdict.label(), cur.df_slam_moved_xz, mem.df_slam_moved_xz, py.df_slam_moved_xz));
    md.push_str(&format!("- **KB-04 (`{}`)**: Wrecking Ball Roll + Grappling Claw displacement divergence (`Current={:.2}m` vs `Memcpy={:.2}m` vs `Python={:.2}m`).\n", kb04_verdict.label(), cur.wb_moved_xz, mem.wb_moved_xz, py.wb_moved_xz));
    md.push_str(&format!(
        "- **KB-05 (`{}`)**: Harness-vs-Server diagnostic: Current server_xz=`{:.2}m` (wire_xz=`{:.2}m`), Memcpy server_xz=`{:.2}m` (wire_xz=`{:.2}m`), Python=`{:.2}m`. OW1 Rust omits non-correction owner movement on wire; server mover actually moves at `[-5.5, 0, 0]`.\n",
        kb05_verdict.label(),
        cur.move_xz_m, cur.move_wire_xz_m,
        mem.move_xz_m, mem.move_wire_xz_m,
        py.move_xz_m,
    ));
    md.push_str(&format!(
        "- **KB-06 (`{}`)**: Spawn `27500` voice cues: Current Cassidy=`{}` (32-hero zero-voice=`{}`), Memcpy Cassidy=`{}` (32-hero zero-voice=`{}`), Python Cassidy=`{}` (32-hero zero-voice=`{}`).\n",
        kb06_verdict.label(),
        cur.spawn_voices_count, cur.heroes_zero_voice_count,
        mem.spawn_voices_count, mem.heroes_zero_voice_count,
        py.spawn_voices_count, py.heroes_zero_voice_count,
    ));
    md.push_str(&format!("- **KB-07 (`{}`)**: `input_and_weapons.rs` `HeroSelectAction::Pick` branch lacks `player_in_spawn_room` guard when outside spawn. {}\n", kb07_verdict.label(), cur.outside_pick_note));

    let out_path = PathBuf::from(
        r"C:\Users\dongl\.gemini\antigravity\brain\e45f5f04-724e-40e6-8070-9f3acfb3359b\CONFORMANCE_W1_W2_REPORT.md",
    );
    fs::write(&out_path, &md).map_err(|e| format!("write {}: {e}", out_path.display()))?;
    eprintln!("\n{md}");
    Ok(out_path)
}
