use super::*;

#[test]
fn rejected_owner_replacements_preserve_body_and_input_progress() {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum FactoryOutcome {
        FactoryError,
        WrongEntity,
        InvalidInitialEncoding,
        InvalidObserverProjection,
        Ready,
    }
    #[derive(serde::Deserialize)]
    struct Input {
        active_hero: u64,
        candidate_hero: u64,
        active_wire_suffix: u32,
        active_generation: u64,
        factory_outcomes: Vec<FactoryOutcome>,
        observer_graph: serde_json::Value,
    }
    #[derive(serde::Deserialize)]
    struct Expected {
        candidate_wire_suffix: u32,
        successful_generation: u64,
        successful_controller_increment: u32,
    }
    #[derive(serde::Deserialize)]
    struct Contract {
        schema_version: u32,
        input: Input,
        expected: Expected,
    }

    use crate::bits::BitWriter;
    use crate::game_combat::PlayerBodyEvent;
    use crate::game_heroes::HeroCatalog;
    use crate::script_codecs::PayloadError;
    use crate::script_init::StateKind;
    use crate::script_snapshot_wire::SnapshotError;
    use crate::script_wire::{Value as ScriptValue, WireError};

    let Contract {
        schema_version,
        input,
        expected,
    } = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-admission-transaction-v1.json"
    ))
    .unwrap();
    assert_eq!(schema_version, 1);
    let heroes = HeroCatalog::from_json(
        &serde_json::json!({
            format!("0x{:016X}", input.active_hero): {
                "name": "Active fixture", "class": "Damage", "body": "0x0000000000007110",
            },
            format!("0x{:016X}", input.candidate_hero): {
                "name": "Candidate fixture", "class": "Damage", "body": "0x0000000000007120",
            },
        })
        .to_string(),
    )
    .unwrap();
    let mut scene = PreparedScene::fixture_for_owner_admission(heroes);
    let candidate_wire = OWNER | expected.candidate_wire_suffix;
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(FIRST_TICK);
    world.created.insert(OWNER);
    world.input.processed = Some(FIRST_TICK);
    world.select_open = true;
    world
        .controller
        .full_owner(FIRST_TICK, |_| Ok(BitWriter::new()))
        .unwrap();
    world.controller.arrived(1);
    let active = BodyId {
        entity: OWNER | input.active_wire_suffix,
        generation: input.active_generation,
    };
    activate_script(
        &mut world,
        scene.simulation_mut(),
        active,
        input.active_hero,
        Arc::default(),
    );
    world.bound = Some(active);
    world.created.insert(active.entity);
    assert!(scene.simulation_mut().take_player_events().is_empty());

    let attempt_count = input.factory_outcomes.len();
    assert!(attempt_count > 1);
    let factory = Arc::new(Mutex::new(VecDeque::from(input.factory_outcomes)));
    let factory_input = Arc::clone(&factory);
    let candidate_hero = input.candidate_hero;
    let observer_graph = u32::try_from(input.observer_graph["index"].as_u64().unwrap()).unwrap();
    let observer_graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&serde_json::json!({
                "version": 1, "bodies": {}, "missing": [], "graphs": [input.observer_graph],
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    scene.owner_body_factory = Some(Arc::new(move |hero, spawn, _| {
        assert_eq!((hero.guid, spawn.entity), (candidate_hero, candidate_wire));
        let outcome = factory_input.lock().unwrap().pop_front().unwrap();
        let entity = match outcome {
            FactoryOutcome::FactoryError => return Err(io::Error::other("fixture start error")),
            FactoryOutcome::WrongEntity => spawn.entity + 1,
            _ => spawn.entity,
        };
        let mut runtime = synthetic_owner(entity, spawn.frame, Arc::default());
        if let FactoryOutcome::InvalidInitialEncoding = outcome {
            runtime.component = Component::start(
                Arc::clone(&runtime.graphs),
                entity,
                [(0, ScriptValue::Bool(true))].into_iter().collect(),
                vec![Root::new(1, 42)],
                spawn.frame,
                &mut EmptyWorld,
                MAX_INIT_WORK,
            )
            .unwrap();
            let encoder = runtime.encoder();
            let projected = encoder
                .project(runtime.snapshot().unwrap(), View::Owner)
                .unwrap();
            assert!(matches!(
                encoder.full(&projected),
                Err(SnapshotError::Wire(WireError::InvalidVariable))
            ));
        }
        if let FactoryOutcome::InvalidObserverProjection = outcome {
            runtime.graphs = Arc::clone(&observer_graphs);
            runtime.codecs = CodecTable::from_json(
                r#"{"classes":{"12340001":{"name":"STUStatescriptState","codec":"link",
                    "layout":[],"stec":false,"status":"VERIFIED"}}}"#,
            )
            .unwrap();
            runtime.component = Component::start(
                Arc::clone(&runtime.graphs),
                entity,
                Default::default(),
                vec![Root::new(1, observer_graph)],
                spawn.frame,
                &mut EmptyWorld,
                MAX_INIT_WORK,
            )
            .unwrap();
            let mut snapshot = runtime.component.snapshot().unwrap().clone();
            let source = snapshot
                .instances
                .get_mut(&1)
                .unwrap()
                .states
                .get_mut(&0)
                .unwrap();
            assert!(source.active);
            source.kind = StateKind::Registered { next: Some((1, 1)) };
            runtime.snapshot_override = Some(snapshot);

            let snapshot = runtime.snapshot().unwrap();
            let encoder = runtime.encoder();
            let owner = encoder.project(snapshot, View::Owner).unwrap();
            let baseline = encoder
                .queue_full(&mut BodyStream::new(entity), &owner)
                .unwrap();
            let packet = frame(u32::MAX, u32::MAX, &[], &[], &[&baseline.update]).unwrap();
            assert!(packet.len() <= MAX_PAYLOAD);
            assert!(matches!(
                encoder.project(snapshot, View::Observer),
                Err(SnapshotError::Payload { site, source: PayloadError::Field(field) })
                    if site.instance == 1 && site.graph == observer_graph && site.state == 0
                        && field == "link"
            ));
        }
        Ok(Some(Box::new(runtime)))
    }));
    let controller_data = world.controller.latest_data();
    let controller_frame = world.controller.command_frame();

    for remaining in (1..attempt_count).rev() {
        world.queue_game_message(FIRST_TICK, Duration::ZERO, pick_hero(OWNER, candidate_hero));
        assert_eq!(
            world
                .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
                .unwrap(),
            (1, false)
        );
        assert_eq!(factory.lock().unwrap().len(), remaining);
        assert_eq!(world.body.unwrap().id, active);
        assert_eq!(world.body_script.as_ref().unwrap().id, active);
        assert_eq!(world.bound, Some(active));
        assert!(world.select_open);
        assert!(world.created.contains(&active.entity));
        assert_eq!(world.next_body(Duration::ZERO), Some(candidate_wire));
        assert!(world.queued.is_empty());
        assert_eq!(world.controller.latest_data(), controller_data);
        assert_eq!(world.controller.command_frame(), controller_frame);
        assert!(scene.simulation_mut().take_player_events().is_empty());
        let active_state = scene.simulation().player_body_by_owner(OWNER).unwrap();
        assert_eq!(active_state.id, active);
        assert!(active_state.runtime.is_some());
    }

    let command_frame = FIRST_TICK + 1;
    world.queue_commands(command_frame, &[forward(command_frame)]);
    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (1, false)
    );
    assert_eq!(world.input.processed, Some(command_frame));
    assert_eq!(world.body_script.as_ref().unwrap().frame, command_frame);
    assert_eq!(
        scene.simulation().player_body(active).unwrap().frame,
        command_frame
    );

    world.queue_game_message(
        command_frame,
        Duration::ZERO,
        pick_hero(OWNER, candidate_hero),
    );
    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (1, false)
    );
    assert!(factory.lock().unwrap().is_empty());
    let replacement = BodyId {
        entity: candidate_wire,
        generation: expected.successful_generation,
    };
    assert_eq!(world.body.unwrap().id, replacement);
    assert_eq!(world.body_script.as_ref().unwrap().id, replacement);
    assert_eq!(
        world.controller.latest_data(),
        controller_data + expected.successful_controller_increment
    );
    assert!(scene.simulation().player_body(active).is_none());
    assert!(
        scene
            .simulation()
            .player_body(replacement)
            .unwrap()
            .runtime
            .is_some()
    );
    assert!(matches!(
        scene.simulation_mut().take_player_events().as_slice(),
        [PlayerBodyEvent::Retired { id: retired, .. }, PlayerBodyEvent::Created { id: created, .. }]
            if *retired == active && *created == replacement
    ));
}

#[test]
fn projectile_retirement_retries_destroys_and_ignores_stale_confirmations() {
    use crate::script_init::ShotEvent;

    const DEFINITION: u64 = 0x0400_0000_0000_072c;
    let id = avatar(1, 1);
    let mut world = WorldDelivery::new(OWNER);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    world.started = Some(100);
    activate_script(&mut world, &mut simulation, id, SOLDIER, Arc::default());
    let leases = ProjectileLeases::new(0, 100, [DEFINITION]).unwrap();
    let alias = leases.entity(DEFINITION, 101, 0).unwrap();
    let mut projectiles = OwnerProjectiles::new(id.entity, leases);
    let token = projectiles
        .admit(
            ShotEvent {
                entity: id.entity,
                instance: 1,
                graph: 42,
                raw_state: 0,
                frame: 101,
                time_ms: 101 * FRAME_MS,
                activation: 1,
                activation_ms: 101 * FRAME_MS,
                ordinal: 0,
            },
            DEFINITION,
            125,
        )
        .unwrap();
    let confirmation = projectiles.advance(133);
    world.body_script.as_mut().unwrap().projectiles = Some(projectiles);
    world.queue_projectiles(id, confirmation).unwrap();
    let old = Arc::clone(&world.queued[0]);
    assert!(
        matches!(old.delivery, Delivery::ProjectileConfirm { id: source, token: key }
            if source == id && key == token)
    );
    assert!(eligible(&world).is_empty());
    world.created.insert(id.entity);
    world.bound = Some(id);
    assert_eq!(eligible(&world), [0]);
    world.sent(&[0]);

    world.cancel_body_script(Some(&mut simulation));
    activate_script(
        &mut world,
        &mut simulation,
        avatar(2, 2),
        SOLDIER,
        Arc::default(),
    );
    world.acknowledge(outcome(old, false), Duration::ZERO);
    let destroy = Arc::clone(&world.queued[0]);
    assert_eq!(world.queued.len(), 1);
    assert_eq!(destroy.update.entity, alias);
    assert!(destroy.update.ch2.is_none());
    assert!(matches!(destroy.update.operation, Some(Operation::Destroy)));
    world.sent(&[0]);
    world.acknowledge(outcome(Arc::clone(&destroy), false), Duration::ZERO);
    assert_eq!(world.queued.len(), 1);
    world.sent(&[0]);
    world.acknowledge(outcome(destroy, true), Duration::ZERO);
    assert!(world.queued.is_empty());
    assert!(world.projectile_destroys.is_empty());
}

#[test]
fn admitted_owner_projectile_preserves_gravity_and_expiry_blast() {
    use crate::{
        game_hitscan::{HitDefinition, TargetPose},
        projectile_flight::{Blast, ProjectileBallistics, lifted_direction},
        script_init::ShotEvent,
    };
    const DEFINITION: u64 = 0x0400_0000_0000_037d;
    let id = avatar(1, 2);
    let mut world = WorldDelivery::new(OWNER);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    activate_script(&mut world, &mut simulation, id, CASSIDY, Arc::default());
    let script = world.body_script.as_mut().unwrap();
    script.projectiles = Some(OwnerProjectiles::new(
        id.entity,
        ProjectileLeases::new(0, 100, [DEFINITION]).unwrap(),
    ));
    let launches = &mut simulation.player_body_mut(id).unwrap().launches;
    script.launch_projectile(
        PosedProjectile {
            expiry_volley: None,
            stun: crate::game_combat::Stun::from_seconds(0.8),
            hit_effect: Some(crate::script_init::Site {
                entity: id.entity,
                instance: 1,
                graph: 0x01e9,
                node: Some(7),
            }),
            shot: ShotEvent {
                entity: id.entity,
                instance: 1,
                graph: 0x01e9,
                raw_state: 1,
                frame: 101,
                time_ms: 101 * FRAME_MS,
                activation: 1,
                activation_ms: 101 * FRAME_MS,
                ordinal: 0,
            },
            ballistics: ProjectileBallistics {
                speed: 30.0,
                lifetime: 7.0 / 30.0,
                max_distance: None,
                sticks_on_impact: false,
                terrain_rebound: None,
                terrain_radius: 0.0,
                radius: 0.0,
                definition: Some(DEFINITION),
                direct: None,
                blast: Some(Blast {
                    hit: HitDefinition {
                        tags: crate::game_hitscan::DamageTags::EMPTY,
                        amount: 25.0,
                        loadout: None,
                        critical: 1.0,
                        falloff: None,
                    },
                    rings: vec![(3.0, 1.0)],
                    self_damage_scale: 0.0,
                    self_knockback_scale: 0.0,
                    knockback: None,
                    detonate_on_expiry: true,
                }),
            },
            origin: [0.0, 1.55, 0.0],
            direction: lifted_direction([0.0, 0.0, 1.0], 0.05).unwrap(),
            gravity: Some(20.0),
            predicted: true,
            target_policy: Default::default(),
            piercing: false,
            impact_spawn: None,
            mine: None,
            post_bounce_fuse: None,
            sticky_delay: None,
            direct_effect: None,
            blast_effect: None,
            direct_knockback: None,
            presentation: None,
        },
        launches,
    );
    let (_, mut launches) = world.take_projectile_launches(&mut simulation).unwrap();
    let [launch] = launches.as_mut_slice() else {
        panic!("one admitted flight")
    };
    assert_eq!(launch.stun.unwrap().ticks, 50);
    let targets = [(
        42,
        TargetPose {
            feet: [2.0, 0.0, 7.0],
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
    )];
    let mut headings = Vec::new();
    let end = (1..=30)
        .find_map(|tick| {
            launch
                .flight
                .advance(tick, &targets, |_, direction, _| {
                    headings.push(direction[1]);
                    Ok(None)
                })
                .unwrap()
        })
        .expect("range-end blast");
    assert!(end.expired);
    assert!(
        headings.iter().any(|y| *y < -0.05),
        "gravity was lost at admission"
    );
    assert_eq!(
        end.impacts
            .iter()
            .map(|hit| (hit.entity, hit.damage))
            .collect::<Vec<_>>(),
        [(42, 25.0)]
    );
}

#[test]
fn room_flight_outcomes_release_only_the_current_owner_alias() {
    use crate::{projectile_flight::ProjectileBallistics, script_init::ShotEvent};

    const DEFINITION: u64 = 0x0400_0000_0000_072c;
    let id = avatar(1, 2);
    for completed in [false, true] {
        let mut world = WorldDelivery::new(OWNER);
        let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
        world.started = Some(100);
        activate_script(&mut world, &mut simulation, id, SOLDIER, Arc::default());
        let leases = ProjectileLeases::new(0, 100, [DEFINITION]).unwrap();
        let alias = leases.entity(DEFINITION, 101, 0).unwrap();
        let script = world.body_script.as_mut().unwrap();
        script.projectiles = Some(OwnerProjectiles::new(id.entity, leases));
        let launches = &mut simulation.player_body_mut(id).unwrap().launches;
        script.launch_projectile(
            PosedProjectile {
                expiry_volley: None,
                stun: None,
                hit_effect: None,
                gravity: None,
                predicted: true,
                shot: ShotEvent {
                    entity: id.entity,
                    instance: 1,
                    graph: 42,
                    raw_state: 0,
                    frame: 101,
                    time_ms: 101 * FRAME_MS,
                    activation: 1,
                    activation_ms: 101 * FRAME_MS,
                    ordinal: 0,
                },
                ballistics: ProjectileBallistics {
                    speed: 1.0,
                    lifetime: 2.0,
                    max_distance: None,
                    sticks_on_impact: false,
                    terrain_rebound: None,
                    terrain_radius: 0.0,
                    radius: 0.0,
                    definition: Some(DEFINITION),
                    direct: None,
                    blast: None,
                },
                origin: [0.0; 3],
                direction: [1.0, 0.0, 0.0],
                target_policy: Default::default(),
                piercing: false,
                impact_spawn: None,
                mine: None,
                post_bounce_fuse: None,
                sticky_delay: None,
                direct_effect: None,
                blast_effect: None,
                direct_knockback: None,
                presentation: None,
            },
            launches,
        );
        let (owner, launches) = world.take_projectile_launches(&mut simulation).unwrap();
        assert_eq!(owner, id);
        let [launch] = launches.as_slice() else {
            panic!("one accepted flight");
        };
        let token = launch.token;
        assert!(
            world
                .take_projectile_launches(&mut simulation)
                .unwrap()
                .1
                .is_empty()
        );
        world
            .finish_projectiles(avatar(1, 1), 133, vec![FlightOutcome::Failed(token)])
            .unwrap();
        assert!(world.queued.is_empty());

        world.finish_projectiles(id, 133, Vec::new()).unwrap();
        let confirm = Arc::clone(&world.queued[0]);
        assert_eq!(confirm.update.entity, alias);
        assert!(matches!(
            confirm.delivery,
            Delivery::ProjectileConfirm { .. }
        ));
        world.created.insert(id.entity);
        world.bound = Some(id);
        world.sent(&[0]);
        world.acknowledge(outcome(confirm, true), Duration::ZERO);

        let finished = if completed {
            FlightOutcome::Ended {
                token,
                travelled: 34.25 * TICK_PERIOD.as_secs_f64(),
                impact: true,
                point: None,
                authoritative_explosion: false,
                impact_count: 1,
            }
        } else {
            FlightOutcome::Failed(token)
        };
        world.finish_projectiles(id, 134, vec![finished]).unwrap();
        if completed {
            world.finish_projectiles(id, 137, Vec::new()).unwrap();
            assert!(world.queued.is_empty());
            world.finish_projectiles(id, 138, Vec::new()).unwrap();
        }
        let [release] = world.queued.as_slice() else {
            panic!("one predicted alias retirement");
        };
        assert_eq!(release.update.entity, alias);
        assert!(matches!(release.update.operation, Some(Operation::Destroy)));
        assert_eq!(release.update.ch2.is_some(), completed);
        if let Some(bits) = &release.update.ch2 {
            let mut reader = BitReader::new(bits.as_bytes());
            assert!(!reader.bit().unwrap());
            assert!(reader.bit().unwrap());
            assert_eq!(reader.var_b().unwrap(), u32::MAX);
            assert_eq!(
                reader.var_b().unwrap(),
                crate::projectile_wire::release_frame(
                    138,
                    crate::projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW
                ) + 1
            );
        }
    }
}

#[test]
fn owner_health_waits_for_creation_and_discards_superseded_lifetimes() {
    use crate::world::{ARMOUR_POOL, POOLS, health, pool, pool_component};

    let id = avatar(1, 1);
    let mut world = WorldDelivery::new(OWNER);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    world.started = Some(100);
    let body_value = body(id);
    world.body = Some(body_value);
    world
        .bodies
        .insert(id.entity, (id.generation, Lifetime::Live));
    let runtime = synthetic_owner(id.entity, 100, Arc::default());
    let pending = Arc::clone(&runtime.health_update);
    world.body_script = Some(BodyScript::new(body_value, 100, None, &runtime).unwrap());
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            body_value.hero,
            empty_mover(),
            Some(Box::new(runtime)),
            100,
            None,
        ))
        .unwrap();
    world.push(record(id.entity, Delivery::CreateBody(id)));

    let mut egress = GameEgress::default();
    let first = health(160.0, 200.0, 50.0, 0.0);
    *pending.lock().unwrap() = Some(first.clone());
    let sent = world
        .send_frame(
            100,
            Vec::new(),
            false,
            Some(&mut simulation),
            &mut egress,
            |_| Ok::<_, ()>(0),
        )
        .unwrap();
    assert_eq!(sent.records, [RecordSource::Queued(0)]);
    assert!(world.health_pending(id.entity));
    assert!(world.ready().is_empty());
    transport_outcome(&mut world, &mut egress, 0, true);

    let old = world.ready()[0].tracked();
    assert_eq!(old.update.operation, Some(Operation::Update(vec![first])));
    world.sent(&[0]);
    let latest = pool_component([
        (0, pool(1, 0, 200.0, 120.0)),
        (ARMOUR_POOL * POOLS, [0; 20]),
    ]);
    *pending.lock().unwrap() = Some(latest.clone());
    let rejected = world.send_frame(
        101,
        Vec::new(),
        false,
        Some(&mut simulation),
        &mut egress,
        |_| Err::<u32, _>(()),
    );
    assert!(matches!(rejected, Err(SendError::Transport(()))));
    world.acknowledge(outcome(Arc::clone(&old), false), Duration::ZERO);
    world.acknowledge(outcome(old, true), Duration::ZERO);
    assert!(world.health_pending(id.entity));
    let mut updates = world
        .ready()
        .into_iter()
        .filter(|item| matches!(item.record.delivery, Delivery::Health { .. }));
    let ready = updates.next().expect("latest health revision");
    assert!(updates.next().is_none());
    let latest_record = ready.tracked();
    assert_eq!(
        latest_record.update.operation,
        Some(Operation::Update(vec![latest]))
    );

    world.sent(&[ready.index]);
    world.body = Some(body(avatar(2, 2)));
    world.cancel_body_script(Some(&mut simulation));
    world.retire_body(id);
    world.remove_stale();
    world.queue_health(latest_record.update.clone());
    world.acknowledge(outcome(latest_record, false), Duration::ZERO);
    assert!(!world.health_pending(id.entity));
    assert!(!world.identity_ready(id.entity));
    let [destroy] = world.queued.as_slice() else {
        panic!("expected only the retired body's destroy record");
    };
    assert!(matches!(destroy.delivery, Delivery::DestroyBody(retired) if retired == id));
}

#[test]
fn body_script_retries_frozen_initial_frames_and_ignores_old_generation_reports() {
    let mut world = WorldDelivery::new(OWNER);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    let id = avatar(1, 1);
    world.started = Some(100);
    activate_script_without_movement_projection(&mut world, &mut simulation, id, 7, Arc::default());
    world.push(record(id.entity, Delivery::CreateBody(id)));
    let mut egress = GameEgress::default();
    assert_eq!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 100, 0)
            .1
            .records,
        [RecordSource::Queued(0)]
    );
    assert!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 100, 1)
            .1
            .records
            .is_empty()
    );
    transport_outcome(&mut world, &mut egress, 0, true);
    let (h0, sent) = transmit(&mut world, Some(&mut simulation), &mut egress, 101, 2);
    assert_eq!(sent.records, [RecordSource::Queued(0)]);
    transport_outcome(&mut world, &mut egress, 2, false);
    assert_eq!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 101, 3).0,
        h0
    );
    transport_outcome(&mut world, &mut egress, 3, true);
    assert_eq!(
        world.body_script.as_ref().unwrap().stream.base().unwrap().0,
        1
    );

    let blocked = transmit(&mut world, Some(&mut simulation), &mut egress, 101, 4).1;
    assert!(blocked.records.is_empty());
    let rays = TriangleIndex::new([]).unwrap();
    let command = forward(101);
    step_player(&mut world, &mut simulation, &rays, id, command);
    assert!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 101, 5)
            .1
            .records
            .is_empty()
    );
    let stream = &world.body_script.as_ref().unwrap().stream;
    assert_eq!(
        stream.pending().map(|(last, ..)| last).collect::<Vec<_>>(),
        [3]
    );
    assert_eq!(stream.command_frame(), 101);

    world.push(record(OWNER, Delivery::Possession(id)));
    assert_eq!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 101, 6)
            .1
            .records,
        [RecordSource::Queued(0)]
    );
    transport_outcome(&mut world, &mut egress, 6, true);
    let (c0, sent) = transmit(&mut world, Some(&mut simulation), &mut egress, 102, 7);
    assert_eq!(sent.records, [RecordSource::Queued(0)]);
    let command = forward(117);
    step_player(&mut world, &mut simulation, &rays, id, command);
    assert!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 102, 8)
            .1
            .records
            .is_empty()
    );
    transport_outcome(&mut world, &mut egress, 7, false);
    assert_eq!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 102, 9).0,
        c0
    );
    transport_outcome(&mut world, &mut egress, 9, true);
    assert_eq!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 117, 10)
            .1
            .records,
        [RecordSource::Queued(0)]
    );
    transport_outcome(&mut world, &mut egress, 10, false);
    assert!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 118, 11)
            .1
            .records
            .is_empty()
    );

    step_player(&mut world, &mut simulation, &rays, id, forward(118));
    assert_eq!(
        transmit(&mut world, Some(&mut simulation), &mut egress, 118, 12)
            .1
            .records,
        [RecordSource::Queued(0)]
    );
    world.cancel_body_script(Some(&mut simulation));
    let reused = avatar(1, 257);
    activate_script(&mut world, &mut simulation, reused, 7, Arc::default());
    transport_outcome(&mut world, &mut egress, 12, true);
    assert_eq!(world.body_script.as_ref().unwrap().stream.last(), 0);
    assert!(world.queued.is_empty());
}

#[test]
fn retirement_waits_for_the_reliable_notice_across_retransmission() {
    let body = avatar(1, 1);
    let other = avatar(2, 1);
    let mut world = WorldDelivery::new(OWNER);
    let mut egress = GameEgress::default();
    world.started = Some(100);
    for id in [body, other] {
        world
            .bodies
            .insert(id.entity, (id.generation, Lifetime::Live));
        world.created.insert(id.entity);
    }
    let notice = egress
        .queue_reliable(crate::game_messages::EncodedMessage::from_bytes(vec![0x42]))
        .unwrap();
    world.track_entity_notice(body.entity, notice);

    world.retire_body(body);
    world.retire_body(other);
    assert!(world.pending_entity_notice(body.entity, &egress));
    let (_, first) = transmit(&mut world, None, &mut egress, 100, 0);
    // The other entity can retire in the same packet that carries the notice.
    assert_eq!(first.records, [RecordSource::Queued(0)]);
    assert_eq!(world.queued.len(), 1);
    assert_eq!(world.queued[0].update.entity, body.entity);

    // Assume the retirement's datagram was lost. Its reliable ordinal is
    // still owed after retransmission, and only the unrelated destroy may retry.
    transport_outcome(&mut world, &mut egress, first.sequence, false);
    let (_, retry) = transmit(&mut world, None, &mut egress, 101, 1);
    assert_eq!(retry.records, [RecordSource::Queued(0)]);
    assert_eq!(world.queued.len(), 1);
    assert_eq!(world.queued[0].update.entity, body.entity);
    assert!(!egress.delivered_through(notice));

    transport_outcome(&mut world, &mut egress, retry.sequence, true);
    assert!(egress.delivered_through(notice));
    let (_, last) = transmit(&mut world, None, &mut egress, 102, 2);
    assert_eq!(last.records, [RecordSource::Queued(0)]);
    assert!(world.queued.is_empty());
}

#[test]
fn command_ack_survives_replacing_a_body_without_a_correction_history() {
    let tick = 100;
    let processed = 125;
    let mut world = WorldDelivery::new(OWNER);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    let mut egress = GameEgress::default();
    world.started = Some(tick);
    activate_script_without_movement_projection(
        &mut world,
        &mut simulation,
        avatar(1, 1),
        7,
        Arc::default(),
    );
    world.input.processed = Some(processed);
    let (previous, _) = transmit(&mut world, Some(&mut simulation), &mut egress, tick, 0);
    assert_eq!(read_ack(&previous), processed);

    let replacement = avatar(2, 2);
    activate_script(
        &mut world,
        &mut simulation,
        replacement,
        SOLDIER,
        Arc::default(),
    );
    let script = world.body_script.as_ref().unwrap();
    assert_eq!(script.frame, processed);
    assert_eq!(script.corrections.as_ref().unwrap().corrected(), None);
    let (next, sent) = transmit(&mut world, Some(&mut simulation), &mut egress, tick + 1, 1);
    assert_eq!(read_ack(&next), processed);
    assert!(sent.records.is_empty());

    let first_new_input = processed + 1;
    let history = world
        .body_script
        .as_mut()
        .unwrap()
        .corrections
        .as_mut()
        .unwrap();
    let pose = |frame| Movement {
        frame: Some(frame),
        ..Movement::default()
    };
    assert!(!history.record(pose(processed - 1)));
    assert!(history.record(pose(first_new_input)));
    world.input.processed = Some(first_new_input);
    world.acknowledge(
        outcome(
            Arc::new(record(
                replacement.entity,
                Delivery::CreateBody(replacement),
            )),
            true,
        ),
        Duration::ZERO,
    );
    let (next, sent) = transmit(
        &mut world,
        Some(&mut simulation),
        &mut egress,
        first_new_input,
        2,
    );
    assert_eq!(read_ack(&next), first_new_input);
    assert!(sent.records.contains(&RecordSource::Movement(0)));
}

#[test]
fn owner_correction_respects_create_budget_and_failed_transport() {
    for hero in [SOLDIER, CASSIDY, 0x02e0_0000_0000_0002] {
        let mut world = WorldDelivery::new(OWNER);
        let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
        let id = avatar(1, 1);
        world.started = Some(100);
        let failed = Arc::new(AtomicBool::new(false));
        activate_script(&mut world, &mut simulation, id, hero, Arc::clone(&failed));
        world.input.processed = Some(125);
        let history = world
            .body_script
            .as_mut()
            .unwrap()
            .corrections
            .as_mut()
            .unwrap();
        history.record(Movement {
            frame: Some(100),
            ..Movement::default()
        });
        let mut egress = GameEgress::default();
        let (blocked, sent) = transmit(&mut world, Some(&mut simulation), &mut egress, 100, 0);
        assert_eq!(read_ack(&blocked), 102);
        assert!(sent.records.is_empty());
        world.acknowledge(
            outcome(Arc::new(record(id.entity, Delivery::CreateBody(id))), true),
            Duration::ZERO,
        );
        let (first, sent) = transmit(&mut world, Some(&mut simulation), &mut egress, 100, 1);
        assert_eq!(read_ack(&first), 102);
        assert!(sent.records.contains(&RecordSource::Movement(0)));
        transport_outcome(&mut world, &mut egress, 1, true);
        let history = world
            .body_script
            .as_mut()
            .unwrap()
            .corrections
            .as_mut()
            .unwrap();
        assert_eq!(history.corrected(), Some(100));
        history.record(Movement {
            frame: Some(106),
            ..Movement::default()
        });
        history.record(Movement {
            frame: Some(112),
            ..Movement::default()
        });
        for i in 0..MAX_ENTITY_RECORDS {
            world.push(Record::baseline(EntityUpdate {
                entity: 0x8000_0100 + i as u32,
                operation: Some(Operation::Destroy),
                ..EntityUpdate::default()
            }));
        }
        let (crowded, sent) = transmit(&mut world, Some(&mut simulation), &mut egress, 107, 2);
        assert_eq!(read_ack(&crowded), 102);
        assert_eq!(sent.records.len(), MAX_ENTITY_RECORDS);
        assert!(!sent.records.contains(&RecordSource::Movement(0)));
        transport_outcome(&mut world, &mut egress, 2, true);
        let rejected = world.send_frame(
            107,
            Vec::new(),
            false,
            Some(&mut simulation),
            &mut egress,
            |payload| {
                assert_eq!(read_ack(&payload), 108);
                Err(())
            },
        );
        assert!(matches!(rejected, Err(SendError::Transport(()))));
        assert_eq!(
            world
                .body_script
                .as_ref()
                .unwrap()
                .corrections
                .as_ref()
                .unwrap()
                .corrected(),
            Some(100)
        );
        let (selected, sent) = transmit(&mut world, Some(&mut simulation), &mut egress, 107, 3);
        assert_eq!(read_ack(&selected), 108);
        assert_eq!(sent.records, [RecordSource::Movement(0)]);
        assert!(egress.acknowledge(4, 0).packets.is_empty());
        assert!(
            transmit(&mut world, Some(&mut simulation), &mut egress, 107, 4)
                .1
                .records
                .is_empty()
        );

        failed.store(true, Ordering::Relaxed);
        let (payload, sent) = transmit(&mut world, Some(&mut simulation), &mut egress, 112, 5);
        assert_eq!(read_ack(&payload), 125);
        assert!(world.body_script.is_none());
        assert!(sent.records.is_empty());
        assert!(world.queued.is_empty());
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack without bot VM graphs"]
fn prepared_worker_resumes_unposed_vm_frames_before_advancing_physics() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    let (factory, _) = crate::script_player::fixture_body_factory();
    scene.owner_body_factory = Some(Arc::new(move |_, spawn, _| {
        Ok(Some(Box::new(factory.start(spawn)?)))
    }));
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &PlayerCard::default(),
    };
    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(FIRST_TICK);
    let hero = scene.heroes().get(SOLDIER).unwrap().clone();
    world
        .switch(
            &mut scene,
            &viewer,
            FIRST_TICK,
            RETAIL_QUANTA,
            OWNER | 1,
            (&hero, SkinTheme::default()),
        )
        .unwrap();
    let tick = FIRST_TICK + 1;
    world.queue_commands(tick, &[forward(tick)]);
    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (1, false)
    );
    assert_eq!(world.body_script.as_ref().unwrap().frame, tick);
    let mut egress = GameEgress::default();
    assert!(
        !transmit(
            &mut world,
            Some(scene.simulation_mut()),
            &mut egress,
            tick,
            0
        )
        .1
        .records
        .contains(&RecordSource::Movement(0))
    );
    transport_outcome(&mut world, &mut egress, 0, true);
    assert_eq!(
        transmit(
            &mut world,
            Some(scene.simulation_mut()),
            &mut egress,
            tick,
            1
        )
        .1
        .records,
        [RecordSource::Queued(0), RecordSource::Movement(0)]
    );
    transport_outcome(&mut world, &mut egress, 1, true);

    let after_unposed_gap = tick + 400;
    world.queue_commands(after_unposed_gap, &[forward(after_unposed_gap)]);
    for turn in 1..=16 {
        assert_eq!(
            world
                .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
                .unwrap(),
            (16, false)
        );
        assert_eq!(
            world.body_script.as_ref().unwrap().frame,
            tick + 141 + turn * 16
        );
        assert_eq!(
            scene
                .simulation()
                .player_body_by_owner(OWNER)
                .unwrap()
                .mover
                .pose()
                .frame,
            Some(tick)
        );
        assert_eq!(world.command_ack(after_unposed_gap), tick);
        assert!(
            transmit(
                &mut world,
                Some(scene.simulation_mut()),
                &mut egress,
                after_unposed_gap,
                turn + 1,
            )
            .1
            .records
            .is_empty()
        );
        world.queue_commands(after_unposed_gap, &[forward(after_unposed_gap)]);
    }
    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (3, false)
    );
    assert!(!world.has_input_work());
    assert_eq!(world.command_ack(after_unposed_gap), after_unposed_gap);
    assert_eq!(world.body_script.as_ref().unwrap().frame, after_unposed_gap);
    assert_eq!(
        scene
            .simulation()
            .player_body_by_owner(OWNER)
            .unwrap()
            .mover
            .pose()
            .frame,
        Some(after_unposed_gap)
    );
    assert_eq!(
        transmit(
            &mut world,
            Some(scene.simulation_mut()),
            &mut egress,
            after_unposed_gap,
            18,
        )
        .1
        .records,
        [RecordSource::Queued(0), RecordSource::Movement(0)]
    );
}

#[test]
fn possession_and_retirement_wait_when_budget_splits_the_prerequisites() {
    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(1001);
    let previous = avatar(1, 1);
    let current = avatar(2, 2);
    world.body = Some(body(current));
    world
        .bodies
        .insert(previous.entity, (1, Lifetime::Retiring));
    world.bodies.insert(current.entity, (2, Lifetime::Live));
    world.push(record(current.entity, Delivery::CreateBody(current)));
    world.push(record(OWNER, Delivery::Possession(current)));
    world.push(record(previous.entity, Delivery::DestroyBody(previous)));
    assert_eq!(eligible(&world), [0, 1, 2]);

    let create = world.ready()[0].tracked();
    world.sent(&[0]); // The packet budget only fit the create.
    assert!(eligible(&world).is_empty());
    world.acknowledge(outcome(Arc::clone(&create), false), Duration::ZERO);
    assert_eq!(eligible(&world), [0, 1, 2]);
    world.sent(&[0]);
    world.acknowledge(outcome(create, true), Duration::ZERO);
    assert_eq!(eligible(&world), [0, 1]);

    let possess = world.ready()[0].tracked();
    world.sent(&[0]);
    assert!(eligible(&world).is_empty());
    world.acknowledge(outcome(possess, true), Duration::ZERO);
    assert_eq!(eligible(&world), [0]);
    let destroy = world.ready()[0].tracked();
    world.sent(&[0]);
    let now = Duration::from_secs(5);
    world.acknowledge(outcome(destroy, true), now);
    assert!(matches!(
        world.bodies[&previous.entity].1,
        Lifetime::ReusableAt(at) if at == now + BODY_REUSE_DELAY
    ));
}
