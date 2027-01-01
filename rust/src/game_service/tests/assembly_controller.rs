use super::{
    death_notice::{acknowledge_world_frame, pick_body},
    *,
};
use crate::{
    game_content::MapCatalog,
    game_controller::ControllerFrame,
    pvp_mode::{MatchPhase, START_MANUALLY},
    room_primitives::SPECTATOR_TEAM,
    scene_assets::SceneAssets,
};
use serde::Deserialize;
use std::borrow::Borrow;

#[derive(Deserialize)]
struct Contract {
    input: Input,
    expected: Expected,
}

#[derive(Deserialize)]
struct Input {
    team_sizes: [u8; 2],
    preselected_hero: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    map: String,
    mode: String,
    name: String,
    start: u32,
    initial_loaded_players: usize,
}

#[derive(Deserialize)]
struct Expected {
    waiting_before_start: bool,
    selection_variable: u32,
    selection_in_assembly: String,
    controller_deltas_with_selection: usize,
    retry_preserves_bytes: bool,
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 objective room and team controller assets"]
fn prepared_first_assembly_clears_the_team_controller_choice_once() {
    let contract: Contract = serde_json::from_str(include_str!(
        "../../../../fixtures/behavior/custom-assembly-controller-v1.json"
    ))
    .unwrap();
    let runtime = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(runtime.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&runtime).unwrap();
    let guid = |id: &str| orpheus_core::parse_guid(id).unwrap();
    let expected = &contract.expected;
    let preselected_hero = guid(&contract.input.preselected_hero);
    let reset_hero = guid(&expected.selection_in_assembly);

    for case in &contract.input.cases {
        let map = catalog
            .game_map(
                guid(&case.map),
                guid(&case.mode),
                &case.name,
                false,
                &contract.input.team_sizes,
            )
            .unwrap();
        let scene = assets.prepare_custom(map, 0, case.start).unwrap();
        let card = PlayerCard::default();
        let mut players = Vec::new();
        let mut members = IndexMap::new();
        for (slot, team) in [0, 1, SPECTATOR_TEAM].into_iter().enumerate() {
            let entity = player_entity(slot);
            let mut info = player().pop().unwrap();
            info.team = team;
            players.push(Player {
                info,
                entity,
                room_slot: None,
                gone: false,
            });
            members.insert(
                slot as u32,
                RoomMember {
                    slot,
                    peer: Some(Peer::new(entity)),
                },
            );
        }
        let mut room = Room {
            map: scene.map().clone(),
            players,
            members,
            world: Some(RoomWorld {
                scene: Box::new(scene),
                cards: vec![card; 3],
                patrol: PatrolScript::load().unwrap(),
                patrol_generation: 0,
            }),
            debug_control: room::RoomDebugControl::new(FIRST_TICK, Duration::ZERO),
            injection: None,
        };
        let mut sequences = [0; 3];
        start_viewer(&mut room, 2, &mut sequences[2]);
        for (slot, sequence) in sequences
            .iter_mut()
            .enumerate()
            .take(case.initial_loaded_players)
        {
            start_viewer(&mut room, slot, sequence);
        }
        room.advance_custom_mode(Duration::ZERO).unwrap();
        let scene = &room.world.as_ref().unwrap().scene;
        assert_eq!(
            scene.selected_phase() == Some(MatchPhase::Waiting),
            expected.waiting_before_start,
            "{}",
            case.name
        );
        for (slot, sequence) in sequences
            .iter_mut()
            .enumerate()
            .take(2)
            .skip(case.initial_loaded_players)
        {
            start_viewer(&mut room, slot, sequence);
        }
        let mut bodies = Vec::new();
        for (slot, sequence) in sequences.iter_mut().enumerate().take(2) {
            let world = room.world.as_mut().unwrap();
            let player = &room.players[slot];
            let viewer = PlayerAppearance {
                entity: player.entity,
                slot: slot as i8,
                team: player.info.team,
                card: &world.cards[slot],
            };
            let peer = room
                .members
                .get_mut(&(slot as u32))
                .unwrap()
                .peer
                .as_mut()
                .unwrap();
            bodies.push(pick_body(peer, &mut world.scene, &viewer, preselected_hero));
            let chunks = selection_deltas(peer, player.entity, expected.selection_variable);
            assert_eq!(
                chunks.iter().map(|(hero, _)| *hero).collect::<Vec<_>>(),
                [preselected_hero],
                "{} slot {slot} preselection",
                case.name
            );
            drain(peer, sequence);
        }
        if case.start == START_MANUALLY {
            assert!(
                room.world
                    .as_mut()
                    .unwrap()
                    .scene
                    .request_custom_mode_start()
            );
        }
        let now = Duration::from_millis(32);
        let frame = FIRST_TICK + 2;
        room.advance_custom_mode(now).unwrap();
        room.finish_simulation(frame, now).unwrap();
        let scene = &room.world.as_ref().unwrap().scene;
        assert_eq!(
            scene.selected_phase(),
            Some(MatchPhase::Assemble),
            "{}",
            case.name
        );
        for (slot, sequence) in sequences.iter_mut().enumerate().take(2) {
            let player = &room.players[slot];
            let peer = room
                .members
                .get_mut(&(slot as u32))
                .unwrap()
                .peer
                .as_mut()
                .unwrap();
            assert_eq!(peer.world.active_body_id(), Some(bodies[slot]));
            peer.world
                .queue_custom_mode_presentation(scene, frame, player.info.team, now)
                .unwrap();
            peer.world.present(scene, frame).unwrap();
            assert!(selection_deltas(peer, player.entity, expected.selection_variable).is_empty());
            drain(peer, sequence);
            peer.world.present(scene, frame).unwrap();
            let chunks = selection_deltas(peer, player.entity, expected.selection_variable);
            assert_eq!(
                chunks.len(),
                expected.controller_deltas_with_selection,
                "{} slot {slot}",
                case.name
            );
            let (hero, reset) = chunks.into_iter().next().unwrap();
            assert_eq!(hero, reset_hero, "{} slot {slot}", case.name);
            *sequence += 1;
            peer.world
                .send_frame(frame, Vec::new(), false, None, &mut peer.egress, |_| {
                    Ok::<_, io::Error>(*sequence)
                })
                .unwrap();
            peer.world
                .acknowledge(peer.egress.acknowledge(*sequence + 1, 0), now);
            let retry = selection_deltas(peer, player.entity, expected.selection_variable);
            assert_eq!(
                retry == [(reset_hero, reset)],
                expected.retry_preserves_bytes,
                "{} slot {slot}",
                case.name
            );
            drain(peer, sequence);
        }
        room.advance_custom_mode(now + Duration::from_millis(16))
            .unwrap();
        let spectator = room.members.get(&2).unwrap().peer.as_ref().unwrap();
        assert!(
            selection_deltas(
                spectator,
                room.players[2].entity,
                expected.selection_variable
            )
            .is_empty()
        );
    }
}

#[derive(Deserialize)]
struct SeatContract {
    input: SeatInput,
    expected: SeatExpected,
}

#[derive(Deserialize)]
struct SeatInput {
    map: String,
    mode: String,
    hero: String,
    team_sizes: [u8; 2],
    new_team: u8,
    new_seat: u8,
}

#[derive(Deserialize)]
struct SeatExpected {
    seat_components: Vec<u8>,
    refresh_first_frame: u32,
    hero_selection_open: bool,
    assembling: bool,
    readmitted_controller_span: u32,
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 objective room and team controller assets"]
fn prepared_assembly_seat_change_and_reconnect_clear_stale_selection() {
    let SeatContract { input, expected } = serde_json::from_str(include_str!(
        "../../../../fixtures/behavior/custom-assembly-seat-lifecycle-v1.json"
    ))
    .unwrap();
    let runtime = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(runtime.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&runtime).unwrap();
    let schemas = Schemas::load(runtime.join("data/game_schemas_174.json")).unwrap();
    let guid = |id: &str| orpheus_core::parse_guid(id).unwrap();
    let map = catalog
        .game_map(
            guid(&input.map),
            guid(&input.mode),
            "Escort",
            false,
            &input.team_sizes,
        )
        .unwrap();
    let scene = assets.prepare_custom(map, 0, START_MANUALLY).unwrap();
    let mut room = Room {
        map: scene.map().clone(),
        players: Vec::new(),
        members: IndexMap::new(),
        world: Some(RoomWorld {
            scene: Box::new(scene),
            cards: vec![PlayerCard::default(); 3],
            patrol: PatrolScript::load().unwrap(),
            patrol_generation: 0,
        }),
        debug_control: room::RoomDebugControl::new(FIRST_TICK, Duration::ZERO),
        injection: None,
    };
    reserve_admission(&mut room, 0, 0, 0);
    reserve_admission(&mut room, 1, input.new_team, 0);
    let mut sequence = 0;
    let mut other_sequence = 0;
    start_viewer(&mut room, 0, &mut sequence);
    start_viewer(&mut room, 1, &mut other_sequence);
    room.advance_custom_mode(Duration::ZERO).unwrap();
    let owner = room.players[0].entity;
    let old_body = room
        .with_peer(0, |room, peer, slot| {
            let world = room.world.as_mut().unwrap();
            let viewer = PlayerAppearance {
                entity: owner,
                slot: 0,
                team: 0,
                card: &world.cards[slot],
            };
            let body = pick_body(peer, &mut world.scene, &viewer, guid(&input.hero));
            drain(peer, &mut sequence);
            assert!(world.scene.request_custom_mode_start());
            Ok(body)
        })
        .unwrap();
    let now = Duration::from_millis(32);
    let frame = FIRST_TICK + 2;
    room.advance_custom_mode(now).unwrap();
    room.finish_simulation(frame, now).unwrap();
    queue_presentation(&mut room, 0, frame, now);
    assert!(owned_chunks(room_peer(&room, 0)).is_empty());
    drain(room_peer_mut(&mut room, 0), &mut sequence);
    queue_presentation(&mut room, 0, frame, now);
    assert_eq!(owned_chunks(room_peer(&room, 0)).len(), 1);
    send_without_ack(room_peer_mut(&mut room, 0), &mut sequence, frame);

    assert_eq!(
        room.move_custom_seat(0, input.new_team, Some(input.new_seat), 0, &schemas)
            .unwrap(),
        Some(input.new_seat)
    );
    assert_eq!(room.players[0].info.team, input.new_team);
    assert!(
        room.world
            .as_ref()
            .unwrap()
            .scene
            .simulation()
            .player_body(old_body)
            .is_none()
    );
    let peer = room_peer_mut(&mut room, 0);
    assert!(peer.world.ready().iter().all(|record| {
        let update: &EntityUpdate = record.borrow();
        update.entity != old_body.entity && (update.entity != owner || update.operation.is_none())
    }));
    send_without_ack(peer, &mut sequence, frame);
    resolve_packet(peer, sequence, false, now);
    assert!(peer.egress.has_queued_reliable());
    assert!(
        owned_chunks(peer).is_empty(),
        "old picker delta was discarded on loss"
    );
    send_without_ack(peer, &mut sequence, frame);
    resolve_packet(peer, sequence, true, now);

    send_without_ack(peer, &mut sequence, frame);
    resolve_packet(peer, sequence, false, now);
    let seat = peer
        .world
        .ready()
        .into_iter()
        .find_map(|record| {
            let update: &EntityUpdate = record.borrow();
            match &update.operation {
                Some(crate::world::Operation::Update(components)) if update.entity == owner => {
                    Some(
                        components
                            .iter()
                            .map(|component| component.index)
                            .collect::<Vec<_>>(),
                    )
                }
                _ => None,
            }
        })
        .unwrap();
    assert_eq!(seat, expected.seat_components);
    assert!(peer.world.ready().iter().all(|record| {
        let update: &EntityUpdate = record.borrow();
        update.entity != old_body.entity
    }));
    send_without_ack(peer, &mut sequence, frame);
    resolve_packet(peer, sequence, true, now);
    queue_presentation(&mut room, 0, frame, now);
    let peer = room_peer_mut(&mut room, 0);
    assert!(owned_chunks(peer).is_empty());
    assert!(peer.world.ready().iter().any(|record| {
        let update: &EntityUpdate = record.borrow();
        update.entity == old_body.entity
            && matches!(update.operation, Some(crate::world::Operation::Destroy))
    }));
    send_without_ack(peer, &mut sequence, frame);
    resolve_packet(peer, sequence, true, now);

    queue_presentation(&mut room, 0, frame, now);
    let (span, refresh) = assert_unselected_full(&room, 0, &expected, input.new_team);
    assert!(span > 1, "same owner stream keeps increasing its frame");
    let peer = room_peer_mut(&mut room, 0);
    send_without_ack(peer, &mut sequence, frame);
    resolve_packet(peer, sequence, false, now);
    assert_eq!(owned_chunks(peer), [refresh]);
    send_without_ack(peer, &mut sequence, frame);
    resolve_packet(peer, sequence, true, now);
    queue_presentation(&mut room, 0, frame, now);
    assert!(owned_chunks(room_peer(&room, 0)).is_empty());

    for _ in 0..2 {
        queue_presentation(&mut room, 1, frame, now);
        drain(room_peer_mut(&mut room, 1), &mut other_sequence);
    }
    room.retire_member(0, now.as_secs_f64()).unwrap();
    reserve_admission(&mut room, 2, input.new_team, input.new_seat);
    let mut readmitted_sequence = 0;
    start_viewer_without_controller(&mut room, 2, &mut readmitted_sequence);
    queue_presentation(&mut room, 2, frame, now);
    assert!(owned_chunks(room_peer(&room, 2)).is_empty());
    wait_for_controller(&mut room, 2, &mut readmitted_sequence, frame, now);
    let (span, _) = assert_unselected_full(&room, 2, &expected, input.new_team);
    assert_eq!(span, expected.readmitted_controller_span);
    drain(room_peer_mut(&mut room, 2), &mut readmitted_sequence);
    room.advance_custom_mode(now + Duration::from_millis(16))
        .unwrap();
    assert_eq!(
        room.world.as_ref().unwrap().scene.selected_phase(),
        Some(MatchPhase::Assemble)
    );
    for slot in [1, 2] {
        queue_presentation(&mut room, slot, frame + 1, now);
        assert!(owned_chunks(room_peer(&room, slot)).is_empty());
    }
}

fn reserve_admission(room: &mut Room, slot: usize, team: u8, seat: u8) {
    let mut info = player().pop().unwrap();
    info.team = team;
    room.players.push(Player {
        info,
        entity: player_entity(slot),
        room_slot: Some(seat as i8),
        gone: false,
    });
    room.members
        .insert(slot as u32, RoomMember { slot, peer: None });
    room.admit(slot as u32).unwrap();
}

fn room_peer(room: &Room, slot: usize) -> &Peer {
    room.members
        .get(&(slot as u32))
        .unwrap()
        .peer
        .as_ref()
        .unwrap()
}

fn room_peer_mut(room: &mut Room, slot: usize) -> &mut Peer {
    room.members
        .get_mut(&(slot as u32))
        .unwrap()
        .peer
        .as_mut()
        .unwrap()
}

fn queue_presentation(room: &mut Room, slot: usize, frame: u32, now: Duration) {
    let scene = &room.world.as_ref().unwrap().scene;
    let team = room.players[slot].info.team;
    let peer = room
        .members
        .get_mut(&(slot as u32))
        .unwrap()
        .peer
        .as_mut()
        .unwrap();
    peer.world
        .queue_custom_mode_presentation(scene, frame, team, now)
        .unwrap();
    peer.world.present(scene, frame).unwrap();
}

fn owned_chunks(peer: &Peer) -> Vec<BitWriter> {
    peer.world
        .ready()
        .iter()
        .filter_map(|record| {
            let update: &EntityUpdate = record.borrow();
            if update.entity == peer.world.owner() {
                update.chunk.clone()
            } else {
                None
            }
        })
        .collect()
}

fn assert_unselected_full(
    room: &Room,
    slot: usize,
    expected: &SeatExpected,
    team: u8,
) -> (u32, BitWriter) {
    let [wire]: [BitWriter; 1] = owned_chunks(room_peer(room, slot)).try_into().unwrap();
    let mut read = BitReader::with_range(wire.as_bytes(), 0, wire.bit_len()).unwrap();
    let start = read.w_u32().unwrap();
    assert_eq!(start, expected.refresh_first_frame);
    let span = read.w_var().unwrap();
    assert!(!read.bit().unwrap());
    read.w_var().unwrap(); // Chunk length.
    assert_eq!(read.bits(3).unwrap(), 2);
    let command = read.w_var().unwrap();
    let scene = &room.world.as_ref().unwrap().scene;
    let payload = scene
        .controller()
        .controller_frame(
            command,
            ControllerFrame {
                select_open: expected.hero_selection_open,
                skins: expected.assembling,
                hide_assemble: scene.hide_assemble(),
                send_selection: true,
                objective: scene.hero_select_objective(team),
                ..ControllerFrame::default()
            },
        )
        .unwrap();
    assert_eq!(wire, chunk(&payload, start, span).unwrap());
    (span, wire)
}

fn send_without_ack(peer: &mut Peer, sequence: &mut u32, frame: u32) {
    *sequence += 1;
    peer.world
        .send_frame(frame, Vec::new(), false, None, &mut peer.egress, |_| {
            Ok::<_, io::Error>(*sequence)
        })
        .unwrap();
}

fn resolve_packet(peer: &mut Peer, sequence: u32, arrived: bool, now: Duration) {
    peer.world.acknowledge(
        peer.egress.acknowledge(sequence + 1, u64::from(arrived)),
        now,
    );
}

fn start_viewer(room: &mut Room, slot: usize, sequence: &mut u32) {
    start_viewer_without_controller(room, slot, sequence);
    wait_for_controller(room, slot, sequence, FIRST_TICK, Duration::ZERO);
    drain(room_peer_mut(room, slot), sequence);
}

fn wait_for_controller(
    room: &mut Room,
    slot: usize,
    sequence: &mut u32,
    frame: u32,
    now: Duration,
) {
    // The map's descriptors and the mode phase can require separate ACKs.
    for _ in 0..16 {
        queue_presentation(room, slot, frame, now);
        let peer = room_peer(room, slot);
        if !owned_chunks(peer).is_empty() {
            assert!(peer.world.mode_ready());
            return;
        }
        assert!(
            !peer.world.ready().is_empty(),
            "viewer {slot} has neither the owner controller nor a prerequisite to acknowledge"
        );
        drain(room_peer_mut(room, slot), sequence);
    }
    panic!("viewer {slot} did not receive the owner controller");
}

fn start_viewer_without_controller(room: &mut Room, slot: usize, sequence: &mut u32) {
    let world = room.world.as_ref().unwrap();
    let player = &room.players[slot];
    let viewer = PlayerAppearance {
        entity: player.entity,
        slot: slot as i8,
        team: player.info.team,
        card: &world.cards[slot],
    };
    let peer = room
        .members
        .get_mut(&(slot as u32))
        .unwrap()
        .peer
        .as_mut()
        .unwrap();
    peer.world.start(&world.scene, &viewer, FIRST_TICK).unwrap();
    drain(peer, sequence);
    assert!(peer.world.identity_ready(player.entity));
}

fn drain(peer: &mut Peer, sequence: &mut u32) {
    for _ in 0..96 {
        if peer.world.ready().is_empty() {
            return;
        }
        acknowledge_world_frame(peer, sequence);
    }
    panic!("queued world frames did not drain");
}

fn selection_deltas(peer: &Peer, owner: u32, selection_variable: u32) -> Vec<(u64, BitWriter)> {
    peer.world
        .ready()
        .iter()
        .filter_map(|ready| {
            let update: &EntityUpdate = ready.borrow();
            if update.entity != owner {
                return None;
            }
            let chunk = update.chunk.as_ref()?;
            let mut bits = BitReader::with_range(chunk.as_bytes(), 0, chunk.bit_len()).unwrap();
            if bits.w_u32().unwrap() == 0 {
                return None;
            }
            bits.w_var().unwrap(); // Chunk span.
            assert!(!bits.bit().unwrap());
            bits.w_var().unwrap(); // Chunk length.
            if bits.bits(3).unwrap() != 2 {
                return None;
            }
            bits.w_var().unwrap(); // Owner command frame.
            bits.w_var().unwrap(); // Delta body length.
            if bits.w_u16().unwrap() == 0 {
                return None;
            }
            assert_eq!(bits.bits(2).unwrap(), 0);
            assert_eq!(bits.w_u16().unwrap(), 0);
            if !bits.bit().unwrap() || bits.w_var().unwrap() != selection_variable {
                return None;
            }
            assert_eq!(bits.bits(4).unwrap(), 9);
            assert!(bits.bit().unwrap());
            let kind = bits.bits(16).unwrap();
            let index = if kind == 0 { 0 } else { bits.w_var().unwrap() };
            Some((kind << 48 | u64::from(index), chunk.clone()))
        })
        .collect()
}
