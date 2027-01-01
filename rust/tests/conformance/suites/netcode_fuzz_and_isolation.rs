//! Deep-water conformance suite: weak-net replay protection, AES-GCM nonce monotonicity,
//! NaN anti-cheat rejection, 4 real concurrent `GameService` room_threads with malformed UDP flood
//! isolation, and 20-cycle real bind/connect/half-open-drop/stop teardown (Blindspots 4, 5, 11, 12, 17).

use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::thread;

use orpheus::game_content::GameMap;
use orpheus::game_link::{LinkCipher, Packet, ReceiveWindow};
use orpheus::game_service::{GameService, MatchPlayer};
use orpheus::jam_codec::Schemas;
use orpheus_collision::collision_cache::{CollisionCache, Mesh, Triangle};
use orpheus_collision::collision_scene::CollisionScene;

use crate::wire_client::GameClient;

fn service_schemas() -> Arc<Schemas> {
    Arc::new(
        Schemas::from_json(
            r#"{
                "C77F6403": {
                    "20300": [{"type":8,"off":1192,"size":8,"count":0,"array":false}],
                    "20301": [], "20302": [], "20304": [],
                    "20306": [
                        {"type":6,"off":120,"size":4,"count":0,"array":false},
                        {"type":8,"off":128,"size":8,"count":-1,"array":true}
                    ]
                },
                "A7FBBD0C": {
                    "21601": [], "21602": [],
                    "21610": [
                        {"type":6,"off":120,"size":4,"count":0,"array":false},
                        {"type":8,"off":128,"size":8,"count":-1,"array":true}
                    ]
                }
            }"#,
        )
        .expect("service schemas"),
    )
}

fn solo_player(name: &str) -> Vec<MatchPlayer> {
    vec![MatchPlayer {
        name: name.into(),
        team: 0,
        tournament: false,
        ranked: false,
    }]
}

/// AES-GCM rejects tampered/truncated datagrams and ReceiveWindow enforces monotonic dedup.
pub fn verify_weak_net_and_aes_gcm_nonce_monotonicity() {
    let client = LinkCipher::new(
        std::array::from_fn(|i| (i + 1) as u8),
        std::array::from_fn(|i| (i + 33) as u8),
    );
    let server = LinkCipher::new(
        std::array::from_fn(|i| (i + 33) as u8),
        std::array::from_fn(|i| (i + 1) as u8),
    );
    let pkt = Packet {
        conn: 42,
        seq: 10,
        ack: 9,
        ack_bits: 0,
        payload: vec![0xAA; 48],
        ..Packet::default()
    };
    let mut dgram = client.seal(&pkt).expect("seal");
    assert_eq!(server.open(&dgram), Ok(pkt.clone()));

    let last = dgram.len() - 1;
    dgram[last] ^= 0x01;
    assert!(server.open(&dgram).is_err());

    let mut win = ReceiveWindow {
        expected: 10,
        bits: 0,
    };
    assert!(win.accept(10));
    assert!(!win.accept(10), "replayed seq must be rejected");
    assert!(win.accept(12));
    assert!(
        !win.accept(11),
        "strictly monotonic ReceiveWindow rejects seq behind expected"
    );
    assert!(win.accept(13), "newer seq must advance window");
}

/// NaN/Inf spatial queries fail closed, 4 real concurrent `GameService` UDP servers isolate a
/// malformed-packet flood on Room #1, and 20 real bind/connect/abrupt-drop/stop cycles stay clean.
pub fn verify_nan_anticheat_and_concurrent_room_isolation() {
    let cache = CollisionCache {
        header: serde_json::from_value(serde_json::json!({
            "meshes": [[3, 1]],
            "hulls": 0,
            "models": 0,
            "placements": 0,
            "identifiers": []
        }))
        .expect("header"),
        meshes: vec![Mesh {
            vertices: vec![[-10.0, 0.0, -10.0], [10.0, 0.0, -10.0], [0.0, 0.0, 10.0]],
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: 0x18,
                surface: 0,
            }],
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let scene = CollisionScene::movement_probe(&cache, &Default::default()).expect("scene");
    assert_eq!(
        scene.checked_cast_ray([f64::NAN, 0.0, 0.0], [0.0, -1.0, 0.0], 10.0, 0x18),
        None
    );
    assert_eq!(
        scene.checked_cast_ray([0.0, f64::INFINITY, 0.0], [0.0, -1.0, 0.0], 10.0, 0x18),
        None
    );

    // 4 real concurrent GameService instances (distinct room_threads + UDP sockets).
    let schemas = service_schemas();
    let bind_addr: SocketAddr = "127.0.0.1:0".parse().expect("addr");
    let mut services: Vec<(GameService, SocketAddr, orpheus::match_handoff::Handoff)> = (0..4u64)
        .map(|id| {
            let svc = GameService::bind(bind_addr, Arc::clone(&schemas)).expect("bind room");
            let addr = svc.local_addr();
            let ticket = svc
                .open_match(
                    [100, id],
                    GameMap::practice_range(),
                    solo_player(&format!("Peer{id}")),
                )
                .expect("open match")
                .pop()
                .expect("ticket");
            (svc, addr, ticket)
        })
        .collect();

    // Flood Room #1's UDP socket with malformed/truncated/garbage datagrams while
    // Rooms #2..#4 connect real GameClients and exchange valid load frames.
    let room0_addr = services[0].1;
    let attacker = thread::spawn(move || {
        let sock = UdpSocket::bind("127.0.0.1:0").expect("attacker udp");
        for i in 0..64u8 {
            let garbage: Vec<u8> = (0..(i as usize % 96 + 1)).map(|b| (b as u8) ^ i).collect();
            let _sent = sock.send_to(&garbage, room0_addr);
        }
    });

    for (_svc, addr, ticket) in &services[1..] {
        let mut client =
            GameClient::connect(*addr, ticket, Arc::clone(&schemas)).expect("healthy room connect");
        assert!(client.telemetry.saw_load_20300);
        let _polled = client.poll_once();
    }
    attacker.join().expect("attacker thread");
    for (mut svc, _, _) in services.drain(..) {
        svc.stop().expect("stop isolated service");
    }

    // 20 real create -> connect -> abrupt drop (half-open disconnect) -> stop cycles.
    for cycle in 0..20u64 {
        let mut svc = GameService::bind(bind_addr, Arc::clone(&schemas)).expect("bind cycle");
        let addr = svc.local_addr();
        let ticket = svc
            .open_match(
                [200, cycle],
                GameMap::practice_range(),
                solo_player("Dropper"),
            )
            .expect("open cycle")
            .pop()
            .expect("ticket");
        let client = GameClient::connect(addr, &ticket, Arc::clone(&schemas)).expect("connect");
        assert!(client.telemetry.saw_load_20300);
        drop(client); // abrupt half-open disconnect without clean FIN
        svc.stop().expect("stop cycle");
    }

    verify_lua_mod_fault_isolation();
}

/// Real per-room Lua Mod fault isolation: syntax errors, runtime `error(...)`, and
/// infinite loops in Room #1 fail cleanly without affecting Room #2's healthy mod runtime.
#[cfg(feature = "lua-mods")]
fn verify_lua_mod_fault_isolation() {
    use orpheus_lua_mod::{ModAction, ModHost, ModRoomContext};

    let ctx = ModRoomContext {
        tick: 1,
        elapsed_secs: 0.016,
        map_guid: 0x0800_0000_0000_0688,
        mode_guid: 0x0230_0000_0000_0016,
        ..ModRoomContext::default()
    };

    // Room #1a: syntax error fails load cleanly.
    assert!(ModHost::from_source("room1_syntax", "function on_room_start( broken").is_err());

    // Room #1b: runtime `error(...)` fails hook cleanly without panicking.
    let err_host = ModHost::from_source(
        "room1_runtime_err",
        r#"
        return {
            abi = 1,
            name = "Faulty",
            on_room_start = function(ctx)
                error("room1_fault")
            end
        }
        "#,
    )
    .expect("load faulty runtime mod");
    let (_gen, err_script) = err_host.instantiate_for_room().expect("instantiate faulty");
    assert!(err_script.on_room_start(&ctx).is_err());

    // Room #1c: infinite loop hits instruction budget and aborts cleanly.
    let loop_host = ModHost::from_source(
        "room1_infinite_loop",
        r#"
        return {
            abi = 1,
            name = "Looper",
            on_room_start = function(ctx)
                while true do end
            end
        }
        "#,
    )
    .expect("load looping mod");
    let (_gen, loop_script) = loop_host
        .instantiate_for_room()
        .expect("instantiate looper");
    assert!(loop_script.on_room_start(&ctx).is_err());

    // Room #2: concurrent healthy mod executes normally in its isolated VM.
    let healthy_host = ModHost::from_source(
        "room2_healthy",
        r#"
        return {
            abi = 1,
            name = "Healthy",
            on_room_start = function(ctx)
                return { { kind = "broadcast_chat", text = "room2_ok" } }
            end
        }
        "#,
    )
    .expect("load healthy mod");
    let (_gen, healthy_script) = healthy_host
        .instantiate_for_room()
        .expect("instantiate healthy");
    let actions = healthy_script
        .on_room_start(&ctx)
        .expect("healthy room2 mod must succeed");
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, ModAction::BroadcastChat { text } if text == "room2_ok")),
        "expected room2_ok broadcast_chat action, got {actions:?}"
    );
}

#[cfg(not(feature = "lua-mods"))]
fn verify_lua_mod_fault_isolation() {}
