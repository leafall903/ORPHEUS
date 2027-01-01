use super::*;

/// A viewer that is not the owner receives the terminal projection and the
/// `Destroy` in the same pass ? the wire is released, no ghost survives ? and
/// a replacement deployment without an outcome retires silently.
#[test]
fn observer_terminal_rides_the_destroy_and_replacement_stays_silent() {
    use crate::script_snapshot_wire::StaticSceneBaseline;
    use crate::script_wire::{Value as ScriptValue, Variables};

    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    let graphs =
        GraphStore::from_json(br#"{"version":1,"bodies":{},"missing":[],"graphs":[]}"#).unwrap();
    let codecs = CodecTable::from_json(r#"{"classes":{}}"#).unwrap();
    simulation.config_mut().script_graphs = Some((std::sync::Arc::new(graphs), 0));
    simulation.set_script_codecs(std::sync::Arc::new(codecs));
    let (graphs, codecs) = simulation.script_graphs_and_codecs_owned().unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    simulation.fixture_deploy_mine(id, [0.0; 3], 100);
    let first = simulation.live_mines()[0];
    let wire = 0xa000_0303;
    let snapshot = ProjectedSnapshot::scene(
        first.entity,
        Variables::from([(41, ScriptValue::Entity(1))]),
    );
    let baseline = StaticSceneBaseline {
        payload: encoder.full(&snapshot).unwrap(),
        snapshot,
    };
    let mut observer = WorldDelivery::new(OWNER + 10);
    observer.started = Some(FIRST_TICK);
    observer.created.insert(OWNER + 10);
    observer.set_controller_data(100);
    observer.created.insert(wire);
    let view = MineView {
        actor: first.entity,
        generation: first.generation,
        wire,
        create_sent: true,
        records_in_flight: 0,
        owner_view: false,
        terminal_pending: false,
        terminal_acked: false,
        terminal_submitted_at: None,
        terminal_noack_at: 0,
        notice_position_bits: [0; 3],
        notice_team: 0,
        notice_definition: 0,
    };
    observer.mine_seen.insert(first.entity, view);
    show_fixture_mine(&mut simulation, first.entity, baseline.clone());
    observer
        .present_mine_baseline(view, &baseline, &encoder)
        .unwrap();
    let ready = observer.ready();
    let shown = ready
        .iter()
        .find(|item| item.tracked().update.chunk.is_some())
        .map(Ready::tracked)
        .expect("the idle baseline framing is queued")
        .clone();
    let indexes: Vec<_> = ready.iter().map(|item| item.index).collect();
    drop(ready);
    observer.sent(&indexes);
    observer.acknowledge(outcome(shown, true), Duration::ZERO);

    simulation.damage_barrier_or_deployable(
        first.entity,
        false,
        50.0,
        0xa000_0201,
        120,
        Duration::ZERO,
    );
    observer.sync_mines(&mut simulation).unwrap();
    let ready = observer.ready();
    let indexes: Vec<_> = ready.iter().map(|item| item.index).collect();
    let records: Vec<_> = ready.iter().map(Ready::tracked).collect();
    eprintln!(
        "[observer-terminal] outcome={:?} records={:?}",
        simulation
            .mine_outcome(first.entity, first.generation)
            .map(|o| (o.actor, o.frame)),
        records
            .iter()
            .map(|r| (
                r.update.entity,
                r.update.operation.as_ref().map(std::mem::discriminant),
                r.update.chunk.is_some()
            ))
            .collect::<Vec<_>>()
    );
    observer.sent(&indexes);
    let chunk_at = records
        .iter()
        .position(|record| record.update.chunk.is_some())
        .expect("the observer receives the terminal projection");
    let destroy_at = records
        .iter()
        .position(|record| matches!(record.update.operation, Some(Operation::Destroy)))
        .expect("the observer's Destroy goes out in the same pass");
    assert!(
        chunk_at < destroy_at,
        "the projection precedes the Destroy on the record order"
    );
    for record in records {
        observer.acknowledge(outcome(record, true), Duration::ZERO);
    }
    observer.sync_mines(&mut simulation).unwrap();
    assert!(
        observer.mine_retiring.is_empty(),
        "the acknowledged wire is released, not kept as a ghost"
    );

    // A replacement deployment (same body, no terminal event) is silent: the
    // observer's second pass shows the new create and a bare Destroy for the
    // superseded wire, with no chunk in between.
    simulation.fixture_deploy_mine(id, [1.0, 0.0, 0.0], 121);
    let second = simulation.live_mines()[0];
    observer.mine_seen.insert(
        second.entity,
        MineView {
            actor: second.entity,
            generation: second.generation,
            wire: 0xa000_0304,
            create_sent: true,
            records_in_flight: 0,
            owner_view: false,
            terminal_pending: false,
            terminal_acked: false,
            terminal_submitted_at: None,
            terminal_noack_at: 0,
            notice_position_bits: [0; 3],
            notice_team: 0,
            notice_definition: 0,
        },
    );
    simulation.fixture_deploy_mine(id, [2.0, 0.0, 0.0], 122);
    observer.sync_mines(&mut simulation).unwrap();
    let records: Vec<_> = observer
        .ready()
        .into_iter()
        .map(|item| item.tracked())
        .collect();
    assert!(
        records
            .iter()
            .any(|record| record.update.entity == 0xa000_0304
                && matches!(record.update.operation, Some(Operation::Destroy))),
        "the superseded wire is destroyed"
    );
    assert!(
        !records.iter().any(|record| record.update.chunk.is_some()),
        "a silent replacement delivers no terminal projection"
    );
    let live = simulation.live_mines();
    assert_eq!(live.len(), 1, "the room ends with exactly one live actor");
}

/// A terminal projection that is never acknowledged expires: after
/// `MINE_TERMINAL_TICKS` delivery passes the `Destroy` follows regardless,
/// so an owner stream that keeps losing the chunk still retires the actor.
#[test]
fn unacknowledged_mine_terminal_expires_within_the_bounded_window() {
    use crate::script_snapshot_wire::StaticSceneBaseline;
    use crate::script_wire::{Value as ScriptValue, Variables};

    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    simulation.fixture_deploy_mine(id, [0.0; 3], 100);
    let actor = simulation.live_mines()[0];
    let graphs =
        GraphStore::from_json(br#"{"version":1,"bodies":{},"missing":[],"graphs":[]}"#).unwrap();
    let codecs = CodecTable::from_json(r#"{"classes":{}}"#).unwrap();
    simulation.config_mut().script_graphs = Some((std::sync::Arc::new(graphs), 0));
    simulation.set_script_codecs(std::sync::Arc::new(codecs));
    let (graphs, codecs) = simulation.script_graphs_and_codecs_owned().unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let wire = 0xa000_0303;
    let snapshot = ProjectedSnapshot::scene(
        actor.entity,
        Variables::from([(41, ScriptValue::Entity(1))]),
    );
    let baseline = StaticSceneBaseline {
        payload: encoder.full(&snapshot).unwrap(),
        snapshot,
    };
    let mut delivery = WorldDelivery::new(OWNER);
    delivery.started = Some(FIRST_TICK);
    delivery.created.insert(OWNER);
    delivery.set_controller_data(100);
    delivery.created.insert(wire);
    let view = MineView {
        actor: actor.entity,
        generation: actor.generation,
        wire,
        create_sent: true,
        records_in_flight: 0,
        owner_view: true,
        terminal_pending: false,
        terminal_acked: false,
        terminal_submitted_at: None,
        terminal_noack_at: 0,
        notice_position_bits: [0; 3],
        notice_team: 0,
        notice_definition: 0,
    };
    delivery.mine_seen.insert(actor.entity, view);
    show_fixture_mine(&mut simulation, actor.entity, baseline.clone());
    delivery
        .present_mine_baseline(view, &baseline, &encoder)
        .unwrap();
    let shown = delivery.ready()[0].tracked();
    delivery.sent(&[0]);
    delivery.acknowledge(outcome(shown, true), Duration::ZERO);
    simulation.damage_barrier_or_deployable(
        actor.entity,
        false,
        50.0,
        0xa000_0201,
        120,
        Duration::ZERO,
    );
    delivery.sync_mines(&mut simulation).unwrap();
    let terminal = delivery
        .ready()
        .into_iter()
        .map(|item| item.tracked())
        .find(|record| record.update.chunk.is_some())
        .expect("the terminal projection goes out once");
    delivery.sent(&[0]);
    // Loss, once: the projection is in flight and the no-acknowledgement
    // bound (3000 ms from the pass that first saw the retirement) now runs
    // on the room clock. The chunk stays resendable for the whole window.
    delivery.acknowledge(outcome(Arc::clone(&terminal), false), Duration::ZERO);
    for pass in 1..188 {
        crate::game_combat::mine_room::fixture_clock(&mut simulation.world, pass * 16);
        delivery.sync_mines(&mut simulation).unwrap();
        assert!(
            !delivery
                .ready()
                .iter()
                .any(|item| matches!(item.record.update.operation, Some(Operation::Destroy))),
            "the Destroy is withheld below the no-acknowledgement bound (frame {pass})"
        );
    }
    // First grid tick at or past 3000 ms: the expired terminal rides out one
    // last time beside the `Destroy` (same authored callout serials,
    // resend-eligible), exactly like the contract's lost lane in the matrix.
    crate::game_combat::mine_room::fixture_clock(&mut simulation.world, 3008);
    delivery.sync_mines(&mut simulation).unwrap();
    let ready: Vec<_> = delivery
        .ready()
        .into_iter()
        .map(|item| item.tracked())
        .collect();
    let destroy = ready
        .iter()
        .find(|record| matches!(record.update.operation, Some(Operation::Destroy)))
        .expect("the no-acknowledgement bound is what releases the Destroy");
    assert_eq!(destroy.update.entity, wire);
    let reframed = ready.iter().any(|record| record.update.chunk.is_some());
    assert!(
        reframed,
        "the expired terminal re-frames beside the Destroy so the notice cannot be lost"
    );
}

#[test]
fn retired_mine_scene_receipts_do_not_advance_reused_wire_stream() {
    use crate::script_snapshot_wire::StaticSceneBaseline;
    use crate::script_wire::{Value as ScriptValue, Variables};

    let graphs =
        GraphStore::from_json(br#"{"version":1,"bodies":{},"missing":[],"graphs":[]}"#).unwrap();
    let codecs = CodecTable::from_json(r#"{"classes":{}}"#).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let source = 0xc018_0001;
    let wire = 0xa000_0303;
    let old = MineView {
        actor: source,
        generation: bevy_ecs::entity::Entity::from_raw(1),
        wire,
        create_sent: true,
        records_in_flight: 0,
        owner_view: false,
        terminal_pending: false,
        terminal_acked: false,
        terminal_submitted_at: None,
        terminal_noack_at: 0,
        notice_position_bits: [0; 3],
        notice_team: 0,
        notice_definition: 0,
    };
    let new = MineView {
        generation: bevy_ecs::entity::Entity::from_raw(2),
        ..old
    };
    let snapshot =
        ProjectedSnapshot::scene(source, Variables::from([(41, ScriptValue::Entity(source))]));
    let baseline = StaticSceneBaseline {
        payload: encoder.full(&snapshot).unwrap(),
        snapshot,
    };
    let mut delivery = WorldDelivery::new(OWNER);
    delivery.started = Some(FIRST_TICK);
    delivery.created.insert(wire);
    delivery.mine_seen.insert(source, old);
    delivery
        .present_mine_baseline(old, &baseline, &encoder)
        .unwrap();
    let old_record = delivery.ready()[0].tracked();
    delivery.sent(&[0]);
    delivery.scene_views.remove(&wire);
    delivery.mine_seen.insert(source, new);
    delivery
        .present_mine_baseline(new, &baseline, &encoder)
        .unwrap();
    let new_record = delivery.ready()[0].tracked();
    delivery.sent(&[0]);
    delivery.acknowledge(outcome(Arc::clone(&old_record), false), Duration::ZERO);
    delivery.acknowledge(outcome(old_record, true), Duration::ZERO);
    assert!(delivery.queued.is_empty());
    assert!(delivery.scene_views[&wire].base().is_none());
    delivery.acknowledge(outcome(new_record, true), Duration::ZERO);
    assert!(delivery.scene_views[&wire].base().is_some());
}

#[test]
fn mine_retirement_after_lost_create_and_late_viewer() {
    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    let setup = |owner| {
        let mut delivery = WorldDelivery::new(owner);
        delivery.started = Some(FIRST_TICK);
        delivery.created.insert(owner);
        delivery.set_controller_data(100);
        delivery
    };
    simulation.fixture_deploy_mine(id, [0.0; 3], 100);
    let actor = simulation.live_mines()[0].entity;
    let mut first = setup(OWNER);
    first.sync_mines(&mut simulation).unwrap();
    let create = first.ready()[0].tracked();
    first.sent(&[0]);
    let mut late = setup(OWNER + 10);
    late.sync_mines(&mut simulation).unwrap();
    assert!(late.mine_seen.contains_key(&actor));
    assert!(matches!(
        late.ready()[0].record.update.operation,
        Some(Operation::Create(_))
    ));

    simulation.fixture_deploy_mine(id, [1.0, 0.0, 0.0], 101);
    first.sync_mines(&mut simulation).unwrap();
    assert!(
        !first
            .ready()
            .iter()
            .any(|r| matches!(r.record.update.operation, Some(Operation::Destroy)))
    );
    first.acknowledge(outcome(create, false), Duration::ZERO);
    let destroy = first
        .ready()
        .into_iter()
        .find(|r| matches!(r.record.update.operation, Some(Operation::Destroy)))
        .expect("resolved lost create releases retirement");
    assert_eq!(destroy.record.update.entity, actor);
    late.sync_mines(&mut simulation).unwrap();
    assert!(!late.mine_seen.contains_key(&actor));
    assert!(
        late.mine_retiring.is_empty(),
        "late viewer never sent the old create"
    );
}

#[test]
fn delayed_mine_updates_cannot_overtake_destroy() {
    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    let mut delivery = WorldDelivery::new(OWNER);
    delivery.started = Some(FIRST_TICK);
    delivery.created.insert(OWNER);
    delivery.set_controller_data(100);
    simulation.fixture_deploy_mine(id, [0.0; 3], 100);
    delivery.sync_mines(&mut simulation).unwrap();
    let create = delivery.ready()[0].tracked();
    let update = delivery.ready()[1].tracked();
    delivery.sent(&[0, 1]);
    delivery.acknowledge(outcome(create, true), Duration::ZERO);
    simulation.fixture_deploy_mine(id, [1.0, 0.0, 0.0], 101);
    delivery.sync_mines(&mut simulation).unwrap();
    assert!(
        !delivery
            .ready()
            .iter()
            .any(|item| matches!(item.record.update.operation, Some(Operation::Destroy))),
        "destroy waits for in-flight update"
    );
    delivery.acknowledge(outcome(update, false), Duration::ZERO);
    assert!(
        delivery
            .ready()
            .iter()
            .any(|item| matches!(item.record.update.operation, Some(Operation::Destroy)))
    );
}

#[test]
fn bot_health_replaces_stale_packets_and_respawn_keeps_creation_order() {
    use crate::{
        game_bots::BOT_ENTITY,
        game_egress::PacketDelivery,
        world::{Create, health},
    };
    let old = BOT_ENTITY;
    let new = old + 1;
    let create = |entity| EntityUpdate {
        entity,
        operation: Some(Operation::Create(Box::new(Create::new(1, vec![])))),
        ..EntityUpdate::default()
    };
    let health_update = |now| EntityUpdate {
        entity: old,
        operation: Some(Operation::Update(vec![health(now, 200.0, 0.0, 0.0)])),
        ..EntityUpdate::default()
    };
    let send = |world: &mut WorldDelivery, index: usize| {
        let ready = &world.ready()[index];
        let record = ready.tracked();
        let queue_index = ready.index;
        world.sent(&[queue_index]);
        record
    };
    let resolve = |world: &mut WorldDelivery, record, arrived| {
        world.acknowledge(
            DeliveryReport {
                requeued_reliable: 0,
                owner_correction: None,
                packets: vec![PacketDelivery {
                    sequence: 0,
                    arrived,
                    records: vec![record],
                }],
            },
            Duration::ZERO,
        );
    };
    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(FIRST_TICK);
    world.bots.insert(old, BotLifetime::Live);
    world.push(Record {
        update: create(old),
        delivery: Delivery::BotCreate { after: None },
    });
    world.queue_health(health_update(160.0));
    assert_eq!(world.ready().len(), 1);
    assert!(!world.identity_ready(old));
    let spawn = send(&mut world, 0);
    assert!(world.ready().is_empty());
    resolve(&mut world, spawn, true);
    assert!(world.identity_ready(old));

    let earlier_health = send(&mut world, 0);
    world.queue_health(health_update(0.0));
    resolve(&mut world, earlier_health, false);
    let ready = world.ready();
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].record.update, health_update(0.0));
    let terminal = send(&mut world, 0);
    resolve(&mut world, Arc::clone(&terminal), false);
    assert!(world.health_pending(old));
    let terminal_retry = send(&mut world, 0);
    assert!(Arc::ptr_eq(&terminal, &terminal_retry));
    resolve(&mut world, terminal_retry, true);
    assert!(!world.health_pending(old));

    world.replace_bot(BotReplacement {
        retired: old,
        created: create(new),
        waits_for_presentation: false,
    });
    assert!(!world.identity_ready(old));
    let ready = world.ready();
    assert_eq!(
        ready
            .iter()
            .map(|item| item.record.update.entity)
            .collect::<Vec<_>>(),
        [old, new]
    );
    let destroy = send(&mut world, 0); // the datagram only had room for the destroy
    assert!(world.ready().is_empty());
    resolve(&mut world, destroy, false);
    let retry = send(&mut world, 0);
    resolve(&mut world, retry, true);
    let replacement = send(&mut world, 0);
    assert_eq!(replacement.update.entity, new);
    resolve(&mut world, replacement, true);
    resolve(&mut world, terminal, false);
    world.queue_health(health_update(120.0));
    assert!(world.ready().is_empty());
    assert!(!world.identity_ready(old));
    assert!(world.identity_ready(new));
}

#[test]
fn sparse_vm_work_retains_the_reference_release_and_timer_tail() {
    use BodyStep::{UnposedBoundary, UnposedTimer};
    assert_eq!(ScriptGap::before(100, 101).count(), 0);
    assert_eq!(
        ScriptGap::before(100, 102).collect::<Vec<_>>(),
        [(101, UnposedBoundary)]
    );
    assert_eq!(
        ScriptGap::before(100, 104).collect::<Vec<_>>(),
        [
            (101, UnposedBoundary),
            (102, UnposedTimer),
            (103, UnposedBoundary),
        ]
    );
    let frames = ScriptGap::before(100, 500).collect::<Vec<_>>();
    assert_eq!(frames.len(), 258);
    assert_eq!(frames[0], (101, UnposedBoundary));
    assert!(
        frames[1..257]
            .iter()
            .copied()
            .eq((243..499).map(|frame| (frame, UnposedTimer)))
    );
    assert_eq!(frames[257], (499, UnposedBoundary));
}

#[test]
fn enemy_observer_waits_for_identity_and_retries_the_exact_baseline() {
    use crate::{
        game_combat::RoomSimulation,
        script_enemy::{EnemySpawn, fixture},
        script_snapshot_wire::SceneProjection,
        script_wire::Variables,
    };
    let (graphs, codecs, definition, request) = fixture(false);
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let entity = room
        .create_enemy(EnemySpawn {
            graphs: Arc::clone(&graphs),
            codecs: Arc::clone(&codecs),
            definition: &definition,
            request: &request,
            mode: 0x0230_0000_0000_019f,
            mode_variables: Arc::new(Variables::new()),
            tick: 1000,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap();
    let mut script = Component::start(
        Arc::clone(&graphs),
        entity,
        Variables::new(),
        vec![Root::new(1, 42)],
        1000,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let mut world = WorldDelivery::new(0xa000_0100);
    world.started = Some(1000);
    world.create_bot(room.take_created().pop().unwrap());
    world
        .present_scene_script(SceneProjection {
            snapshot: script.snapshot().unwrap(),
            encoder: SnapshotEncoder::new(&graphs, &codecs),
        })
        .unwrap();
    assert_eq!(world.ready().len(), 1);
    let create = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    assert!(world.ready().is_empty());
    world.acknowledge(outcome(create, true), Duration::ZERO);
    assert_eq!(world.ready().len(), 1);
    let baseline = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    script
        .set_entity_variable(
            12345,
            crate::script_wire::Value::Integer(5),
            &mut EmptyWorld,
        )
        .unwrap();
    world
        .present_scene_script(SceneProjection {
            snapshot: script.snapshot().unwrap(),
            encoder: SnapshotEncoder::new(&graphs, &codecs),
        })
        .unwrap();
    assert!(world.ready().is_empty());
    world.acknowledge(outcome(Arc::clone(&baseline), false), Duration::ZERO);
    assert!(Arc::ptr_eq(&baseline, &world.ready()[0].tracked()));
    world.sent(&eligible(&world));
    world.acknowledge(outcome(baseline, true), Duration::ZERO);
    world
        .present_scene_script(SceneProjection {
            snapshot: script.snapshot().unwrap(),
            encoder: SnapshotEncoder::new(&graphs, &codecs),
        })
        .unwrap();
    let delta = world.ready()[0].tracked();
    assert!(matches!(delta.delivery, Delivery::SceneScript { last: 2 }));
    world.sent(&eligible(&world));
    world.acknowledge(outcome(delta, true), Duration::ZERO);
    world
        .present_scene_script(SceneProjection {
            snapshot: script.snapshot().unwrap(),
            encoder: SnapshotEncoder::new(&graphs, &codecs),
        })
        .unwrap();
    assert!(world.ready().is_empty());
    assert!(world.scene_views[&entity].base().is_some());
    world.clear();
    assert!(world.scene_views.is_empty());
}

/// The observer clean-frame fast path returns only while this viewer's
/// acknowledged actor-identity table is unchanged as well: a create
/// acknowledgement moves the table without moving the snapshot revision,
/// and the next projection must re-resolve the actor reference.
#[test]
fn observer_clean_frames_skip_until_actor_identities_move() {
    use crate::{
        game_combat::RoomSimulation,
        script_enemy::{EnemySpawn, fixture},
        script_snapshot_wire::SceneProjection,
        script_wire::Variables,
    };
    let (graphs, codecs, definition, request) = fixture(false);
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let entity = room
        .create_enemy(EnemySpawn {
            graphs: Arc::clone(&graphs),
            codecs: Arc::clone(&codecs),
            definition: &definition,
            request: &request,
            mode: 0x0230_0000_0000_019f,
            mode_variables: Arc::new(Variables::new()),
            tick: 1000,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap();
    let mut script = Component::start(
        Arc::clone(&graphs),
        entity,
        Variables::new(),
        vec![Root::new(1, 42)],
        1000,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let mut world = WorldDelivery::new(0xa000_0100);
    world.started = Some(1000);
    world.create_bot(room.take_created().pop().unwrap());
    let project = |world: &mut WorldDelivery, script: &Component| {
        world
            .present_scene_script(SceneProjection {
                snapshot: script.snapshot().unwrap(),
                encoder: SnapshotEncoder::new(&graphs, &codecs),
            })
            .unwrap();
    };
    project(&mut world, &script);
    let create = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    world.acknowledge(outcome(create, true), Duration::ZERO);
    let baseline = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    world.acknowledge(outcome(baseline, true), Duration::ZERO);
    // The scene names a deployed actor the viewer cannot see yet: the
    // reference resolves to zero and rides the delta.
    script
        .set_entity_variable(
            12345,
            crate::script_wire::Value::Entity(0xc018_0001),
            &mut EmptyWorld,
        )
        .unwrap();
    project(&mut world, &script);
    let delta = world.ready()[0].tracked();
    assert!(matches!(delta.delivery, Delivery::SceneScript { last: 2 }));
    world.sent(&eligible(&world));
    world.acknowledge(outcome(delta, true), Duration::ZERO);
    project(&mut world, &script);
    assert!(world.ready().is_empty());
    assert_eq!(
        world.observer_clean_identities.get(&entity),
        Some(&Default::default()),
        "the clean frame is marked against the empty identity table"
    );
    // Unchanged table: the next clean frame keeps producing no traffic.
    project(&mut world, &script);
    assert!(world.ready().is_empty());
    // The viewer acknowledges the actor create. The table moves while the
    // snapshot revision does not, so the next pass must re-resolve.
    let view = MineView {
        actor: 0xc018_0001,
        generation: bevy_ecs::entity::Entity::from_raw(7),
        wire: 0xa000_0303,
        create_sent: true,
        records_in_flight: 0,
        owner_view: false,
        terminal_pending: false,
        terminal_acked: false,
        terminal_submitted_at: None,
        terminal_noack_at: 0,
        notice_position_bits: [0; 3],
        notice_team: 0,
        notice_definition: 0,
    };
    world.mine_seen.insert(0xc018_0001, view);
    world.created.insert(0xa000_0303);
    project(&mut world, &script);
    assert_eq!(
        world.ready().len(),
        1,
        "an identity transition must reproject even at an unchanged revision"
    );
    let rekeyed = world.ready()[0].tracked();
    assert!(matches!(rekeyed.delivery, Delivery::SceneScript { .. }));
    world.sent(&eligible(&world));
    world.acknowledge(outcome(rekeyed, true), Duration::ZERO);
    project(&mut world, &script);
    assert!(world.ready().is_empty());
    assert_eq!(
        world.observer_clean_identities.get(&entity).cloned(),
        Some(std::collections::BTreeSet::from([(
            0xc018_0001,
            0xa000_0303
        )])),
        "the clean frame now rides the moved table"
    );
    project(&mut world, &script);
    assert!(world.ready().is_empty());
    world.clear();
    assert!(world.observer_clean_identities.is_empty());
}

#[test]
fn bot_practice_nameplates_wait_for_mode_and_body_acknowledgments() {
    use crate::{
        script_codecs::CodecTable,
        script_graph::GraphStore,
        script_snapshot_wire::{FIXTURE_CODECS, SceneProjection, View},
        script_wire::Variables,
    };

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/npc-nameplate-staged-admission-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["case_id"], "npc-nameplate-staged-admission-v1");
    let expected = |key: &str| contract["expected"][key].as_bool().unwrap();
    let mk_graph = |index: u32| {
        serde_json::json!({
            "index": index,
            "items": 2,
            "nodes": [
                {
                    "pos": 0,
                    "class": "STUStatescriptEntry",
                    "uid": 0,
                    "rid": 0,
                    "remote": -1,
                    "state": null,
                    "client_only": false,
                    "server_only": false,
                    "fields": {
                        "m_2BBEEAB8": false,
                        "m_ADEB6E05": false,
                        "m_outPlug": { "$": "Plug", "links": [[1, "m_beginPlug"]], "m_FF3DAF1E": [] }
                    }
                },
                {
                    "pos": 1,
                    "class": "STUStatescriptState",
                    "uid": 1,
                    "rid": 1,
                    "remote": 0,
                    "state": 0,
                    "client_only": false,
                    "server_only": false,
                    "fields": {
                        "m_2BBEEAB8": true,
                        "m_ADEB6E05": false
                    }
                }
            ],
            "states": [1],
            "entries": [0],
            "remote": [1],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": { "m_9CEC6985": ["0x0D800000000001A4"] },
            "header": {
                "m_nodesBitCount": 4,
                "m_statesBitCount": 4,
                "m_remoteSyncNodesBitCount": 4,
                "m_syncVarsBitCount": 4
            }
        })
    };
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "graphs": [mk_graph(0x0c18), mk_graph(0x0d24)],
        "bodies": {}
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = CodecTable::from_json(FIXTURE_CODECS).unwrap();
    let bot_create = |entity| crate::world::EntityUpdate {
        entity,
        operation: Some(crate::world::Operation::Create(Box::new(
            crate::world::Create::new(1, vec![]),
        ))),
        ..Default::default()
    };

    let live_entity = 0x8000_0001;
    let dead_entity = 0x8000_0002;
    let later_live_entity = 0x8000_0003;
    let live_script = Component::start(
        Arc::clone(&graphs),
        live_entity,
        Variables::new(),
        vec![Root::new(1, 0x0c18), Root::new(2, 0x0d24)],
        1000,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let dead_script = Component::start(
        Arc::clone(&graphs),
        dead_entity,
        Variables::new(),
        vec![Root::new(1, 0x0c18), Root::new(2, 0x0d24)],
        1000,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let with_parent = |script: &Component| {
        let mut snapshot = script.snapshot().unwrap().clone();
        snapshot.instances.get_mut(&2).unwrap().parent = Some((1, 0));
        snapshot
    };
    let live = with_parent(&live_script);
    let dead = with_parent(&dead_script);
    let mut later_live = live.clone();
    later_live.entity = later_live_entity;

    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(1000);
    assert!(!world.mode_ready());

    // Live bot before mode_ready(): 0x0D24 is stripped from its initial observer baseline.
    world.create_bot(bot_create(live_entity));
    world.create_bot(bot_create(dead_entity));
    world.create_bot(bot_create(later_live_entity));
    let creates: Vec<_> = world.ready().iter().map(|r| r.tracked()).collect();
    world.sent(&eligible(&world));
    for record in creates {
        world.acknowledge(outcome(record, true), Duration::ZERO);
    }

    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let full = encoder.project(&live, View::Observer).unwrap();
    assert!(full.has_graph(0x0c18));
    assert!(full.has_graph(0x0d24));

    world
        .present_scene_script_with_dead(
            SceneProjection {
                snapshot: &live,
                encoder: SnapshotEncoder::new(&graphs, &codecs),
            },
            false,
            None,
        )
        .unwrap();
    let live_base_record = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    world.acknowledge(outcome(live_base_record, true), Duration::ZERO);
    let (_, live_base) = world.scene_views[&live_entity].base().unwrap();
    assert!(live_base.has_graph(0x0c18));
    assert!(!live_base.has_graph(0x0d24));

    // Once mode_ready() flips true, a live bot can stage the introduction.
    // Death before transmission supersedes that pending projection.
    let mode_chunk = world.mode.full(&crate::bits::BitWriter::new()).unwrap();
    assert!(world.mode.arrived(mode_chunk.last));
    assert!(world.mode_ready());

    world
        .present_scene_script_with_dead(
            SceneProjection {
                snapshot: &live,
                encoder: SnapshotEncoder::new(&graphs, &codecs),
            },
            false,
            None,
        )
        .unwrap();
    let live_delta_record = world.ready()[0].tracked();
    world
        .present_scene_script_with_dead(
            SceneProjection {
                snapshot: &live,
                encoder: SnapshotEncoder::new(&graphs, &codecs),
            },
            true,
            None,
        )
        .unwrap();
    assert_eq!(
        world
            .ready()
            .iter()
            .any(|record| Arc::ptr_eq(&live_delta_record, &record.tracked())),
        expected("unsent_introduction_remains_queued_after_death")
    );
    let (_, live_after) = world.scene_views[&live_entity].base().unwrap();
    assert!(!live_after.has_graph(0x0d24));

    // Mode was ready before this bot's first script frame. Its parent still
    // needs an ACK before the nameplate can use that baseline.
    let present = |world: &mut WorldDelivery, snapshot: &crate::script_init::Snapshot| {
        world
            .present_scene_script_with_dead(
                SceneProjection {
                    snapshot,
                    encoder: SnapshotEncoder::new(&graphs, &codecs),
                },
                false,
                None,
            )
            .unwrap();
    };
    present(&mut world, &later_live);
    let parent_full = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    present(&mut world, &later_live);
    assert!(world.ready().is_empty());
    world.acknowledge(outcome(parent_full, true), Duration::ZERO);
    let (_, later_base) = world.scene_views[&later_live_entity].base().unwrap();
    assert!(later_base.has_graph(0x0c18));
    assert_eq!(
        later_base.has_graph(0x0d24),
        expected("parent_baseline_has_nameplate")
    );

    let unrelated = u32::try_from(
        contract["input"]["concurrent_entity_variable"]
            .as_u64()
            .unwrap(),
    )
    .unwrap();
    later_live
        .variables
        .insert(unrelated, crate::script_wire::Value::Bool(true));
    present(&mut world, &later_live);
    let nameplate = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    if contract["input"]["lost_introduction"].as_bool().unwrap() {
        world.acknowledge(outcome(Arc::clone(&nameplate), false), Duration::ZERO);
        assert!(Arc::ptr_eq(&nameplate, &world.ready()[0].tracked()));
        world.sent(&eligible(&world));
    }
    world.acknowledge(outcome(nameplate, true), Duration::ZERO);
    let (_, staged) = world.scene_views[&later_live_entity].base().unwrap();
    assert_eq!(
        staged.has_graph(0x0d24),
        expected("introduction_has_nameplate")
    );
    assert_eq!(
        staged.entity_variables().contains_key(&unrelated),
        expected("introduction_has_concurrent_entity_variable")
    );

    present(&mut world, &later_live);
    let changes = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    world.acknowledge(outcome(changes, true), Duration::ZERO);
    let (_, caught_up) = world.scene_views[&later_live_entity].base().unwrap();
    assert_eq!(
        caught_up.entity_variables().contains_key(&unrelated),
        expected("following_delta_has_concurrent_entity_variable")
    );

    world
        .present_scene_script_with_dead(
            SceneProjection {
                snapshot: &later_live,
                encoder: SnapshotEncoder::new(&graphs, &codecs),
            },
            true,
            None,
        )
        .unwrap();
    let retirement = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    world.acknowledge(outcome(Arc::clone(&retirement), false), Duration::ZERO);
    assert!(Arc::ptr_eq(&retirement, &world.ready()[0].tracked()));
    world.sent(&eligible(&world));
    world.acknowledge(outcome(retirement, true), Duration::ZERO);
    let (_, corpse) = world.scene_views[&later_live_entity].base().unwrap();
    assert!(corpse.has_graph(0x0c18));
    assert_eq!(
        corpse.has_graph(0x0d24),
        expected("acknowledged_nameplate_survives_death_delta")
    );

    // An already-dead bot without a prior 0x0D24 never gets one even after mode_ready().
    world
        .present_scene_script_with_dead(
            SceneProjection {
                snapshot: &dead,
                encoder: SnapshotEncoder::new(&graphs, &codecs),
            },
            true,
            None,
        )
        .unwrap();
    let dead_base_record = world.ready()[0].tracked();
    world.sent(&eligible(&world));
    world.acknowledge(outcome(dead_base_record, true), Duration::ZERO);
    let (_, dead_base) = world.scene_views[&dead_entity].base().unwrap();
    assert!(dead_base.has_graph(0x0c18));
    assert_eq!(
        dead_base.has_graph(0x0d24),
        expected("dead_baseline_has_nameplate")
    );
}

#[test]
fn gate_voice_anchor_waits_for_the_placeable_acknowledgment() {
    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(1001);
    let gate = 0x8000_0032;
    let notice = crate::game_combat_messages::CombatNotice::Voice {
        anchor: gate,
        speaker: GAME_MODE_ENTITY,
        listener: OWNER | 1,
        stimulus: 0x0ee0_0000_0000_06c7,
        line: 0x0760_0000_0000_8c71,
    };
    let identity = notice.required_identity().unwrap();
    let placeable = Arc::new(Record::baseline(EntityUpdate {
        entity: gate,
        operation: Some(Operation::Placeable(0x32)),
        ..EntityUpdate::default()
    }));
    world.acknowledge(outcome(Arc::clone(&placeable), false), Duration::ZERO);
    assert!(!world.identity_ready(identity));
    world.acknowledge(outcome(placeable, true), Duration::ZERO);
    assert!(world.identity_ready(identity));
}
