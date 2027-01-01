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
    let _ = (stream.set_nodelay(true)).ok();
    let _ = (stream.set_read_timeout(Some(Duration::from_secs(10)))).ok();
    let _ = (stream.set_write_timeout(Some(Duration::from_secs(5)))).ok();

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
    pub sim_tick: u32,
    #[serde(default)]
    pub stepped_ticks: u32,
    #[serde(default)]
    pub pending_steps: u32,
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

    pub fn wait_settled(&self) -> Result<ControlStatus, String> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let state = Self::get_rust_state(self.addr)?;
            if let Some(rooms) = state.get("rooms").and_then(|v| v.as_array()) {
                let room = rooms
                    .iter()
                    .find(|r| {
                        r.get("id")
                            .and_then(|id| id.as_str())
                            .is_some_and(|id| id.eq_ignore_ascii_case(&self.room_hex))
                    })
                    .or_else(|| rooms.first());
                if let Some(ctrl) = room.and_then(|r| r.get("control")) {
                    let st = serde_json::from_value::<ControlStatus>(ctrl.clone())
                        .map_err(|e| format!("parse control status: {e}"))?;
                    if st.pending_steps == 0 {
                        return Ok(st);
                    }
                }
            }
            if std::time::Instant::now() >= deadline {
                return Err("timed out waiting for lockstep pending_steps to settle".to_owned());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn get_rust_state(addr: SocketAddrV4) -> Result<serde_json::Value, String> {
        let (status, body) = http_json_request(addr, "GET", "/api/debug/v1/state", None)?;
        if status != 200 {
            return Err(format!("GET /api/debug/v1/state returned {status}: {body}"));
        }
        serde_json::from_str(&body).map_err(|e| format!("parse debug state: {e}"))
    }

    pub fn get_rust_actors(addr: SocketAddrV4) -> Result<serde_json::Value, String> {
        let (status, body) = http_json_request(addr, "GET", "/api/debug/v1/actors", None)?;
        if status != 200 {
            return Err(format!(
                "GET /api/debug/v1/actors returned {status}: {body}"
            ));
        }
        serde_json::from_str(&body).map_err(|e| format!("parse debug actors: {e}"))
    }
}

/// Persistent HTTP/1.1 keep-alive poller for `/api/debug/v1/actors`.
pub struct ActorsKeepAliveClient {
    addr: SocketAddrV4,
    stream: Option<TcpStream>,
    req: Vec<u8>,
}

impl ActorsKeepAliveClient {
    pub fn new(addr: SocketAddrV4) -> Self {
        let req = format!(
            "GET /api/debug/v1/actors HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Origin: http://{addr}\r\n\
             Connection: keep-alive\r\n\r\n"
        )
        .into_bytes();
        Self {
            addr,
            stream: None,
            req,
        }
    }

    fn connect(&mut self) -> Result<&mut TcpStream, String> {
        if self.stream.is_none() {
            let stream = TcpStream::connect_timeout(&self.addr.into(), Duration::from_secs(2))
                .map_err(|e| format!("keep-alive connect {}: {e}", self.addr))?;
            let _ = (stream.set_nodelay(true)).ok();
            let _ = (stream.set_read_timeout(Some(Duration::from_secs(2)))).ok();
            let _ = (stream.set_write_timeout(Some(Duration::from_secs(2)))).ok();
            self.stream = Some(stream);
        }
        Ok(self.stream.as_mut().expect("stream initialized"))
    }

    fn fetch_once(&mut self) -> Result<serde_json::Value, String> {
        let _ = self.connect()?;
        let stream = self.stream.as_mut().expect("stream initialized");
        stream
            .write_all(&self.req)
            .map_err(|e| format!("keep-alive write: {e}"))?;
        let mut buf = Vec::with_capacity(1024);
        let mut chunk = [0u8; 1024];
        let head_end = loop {
            let n = stream
                .read(&mut chunk)
                .map_err(|e| format!("keep-alive read head: {e}"))?;
            if n == 0 {
                return Err("keep-alive eof in head".to_owned());
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let head = std::str::from_utf8(&buf[..head_end])
            .map_err(|e| format!("keep-alive header utf8: {e}"))?;
        let status_line = head.lines().next().unwrap_or("");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| format!("invalid HTTP status line '{status_line}'"))?;
        let content_len = head
            .lines()
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("content-length")
                    .then(|| v.trim().parse::<usize>().ok())
                    .flatten()
            })
            .ok_or_else(|| "missing Content-Length header".to_owned())?;
        let should_close = head.lines().any(|line| {
            line.split_once(':').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("connection")
                    && v.trim().eq_ignore_ascii_case("close")
            })
        });
        let total = head_end + content_len;
        while buf.len() < total {
            let n = stream
                .read(&mut chunk)
                .map_err(|e| format!("keep-alive read body: {e}"))?;
            if n == 0 {
                return Err("keep-alive eof in body".to_owned());
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        if should_close {
            self.stream = None;
        }
        if status != 200 {
            let text = String::from_utf8_lossy(&buf[head_end..total]);
            return Err(format!(
                "GET /api/debug/v1/actors returned {status}: {text}"
            ));
        }
        serde_json::from_slice(&buf[head_end..total])
            .map_err(|e| format!("parse keep-alive actors: {e}"))
    }

    pub fn get_actors(&mut self) -> Result<serde_json::Value, String> {
        match self.fetch_once() {
            Ok(val) => Ok(val),
            Err(_) => {
                self.stream = None;
                self.fetch_once()
            }
        }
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
    let status = lockstep.step(1)?;
    let deadline = std::time::Instant::now() + Duration::from_millis(500);
    while client.telemetry.server_tick <= prev_tick && std::time::Instant::now() < deadline {
        let _ = client.poll_drain()?;
        if client.telemetry.server_tick > prev_tick {
            break;
        }
        std::thread::yield_now();
    }
    if client.telemetry.server_tick <= prev_tick {
        return Err(format!(
            "step_client_locked_tick timed out waiting for server_tick > {prev_tick} (got {})",
            client.telemetry.server_tick
        ));
    }
    Ok(status)
}

#[derive(Clone, Debug)]
pub enum LuaAssemblyAction {
    Teleport { x: f64, y: f64, z: f64 },
    SetHealth { health: f64 },
    SetUltCharge { percent: f64 },
    ResetCooldowns,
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
        }
    }
    body.push_str(
        "             }\n\
           end\n\
         }\n",
    );
    body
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
