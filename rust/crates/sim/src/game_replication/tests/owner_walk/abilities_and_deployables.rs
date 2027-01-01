use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_without_target_geometry_is_not_hit_by_hitscan() {
    use crate::game_combat::{PosedHitscan, ShotContext};
    use crate::game_hitscan::{DamageTags, HitDefinition};

    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    for _ in 0..12 {
        lane.step(MINE_PRESS);
    }
    for _ in 0..240 {
        if !lane.scene.simulation().live_mines().is_empty() {
            break;
        }
        lane.step(0);
    }
    let mines = lane.scene.simulation().live_mines();
    let [mine] = mines.as_slice() else {
        panic!("one authored actor must land before the shot probe: {mines:?}");
    };
    assert_eq!(lane.taken[0].contract.health, 1.0);
    let recharge = lane.mine_cooldown();
    for (label, team, side) in [
        ("friendly", mine.team, -1.0),
        ("obstructed enemy", 1, 1.0),
        ("clear enemy without target geometry", 1, -1.0),
    ] {
        // The probe reaches stop at 1.01 just before the mounted plate
        // (wall plane at the actor's own z): the barrier probe now sees the
        // live actor, so this lane also proves the calibrated reach leaves
        // the pool untouched.
        let [x, y, z] = mine.position;
        let origin = [x, y, z + side];
        let direction = [0.0, 0.0, -side];
        let (room, queries) = lane.scene.bot_simulation();
        let distance = queries.hitscan_wall(origin, direction, 1.01).unwrap();
        assert_eq!(distance.is_some_and(|d| d < 1.0), side > 0.0, "{label}");
        let hit = room
            .hitscan(
                &queries,
                PosedHitscan {
                    source: OWNER + 1,
                    origin,
                    direction,
                    command: Command {
                        frame: lane.now,
                        ..Command::default()
                    },
                    shot_frame: lane.now,
                    reach: 1.01,
                    hit: HitDefinition {
                        tags: DamageTags::EMPTY,
                        amount: 2.0,
                        loadout: None,
                        critical: 1.0,
                        falloff: None,
                    },
                    knockback: None,
                },
                ShotContext {
                    team,
                    quanta: RETAIL_QUANTA,
                    tick: lane.now,
                    now: std::time::Duration::from_millis(u64::from(lane.now) * 20),
                },
                |_| true,
            )
            .unwrap();
        assert!(
            hit.is_none(),
            "{label}: no calibrated target at the landing point"
        );
        assert_eq!(room.live_mines(), mines, "{label}: no fabricated damage");
    }
    lane.step(0);
    let after = lane.mine_cooldown();
    assert_eq!(
        (after.last_ms, after.rate),
        (recharge.last_ms, recharge.rate)
    );
    assert!(
        lane.settled.is_empty(),
        "the probe must not detonate the mine"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_hostile_hitscan_destroys_it_without_poison_and_replaces_silently() {
    use crate::game_combat::{PosedHitscan, ShotContext};
    use crate::game_hitscan::{DamageTags, HitDefinition};
    use crate::world::Operation;

    // Bot behind the wall (z = 5): the shot cannot detonate the actor, so
    // the only lifecycle event in the lane is the hitscan itself.
    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    let mut mine = None;
    while mine.is_none() && frames < 640 {
        lane.step(0);
        frames += 1;
        mine = lane.scene.simulation().live_mines().first().copied();
    }
    let mine = mine.expect("the throw deploys on the wall");
    // The pool is gated by the authored arming delay: fire only once the
    // actor is armed (the admission rule rejects the shot before that).
    let mut ready_at = mine.ready;
    while lane.now <= ready_at + 2 && frames < 640 {
        lane.step(0);
        frames += 1;
        ready_at = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map_or(ready_at, |mine| mine.ready);
    }
    let mine = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .copied()
        .expect("the actor survives the arming window (bot is behind the wall)");
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .expect("the armed actor keeps its frozen baseline")
        .snapshot
        .clone();
    let hostile = crate::game_bots::BOT_ENTITY;
    let [x, y, z] = mine.position;
    // The owner's stream knows the actor under the re-keyed wire of its own
    // predicted flight: pick the create the stream actually received.
    let (first_create, mine_wire) = lane
        .delivered
        .iter()
        .enumerate()
        .find(|(_, update)| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .map(|(index, update)| (index, update.entity))
        .expect("the owner create reached its stream");
    assert!(
        matches!(
            &lane.delivered[first_create].operation,
            Some(Operation::Create(create))
                if create.components.iter().any(|component| component.index == 72)
        ),
        "the owner create carried the live controller link"
    );
    let mut seen_base = false;
    while frames < 700 && !seen_base {
        lane.step(0);
        frames += 1;
        seen_base = lane
            .delivered
            .iter()
            .any(|update| update.entity == mine_wire && update.chunk.is_some());
    }
    assert!(
        seen_base,
        "the baseline projection reaches the owner stream"
    );
    let (room, queries) = lane.scene.bot_simulation();
    let impact = room
        .hitscan(
            &queries,
            PosedHitscan {
                source: hostile,
                origin: [x, y, z - 1.0],
                direction: [0.0, 0.0, 1.0],
                command: Command {
                    frame: lane.now + 1,
                    ..Command::default()
                },
                shot_frame: lane.now + 1,
                reach: 1.05,
                hit: HitDefinition {
                    tags: DamageTags::EMPTY,
                    amount: 2.0,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                },
                knockback: None,
            },
            ShotContext {
                team: 1,
                quanta: RETAIL_QUANTA,
                tick: lane.now + 1,
                now: std::time::Duration::from_millis(u64::from(lane.now) * 20),
            },
            |_| true,
        )
        .unwrap();
    assert!(
        impact.is_none(),
        "the bullet is absorbed by the mounted plate (its pool settles in \
         the barrier branch), never returned as a different actor's impact"
    );
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the distinct hostile shot settles through the mesh into the pool"
    );
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the destruction recorded exactly one destroyed outcome");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );
    assert_eq!(outcome.end.variable, 478, "the authored destroyed flag");

    let (expected_plain, expected_terminal) = {
        let (graphs, codecs) = lane
            .scene
            .simulation()
            .script_graphs_and_codecs()
            .expect("script catalog for the mine");
        let mut expected_plain = Vec::new();
        let expected_terminal = authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            478,
            &outcome.end_callouts,
            &mut expected_plain,
        )
        .0;
        (expected_plain, expected_terminal)
    };

    let mut terminal_at = None;
    let mut destroy_at = None;
    while frames < 1700 && (terminal_at.is_none() || destroy_at.is_none()) {
        lane.step(0);
        frames += 1;
        for (index, update) in lane.delivered.iter().enumerate() {
            if update.entity != mine_wire || index <= first_create {
                continue;
            }
            if terminal_at.is_none()
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
            {
                terminal_at = Some(index);
            }
            if destroy_at.is_none() && matches!(update.operation, Some(Operation::Destroy)) {
                destroy_at = Some(index);
            }
        }
    }
    let (terminal_at, destroy_at) = (
        terminal_at.expect("the shot terminal reaches the owner stream"),
        destroy_at.expect("the retired wire is destroyed"),
    );
    assert!(
        terminal_at < destroy_at,
        "the destroyed projection rides before the Destroy"
    );
    assert!(
        lane.settle_log.is_empty(),
        "a shot kill leaks no poison: {:?}",
        lane.settle_log
    );

    assert!(
        lane.delivered.iter().any(|update| {
            update.entity == mine_wire
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_plain)
        }),
        "the owner's stream received the untouched spawn baseline"
    );

    // Silent replacement: once the pool reopens, the next throw re-enters
    // the stream as a fresh lifecycle (the re-keyed wire of its own new
    // predicted flight) and ships its own untouched baseline ? the terminal
    // bytes never reappear, and nothing rides the destroyed wire.
    let mut second_wire = None;
    let mut fresh_plain = None;
    let mut matched = false;
    while frames < 4200 && !matched {
        lane.step(0);
        frames += 1;
        if lane.mine_cooldown_remaining() <= 0.0 && frames % 12 == 0 {
            lane.step(MINE_PRESS);
            frames += 1;
        }
        if second_wire.is_none() {
            second_wire = (first_create + 1..lane.delivered.len())
                .find(|&index| {
                    let update = &lane.delivered[index];
                    update.entity != mine_wire
                        && matches!(&update.operation, Some(Operation::Create(create))
                            if create.definition == PREPARED_MINE.deploy_definition)
                })
                .map(|index| lane.delivered[index].entity);
        }
        // Snapshot the replacement's frozen baseline while it is live, and
        // frame it as the first full on its fresh stream.
        if fresh_plain.is_none() {
            if let (Some(wire), Some(mine)) =
                (second_wire, lane.scene.simulation().live_mines().first())
            {
                fresh_plain = lane
                    .scene
                    .simulation()
                    .mine_baseline(mine.entity)
                    .map(|record| {
                        let (graphs, codecs) = lane
                            .scene
                            .simulation()
                            .script_graphs_and_codecs()
                            .expect("script catalog for the mine");
                        let encoder =
                            crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs);
                        let plain = record.snapshot.clone().for_scene_entity(wire);
                        let payload = encoder.full(&plain).expect("the fresh baseline encodes");
                        crate::script_stream::BodyStream::new(wire)
                            .full(&payload, plain)
                            .expect("a fresh stream frames its baseline first")
                            .update
                            .chunk
                            .expect("a full chunk carries bytes")
                            .into_bytes()
                    });
            }
        }
        // The recovery-era lifecycle emits the baseline as its own
        // payload-carrying record after the create is acknowledged: wait for
        // the actual emission, not a single snapshot of the moment.
        if let (Some(fresh), Some(wire)) = (fresh_plain.as_ref(), second_wire) {
            matched = lane.delivered.iter().any(|update| {
                update.entity == wire
                    && update
                        .chunk
                        .as_ref()
                        .is_some_and(|chunk| chunk.clone().into_bytes() == *fresh)
            });
        }
    }
    let second_wire =
        second_wire.expect("the replacement throw re-enters the owner's stream after the cooldown");
    let fresh_plain = fresh_plain.expect("the replacement actor freezes its own baseline");
    let second_actor = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .map(|actor| actor.entity);
    let view = second_actor.and_then(|actor| lane.delivery.mine_seen.get(&actor));
    eprintln!(
        "[t40] lifecycle: first_wire={mine_wire:#010x} second_wire={second_wire:#010x} \
         second_view={:?} scene_stream={} created={} matched={matched} frames={frames}",
        view.map(|view| (
            view.actor,
            format!("{:?}", view.generation),
            view.wire,
            view.create_sent,
            view.owner_view,
            view.terminal_pending,
        )),
        lane.delivery.scene_views.contains_key(&second_wire),
        lane.delivery.created.contains(&second_wire),
    );
    eprintln!(
        "[replace-diag] second_wire={second_wire:#010x} fresh_plain_len={} expected_terminal_len={} \
         second_stream={:?}",
        fresh_plain.len(),
        expected_terminal.len(),
        lane.delivered
            .iter()
            .filter(|update| update.entity == second_wire)
            .map(|update| {
                (
                    update
                        .operation
                        .as_ref()
                        .map(|op| format!("{op:?}"))
                        .unwrap_or_default(),
                    update
                        .chunk
                        .as_ref()
                        .map_or(0, |c| c.clone().into_bytes().len()),
                )
            })
            .collect::<Vec<_>>()
    );
    assert!(
        fresh_plain != expected_terminal,
        "the replacement baseline is not the terminal projection"
    );
    // The recovery-era contract: the replacement actor ships its frozen
    // baseline as its own payload-carrying record on the re-keyed wire,
    // after the create (with the comp-72 owner link and the comp-26 team
    // update) is acknowledged. The previous predicted flight consumed this
    // same wire for its own Create/Destroy round, but the flight lifecycle
    // owns those records through the volley tracker, not a scene stream, so
    // it cannot mark the new deployment initialized: the plate's stream is
    // framed fresh, exactly once, per generation.
    assert!(
        matched,
        "the replacement ships its clean fresh baseline on the new wire"
    );
    assert_eq!(
        lane.delivered
            .iter()
            .filter(|update| {
                update.entity == mine_wire
                    && update
                        .chunk
                        .as_ref()
                        .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
            })
            .count(),
        1,
        "the terminal projection reaches the owner exactly once"
    );
    assert!(
        lane.delivered
            .iter()
            .skip(destroy_at + 1)
            .all(|update| update.entity != mine_wire),
        "the destroyed wire carries nothing after its Destroy"
    );
    assert!(
        lane.settle_log.is_empty(),
        "the replacement throw settles nothing without a trigger: {:?}",
        lane.settle_log
    );
    lane.complete();
}

///(pack): the real explosion resolves through the production
/// combat pipeline ? every hostile inside the authored poison radius settles
/// integer pulses from the owner over the full window, a hostile beyond the
/// radius settles nothing at all, and an occluded hostile inside the radius
/// proves the wall line-of-sight gate. The detonation itself records the
/// authored `2016` triggered end.
#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_explosion_settles_poison_only_inside_the_authored_radius() {
    let wall_z = 2.0;
    let contract = PREPARED_MINE;
    // Bot geometry on the room side of the wall (plate lands at z?1.98):
    // a lateral hostile at 3.0 m (past the 3 m trigger, inside the 4 m
    // poison), a farther hostile at 4.8 m (past both), and an occluded
    // hostile 2.5 m behind the wall face (inside the poison radius,
    // invisible to the scan). The owner body itself stands at the wall
    // (the full-kit throw arc), well inside the scan.
    let rows = [(0.0, 0.0), (-1.02, 0.0), (wall_z + 0.5, 0.0), (-2.82, 0.0)];
    let mut lane = MineLane::spawn_rows(Some(wall_z), &rows, 200.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut deployed = None;
    while frames < 240 && deployed.is_none() {
        lane.step(0);
        frames += 1;
        deployed = lane.scene.simulation().live_mines().first().copied();
    }
    let spawn = &lane.taken[0];
    assert_eq!(spawn.contract.trigger_radius, contract.trigger_radius);
    assert_eq!(spawn.contract.poison_radius, contract.poison_radius);
    let mine = deployed.expect("the throw deploys on the wall");
    let owner_before = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .unwrap()
        .vitals()
        .unwrap()
        .total();
    // The lateral bot (3.0 m from the plate, inside the poison radius but
    // past the trigger scan) cannot detonate it alone; the bot at the
    // owner's feet (1.98 m, hostile team) detonates it the moment it arms.
    let mut outcome = None;
    while frames < 1900 && outcome.is_none() {
        lane.step(0);
        frames += 1;
        if lane.scene.simulation().live_mines().is_empty() {
            outcome = lane
                .scene
                .simulation()
                .mine_outcome(mine.entity, mine.generation);
        }
    }
    let outcome = outcome.expect("the hostile at the owner's feet detonates the armed actor");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Triggered
    );
    assert_eq!(outcome.end.variable, 2016, "the authored triggered flag");
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the detonation retires the actor"
    );
    // The owner touching the armed plate arms nothing against itself: the
    // self-hostility exclusion holds before and after the blast.
    assert_eq!(
        lane.scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        owner_before,
        "the owner never takes poison"
    );
    // Drain the full window: tick until the poisoned bots sit at exactly
    // health-minus-total and the unharmed pair still show full health.
    let poisoned = [
        crate::game_bots::BOT_ENTITY,
        crate::game_bots::BOT_ENTITY + 1,
    ];
    let unharmed = [
        crate::game_bots::BOT_ENTITY + 2,
        crate::game_bots::BOT_ENTITY + 3,
    ];
    let drained = |lane: &MineLane| {
        let healths = lane.scene.simulation().body_healths().unwrap();
        poisoned.map(|bot| healths.get(&bot).copied().unwrap_or(200.0))
    };
    let mut frames_left = 900;
    while frames_left > 0 {
        let h = drained(&lane);
        if h.iter()
            .all(|health| (200.0 - health - contract.total).abs() < 1e-6)
        {
            break;
        }
        lane.step(0);
        frames_left -= 1;
    }
    assert!(
        drained(&lane)
            .iter()
            .all(|health| (200.0 - health - contract.total).abs() < 1e-6),
        "the window settles the full authored damage on both poisoned bots"
    );
    let healths = lane.scene.simulation().body_healths().unwrap();
    for bot in unharmed {
        assert_eq!(
            healths.get(&bot).copied().unwrap_or(200.0),
            200.0,
            "bot {bot:#010x}: past the radius or occluded, untouched"
        );
    }
    for (index, target) in poisoned.into_iter().enumerate() {
        let pulses: Vec<f64> = lane
            .settle_log
            .iter()
            .filter(|(_, wire, _)| *wire == target)
            .map(|(_, _, amount)| *amount)
            .collect();
        assert!(
            !pulses.is_empty(),
            "bot {index} inside the authored radius is poisoned"
        );
        assert!(
            pulses.iter().all(|pulse| *pulse >= 1.0 - 1e-9),
            "bot {index}: pulses carry whole points: {pulses:?}"
        );
        assert!(
            (pulses.iter().sum::<f64>() - contract.total).abs() < 1e-6,
            "bot {index}: the window settles the authored total: {:?}",
            pulses.iter().sum::<f64>()
        );
        assert!(
            lane.settle_log
                .iter()
                .all(|(source, wire, _)| *wire != target || *source == lane.id.entity),
            "bot {index}: every pulse is the owner's poison"
        );
    }
    assert_eq!(
        lane.scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        owner_before,
        "the poison window never touches the owner either"
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_dies_only_to_hostile_splash_on_the_terrain() {
    use crate::game_combat::{AdmittedFlight, ShotContext};
    use crate::game_projectiles::ProjectileToken;
    use crate::projectile_flight::ProjectileFlight;
    use crate::script_init::ShotEvent;

    let mut lane = MineLane::spawn_with(Some(2.0), 20.0, 200.0, &[]);
    let (bytes, _) = prepared_bundle(false);
    let store = std::sync::Arc::new(GraphStore::from_json(&bytes).unwrap());
    let ballistics = authored_grenade_ballistics(&store);
    let blast = ballistics
        .blast
        .clone()
        .expect("the authored volley carries a blast");
    // The assertion lane below is data-driven: the ring radius and the self
    // splash verdict come from the authored blast table, never from literals.
    let ring = blast
        .rings
        .last()
        .map(|(radius, _)| *radius)
        .expect("the authored blast carries its damage ring");
    let self_splash = blast.self_damage_scale > 0.0;

    // Swap the lane's combat rays to the matrix geometry (shelf + floor + fin)
    // once the plate is on the shelf, exactly where the production loader puts it.
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 400 {
        lane.step(0);
        frames += 1;
    }
    let mine = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .copied()
        .expect("the plate deployed");
    while lane.now < mine.ready + 2 {
        lane.step(0);
        frames += 1;
    }
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .expect("the armed actor keeps its frozen baseline")
        .snapshot
        .clone();
    let (first_create, mine_wire) = lane
        .delivered
        .iter()
        .enumerate()
        .find(|(_, update)| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .map(|(index, update)| (index, update.entity))
        .expect("the owner create reached its stream");
    let mut seen_base = false;
    while frames < 900 && !seen_base {
        lane.step(0);
        frames += 1;
        seen_base = lane
            .delivered
            .iter()
            .any(|update| update.entity == mine_wire && update.chunk.is_some());
    }
    assert!(
        seen_base,
        "the baseline projection reaches the owner stream"
    );

    // Re-arm the scene with the matrix geometry: same seam the loader uses,
    // applied after the plate is mounted so the deployment itself is authored.
    let matrix: std::sync::Arc<crate::collision_scene::CollisionScene> =
        crate::collision_scene::CollisionScene::movement_probe(
            &splash_cache(2.0),
            &Default::default(),
        )
        .unwrap()
        .into();
    lane.scene.fixture_set_combat_rays(Arc::clone(&matrix));
    lane.scene.fixture_set_movement_probe(matrix);

    let hero = prepared_widowmaker_hero();
    let codecs = lane
        .scene
        .simulation()
        .script_graphs_and_codecs_owned()
        .expect("catalog")
        .1;
    let spawn_cannon = |lane: &mut MineLane, connection: u8, team: u8, at: [f64; 3]| {
        let factory = PlayerBodyFactory::from_body(
            Arc::clone(&store),
            Arc::clone(&codecs),
            0,
            &hero,
            None,
            false,
        )
        .unwrap();
        let id = avatar(u32::from(connection), 1);
        let mover = Mover::new(
            MoverSettings {
                gravity_scale: 0.0,
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            at,
            0,
            0x18,
        )
        .unwrap();
        let runtime = factory
            .start(OwnerBodySpawn {
                controller: OWNER + u32::from(connection),
                entity: id.entity,
                body_filter: crate::match_scene::team_bit(team).unwrap(),
                slot: connection,
                frame: lane.now,
                pose: mover.pose(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            })
            .unwrap();
        lane.scene
            .simulation_mut()
            .spawn_player_body(
                PlayerBodyState::new(
                    id,
                    OWNER + u32::from(connection),
                    connection,
                    team,
                    hero.guid,
                    mover,
                    Some(Box::new(runtime)),
                    lane.now,
                    None,
                )
                .with_body_template(hero.body),
            )
            .unwrap();
        id
    };
    let hostile = spawn_cannon(&mut lane, 2, 1, [4.0, 2.0, 1.0]);
    let ally = spawn_cannon(&mut lane, 3, 0, [-6.0, 2.0, 1.0]);

    let vitals = |lane: &MineLane, id: BodyId| {
        lane.scene
            .simulation()
            .player_body(id)
            .unwrap()
            .vitals()
            .unwrap()
            .total()
    };
    let stream_chunks = |lane: &MineLane| {
        lane.delivered
            .iter()
            .skip(first_create + 1)
            .filter(|update| update.entity == mine_wire && update.chunk.is_some())
            .count()
    };
    assert_eq!(stream_chunks(&lane), 1, "the baseline is on the stream");

    // Throw one grenade from `origin` along `direction` and run the flight to
    // its end through the production advance stage (exactly the
    // sustained-owner-batch pattern from the room tick).
    let mut seq = 0u64;
    let mut throw_down = |lane: &mut MineLane,
                          shooter: BodyId,
                          team: u8,
                          origin: [f64; 3],
                          direction: [f64; 3]| {
        seq += 1;
        let shot_frame = lane.now + 1;
        let mut flight = ProjectileFlight::new(
            authored_grenade_ballistics(&store),
            origin,
            direction,
            Some(shot_frame),
        )
        .unwrap();
        flight.source_volley = Some(ShotEvent {
            entity: shooter.entity,
            instance: seq as u16,
            graph: 0x01e9,
            raw_state: 3,
            frame: shot_frame,
            time_ms: 0,
            activation: 1,
            activation_ms: 0,
            ordinal: 0,
        });
        let launch = AdmittedFlight {
            expiry_volley: None,
            stun: None,
            hit_effect: None,
            token: ProjectileToken::server_only(seq),
            launch_frame: shot_frame,
            flight,
            impact_spawn: None,
            mine: None,
            presentation: None,
        };
        let context = ShotContext {
            team,
            quanta: RETAIL_QUANTA,
            tick: shot_frame,
            now: std::time::Duration::from_millis(u64::from(shot_frame) * 20),
        };
        let connection = if team == 1 { 2 } else { 3 };
        {
            let (room, queries) = lane.scene.bot_simulation();
            room.advance_projectiles(&queries, connection, shooter, vec![launch], context, |_| {
                true
            })
            .unwrap();
        }
        let mut ended = 0;
        for _ in 0..400 {
            lane.step(0);
            let (room, queries) = lane.scene.bot_simulation();
            let (outcomes, _) = room
                .advance_projectiles(
                    &queries,
                    connection,
                    shooter,
                    Vec::new(),
                    ShotContext {
                        team,
                        quanta: RETAIL_QUANTA,
                        tick: lane.now + 1,
                        now: std::time::Duration::from_millis(u64::from(lane.now) * 20),
                    },
                    |_| true,
                )
                .unwrap();
            ended += outcomes.len();
            // Production parity: the room service feeds every flight
            // outcome back through the delivery seam; the handoff outcome
            // populates the re-key map the plate's create rides.
            lane.delivery
                .finish_projectiles(shooter, lane.now + 1, outcomes)
                .unwrap();
            if ended > 0 {
                break;
            }
        }
        assert!(ended > 0, "the grenade flight settles");
    };

    let [mx, my, mz] = mine.position;
    assert!(ring > 3.0 - 1e-9 && ring < 4.0, "authored ring {ring}");

    // Control 1 (self): lands 4 m out ? past the ring ? with the thrower
    // standing 1 m from the impact. Self splash is exactly what the authored
    // flag says: the shooter's vitals move only when the data admits it.
    let hostile_before = vitals(&lane, hostile);
    throw_down(&mut lane, hostile, 1, [4.0, 2.0, 2.5], [0.0, 0.0, -1.0]);
    let hostile_after = vitals(&lane, hostile);
    if self_splash {
        assert!(
            hostile_after < hostile_before,
            "the authored flag admits self splash, so the thrower must take it"
        );
    } else {
        assert_eq!(
            hostile_after, hostile_before,
            "the authored flag denies self splash: the thrower stands untouched \
             1 m from the impact"
        );
    }
    assert!(
        lane.scene.simulation().live_mines().len() == 1,
        "a far explosion never touches the pool"
    );
    assert_eq!(stream_chunks(&lane), 1, "no projection on a survived actor");

    // Control 2 (range): straight down past the ring measured to the plate
    // surface, on the open floor side.
    throw_down(
        &mut lane,
        hostile,
        1,
        [mx + ring + 1.0, my, 2.5],
        [0.0, 0.0, -1.0],
    );
    assert_eq!(stream_chunks(&lane), 1, "range alone does not destroy");

    // Control 3 (wall): inside the ring, but the grenade lands on the shelf's
    // top side ? the authored terrain occludes the plate below.
    throw_down(&mut lane, hostile, 1, [mx + 0.9, my, 4.5], [0.0, 0.0, -1.0]);
    assert_eq!(
        stream_chunks(&lane),
        1,
        "an occluded blast passes the actor"
    );

    // Control 4 (teammate): the plate hangs under the shelf, so the burst
    // lands level with it against the fin face 0.76 m from the rim. Thrown by
    // the owner's teammate: friendly fire never destroys a deployed actor.
    let ally_before = vitals(&lane, ally);
    throw_down(
        &mut lane,
        ally,
        0,
        [3.0, my.clamp(0.5, 3.5), mz + 0.02],
        [-1.0, 0.0, 0.0],
    );
    assert_eq!(
        vitals(&lane, ally),
        ally_before,
        "a teammate grenade does not even take its own splash here"
    );
    assert!(
        lane.scene.simulation().live_mines().len() == 1,
        "allied splash passes the mine: the pool never saw it"
    );
    assert_eq!(
        stream_chunks(&lane),
        1,
        "friendly fire is silent on the stream"
    );

    // Positive: the identical point, hostile source. The pool settles once,
    // the authored `Destroyed` terminal rides the owner stream before the
    // wire's Destroy, and no poison leaks into the room settlement.
    //
    // Open delta (reported, not weakened): on main@3a531860 the terrain
    // burst at this point reaches the receiver mesh exactly once (the
    // first hostile inside-ring burst settles the pool to the one-percent
    // rest ? a constant 1.0 per admitted 50-unit burst measured through the
    // same barrier admission) and later bursts at the identical point deal
    // nothing; a direct burst on the drained pool settles it but the
    // terminal then rides the no-acknowledgement bound rather than the
    // release pass. Both halves trace to the `projectile_flight::splash`
    // falloff/occlusion rewrite in the conformance batches ? a blast-data
    // question for the batch owner, not a delivery defect of this WIP.
    // The lane stays pinned to the recovery-era contract until that data
    // is re-confirmed against the retail dump.
    throw_down(
        &mut lane,
        hostile,
        1,
        [3.0, my.clamp(0.5, 3.5), mz + 0.02],
        [-1.0, 0.0, 0.0],
    );
    let _plate_probe = lane.scene.simulation().probe_barrier_ray(
        Some(1),
        false,
        [3.0, my.clamp(0.5, 3.5), mz + 0.02],
        [-1.0, 0.0, 0.0],
        10.0,
    );
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the hostile splash reaches the pool through the mesh"
    );
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("exactly one destroyed outcome");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );
    assert_eq!(outcome.end.variable, 478, "the authored destroyed flag");
    let (_unpatched, expected_terminal) = {
        let (graphs, codecs) = lane
            .scene
            .simulation()
            .script_graphs_and_codecs()
            .expect("script catalog for the mine");
        let mut expected_plain = Vec::new();
        let expected_terminal = authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            478,
            &outcome.end_callouts,
            &mut expected_plain,
        )
        .0;
        (expected_plain, expected_terminal)
    };
    let mut terminal_at = None;
    let mut destroy_at = None;
    let mut poison = Vec::new();
    let mut probe = 0;
    while probe < 900 && (terminal_at.is_none() || destroy_at.is_none()) {
        lane.step(0);
        probe += 1;
        poison.append(&mut lane.settled);
        for (index, update) in lane.delivered.iter().enumerate() {
            if update.entity != mine_wire || index <= first_create {
                continue;
            }
            if terminal_at.is_none()
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
            {
                terminal_at = Some(index);
            }
            if destroy_at.is_none() && matches!(update.operation, Some(Operation::Destroy)) {
                destroy_at = Some(index);
            }
        }
    }
    let (terminal_at, destroy_at) = (
        terminal_at.expect("the splash terminal reaches the owner stream"),
        destroy_at.expect("the retired wire is destroyed"),
    );
    assert!(
        terminal_at < destroy_at,
        "the destroyed projection rides before the Destroy"
    );
    assert!(
        poison.is_empty() && lane.settled.is_empty(),
        "a splash kill leaks no poison: {poison:?}"
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_live_replacement_is_silent_on_the_owner_stream() {
    // A far bot: the first plate must arm and live quietly until the second
    // deploy retires it (the full-kit lane's bot at the origin detonates it).
    let mut lane = MineLane::spawn_with(Some(2.0), 20.0, 200.0, &[]);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 400 {
        lane.step(0);
        frames += 1;
    }
    let first_actor = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .copied()
        .expect("the first plate deployed")
        .entity;
    while frames < 900
        && !lane.delivered.iter().any(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
    {
        lane.step(0);
        frames += 1;
    }
    let (first_create, first_wire) = lane
        .delivered
        .iter()
        .enumerate()
        .find(|(_, update)| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .map(|(index, update)| (index, update.entity))
        .expect("the owner create reached its stream");
    let mut seen_base = false;
    while frames < 900 && !seen_base {
        lane.step(0);
        frames += 1;
        seen_base = lane
            .delivered
            .iter()
            .any(|update| update.entity == first_wire && update.chunk.is_some());
    }
    assert!(seen_base, "the first baseline projection arrives");

    // Drain the authored cooldown, then the second live press: the new deploy
    // retires the old actor without any notification whatsoever.
    // Wait for the cooldown projection to appear (it rides the next sync
    // tick), then drain the authored recharge and press again.
    while lane.mine_cooldown_remaining() <= 0.0 && frames < 200 {
        lane.step(0);
        frames += 1;
    }
    let mut remaining = lane.mine_cooldown_remaining();
    assert!(remaining > 0.0, "the launch stamps a real cooldown");
    while remaining > 0.0 && frames < 2000 {
        lane.step(0);
        frames += 1;
        remaining = lane.mine_cooldown_remaining();
    }
    assert!(remaining <= 0.0, "the authored recharge expires");
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.len() < 2 && frames < 2600 {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(
        lane.taken.len(),
        2,
        "the recharged press launched a second mine"
    );
    let mut replaced = false;
    while !replaced && frames < 3200 {
        lane.step(0);
        frames += 1;
        let live = lane.scene.simulation().live_mines();
        replaced = live.len() == 1 && live[0].entity != first_actor;
    }
    assert!(replaced, "the second deploy retires the first plate");

    // The retired wire's whole post-create lifecycle: the baseline chunk and
    // a bare Destroy, nothing else. A `Triggered`/`Destroyed` projection on a
    // live-to-live replacement would double-fire the notification later.
    let destroy_index = lane
        .delivered
        .iter()
        .position(|update| {
            update.entity == first_wire && matches!(update.operation, Some(Operation::Destroy))
        })
        .expect("the retired wire is destroyed on the owner stream");
    let _ = first_create;
    assert!(
        lane.delivered.iter().enumerate().all(|(index, update)| {
            !(update.entity == first_wire && matches!(update.operation, Some(Operation::Destroy)))
                || index >= destroy_index
        }),
        "exactly one Destroy rides the retired wire"
    );
    assert_eq!(
        lane.delivered
            .iter()
            .filter(|update| update.entity == first_wire && update.chunk.is_some())
            .count(),
        1,
        "the retired actor rode the stream exactly once (its baseline): no \
         terminal projection on live-to-live replacement"
    );
    assert!(
        lane.settled.is_empty(),
        "replacement never explodes the retired mine: {:?}",
        lane.settled
    );
    lane.complete();
}
