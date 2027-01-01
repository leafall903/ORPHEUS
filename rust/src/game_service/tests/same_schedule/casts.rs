//! Issue #249. Exercise input, simulation and acknowledged owner packets on
//! the prepared Practice Range. These tests do not exercise client rendering.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Cast {
    created: BTreeMap<u32, u32>,
    retired: BTreeMap<u32, u32>,
    launches: BTreeSet<u32>,
    leased: BTreeSet<u32>,
    bodies: BTreeSet<u32>,
    samples: Vec<Vec<(u32, [f64; 3])>>,
    positions: Vec<[f64; 3]>,
}

impl Cast {
    fn all_retired(&self, count: usize) {
        assert_eq!(self.bodies.len(), count);
        assert_eq!(self.created.len(), count);
        for (id, born) in &self.created {
            assert!(
                self.retired.get(id).is_some_and(|end| end > born),
                "unretired create {id:x}"
            );
        }
        assert!(self.samples.last().unwrap().is_empty());
    }

    fn single_prediction(&self) {
        self.all_retired(1);
        let id = *self.created.keys().next().unwrap();
        assert!(
            self.leased.contains(&id),
            "create {id:x} outside owner's lease {:x?}",
            self.leased
        );
        assert!(self.launches.is_empty(), "owner got a second launch");
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sequence {
    Press,
    Confirm,
    RoundTrip,
    RetryAndRecast,
}

fn cast(name: &str, key: u32, pitch: i16, ticks: u32, sequence: Sequence) -> Cast {
    let recast = sequence == Sequence::RetryAndRecast;
    let confirm = matches!(sequence, Sequence::Confirm | Sequence::RoundTrip);
    let yaw = -18432;
    let mut result = Cast::default();
    let root = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").expect("prepared runtime"));
    let assets = SceneAssets::load(&root).unwrap();

    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    scene.clear_scripted_bots_for_test();
    let bot = scene.simulation().bodies().unwrap().next().unwrap().entity;
    let hero = scene.heroes().find_hero(name).unwrap().guid;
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

    // Keep indices aligned with command ticks.
    result.samples.push(Vec::new());
    result.positions.push([0.; 3]);
    for elapsed in 1..=ticks {
        let now = setup.now + Duration::from_micros(u64::from(elapsed) * u64::from(RETAIL_QUANTA));
        let frame = setup.tick + elapsed;
        if (elapsed == 74 && key == 32) || (elapsed == 210 && recast) {
            let rt = state
                .rooms
                .get_mut(&MATCH)
                .unwrap()
                .world
                .as_mut()
                .unwrap()
                .scene
                .simulation_mut()
                .player_body_mut(owner)
                .unwrap()
                .runtime
                .as_mut()
                .unwrap();

            if recast {
                assert!(rt.reset_all_cooldowns().unwrap() > 0);
            } else {
                rt.set_ult_charge_percent(100.0).unwrap();
            }
        }
        let buttons = if (85..90).contains(&elapsed)
            || (recast && ((165..170).contains(&elapsed) || (220..225).contains(&elapsed)))
        {
            key
        } else if confirm && (149..157).contains(&elapsed) {
            1
        } else if sequence == Sequence::RoundTrip && matches!(elapsed, 310 | 430) {
            4
        } else {
            0
        };
        client.send(
            ACK,
            command_batch_with_pitch(frame, 1, yaw, pitch, buttons, false),
        );
        startup::receive_request(&mut state, &server, now);
        while state.advance_input(now).unwrap() {}
        let peer = state.rooms.get_mut(&MATCH).unwrap().members[&ticket.conn]
            .peer
            .as_mut()
            .unwrap();
        assert!(
            peer.observed_receipts
                .as_mut()
                .unwrap()
                .drain(..)
                .all(|r| r.packets.is_empty())
        );
        let previous = state.clock.frame();
        state.tick(&server, now, 0).unwrap();

        // owner runtime stays alive and diagnostic-free after every tick
        let sim = state.rooms[&MATCH]
            .world
            .as_ref()
            .unwrap()
            .scene
            .simulation();
        let player = sim.player_body(owner).expect("owner body lost");

        assert!(player.alive());
        let rt = player.runtime.as_ref().expect("owner runtime stopped");
        let snapshot = rt.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{name} at {elapsed}: {:?}",
            snapshot.diagnostics
        );
        let pets = sim.debug_pets();
        let mut live = Vec::new();
        // The room has a single player and no bots. Include pets whose
        // replicated owner is the controller instead of the active body.
        for pet in &pets {
            assert!(pet.position.iter().all(|x| x.is_finite()));
            if result.bodies.insert(pet.entity) {
                if let Some(leases) = rt.projectile_leases() {
                    let shot_frame =
                        u32::try_from(snapshot.now_ms * 1000 / u64::from(RETAIL_QUANTA)).unwrap();
                    if let Some(wire) = leases.entity(pet.definition, shot_frame, 0) {
                        result.leased.insert(wire);
                    }
                }
            }
            live.push((pet.entity, pet.position));
        }
        result.samples.push(live);
        result.positions.push(player.mover.pose().position);
        if state.clock.frame() / SEND_EVERY == previous / SEND_EVERY {
            continue;
        }
        let packet = client.receive();
        assert!(client.window.accept(packet.seq));
        for record in world_records(&schemas, &packet) {
            if elapsed < 80 {
                continue;
            }
            if record.definition.is_some() {
                result.created.entry(record.entity).or_insert(elapsed);
            }
            if record.operation == Some(3) {
                result.retired.entry(record.entity).or_insert(elapsed);
            }
            result.launches.extend(record.launched_projectiles);
        }
        startup::acknowledge(&mut state, &server, &mut client, now);
    }
    result
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

#[test]
#[ignore = "tier:t3a-runtime: requires the local 104319 Practice Range runtime"]
fn prepared_dynamite_uses_one_prediction_and_expires_above_ground() {
    let trace = cast("Ashe", 16, 4800, 325, Sequence::Press);
    trace.single_prediction();
    let floor = trace.positions[80][1];
    for (tick, live) in trace.samples.iter().enumerate().take(220).skip(110) {
        assert_eq!(live.len(), 1);
        assert!(
            live[0].1[1] >= floor - 0.01,
            "fell below ground at {tick}: {live:?}"
        );
    }
    assert!(distance(trace.samples[190][0].1, trace.samples[210][0].1) < 0.01);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the local 104319 Practice Range runtime"]
fn prepared_blizzard_has_one_owner_prediction_through_retirement() {
    let trace = cast("Mei", 32, 4800, 510, Sequence::Press);
    trace.single_prediction();
    for live in &trace.samples[130..410] {
        assert_eq!(live.len(), 1);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the local 104319 Practice Range runtime"]
fn prepared_sentry_stays_at_first_terrain_contact() {
    let trace = cast("Symmetra", 8, 4800, 380, Sequence::Press);
    assert_eq!(trace.bodies.len(), 1);
    assert_eq!(trace.created.len(), 1);
    let id = trace.created.keys().next().unwrap();
    assert!(trace.launches.contains(id));
    assert!(!trace.retired.contains_key(id));
    let anchor = trace.samples[130][0].1;
    assert!(distance(anchor, trace.positions[80]) > 2.);
    for live in &trace.samples[130..] {
        assert_eq!(live.len(), 1);
        assert!(distance(anchor, live[0].1) < 0.01);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the local 104319 Practice Range runtime"]
fn prepared_teleporter_places_two_pads_and_interacts_in_both_directions() {
    let trace = cast("Symmetra", 16, 1300, 470, Sequence::RoundTrip);
    assert_eq!(trace.created.len(), 2);
    assert_eq!(trace.bodies.len(), 2);
    for live in &trace.samples[160..] {
        assert_eq!(live.len(), 2);
    }
    let start = trace.positions[300];
    let end = trace.positions[360];
    assert!(distance(start, end) > 3.);
    for point in [start, end] {
        assert!(
            trace.samples[300]
                .iter()
                .any(|(_, p)| distance(*p, point) < 0.2)
        );
    }
    assert!(distance(start, trace.positions[460]) < 0.2);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the local 104319 Practice Range runtime"]
fn prepared_shadow_step_reaches_confirmed_marker_and_cleans_up() {
    let trace = cast("Reaper", 16, 1300, 370, Sequence::Confirm);
    trace.all_retired(1);
    let marker = trace.samples[170][0].1;
    assert!(distance(marker, trace.positions[170]) > 3.);
    assert!(distance(marker, trace.positions[290]) < 0.1);
    assert!(distance(marker, trace.positions[365]) < 0.1);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the local 104319 Practice Range runtime"]
fn prepared_ice_wall_keeps_five_columns_until_authored_expiry() {
    let trace = cast("Mei", 16, 1300, 510, Sequence::Confirm);
    trace.all_retired(5);
    let wall = &trace.samples[170];
    assert_eq!(wall.len(), 5);
    for (index, (_, p)) in wall.iter().enumerate() {
        for (_, other) in &wall[..index] {
            assert!(distance(*p, *other) > 1.);
        }
    }
    for live in &trace.samples[170..450] {
        assert_eq!(live, wall);
    }
    let lifetime = 5_000_000 / RETAIL_QUANTA;
    for (id, start) in trace.created {
        assert!(trace.retired[&id].abs_diff(start + lifetime) <= SEND_EVERY);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the local 104319 Practice Range runtime"]
fn prepared_projector_recast_after_cooldown_reset_replaces_live_dome() {
    let trace = cast("Winston", 16, 4800, 820, Sequence::RetryAndRecast);
    trace.all_retired(2);
    assert!(trace.samples.iter().all(|live| live.len() <= 1));
    let first = trace.samples[100][0].0;
    let second = trace.samples[240][0].0;
    assert_ne!(first, second);
    assert_eq!(trace.samples[200][0].0, first);
    assert!(trace.retired[&first] <= trace.created[&second]);
    assert_eq!(trace.samples[690][0].0, second);
}
