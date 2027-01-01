use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hmac::{Hmac, Mac};
use sha2::Sha256;

use orpheus::bnet_session_key::session_key;
use orpheus::game_messages::{self, EncodedMessage, Message};
use orpheus::game_parameters::{CLIENT_GAME_MESSAGE, OPEN_OR_CLOSE, PICK_HERO};
use orpheus::lobby_custom_room::{
    CREATE_GAME, CUSTOM_GAMES, CUSTOM_LOBBY, GAME_REQUEST, JOIN_MATCH_LOBBY, MATCH_LOBBY_OUT,
    ROOM_ACTION, SAVE_SETTINGS,
};
use orpheus::lobby_login::{LOGIN_MESSAGE, OUT_CONNECT};
use orpheus::match_handoff::{HANDOFF, HANDOFF_MESSAGE, Handoff, MATCH_LOBBY};
use orpheus::retail_templates::IN_CONNECT;
use orpheus::world::{
    ARMOUR_POOL, GAME_MODE_ENTITY, MOVEMENT_AXIS_BITS, POSITION_UNITS, SHIELDS_POOL, SKIN_THEME,
    WITH_MOVEMENT, WITH_SCALE, WITH_SKIN, WITH_TRANSFORM,
};
use orpheus_wire::bits::{BitReader, BitWriter};
use orpheus_wire::game_link::{
    ACK, FIN, KIND_CONTROL, KIND_FRAME, LinkCipher, MAX_DATAGRAM, Packet, ReceiveWindow, SYN,
};
use orpheus_wire::jam_cipher::Jam;
use orpheus_wire::jam_codec::{Fields, Schemas, Value};
use orpheus_wire::jam_framing::{self, FrameReader};

const GROUPS: [u32; 7] = [
    IN_CONNECT,
    OUT_CONNECT,
    GAME_REQUEST,
    CUSTOM_GAMES,
    MATCH_LOBBY,
    MATCH_LOBBY_OUT,
    HANDOFF,
];
const ROOM_JOINED: u32 = 53000;
const ROOM_ROSTER: u32 = 53002;
const START_ACTION: u64 = 1;

pub struct LobbyClient {
    stream: TcpStream,
    tx: Jam,
    reader: FrameReader,
    frames: Vec<Vec<u8>>,
    schemas: Arc<Schemas>,
    pub name: String,
}

impl LobbyClient {
    pub fn login(addr: SocketAddrV4, schemas: Arc<Schemas>, name: &str) -> Result<Self, String> {
        let mut stream = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(10))
            .map_err(|e| format!("tcp connect {addr}: {e}"))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .map_err(|e| format!("set_read_timeout: {e}"))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .map_err(|e| format!("set_write_timeout: {e}"))?;

        let (mut tx, rx) = client_handshake(&mut stream)?;
        let mut announcement = vec![0u8, 0u8];
        announcement.extend_from_slice(&(GROUPS.len() as u32).to_le_bytes());
        for group in GROUPS {
            announcement.extend_from_slice(&group.to_le_bytes());
        }
        jam_framing::send_frame(&mut stream, &mut tx, &announcement)
            .map_err(|e| format!("send announcement: {e}"))?;

        let key = session_key(name).map_err(|e| format!("session_key: {e}"))?;
        let mut client = Self {
            stream,
            tx,
            reader: FrameReader::new(rx),
            frames: Vec::new(),
            schemas,
            name: name.to_owned(),
        };
        client.send(
            OUT_CONNECT,
            LOGIN_MESSAGE,
            Fields::from([(
                0xb8,
                Value::Struct(Fields::from([(
                    0x20,
                    Value::Array(
                        key.into_iter()
                            .map(|b| Value::Unsigned(u64::from(b)))
                            .collect(),
                    ),
                )])),
            )]),
        )?;
        Ok(client)
    }

    fn header(&self, group: u32, id: u32) -> Result<Vec<u8>, String> {
        let wire = GROUPS
            .iter()
            .position(|&g| g == group)
            .ok_or_else(|| format!("unknown group {group:#x}"))? as u8
            + 1;
        self.schemas
            .header(group, wire, id)
            .map_err(|e| format!("schema header {group:#x}/{id}: {e}"))
    }

    pub fn send(&mut self, group: u32, id: u32, fields: Fields) -> Result<(), String> {
        let mut frame = self.header(group, id)?;
        let encoded = self
            .schemas
            .encode(group, id, &fields)
            .map_err(|e| format!("encode {group:#x}/{id}: {e}"))?;
        frame.extend(encoded);
        jam_framing::send_frame(&mut self.stream, &mut self.tx, &frame)
            .map_err(|e| format!("send_frame: {e}"))
    }

    fn read_matching(&mut self, prefix: &[u8], timeout: Duration) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 8192];
        loop {
            if let Some(pos) = self.frames.iter().position(|f| f.starts_with(prefix)) {
                return Ok(self.frames.remove(pos));
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "{} timed out waiting for prefix {prefix:?}",
                    self.name
                ));
            }
            let n = self
                .stream
                .read(&mut buf)
                .map_err(|e| format!("{} read {prefix:?}: {e}", self.name))?;
            if n == 0 {
                return Err(format!("{} EOF waiting for {prefix:?}", self.name));
            }
            self.frames.extend(self.reader.feed(&buf[..n]));
        }
    }

    pub fn read_msg(&mut self, group: u32, id: u32, timeout: Duration) -> Result<Fields, String> {
        let header = self.header(group, id)?;
        let frame = self.read_matching(&header, timeout)?;
        self.schemas
            .decode(group, id, &frame[header.len()..], true)
            .map_err(|e| format!("decode {group:#x}/{id}: {e}"))
    }

    pub fn request_practice_range(&mut self) -> Result<(Handoff, u16), String> {
        self.send(
            GAME_REQUEST,
            CREATE_GAME,
            Fields::from([(0x78, Value::Unsigned(2)), (0xa8, Value::Unsigned(4))]),
        )?;
        self.receive_handoff(Duration::from_secs(20))
    }

    pub fn create_custom_game(&mut self, name: &str) -> Result<Value, String> {
        self.send(
            GAME_REQUEST,
            CREATE_GAME,
            Fields::from([
                (0x78, Value::Unsigned(1)),
                (0x80, Value::String(name.to_owned())),
                (0xa8, Value::Unsigned(4)),
            ]),
        )?;
        let joined = self.read_msg(MATCH_LOBBY, ROOM_JOINED, Duration::from_secs(15))?;
        let Value::Struct(inner) = joined.get(&0x78).ok_or("missing 0x78 in ROOM_JOINED")? else {
            return Err("ROOM_JOINED 0x78 not struct".to_owned());
        };
        inner
            .get(&0x30)
            .cloned()
            .ok_or_else(|| "ROOM_JOINED missing 0x30 room key".to_owned())
    }

    pub fn join_custom_game(&mut self, room_key: &Value) -> Result<(), String> {
        self.send(
            MATCH_LOBBY_OUT,
            JOIN_MATCH_LOBBY,
            Fields::from([
                (0x78, room_key.clone()),
                (0x98, Value::Signed(CUSTOM_LOBBY as i64)),
            ]),
        )?;
        let _ = self.read_msg(MATCH_LOBBY, ROOM_JOINED, Duration::from_secs(15))?;
        let _ = self.read_msg(MATCH_LOBBY, ROOM_ROSTER, Duration::from_secs(15))?;
        Ok(())
    }

    pub fn set_start_immediately(&mut self) -> Result<(), String> {
        let rules = || {
            Value::Struct(Fields::from([
                (0xa8, Value::Unsigned(0x0fd0_0000_0000_002c)), // HYBRID_PRESET
                (0xb0, Value::Unsigned(0x0230_0000_0000_0010)), // SKIRMISH
                (
                    0xc0,
                    Value::Array(
                        [0u64, 1u64]
                            .into_iter()
                            .map(|team| {
                                Value::Struct(Fields::from([
                                    (0x60, Value::Unsigned(team)),
                                    (0x61, Value::Unsigned(6)),
                                ]))
                            })
                            .collect(),
                    ),
                ),
                (
                    0xd8,
                    Value::Array(vec![Value::Struct(Fields::from([
                        (0, Value::Unsigned(9673)), // START_IMMEDIATELY
                        (4, Value::Unsigned(9672)), // SETTING_START_MODE
                        (6, Value::Unsigned(3)),    // value_type = enum
                    ]))]),
                ),
                (0x108, Value::Unsigned(1)),
            ]))
        };
        let map = Value::Struct(Fields::from([
            (0, rules()),
            (0x138, Value::Unsigned(0x0800_0000_0000_00d4)), // KING_ROW
        ]));
        let access = Value::Struct(Fields::from([
            (0, Value::Unsigned(3)),
            (4, Value::Unsigned(1)),
            (8, Value::Unsigned(2)),
        ]));
        let options = Value::Struct(Fields::from([
            (0, Value::Array(vec![map])),
            (0x18, Value::Array(vec![rules()])),
            (0x1d0, access),
        ]));
        self.send(GAME_REQUEST, SAVE_SETTINGS, Fields::from([(0x78, options)]))?;
        let _ = self.read_msg(MATCH_LOBBY, ROOM_ROSTER, Duration::from_secs(15))?;
        Ok(())
    }

    pub fn start_custom_game(&mut self) -> Result<(), String> {
        let _ = (jam_framing::send_frame(&mut self.stream, &mut self.tx, &jam_framing::PONG)).ok();
        self.send(
            GAME_REQUEST,
            ROOM_ACTION,
            Fields::from([(0x78, Value::Unsigned(START_ACTION))]),
        )
    }

    pub fn receive_handoff(&mut self, timeout: Duration) -> Result<(Handoff, u16), String> {
        let referral = self.read_msg(HANDOFF, HANDOFF_MESSAGE, timeout)?;
        let Some(Value::Struct(ticket)) = referral.get(&0x80) else {
            return Err("handoff missing 0x80".to_owned());
        };
        let key = |offset: u32| -> Result<[u8; 32], String> {
            let Some(Value::Array(bytes)) = ticket.get(&offset) else {
                return Err(format!("handoff missing key at {offset:#x}"));
            };
            if bytes.len() != 32 {
                return Err(format!("handoff key len {} != 32", bytes.len()));
            }
            let mut out = [0u8; 32];
            for (i, v) in bytes.iter().enumerate() {
                out[i] = u8::try_from(codec_u64(v)?).map_err(|e| format!("key byte: {e}"))?;
            }
            Ok(out)
        };
        let Some(Value::Struct(id)) = ticket.get(&0) else {
            return Err("handoff missing match id".to_owned());
        };
        let port = codec_u64(ticket.get(&0x2c).ok_or("handoff missing port")?)? as u16;
        let conn = codec_u64(ticket.get(&0x28).ok_or("handoff missing conn")?)? as u32;
        let handoff = Handoff {
            conn,
            key_in: key(0xae)?,
            key_out: key(0xce)?,
            match_id: [
                codec_u64(id.get(&0).ok_or("match id 0")?)?,
                codec_u64(id.get(&8).ok_or("match id 8")?)?,
            ],
        };
        Ok((handoff, port))
    }
}

fn codec_u64(v: &Value) -> Result<u64, String> {
    match v {
        Value::Unsigned(x) => Ok(*x),
        Value::Signed(x) => u64::try_from(*x).map_err(|e| format!("signed u64: {e}")),
        other => Err(format!("expected integer, got {other:?}")),
    }
}

fn client_handshake(stream: &mut TcpStream) -> Result<(Jam, Jam), String> {
    fn proof(first: &[u8], second: &[u8]) -> [u8; 32] {
        let mut mac = Hmac::<Sha256>::new_from_slice(&[0u8; 32]).expect("HMAC accepts zero key");
        mac.update(first);
        mac.update(second);
        mac.finalize().into_bytes().into()
    }
    stream
        .write_all(b"HELLO PRO CLIENT\0")
        .map_err(|e| format!("write hello: {e}"))?;
    let mut hello = [0u8; 17];
    stream
        .read_exact(&mut hello)
        .map_err(|e| format!("read hello: {e}"))?;
    if &hello != b"HELLO PRO SERVER\0" {
        return Err(format!("unexpected server hello: {hello:?}"));
    }
    let nonce = [0x83u8; 40];
    stream
        .write_all(&nonce)
        .map_err(|e| format!("write nonce: {e}"))?;
    let mut challenge = [0u8; 65];
    stream
        .read_exact(&mut challenge)
        .map_err(|e| format!("read challenge: {e}"))?;
    let mut answer = [0u8; 40];
    let client_proof = proof(&nonce[8..], &challenge[33..]);
    answer[8..].copy_from_slice(&client_proof);
    stream
        .write_all(&answer)
        .map_err(|e| format!("write answer: {e}"))?;
    let mut state = [0u8; 324];
    stream
        .read_exact(&mut state)
        .map_err(|e| format!("read state: {e}"))?;
    let server_proof = proof(&challenge[33..], &nonce[8..]);
    if state[..32] != server_proof {
        return Err("server proof mismatch".to_owned());
    }
    let mut rx = Jam::new(&client_proof);
    rx.crypt_in_place(&mut state[32..]);
    Ok((Jam::new(&server_proof), rx))
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedHit {
    pub tick: u32,
    pub target: u32,
    pub dealt: u64,
    pub critical: bool,
    pub killed: bool,
    pub shot_frame: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedHealConfirm {
    pub tick: u32,
    pub target: u32,
    pub amount: u64,
    pub shot_frame: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedHealEvent {
    pub tick: u32,
    pub healer: u32,
    pub target: u32,
    pub amount: u64,
    pub full: bool,
    pub loadout: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedDamageReceived {
    pub tick: u32,
    pub source: u32,
    pub victim: u32,
    pub dealt: f32,
    pub origin: Option<[f32; 3]>,
    pub impact_point: Option<[f32; 3]>,
    pub normal: Option<[f32; 3]>,
    pub contact_set: u16,
    pub critical: bool,
    pub armor_or_shield: bool,
    pub special_vfx: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedDeath {
    pub tick: u32,
    pub source: u32,
    pub killed_by: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedElim {
    pub tick: u32,
    pub killer: u32,
    pub victim: u32,
    pub loadout: u64,
    pub fire: u8,
    pub assist: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedVoice {
    pub tick: u32,
    pub speaker: u32,
    pub listener: u32,
    pub stimulus: u64,
    pub line: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HealthPoolSlot {
    pub id: u32,
    pub kind: u32,
    pub max: f32,
    pub current: f32,
    pub is_temporary: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecodedMovement {
    pub record_frame: u32,
    pub flags: u32,
    pub yaw: i32,
    pub pitch: i32,
    pub body_pitch: i32,
    pub quantized_position: [i64; 3],
    pub position: [f64; 3],
    pub quantized_velocity: [i64; 3],
    pub velocity: [f64; 3],
    pub throttles: [i8; 2],
    pub input_frame: Option<u32>,
    pub input_throttles: [i8; 2],
    pub speed_scale: f32,
    pub parent: Option<(u32, u32)>,
}

#[derive(Clone, Debug, Default)]
pub struct TrackedEntity {
    pub entity: u32,
    pub definition: Option<u32>,
    pub create_flags: Option<u8>,
    pub create_pos: Option<[f32; 3]>,
    pub create_rot: Option<[f32; 4]>,
    pub create_scale: Option<[f32; 3]>,
    pub create_movement: Option<DecodedMovement>,
    pub ch3_movement_count: usize,
    pub pos: Option<[f32; 3]>,
    pub quantized_pos: Option<[i64; 3]>,
    pub movement_flags: Option<u32>,
    pub movement: Option<DecodedMovement>,
    pub team_filter: Option<u64>,
    pub team: Option<u8>,
    pub health_pools: BTreeMap<usize, HealthPoolSlot>,
    pub base_health: Option<f32>,
    pub base_max_health: Option<f32>,
    pub total_health: Option<f32>,
    pub total_max_health: Option<f32>,
    pub armor_health: Option<f32>,
    pub shield_health: Option<f32>,
    pub temp_armor_health: Option<f32>,
    pub temp_shield_health: Option<f32>,
    pub possessed_body: Option<u32>,
    pub pet_owner: Option<u32>,
    pub destroyed: bool,
    pub anim_chunks: usize,
    pub projectile_launches: usize,
    pub projectile_releases: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecodedProjectileRelease {
    pub tick: u32,
    pub entity: u32,
    pub position: [f32; 3],
    pub explosion_frame: u32,
}

impl DecodedProjectileRelease {
    pub fn is_hidden_position(&self) -> bool {
        self.position[1] <= -999.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawScriptChunk {
    pub tick: u32,
    pub entity: u32,
    pub first: u32,
    pub span: u32,
    pub width: usize,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightHeaderEvent {
    pub tick: u32,
    pub star_entity: u32,
    pub target_entity: u32,
    pub category: u32,
    pub star_hero: u64,
    pub start_tick: u32,
    pub end_tick: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommendationCardEvent {
    pub tick: u32,
    pub card_index: i64,
    pub owner: u32,
    pub hero: u64,
    pub stat_guid: u64,
    pub value: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardVoteUpdateEvent {
    pub tick: u32,
    pub card_index: u32,
    pub votes: u32,
    pub epic: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetworkFaultProfile {
    pub drop_every_n: Option<u32>,
    pub reorder_pairs: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WireTelemetry {
    pub server_tick: u32,
    pub frames_received: usize,
    pub hits: Vec<DecodedHit>,
    pub heal_confirms: Vec<DecodedHealConfirm>,
    pub heal_events: Vec<DecodedHealEvent>,
    pub damage_received: Vec<DecodedDamageReceived>,
    pub deaths: Vec<DecodedDeath>,
    pub eliminations: Vec<DecodedElim>,
    pub voices: Vec<DecodedVoice>,
    pub highlight_headers: Vec<HighlightHeaderEvent>,
    pub commendation_cards: Vec<CommendationCardEvent>,
    pub card_vote_updates: Vec<CardVoteUpdateEvent>,
    pub entities: BTreeMap<u32, TrackedEntity>,
    pub created_count: usize,
    pub destroyed_count: usize,
    pub created_events: Vec<(u32, u32, Option<u32>)>,
    pub destroyed_events: Vec<(u32, u32)>,
    pub script_chunk_count: usize,
    pub projectile_launch_count: usize,
    pub projectile_release_count: usize,
    pub projectile_releases: Vec<DecodedProjectileRelease>,
    pub other_messages: Vec<u32>,
    pub saw_load_20300: bool,
    pub saw_ownership_20302: bool,
    pub local_controller: Option<u32>,
    pub record_raw_frames: bool,
    pub raw_world_frames: Vec<(u32, Vec<u8>)>,
    pub controller_scripts: Vec<RawScriptChunk>,
    pub body_scripts: Vec<RawScriptChunk>,
}

impl WireTelemetry {
    pub fn clear_events(&mut self) {
        self.hits.clear();
        self.heal_confirms.clear();
        self.heal_events.clear();
        self.damage_received.clear();
        self.deaths.clear();
        self.eliminations.clear();
        self.voices.clear();
        self.highlight_headers.clear();
        self.commendation_cards.clear();
        self.card_vote_updates.clear();
        self.created_count = 0;
        self.destroyed_count = 0;
        self.created_events.clear();
        self.destroyed_events.clear();
        self.script_chunk_count = 0;
        self.projectile_launch_count = 0;
        self.projectile_release_count = 0;
        self.projectile_releases.clear();
        self.other_messages.clear();
        self.raw_world_frames.clear();
        self.controller_scripts.clear();
        self.body_scripts.clear();
    }
}

pub struct GameClient {
    socket: UdpSocket,
    cipher: LinkCipher,
    connection: u32,
    next_seq: u32,
    window: ReceiveWindow,
    schemas: Arc<Schemas>,
    queued_reliable: Vec<EncodedMessage>,
    queued_unreliable: Vec<EncodedMessage>,
    next_reliable_seq: u32,
    fault_profile: Option<NetworkFaultProfile>,
    fault_tx_counter: u32,
    reorder_hold: Option<Vec<u8>>,
    pub cmd_seq: u32,
    pub telemetry: WireTelemetry,
}

impl GameClient {
    pub fn connect(
        addr: SocketAddr,
        handoff: &Handoff,
        schemas: Arc<Schemas>,
    ) -> Result<Self, String> {
        Self::connect_with_step(addr, handoff, schemas, || Ok(()))
    }

    pub fn connect_with_step<F>(
        addr: SocketAddr,
        handoff: &Handoff,
        schemas: Arc<Schemas>,
        mut step_fn: F,
    ) -> Result<Self, String>
    where
        F: FnMut() -> Result<(), String>,
    {
        let socket = UdpSocket::bind("127.0.0.1:0").map_err(|e| format!("udp bind: {e}"))?;
        socket
            .connect(addr)
            .map_err(|e| format!("udp connect {addr}: {e}"))?;
        socket
            .set_read_timeout(Some(Duration::from_millis(80)))
            .map_err(|e| format!("set_read_timeout: {e}"))?;

        let mut client = Self {
            socket,
            cipher: LinkCipher::new(handoff.key_out, handoff.key_in),
            connection: handoff.conn,
            next_seq: 0,
            window: ReceiveWindow::default(),
            schemas,
            queued_reliable: Vec::new(),
            queued_unreliable: Vec::new(),
            next_reliable_seq: 1,
            fault_profile: None,
            fault_tx_counter: 0,
            reorder_hold: None,
            cmd_seq: 1,
            telemetry: WireTelemetry::default(),
        };

        client.send_packet(SYN, Vec::new())?;
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut buf = [0u8; MAX_DATAGRAM];
        loop {
            if Instant::now() >= deadline {
                return Err("timed out waiting for UDP SYN|ACK".to_owned());
            }
            match client.socket.recv(&mut buf) {
                Ok(n) => {
                    let pkt = client
                        .cipher
                        .open(&buf[..n])
                        .map_err(|e| format!("open SYN|ACK failed: {e}"))?;
                    if pkt.kind == KIND_CONTROL && (pkt.flags & (SYN | ACK)) == (SYN | ACK) {
                        client.window.accept(pkt.seq);
                        client.send_packet(ACK, Vec::new())?;
                        break;
                    }
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    step_fn()?;
                }
                Err(e) => return Err(format!("recv SYN|ACK: {e}")),
            }
        }

        // Wait for 20300 (load instance) and reply with 21602 (loaded) at reliable seq 0
        let load_deadline = Instant::now() + Duration::from_secs(10);
        while !client.telemetry.saw_load_20300 {
            if Instant::now() >= load_deadline {
                return Err("timed out waiting for 20300 load message".to_owned());
            }
            step_fn()?;
            let _ = (client.poll_once()).ok();
        }
        let loaded = game_messages::encode(&client.schemas, 21602, &Fields::new())
            .map_err(|e| format!("encode 21602: {e}"))?;
        let mut payload = BitWriter::new();
        game_messages::write_channel(&mut payload, &[(0, loaded)], &[])
            .map_err(|e| format!("write_channel 21602: {e}"))?;
        client.send_packet(ACK, payload.into_bytes())?;

        // Wait for 20302 (ownership) and initial world baseline
        let base_deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < base_deadline {
            step_fn()?;
            let _ = (client.poll_once()).ok();
            if client.telemetry.saw_ownership_20302 && !client.telemetry.entities.is_empty() {
                break;
            }
        }
        client.cmd_seq = client.telemetry.server_tick.saturating_add(1);
        Ok(client)
    }

    pub fn set_fault_profile(
        &mut self,
        profile: Option<NetworkFaultProfile>,
    ) -> Result<(), String> {
        self.fault_profile = profile;
        self.fault_tx_counter = 0;
        if profile.is_none() {
            self.flush_reordered()?;
        }
        Ok(())
    }

    pub fn flush_reordered(&mut self) -> Result<(), String> {
        if let Some(held) = self.reorder_hold.take() {
            self.socket
                .send(&held)
                .map_err(|e| format!("udp send held: {e}"))?;
        }
        Ok(())
    }

    fn send_packet(&mut self, flags: u8, payload: Vec<u8>) -> Result<(), String> {
        let packet = Packet {
            conn: self.connection,
            kind: if payload.is_empty() {
                KIND_CONTROL
            } else {
                KIND_FRAME
            },
            seq: self.next_seq,
            ack: self.window.expected,
            ack_bits: self.window.bits,
            flags,
            payload,
        };
        self.next_seq += 1;
        let sealed = self
            .cipher
            .seal(&packet)
            .map_err(|e| format!("seal packet: {e}"))?;
        if let Some(fault) = self.fault_profile {
            self.fault_tx_counter = self.fault_tx_counter.wrapping_add(1);
            if let Some(n) = fault.drop_every_n.filter(|&n| n > 0) {
                if self.fault_tx_counter % n == 0 {
                    return Ok(());
                }
            }
            if fault.reorder_pairs {
                if let Some(prev) = self.reorder_hold.take() {
                    self.socket
                        .send(&sealed)
                        .map_err(|e| format!("udp send: {e}"))?;
                    self.socket
                        .send(&prev)
                        .map_err(|e| format!("udp send reordered: {e}"))?;
                } else {
                    self.reorder_hold = Some(sealed);
                }
                return Ok(());
            }
        }
        self.socket
            .send(&sealed)
            .map_err(|e| format!("udp send: {e}"))?;
        Ok(())
    }

    pub fn queue_game_message(&mut self, id: u32, fields: Fields) -> Result<(), String> {
        let enc = game_messages::encode(&self.schemas, id, &fields)
            .map_err(|e| format!("encode game msg {id}: {e}"))?;
        self.queued_reliable.push(enc);
        Ok(())
    }

    pub fn send_game_msg(&mut self, guid: u64, parameters: Vec<u8>) -> Result<(), String> {
        let controller = self
            .telemetry
            .local_controller
            .or_else(|| {
                self.telemetry
                    .entities
                    .keys()
                    .copied()
                    .find(|&e| (e & 0xFFFF_F0FF) == 0xA000_0000 && e != 0)
            })
            .unwrap_or(orpheus::world::player_entity(0));
        self.queue_game_message(
            CLIENT_GAME_MESSAGE,
            Fields::from([
                (
                    0x78,
                    Value::Struct(Fields::from([(0, Value::Unsigned(u64::from(controller)))])),
                ),
                (0x80, Value::Blob(parameters)),
                (0xa8, Value::Unsigned(guid)),
                (0xb0, Value::Signed(3)),
            ]),
        )
    }

    pub fn send_pick_hero(&mut self, hero_guid: u64) -> Result<(), String> {
        self.send_game_msg(PICK_HERO, hero_guid.to_le_bytes().to_vec())
    }

    pub fn send_open_or_close_hero_select(&mut self, open: bool) -> Result<(), String> {
        self.send_game_msg(OPEN_OR_CLOSE, vec![u8::from(open)])
    }

    pub fn send_reliable_only(&mut self) -> Result<(), String> {
        if self.queued_reliable.is_empty() && self.queued_unreliable.is_empty() {
            return Ok(());
        }
        let reliable: Vec<(u32, EncodedMessage)> = self
            .queued_reliable
            .drain(..)
            .map(|msg| {
                let seq = self.next_reliable_seq;
                self.next_reliable_seq = self.next_reliable_seq.wrapping_add(1);
                (seq, msg)
            })
            .collect();
        let unreliable = std::mem::take(&mut self.queued_unreliable);
        let mut payload = BitWriter::new();
        game_messages::write_channel(&mut payload, &reliable, &unreliable)
            .map_err(|e| format!("write_channel: {e}"))?;
        self.send_packet(ACK, payload.into_bytes())
    }

    pub fn send_frame_with_messages(
        &mut self,
        buttons: u16,
        move_x: i8,
        move_y: i8,
        yaw: u16,
        pitch: i16,
    ) -> Result<(), String> {
        if self.cmd_seq <= self.telemetry.server_tick {
            self.cmd_seq = self.telemetry.server_tick.saturating_add(1);
        } else if self.cmd_seq > self.telemetry.server_tick.saturating_add(8) {
            self.cmd_seq = self.telemetry.server_tick.saturating_add(2);
        }
        let first = self.cmd_seq;
        self.cmd_seq = self.cmd_seq.wrapping_add(1);

        let mut input = BitWriter::new();
        input.bits(0, 24).map_err(|e| e.to_string())?;
        input.bits(1, 8).map_err(|e| e.to_string())?;
        input
            .bits(u64::from(first), 32)
            .map_err(|e| e.to_string())?;
        if move_x == 0 && move_y == 0 {
            input.bit(false);
        } else {
            input.bit(true); // throttles present
            input.bit(false); // explicit signed 8-bit form (not 3-bit cardinal)
            input.bit(move_x != 0);
            if move_x != 0 {
                input
                    .signed(i64::from(move_x), 8)
                    .map_err(|e| e.to_string())?;
            }
            input.bit(move_y != 0);
            if move_y != 0 {
                input
                    .signed(i64::from(move_y), 8)
                    .map_err(|e| e.to_string())?;
            }
        }
        input
            .signed(i64::from(yaw as i16), 16)
            .map_err(|e| e.to_string())?;
        input
            .signed(i64::from(pitch), 16)
            .map_err(|e| e.to_string())?;
        input
            .bits(u64::from(buttons), 24)
            .map_err(|e| e.to_string())?;
        input.bits(0, 8).map_err(|e| e.to_string())?;
        input.bits(0, 16).map_err(|e| e.to_string())?;

        let reliable: Vec<(u32, EncodedMessage)> = self
            .queued_reliable
            .drain(..)
            .map(|msg| {
                let seq = self.next_reliable_seq;
                self.next_reliable_seq = self.next_reliable_seq.wrapping_add(1);
                (seq, msg)
            })
            .collect();
        let unreliable = std::mem::take(&mut self.queued_unreliable);

        let mut payload = BitWriter::new();
        game_messages::write_channel(&mut payload, &reliable, &unreliable)
            .map_err(|e| format!("write_channel: {e}"))?;
        payload.bit(true);
        payload
            .bits(input.bit_len() as u64, 32)
            .map_err(|e| e.to_string())?;
        payload
            .raw_bits(input.as_bytes(), input.bit_len())
            .map_err(|e| e.to_string())?;
        self.send_packet(ACK, payload.into_bytes())
    }

    pub fn poll_once(&mut self) -> Result<bool, String> {
        let mut buf = [0u8; MAX_DATAGRAM];
        match self.socket.recv(&mut buf) {
            Ok(n) => {
                let pkt = self
                    .cipher
                    .open(&buf[..n])
                    .map_err(|e| format!("open frame failed: {e}"))?;
                self.window.accept(pkt.seq);
                if pkt.kind == KIND_FRAME && !pkt.payload.is_empty() {
                    self.decode_world_frame(&pkt.payload)?;
                    let _ = (self.send_packet(ACK, Vec::new())).ok();
                    return Ok(true);
                }
                Ok(false)
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                Ok(false)
            }
            Err(e) => Err(format!("udp recv: {e}")),
        }
    }

    pub fn poll_drain(&mut self) -> Result<usize, String> {
        let _ = (self.socket.set_nonblocking(true)).ok();
        let mut count = 0usize;
        loop {
            match self.poll_once() {
                Ok(true) => count += 1,
                Ok(false) => break,
                Err(e) => {
                    let _ = (self.socket.set_nonblocking(false)).ok();
                    return Err(e);
                }
            }
        }
        let _ = (self.socket.set_nonblocking(false)).ok();
        Ok(count)
    }

    pub fn pump_ticks(
        &mut self,
        ticks: u32,
        buttons: u16,
        move_x: i8,
        move_y: i8,
        yaw: u16,
        pitch: i16,
    ) -> Result<(), String> {
        let _ = (self.poll_drain()).ok();
        let start_tick = self.telemetry.server_tick;
        let deadline = Instant::now() + Duration::from_millis(u64::from(ticks) * 60 + 2500);
        while self.telemetry.server_tick.saturating_sub(start_tick) < ticks
            && Instant::now() < deadline
        {
            self.send_frame_with_messages(buttons, move_x, move_y, yaw, pitch)?;
            std::thread::sleep(Duration::from_millis(16));
            let _ = (self.poll_drain()).ok();
        }
        let elapsed = self.telemetry.server_tick.saturating_sub(start_tick);
        if elapsed < ticks {
            return Err(format!(
                "pump_ticks timed out: server_tick advanced {elapsed}/{ticks} (start={start_tick}, now={})",
                self.telemetry.server_tick
            ));
        }
        Ok(())
    }

    pub fn wait_until_spawned(&mut self, timeout: Duration) -> Result<u32, String> {
        let _ = (self.send_reliable_only()).ok();
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let _ = (self.send_reliable_only()).ok();
            let _ = (self.poll_drain()).ok();
            if let Some(ctrl) = self.telemetry.local_controller {
                if let Some(body) = self
                    .telemetry
                    .entities
                    .get(&ctrl)
                    .and_then(|e| e.possessed_body)
                {
                    if body != 0 {
                        self.cmd_seq = self.telemetry.server_tick.saturating_add(1);
                        return Ok(body);
                    }
                }
            } else {
                for entity in self.telemetry.entities.values() {
                    if let Some(body) = entity.possessed_body {
                        if body != 0 {
                            self.cmd_seq = self.telemetry.server_tick.saturating_add(1);
                            return Ok(body);
                        }
                    }
                }
                if let Some(body) = self
                    .telemetry
                    .entities
                    .values()
                    .find(|e| {
                        (e.entity & 0xFFFF_FF00) == 0xA000_0100
                            && (e.entity & 0xFF) != 0
                            && e.pos.is_some()
                    })
                    .map(|e| e.entity)
                {
                    self.cmd_seq = self.telemetry.server_tick.saturating_add(1);
                    return Ok(body);
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        Err("timed out waiting for player body spawn".to_owned())
    }

    pub fn disconnect(mut self) {
        let _ = (self.send_packet(FIN | ACK, Vec::new())).ok();
        std::thread::sleep(Duration::from_millis(16));
        let _ = (self.send_packet(FIN | ACK, Vec::new())).ok();
    }

    fn decode_world_frame(&mut self, payload: &[u8]) -> Result<(), String> {
        apply_world_frame_payload(&mut self.telemetry, &self.schemas, payload)
            .map_err(|err| format!("[wire_client] world frame decode error: {err}"))
    }
}

pub fn apply_world_frame_payload(
    telemetry: &mut WireTelemetry,
    schemas: &Schemas,
    payload: &[u8],
) -> Result<(), String> {
    let mut reader = BitReader::new(payload);
    let tick = reader.var_a().map_err(|e| format!("frame tick: {e}"))?;
    telemetry.server_tick = tick;
    telemetry.frames_received += 1;
    if telemetry.record_raw_frames
        && telemetry
            .raw_world_frames
            .last()
            .is_none_or(|&(last_tick, _)| last_tick != tick)
    {
        telemetry.raw_world_frames.push((tick, payload.to_vec()));
    }

    let channel =
        game_messages::read_channel(&mut reader, schemas).map_err(|e| format!("channel: {e}"))?;
    let _ack = reader.var_a().map_err(|e| format!("frame ack: {e}"))?;
    for rel in channel.reliable {
        record_message(telemetry, tick, &rel.message);
    }
    for unrel in channel.unreliable {
        record_message(telemetry, tick, &unrel);
    }

    let flags_prefix = reader.bits(6).map_err(|e| format!("frame flags: {e}"))?;
    if flags_prefix != 0b10_0000 {
        return Err(format!("unexpected frame flags prefix {flags_prefix:#b}"));
    }
    while reader.bit().map_err(|e| format!("fracture bit: {e}"))? {
        reader
            .advance(16)
            .map_err(|e| format!("fracture entry: {e}"))?;
    }
    let count = reader.bits(7).map_err(|e| format!("entity count: {e}"))?;

    for _ in 0..count {
        let Ok(Some(entity)) = reader.entity_id() else {
            break;
        };
        let entry = telemetry
            .entities
            .entry(entity)
            .or_insert_with(|| TrackedEntity {
                entity,
                ..TrackedEntity::default()
            });

        if !reader.bit().unwrap_or(false) {
            break;
        }
        if !reader.bit().unwrap_or(false) {
            continue;
        }
        if reader.bit().unwrap_or(false) {
            if reader.bit().unwrap_or(true) {
                break;
            }
            let Ok(first) = reader.w_u32() else { break };
            let Ok(span) = reader.w_var() else { break };
            if reader.bit().unwrap_or(true) {
                break;
            }
            let Ok(width) = reader.w_var() else {
                break;
            };
            let is_ctrl = telemetry.local_controller == Some(entity)
                || ((entity & 0xFFFF_F0FF) == 0xA000_0000 && entity != 0);
            if width > 0 && width <= 65_536 {
                let mut sub = reader;
                let mut bw = BitWriter::new();
                let mut rem = width as usize;
                while rem >= 32 {
                    if let Ok(v) = sub.bits(32) {
                        let _ = (bw.bits(v, 32)).ok();
                    }
                    rem -= 32;
                }
                if rem > 0 {
                    if let Ok(v) = sub.bits(rem) {
                        let _ = (bw.bits(v, rem)).ok();
                    }
                }
                let raw_chunk = RawScriptChunk {
                    tick,
                    entity,
                    first,
                    span,
                    width: width as usize,
                    data: bw.into_bytes(),
                };
                if is_ctrl {
                    telemetry.controller_scripts.push(raw_chunk);
                } else {
                    telemetry.body_scripts.push(raw_chunk);
                }
            }
            if reader.advance(width as usize).is_err() {
                break;
            }
            entry.anim_chunks += 1;
            telemetry.script_chunk_count += 1;
        }

        if !reader.bit().unwrap_or(false) {
            continue;
        }

        let launches = skip_projectile_launches(&mut reader);
        if launches > 0 {
            entry.projectile_launches += launches;
            telemetry.projectile_launch_count += launches;
        }

        if reader.bit().unwrap_or(false) {
            let Ok(_baseline) = reader.var_b() else {
                break;
            };
            let Ok(explosion_frame) = reader.var_b() else {
                break;
            };
            if reader.bits(2).is_err() {
                break;
            }
            let (Ok(px), Ok(py), Ok(pz)) = (reader.f32(), reader.f32(), reader.f32()) else {
                return Ok(());
            };
            let Ok(has_vel) = reader.bit() else {
                break;
            };
            if has_vel {
                for _ in 0..3 {
                    if reader.f32().is_err() {
                        return Ok(());
                    }
                }
            }
            if reader.bits(4).is_err() {
                break;
            }
            if reader.bit().unwrap_or(false) {
                let w = if reader.bit().unwrap_or(false) {
                    4
                } else if reader.bit().unwrap_or(false) {
                    8
                } else {
                    32
                };
                if reader.bits(w).is_err() {
                    break;
                }
            }
            if reader.bits(6).is_err() {
                break;
            }
            entry.projectile_releases += 1;
            telemetry.projectile_release_count += 1;
            telemetry
                .projectile_releases
                .push(DecodedProjectileRelease {
                    tick,
                    entity,
                    position: [px, py, pz],
                    explosion_frame,
                });
        }

        if !reader.bit().unwrap_or(false) {
            break;
        }
        if reader.bit().unwrap_or(false) {
            let Ok(len) = reader.bits(12) else { break };
            let len = len as usize;
            let mut mv = reader;
            if let Some(decoded) = read_movement_record(&mut mv, tick) {
                entry.pos = Some(decoded.position.map(|v| v as f32));
                entry.quantized_pos = Some(decoded.quantized_position);
                entry.movement_flags = Some(decoded.flags);
                entry.movement = Some(decoded);
                entry.ch3_movement_count = entry.ch3_movement_count.saturating_add(1);
            }
            if reader.advance(len.saturating_sub(12)).is_err() {
                break;
            }
        }
        if reader.bit().unwrap_or(false) {
            let Ok(op) = reader.bits(2) else { break };
            if op == 3 {
                entry.destroyed = true;
                telemetry.destroyed_count += 1;
                telemetry.destroyed_events.push((tick, entity));
            } else {
                let Ok(len) = reader.bits(14) else { break };
                let len = len as usize;
                let start = reader.position();
                if op == 1 {
                    telemetry.created_count += 1;
                    if let Ok(is_placeable) = reader.bit() {
                        if is_placeable {
                            let _ = (reader.bits(32)).ok();
                            if reader.bit().unwrap_or(false) {
                                let _ = (reader.advance(7 * 32)).ok();
                            }
                            let _ = decode_components(&mut reader, entry);
                        } else {
                            if let Ok(def) = reader.guid_index() {
                                entry.definition = Some(def);
                            }
                            if let Ok(flags) = reader.bits(8) {
                                let flags = flags as u8;
                                entry.create_flags = Some(flags);
                                if flags & SKIN_THEME != 0 {
                                    let _ = (reader.bits(32)).ok();
                                    let _ = (reader.bit()).ok();
                                }
                                if flags & WITH_TRANSFORM != 0 {
                                    if let (Ok(x), Ok(y), Ok(z)) =
                                        (reader.f32(), reader.f32(), reader.f32())
                                    {
                                        entry.create_pos = Some([x, y, z]);
                                        entry.pos = Some([x, y, z]);
                                    }
                                    if let (Ok(qx), Ok(qy), Ok(qz), Ok(qw)) =
                                        (reader.f32(), reader.f32(), reader.f32(), reader.f32())
                                    {
                                        entry.create_rot = Some([qx, qy, qz, qw]);
                                    }
                                }
                                if flags & (WITH_TRANSFORM | WITH_SCALE) != 0 {
                                    if let (Ok(sx), Ok(sy), Ok(sz)) =
                                        (reader.f32(), reader.f32(), reader.f32())
                                    {
                                        entry.create_scale = Some([sx, sy, sz]);
                                    }
                                }
                                if flags & WITH_MOVEMENT != 0 {
                                    if let Some(decoded) = read_movement_body(&mut reader, u32::MAX)
                                    {
                                        entry.create_movement = Some(decoded);
                                        entry.pos = Some(decoded.position.map(|v| v as f32));
                                        entry.quantized_pos = Some(decoded.quantized_position);
                                        entry.movement_flags = Some(decoded.flags);
                                        entry.movement = Some(decoded);
                                    }
                                }
                                let _ = decode_components(&mut reader, entry);
                                let _ = WITH_SKIN;
                            }
                        }
                    }
                    telemetry
                        .created_events
                        .push((tick, entity, entry.definition));
                } else if op == 2 {
                    let _ = decode_components(&mut reader, entry);
                }
                let consumed = reader.position().saturating_sub(start);
                if len > consumed {
                    let _ = (reader.advance(len - consumed)).ok();
                }
            }
            let _ = (reader.bit()).ok();
        }
    }
    let _ = GAME_MODE_ENTITY;
    Ok(())
}

fn record_message(telemetry: &mut WireTelemetry, tick: u32, msg: &Message) {
    match msg.id {
        25000 => {
            let source = extract_entity(&msg.fields, 0x7c).unwrap_or(0);
            let victim = extract_entity(&msg.fields, 0x80).unwrap_or(0);
            let normal = extract_vec3(&msg.fields, 0x84);
            let impact_point = extract_vec3(&msg.fields, 0x90);
            let origin = extract_vec3(&msg.fields, 0x9c);
            let flags = match msg.fields.get(&0xa8) {
                Some(Value::Array(items)) => [
                    items.first().and_then(|v| codec_u64(v).ok()).unwrap_or(0) != 0,
                    items.get(1).and_then(|v| codec_u64(v).ok()).unwrap_or(0) != 0,
                    items.get(2).and_then(|v| codec_u64(v).ok()).unwrap_or(0) != 0,
                ],
                _ => [
                    false,
                    matches!(msg.fields.get(&0x108), Some(Value::Bool(true)))
                        || msg
                            .fields
                            .get(&0xc4)
                            .and_then(|v| codec_u64(v).ok())
                            .unwrap_or(0)
                            != 0,
                    matches!(msg.fields.get(&0xd0), Some(Value::Bool(true))),
                ],
            };
            let dealt = msg
                .fields
                .get(&0xc0)
                .and_then(|v| match v {
                    Value::Float32(f) => Some(*f),
                    Value::Float64(f) => Some(*f as f32),
                    _ => None,
                })
                .unwrap_or(0.0);
            let contact_set = msg
                .fields
                .get(&0xca)
                .and_then(|v| codec_u64(v).ok())
                .and_then(|v| u16::try_from(v).ok())
                .unwrap_or(0);
            telemetry.damage_received.push(DecodedDamageReceived {
                tick,
                source,
                victim,
                dealt,
                origin,
                impact_point,
                normal,
                contact_set,
                critical: flags[0],
                armor_or_shield: flags[1],
                special_vfx: flags[2],
            });
        }
        25001 => {
            if let Some(Value::Struct(s)) = msg.fields.get(&0x78) {
                let target = extract_entity(s, 0).unwrap_or(0);
                let dealt = s.get(&4).and_then(|v| codec_u64(v).ok()).unwrap_or(0);
                let flags = s.get(&8).and_then(|v| codec_u64(v).ok()).unwrap_or(0);
                let shot_frame = msg
                    .fields
                    .get(&0x84)
                    .and_then(|v| codec_u64(v).ok())
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(0);
                telemetry.hits.push(DecodedHit {
                    tick,
                    target,
                    dealt,
                    critical: (flags & 1) != 0,
                    killed: (flags & 2) != 0,
                    shot_frame,
                });
            }
        }
        25002 => {
            if let Some(Value::Struct(s)) = msg.fields.get(&0x78) {
                let target = extract_entity(s, 0).unwrap_or(0);
                let amount = s.get(&4).and_then(|v| codec_u64(v).ok()).unwrap_or(0);
                let shot_frame = msg
                    .fields
                    .get(&0x84)
                    .and_then(|v| codec_u64(v).ok())
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(0);
                telemetry.heal_confirms.push(DecodedHealConfirm {
                    tick,
                    target,
                    amount,
                    shot_frame,
                });
            }
        }
        25003 => {
            let healer = extract_entity(&msg.fields, 0x78).unwrap_or(0);
            if let Some(Value::Struct(s)) = msg.fields.get(&0x7c) {
                let target = extract_entity(s, 0).unwrap_or(0);
                let amount = s.get(&4).and_then(|v| codec_u64(v).ok()).unwrap_or(0);
                let full = s.get(&8).and_then(|v| codec_u64(v).ok()).unwrap_or(0) != 0;
                let loadout = msg
                    .fields
                    .get(&0x88)
                    .and_then(|v| codec_u64(v).ok())
                    .unwrap_or(0);
                telemetry.heal_events.push(DecodedHealEvent {
                    tick,
                    healer,
                    target,
                    amount,
                    full,
                    loadout,
                });
            }
        }
        25004 => {
            let killed_by = msg
                .fields
                .get(&0x78)
                .and_then(|v| codec_u64(v).ok())
                .unwrap_or(0)
                != 0;
            let source = extract_entity(&msg.fields, 0x7c).unwrap_or(0);
            telemetry.deaths.push(DecodedDeath {
                tick,
                source,
                killed_by,
            });
        }
        25005 => {
            let loadout = msg
                .fields
                .get(&0x78)
                .and_then(|v| codec_u64(v).ok())
                .unwrap_or(0);
            let killer = extract_entity(&msg.fields, 0x80).unwrap_or(0);
            let victim = extract_entity(&msg.fields, 0x84).unwrap_or(0);
            let fire = msg
                .fields
                .get(&0x88)
                .and_then(|v| codec_u64(v).ok())
                .and_then(|v| u8::try_from(v).ok())
                .unwrap_or(0);
            let assist = matches!(msg.fields.get(&0x89), Some(Value::Bool(true)));
            telemetry.eliminations.push(DecodedElim {
                tick,
                killer,
                victim,
                loadout,
                fire,
                assist,
            });
        }
        25011 => {
            let star_entity = extract_entity(&msg.fields, 0x78).unwrap_or(0);
            let target_entity = extract_entity(&msg.fields, 0x7c).unwrap_or(0);
            let category = msg
                .fields
                .get(&0xa8)
                .and_then(|v| codec_u64(v).ok())
                .unwrap_or(0) as u32;
            let star_hero = msg
                .fields
                .get(&0xb0)
                .and_then(|v| codec_u64(v).ok())
                .unwrap_or(0);
            let start_tick = msg
                .fields
                .get(&0xb8)
                .and_then(|v| codec_u64(v).ok())
                .unwrap_or(0) as u32;
            let end_tick = msg
                .fields
                .get(&0xe0)
                .and_then(|v| codec_u64(v).ok())
                .unwrap_or(0) as u32;
            telemetry.highlight_headers.push(HighlightHeaderEvent {
                tick,
                star_entity,
                target_entity,
                category,
                star_hero,
                start_tick,
                end_tick,
            });
        }
        25012 => {
            let card_index = msg
                .fields
                .get(&0x158)
                .and_then(|v| match v {
                    Value::Signed(n) => Some(*n),
                    Value::Unsigned(n) => Some(*n as i64),
                    _ => None,
                })
                .unwrap_or(0);
            if let Some(Value::Struct(s)) = msg.fields.get(&0x78) {
                let owner = s.get(&0x10).and_then(|v| codec_u64(v).ok()).unwrap_or(0) as u32;
                let hero = s.get(&0x18).and_then(|v| codec_u64(v).ok()).unwrap_or(0);
                let stat_guid = s.get(&0x20).and_then(|v| codec_u64(v).ok()).unwrap_or(0);
                let val_bits = s.get(&0x38).and_then(|v| codec_u64(v).ok()).unwrap_or(0) as u32;
                telemetry.commendation_cards.push(CommendationCardEvent {
                    tick,
                    card_index,
                    owner,
                    hero,
                    stat_guid,
                    value: f32::from_bits(val_bits),
                });
            }
        }
        25013 => {
            if let Some(Value::Struct(s)) = msg.fields.get(&0x78) {
                let card_index = s.get(&0x00).and_then(|v| codec_u64(v).ok()).unwrap_or(0) as u32;
                let votes = s.get(&0x08).and_then(|v| codec_u64(v).ok()).unwrap_or(0) as u32;
                let epic = matches!(msg.fields.get(&0xe0), Some(Value::Bool(true)));
                telemetry.card_vote_updates.push(CardVoteUpdateEvent {
                    tick,
                    card_index,
                    votes,
                    epic,
                });
            }
        }
        27500 => {
            let speaker = extract_entity(&msg.fields, 0x78).unwrap_or(0);
            let listener = extract_entity(&msg.fields, 0x7c).unwrap_or(0);
            let stimulus = msg
                .fields
                .get(&0x88)
                .and_then(|v| codec_u64(v).ok())
                .unwrap_or(0);
            let line = msg
                .fields
                .get(&0x90)
                .and_then(|v| codec_u64(v).ok())
                .unwrap_or(0);
            telemetry.voices.push(DecodedVoice {
                tick,
                speaker,
                listener,
                stimulus,
                line,
            });
        }
        20300 => telemetry.saw_load_20300 = true,
        20302 => {
            telemetry.saw_ownership_20302 = true;
            if let Some(ctrl) = extract_entity(&msg.fields, 0x78) {
                telemetry.local_controller = Some(ctrl);
            }
        }
        other => telemetry.other_messages.push(other),
    }
}

fn extract_vec3(fields: &Fields, key: u32) -> Option<[f32; 3]> {
    let Value::Struct(s) = fields.get(&key)? else {
        return None;
    };
    let read_axis = |offset: u32| -> Option<f32> {
        match s.get(&offset)? {
            Value::Float32(f) => Some(*f),
            Value::Float64(f) => Some(*f as f32),
            _ => None,
        }
    };
    Some([read_axis(0)?, read_axis(4)?, read_axis(8)?])
}

#[derive(Clone, Copy)]
enum CompFieldKind {
    Unsupported,
    Id,
    DbId,
    Entity,
    Text,
    Blob20,
    Leases,
    U32Array,
    U8,
    I8,
    I16,
    U16,
    U32,
    I32,
    U64,
    F32,
}

fn component_layout(index: u8) -> Option<&'static [CompFieldKind]> {
    use CompFieldKind::*;
    const HEALTH: [CompFieldKind; 53] = {
        let mut fields = [Blob20; 53];
        fields[48] = U32;
        fields[49] = U32;
        fields[50] = Entity;
        fields[51] = U8;
        fields[52] = U8;
        fields
    };
    const STATS: [CompFieldKind; 45] = {
        let mut fields = [U8; 45];
        let mut i = 0;
        while i < 35 {
            fields[i] = match i {
                0..=4 => Unsupported,
                5..=18 => Id,
                _ => F32,
            };
            i += 1;
        }
        fields[35] = U16;
        fields
    };
    Some(match index {
        26 | 123 => &[Id],
        29 => &[DbId, Text, U32, I32, I32, I32, I32, I16, I16, I8, U8],
        44 => &[Entity, Entity, Entity],
        51 => &HEALTH,
        64 => &STATS,
        65 => &[Id; 9],
        72 => &[Entity],
        74 => &[Id, I16, I8, U8, U8, I8, U8, U8, U8],
        75 => &[Id; 6],
        90 => &[Leases],
        114 => &[
            U32Array, Id, Id, U64, U64, U64, U64, I32, F32, F32, U32, U8, U8, U8, U8, U8, U8, U8,
            U8, U8,
        ],
        _ => return None,
    })
}

fn decode_components(reader: &mut BitReader<'_>, entry: &mut TrackedEntity) -> Option<()> {
    let count = reader.bits(8).ok()? as usize;
    for _ in 0..count {
        let index = reader.bits(8).ok()? as u8;
        reader.align();
        let mask_len = reader.bits(8).ok()? as usize;
        let mut mask = Vec::with_capacity(mask_len);
        for _ in 0..mask_len {
            mask.push(reader.bits(8).ok()? as u8);
        }
        let layout = component_layout(index)?;
        let mut touched_health = false;
        for (byte_idx, &byte) in mask.iter().enumerate() {
            for bit_idx in 0..8 {
                if (byte & (1 << bit_idx)) == 0 {
                    continue;
                }
                let field_idx = byte_idx * 8 + bit_idx;
                let kind = *layout.get(field_idx)?;
                match kind {
                    CompFieldKind::Unsupported => return None,
                    CompFieldKind::Id => {
                        reader.align();
                        let val = read_byte_mask(reader)?;
                        if index == 26 && field_idx == 0 {
                            entry.team_filter = Some(val);
                            let team_bits = ((val >> 23) & 0x1FF) as u32;
                            if team_bits != 0 {
                                entry.team = Some(team_bits.trailing_zeros() as u8);
                            }
                        }
                    }
                    CompFieldKind::DbId => {
                        let _ = read_byte_mask(reader)?;
                        let _ = read_byte_mask(reader)?;
                    }
                    CompFieldKind::Entity => {
                        let val = reader.bits(32).ok()? as u32;
                        if index == 44 && field_idx == 0 {
                            entry.possessed_body = Some(val);
                        } else if index == 72 && field_idx == 0 {
                            entry.pet_owner = Some(val);
                        }
                    }
                    CompFieldKind::Text => {
                        reader.align();
                        let len = reader.bits(32).ok()? as usize;
                        reader.advance(len.saturating_mul(8)).ok()?;
                    }
                    CompFieldKind::Blob20 => {
                        let mut bytes = [0u8; 20];
                        for slot in &mut bytes {
                            *slot = reader.bits(8).ok()? as u8;
                        }
                        if index == 51 && field_idx < 48 {
                            let id = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
                            let max = f32::from_le_bytes(bytes[4..8].try_into().ok()?);
                            let current = f32::from_le_bytes(bytes[8..12].try_into().ok()?);
                            let pool_kind = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
                            let is_temporary = (pool_kind == ARMOUR_POOL as u32 && bytes[18] == 1)
                                || (pool_kind == SHIELDS_POOL as u32 && bytes[17] == 0);
                            if id == 0 {
                                entry.health_pools.remove(&field_idx);
                            } else {
                                entry.health_pools.insert(
                                    field_idx,
                                    HealthPoolSlot {
                                        id,
                                        kind: pool_kind,
                                        max,
                                        current,
                                        is_temporary,
                                    },
                                );
                            }
                            touched_health = true;
                        }
                    }
                    CompFieldKind::Leases => {
                        reader.align();
                        let len = reader.bits(32).ok()? as usize;
                        reader.advance(len.saturating_mul(168)).ok()?;
                    }
                    CompFieldKind::U32Array => {
                        reader.align();
                        let len = reader.bits(32).ok()? as usize;
                        reader.advance(len.saturating_mul(32)).ok()?;
                    }
                    CompFieldKind::U32 | CompFieldKind::I32 | CompFieldKind::F32 => {
                        reader.advance(32).ok()?;
                    }
                    CompFieldKind::U64 => {
                        reader.advance(64).ok()?;
                    }
                    CompFieldKind::I16 | CompFieldKind::U16 => {
                        reader.advance(16).ok()?;
                    }
                    CompFieldKind::U8 | CompFieldKind::I8 => {
                        reader.advance(8).ok()?;
                    }
                }
            }
        }
        if touched_health {
            let base = entry.health_pools.get(&0).copied();
            entry.base_health = base.map(|s| s.current);
            entry.base_max_health = base.map(|s| s.max);
            let mut total = 0.0f32;
            let mut total_max = 0.0f32;
            let mut armor = 0.0f32;
            let mut shield = 0.0f32;
            let mut temp_armor = 0.0f32;
            let mut temp_shield = 0.0f32;
            for pool in entry.health_pools.values() {
                total += pool.current;
                total_max += pool.max;
                if pool.kind == ARMOUR_POOL as u32 {
                    armor += pool.current;
                    if pool.is_temporary {
                        temp_armor += pool.current;
                    }
                } else if pool.kind == SHIELDS_POOL as u32 {
                    shield += pool.current;
                    if pool.is_temporary {
                        temp_shield += pool.current;
                    }
                }
            }
            entry.total_health = Some(total);
            entry.total_max_health = Some(total_max);
            entry.armor_health = Some(armor);
            entry.shield_health = Some(shield);
            entry.temp_armor_health = Some(temp_armor);
            entry.temp_shield_health = Some(temp_shield);
        }
    }
    Some(())
}

fn extract_entity(fields: &Fields, key: u32) -> Option<u32> {
    match fields.get(&key) {
        Some(Value::Struct(inner)) => inner
            .get(&0)
            .and_then(|v| codec_u64(v).ok())
            .and_then(|id| u32::try_from(id).ok()),
        Some(Value::Unsigned(id)) => u32::try_from(*id).ok(),
        _ => None,
    }
}

fn skip_projectile_launches(reader: &mut BitReader<'_>) -> usize {
    fn escape(r: &mut BitReader<'_>, short: usize, long: usize) -> Option<()> {
        if r.bit().ok()? {
            let _ = r.bits(short).ok()?;
        } else if r.bit().ok()? {
            let _ = r.bits(long).ok()?;
        } else {
            let _ = r.bits(32).ok()?;
        }
        Some(())
    }
    if !reader.bit().unwrap_or(false) {
        return 0;
    }
    let mut launched = 0usize;
    let mut first = true;
    while reader.bit().unwrap_or(false) {
        if first {
            if reader.var_b().is_err() {
                break;
            }
            first = false;
        } else {
            let w = if !reader.bit().unwrap_or(true) {
                4
            } else if !reader.bit().unwrap_or(true) {
                8
            } else {
                32
            };
            if reader.advance(w).is_err() {
                break;
            }
        }
        if escape(reader, 4, 8).is_none() {
            break;
        }
        if reader.bits(2).is_err() {
            break;
        }
        if reader.w_u16().is_err() || reader.w_u16().is_err() || reader.advance(6).is_err() {
            break;
        }
        if !reader.bit().unwrap_or(true) && reader.w_u16().is_err() {
            break;
        }
        if reader.w_u16().is_err() || reader.advance(96 + 32).is_err() {
            break;
        }
        if reader.bit().unwrap_or(false) {
            let Ok(count) = reader.w_u16() else { break };
            if reader.bits(2).is_err() || escape(reader, 8, 16).is_none() {
                break;
            }
            launched += usize::from(count);
            for _ in 1..count {
                if !reader.bit().unwrap_or(false) {
                    let _ = (reader.bit()).ok();
                    if escape(reader, 4, 8).is_none() {
                        return launched;
                    }
                }
            }
        }
    }
    launched
}

fn read_movement_record(mv: &mut BitReader<'_>, tick: u32) -> Option<DecodedMovement> {
    if mv.bit().ok()? {
        return None;
    }
    read_movement_body(mv, tick)
}

fn read_movement_body(mv: &mut BitReader<'_>, tick: u32) -> Option<DecodedMovement> {
    fn signed_axis(r: &mut BitReader<'_>, width: usize) -> Option<i64> {
        if !r.bit().ok()? {
            return Some(0);
        }
        let kind = r.bits(3).ok()?;
        if kind != 4 {
            return None;
        }
        r.signed(width).ok()
    }
    fn delta(r: &mut BitReader<'_>, widths: &[usize]) -> Option<()> {
        if !r.bit().ok()? {
            return Some(());
        }
        let mut chosen = 32;
        for &w in widths {
            if r.bit().ok()? {
                chosen = w;
                break;
            }
        }
        r.advance(chosen).ok()
    }
    fn throttle(r: &mut BitReader<'_>) -> Option<i8> {
        if r.bit().ok()? {
            Some(r.signed(8).ok()? as i8)
        } else {
            Some(0)
        }
    }

    let mut flags = 0u32;
    if mv.bit().ok()? {
        for byte in 0..4 {
            if mv.bit().ok()? {
                flags |= (mv.bits(8).ok()? as u32) << (byte * 8);
            }
        }
    }
    if mv.bit().ok()? {
        return None;
    }
    let frame_back = if mv.bit().ok()? {
        let w = if mv.bit().ok()? {
            4
        } else if mv.bit().ok()? {
            10
        } else {
            32
        };
        mv.bits(w).ok()? as u32
    } else {
        0
    };
    let record_frame = tick.wrapping_sub(frame_back);

    if mv.bit().ok()? {
        return None;
    }
    let pitch = signed_axis(mv, 16)? as i32;
    delta(mv, &[4, 10])?;
    if mv.bit().ok()? {
        return None;
    }
    delta(mv, &[8, 10, 24])?;
    let speed_scale = if mv.bit().ok()? { mv.f32().ok()? } else { 1.0 };
    let historical_input = mv.bit().ok()?;
    let input_frame = if historical_input {
        if mv.bit().ok()? {
            if mv.bit().ok()? {
                return None;
            }
            Some(mv.bits(32).ok()? as u32)
        } else {
            Some(orpheus::world::NO_INPUT)
        }
    } else {
        None
    };
    if mv.bit().ok()? {
        if mv.bit().ok()? {
            return None;
        }
        mv.advance(32).ok()?;
    }
    let throttles = [throttle(mv)?, throttle(mv)?];
    let input_throttles = if historical_input {
        [throttle(mv)?, throttle(mv)?]
    } else {
        throttles
    };
    let yaw = signed_axis(mv, 16)? as i32;
    let body_pitch = signed_axis(mv, 16)? as i32;
    if mv.bit().ok()? {
        return None;
    }
    let quantized_position = [
        signed_axis(mv, MOVEMENT_AXIS_BITS)?,
        signed_axis(mv, MOVEMENT_AXIS_BITS)?,
        signed_axis(mv, MOVEMENT_AXIS_BITS)?,
    ];
    let position = quantized_position.map(|q| q as f64 / POSITION_UNITS);
    let quantized_velocity = if mv.bit().ok()? {
        [
            signed_axis(mv, MOVEMENT_AXIS_BITS)?,
            signed_axis(mv, MOVEMENT_AXIS_BITS)?,
            signed_axis(mv, MOVEMENT_AXIS_BITS)?,
        ]
    } else {
        [0; 3]
    };
    let velocity = quantized_velocity.map(|q| q as f64 / POSITION_UNITS);

    if mv.bits(9).ok()? != 0 {
        return None;
    }
    let parent = if mv.bit().ok()? {
        Some((mv.bits(32).ok()? as u32, mv.bits(32).ok()? as u32))
    } else {
        None
    };
    delta(mv, &[8, 12, 17])?;
    delta(mv, &[8, 10, 24])?;
    delta(mv, &[8, 12, 17])?;
    if mv.bit().ok()? {
        return None;
    }
    if mv.bit().ok()? {
        let _ = mv.bit().ok()?;
        let _ = mv.bit().ok()?;
        mv.advance(32).ok()?;
        let _ = mv.bit().ok()?;
    }

    Some(DecodedMovement {
        record_frame,
        flags,
        yaw,
        pitch,
        body_pitch,
        quantized_position,
        position,
        quantized_velocity,
        velocity,
        throttles,
        input_frame,
        input_throttles,
        speed_scale,
        parent,
    })
}

fn read_byte_mask(r: &mut BitReader<'_>) -> Option<u64> {
    let mask = r.bits(8).ok()? as u8;
    let mut bytes = [0u8; 8];
    for (i, slot) in bytes.iter_mut().enumerate() {
        if (mask & (1 << i)) != 0 {
            *slot = r.bits(8).ok()? as u8;
        }
    }
    Some(u64::from_le_bytes(bytes))
}

/// Compute `(yaw, pitch)` aiming from `from` (authoritative **feet** position; adds `+1.5m`
/// standing eye height internally) toward `to` (target world position).
pub fn aim_angles(from: [f32; 3], to: [f32; 3]) -> (u16, i16) {
    let dx = f64::from(to[0] - from[0]);
    let dy = f64::from(to[1] - (from[1] + 1.5));
    let dz = f64::from(to[2] - from[2]);
    let horiz = dx.hypot(dz).max(1e-6);
    let yaw_rad = dx.atan2(dz);
    let pitch_rad = (-dy).atan2(horiz);
    let yaw = ((yaw_rad * 65536.0 / std::f64::consts::TAU).round() as i64).rem_euclid(65536) as u16;
    let pitch = (pitch_rad * 65536.0 / std::f64::consts::TAU)
        .round()
        .clamp(-16384.0, 16384.0) as i16;
    (yaw, pitch)
}

/// Advance two `GameClient` instances concurrently in 16ms ticks so 2P PvP abilities
/// (Deflect, Sleep Dart, Flashbang, Zarya Cleanse, Crouch) overlap in real time.
pub fn pump_ticks_pair(
    a: &mut GameClient,
    b: &mut GameClient,
    ticks: u32,
    a_in: (u16, i8, i8, u16, i16),
    b_in: (u16, i8, i8, u16, i16),
) -> Result<(), String> {
    let _ = (a.poll_drain()).ok();
    let _ = (b.poll_drain()).ok();
    let a_start = a.telemetry.server_tick;
    let b_start = b.telemetry.server_tick;
    let deadline = Instant::now() + Duration::from_millis(u64::from(ticks) * 60 + 3000);
    while (a.telemetry.server_tick.saturating_sub(a_start) < ticks
        || b.telemetry.server_tick.saturating_sub(b_start) < ticks)
        && Instant::now() < deadline
    {
        a.send_frame_with_messages(a_in.0, a_in.1, a_in.2, a_in.3, a_in.4)?;
        b.send_frame_with_messages(b_in.0, b_in.1, b_in.2, b_in.3, b_in.4)?;
        std::thread::sleep(Duration::from_millis(16));
        let _ = (a.poll_drain()).ok();
        let _ = (b.poll_drain()).ok();
    }
    let a_elapsed = a.telemetry.server_tick.saturating_sub(a_start);
    let b_elapsed = b.telemetry.server_tick.saturating_sub(b_start);
    if a_elapsed < ticks || b_elapsed < ticks {
        return Err(format!(
            "pump_ticks_pair timed out: a={a_elapsed}/{ticks}, b={b_elapsed}/{ticks}"
        ));
    }
    Ok(())
}

pub fn classify_controller_select_open(
    controller: &orpheus::game_controller::Controller,
    chunk: &RawScriptChunk,
    hero_guid: Option<u64>,
) -> Option<bool> {
    let mut r = BitReader::new(&chunk.data);
    let kind = r.bits(3).ok()?;
    if kind != 2 && kind != 6 {
        return None;
    }
    let cmfd = r.w_var().ok()?;
    for open in [true, false] {
        for skins in [open, !open] {
            for hide_assemble in [true, false] {
                for send_selection in [true, false] {
                    for select_locked in [false, true] {
                        for disallow_select in [false, true] {
                            for update_assembling in [true, false] {
                                let frame = orpheus::game_controller::ControllerFrame {
                                    select_open: open,
                                    skins,
                                    hide_assemble,
                                    disallow_select,
                                    select_locked,
                                    hero: hero_guid,
                                    send_selection,
                                    ..orpheus::game_controller::ControllerFrame::default()
                                };
                                if let Ok(expected) =
                                    controller.selection_delta(cmfd, frame, update_assembling)
                                {
                                    if chunk.width == expected.bit_len()
                                        && chunk.data == expected.as_bytes()
                                    {
                                        return Some(open);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}
