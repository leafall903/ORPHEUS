use super::*;
use crate::{
    bits::{BitReader, BitWriter},
    game_egress::{DeliveryReport, PacketDelivery},
    script_expr::{Scope, Variable},
    script_init::ShotEvent,
    script_snapshot_wire::{ProjectedInstance, ProjectedState, View, VolleyActivation},
    script_stream::{BodyStream, DeltaKind},
    script_wire::{Binding, Value},
};
use serde::Deserialize;
use std::time::Duration;

#[derive(Deserialize)]
struct Input {
    source: u32,
    graph: u32,
    instance: u16,
    state: u16,
    activation: u16,
    launch: u32,
    flight_ticks: u32,
    early_contact_ticks: u32,
    count: u16,
    presentation_variable: u32,
    presentation_value: bool,
}

fn project(input: &Input, activation: u16) -> ProjectedSnapshot {
    let start_ms = u64::from(input.launch) * crate::script_runtime::FRAME_MS;
    ProjectedSnapshot {
        entity: input.source,
        view: View::Observer,
        entity_exclusions: BTreeSet::new(),
        default_health_exclusion: false,
        variables: Default::default(),
        instances: BTreeMap::from([(
            input.instance,
            std::sync::Arc::new(ProjectedInstance {
                graph: input.graph,
                start_ms,
                parent: None,
                source_entity: None,
                variables: Default::default(),
                states: BTreeMap::from([(
                    input.state,
                    ProjectedState {
                        active: false,
                        payload: BTreeMap::from([
                            ("counter".into(), Value::Integer(i64::from(activation))),
                            ("volleys".into(), Value::Integer(1)),
                        ]),
                        volley: Some(VolleyActivation {
                            identity: (activation, start_ms),
                            ammo: None,
                        }),
                        link: None,
                    },
                )]),
                events: Vec::new(),
                revision: 0,
                variables_revision: 0,
                time_dependent: true,
            }),
        )]),
        callout: 0,
        callouts: Vec::new(),
        emit_events: false,
    }
}

fn outgoing(world: &mut WorldDelivery) -> Vec<Arc<Record>> {
    let (indices, records): (Vec<_>, Vec<_>) = world
        .ready()
        .iter()
        .map(|ready| (ready.index, ready.tracked()))
        .unzip();
    world.sent(&indices);
    records
}

fn acknowledge(world: &mut WorldDelivery, records: Vec<Arc<Record>>, arrived: bool) {
    world.acknowledge(
        DeliveryReport {
            requeued_reliable: 0,
            owner_correction: None,
            packets: vec![PacketDelivery {
                sequence: 0,
                arrived,
                records,
            }],
        },
        Duration::ZERO,
    );
}

fn send_launch(world: &mut WorldDelivery, tick: u32, sequence: u32) -> Arc<Record> {
    let ready = world.ready();
    assert_eq!(ready.len(), 1);
    let record = ready[0].tracked();
    let sent = world
        .send_frame(
            tick,
            Vec::new(),
            false,
            None,
            &mut super::super::GameEgress::default(),
            |_| Ok::<_, ()>(sequence),
        )
        .unwrap();
    assert_eq!(sent.records, [super::super::RecordSource::Queued(0)]);
    record
}

#[test]
fn remote_projectiles_wait_for_creates_and_the_exact_volley_then_retry_launch() {
    check_remote_projectile_delivery(true, false);
}

#[test]
fn completed_remote_volley_retries_late_loss_until_the_delivery_deadline() {
    check_remote_projectile_delivery(false, false);
}

#[test]
fn transmitted_remote_flights_outlive_their_retired_shooter() {
    for ack_launch in [false, true] {
        check_remote_projectile_delivery(ack_launch, true);
    }
}

fn check_remote_projectile_delivery(ack_launch: bool, retire_source: bool) {
    #[derive(Deserialize)]
    struct Fixture {
        case_id: String,
        input: Input,
        shooter_retirement_ticks_after_transmission: u32,
        loss_report_ticks_after_visual_end: u32,
    }
    let fixture: Fixture = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/observed-projectile-delivery-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture.case_id, "observed-projectile-delivery-v1");
    let input = fixture.input;
    let id = 1;
    let launch = input.launch;
    let finished = launch + input.flight_ticks;
    let event = ShotEvent {
        entity: input.source,
        instance: input.instance,
        raw_state: input.state,
        graph: input.graph,
        frame: launch,
        time_ms: u64::from(launch) * crate::script_runtime::FRAME_MS,
        activation: input.activation,
        activation_ms: u64::from(launch) * crate::script_runtime::FRAME_MS,
        ordinal: 0,
    };
    let mut original = project(&input, input.activation);
    let mut newer = project(&input, input.activation + 1);
    let variable = Variable {
        scope: Scope::Instance,
        id: input.presentation_variable,
    };
    let firing = Value::Bool(input.presentation_value);
    let volley = original
        .freeze_volley(event, vec![(variable, firing.clone())])
        .unwrap();
    assert!(!original.has_volley(&volley));
    assert!(newer.freeze_volley(event, Vec::new()).is_none());
    std::sync::Arc::make_mut(original.instances.get_mut(&input.instance).unwrap())
        .variables
        .values
        .insert(variable.id, firing);
    let binding = Binding {
        instance: input.instance,
        state: input.state,
        state_bits: 4,
        slot: 0,
        priority: 0,
        above: true,
    };
    let attach_binding = |snapshot: &mut ProjectedSnapshot| {
        let variables =
            &mut std::sync::Arc::make_mut(snapshot.instances.get_mut(&input.instance).unwrap())
                .variables;
        variables
            .values
            .entry(variable.id)
            .or_insert(Value::Bool(false));
        variables.bindings.insert(variable.id, vec![binding]);
    };
    let mut bound = original.clone();
    attach_binding(&mut bound);
    assert!(!bound.has_volley(&volley));
    attach_binding(&mut newer);
    let mut world = WorldDelivery::new(103);
    world.started = Some(100);
    world
        .bots
        .insert(input.source, super::super::BotLifetime::Live);
    world.observe_projectiles(&[ObservedProjectileEvent::Launched {
        id,
        presentation: Arc::new(ObservedShot {
            volley,
            definition: 0x0400_0000_0000_00ab,
            origin: [1.0, 2.0, 3.0],
            direction: [0.0, 0.0, 1.0],
            launched: launch,
            lifetime_ticks: 30,
            skip_owner: false,
            script_actor: None,
            team: None,
            pet_owner: None,
        }),
        count: input.count,
        script_actors: Vec::new(),
    }]);
    world.advance_observed_projectiles(launch).unwrap();
    assert!(outgoing(&mut world).is_empty());

    let mut source = BodyStream::new(input.source);
    source.create_arrived();
    let chunk = source.full(&BitWriter::new(), newer.clone()).unwrap();
    assert!(source.arrived(chunk.last).advanced);
    world.scene_views.insert(input.source, source);
    world.advance_observed_projectiles(launch + 1).unwrap();
    let creates = outgoing(&mut world);
    assert_eq!(creates.len(), usize::from(input.count));
    assert!(
        creates
            .iter()
            .all(|record| matches!(record.update.operation, Some(Operation::Create(_))))
    );
    let entities: Vec<_> = creates.iter().map(|record| record.update.entity).collect();
    acknowledge(&mut world, creates, false);
    let mut retry = outgoing(&mut world);
    assert_eq!(
        retry
            .iter()
            .map(|record| record.update.entity)
            .collect::<Vec<_>>(),
        entities
    );
    // A partial acknowledgement must not publish a launch.
    let last = retry.pop().unwrap();
    acknowledge(&mut world, retry, true);
    world.advance_observed_projectiles(launch + 2).unwrap();
    assert!(outgoing(&mut world).is_empty());
    acknowledge(&mut world, vec![last], true);
    world.advance_observed_projectiles(launch + 3).unwrap();
    assert!(outgoing(&mut world).is_empty());

    // A later server activation cannot replace the one referenced by the shot.
    let mut pinned = newer.clone();
    world.observed_projectiles.retain_volleys(&mut pinned);
    assert_eq!(pinned, original);
    let stream = world.scene_views.get_mut(&input.source).unwrap();
    let delta = stream
        .delta(
            &BitWriter::new(),
            pinned,
            BTreeSet::new(),
            DeltaKind::Observer { resend: true },
        )
        .unwrap();
    world.advance_observed_projectiles(launch + 4).unwrap();
    assert!(outgoing(&mut world).is_empty());
    assert!(
        world
            .scene_views
            .get_mut(&input.source)
            .unwrap()
            .arrived(delta.last)
            .advanced
    );
    world.advance_observed_projectiles(launch + 5).unwrap();
    let launched = send_launch(&mut world, launch + 5, 1);
    assert_eq!(launched.update.entity, input.source);
    let bits = launched.update.ch2.as_ref().unwrap();
    let mut reader = BitReader::new(bits.as_bytes());
    assert!(reader.bit().unwrap());
    assert!(reader.bit().unwrap());
    assert_eq!(reader.var_b().unwrap(), launch);
    acknowledge(&mut world, vec![Arc::clone(&launched)], false);
    let retry_tick = launch + 6;
    let replay = send_launch(&mut world, retry_tick, 2);
    assert_eq!(replay.update, launched.update);

    world.observe_projectiles(&[
        ObservedProjectileEvent::Completed {
            id,
            ordinal: 1,
            frame: launch + input.early_contact_ticks,
            impact: true,
            point: None,
        },
        ObservedProjectileEvent::Completed {
            id,
            ordinal: 0,
            frame: finished,
            impact: false,
            point: None,
        },
    ]);
    world.advance_observed_projectiles(finished).unwrap();
    assert!(outgoing(&mut world).is_empty());
    if ack_launch {
        acknowledge(&mut world, vec![Arc::clone(&replay)], true);
    }
    if retire_source {
        world.bots.remove(&input.source);
        if !ack_launch {
            acknowledge(&mut world, vec![Arc::clone(&replay)], false);
        }
        let retirement_tick = retry_tick + fixture.shooter_retirement_ticks_after_transmission;
        assert!(retirement_tick < retry_tick + input.early_contact_ticks);
        world.advance_observed_projectiles(retirement_tick).unwrap();
        assert!(outgoing(&mut world).is_empty());
    }
    if !ack_launch {
        let visual_end = retry_tick + input.flight_ticks;
        let (retire, last_launch) = if retire_source {
            (visual_end, replay)
        } else {
            let report_tick = visual_end + fixture.loss_report_ticks_after_visual_end;
            world.advance_observed_projectiles(report_tick).unwrap();
            assert!(outgoing(&mut world).is_empty());
            acknowledge(&mut world, vec![Arc::clone(&replay)], false);
            let late_retry = send_launch(&mut world, report_tick, 3);
            assert_eq!(late_retry.update, replay.update);
            (finished + DELIVERY_GRACE, late_retry)
        };
        world.advance_observed_projectiles(retire - 1).unwrap();
        assert!(outgoing(&mut world).is_empty());
        world.advance_observed_projectiles(retire).unwrap();
        acknowledge(&mut world, vec![last_launch], false);
        let destroys = outgoing(&mut world);
        assert_eq!(destroys.len(), entities.len());
        for (destroy, entity) in destroys.iter().zip(entities) {
            assert_eq!(destroy.update.entity, entity);
            assert!(matches!(destroy.update.operation, Some(Operation::Destroy)));
        }
        acknowledge(&mut world, destroys, true);
        world.advance_observed_projectiles(retire + 1).unwrap();
        assert!(world.observed_projectiles.views.is_empty());
        assert!(world.observed_projectiles.reserved.is_empty());
        return;
    }
    let mut settled = newer.clone();
    world.observed_projectiles.retain_volleys(&mut settled);
    assert_eq!(settled, newer);
    let arrival = finished + 1;
    let retire = retry_tick + input.flight_ticks;
    world.advance_observed_projectiles(arrival).unwrap();
    assert!(outgoing(&mut world).is_empty());
    world
        .advance_observed_projectiles(retry_tick + input.early_contact_ticks)
        .unwrap();
    let early = outgoing(&mut world);
    assert_eq!(early.len(), 1);
    assert_eq!(early[0].update.entity, entities[1]);
    assert!(matches!(
        early[0].update.operation,
        Some(Operation::Destroy)
    ));
    acknowledge(&mut world, early, false);
    let early_retry = outgoing(&mut world);
    assert_eq!(early_retry.len(), 1);
    assert_eq!(early_retry[0].update.entity, entities[1]);
    acknowledge(&mut world, early_retry, true);
    world.advance_observed_projectiles(retire - 1).unwrap();
    assert!(outgoing(&mut world).is_empty());
    world.advance_observed_projectiles(retire).unwrap();
    let destroys = outgoing(&mut world);
    assert_eq!(
        destroys
            .iter()
            .map(|record| record.update.entity)
            .collect::<Vec<_>>(),
        [entities[0]]
    );
    assert!(
        destroys
            .iter()
            .all(|record| matches!(record.update.operation, Some(Operation::Destroy)))
    );
    acknowledge(&mut world, destroys, true);
    world.advance_observed_projectiles(retire + 1).unwrap();
    assert!(world.observed_projectiles.views.is_empty());
    assert!(world.observed_projectiles.reserved.is_empty());
}

#[test]
fn visible_flight_retires_at_send_every_boundary_before_overshoot() {
    let input = Input {
        source: 0xc000_0001,
        graph: 0x0ba3,
        instance: 1,
        state: 28,
        activation: 1,
        launch: 100,
        flight_ticks: 10,
        early_contact_ticks: 1,
        count: 1,
        presentation_variable: 233,
        presentation_value: true,
    };
    let mut snap = project(&input, 1);
    let event = ShotEvent {
        entity: input.source,
        instance: input.instance,
        raw_state: input.state,
        graph: input.graph,
        frame: input.launch,
        time_ms: u64::from(input.launch) * crate::script_runtime::FRAME_MS,
        activation: input.activation,
        activation_ms: u64::from(input.launch) * crate::script_runtime::FRAME_MS,
        ordinal: 0,
    };
    let var = Variable {
        scope: Scope::Instance,
        id: input.presentation_variable,
    };
    let volley = snap
        .freeze_volley(event, vec![(var, Value::Bool(true))])
        .unwrap();
    std::sync::Arc::make_mut(snap.instances.get_mut(&input.instance).unwrap())
        .variables
        .values
        .insert(var.id, Value::Bool(true));

    let mut world = WorldDelivery::new(103);
    world.started = Some(100);
    world
        .bots
        .insert(input.source, super::super::BotLifetime::Live);
    let mut source = BodyStream::new(input.source);
    source.create_arrived();
    let chunk = source.full(&BitWriter::new(), snap).unwrap();
    assert!(source.arrived(chunk.last).advanced);
    world.scene_views.insert(input.source, source);

    world.observe_projectiles(&[
        ObservedProjectileEvent::Launched {
            id: 7,
            presentation: Arc::new(ObservedShot {
                volley,
                definition: 0x0400_0000_0000_00ab,
                origin: [0.0; 3],
                direction: [0.0, 0.0, 1.0],
                launched: 100,
                lifetime_ticks: 10,
                skip_owner: false,
                script_actor: None,
                team: None,
                pet_owner: None,
            }),
            count: 1,
            script_actors: Vec::new(),
        },
        // Completes at tick 102 (1 tick before SEND_EVERY=3 tick 102? Wait: 102 % 3 == 0,
        // or completes at 103 when sent_at=101 and 102 % 3 == 0).
        ObservedProjectileEvent::Completed {
            id: 7,
            ordinal: 0,
            frame: 102,
            impact: true,
            point: None,
        },
    ]);
    world.advance_observed_projectiles(100).unwrap();
    let creates = outgoing(&mut world);
    acknowledge(&mut world, creates, true);
    world.advance_observed_projectiles(101).unwrap();
    let launch_rec = send_launch(&mut world, 101, 1);
    acknowledge(&mut world, vec![launch_rec], true);
    // At tick 102 (102 % SEND_EVERY == 0), sent_at == 101, launched + 1 + 2 = 103 >= 102 -> retires!
    world.advance_observed_projectiles(102).unwrap();
    let destroys = outgoing(&mut world);
    assert_eq!(destroys.len(), 1);
    assert!(matches!(
        destroys[0].update.operation,
        Some(Operation::Destroy)
    ));
}

#[test]
fn authoritative_impact_retires_immediately_with_future_frame_ch2_release() {
    let input = Input {
        source: 0xc000_0001,
        graph: 0x0ba3,
        instance: 1,
        state: 28,
        activation: 1,
        launch: 100,
        flight_ticks: 20,
        early_contact_ticks: 4,
        count: 1,
        presentation_variable: 233,
        presentation_value: true,
    };
    let mut snap = project(&input, 1);
    let event = ShotEvent {
        entity: input.source,
        instance: input.instance,
        raw_state: input.state,
        graph: input.graph,
        frame: input.launch,
        time_ms: u64::from(input.launch) * crate::script_runtime::FRAME_MS,
        activation: input.activation,
        activation_ms: u64::from(input.launch) * crate::script_runtime::FRAME_MS,
        ordinal: 0,
    };
    let var = Variable {
        scope: Scope::Instance,
        id: input.presentation_variable,
    };
    let volley = snap
        .freeze_volley(event, vec![(var, Value::Bool(true))])
        .unwrap();
    std::sync::Arc::make_mut(snap.instances.get_mut(&input.instance).unwrap())
        .variables
        .values
        .insert(var.id, Value::Bool(true));

    let mut world = WorldDelivery::new(103);
    world.started = Some(100);
    world
        .bots
        .insert(input.source, super::super::BotLifetime::Live);
    let mut source = BodyStream::new(input.source);
    source.create_arrived();
    let chunk = source.full(&BitWriter::new(), snap).unwrap();
    assert!(source.arrived(chunk.last).advanced);
    world.scene_views.insert(input.source, source);

    world.observe_projectiles(&[
        ObservedProjectileEvent::Launched {
            id: 9,
            presentation: Arc::new(ObservedShot {
                volley,
                definition: 0x0400_0000_0000_1476,
                origin: [0.0, 1.5, 0.0],
                direction: [0.0, 0.0, 1.0],
                launched: 100,
                lifetime_ticks: 60,
                skip_owner: false,
                script_actor: None,
                team: None,
                pet_owner: None,
            }),
            count: 1,
            script_actors: Vec::new(),
        },
        ObservedProjectileEvent::Completed {
            id: 9,
            ordinal: 0,
            frame: 108,
            impact: true,
            point: Some([0.0, 1.5, 4.5]),
        },
    ]);
    world.advance_observed_projectiles(100).unwrap();
    let creates = outgoing(&mut world);
    acknowledge(&mut world, creates, true);
    // Launch is sent 6 ticks late (sent_at = 106), so `through` lags behind real_through.
    world.advance_observed_projectiles(106).unwrap();
    let launch_rec = send_launch(&mut world, 106, 1);
    acknowledge(&mut world, vec![launch_rec], true);
    // At tick 108 (real_through = 108), the authoritative impact point triggers immediate
    // retirement instead of lagging by 6+ ticks and visually piercing through the bot.
    world.advance_observed_projectiles(108).unwrap();
    let destroys = outgoing(&mut world);
    assert_eq!(destroys.len(), 1);
    assert!(matches!(
        destroys[0].update.operation,
        Some(Operation::Destroy)
    ));
    let ch2 = destroys[0]
        .update
        .ch2
        .as_ref()
        .expect("authoritative impact must carry ch2 release_at");
    let mut reader = BitReader::new(ch2.as_bytes());
    assert!(!reader.bit().unwrap()); // no shot events
    assert!(reader.bit().unwrap()); // one projectile state
    assert_eq!(reader.var_b().unwrap(), u32::MAX); // NO_BASELINE
    let ch2_frame = reader.var_b().unwrap();
    assert!(
        ch2_frame > 108 + 1000,
        "ch2 release_at frame must be in the future (got {ch2_frame})"
    );
}

#[test]
fn reflected_projectile_position_handles_loss_stale_ack_and_completion() {
    let input = Input {
        source: 0xa000_0301,
        graph: 0x0580,
        instance: 2,
        state: 5,
        activation: 1,
        presentation_variable: 9,
        presentation_value: true,
        launch: 100,
        early_contact_ticks: 0,
        flight_ticks: 60,
        count: 1,
    };
    let mut snap = project(&input, 1);
    let event = ShotEvent {
        entity: input.source,
        instance: input.instance,
        raw_state: input.state,
        graph: input.graph,
        frame: input.launch,
        time_ms: u64::from(input.launch) * crate::script_runtime::FRAME_MS,
        activation: input.activation,
        activation_ms: u64::from(input.launch) * crate::script_runtime::FRAME_MS,
        ordinal: 0,
    };
    let var = Variable {
        scope: Scope::Instance,
        id: input.presentation_variable,
    };
    let volley = snap
        .freeze_volley(event, vec![(var, Value::Bool(true))])
        .unwrap();
    std::sync::Arc::make_mut(snap.instances.get_mut(&input.instance).unwrap())
        .variables
        .values
        .insert(var.id, Value::Bool(true));

    let mut world = WorldDelivery::new(104);
    world.started = Some(100);
    world
        .bots
        .insert(input.source, super::super::BotLifetime::Live);
    let mut source = BodyStream::new(input.source);
    source.create_arrived();
    let chunk = source.full(&BitWriter::new(), snap).unwrap();
    assert!(source.arrived(chunk.last).advanced);
    world.scene_views.insert(input.source, source);

    // 1. Launch -> Create ACK -> Launch ACK (now Phase::Visible).
    world.observe_projectiles(&[ObservedProjectileEvent::Launched {
        id: 42,
        presentation: Arc::new(ObservedShot {
            volley,
            definition: 0x0400_0000_0000_1476,
            origin: [0.0, 1.5, 0.0],
            direction: [0.0, 0.0, 1.0],
            launched: 100,
            lifetime_ticks: 60,
            skip_owner: false,
            script_actor: None,
            team: None,
            pet_owner: None,
        }),
        count: 1,
        script_actors: Vec::new(),
    }]);
    world.advance_observed_projectiles(100).unwrap();
    let creates = outgoing(&mut world);
    assert_eq!(creates.len(), 1);
    let projectile_entity = creates[0].update.entity;
    acknowledge(&mut world, creates, true);
    world.advance_observed_projectiles(102).unwrap();
    let launch_rec = send_launch(&mut world, 102, 1);
    acknowledge(&mut world, vec![launch_rec], true);

    // 2. Deflect #1 -> motion update -> packet loss -> retry same trajectory.
    world.observe_projectiles(&[ObservedProjectileEvent::Position {
        id: 42,
        ordinal: 0,
        frame: 108,
        point: [0.0, 1.5, 4.0],
        velocity: [0.0, 0.0, -35.0],
    }]);
    world.advance_observed_projectiles(108).unwrap();
    let pos_108 = outgoing(&mut world);
    assert_eq!(pos_108.len(), 1);
    assert_eq!(pos_108[0].update.entity, projectile_entity);
    assert!(matches!(
        pos_108[0].delivery,
        Delivery::ObservedProjectile {
            id: 42,
            step: ProjectileDelivery::Position(ent, 108)
        } if ent == projectile_entity
    ));
    let ch2 = pos_108[0]
        .update
        .ch2
        .as_ref()
        .expect("deflect position must carry ch2 flight_motion");
    let mut reader = BitReader::new(ch2.as_bytes());
    assert!(!reader.bit().unwrap()); // no shot events
    assert!(reader.bit().unwrap()); // one projectile state
    assert_eq!(reader.var_b().unwrap(), u32::MAX); // NO_BASELINE
    assert_eq!(reader.var_b().unwrap(), 109); // frame + 1

    // Packet lost -> must re-queue frame 108.
    acknowledge(&mut world, pos_108, false);
    let retry_108 = outgoing(&mut world);
    assert_eq!(retry_108.len(), 1);
    assert!(matches!(
        retry_108[0].delivery,
        Delivery::ObservedProjectile {
            id: 42,
            step: ProjectileDelivery::Position(ent, 108)
        } if ent == projectile_entity
    ));

    // 3. Newer deflect #2 (frame 110) arrives before retry_108 ACK.
    //    Stale ACK for frame 108 must NOT clear frame 110.
    world.observe_projectiles(&[ObservedProjectileEvent::Position {
        id: 42,
        ordinal: 0,
        frame: 110,
        point: [1.0, 1.5, 2.0],
        velocity: [20.0, 0.0, -25.0],
    }]);
    acknowledge(&mut world, retry_108, true);
    world.advance_observed_projectiles(110).unwrap();
    let pos_110 = outgoing(&mut world);
    assert_eq!(pos_110.len(), 1);
    assert!(matches!(
        pos_110[0].delivery,
        Delivery::ObservedProjectile {
            id: 42,
            step: ProjectileDelivery::Position(ent, 110)
        } if ent == projectile_entity
    ));
    acknowledge(&mut world, pos_110, true);
    // Once ACKed, no duplicate resends on subsequent ticks.
    world.advance_observed_projectiles(111).unwrap();
    assert!(outgoing(&mut world).is_empty());
    // Out-of-order older Position (frame 109 < 110) must be ignored.
    world.observe_projectiles(&[ObservedProjectileEvent::Position {
        id: 42,
        ordinal: 0,
        frame: 109,
        point: [0.5, 1.5, 3.0],
        velocity: [0.0, 0.0, -35.0],
    }]);
    world.advance_observed_projectiles(111).unwrap();
    assert!(
        outgoing(&mut world).is_empty(),
        "older out-of-order Position must not overwrite newer frame"
    );

    // 4. Deflect #3 (frame 112) sent, then Completed arrives at frame 114,
    //    then frame 112 is reported lost -> stale frame 112 must NOT be retried;
    //    observer receives Destroy instead.
    world.observe_projectiles(&[ObservedProjectileEvent::Position {
        id: 42,
        ordinal: 0,
        frame: 112,
        point: [2.0, 1.5, 0.0],
        velocity: [20.0, 0.0, -25.0],
    }]);
    world.advance_observed_projectiles(112).unwrap();
    let pos_112 = outgoing(&mut world);
    assert_eq!(pos_112.len(), 1);
    world.observe_projectiles(&[ObservedProjectileEvent::Completed {
        id: 42,
        ordinal: 0,
        frame: 114,
        impact: true,
        point: Some([3.0, 1.5, -2.0]),
    }]);
    acknowledge(&mut world, pos_112, false);
    assert!(
        outgoing(&mut world).is_empty(),
        "lost stale position must not be retried after Completed"
    );
    world.advance_observed_projectiles(114).unwrap();
    let destroys = outgoing(&mut world);
    assert_eq!(destroys.len(), 1);
    assert!(matches!(
        destroys[0].update.operation,
        Some(Operation::Destroy)
    ));
}

#[test]
fn hitscan_volleys_retry_native_shots_without_projectile_entities() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/observed-hitscan-delivery-v1.json"
    ))
    .unwrap();
    let input = Input {
        source: contract["source"].as_u64().unwrap() as u32,
        graph: contract["graph"].as_u64().unwrap() as u32,
        instance: contract["instance"].as_u64().unwrap() as u16,
        state: contract["state"].as_u64().unwrap() as u16,
        activation: contract["activation"].as_u64().unwrap() as u16,
        launch: contract["launch"].as_u64().unwrap() as u32,
        flight_ticks: 0,
        early_contact_ticks: 0,
        count: 0,
        presentation_variable: 233,
        presentation_value: true,
    };
    let event = ShotEvent {
        entity: input.source,
        instance: input.instance,
        raw_state: input.state,
        graph: input.graph,
        frame: input.launch,
        time_ms: u64::from(input.launch) * crate::script_runtime::FRAME_MS,
        activation: input.activation,
        activation_ms: u64::from(input.launch) * crate::script_runtime::FRAME_MS,
        ordinal: 7,
    };
    let firing = project(&input, input.activation);
    let newer = project(&input, input.activation + 1);
    let volley = firing.freeze_volley(event, Vec::new()).unwrap();
    let mut world = WorldDelivery::new(103);
    world.started = Some(input.launch);
    world
        .bots
        .insert(input.source, super::super::BotLifetime::Live);
    let presentation = Arc::new(ObservedShot::new(
        volley.clone(),
        0,
        [1.0, 2.0, 3.0],
        [0.0, 0.0, 1.0],
        input.launch,
        0.0,
    ));
    world.observe_projectiles(&[ObservedProjectileEvent::Launched {
        id: 17,
        presentation,
        count: 0,
        script_actors: Vec::new(),
    }]);
    assert!(world.observed_projectiles.reserved.is_empty());
    world.advance_observed_projectiles(input.launch).unwrap();
    assert!(outgoing(&mut world).is_empty());
    let mut source = BodyStream::new(input.source);
    source.create_arrived();
    let chunk = source.full(&BitWriter::new(), newer.clone()).unwrap();
    assert!(source.arrived(chunk.last).advanced);
    world.scene_views.insert(input.source, source);
    world
        .advance_observed_projectiles(input.launch + 1)
        .unwrap();
    world
        .advance_observed_projectiles(input.launch + 2)
        .unwrap();
    assert!(
        outgoing(&mut world).is_empty(),
        "wait for the exact firing memento"
    );
    let mut pinned = newer;
    world.observed_projectiles.retain_volleys(&mut pinned);
    assert!(pinned.has_volley(&volley));
    let source = world.scene_views.get_mut(&input.source).unwrap();
    let chunk = source
        .delta(
            &BitWriter::new(),
            pinned,
            BTreeSet::new(),
            DeltaKind::Observer { resend: true },
        )
        .unwrap();
    assert!(source.arrived(chunk.last).advanced);
    world
        .advance_observed_projectiles(input.launch + 3)
        .unwrap();
    let shot = send_launch(&mut world, input.launch + 3, 1);
    assert!(
        shot.update.operation.is_none(),
        "hitscan must not create a physical projectile"
    );
    let expected = projectile_wire::shot_events(&[ShotRecord {
        frame: event.frame,
        instance: event.instance,
        state: event.raw_state,
        activation: event.activation,
        ordinal: event.ordinal,
        volleys: volley.count,
        origin: [1.0, 2.0, 3.0],
        direction: [0.0, 0.0, 1.0],
        entities: &[],
    }])
    .unwrap();
    assert_eq!(shot.update.ch2.as_ref().unwrap(), &expected);
    acknowledge(&mut world, vec![Arc::clone(&shot)], false);
    world
        .advance_observed_projectiles(input.launch + 6)
        .unwrap();
    let retry = send_launch(&mut world, input.launch + 6, 2);
    assert_eq!(retry.update, shot.update);
    assert!(
        world
            .observed_projectiles
            .has_active_volleys_for(input.source)
    );
    acknowledge(&mut world, vec![retry], true);
    assert!(
        !world
            .observed_projectiles
            .has_active_volleys_for(input.source)
    );
    world
        .advance_observed_projectiles(input.launch + 7)
        .unwrap();
    assert!(world.observed_projectiles.views.is_empty());
    assert!(world.observed_projectiles.reserved.is_empty());
    assert!(
        outgoing(&mut world).is_empty(),
        "no fake destruction for a hitscan"
    );
}
