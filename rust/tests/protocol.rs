use orpheus::bits::BitReader;
use orpheus::commands::{CommandQueue, read_commands};
use orpheus::game_link::{LinkCipher, ReceiveWindow};
use orpheus::game_messages::read_channel;
use orpheus::jam_codec::{Schemas, Value};

#[test]
fn opens_a_python_game_datagram_and_dispatches_its_command_prefix_once() {
    // Python's channel, input record fixture and AES-GCM writer with synthetic keys.
    let datagram = [
        0xb1, 0x57, 0x76, 0xbe, 0x05, 0xcc, 0x27, 0x0d, 0x56, 0x83, 0xfc, 0x74, 0x91, 0x00, 0x00,
        0x00, 0xfe, 0xff, 0xff, 0xff, 0x03, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x02, 0xad, 0xc6, 0x56, 0x67, 0x99, 0x4c, 0x3d, 0x2b, 0x75, 0xa2, 0xc5, 0xb3,
        0x0a, 0x34, 0x4b, 0xdf, 0x38, 0x2d, 0xfc, 0x51, 0x7a, 0xd3, 0x34, 0x2e, 0xc9, 0x69, 0x37,
        0x2d, 0x6b, 0xce, 0x80, 0x8d, 0x30, 0x51, 0xf5, 0xba, 0xbc, 0x07, 0xdb, 0x9a, 0x3c, 0x78,
    ];
    let cipher = LinkCipher::new(
        std::array::from_fn(|i| (i + 32) as u8),
        std::array::from_fn(|i| i as u8),
    );
    let schemas = Schemas::from_json(
        r#"{
        "8F89E0DF":{"25001":[{"type":6,"off":120,"count":0,"array":false}]},
        "82A2F991":{"27500":[{"type":2,"off":120,"count":0,"array":false}]}
    }"#,
    )
    .unwrap();

    let packet = cipher.open(&datagram).unwrap();
    assert_eq!(
        (packet.conn, packet.seq, packet.ack, packet.ack_bits),
        (9, u32::MAX - 1, 3, 5)
    );
    let mut window = ReceiveWindow {
        expected: u32::MAX - 2,
        bits: 1,
    };
    assert!(window.accept(packet.seq));
    assert!(!window.accept(packet.seq));

    let mut reader = BitReader::new(&packet.payload);
    let channel = read_channel(&mut reader, &schemas).unwrap();
    assert_eq!(channel.reliable[0].sequence, 17);
    assert_eq!(channel.reliable[0].message.id, 25001);
    assert_eq!(
        channel.reliable[0].message.fields[&120],
        Value::Unsigned(0x1234_5678)
    );
    assert_eq!(channel.unreliable[0].id, 27500);
    assert_eq!(channel.unreliable[0].fields[&120], Value::Unsigned(7));

    let commands = read_commands(&mut reader).unwrap();
    let mut queue = CommandQueue::new();
    let fresh = queue.consume(&commands);
    assert_eq!(fresh.len(), 2);
    assert_eq!(
        (fresh[0].frame, fresh[0].forward, fresh[0].pitch),
        (5000, 127, -500)
    );
    assert_eq!((fresh[1].frame, fresh[1].yaw), (5001, 300));
    assert!(queue.consume(&commands).is_empty());
}

fn xorshift64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn fuzz_corpus_once(seed_count: usize) {
    let cipher = LinkCipher::new(
        std::array::from_fn(|i| (i + 32) as u8),
        std::array::from_fn(|i| i as u8),
    );
    let schemas = Schemas::from_json(
        r#"{
        "8F89E0DF":{"25001":[{"type":6,"off":120,"count":0,"array":false}]},
        "82A2F991":{"27500":[{"type":2,"off":120,"count":0,"array":false}]}
    }"#,
    )
    .unwrap();
    let mut state = 0x5EED_CAFE_1043_1900_u64;
    for _ in 0..seed_count {
        let len = (xorshift64(&mut state) as usize) % (orpheus::game_link::MAX_DATAGRAM + 64);
        let mut buf = vec![0u8; len];
        for b in &mut buf {
            *b = (xorshift64(&mut state) & 0xff) as u8;
        }
        // Randomly test valid magic byte to penetrate past header check into AES-GCM/bit parsing.
        if len >= 33 && (xorshift64(&mut state) & 3) == 0 {
            buf[32] = orpheus::game_link::MAGIC;
        }
        let _opened = std::hint::black_box(cipher.open(&buf));

        let mut reader = BitReader::new(&buf);
        let _chan = std::hint::black_box(read_channel(&mut reader, &schemas));
        let mut cmd_reader = BitReader::new(&buf);
        let _cmds = std::hint::black_box(read_commands(&mut cmd_reader));
    }
}

#[test]
fn jam_wire_fuzz_smoke_1000_deterministic_seeds() {
    fuzz_corpus_once(1_000);
}

#[test]
fn udp_frame_budget_1230b_under_dense_entity_burst() {
    use orpheus::game_link::{HEADER_SIZE, MAX_DATAGRAM, Packet};
    use orpheus::match_scene::{HERO_BIT, team_filter_component};
    use orpheus::world::{Create, EntityUpdate, Movement, Operation, frame};

    const MAX_PAYLOAD: usize = 1230;
    let cipher = LinkCipher::new(
        std::array::from_fn(|i| (i + 1) as u8),
        std::array::from_fn(|i| (i + 65) as u8),
    );
    let mut updates = Vec::new();
    for i in 0..12u32 {
        let team = u8::from(i >= 6);
        let mut create = Create::new(
            0x0400_0000_0000_0010,
            vec![team_filter_component(team, HERO_BIT).unwrap()],
        );
        create.movement = Some(Movement {
            position: [f64::from(i) * 2.0, 0.0, f64::from(team) * 12.0],
            ..Movement::default()
        });
        updates.push(EntityUpdate {
            entity: 0xA000_0100 + i,
            operation: Some(Operation::Create(Box::new(create))),
            ..EntityUpdate::default()
        });
    }
    let refs: Vec<&EntityUpdate> = updates.iter().collect();
    let payload = frame(100, 99, &[], &[], &refs).expect("encode 12-player burst");
    assert!(
        payload.len() <= MAX_PAYLOAD,
        "12-player burst payload {}B exceeded {}B budget",
        payload.len(),
        MAX_PAYLOAD
    );
    let packet = Packet {
        conn: 7,
        seq: 100,
        ack: 99,
        ack_bits: 0,
        payload,
        ..Packet::default()
    };
    let datagram = cipher.seal(&packet).expect("seal budgeted packet");
    assert!(
        datagram.len() <= MAX_DATAGRAM && HEADER_SIZE + MAX_PAYLOAD == MAX_DATAGRAM,
        "sealed datagram {}B exceeded {}B MAX_DATAGRAM",
        datagram.len(),
        MAX_DATAGRAM
    );
}

#[test]
fn dual_run_byte_determinism_identical_inputs() {
    use std::sync::Arc;

    use orpheus::commands::Command;
    use orpheus::mover::Mover;
    use orpheus::mover_settings::MoverSettings;
    use orpheus::world::{EntityUpdate, Movement, Operation, frame};
    use orpheus_collision::{
        collision_cache::{Mesh, Triangle},
        collision_index::{SceneTriangle, TriangleIndex},
        contact_mesh::ContactMesh,
        contact_world::{ContactWorld, StaticGeometry, StaticShape},
    };

    let run_once = || {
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
        let rays = TriangleIndex::new(tris).unwrap();
        let geom = StaticGeometry::Mesh(Arc::new(ContactMesh::new(mesh, [1.0; 3], 0x18).unwrap()));
        let world =
            Arc::new(ContactWorld::new(vec![StaticShape::new(geom, None).unwrap()]).unwrap());
        let mut mover = Mover::new(
            MoverSettings::default(),
            world,
            [0.0, 0.0, 0.0],
            0,
            orpheus_collision::surface_mask::MOVER_CATEGORY,
        )
        .unwrap();
        let mut wire_bytes = Vec::new();
        for tick in 1..=120u32 {
            let cmd = Command {
                frame: tick,
                forward: if tick < 80 { 127 } else { -64 },
                right: if tick % 20 < 10 { 64 } else { -64 },
                yaw: (tick as i32) * 180,
                pitch: 0,
                buttons: if tick % 30 == 0 { 0x4 } else { 0 },
                ..Command::default()
            };
            mover.step(&rays, cmd, 0.016, |_, _| {}).unwrap();
            let pose = mover.pose();
            let upd = EntityUpdate {
                entity: 0xA000_0001,
                movement: Some(Movement {
                    position: pose.position,
                    yaw: pose.yaw,
                    pitch: pose.pitch,
                    ..Movement::default()
                }),
                operation: Some(Operation::Update(Vec::new())),
                ..EntityUpdate::default()
            };
            wire_bytes.push(frame(tick, tick - 1, &[], &[], &[&upd]).unwrap());
        }
        (mover.pose().position, mover.pose().velocity, wire_bytes)
    };

    let (pos_a, vel_a, bytes_a) = run_once();
    let (pos_b, vel_b, bytes_b) = run_once();
    assert_eq!(pos_a.map(f64::to_bits), pos_b.map(f64::to_bits));
    assert_eq!(vel_a.map(f64::to_bits), vel_b.map(f64::to_bits));
    assert_eq!(bytes_a, bytes_b);
}

#[test]
fn noreg_cancel_reload_one_tick_frame_alignment() {
    use orpheus::commands::Command;

    let mut queue = CommandQueue::new();
    let shot_tick = 100u32;
    let reload_tick = 101u32;
    let cancel_tick = 102u32;
    let batch1 = vec![
        Command {
            frame: shot_tick,
            buttons: 0x1, // primary fire
            ..Command::default()
        },
        Command {
            frame: reload_tick,
            buttons: 0x100, // reload
            ..Command::default()
        },
    ];
    let fresh1 = queue.consume(&batch1);
    assert_eq!(fresh1.len(), 2);
    assert_eq!((fresh1[0].frame, fresh1[0].buttons), (shot_tick, 0x1));
    assert_eq!((fresh1[1].frame, fresh1[1].buttons), (reload_tick, 0x100));

    // Replaying stale/duplicate frames must drop them without dropping the next 1-tick cancel.
    let batch2 = vec![
        batch1[0],
        batch1[1],
        Command {
            frame: cancel_tick,
            buttons: 0x800, // quick melee cancel
            ..Command::default()
        },
    ];
    let fresh2 = queue.consume(&batch2);
    assert_eq!(fresh2.len(), 1);
    assert_eq!((fresh2[0].frame, fresh2[0].buttons), (cancel_tick, 0x800));
    assert_eq!(fresh2[0].frame - fresh1[1].frame, 1);
}

#[test]
fn short_hero_swap_and_summon_zero_leak() {
    use std::sync::Arc;

    use orpheus::game_combat::RoomSimulation;
    use orpheus::game_combat::repro_dump::{MAX_REPRO_SNAPSHOT_BYTES, ReproInputSample};
    use orpheus_collision::collision_scene::BreakableState;

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let breakables = Arc::new(BreakableState::new());
    room.enable_spatial_queries(
        false,
        Arc::new(
            orpheus_collision::collision_scene::CollisionScene::movement_probe(
                &orpheus_collision::collision_cache::CollisionCache {
                    header: serde_json::from_value(serde_json::json!({
                        "meshes": [[3, 1]],
                        "hulls": 0,
                        "models": 0,
                        "placements": 0,
                        "identifiers": []
                    }))
                    .unwrap(),
                    meshes: vec![orpheus_collision::collision_cache::Mesh {
                        vertices: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 10.0]],
                        triangles: vec![orpheus_collision::collision_cache::Triangle {
                            corners: [0, 1, 2],
                            wings: [-1; 3],
                            mask: 0x18,
                            surface: 0,
                        }],
                    }],
                    hulls: vec![],
                    models: vec![],
                    placements: vec![],
                },
                &Default::default(),
            )
            .unwrap(),
        ),
        orpheus::script_graph::RoomSpatialNeeds::Queries,
    );
    room.set_breakables(Arc::clone(&breakables));

    for cycle in 0..20u32 {
        assert!(breakables.mark_broken(cycle as usize));
        room.record_repro_input(ReproInputSample {
            tick: cycle,
            entity: 0xA000_0001,
            hero_guid: 0,
            position: [cycle as f32, 0.0, 0.0],
            yaw: 0,
            pitch: 0,
            buttons: 0x8,
        });
        assert_eq!(room.broken_breakable_placements().len(), 1);
        room.reset_breakables();
        assert!(
            room.broken_breakable_placements().is_empty(),
            "cycle {cycle} leaked breakable state after reset"
        );
    }
    let dump = room.dump_repro_json(None, Some("swap_zero_leak")).unwrap();
    assert!(dump.len() <= MAX_REPRO_SNAPSHOT_BYTES);
}
