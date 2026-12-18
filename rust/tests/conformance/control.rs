use std::io::{Read, Write};
use std::net::{SocketAddrV4, TcpStream};
use std::time::Duration;

use serde::Deserialize;

use crate::wire_client::GameClient;

const MAX_STEP_CHUNK: u32 = 60;

pub fn format_room_hex(match_id: [u64; 2]) -> String {
    format!("{:016x}{:016x}", match_id[0], match_id[1])
}

pub fn http_json_request(
    addr: SocketAddrV4,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let mut stream = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(5))
        .map_err(|e| format!("http connect {addr}{path}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let body_str = body.unwrap_or("");
    let req = if body.is_some() {
        format!(
            "{method} {path} HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Origin: http://{addr}\r\n\
             Content-Type: application/json; charset=utf-8\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\r\n\
             {body_str}",
            body_str.len()
        )
    } else {
        format!(
            "{method} {path} HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Origin: http://{addr}\r\n\
             Connection: close\r\n\r\n"
        )
    };
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("http write {addr}{path}: {e}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("http read {addr}{path}: {e}"))?;
    let text = String::from_utf8_lossy(&raw);
    let (head, resp_body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| format!("malformed HTTP response from {addr}{path}: {text}"))?;
    let status_line = head.lines().next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("invalid HTTP status line '{status_line}'"))?;
    Ok((status, resp_body.to_owned()))
}

#[derive(Debug, Deserialize)]
pub struct ControlStatus {
    pub paused: bool,
    pub pending_steps: u32,
    pub sim_tick: u32,
    #[serde(default)]
    pub stepped_ticks: u32,
}

pub struct LockstepClient {
    addr: SocketAddrV4,
    room_hex: String,
}

impl LockstepClient {
    pub fn new(addr: SocketAddrV4, room_hex: String) -> Self {
        Self { addr, room_hex }
    }

    fn post_control(&self, payload: &str) -> Result<ControlStatus, String> {
        let path = format!("/api/debug/v1/rooms/{}/control", self.room_hex);
        let (status, body) = http_json_request(self.addr, "POST", &path, Some(payload))?;
        if status != 200 {
            return Err(format!(
                "control POST {path} returned HTTP {status}: {body}"
            ));
        }
        serde_json::from_str::<ControlStatus>(&body)
            .map_err(|e| format!("parse control status '{body}': {e}"))
    }

    pub fn pause(&self) -> Result<ControlStatus, String> {
        self.post_control(r#"{"action":"pause"}"#)
    }

    pub fn resume(&self) -> Result<ControlStatus, String> {
        self.post_control(r#"{"action":"resume"}"#)
    }

    pub fn step(&self, total_steps: u32) -> Result<ControlStatus, String> {
        if total_steps == 0 {
            return self.pause();
        }
        let mut remaining = total_steps;
        let mut last = None;
        let mut total_stepped = 0u32;
        while remaining > 0 {
            let chunk = remaining.min(MAX_STEP_CHUNK);
            let payload = format!(r#"{{"action":"step","steps":{chunk}}}"#);
            let st = self.post_control(&payload)?;
            total_stepped = total_stepped.saturating_add(st.stepped_ticks);
            remaining -= chunk;
            last = Some(st);
        }
        let mut out = last.ok_or_else(|| "no step executed".to_owned())?;
        out.stepped_ticks = total_stepped;
        Ok(out)
    }

    pub fn get_rust_state(addr: SocketAddrV4) -> Result<serde_json::Value, String> {
        let (status, body) = http_json_request(addr, "GET", "/api/debug/v1/state", None)?;
        if status != 200 {
            return Err(format!("GET /api/debug/v1/state returned {status}: {body}"));
        }
        serde_json::from_str(&body).map_err(|e| format!("parse debug state: {e}"))
    }
}

pub fn step_client_locked_tick(
    client: &mut GameClient,
    lockstep: &LockstepClient,
    buttons: u16,
    move_x: i8,
    move_y: i8,
    yaw: u16,
    pitch: i16,
) -> Result<ControlStatus, String> {
    let prev_tick = client.telemetry.server_tick;
    client.send_frame_with_messages(buttons, move_x, move_y, yaw, pitch)?;
    std::thread::sleep(Duration::from_millis(30));
    let status = lockstep.step(1)?;
    let deadline = std::time::Instant::now() + Duration::from_millis(500);
    while client.telemetry.server_tick <= prev_tick && std::time::Instant::now() < deadline {
        let _ = client.poll_drain()?;
        if client.telemetry.server_tick > prev_tick {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(status)
}

#[derive(Clone, Debug)]
pub enum LuaAssemblyAction {
    Teleport { x: f64, y: f64, z: f64 },
    SetHealth { health: f64 },
    SetUltCharge { percent: f64 },
    ResetCooldowns,
    SetHero { hero: String },
}

pub fn generate_lua_assembly_script(actions: &[LuaAssemblyAction]) -> String {
    let mut body = String::new();
    body.push_str(
        "return {\n\
           abi = 2,\n\
           info = { name = \"P1 Conformance Assembly\", version = \"1.0\" },\n\
           on_tick = function(ctx, dt)\n\
             local p = ctx.players[1]\n\
             if p == nil or p.entity == nil or p.entity == 0 or not p.alive or p.hero_guid == 0 then return {} end\n\
             return {\n",
    );
    for action in actions {
        match action {
            LuaAssemblyAction::Teleport { x, y, z } => {
                body.push_str(&format!(
                    "               {{ kind = \"teleport\", entity = p.entity, position = {{ {x:.4}, {y:.4}, {z:.4} }} }},\n"
                ));
            }
            LuaAssemblyAction::SetHealth { health } => {
                body.push_str(&format!(
                    "               {{ kind = \"set_health\", entity = p.entity, health = {health:.2} }},\n"
                ));
            }
            LuaAssemblyAction::SetUltCharge { percent } => {
                body.push_str(&format!(
                    "               {{ kind = \"set_ult_charge\", entity = p.entity, percent = {percent:.2} }},\n"
                ));
            }
            LuaAssemblyAction::ResetCooldowns => {
                body.push_str(
                    "               { kind = \"reset_cooldowns\", entity = p.entity },\n",
                );
            }
            LuaAssemblyAction::SetHero { hero } => {
                body.push_str(&format!(
                    "               {{ kind = \"set_hero\", entity = p.entity, hero = \"{hero}\" }},\n"
                ));
            }
        }
    }
    body.push_str(
        "             }\n\
           end\n\
         }\n",
    );
    body
}

pub fn python_dashboard_start_two_player_room(
    dashboard_addr: SocketAddrV4,
    host_account: &str,
    guest_account: &str,
) -> Result<u64, String> {
    let (cat_status, cat_body) =
        http_json_request(dashboard_addr, "GET", "/api/custom_room_catalog", None)?;
    if cat_status != 200 {
        return Err(format!(
            "GET /api/custom_room_catalog HTTP {cat_status}: {cat_body}"
        ));
    }
    let catalog: serde_json::Value =
        serde_json::from_str(&cat_body).map_err(|e| format!("parse catalog: {e}"))?;

    let maps = catalog["maps"]
        .as_array()
        .ok_or("catalog missing maps array")?;
    let selected_map = maps
        .iter()
        .find(|m| {
            m["modes"].as_array().is_some_and(|modes| !modes.is_empty())
                && m["name"]
                    .as_str()
                    .is_some_and(|n| !n.to_ascii_lowercase().contains("practice"))
        })
        .or_else(|| {
            maps.iter()
                .find(|m| m["modes"].as_array().is_some_and(|modes| !modes.is_empty()))
        })
        .ok_or("catalog has no map with modes")?;
    let map_guid = selected_map["guid"]
        .as_str()
        .ok_or("selected map missing guid")?;
    let modes = selected_map["modes"]
        .as_array()
        .ok_or("selected map missing modes array")?;
    let mode_guid = modes
        .first()
        .and_then(|m| m["guid"].as_str())
        .ok_or("selected map has no mode guid")?;

    let create_req = serde_json::json!({
        "action": "create",
        "account": host_account,
        "title": "P1 Two-Player Arena",
        "map": map_guid,
        "mode": mode_guid,
        "team": 0,
        "team0_size": 1,
        "team1_size": 1
    })
    .to_string();
    let (st, resp) = http_json_request(
        dashboard_addr,
        "POST",
        "/api/custom_room",
        Some(&create_req),
    )?;
    if st != 200 {
        return Err(format!("dashboard create HTTP {st}: {resp}"));
    }
    let created: serde_json::Value =
        serde_json::from_str(&resp).map_err(|e| format!("parse create resp: {e}"))?;
    let room_id = created["room"]["id"]
        .as_u64()
        .or_else(|| created["id"].as_u64())
        .ok_or_else(|| format!("missing room id in dashboard create response: {resp}"))?;

    let join_req = serde_json::json!({
        "action": "join",
        "account": guest_account,
        "room": room_id,
        "team": 1
    })
    .to_string();
    let (st, resp) =
        http_json_request(dashboard_addr, "POST", "/api/custom_room", Some(&join_req))?;
    if st != 200 {
        return Err(format!("dashboard join HTTP {st}: {resp}"));
    }

    let start_req = serde_json::json!({
        "action": "start",
        "account": host_account,
        "room": room_id
    })
    .to_string();
    let (st, resp) =
        http_json_request(dashboard_addr, "POST", "/api/custom_room", Some(&start_req))?;
    if st != 200 {
        return Err(format!("dashboard start HTTP {st}: {resp}"));
    }
    Ok(room_id)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrameReplayDiff {
    pub bit_exact: bool,
    pub compared_frames: usize,
    pub first_mismatch: Option<String>,
}

pub fn compare_frame_tapes(a: &[(u32, Vec<u8>)], b: &[(u32, Vec<u8>)]) -> FrameReplayDiff {
    let min_len = a.len().min(b.len());
    for idx in 0..min_len {
        let (tick_a, bytes_a) = &a[idx];
        let (tick_b, bytes_b) = &b[idx];
        if tick_a != tick_b {
            return FrameReplayDiff {
                bit_exact: false,
                compared_frames: idx,
                first_mismatch: Some(format!(
                    "frame[{idx}] tick mismatch: run_a={tick_a} run_b={tick_b}"
                )),
            };
        }
        if bytes_a != bytes_b {
            let min_b = bytes_a.len().min(bytes_b.len());
            let byte_off = (0..min_b)
                .find(|&i| bytes_a[i] != bytes_b[i])
                .unwrap_or(min_b);
            return FrameReplayDiff {
                bit_exact: false,
                compared_frames: idx,
                first_mismatch: Some(format!(
                    "frame[{idx}] (tick={tick_a}) payload mismatch at byte {byte_off} (len_a={}, len_b={})",
                    bytes_a.len(),
                    bytes_b.len()
                )),
            };
        }
    }
    if a.len() != b.len() {
        return FrameReplayDiff {
            bit_exact: false,
            compared_frames: min_len,
            first_mismatch: Some(format!(
                "frame count mismatch: run_a={} run_b={}",
                a.len(),
                b.len()
            )),
        };
    }
    FrameReplayDiff {
        bit_exact: true,
        compared_frames: min_len,
        first_mismatch: None,
    }
}
