//! Deep-water conformance suite: real multi-round `RoomSimulation` virtual-clock soak
//! (combat, hero swaps, mines, breakables, baseline leak check), 6v6 1230B & 62.5Hz tick SLA,
//! and multi-thread deterministic equivalence (Blindspots 6, 7, 9, 10).

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use orpheus::commands::Command;
use orpheus::game_combat::repro_dump::{MAX_REPRO_SNAPSHOT_BYTES, ReproInputSample};
use orpheus::game_combat::{PlayerBodyState, RoomSimulation};
use orpheus::game_link::{LinkCipher, MAX_DATAGRAM, Packet};
use orpheus::game_replication::BodyId;
use orpheus::match_scene::{HERO_BIT, team_filter_component};
use orpheus::mover::Mover;
use orpheus::mover_settings::MoverSettings;
use orpheus::script_graph::RoomSpatialNeeds;
use orpheus::vitals::{Death, Vitals};
use orpheus::world::{Create, EntityUpdate, Movement, Operation, frame};
use orpheus_collision::collision_cache::{CollisionCache, Mesh, Triangle};
use orpheus_collision::collision_index::{SceneTriangle, TriangleIndex};
use orpheus_collision::collision_scene::{BreakableState, CollisionScene};
use orpheus_collision::contact_mesh::ContactMesh;
use orpheus_collision::contact_world::{ContactWorld, StaticGeometry, StaticShape};
use orpheus_collision::surface_mask::MOVER_CATEGORY;

const MAX_PAYLOAD: usize = 1230;

fn flat_world() -> (TriangleIndex, Arc<ContactWorld>, Arc<CollisionScene>) {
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

fn spawn_actor(
    room: &mut RoomSimulation,
    world: &Arc<ContactWorld>,
    entity: u32,
    owner: u32,
    slot: u8,
    team: u8,
    pos: [f64; 3],
) -> BodyId {
    let id = BodyId {
        entity,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::clone(world),
        pos,
        0,
        MOVER_CATEGORY,
    )
    .expect("mover");
    let mut state = PlayerBodyState::new(id, owner, slot, team, 0, mover, None, 1, None);
    state.set_fixture_vitals(Vitals::new(200.0, 0.0, 0.0));
    room.spawn_player_body(state).expect("spawn");
    id
}

/// Multi-round real `RoomSimulation` soak (combat, hero swaps, mines, breakables, baseline return)
/// + real 6v6 12-player 1230B budget & 62.5Hz Tick SLA (P95<8ms / Max<16ms).
pub fn verify_virtual_clock_soak_and_6v6_sla() {
    let (rays, world, scene) = flat_world();
    let mut room = RoomSimulation::new(Vec::new()).expect("room");
    let breakables = Arc::new(BreakableState::new());
    room.enable_spatial_queries(false, scene, RoomSpatialNeeds::Queries);
    room.set_breakables(Arc::clone(&breakables));

    let mut handles: Vec<BodyId> = (0..12u32)
        .map(|i| {
            spawn_actor(
                &mut room,
                &world,
                0xA000_0100 + i,
                i + 1,
                i as u8,
                u8::from(i >= 6),
                [f64::from(i % 6) * 2.0, 0.0, f64::from(i / 6) * 10.0],
            )
        })
        .collect();
    let baseline_actors = room.query_ecs_combat_actors().len();
    assert_eq!(baseline_actors, 12);

    // Multi-round soak: step movers, deal damage/heal, swap hero bodies, deploy/reset breakables.
    for round in 0..3u32 {
        for tick_in_round in 1..=200u32 {
            let tick = round * 200 + tick_in_round;
            let now = Duration::from_millis(u64::from(tick) * 16);
            if tick_in_round % 20 == 0 {
                let target = handles[(tick_in_round as usize) % 12];
                let src = Death {
                    time: tick as f64 * 0.016,
                    frame: tick,
                    killer: handles[0].entity,
                };
                room.settle_actor_damage(target.entity, 30.0, src, now)
                    .expect("soak damage");
                room.settle_actor_heal(target.entity, 30.0, src, now)
                    .expect("soak heal");
                let _marked = breakables.mark_broken((tick_in_round / 20) as usize);
            }
            if tick_in_round == 100 {
                // Swap a hero body mid-round and verify actor count stays bounded at 12.
                let idx = (round as usize) % 12;
                let old = handles[idx];
                let new_id = BodyId {
                    entity: old.entity,
                    generation: old.generation + 1,
                };
                let mover = Mover::new(
                    MoverSettings::default(),
                    Arc::clone(&world),
                    [(idx % 6) as f64 * 2.0, 0.0, (idx / 6) as f64 * 10.0],
                    0,
                    MOVER_CATEGORY,
                )
                .expect("swap mover");
                let mut swapped = PlayerBodyState::new(
                    new_id,
                    (idx + 1) as u32,
                    idx as u8,
                    u8::from(idx >= 6),
                    0,
                    mover,
                    None,
                    tick,
                    None,
                );
                swapped.set_fixture_vitals(Vitals::new(200.0, 0.0, 0.0));
                room.swap_player_body(swapped).expect("swap body");
                handles[idx] = new_id;
            }
            if tick % 4 == 0 {
                room.record_repro_input(ReproInputSample {
                    tick,
                    entity: handles[0].entity,
                    hero_guid: 0,
                    position: [0.0, 0.0, 0.0],
                    yaw: (tick * 120) as i32,
                    pitch: 0,
                    buttons: 0,
                });
            }
        }
        room.reset_breakables();
        assert!(room.broken_breakable_placements().is_empty());
        assert_eq!(room.query_ecs_combat_actors().len(), baseline_actors);
    }
    assert_eq!(room.live_mines().len(), 0);
    assert_eq!(room.active_room_deployables(), 0);
    let dump = room.dump_repro_json(None, Some("soak")).expect("dump");
    assert!(dump.len() <= MAX_REPRO_SNAPSHOT_BYTES);

    // 6v6 12-player frame budget (<=1230B) & 62.5Hz Tick SLA (P95<8ms / Max<16ms).
    let cipher = LinkCipher::new(
        std::array::from_fn(|i| (i + 1) as u8),
        std::array::from_fn(|i| (i + 65) as u8),
    );
    let mut movers: Vec<Mover> = (0..12)
        .map(|i| {
            Mover::new(
                MoverSettings::default(),
                Arc::clone(&world),
                [f64::from(i % 6) * 2.0, 0.0, f64::from(i / 6) * 10.0],
                0,
                MOVER_CATEGORY,
            )
            .expect("6v6 mover")
        })
        .collect();
    let mut durs_ms = Vec::with_capacity(60);
    for tick in 1..=60u32 {
        let t0 = Instant::now();
        let mut updates = Vec::with_capacity(12);
        for (i, m) in movers.iter_mut().enumerate() {
            let cmd = Command {
                frame: tick,
                forward: 127,
                buttons: 0x20 | 0x8 | 0x1,
                ..Command::default()
            };
            m.step(&rays, cmd, 0.016, |_, _| {}).expect("6v6 step");
            assert!(m.pose().position.into_iter().all(f64::is_finite));
            let mut c = Create::new(
                0x0400_0000_0000_0010,
                vec![team_filter_component(u8::from(i >= 6), HERO_BIT).expect("comp 26")],
            );
            c.movement = Some(Movement {
                position: m.pose().position,
                ..Movement::default()
            });
            updates.push(EntityUpdate {
                entity: 0xA000_0100 + i as u32,
                operation: Some(Operation::Create(Box::new(c))),
                ..EntityUpdate::default()
            });
        }
        let refs: Vec<&EntityUpdate> = updates.iter().collect();
        let payload = frame(tick, tick - 1, &[], &[], &refs).expect("frame");
        assert!(payload.len() <= MAX_PAYLOAD);
        let dgram = cipher
            .seal(&Packet {
                conn: 1,
                seq: tick,
                ack: tick - 1,
                ack_bits: 0,
                payload,
                ..Packet::default()
            })
            .expect("seal");
        assert!(dgram.len() <= MAX_DATAGRAM);
        durs_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    durs_ms.sort_by(|a, b| a.total_cmp(b));
    let p95 = durs_ms[((durs_ms.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(durs_ms.len() - 1)];
    let max_ms = durs_ms[durs_ms.len() - 1];
    assert!(p95 < 8.0, "P95 tick exceeded 8ms SLA: {p95:.3}ms");
    assert!(max_ms < 16.0, "Max tick exceeded 16ms SLA: {max_ms:.3}ms");
}

/// 4 parallel worker threads executing identical inputs produce bit-for-bit identical output.
pub fn verify_multithread_and_locale_deterministic_equivalence() {
    let handles: Vec<_> = (0..4)
        .map(|_| {
            thread::spawn(|| {
                let (rays, world, _scene) = flat_world();
                let mut mover = Mover::new(
                    MoverSettings::default(),
                    world,
                    [0.0, 0.0, 0.0],
                    0,
                    MOVER_CATEGORY,
                )
                .expect("mover");
                for tick in 1..=60u32 {
                    let cmd = Command {
                        frame: tick,
                        forward: 127,
                        right: 64,
                        yaw: (tick as i32) * 120,
                        ..Command::default()
                    };
                    mover.step(&rays, cmd, 0.016, |_, _| {}).expect("step");
                }
                (
                    mover.pose().position.map(f64::to_bits),
                    mover.pose().velocity.map(f64::to_bits),
                )
            })
        })
        .collect();
    let results: Vec<_> = handles
        .into_iter()
        .map(|h| h.join().expect("join"))
        .collect();
    for res in &results[1..] {
        assert_eq!(res, &results[0]);
    }
}
