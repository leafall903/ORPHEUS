use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the authorized 104319 Practice Range runtime"]
fn prepared_widow_scheduled_held_ads_motion() {
    let root = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let assets = SceneAssets::load(&root).unwrap();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    let bot = scene
        .simulation()
        .bodies()
        .unwrap()
        .find(|b| b.spawn.team == 1)
        .unwrap()
        .entity;
    let hero = scene.heroes().find_hero("Widowmaker").unwrap().guid;
    let schemas = Arc::new(Schemas::load(root.join("data/game_schemas_174.json")).unwrap());
    let mut state = State::new(Arc::clone(&schemas), PatrolScript::load().unwrap());
    let ticket = state
        .open_match(
            MATCH,
            GameMap::practice_range(),
            player(),
            Some(WorldStart::new(scene, PlayerCard::default())),
            Duration::ZERO,
        )
        .unwrap()
        .remove(0);
    let server = UdpSocket::bind(local()).unwrap();
    let mut client = Client::new(server.local_addr().unwrap(), &ticket);
    let setup = startup::join_observed(
        &mut state,
        &server,
        &mut client,
        &schemas,
        (bot, hero),
        &mut Default::default(),
        |_, _, _| {},
    );
    let owner = state.rooms[&MATCH].members[&ticket.conn]
        .peer
        .as_ref()
        .unwrap()
        .world
        .active_body_id()
        .unwrap();
    let pos = |state: &State| {
        state.rooms[&MATCH]
            .world
            .as_ref()
            .unwrap()
            .scene
            .simulation()
            .player_body(owner)
            .unwrap()
            .mover
            .pose()
            .position
    };
    let mut previous = pos(&state);
    let origin = previous;
    let mut phase = "";
    let mut baseline = previous;
    for elapsed in 1..=240 {
        let (next, buttons, forward) = match elapsed {
            1..=30 => ("hip", 0, true),
            31..=55 => ("release", 0, false),
            56..=155 => ("ads-warm", 2, false),
            156..=185 => ("ads-move", 2, true),
            186..=210 => ("ads-release", 0, false),
            _ => ("hip-again", 0, true),
        };
        if phase != next {
            if !phase.is_empty() {
                eprintln!(
                    "SCHEDULE_PHASE {phase} displacement={:.5}",
                    (previous[0] - baseline[0]).hypot(previous[2] - baseline[2])
                );
            }
            phase = next;
            if matches!(phase, "ads-move" | "hip-again") {
                let scene = &mut state
                    .rooms
                    .get_mut(&MATCH)
                    .unwrap()
                    .world
                    .as_mut()
                    .unwrap()
                    .scene;
                let template = scene.simulation().player_body(owner).unwrap().body_template;
                let mover = scene.player_spawn_mover_at(template, 0, origin, 0).unwrap();
                scene.simulation_mut().player_body_mut(owner).unwrap().mover = mover;
                previous = origin;
            }
            baseline = previous;
        }
        let now = setup.now + Duration::from_micros(u64::from(elapsed) * u64::from(RETAIL_QUANTA));
        let frame = setup.tick + elapsed;
        client.send(ACK, command_batch(frame, 1, 0, buttons, forward));
        startup::receive_request(&mut state, &server, now);
        while state.advance_input(now).unwrap() {}
        let receipts = state.rooms.get_mut(&MATCH).unwrap().members[&ticket.conn]
            .peer
            .as_mut()
            .unwrap()
            .observed_receipts
            .as_mut()
            .unwrap();
        assert!(receipts.drain(..).all(|receipt| receipt.packets.is_empty()));
        let prior = state.clock.frame();
        state.tick(&server, now, 0).unwrap();
        if state.clock.frame() / SEND_EVERY != prior / SEND_EVERY {
            let packet = client.receive();
            assert!(client.window.accept(packet.seq));
            startup::acknowledge(&mut state, &server, &mut client, now);
        }
        previous = pos(&state);
    }
    eprintln!(
        "SCHEDULE_PHASE {phase} displacement={:.5}",
        (previous[0] - baseline[0]).hypot(previous[2] - baseline[2])
    );
}

/// What the owner viewer actually receives about its own body while the room
/// integrates the same motion. Mirrors `prepared_widow_scheduled_held_ads_motion`
/// (same phases, same mover-reset fixture control) and decodes every packet
/// sent to the owner during the phase loop.
struct OwnerRecordProbe {
    phases: Vec<(String, f64)>,
    owner_movement: usize,
    owner_movement_ads: usize,
    owner_movement_hip: usize,
    owner_script_chunks: usize,
    owner_script_chunks_ads: usize,
    other_movement: usize,
    packets: usize,
}

fn run_owner_record_probe() -> OwnerRecordProbe {
    use crate::game_service::tests::harness::world_records;

    let root = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let assets = SceneAssets::load(&root).unwrap();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    let bot = scene
        .simulation()
        .bodies()
        .unwrap()
        .find(|b| b.spawn.team == 1)
        .unwrap()
        .entity;
    let hero = scene.heroes().find_hero("Widowmaker").unwrap().guid;
    let schemas = Arc::new(Schemas::load(root.join("data/game_schemas_174.json")).unwrap());
    let mut state = State::new(Arc::clone(&schemas), PatrolScript::load().unwrap());
    let ticket = state
        .open_match(
            MATCH,
            GameMap::practice_range(),
            player(),
            Some(WorldStart::new(scene, PlayerCard::default())),
            Duration::ZERO,
        )
        .unwrap()
        .remove(0);
    let server = UdpSocket::bind(local()).unwrap();
    let mut client = Client::new(server.local_addr().unwrap(), &ticket);
    let setup = startup::join_observed(
        &mut state,
        &server,
        &mut client,
        &schemas,
        (bot, hero),
        &mut Default::default(),
        |_, _, _| {},
    );
    let owner = state.rooms[&MATCH].members[&ticket.conn]
        .peer
        .as_ref()
        .unwrap()
        .world
        .active_body_id()
        .unwrap();
    let pos = |state: &State| {
        state.rooms[&MATCH]
            .world
            .as_ref()
            .unwrap()
            .scene
            .simulation()
            .player_body(owner)
            .unwrap()
            .mover
            .pose()
            .position
    };
    let mut probe = OwnerRecordProbe {
        phases: Vec::new(),
        owner_movement: 0,
        owner_movement_ads: 0,
        owner_movement_hip: 0,
        owner_script_chunks: 0,
        owner_script_chunks_ads: 0,
        other_movement: 0,
        packets: 0,
    };
    let mut previous = pos(&state);
    let origin = previous;
    let mut phase = "";
    let mut baseline = previous;
    let mut in_ads = false;
    let mut in_hip = false;
    for elapsed in 1..=240 {
        let (next, buttons, forward) = match elapsed {
            1..=30 => ("hip", 0, true),
            31..=55 => ("release", 0, false),
            56..=155 => ("ads-warm", 2, false),
            156..=185 => ("ads-move", 2, true),
            186..=210 => ("ads-release", 0, false),
            _ => ("hip-again", 0, true),
        };
        if phase != next {
            if !phase.is_empty() {
                probe
                    .phases
                    .push((phase.to_string(), end_distance(previous, baseline)));
            }
            phase = next;
            in_ads = next.starts_with("ads");
            in_hip = matches!(next, "hip" | "hip-again");
            if matches!(phase, "ads-move" | "hip-again") {
                let scene = &mut state
                    .rooms
                    .get_mut(&MATCH)
                    .unwrap()
                    .world
                    .as_mut()
                    .unwrap()
                    .scene;
                let template = scene.simulation().player_body(owner).unwrap().body_template;
                let mover = scene.player_spawn_mover_at(template, 0, origin, 0).unwrap();
                scene.simulation_mut().player_body_mut(owner).unwrap().mover = mover;
                previous = origin;
            }
            baseline = previous;
        }
        let now = setup.now + Duration::from_micros(u64::from(elapsed) * u64::from(RETAIL_QUANTA));
        let frame = setup.tick + elapsed;
        client.send(ACK, command_batch(frame, 1, 0, buttons, forward));
        startup::receive_request(&mut state, &server, now);
        while state.advance_input(now).unwrap() {}
        let receipts = state.rooms.get_mut(&MATCH).unwrap().members[&ticket.conn]
            .peer
            .as_mut()
            .unwrap()
            .observed_receipts
            .as_mut()
            .unwrap();
        assert!(receipts.drain(..).all(|receipt| receipt.packets.is_empty()));
        let prior = state.clock.frame();
        state.tick(&server, now, 0).unwrap();
        if state.clock.frame() / SEND_EVERY != prior / SEND_EVERY {
            let packet = client.receive();
            probe.packets += 1;
            for record in world_records(&schemas, &packet) {
                if record.entity == owner.entity {
                    if record.movement {
                        probe.owner_movement += 1;
                        if in_ads {
                            probe.owner_movement_ads += 1;
                        }
                        if in_hip {
                            probe.owner_movement_hip += 1;
                        }
                    }
                    if record.script.is_some() {
                        probe.owner_script_chunks += 1;
                        if in_ads {
                            probe.owner_script_chunks_ads += 1;
                        }
                    }
                } else if record.movement {
                    probe.other_movement += 1;
                }
            }
            assert!(client.window.accept(packet.seq));
            startup::acknowledge(&mut state, &server, &mut client, now);
        }
        previous = pos(&state);
    }
    probe
        .phases
        .push((phase.to_string(), end_distance(previous, baseline)));
    probe
}

fn end_distance(current: [f64; 3], baseline: [f64; 3]) -> f64 {
    f64::hypot(current[0] - baseline[0], current[2] - baseline[2])
}

fn phase_displacement(probe: &OwnerRecordProbe, name: &str) -> f64 {
    probe
        .phases
        .iter()
        .find(|(phase, _)| phase == name)
        .map(|(_, displacement)| *displacement)
        .unwrap_or_default()
}

/// The frame-eligibility contract gate (T-0027, supersedes the preserved T0026
/// diagnostic pair): with runtime eligibility on the actual active states,
/// Widowmaker's authored roots carry only dormant mobility while she walks and
/// holds ADS, so her own body's movement records must reach her viewer in both
/// the hip and the ADS phases (no process lever exists for this build), the ADS
/// state still projects its script chunks, bot records keep the movement
/// channel provably alive, and scheduled travel displacement is unchanged by
/// the reconciliation channel itself.
#[test]
#[ignore = "tier:t3a-runtime: requires the authorized 104319 Practice Range runtime"]
fn prepared_widow_owner_movement_records_flow_when_frame_eligible() {
    let probe = run_owner_record_probe();
    for (phase, displacement) in &probe.phases {
        eprintln!("OWNER_ELIGIBLE phase={phase} displacement={displacement:.5}");
    }
    eprintln!(
        "OWNER_ELIGIBLE packets={} owner_movement={} owner_movement_ads={} owner_movement_hip={} \
         owner_script_chunks={} owner_script_chunks_ads={} other_movement={}",
        probe.packets,
        probe.owner_movement,
        probe.owner_movement_ads,
        probe.owner_movement_hip,
        probe.owner_script_chunks,
        probe.owner_script_chunks_ads,
        probe.other_movement
    );
    assert!(phase_displacement(&probe, "hip") > 0.5);
    assert!(phase_displacement(&probe, "hip-again") > 0.5);
    assert!(phase_displacement(&probe, "ads-move") > 0.2);
    assert!(probe.owner_script_chunks_ads > 0, "ADS state must project");
    assert!(probe.other_movement > 0, "bots must stream movement");
    assert!(
        probe.owner_movement_ads > 0,
        "held ADS with only dormant mobility must reconcile the owner body"
    );
    assert!(
        probe.owner_movement_hip > 0,
        "ordinary projected locomotion must reconcile the owner body"
    );
}
