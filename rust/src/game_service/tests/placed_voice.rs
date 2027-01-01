use super::{
    death_notice::{acknowledge_world_frame, pick_body},
    *,
};
use crate::{game_content::MapCatalog, game_heroes::SOLDIER, pvp_mode, scene_assets::SceneAssets};

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Paris placement and voice assets"]
fn prepared_paris_placed_voice_uses_room_motion_and_reliable_delivery() {
    let runtime = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/behavior/placed-voice-playback-v1.json"
    ))
    .unwrap();
    let outside = contract["input"]["outside_offset"].as_f64().unwrap();
    let step_ms = contract["input"]["step_ms"].as_u64().unwrap();
    let cue_window = contract["input"]["submit_window_ms"].as_u64().unwrap();
    let intro_delay = contract["expected"]["intro_delay_ms"].as_u64().unwrap();
    let assets = SceneAssets::load(&runtime).unwrap();
    let catalog = MapCatalog::load(runtime.join("data/game_maps_174.json")).unwrap();
    let map = catalog
        .game_map(
            0x0800_0000_0000_0891,
            pvp_mode::MODE_ASSAULT,
            "Assault",
            false,
            &[6, 6],
        )
        .unwrap();
    let near = map.spawn_point(1, 1).unwrap().0;
    let speaker = crate::room_primitives::MAP_ENTITY_BIT | 569;
    let scene = assets
        .prepare_custom(map, 0, pvp_mode::START_IMMEDIATELY)
        .unwrap();
    let card = PlayerCard::default();
    let owner = player_entity(0);
    let viewer = PlayerAppearance {
        entity: owner,
        slot: 0,
        team: 1,
        card: &card,
    };
    let mut peer = Peer::new(owner);
    peer.world.start(&scene, &viewer, FIRST_TICK).unwrap();
    let mut sequence = 0;
    while !peer.world.identity_ready(owner) || !peer.world.identity_ready(speaker) {
        assert!(sequence < 24);
        acknowledge_world_frame(&mut peer, &mut sequence);
    }
    let mut info = player().pop().unwrap();
    info.team = viewer.team;
    let mut room = Room {
        map: scene.map().clone(),
        players: vec![Player {
            info,
            entity: owner,
            room_slot: None,
            gone: false,
        }],
        members: IndexMap::from([(
            1,
            RoomMember {
                slot: 0,
                peer: Some(peer),
            },
        )]),
        world: Some(RoomWorld {
            scene: Box::new(scene),
            cards: vec![card.clone()],
            patrol: PatrolScript::load().unwrap(),
            patrol_generation: 0,
        }),
        debug_control: room::RoomDebugControl::new(FIRST_TICK, Duration::ZERO),
        injection: None,
    };
    let mut tick = FIRST_TICK + 1;
    for ms in [0, 1_000, 30_000, 31_000, 45_000] {
        let now = Duration::from_millis(ms);
        room.advance_custom_mode(now).unwrap();
        room.finish_simulation(tick, now).unwrap();
        tick += 1;
    }
    let scene = &mut room.world.as_mut().unwrap().scene;
    let peer = room.members.get_mut(&1).unwrap().peer.as_mut().unwrap();
    for _ in 0..16 {
        peer.world
            .queue_custom_mode_presentation(scene, tick, viewer.team, Duration::from_secs(45))
            .unwrap();
        acknowledge_world_frame(peer, &mut sequence);
        peer.world.present(&*scene, tick).unwrap();
    }
    let body = pick_body(peer, scene, &viewer, SOLDIER);
    let mut step = |room: &mut Room, ms, x_offset| {
        let scene = &mut room.world.as_mut().unwrap().scene;
        let mut position = near;
        position[0] += x_offset;
        let mover = scene
            .player_spawn_mover_at(assets.heroes().get(SOLDIER).unwrap().body, 1, position, 0)
            .unwrap();
        scene.simulation_mut().player_body_mut(body).unwrap().mover = mover;
        let now = Duration::from_millis(ms);
        room.advance_custom_mode(now).unwrap();
        room.finish_simulation(tick, now).unwrap();
        tick += 1;
    };
    let voices = |room: &Room| {
        room.members[&1]
            .peer
            .as_ref()
            .unwrap()
            .pending_combat_notices()
            .filter_map(|notice| match notice {
                CombatNotice::Voice {
                    speaker: source,
                    listener,
                    stimulus,
                    line,
                    ..
                } if *source == speaker => {
                    assert_eq!(*listener, body.entity);
                    Some((*stimulus, *line))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    step(&mut room, 46_000, outside);
    assert_eq!(
        voices(&room).len() as u64,
        contract["expected"]["voices_outside_radius"]
            .as_u64()
            .unwrap()
    );
    let entered = 47_000;
    step(&mut room, entered, 0.0);
    step(&mut room, entered + intro_delay - 2 * step_ms, 0.0);
    assert!(voices(&room).is_empty());
    for ms in (entered + intro_delay..entered + cue_window).step_by(step_ms as usize) {
        step(&mut room, ms, 0.0);
        if voices(&room)
            .iter()
            .any(|&(stimulus, _)| stimulus == 0x0ee0_0000_0000_0b2d)
        {
            break;
        }
    }
    let voices = voices(&room);
    assert_eq!(
        voices.first().map(|voice| voice.0),
        Some(0x0ee0_0000_0000_0b1f)
    );
    let song = voices
        .iter()
        .find(|&&(stimulus, _)| stimulus == 0x0ee0_0000_0000_0b2d)
        .unwrap();
    let schemas = Schemas::load(runtime.join("data/game_schemas_174.json")).unwrap();
    let simulation = room.world.as_ref().unwrap().scene.simulation();
    let peer = room.members.get_mut(&1).unwrap().peer.as_mut().unwrap();
    peer.flush_combat(&schemas, Duration::from_secs(75), Some(simulation))
        .unwrap();
    let mut send = |peer: &mut Peer| {
        sequence += 1;
        let mut song_ordinal = None;
        peer.world
            .send_frame(
                FIRST_TICK,
                Vec::new(),
                false,
                None,
                &mut peer.egress,
                |payload| {
                    let mut reader = BitReader::new(&payload);
                    reader.var_a().unwrap();
                    let channel = read_channel(&mut reader, &schemas).unwrap();
                    for entry in channel.reliable {
                        let fields = &entry.message.fields;
                        if entry.message.id == 0x6b6c && fields[&0x88] == Value::Unsigned(song.0) {
                            assert_eq!(
                                fields[&0x78],
                                Value::Struct(Fields::from([(
                                    0,
                                    Value::Unsigned(u64::from(speaker))
                                )]))
                            );
                            assert_eq!(fields[&0x90], Value::Unsigned(song.1));
                            song_ordinal = Some(entry.sequence);
                        }
                    }
                    Ok::<_, io::Error>(sequence)
                },
            )
            .unwrap();
        (sequence, song_ordinal)
    };
    let (_, first) = send(peer);
    let (later_sequence, pending) = send(peer);
    assert_eq!(pending, None);
    let lost = peer.acknowledge(later_sequence + 1, 1);
    assert!(lost.requeued_reliable > 0);
    peer.world.acknowledge(lost, Duration::from_secs(75));
    let (retry_sequence, retry) = send(peer);
    assert!(first.is_some());
    assert_eq!(
        retry == first,
        contract["expected"]["retransmit_same_ordinal"]
            .as_bool()
            .unwrap()
    );
    let report = peer.acknowledge(retry_sequence + 1, 1);
    peer.world.acknowledge(report, Duration::from_secs(75));
    assert_eq!(send(peer).1, None);
}
