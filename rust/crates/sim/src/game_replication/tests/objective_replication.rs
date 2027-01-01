use super::*;

#[test]
fn a_late_ack_or_loss_cannot_resurrect_a_retired_or_reused_body() {
    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(1001);
    let old = avatar(1, 1);
    let reused = avatar(1, 257);
    world.body = Some(body(reused));
    world
        .bodies
        .insert(reused.entity, (reused.generation, Lifetime::Live));
    let stale = Arc::new(record(old.entity, Delivery::CreateBody(old)));
    world.acknowledge(outcome(Arc::clone(&stale), true), Duration::ZERO);
    world.acknowledge(outcome(stale, false), Duration::ZERO);
    assert!(!world.created.contains(&reused.entity));
    assert!(world.queued.is_empty());
    world.acknowledge(
        outcome(Arc::new(record(OWNER, Delivery::Possession(old))), true),
        Duration::ZERO,
    );
    assert!(world.bound.is_none());
}

#[test]
fn ring_reuses_only_acknowledged_destroy_after_the_retention_window() {
    let mut world = WorldDelivery::new(OWNER);
    world.body = Some(body(avatar(255, 255)));
    for suffix in 1..=255 {
        world
            .bodies
            .insert(OWNER | suffix, (u64::from(suffix), Lifetime::Live));
    }
    let target = avatar(1, 1);
    world.bodies.insert(target.entity, (1, Lifetime::Retiring));
    assert_eq!(world.next_body(Duration::from_secs(1000)), None);
    world
        .bodies
        .insert(target.entity, (1, Lifetime::ReusableAt(BODY_REUSE_DELAY)));
    assert_eq!(
        world.next_body(BODY_REUSE_DELAY - Duration::from_millis(1)),
        None
    );
    assert_eq!(world.next_body(BODY_REUSE_DELAY), Some(target.entity));
}

#[test]
fn late_join_delivers_existing_player_at_the_current_authoritative_pose() {
    use crate::{
        game_body::yaw_rotation, game_combat::PlayerBodyEvent, game_heroes::HeroCatalog,
        vitals::Death,
    };

    #[derive(serde::Deserialize)]
    struct Input {
        spawn_frame: u32,
        join_frame: u32,
        update_frame: u32,
        spawn_position: [f64; 3],
        join_position: [f64; 3],
        join_yaw: i32,
        update_position: [f64; 3],
        health: f64,
        damage: f64,
    }
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/late-join-observer-create-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["evidence"], "synthetic-rust");
    let case: Input = serde_json::from_value(fixture["input"].clone()).unwrap();
    let existing_owner = OWNER + 0x100;
    let existing = BodyId {
        entity: existing_owner | 1,
        generation: 1,
    };
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };

    let mut scene = PreparedScene::fixture_for_owner_admission(HeroCatalog::default());
    let mut state = fixture_player_state(
        existing,
        existing_owner,
        1,
        1,
        case.spawn_position,
        case.health,
        true,
    );
    let initial_health = state.vitals().unwrap().component();
    let Some(Operation::Create(create)) = state
        .observer_create
        .as_mut()
        .and_then(|update| update.operation.as_mut())
    else {
        panic!("missing synthetic body create");
    };
    create.position = case.spawn_position.map(|axis| axis as f32);
    create.components.push(initial_health.clone());
    state.frame = case.spawn_frame;

    scene.simulation_mut().spawn_player_body(state).unwrap();
    let events = scene.simulation_mut().take_player_events();
    let [PlayerBodyEvent::Created { id, update, .. }] = events.as_slice() else {
        panic!("expected one existing body create");
    };
    assert_eq!(*id, existing);

    let state = scene.simulation_mut().player_body_mut(existing).unwrap();
    state.mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        case.join_position,
        case.join_yaw,
        0x18,
    )
    .unwrap();
    let runtime = state.runtime.as_mut().unwrap();
    let damage = runtime.receive_damage(
        case.damage,
        Death {
            time: 0.0,
            frame: case.join_frame - 1,
            killer: 0,
        },
        &crate::script_init::HitTags::EMPTY,
    );
    assert_eq!(damage.dealt, case.damage);
    let join_health = runtime.vitals().unwrap().component();
    assert_ne!(join_health, initial_health);

    let mut observer = WorldDelivery::new(OWNER);
    observer.start(&scene, &viewer, case.join_frame).unwrap();
    assert!(!observer.actor_contact_ready(existing.entity));
    assert!(
        observer
            .movement(&scene, case.update_frame)
            .unwrap()
            .is_empty()
    );

    // An existing peer's spawn event can also be delivered on the join tick.
    observer.create_remote_player(existing, update.as_ref().clone());
    let ready = observer.ready();
    let mut creates = ready.iter().filter_map(|entry| {
        matches!(entry.record.delivery, Delivery::RemotePlayerCreate(id) if id == existing)
            .then_some(&entry.record.update)
    });
    let create_update = creates
        .next()
        .expect("current body create for late observer");
    assert!(creates.next().is_none());
    let Some(Operation::Create(create)) = &create_update.operation else {
        panic!("expected observer create definition");
    };
    assert_eq!(create.position, case.join_position.map(|axis| axis as f32));
    assert_eq!(create.rotation, yaw_rotation(f64::from(case.join_yaw)));
    assert_eq!(create.components, [join_health]);
    assert!(create.movement.is_none());
    assert!(create_update.movement.is_none());

    let mut egress = GameEgress::default();
    for sequence in 0..8 {
        transmit(
            &mut observer,
            Some(scene.simulation_mut()),
            &mut egress,
            case.join_frame,
            sequence,
        );
        transport_outcome(&mut observer, &mut egress, sequence, true);
        if observer.actor_contact_ready(existing.entity) {
            break;
        }
    }
    assert!(observer.actor_contact_ready(existing.entity));

    scene
        .simulation_mut()
        .player_body_mut(existing)
        .unwrap()
        .mover = mover_at(case.update_position);
    let movement = observer.movement(&scene, case.update_frame).unwrap();
    assert_eq!(movement.len(), 1);
    assert_eq!(movement[0].entity, existing.entity);
    assert_eq!(movement[0].movement.unwrap().position, case.update_position);
}

#[test]
fn owner_and_observer_share_one_authoritative_room_body() {
    use crate::{
        game_combat::{PlayerBodyEvent, PosedHitscan, ShotContext},
        game_hitscan::{DamageTags, HitDefinition},
        mover_settings::MoverCatalog,
        scene_assets::BotQueries,
    };

    let ground = fixture_ground();
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            MoverSettings::default(),
        ),
        (0x0400_0000_0000_1403, MoverSettings::default()),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    let rays = TriangleIndex::new(Vec::new()).unwrap();
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();

    let id = avatar(1, 1);
    let owner = OWNER;
    let observer_owner = OWNER + 0x100;

    let mut owner_world = WorldDelivery::new(owner);
    owner_world.started = Some(100);
    let body_value = body(id);
    owner_world.body = Some(body_value);
    owner_world
        .bodies
        .insert(id.entity, (id.generation, Lifetime::Live));

    let state = fixture_player_state(id, owner, 0, 0, [8.0, 0.0, 0.0], 200.0, true);
    owner_world.body_script = Some(
        BodyScript::new(
            body_value,
            100,
            None,
            state.runtime.as_deref().expect("owner runtime"),
        )
        .unwrap(),
    );
    simulation.spawn_player_body(state).unwrap();
    simulation.record_player_poses(100);

    let mut observer_world = WorldDelivery::new(observer_owner);
    observer_world.started = Some(100);
    for event in simulation.take_player_events() {
        if let PlayerBodyEvent::Created {
            owner: created_owner,
            id: created_id,
            update,
        } = event
        {
            if created_owner != observer_owner {
                observer_world.create_remote_player(created_id, *update);
            }
        }
    }
    let mut observer_egress = GameEgress::default();
    let (_, observer_create_sent) = transmit(
        &mut observer_world,
        Some(&mut simulation),
        &mut observer_egress,
        100,
        0,
    );
    assert_eq!(observer_create_sent.records, [RecordSource::Queued(0)]);
    transport_outcome(&mut observer_world, &mut observer_egress, 0, true);
    assert!(observer_world.identity_ready(id.entity));

    // Step the owner once: only RoomSimulation holds the authoritative Mover/pose.
    step_player(&mut owner_world, &mut simulation, &rays, id, forward(105));
    let state = simulation.player_body_mut(id).unwrap();
    state.sample_observer_clock(101);
    let moved_pose = state.mover.pose();
    assert_eq!(moved_pose.frame, Some(105));
    assert_ne!(moved_pose.position, [8.0, 0.0, 0.0]);

    // Hostile hitscan in RoomSimulation mutates the single authoritative body.
    let shooter = OWNER + 0x200;
    let shooter_id = BodyId {
        entity: shooter | 1,
        generation: 1,
    };
    simulation
        .spawn_player_body(fixture_player_state(
            shooter_id,
            shooter,
            1,
            1,
            [0.0, 0.0, 0.0],
            200.0,
            false,
        ))
        .unwrap();
    let hit = simulation
        .hitscan(
            &queries,
            PosedHitscan {
                source: shooter_id.entity,
                origin: [moved_pose.position[0] - 4.0, 1.0, moved_pose.position[2]],
                direction: [1.0, 0.0, 0.0],
                command: Command {
                    frame: 100,
                    ..Command::default()
                },
                shot_frame: 101,
                reach: 20.0,
                hit: HitDefinition {
                    tags: DamageTags::EMPTY,
                    amount: 75.0,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                },
                knockback: None,
            },
            ShotContext {
                team: 1,
                quanta: RETAIL_QUANTA,
                tick: 101,
                now: Duration::from_secs(2),
            },
            |_| true,
        )
        .unwrap()
        .expect("authoritative player hit");
    assert_eq!(hit.damage.target_facts.target, id.entity);
    assert_eq!(
        simulation
            .player_body_by_owner(owner)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        125.0
    );

    // Owner and observer derive their updates from that single room body.
    assert_eq!(simulation.player_projections(observer_owner).count(), 2);
    assert!(
        simulation
            .player_projections(observer_owner)
            .any(|projection| projection.snapshot.entity == id.entity)
    );
    let observer_movements: Vec<_> = simulation
        .observer_player_movements(observer_owner, 101)
        .into_iter()
        .filter(|(entity, _)| *entity == id.entity)
        .map(|(entity, movement)| EntityUpdate {
            entity,
            movement: Some(movement),
            ..EntityUpdate::default()
        })
        .collect();
    assert_eq!(observer_movements.len(), 1);
    assert_eq!(
        observer_movements[0].movement,
        Some(crate::world::Movement {
            frame: None,
            ..moved_pose
        })
    );

    for update in simulation.take_scripted_health() {
        observer_world.queue_health(update);
    }
    assert!(observer_world.health_pending(id.entity));
    let observer_update_sent = observer_world
        .send_frame(
            101,
            observer_movements,
            false,
            Some(&mut simulation),
            &mut observer_egress,
            |_| Ok::<_, ()>(1),
        )
        .unwrap();
    assert!(
        observer_update_sent
            .records
            .contains(&RecordSource::Queued(0))
    );
    assert!(
        observer_update_sent
            .records
            .contains(&RecordSource::Movement(0))
    );
}

#[test]
fn reconnect_attaches_to_room_authority_and_advances_generation() {
    use crate::game_combat::PlayerBodyEvent;

    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    let owner = OWNER;
    let wire = owner | 1;

    let gen1 = simulation.next_player_generation(owner, 0).unwrap();
    assert_eq!(gen1, 1);
    let id1 = BodyId {
        entity: wire,
        generation: gen1,
    };

    let mut first_peer = WorldDelivery::new(owner);
    first_peer.started = Some(100);
    first_peer.body = Some(body(id1));
    first_peer
        .bodies
        .insert(id1.entity, (id1.generation, Lifetime::Live));
    simulation
        .spawn_player_body(fixture_player_state(
            id1, owner, 0, 0, [0.0; 3], 200.0, true,
        ))
        .unwrap();
    let _ = simulation.take_player_events();
    assert_eq!(simulation.player_body_by_owner(owner).unwrap().id, id1);

    // Disconnect retires the room-owned handle while retaining generation history.
    first_peer.clear_in_room(&mut simulation);
    assert!(first_peer.active_body_id().is_none());
    assert!(simulation.player_body_by_owner(owner).is_none());
    assert!(simulation.player_body(id1).is_none());
    assert!(!simulation.player_body_generation_current(id1));
    let events = simulation.take_player_events();
    assert!(matches!(
        events.as_slice(),
        [PlayerBodyEvent::Retired {
            owner: retired_owner,
            id: retired_id,
        }] if *retired_owner == owner && *retired_id == id1
    ));

    // Reconnecting with a fresh peer (client floor 0) continues monotonic generation.
    let gen2 = simulation.next_player_generation(owner, 0).unwrap();
    assert_eq!(gen2, 2);
    let id2 = BodyId {
        entity: wire,
        generation: gen2,
    };
    let mut reconnected = WorldDelivery::new(owner);
    reconnected.started = Some(120);
    reconnected.body = Some(body(id2));
    reconnected
        .bodies
        .insert(id2.entity, (id2.generation, Lifetime::Live));
    simulation
        .spawn_player_body(fixture_player_state(
            id2,
            owner,
            0,
            0,
            [2.0, 0.0, 0.0],
            200.0,
            true,
        ))
        .unwrap();

    assert_eq!(simulation.player_body_by_owner(owner).unwrap().id, id2);
    assert!(simulation.player_body(id1).is_none());
    assert!(simulation.player_body(id2).is_some());
    assert!(!simulation.player_body_generation_current(id1));
    assert!(simulation.player_body_generation_current(id2));
    assert_eq!(simulation.next_player_generation(owner, 0).unwrap(), 3);
}

#[test]
fn death_and_respawn_preserve_friendly_passthrough_and_hostile_blocking() {
    use crate::{
        game_combat::{PosedHitscan, ShotContext},
        game_hitscan::{DamageTags, HitDefinition},
        mover_settings::MoverCatalog,
        scene_assets::BotQueries,
    };

    let ground = fixture_ground();
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            MoverSettings::default(),
        ),
        (0x0400_0000_0000_1403, MoverSettings::default()),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();

    let shooter_owner = OWNER;
    let ally_owner = OWNER + 0x100;
    let front_foe_owner = OWNER + 0x200;
    let back_foe_owner = OWNER + 0x300;

    let shooter_id = BodyId {
        entity: shooter_owner | 1,
        generation: 1,
    };
    let ally_id = BodyId {
        entity: ally_owner | 1,
        generation: 1,
    };
    let front_foe_id = BodyId {
        entity: front_foe_owner | 1,
        generation: 1,
    };
    let back_foe_id = BodyId {
        entity: back_foe_owner | 1,
        generation: 1,
    };

    simulation
        .spawn_player_body(fixture_player_state(
            shooter_id,
            shooter_owner,
            0,
            0,
            [0.0, 0.0, 0.0],
            200.0,
            false,
        ))
        .unwrap();
    simulation
        .spawn_player_body(fixture_player_state(
            ally_id,
            ally_owner,
            1,
            0,
            [4.0, 0.0, 0.0],
            200.0,
            false,
        ))
        .unwrap();
    simulation
        .spawn_player_body(fixture_player_state(
            front_foe_id,
            front_foe_owner,
            2,
            1,
            [8.0, 0.0, 0.0],
            100.0,
            false,
        ))
        .unwrap();
    simulation
        .spawn_player_body(fixture_player_state(
            back_foe_id,
            back_foe_owner,
            3,
            1,
            [12.0, 0.0, 0.0],
            200.0,
            false,
        ))
        .unwrap();
    simulation.record_player_poses(1000);

    let mut context = ShotContext {
        team: 0,
        quanta: RETAIL_QUANTA,
        tick: 1000,
        now: Duration::from_secs(4),
    };
    let fire_hitscan = |sim: &mut RoomSimulation, ctx: ShotContext| {
        sim.hitscan(
            &queries,
            PosedHitscan {
                source: shooter_id.entity,
                origin: [0.0, 1.0, 0.0],
                direction: [1.0, 0.0, 0.0],
                command: Command {
                    frame: ctx.tick,
                    ..Command::default()
                },
                shot_frame: ctx.tick,
                reach: 30.0,
                hit: HitDefinition {
                    tags: DamageTags::EMPTY,
                    amount: 120.0,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                },
                knockback: None,
            },
            ctx,
            |_| true,
        )
        .unwrap()
    };

    // Shot 1: friendly at x=4 passes through; front hostile at x=8 blocks & dies; back at x=12 untouched.
    let first_hit = fire_hitscan(&mut simulation, context).expect("front hostile hit");
    assert_eq!(first_hit.damage.target_facts.target, front_foe_id.entity);
    assert!(!simulation.player_body(front_foe_id).unwrap().alive());
    assert_eq!(
        simulation
            .player_body(ally_id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        200.0
    );
    assert_eq!(
        simulation
            .player_body(back_foe_id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        200.0
    );

    // Shot 2: dead front hostile passes through, hitting back hostile at x=12.
    let second_hit = fire_hitscan(&mut simulation, context).expect("back hostile hit");
    assert_eq!(second_hit.damage.target_facts.target, back_foe_id.entity);
    assert_eq!(
        simulation
            .player_body(back_foe_id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        80.0
    );

    // Projectile along the same ray also passes friendly + dead hostile and kills back hostile.
    let flight = fixture_projectile_flight(shooter_id, context.tick, 1000.0, Some(90.0));
    let (outcomes, hits) = simulation
        .advance_projectiles(&queries, 7, shooter_id, vec![flight], context, |_| true)
        .unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].damage.target_facts.target, back_foe_id.entity);
    assert!(!simulation.player_body(back_foe_id).unwrap().alive());

    // Respawn front and back hostiles with fresh generations -> front hostile blocks again.
    let front_respawn = BodyId {
        entity: front_foe_owner | 2,
        generation: simulation
            .next_player_generation(front_foe_owner, 0)
            .unwrap(),
    };
    let back_respawn = BodyId {
        entity: back_foe_owner | 2,
        generation: simulation
            .next_player_generation(back_foe_owner, 0)
            .unwrap(),
    };
    simulation
        .spawn_player_body(fixture_player_state(
            front_respawn,
            front_foe_owner,
            2,
            1,
            [8.0, 0.0, 0.0],
            200.0,
            false,
        ))
        .unwrap();
    simulation
        .spawn_player_body(fixture_player_state(
            back_respawn,
            back_foe_owner,
            3,
            1,
            [12.0, 0.0, 0.0],
            200.0,
            false,
        ))
        .unwrap();
    context.tick += 5;
    simulation.record_player_poses(context.tick);
    let respawn_hit = fire_hitscan(&mut simulation, context).expect("respawned hostile blocks");
    assert_eq!(respawn_hit.damage.target_facts.target, front_respawn.entity);
    assert_eq!(
        simulation
            .player_body(front_respawn)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        80.0
    );
    assert_eq!(
        simulation
            .player_body(back_respawn)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        200.0
    );
}

#[test]
fn authored_player_health_settles_once_for_the_accepted_body() {
    use crate::{
        mover_settings::MoverCatalog,
        scene_assets::BotQueries,
        vitals::{PoolKind, Vitals},
    };

    let ground = Arc::new(fixture_ground());
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            MoverSettings::default(),
        ),
        (0x0400_0000_0000_1403, MoverSettings::default()),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    let source = BodyId {
        entity: OWNER | 1,
        generation: 1,
    };
    let target_owner = OWNER + 0x100;
    let frame = 100;
    let now = Duration::from_secs(2);

    for (delta, replace_target, expected_pools, killed) in [
        (-60.0, false, [65.0, 0.0], false),
        (500.0, false, [200.0, 25.0], false),
        (-500.0, true, [100.0, 25.0], false),
        (-500.0, false, [0.0, 0.0], true),
    ] {
        let mut target = BodyId {
            entity: target_owner | 1,
            generation: 1,
        };
        let target_state = |id: BodyId| {
            let mut state =
                fixture_player_state(id, target_owner, 1, 1, [3.0, 0.0, 0.0], 200.0, false);
            state.runtime = Some(Box::new(synthetic_owner_with_vitals(
                id.entity,
                frame,
                Arc::default(),
                Some(Vitals::with_current_health(200.0, 0.0, 25.0, 100.0)),
            )));
            state
        };
        let mut source_state = fixture_player_state(source, OWNER, 0, 0, [0.0; 3], 150.0, false);
        let mut source_runtime = synthetic_owner_with_vitals(
            source.entity,
            frame,
            Arc::default(),
            Some(Vitals::new(150.0, 0.0, 0.0)),
        );
        source_runtime.authored_health_change = Some((target.entity, delta));
        source_state.runtime = Some(Box::new(source_runtime));

        let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
        simulation.spawn_player_body(source_state).unwrap();
        simulation.spawn_player_body(target_state(target)).unwrap();
        simulation.activate_combat();
        simulation.enable_spatial_queries(
            false,
            Arc::clone(&ground),
            crate::script_graph::RoomSpatialNeeds::Queries,
        );
        simulation.prepare_spatial_frame(frame).unwrap();

        if replace_target {
            target.generation += 1;
            simulation.spawn_player_body(target_state(target)).unwrap();
        }
        simulation.finish_tick(&queries, frame, now).unwrap();

        let vitals = simulation
            .player_body(target)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .vitals()
            .unwrap();
        assert_eq!(
            [
                vitals.amount(Some(PoolKind::Health), false),
                vitals.amount(Some(PoolKind::Shields), false),
            ],
            expected_pools
        );
        assert_eq!(vitals.death().is_some(), killed);
        assert_eq!(
            simulation
                .player_body(source)
                .unwrap()
                .runtime
                .as_ref()
                .unwrap()
                .vitals()
                .unwrap()
                .total(),
            150.0
        );
        let updates = simulation.take_scripted_health();
        assert_eq!(updates.len(), usize::from(!replace_target));
        for update in updates {
            assert_eq!(update.entity, target.entity);
            assert!(
                matches!(update.operation, Some(Operation::Update(components)) if components.len() == 1)
            );
        }
        let deaths = simulation.take_player_deaths();
        assert_eq!(deaths.len(), usize::from(killed));
        for death in deaths {
            assert_eq!((death.owner, death.source), (target_owner, source.entity));
            assert!(death.killed_by);
        }

        simulation.finish_tick(&queries, frame + 1, now).unwrap();
        assert!(simulation.take_scripted_health().is_empty());
        assert!(simulation.take_player_deaths().is_empty());
    }
}

#[test]
fn authored_room_message_targets_the_sampled_player_generation() {
    use crate::{
        mover_settings::MoverCatalog,
        scene_assets::BotQueries,
        script_init::RoomMessage,
        script_wire::{Value, Variables},
        vitals::Vitals,
    };

    const MESSAGE: u64 = 0x1234;
    let ground = Arc::new(fixture_ground());
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            MoverSettings::default(),
        ),
        (0x0400_0000_0000_1403, MoverSettings::default()),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    let source = BodyId {
        entity: OWNER | 1,
        generation: 1,
    };
    let target_owner = OWNER + 0x100;
    let frame = 100;
    let now = Duration::from_secs(2);

    // Each outbox starts with the same accepted target, before replacement or health settlement.
    for (replace_target, kill_target) in [(false, false), (true, false), (false, true)] {
        let target = BodyId {
            entity: target_owner | 1,
            generation: 1,
        };
        let delivered = Arc::default();
        let target_state = |id: BodyId| {
            let mut state =
                fixture_player_state(id, target_owner, 1, 1, [3.0, 0.0, 0.0], 25.0, false);
            let mut runtime = synthetic_owner_with_vitals(
                id.entity,
                frame,
                Arc::default(),
                Some(Vitals::new(25.0, 0.0, 0.0)),
            );
            runtime.received_room_messages = Arc::clone(&delivered);
            state.runtime = Some(Box::new(runtime));
            state
        };
        let mut source_state = fixture_player_state(source, OWNER, 0, 0, [0.0; 3], 100.0, false);
        let mut runtime = synthetic_owner_with_vitals(
            source.entity,
            frame,
            Arc::default(),
            Some(Vitals::new(100.0, 0.0, 0.0)),
        );
        let parameters = Variables::from([(1, Value::Float(2.5)), (2, Value::Bool(true))]);
        runtime.authored_health_change = kill_target.then_some((target.entity, -50.0));
        runtime.authored_room_message = Some((
            target.entity,
            RoomMessage {
                id: MESSAGE,
                parameters: parameters.clone(),
            },
        ));
        source_state.runtime = Some(Box::new(runtime));

        let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
        simulation.spawn_player_body(source_state).unwrap();
        simulation.spawn_player_body(target_state(target)).unwrap();
        simulation.enable_spatial_queries(
            false,
            Arc::clone(&ground),
            crate::script_graph::RoomSpatialNeeds::Queries,
        );
        simulation.prepare_spatial_frame(frame).unwrap();
        assert!(delivered.lock().unwrap().is_empty());

        if replace_target {
            simulation
                .spawn_player_body(target_state(BodyId {
                    generation: 2,
                    ..target
                }))
                .unwrap();
        }
        simulation.finish_tick(&queries, frame, now).unwrap();
        simulation.finish_tick(&queries, frame + 1, now).unwrap();
        let delivered = delivered.lock().unwrap();
        if replace_target || kill_target {
            assert!(delivered.is_empty());
        } else {
            assert_eq!(delivered.len(), 1);
            assert_eq!(delivered[0].0, source.entity);
            assert_eq!(delivered[0].1.id, MESSAGE);
            assert_eq!(delivered[0].1.parameters, parameters);
        }
    }
}

#[test]
fn body_replacement_rejects_stale_generation_mutations() {
    use crate::{
        game_combat::ShotContext, mover_settings::MoverCatalog, scene_assets::BotQueries,
        vitals::Death as VitalsDeath,
    };

    let ground = fixture_ground();
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            MoverSettings::default(),
        ),
        (0x0400_0000_0000_1403, MoverSettings::default()),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();

    let owner = OWNER;
    let wire = owner | 1;
    let gen1 = simulation.next_player_generation(owner, 0).unwrap();
    let id1 = BodyId {
        entity: wire,
        generation: gen1,
    };
    simulation
        .spawn_player_body(fixture_player_state(
            id1, owner, 0, 1, [0.0; 3], 200.0, false,
        ))
        .unwrap();

    let gen2 = simulation.next_player_generation(owner, 0).unwrap();
    assert!(gen2 > gen1);
    let id2 = BodyId {
        entity: wire,
        generation: gen2,
    };
    simulation
        .spawn_player_body(fixture_player_state(
            id2,
            owner,
            0,
            1,
            [5.0, 0.0, 0.0],
            200.0,
            false,
        ))
        .unwrap();

    // Stale generation spawn and foreign wire-entity collision are rejected cleanly.
    assert!(
        simulation
            .spawn_player_body(fixture_player_state(
                id1, owner, 0, 1, [0.0; 3], 200.0, false,
            ))
            .is_err()
    );
    assert!(
        simulation
            .spawn_player_body(fixture_player_state(
                BodyId {
                    entity: wire,
                    generation: gen2 + 1,
                },
                owner + 0x100,
                1,
                1,
                [0.0; 3],
                200.0,
                false,
            ))
            .is_err()
    );

    // Stale handle cannot inspect, mutate, strip runtime, retire, damage, or run projectiles.
    assert!(simulation.player_body(id1).is_none());
    assert!(simulation.player_body_mut(id1).is_none());
    assert!(!simulation.player_body_generation_current(id1));
    assert!(simulation.player_body_generation_current(id2));
    assert!(!simulation.retire_player_body(id1));
    assert!(!simulation.clear_player_runtime(id1));
    assert!(
        simulation
            .damage_player_body_by_wire(
                id1,
                90.0,
                VitalsDeath {
                    time: 1.0,
                    frame: 100,
                    killer: 9,
                },
                None,
            )
            .is_none()
    );
    let context = ShotContext {
        team: 1,
        quanta: RETAIL_QUANTA,
        tick: 1000,
        now: Duration::from_secs(4),
    };
    let stale_flight = fixture_projectile_flight(id1, context.tick, 20.0, None);
    let (outcomes, hits) = simulation
        .advance_projectiles(&queries, 9, id1, vec![stale_flight], context, |_| true)
        .unwrap();
    assert!(outcomes.is_empty() && hits.is_empty());

    // Current handle remained untouched at full health.
    let current = simulation.player_body(id2).unwrap();
    assert!(current.alive());
    assert_eq!(
        current.runtime.as_ref().unwrap().vitals().unwrap().total(),
        200.0
    );

    // Current handle can retire cleanly, and repeated retirement is idempotent.
    assert!(simulation.retire_player_body(id2));
    assert!(!simulation.retire_player_body(id2));
    assert!(simulation.player_body(id2).is_none());
}

#[test]
fn present_bot_controllers_sequences_creation_possession_and_respawn() {
    use crate::{
        game_bots::{BOT_CONTROLLER_BASE, BOT_ENTITY, Bot},
        game_combat::BotReplacement,
        match_scene::bot_create,
        scene_assets::PreparedScene,
        world::{ComponentValue, Create, Operation, PLAYER_PATH, WITH_PARTICIPANT},
    };

    let mut scene = PreparedScene::fixture_for_bots(vec![Bot::fixture_walker([0.0, 0.0, 10.0])]);
    let mut map = GameMap::practice_range();
    map.team_sizes = vec![0, 1];
    scene.simulation_mut().seat_bots(&map, 0);
    let seated = scene.simulation().seated_bots();
    assert_eq!(seated.len(), 1);
    let controller = seated[0].controller;
    assert_eq!(controller, BOT_CONTROLLER_BASE | 0x100);
    assert_eq!(seated[0].slot, 1);
    assert_eq!(seated[0].body, BOT_ENTITY);

    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(FIRST_TICK);
    world.create_bot(bot_create(scene.bots().unwrap().next().unwrap(), None).unwrap());
    world.present_bot_controllers(&scene).unwrap();

    // First queue holds BotCreate (with HERO_BIT) and BotControllerCreate (no PLAYER_PATH).
    let initial: Vec<_> = world.ready().iter().map(|ready| ready.tracked()).collect();
    assert_eq!(initial.len(), 2);
    assert_eq!(initial[0].update.entity, BOT_ENTITY);
    assert_eq!(initial[1].update.entity, controller);
    let Some(Operation::Create(ctrl_create)) = &initial[1].update.operation else {
        panic!("expected controller create");
    };
    assert_ne!(ctrl_create.flags & WITH_PARTICIPANT, 0);
    assert_eq!(ctrl_create.flags & PLAYER_PATH, 0);
    let slot_component = ctrl_create
        .components
        .iter()
        .find(|component| component.index == 74)
        .expect("controller component 74");
    assert_eq!(slot_component.fields[2], Some(ComponentValue::I8(1)));
    world.sent(&eligible(&world));

    // If BotControllerCreate is lost while BotCreate arrives, retry creates without possessing.
    world.acknowledge(outcome(Arc::clone(&initial[0]), true), Duration::ZERO);
    world.acknowledge(outcome(Arc::clone(&initial[1]), false), Duration::ZERO);
    world.present_bot_controllers(&scene).unwrap();
    let retry: Vec<_> = world.ready().iter().map(|ready| ready.tracked()).collect();
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].update.entity, controller);
    assert!(matches!(
        retry[0].update.operation,
        Some(Operation::Create(_))
    ));
    world.sent(&eligible(&world));
    world.acknowledge(outcome(Arc::clone(&retry[0]), true), Duration::ZERO);

    // Once both controller and body creates are acknowledged, 44/75 possession is queued.
    world.present_bot_controllers(&scene).unwrap();
    let possess: Vec<_> = world.ready().iter().map(|ready| ready.tracked()).collect();
    assert_eq!(possess.len(), 1);
    assert_eq!(possess[0].update.entity, controller);
    let Some(Operation::Update(components)) = &possess[0].update.operation else {
        panic!("expected controller possession update");
    };
    assert_eq!(components.len(), 2);
    assert_eq!(components[0].index, 44);
    assert_eq!(
        components[0].fields,
        vec![Some(ComponentValue::Entity(BOT_ENTITY)); 3]
    );
    assert_eq!(components[1].index, 75);
    assert_eq!(
        components[1].fields[0],
        Some(ComponentValue::Id(seated[0].hero))
    );
    world.sent(&eligible(&world));
    world.acknowledge(outcome(Arc::clone(&possess[0]), true), Duration::ZERO);

    // Respawning replaces the bot body ID while reusing the same seated controller.
    let mut respawned_bot = scene
        .bots()
        .unwrap()
        .next()
        .unwrap()
        .respawned(BOT_ENTITY + 1, FIRST_TICK);
    assert_eq!(respawned_bot.slot, Some(1));
    assert_eq!(respawned_bot.controller(), Some(controller));
    scene
        .simulation_mut()
        .kill_bot_for_test(BOT_ENTITY, FIRST_TICK + 1, Duration::from_secs(1));
    let replacements = {
        let (simulation, queries) = scene.bot_simulation();
        simulation
            .finish_tick(
                &queries,
                FIRST_TICK + 200,
                Duration::from_secs(1) + crate::game_bots::BOT_RESPAWN_TIME,
            )
            .unwrap()
    };
    assert_eq!(replacements.len(), 1);
    let fresh_entity = replacements[0].created.entity;
    assert_eq!(fresh_entity, BOT_ENTITY + 1);
    respawned_bot.entity = fresh_entity;

    world.replace_bot(BotReplacement {
        retired: BOT_ENTITY,
        created: replacements[0].created.clone(),
        waits_for_presentation: false,
    });
    // Possession waits until the respawned bot's create is acknowledged.
    world.present_bot_controllers(&scene).unwrap();
    let respawn_records: Vec<_> = world.ready().iter().map(|ready| ready.tracked()).collect();
    assert_eq!(respawn_records.len(), 2);
    assert!(
        respawn_records
            .iter()
            .all(|r| r.update.entity != controller)
    );
    world.sent(&eligible(&world));
    for record in respawn_records {
        world.acknowledge(outcome(record, true), Duration::ZERO);
    }

    world.present_bot_controllers(&scene).unwrap();
    let repossess: Vec<_> = world.ready().iter().map(|ready| ready.tracked()).collect();
    assert_eq!(repossess.len(), 1);
    assert_eq!(repossess[0].update.entity, controller);
    let Some(Operation::Update(components)) = &repossess[0].update.operation else {
        panic!("expected re-possession update after bot respawn");
    };
    assert_eq!(
        components[0].fields,
        vec![Some(ComponentValue::Entity(fresh_entity)); 3]
    );
    assert!(Create::new(1, vec![]).components.is_empty());
}

#[test]
fn present_bot_controllers_updates_hidden_practice_target_name_and_hero_on_swap() {
    use crate::{
        game_bots::{BOT_ENTITY, Bot},
        game_pools::HealthPools,
        map_environment::EnvironmentCatalog,
        match_scene::bot_create,
        scene_assets::PreparedScene,
        world::{ComponentValue, Operation},
    };
    use serde_json::json;

    let hero_a = 0x02e0_0000_0000_0003;
    let body_a = 0x0400_0000_0000_0001;
    let hero_b = 0x02e0_0000_0000_0007;
    let body_b = 0x0400_0000_0000_0024;
    let pools_a = HealthPools {
        health: 150.0,
        armour: 0.0,
        shields: 0.0,
    };
    let pools_b = HealthPools {
        health: 300.0,
        armour: 200.0,
        shields: 0.0,
    };
    let pos = [1.0, 0.0, 2.0];
    let bot = Bot::practice_target(
        BOT_ENTITY,
        hero_a,
        body_a,
        "Tracer".into(),
        pools_a.total(),
        pos,
        0.0,
        Default::default(),
        0,
    );
    let mut scene = PreparedScene::fixture_for_bots(vec![bot]);
    let map = GameMap::practice_range();
    let environment = EnvironmentCatalog::from_json(
        &json!({
            "version": 1,
            "maps": {
                format!("0x{:016X}", map.map_guid): {
                    "lethal_volumes": [],
                    "ultimate_station": {
                        "mode": format!("0x{:016X}", map.mode_guid),
                        "position": [0.0, 0.0, 0.0],
                        "radius": 2.0,
                        "height": 2.0
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap()
    .for_map(map.map_guid);
    scene.simulation_mut().set_environment(environment);
    scene.simulation_mut().set_practice_target_bot(
        BOT_ENTITY,
        pos,
        0.0,
        vec![
            (hero_a, body_a, "Tracer".into(), pools_a),
            (hero_b, body_b, "Reinhardt".into(), pools_b),
        ],
    );
    scene.simulation_mut().seat_bots(&map, 1);
    let seated = scene.simulation().seated_bots();
    assert_eq!(seated.len(), 1);
    assert!(seated[0].hidden);
    let controller = seated[0].controller;

    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(FIRST_TICK);
    world.create_bot(bot_create(scene.bots().unwrap().next().unwrap(), None).unwrap());
    world.present_bot_controllers(&scene).unwrap();
    let initial: Vec<_> = world.ready().iter().map(|ready| ready.tracked()).collect();
    assert_eq!(initial.len(), 2);
    world.sent(&eligible(&world));
    for record in initial {
        world.acknowledge(outcome(record, true), Duration::ZERO);
    }
    world.present_bot_controllers(&scene).unwrap();
    let first_possess: Vec<_> = world.ready().iter().map(|ready| ready.tracked()).collect();
    assert_eq!(first_possess.len(), 1);
    world.sent(&eligible(&world));
    world.acknowledge(outcome(Arc::clone(&first_possess[0]), true), Duration::ZERO);

    assert!(
        scene
            .simulation_mut()
            .set_practice_target_hero(hero_b, FIRST_TICK + 10)
    );
    let retired = scene.simulation_mut().take_retired_enemies();
    assert_eq!(retired, vec![BOT_ENTITY]);
    let [created]: [EntityUpdate; 1] = scene
        .simulation_mut()
        .take_created()
        .try_into()
        .expect("swapped target create");
    let new_body = created.entity;
    world.retire_enemy(BOT_ENTITY);
    world.create_bot(created);
    let swap_records: Vec<_> = world.ready().iter().map(|ready| ready.tracked()).collect();
    world.sent(&eligible(&world));
    for record in swap_records {
        world.acknowledge(outcome(record, true), Duration::ZERO);
    }

    world.present_bot_controllers(&scene).unwrap();
    let repossess: Vec<_> = world.ready().iter().map(|ready| ready.tracked()).collect();
    assert_eq!(repossess.len(), 1);
    assert_eq!(repossess[0].update.entity, controller);
    let Some(Operation::Update(components)) = &repossess[0].update.operation else {
        panic!("expected hidden bot controller update after hero swap");
    };
    let identity = components
        .iter()
        .find(|component| component.index == 29)
        .expect("comp 29 display name update");
    assert_eq!(
        identity.fields[1],
        Some(ComponentValue::Text("Reinhardt".into()))
    );
    let possession = components
        .iter()
        .find(|component| component.index == 44)
        .expect("comp 44 possession update");
    assert_eq!(
        possession.fields,
        vec![Some(ComponentValue::Entity(new_body)); 3]
    );
    let hero = components
        .iter()
        .find(|component| component.index == 75)
        .expect("comp 75 hero update");
    assert_eq!(hero.fields[0], Some(ComponentValue::Id(hero_b)));
}
