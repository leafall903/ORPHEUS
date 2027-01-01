#![cfg(test)]

use std::{
    net::{SocketAddr, SocketAddrV4},
    time::Instant,
};

use serde::Deserialize;

use super::*;
use crate::{
    bits::BitWriter,
    bnet_session_key::session_key,
    game_link::ACK,
    game_messages::{encode, write_channel},
    game_service::{
        player_entity,
        tests::harness::{Client, messages, world_records},
    },
    lobby_custom_room::{
        CREATE_GAME, CUSTOM_GAMES, CUSTOM_LOBBY, JOIN_MATCH_LOBBY, LEAVE_MATCH_LOBBY,
        MATCH_LOBBY_OUT, MOVE_PLAYER, ROOM_ACTION, SAVE_SETTINGS,
    },
    match_handoff::{HANDOFF, HANDOFF_MESSAGE, Handoff, MATCH_LOBBY},
    room_primitives::SPECTATOR_TEAM,
    script_wire::Value as ScriptValue,
    server::{Server, ServerConfig},
    world::GAME_MODE_ENTITY,
};
use Value::{Array, String as Text, Struct, Unsigned as U};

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

#[derive(Deserialize)]
struct Contract {
    schema_version: u32,
    target_build: u32,
    team_sizes: [u64; 2],
    spectator_capacity: u64,
    controls: Controls,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Controls {
    load_room: u64,
    start_mode: u64,
    start_rule: u64,
    identifier_type: u64,
    waiting_graph: u64,
    assembly_flag: u32,
    waiting_flag: u32,
    countdown: u32,
    assembly_seconds: f64,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    map: String,
    mode: String,
    preset: String,
    mode_start: u64,
    map_start: Option<u64>,
    transition: Transition,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Transition {
    Immediate,
    Full,
    Manual,
}

struct LobbyPeer<'a> {
    stream: TcpStream,
    tx: Jam,
    reader: FrameReader,
    frames: Vec<Vec<u8>>,
    schemas: &'a Schemas,
    name: String,
}

impl<'a> LobbyPeer<'a> {
    fn login(address: SocketAddrV4, schemas: &'a Schemas, name: String) -> Self {
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let (mut tx, rx) = handshake(&mut stream);
        let mut announcement = vec![0, 0];
        announcement.extend_from_slice(&(GROUPS.len() as u32).to_le_bytes());
        for group in GROUPS {
            announcement.extend_from_slice(&group.to_le_bytes());
        }
        jam_framing::send_frame(&mut stream, &mut tx, &announcement).unwrap();
        let key = session_key(&name).unwrap();
        let mut peer = Self {
            stream,
            tx,
            reader: FrameReader::new(rx),
            frames: Vec::new(),
            schemas,
            name,
        };
        peer.send(
            OUT_CONNECT,
            LOGIN_MESSAGE,
            Fields::from([(
                0xb8,
                Struct(Fields::from([(
                    0x20,
                    Array(key.into_iter().map(|byte| U(u64::from(byte))).collect()),
                )])),
            )]),
        );
        peer
    }

    fn header(&self, group: u32, id: u32) -> Vec<u8> {
        let wire = GROUPS.iter().position(|&entry| entry == group).unwrap() as u8 + 1;
        self.schemas.header(group, wire, id).unwrap()
    }

    fn send(&mut self, group: u32, id: u32, fields: Fields) {
        let mut frame = self.header(group, id);
        frame.extend(self.schemas.encode(group, id, &fields).unwrap());
        jam_framing::send_frame(&mut self.stream, &mut self.tx, &frame).unwrap();
    }

    fn read_matching(&mut self, prefix: &[u8]) -> Vec<u8> {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut buffer = [0; 8192];
        loop {
            if let Some(position) = self
                .frames
                .iter()
                .position(|frame| frame.starts_with(prefix))
            {
                return self.frames.remove(position);
            }
            assert!(
                Instant::now() < deadline,
                "{} missing {prefix:?}",
                self.name
            );
            let count = self
                .stream
                .read(&mut buffer)
                .unwrap_or_else(|error| panic!("{} reading {prefix:?}: {error}", self.name));
            assert!(count > 0, "{} closed before {prefix:?}", self.name);
            self.frames.extend(self.reader.feed(&buffer[..count]));
        }
    }

    fn read(&mut self, group: u32, id: u32) -> Fields {
        let header = self.header(group, id);
        let frame = self.read_matching(&header);
        self.schemas
            .decode(group, id, &frame[header.len()..], true)
            .unwrap()
    }

    fn room_key(&mut self) -> Value {
        structure(&self.read(MATCH_LOBBY, ROOM_JOINED)[&0x78])[&0x30].clone()
    }

    fn roster(&mut self) -> Vec<Fields> {
        array(&self.read(MATCH_LOBBY, ROOM_ROSTER)[&0x78])
            .iter()
            .map(|row| structure(row).clone())
            .collect()
    }

    fn join(&mut self, room: &Value, size: usize) {
        self.send(
            MATCH_LOBBY_OUT,
            JOIN_MATCH_LOBBY,
            Fields::from([
                (0x78, room.clone()),
                (0x98, Value::Signed(CUSTOM_LOBBY as i64)),
            ]),
        );
        assert_eq!(&self.room_key(), room, "{}", self.name);
        assert_eq!(self.roster().len(), size, "{}", self.name);
    }

    fn action(&mut self, action: u64) {
        self.send(GAME_REQUEST, ROOM_ACTION, Fields::from([(0x78, U(action))]));
    }

    fn move_player(&mut self, account: Value, team: u8, slot: u8) -> Vec<Fields> {
        self.send(
            GAME_REQUEST,
            MOVE_PLAYER,
            Fields::from([
                (0x78, account),
                (0x89, U(u64::from(team))),
                (0x8a, U(u64::from(slot))),
            ]),
        );
        self.roster()
    }

    fn acknowledge_requests(&mut self) {
        jam_framing::send_frame(&mut self.stream, &mut self.tx, &jam_framing::PONG).unwrap();
        assert_eq!(self.read_matching(&jam_framing::PONG), jam_framing::PONG);
    }

    fn handoff(&mut self, address: SocketAddr) -> Handoff {
        let referral = self.read(HANDOFF, HANDOFF_MESSAGE);
        let ticket = structure(&referral[&0x80]);
        let key = |offset| {
            let bytes = array(&ticket[&offset]);
            assert_eq!(bytes.len(), 32);
            std::array::from_fn(|index| u8::try_from(number(&bytes[index])).unwrap())
        };
        let id = structure(&ticket[&0]);
        assert_eq!(ticket[&0x2c], U(u64::from(address.port())), "{}", self.name);
        Handoff {
            conn: number(&ticket[&0x28]).try_into().unwrap(),
            key_in: key(0xae),
            key_out: key(0xce),
            match_id: [number(&id[&0]), number(&id[&8])],
        }
    }
}

fn structure(value: &Value) -> &Fields {
    let Struct(fields) = value else {
        panic!("expected structured protocol fields")
    };
    fields
}

fn array(value: &Value) -> &[Value] {
    let Array(values) = value else {
        panic!("expected an array")
    };
    values
}

fn number(value: &Value) -> u64 {
    match value {
        U(value) => *value,
        Value::Signed(value) => (*value).try_into().unwrap(),
        other => panic!("expected unsigned number, got {other:?}"),
    }
}

fn guid(value: &str) -> Value {
    U(u64::from_str_radix(value, 16).unwrap())
}

fn lobby_options(contract: &Contract, case: &Case) -> Fields {
    let rules = |start: Option<u64>| {
        let mut rules = Fields::from([
            (0xa8, guid(&case.preset)),
            (0xb0, guid(&case.mode)),
            (
                0xc0,
                Array(
                    contract
                        .team_sizes
                        .iter()
                        .enumerate()
                        .map(|(team, size)| {
                            Struct(Fields::from([(0x60, U(team as u64)), (0x61, U(*size))]))
                        })
                        .collect(),
                ),
            ),
            (0x108, U(1)),
        ]);
        if let Some(start) = start {
            rules.insert(
                0xd8,
                Array(vec![Struct(Fields::from([
                    (0, U(start)),
                    (4, U(contract.controls.start_rule)),
                    (6, U(contract.controls.identifier_type)),
                ]))]),
            );
        }
        Struct(rules)
    };
    let map = Struct(Fields::from([
        (0, rules(case.map_start)),
        (0x138, guid(&case.map)),
    ]));
    let access = Struct(Fields::from([
        (0, U(3)),
        (4, U(1)),
        (8, U(contract.spectator_capacity)),
    ]));
    let options = Struct(Fields::from([
        (0, Array(vec![map])),
        (0x18, Array(vec![rules(Some(case.mode_start))])),
        (0x1d0, access),
    ]));
    Fields::from([(0x78, options)])
}

#[derive(Debug, Default)]
struct PhaseView {
    waiting_graph: Option<bool>,
    awaiting_baseline: bool,
    waiting: Option<bool>,
    assembly: Option<bool>,
    seconds: Option<f64>,
}

struct MatchPeer<'a> {
    udp: Client,
    schemas: &'a Schemas,
    context: String,
    controller: u64,
    ownership_received: bool,
    phase: PhaseView,
    highest_mode_frame: u32,
}

impl<'a> MatchPeer<'a> {
    fn connect(
        address: SocketAddr,
        ticket: &Handoff,
        schemas: &'a Schemas,
        contract: &Contract,
        case: &Case,
        names: [&str; 3],
        role: usize,
    ) -> Self {
        let mut udp = Client::new(address, ticket);
        udp.handshake();
        let packet = udp.receive();
        assert!(udp.window.accept(packet.seq));
        let load = &messages(schemas, &packet)[0].message;
        assert_eq!(load.id, 20300, "{} {}", case.name, names[role]);
        let fields = &load.fields;
        let roster = structure(&structure(&structure(&fields[&0x80])[&0])[&0]);
        assert_eq!(fields[&0x4a8], guid(&case.map), "{}", case.name);
        assert_eq!(roster[&0xb0], guid(&case.mode), "{}", case.name);
        assert_eq!(roster[&0xa8], guid(&case.preset), "{}", case.name);
        let members = array(&structure(&roster[&0])[&0]);
        assert_eq!(members.len(), names.len(), "{}", case.name);
        // The match assigns controller IDs by server roster order. The lobby's
        // session IDs need not sort in the order the accounts logged in.
        let entities =
            names.map(|name| {
                let slot = members.iter().position(|member| {
                matches!(&structure(member)[&0x50], Text(actual) if actual == name)
            }).unwrap_or_else(|| panic!("{} missing match member {name}", case.name));
                U(u64::from(player_entity(slot)))
            });
        let viewers = array(&roster[&0xd8]);
        assert_eq!(viewers.len(), 1);
        assert_eq!(
            structure(&viewers[0])[&0],
            entities[role],
            "{} incorrect controller for {}",
            case.name,
            names[role]
        );
        let teams = array(&roster[&0xc0]);
        assert_eq!(teams.len(), 2);
        for (index, (team, size)) in teams.iter().zip(contract.team_sizes).enumerate() {
            let team = structure(team);
            assert_eq!(team[&0x60], U(index as u64));
            assert_eq!(team[&0x61], U(size));
            let players = array(&team[&0x18]);
            assert_eq!(players.len(), 1);
            assert_eq!(
                structure(&players[0])[&0],
                entities[index],
                "{} team {index}",
                case.name
            );
        }
        udp.send(ACK, Vec::new());
        Self {
            udp,
            schemas,
            context: format!("{} {}", case.name, names[role]),
            controller: number(&entities[role]),
            ownership_received: false,
            phase: PhaseView {
                awaiting_baseline: true,
                ..PhaseView::default()
            },
            highest_mode_frame: 0,
        }
    }

    fn finish_loading(&mut self) {
        let loaded = encode(self.schemas, 21602, &Fields::new()).unwrap();
        let mut payload = BitWriter::new();
        write_channel(&mut payload, &[(0, loaded)], &[]).unwrap();
        self.udp.send(ACK, payload.into_bytes());
    }

    fn receive(&mut self, controls: &Controls) -> Option<u64> {
        let packet = self.udp.receive();
        let accepted = self.udp.window.accept(packet.seq);
        self.udp.send(ACK, Vec::new());
        if !accepted {
            return None;
        }
        let mut ping = None;
        for reply in messages(self.schemas, &packet) {
            match reply.message.id {
                20302 => {
                    let controller = number(&structure(&reply.message.fields[&0x78])[&0]);
                    assert_eq!(controller, self.controller, "{} ownership", self.context);
                    self.ownership_received = true;
                }
                20306 => ping = Some(number(&reply.message.fields[&0x78])),
                _ => {}
            }
        }
        for record in world_records(self.schemas, &packet) {
            let Some(script) = record.script.filter(|_| record.entity == GAME_MODE_ENTITY) else {
                continue;
            };
            let frame = script.first + script.span;
            if frame <= self.highest_mode_frame {
                continue;
            }
            self.highest_mode_frame = frame;
            if script.first == 0 {
                self.phase = PhaseView {
                    waiting_graph: Some(super::has_mode_graph(&script, controls.waiting_graph)),
                    ..PhaseView::default()
                };
            }
            let vars = super::mode_entity_variables(&script);
            if let Some(ScriptValue::Bool(waiting)) = vars.get(&controls.waiting_flag) {
                self.phase.waiting = Some(*waiting);
            }
            if let Some(ScriptValue::Bool(assembly)) = vars.get(&controls.assembly_flag) {
                self.phase.assembly = Some(*assembly);
            }
            if let Some(seconds) = vars.get(&controls.countdown) {
                self.phase.seconds = Some(match seconds {
                    ScriptValue::Float(value) => *value,
                    ScriptValue::Integer(value) => *value as f64,
                    other => panic!("{} invalid countdown {other:?}", self.context),
                });
            }
        }
        ping
    }

    fn await_baseline(&mut self, controls: &Controls) {
        let deadline = Instant::now() + Duration::from_secs(8);
        while !self.ownership_received || self.phase.awaiting_baseline {
            assert!(
                Instant::now() < deadline,
                "{} missing ownership or mode baseline, ownership received {}, last mode frame {}, phase {:?}",
                self.context,
                self.ownership_received,
                self.highest_mode_frame,
                self.phase
            );
            self.receive(controls);
        }
    }

    fn baseline(&mut self, controls: &Controls, waiting: bool) {
        self.await_baseline(controls);
        assert_eq!(self.phase.waiting_graph, Some(waiting), "{}", self.context);
    }

    fn ping(&mut self, controls: &Controls, stamp: u64, mut observe: impl FnMut(&Self)) {
        let ping = encode(
            self.schemas,
            21610,
            &Fields::from([(0x78, U(stamp)), (0x80, Array(vec![U(stamp)]))]),
        )
        .unwrap();
        let mut payload = BitWriter::new();
        write_channel(&mut payload, &[], &[ping]).unwrap();
        self.udp.send(ACK, payload.into_bytes());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            assert!(
                Instant::now() < deadline,
                "{} missing ping {stamp}, last mode frame {}, phase {:?}",
                self.context,
                self.highest_mode_frame,
                self.phase
            );
            let response = self.receive(controls);
            observe(self);
            if response == Some(stamp) {
                return;
            }
        }
    }

    fn stays_waiting(&mut self, controls: &Controls) {
        for stamp in 11..15 {
            self.ping(controls, stamp, |peer| {
                assert_eq!(peer.phase.waiting, Some(true), "{}", peer.context);
                assert_ne!(peer.phase.assembly, Some(true), "{}", peer.context);
                assert!(
                    peer.phase.seconds.unwrap_or_default() <= 0.0,
                    "{}",
                    peer.context
                );
            });
        }
    }

    fn assembly_clock_below(&mut self, controls: &Controls, limit: f64) -> f64 {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if self.phase.assembly == Some(true) && self.phase.waiting == Some(false) {
                if let Some(seconds) = self.phase.seconds {
                    assert!(
                        seconds > 0.0 && seconds <= controls.assembly_seconds,
                        "{} invalid assembly clock {seconds}",
                        self.context
                    );
                    if seconds < limit {
                        return seconds;
                    }
                }
            }
            assert!(
                Instant::now() < deadline,
                "{} missing assembly clock below {limit}, ownership received {}, last mode frame {}, phase {:?}",
                self.context,
                self.ownership_received,
                self.highest_mode_frame,
                self.phase
            );
            self.receive(controls);
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime in ORPHEUS_RUNTIME_DIR"]
fn prepared_custom_mode_referral_preserves_start_policy() {
    let contract: Contract = serde_json::from_str(include_str!(
        "../../../fixtures/behavior/custom-mode-referral-v1.json"
    ))
    .unwrap();
    assert_eq!(
        (contract.schema_version, contract.target_build),
        (1, 104319)
    );
    assert_eq!(contract.cases.len(), 4);
    let runtime =
        PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").expect("set ORPHEUS_RUNTIME_DIR"));
    let schemas = Schemas::load(runtime.join("data/schemas_174.json")).unwrap();
    let game_schemas = Schemas::load(runtime.join("data/game_schemas_174.json")).unwrap();
    let state = tempfile::tempdir().unwrap();
    let mut config = ServerConfig::new(runtime, state.path().into());
    config.lobby_port = 0;
    config.game_port = 0;
    config.stall_port = 0;
    config.rpc_port = 0;
    let mut server = Server::start(config).unwrap();
    for (index, case) in contract.cases.iter().enumerate() {
        verify_referral(&server, &schemas, &game_schemas, &contract, case, index);
    }
    server.stop().unwrap();
}

fn verify_referral(
    server: &Server,
    schemas: &Schemas,
    game_schemas: &Schemas,
    contract: &Contract,
    case: &Case,
    index: usize,
) {
    let controls = &contract.controls;
    let [mut host, mut guest, mut spectator] = ["Host", "Guest", "View"].map(|role| {
        LobbyPeer::login(
            server.lobby_addr(),
            schemas,
            format!("Fixture{role}{index}"),
        )
    });
    let accounts = [&mut host, &mut guest, &mut spectator].map(|peer| {
        peer.read(IN_CONNECT, 20500)
            .remove(&0x78)
            .expect("login account ID")
    });
    host.send(
        GAME_REQUEST,
        CREATE_GAME,
        Fields::from([(0x78, U(1)), (0x80, Text(case.name.clone())), (0xa8, U(4))]),
    );
    let room = host.room_key();
    assert_eq!(host.roster().len(), 1);
    guest.join(&room, 2);
    assert_eq!(host.roster().len(), 2);
    spectator.join(&room, 3);
    assert_eq!(host.roster().len(), accounts.len());
    let positions = |roster: Vec<Fields>| -> [[u64; 2]; 3] {
        assert_eq!(roster.len(), accounts.len(), "{}", case.name);
        std::array::from_fn(|index| {
            let row = roster
                .iter()
                .find(|row| structure(&row[&0])[&0] == accounts[index])
                .expect("authenticated account must be in the room roster");
            [number(&row[&0xa8]), number(&row[&0xaf])]
        })
    };
    let expected = [[0, 0], [1, 0], [u64::from(SPECTATOR_TEAM), 0]];
    let seated = host.move_player(accounts[2].clone(), SPECTATOR_TEAM, 0);
    assert_eq!(positions(seated)[2], expected[2], "{}", case.name);
    let seated = host.move_player(accounts[1].clone(), 1, 0);
    assert_eq!(positions(seated), expected, "{}", case.name);
    host.send(GAME_REQUEST, SAVE_SETTINGS, lobby_options(contract, case));
    assert_eq!(positions(host.roster()), expected, "{}", case.name);
    host.action(controls.load_room);

    let address = server.game_addr();
    let tickets = [
        host.handoff(address),
        guest.handoff(address),
        spectator.handoff(address),
    ];
    assert!(
        tickets
            .iter()
            .all(|ticket| ticket.match_id == tickets[0].match_id)
    );
    assert_ne!(tickets[0].conn, tickets[1].conn);
    assert_ne!(tickets[0].conn, tickets[2].conn);
    assert_ne!(tickets[1].conn, tickets[2].conn);
    let names = [&host.name, &guest.name, &spectator.name].map(String::as_str);
    let [mut first, mut second, mut observer] = std::array::from_fn(|role| {
        MatchPeer::connect(
            address,
            &tickets[role],
            game_schemas,
            contract,
            case,
            names,
            role,
        )
    });

    first.finish_loading();
    first.baseline(controls, case.transition != Transition::Immediate);
    match case.transition {
        Transition::Immediate => {
            first.assembly_clock_below(controls, controls.assembly_seconds);
            second.finish_loading();
            observer.finish_loading();
        }
        Transition::Full => {
            observer.finish_loading();
            observer.baseline(controls, true);
            first.stays_waiting(controls);
            second.finish_loading();
            // The room counts the guest only after the reliable ownership
            // reply is acknowledged and that connection enters the world.
            second.await_baseline(controls);
        }
        Transition::Manual => {
            second.finish_loading();
            observer.finish_loading();
            second.baseline(controls, true);
            observer.baseline(controls, true);
            first.stays_waiting(controls);
            guest.action(controls.start_mode);
            guest.acknowledge_requests();
            first.stays_waiting(controls);
            host.action(controls.start_mode);
        }
    }
    let first_seconds = first.assembly_clock_below(controls, controls.assembly_seconds);
    if case.transition == Transition::Manual {
        host.action(controls.start_mode);
        host.acknowledge_requests();
        first.ping(controls, 29, |peer| {
            assert_eq!(peer.phase.assembly, Some(true), "{}", peer.context);
            assert_eq!(peer.phase.waiting, Some(false), "{}", peer.context);
            assert!(
                peer.phase.seconds.unwrap() <= first_seconds,
                "{} clock restarted",
                peer.context
            );
        });
        first.assembly_clock_below(controls, first_seconds);
    }
    second.assembly_clock_below(controls, controls.assembly_seconds);
    observer.assembly_clock_below(controls, controls.assembly_seconds);
    host.send(
        MATCH_LOBBY_OUT,
        LEAVE_MATCH_LOBBY,
        Fields::from([(0x78, room)]),
    );
    host.read(MATCH_LOBBY, 53003);
}
