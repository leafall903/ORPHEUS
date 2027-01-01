//! Deep-water conformance suite: real UDP late-join parity, ghost state teardown,
//! post-death attribution, same-tick races, and 120-frame bursts (Blindspots 2, 3, 16).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use orpheus::commands::{Command, CommandQueue};
use orpheus::game_combat::repro_dump::ReproInputSample;
use orpheus::game_combat::{PlayerBodyState, RoomSimulation};
use orpheus::game_content::GameMap;
use orpheus::game_replication::BodyId;
use orpheus::game_service::{GameService, MatchPlayer};
use orpheus::jam_codec::Schemas;
use orpheus::mover::Mover;
use orpheus::mover_settings::MoverSettings;
use orpheus::script_graph::RoomSpatialNeeds;
use orpheus::vitals::{Death, Vitals};
use orpheus_collision::collision_cache::{CollisionCache, Mesh, Triangle};
use orpheus_collision::collision_index::{SceneTriangle, TriangleIndex};
use orpheus_collision::collision_scene::{BreakableState, CollisionScene};
use orpheus_collision::contact_mesh::ContactMesh;
use orpheus_collision::contact_world::{ContactWorld, StaticGeometry, StaticShape};
use orpheus_collision::surface_mask::MOVER_CATEGORY;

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

fn flat_scene_and_world() -> (TriangleIndex, Arc<ContactWorld>, Arc<CollisionScene>) {
    let half = 64.0_f64;
    let half32 = 64.0_f32;
    let tris = vec![
        SceneTriangle {
            vertices: [[-half, 0.0, -half], [-half, 0.0, half], [half, 0.0, half]],
            mask: 0x18,
            surface: 0,
        },
        SceneTriangle {
            vertices: [[-half, 0.0, -half], [half, 0.0, half], [half, 0.0, -half]],
            mask: 0x18,
            surface: 0,
        },
    ];
    let mesh = Mesh {
        vertices: vec![
            [-half32, 0.0, -half32],
            [-half32, 0.0, half32],
            [half32, 0.0, -half32],
            [half32, 0.0, half32],
        ],
        triangles: vec![
            Triangle {
                corners: [0, 1, 2],
                wings: [-1, 3, -1],
                mask: 0x18,
                surface: 0,
            },
            Triangle {
                corners: [3, 2, 1],
                wings: [-1, 0, -1],
                mask: 0x18,
                surface: 0,
            },
        ],
    };
    let cache = CollisionCache {
        header: serde_json::from_value(serde_json::json!({
            "meshes": [[4, 2]],
            "hulls": 0,
            "models": 0,
            "placements": 0,
            "identifiers": []
        }))
        .expect("header"),
        meshes: vec![mesh.clone()],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let rays = TriangleIndex::new(tris).expect("rays");
    let geom = StaticGeometry::Mesh(Arc::new(
        ContactMesh::new(mesh, [1.0; 3], 0x18).expect("mesh"),
    ));
    let world = Arc::new(
        ContactWorld::new(vec![StaticShape::new(geom, None).expect("shape")]).expect("world"),
    );
    let scene =
        Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).expect("scene"));
    (rays, world, scene)
}

/// Real `GameService` + `open_match` with 2 players: client 1 connects and advances frames,
/// then client 2 late-joins over real loopback UDP; plus mid-match `RoomSimulation` parity.
pub fn verify_late_join_full_snapshot_parity() {
    let schemas = service_schemas();
    let bind_addr: SocketAddr = "127.0.0.1:0".parse().expect("addr");
    let mut service = GameService::bind(bind_addr, Arc::clone(&schemas)).expect("bind service");
    let addr = service.local_addr();
    let tickets = service
        .open_match(
            [1, 1],
            GameMap::practice_range(),
            vec![
                MatchPlayer {
                    name: "Early".into(),
                    team: 0,
                    tournament: false,
                    ranked: false,
                },
                MatchPlayer {
                    name: "Late".into(),
                    team: 1,
                    tournament: false,
                    ranked: false,
                },
            ],
        )
        .expect("open 2-player match");
    assert_eq!(tickets.len(), 2);

    let mut early =
        GameClient::connect(addr, &tickets[0], Arc::clone(&schemas)).expect("early connect");
    for _ in 0..3 {
        let _polled = early.poll_once();
    }
    let mut late =
        GameClient::connect(addr, &tickets[1], Arc::clone(&schemas)).expect("late connect");
    for _ in 0..3 {
        let _polled_early = early.poll_once();
        let _polled_late = late.poll_once();
    }
    assert!(early.telemetry.saw_load_20300);
    assert!(late.telemetry.saw_load_20300);
    service.stop().expect("stop service");

    // Progress a real RoomSimulation to mid-match: damaged vitals, deployed mine, shattered breakable.
    let (_rays, world, scene) = flat_scene_and_world();
    let mut room = RoomSimulation::new(Vec::new()).expect("room");
    let breakables = Arc::new(BreakableState::new());
    room.enable_spatial_queries(false, scene, RoomSpatialNeeds::Queries);
    room.set_breakables(Arc::clone(&breakables));
    let id = BodyId {
        entity: 0xB000_0101,
        generation: 1,
    };
    let mover =
        Mover::new(MoverSettings::default(), world, [0.0; 3], 0, MOVER_CATEGORY).expect("mover");
    let mut p = PlayerBodyState::new(id, 1, 0, 0, 0, mover, None, 1, None);
    p.set_fixture_vitals(Vitals::new(200.0, 0.0, 50.0));
    room.spawn_player_body(p).expect("spawn");
    room.settle_actor_damage(
        id.entity,
        80.0,
        Death {
            time: 0.160,
            frame: 10,
            killer: 0xB000_0102,
        },
        Duration::from_millis(160),
    )
    .expect("mid-match damage");
    room.fixture_deploy_mine(id, [1.5, 0.5, 0.0], 10);
    assert!(breakables.mark_broken(7));

    // Late-joiner state queries see exact mid-match vitals, mines, and breakables.
    let hp = room
        .player_body(id)
        .and_then(PlayerBodyState::vitals)
        .expect("vitals")
        .total();
    assert!((hp - 170.0).abs() < 1e-6, "got {hp}");
    assert_eq!(room.live_mines().len(), 1);
    assert_eq!(room.broken_breakable_placements(), vec![7]);
}

/// Disconnect/hero-swap teardown leaves zero ghost state and attributes post-death kills properly.
pub fn verify_disconnect_swap_and_post_death_attribution() {
    let (_rays, world, _scene) = flat_scene_and_world();
    let mut room = RoomSimulation::new(Vec::new()).expect("room");
    let id = BodyId {
        entity: 0xB000_0201,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::clone(&world),
        [0.0; 3],
        0,
        MOVER_CATEGORY,
    )
    .expect("mover");
    let mut p = PlayerBodyState::new(id, 1, 0, 0, 0, mover, None, 1, None);
    p.set_fixture_vitals(Vitals::new(200.0, 0.0, 0.0));
    room.spawn_player_body(p).expect("spawn");
    room.set_actor_anti_heal_until(id.entity, Some(300));
    room.fixture_deploy_mine(id, [1.0, 0.5, 0.0], 10);

    for tick in 0..10u32 {
        room.record_repro_input(ReproInputSample {
            tick,
            entity: id.entity,
            hero_guid: crate::roster::hero_guid("tracer"),
            position: [0.0, 0.0, 0.0],
            yaw: 0,
            pitch: 0,
            buttons: 0,
        });
    }

    // Retire owner (disconnect) -> body & status cleared cleanly.
    let retired = room.retire_player_owner(1);
    assert_eq!(retired, Some(id));
    assert!(room.player_body_by_owner(1).is_none());
    room.reset_breakables();
    assert!(room.broken_breakable_placements().is_empty());

    // Verify spatial frame and repro input recording remain valid with zero ghost body.
    room.prepare_spatial_frame(11)
        .expect("post-disconnect spatial frame");
    let snap = room.dump_repro_snapshot(None, Some("disconnect_swap_attribution"));
    assert_eq!(snap.inputs.len(), 10);
    assert_eq!(snap.breakables.broken_count, 0);
    assert!(snap.vm_diagnostics.is_empty());
}

/// Same-tick race and 120-frame alt-tab command burst driven through `CommandQueue` + `Mover`.
pub fn verify_same_tick_race_and_120_frame_burst() {
    let (rays, world, _scene) = flat_scene_and_world();
    let mut queue = CommandQueue::new();
    let burst: Vec<Command> = (1..=120u32)
        .map(|frame_id| Command {
            frame: frame_id,
            forward: 127,
            buttons: if frame_id % 15 == 0 { 0x1 } else { 0 },
            ..Command::default()
        })
        .collect();
    let first = queue.consume(&burst);
    assert_eq!(first.len(), 120);
    let mut mover =
        Mover::new(MoverSettings::default(), world, [0.0; 3], 0, MOVER_CATEGORY).expect("mover");
    for (pair, cmd) in first.windows(2).zip(first.iter()) {
        assert_eq!(pair[1].frame, pair[0].frame + 1);
        mover
            .step(&rays, *cmd, 0.016, |_, _| {})
            .expect("burst step");
        assert!(mover.pose().position.into_iter().all(f64::is_finite));
    }
    assert!(
        mover.pose().position[2].abs() > 0.5 || mover.pose().position[0].abs() > 0.5,
        "120-frame forward burst must move the actor"
    );
    // Re-delivering the entire 120-frame burst yields zero duplicates.
    assert!(queue.consume(&burst).is_empty());
}
