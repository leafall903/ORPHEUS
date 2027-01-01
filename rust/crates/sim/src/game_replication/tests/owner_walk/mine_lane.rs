use super::*;

pub(super) struct MineLane {
    pub(super) scene: PreparedScene,
    pub(super) delivery: WorldDelivery,
    pub(super) id: BodyId,
    pub(super) now: u32,
    pub(super) card: PlayerCard,
    pub(super) patrol: crate::patrol_script::PatrolScript,
    pub(super) taken: Vec<crate::game_combat::impact_mine::ActorSpawn>,
    pub(super) settled: Vec<f64>,
    /// Every damage this lane's production tick settled, with provenance:
    /// `(source, target, amount)`. The explosion path must show the owner
    /// as the source of each poison pulse; hitscan probes must not leak in.
    pub(super) settle_log: Vec<(u32, u32, f64)>,
    /// Per-tick projection samples: (room frame, cooldown stamp, rate,
    /// current charge). The clock moves every tick, so stamp monotonicity
    /// is a hard per-frame invariant for the sustained-schedule tests.
    pub(super) cooldown_series: Vec<(u32, u64, f64, f64)>,
    pub(super) observer: WorldDelivery,
    pub(super) delivered: Vec<EntityUpdate>,
    pub(super) observed: Vec<EntityUpdate>,
}

pub(super) fn mine_bot(at_z: f64, health: f64) -> Vec<crate::game_bots::Bot> {
    mine_bot_mounted(at_z, health, &[])
}

pub(super) fn mine_bot_mounted(
    at_z: f64,
    health: f64,
    graph_ids: &[&str],
) -> Vec<crate::game_bots::Bot> {
    mine_bots_at(&[(at_z, at_z)], health, graph_ids)
}

/// A hostile team from explicit `(bot_z, mine_z)` rows: each bot sits at its
/// own `bot_z`, so one detonation covers any lateral offset. The `mine_z`
/// column is unused (static spawn, no patrol) and kept only for call-site
/// symmetry with the mounted single-bot helper.
pub(super) fn mine_bots_at(
    rows: &[(f64, f64)],
    health: f64,
    graph_ids: &[&str],
) -> Vec<crate::game_bots::Bot> {
    let graphs = if graph_ids.is_empty() {
        "[]".to_owned()
    } else {
        format!(
            "[{}]",
            graph_ids
                .iter()
                .map(|id| format!("\"{id}\""))
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let spawners = rows
        .iter()
        .map(|(bot_z, _)| {
            format!(
                "{{\"hero\":\"0x01\",\"team\":1,\"position\":[0.0,0.0,{bot_z}],\
                 \"rotation\":[0,0,0,1],\"graphs\":{graphs}}}"
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    crate::game_bots::BotCatalog::from_json(&format!(
        r#"{{
        "heroes":{{"0x01":{{"name":"Test bot","body":"0x02","health":{health}}}}},
        "maps":{{"0x03":{{"hints":{{}},"spawners":[{spawners}]}}}}
    }}"#
    ))
    .unwrap()
    .make(3, |_| crate::game_bots::BotWalk::default())
}

impl MineLane {
    pub(super) fn full_kit(wall_z: f64) -> Self {
        Self::spawn_with(Some(wall_z), wall_z - 2.0, 100.0, &[])
    }

    /// Wall at `wall_z`, bot at `bot_z` (outside the trigger scan when the
    /// lane must observe replacement instead of detonation), custom health.
    pub(super) fn armed_room(wall_z: f64, bot_z: f64, health: f64) -> Self {
        Self::spawn_with(Some(wall_z), bot_z, health, &[])
    }

    pub(super) fn open_room() -> Self {
        Self::spawn_with(None, 4.0, 100.0, &[])
    }

    /// Wall at `wall_z`, one hostile bot per `(bot_z, _)` row. Wire of the
    /// `i`-th bot is `BOT_ENTITY + i` (catalog order).
    pub(super) fn spawn_rows(wall: Option<f64>, rows: &[(f64, f64)], health: f64) -> Self {
        let bots = wall
            .map(|_| mine_bots_at(rows, health, &[]))
            .unwrap_or_default();
        Self::spawn_with_catalog(wall, bots)
    }

    pub(super) fn spawn_with(
        wall: Option<f64>,
        bot_z: f64,
        health: f64,
        bot_graphs: &[&str],
    ) -> Self {
        let bots = wall
            .map(|_| mine_bot_mounted(bot_z, health, bot_graphs))
            .unwrap_or_default();
        Self::spawn_with_catalog(wall, bots)
    }

    pub(super) fn spawn_with_catalog(wall: Option<f64>, bots: Vec<crate::game_bots::Bot>) -> Self {
        let (store, _trace_group) = prepared_store(false);
        let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
        let hero = prepared_widowmaker_hero();
        let factory = PlayerBodyFactory::from_body(
            Arc::clone(&store),
            Arc::clone(&codecs),
            0,
            &hero,
            None,
            false,
        )
        .unwrap();
        let id = avatar(1, 1);
        let frame = 100;
        let mover = Mover::new(
            MoverSettings {
                gravity_scale: 0.0,
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            [0.0; 3],
            0,
            0x18,
        )
        .unwrap();
        let runtime = factory
            .start(OwnerBodySpawn {
                controller: OWNER,
                entity: id.entity,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                slot: 0,
                frame,
                pose: mover.pose(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            })
            .unwrap();
        let body = Body {
            id,
            hero: hero.guid,
            skin: SkinTheme::default(),
        };
        let mut delivery = WorldDelivery::new(OWNER);
        delivery.started = Some(frame);
        delivery.input.processed = Some(frame);
        delivery.body = Some(body);
        delivery
            .bodies
            .insert(id.entity, (id.generation, Lifetime::Live));
        // The reconcile pass answers to a viewer that received its own body
        // create and its controller stream ? the state every full-kit lane
        // reaches after the admission chunk.
        delivery.created.insert(id.entity);
        delivery.created.insert(OWNER);
        delivery.bound = Some(id);

        delivery.set_controller_data(frame);
        delivery.body_script = Some(BodyScript::new(body, frame, Some(frame), &runtime).unwrap());
        delivery
            .body_script
            .as_mut()
            .unwrap()
            .stream
            .create_arrived();
        let mut scene = PreparedScene::fixture_for_bots(bots);
        // game_service attaches the room script stores before the first tick;
        // the mine presentation host needs them on the same seam.
        scene
            .simulation_mut()
            .set_script_graphs(Arc::clone(&store), 0x0590_0000_0000_0012);
        scene
            .simulation_mut()
            .set_script_codecs(Arc::clone(&codecs));
        if let Some(wall_z) = wall {
            // The same authored-shape panel the full-kit hook lane registers
            // on the scene's ray slot (fixture_for_bots keeps the queries
            // object on the scene's own geometry fields; the RoomSimulation
            // `enable_spatial_queries` copy is not what bot_simulation reads).
            let panel: std::sync::Arc<crate::collision_scene::CollisionScene> =
                crate::collision_scene::CollisionScene::movement_probe(
                    &panel_cache(wall_z),
                    &Default::default(),
                )
                .unwrap()
                .into();
            scene.fixture_set_movement_probe(Arc::clone(&panel));
            scene.fixture_set_combat_rays(Arc::clone(&panel));
            // scene_assets' attach seam: the same room-spatial-frame enable
            // the real server performs when the pack's graphs ask for it.
            if store.uses_room_spatial_frame() {
                scene.simulation_mut().enable_spatial_queries(
                    false,
                    Arc::clone(&panel),
                    store
                        .room_spatial_needs()
                        .max(crate::script_graph::RoomSpatialNeeds::EntityTags),
                );
            }
        }
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                id,
                OWNER,
                0,
                0,
                hero.guid,
                mover,
                Some(Box::new(runtime)),
                frame,
                None,
            ))
            .unwrap();
        let mut observer = WorldDelivery::new(OWNER + 1);
        observer.started = Some(frame);
        observer.input.processed = Some(frame);
        observer.created.insert(OWNER + 1);
        observer.set_controller_data(frame);
        observer
            .remote_players
            .insert(id.entity, (id, BotLifetime::Live));
        observer.created.insert(id.entity);
        let mut stream = BodyStream::new(id.entity);
        stream.create_arrived();
        observer.scene_views.insert(id.entity, stream);
        Self {
            scene,
            delivery,
            id,
            now: frame,
            card: PlayerCard::default(),
            patrol: crate::patrol_script::PatrolScript::load().unwrap(),
            taken: Vec::new(),
            settled: Vec::new(),
            settle_log: Vec::new(),
            cooldown_series: Vec::new(),
            observer,
            delivered: Vec::new(),
            observed: Vec::new(),
        }
    }

    pub(super) fn deliver(world: &mut WorldDelivery, updates: &mut Vec<EntityUpdate>, tick: u32) {
        let records: Vec<_> = world
            .ready()
            .into_iter()
            .map(|ready| (ready.index, Arc::clone(ready.record)))
            .collect();
        world.sent(&records.iter().map(|(index, _)| *index).collect::<Vec<_>>());
        for (_, record) in records {
            if let Delivery::ObservedProjectile {
                id,
                step: super::super::observed_projectiles::ProjectileDelivery::Launch,
            } = record.delivery
            {
                world.observed_projectiles.launch_sent(id, tick);
            }
            updates.push(record.update.clone());
            world.acknowledge(outcome(record, true), std::time::Duration::ZERO);
        }
    }

    pub(super) fn step(&mut self, buttons: u32) {
        self.now += 1;
        self.scene
            .simulation_mut()
            .prepare_movement_frame(self.now)
            .unwrap();
        self.scene
            .simulation_mut()
            .prepare_spatial_frame(self.now)
            .unwrap();
        self.delivery.queue_commands(
            self.now,
            &[Command {
                frame: self.now,
                buttons,
                ..Command::default()
            }],
        );
        let viewer = PlayerAppearance {
            entity: OWNER,
            slot: 0,
            team: 0,
            card: &self.card,
        };
        self.delivery
            .advance_input(&mut self.scene, &viewer, RETAIL_QUANTA, 128)
            .unwrap();
        assert!(
            self.delivery.owner_script_fault.is_none(),
            "the authored mine chain must run without a fault: {:?}",
            self.delivery
                .owner_script_fault
                .as_ref()
                .map(|fault| fault.error.to_string())
        );
        let activity = self.scene.owner_room_activity();
        self.scene
            .simulation_mut()
            .set_player_activity(self.id, activity);
        self.room_tick();
    }

    /// One room tick in game_service's exact order.
    pub(super) fn room_tick(&mut self) {
        use crate::game_combat::ShotContext;
        let room_now = std::time::Duration::from_millis(u64::from(self.now) * 20);
        let context = ShotContext {
            team: 0,
            quanta: RETAIL_QUANTA,
            tick: self.now,
            now: room_now,
        };
        let mut taken = Vec::new();
        let mut settled = Vec::new();
        let mut settle_log = Vec::new();
        {
            let MineLane {
                scene,
                delivery,
                now,
                patrol,
                observer,
                delivered,
                observed,
                ..
            } = self;
            // Production stage order (game_service room tick): bots (AI,
            // lifetime and respawn scheduling) before combat.
            scene.step_bots(*now, patrol).unwrap();
            let (mining, queries) = scene.bot_simulation();
            for hit in mining.step_mines(*now, room_now, &queries).unwrap() {
                settled.push(hit.damage.amount);
                settle_log.push((
                    hit.damage.source,
                    hit.damage.target_facts.target,
                    hit.damage.amount,
                ));
                mining.deliver_applied_damage(OWNER, hit.damage.clone());
            }
            if let Some((owner, launches)) =
                delivery.take_projectile_launches(scene.simulation_mut())
            {
                for launch in &launches {
                    if let Some(actor) = launch.mine {
                        taken.push(actor);
                    }
                }
                let (simulation, queries) = scene.bot_simulation();
                let (outcomes, hits) = simulation
                    .advance_projectiles(&queries, OWNER, owner, launches, context, |_| true)
                    .unwrap();
                for hit in hits {
                    settled.push(hit.damage.amount);
                    settle_log.push((
                        hit.damage.source,
                        hit.damage.target_facts.target,
                        hit.damage.amount,
                    ));
                    simulation.deliver_applied_damage(OWNER, hit.damage.clone());
                }
                delivery.finish_projectiles(owner, *now, outcomes).unwrap();
            }
            // Production delivery pass: the generic observed-projectile lane
            // (confirmation creates and channel-2 shot records) reconciles on
            // the same tick the launch was admitted.
            let reports = scene.simulation_mut().take_projectile_reports();
            delivery.observe_projectiles(&reports);
            observer.observe_projectiles(&reports);
            let runtime = scene
                .simulation()
                .player_body(self.id)
                .unwrap()
                .runtime
                .as_ref()
                .unwrap();
            let mut snapshot = runtime
                .encoder()
                .project(
                    runtime.snapshot().unwrap(),
                    crate::script_snapshot_wire::View::Observer,
                )
                .unwrap();
            observer.observed_projectiles.retain_volleys(&mut snapshot);
            let stream = observer.scene_views.get_mut(&self.id.entity).unwrap();
            let chunk = stream
                .full(&crate::bits::BitWriter::new(), snapshot)
                .unwrap();
            stream.arrived(chunk.last);
            observer.advance_observed_projectiles(*now).unwrap();
            delivery.advance_observed_projectiles(*now).unwrap();
            // game_service's per-tick settlement (room.rs `bots.finish_tick`):
            // deployables, authored script requests, environment, respawn.
            // The mine presentation arms inside this pass.
            let (mining, queries) = scene.bot_simulation();
            mining.finish_tick(&queries, *now, room_now).unwrap();
            delivery.sync_mines(scene.simulation_mut()).unwrap();
            observer.sync_mines(scene.simulation_mut()).unwrap();
            delivery.prepare_body_updates(scene.simulation_mut());
            Self::deliver(delivery, delivered, *now);
            Self::deliver(observer, observed, *now);
        }
        self.taken.append(&mut taken);
        self.settled.append(&mut settled);
        self.settle_log.append(&mut settle_log);
        let cooldown = self.mine_cooldown();
        self.cooldown_series
            .push((self.now, cooldown.last_ms, cooldown.rate, cooldown.current));
    }

    /// The projected cooldown payload of the kit's VenomMine ability
    /// (graph 0x56 owns the authored Ability state).
    pub(super) fn mine_cooldown(&self) -> crate::script_init::AbilityCooldown {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        let snapshot = runtime.snapshot().expect("the owner stream projects");
        snapshot
            .instances
            .values()
            .filter(|instance| instance.graph == 0x0056)
            .flat_map(|instance| instance.states.values())
            .find_map(|state| state.ability_cooldown)
            .expect("the authored mine ability projects a cooldown")
    }

    /// Seconds left on the projected cooldown, derived exactly like the
    /// client HUD does from the payload (stored base minus elapsed at the
    /// projection rate). The payload's `current` itself never decays.
    pub(super) fn mine_cooldown_remaining(&self) -> f64 {
        let cooldown = self.mine_cooldown();
        (cooldown.current
            - (f64::from(self.now) * 15.625 - cooldown.last_ms as f64) * cooldown.rate / 1000.0)
            .max(0.0)
    }

    pub(super) fn deployed_creates(&self) -> Vec<(u32, [f32; 3])> {
        use crate::world::Operation;
        self.delivered
            .iter()
            .filter(|record| {
                matches!(
                    &record.operation,
                    Some(Operation::Create(create))
                        if create.definition == 0x0400_0000_0000_00AE
                )
            })
            .map(|record| match &record.operation {
                Some(Operation::Create(create)) => (record.entity, create.position),
                _ => unreachable!("filtered on Create"),
            })
            .collect()
    }

    pub(super) fn complete(&self) {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .expect("the normal policy keeps the owner stream");
        let snapshot = runtime.snapshot().expect("the owner stream projects");
        assert!(
            snapshot.initialization_complete(),
            "the authored chain leaves no report: {:?}",
            snapshot.diagnostics
        );
        assert!(
            !snapshot.diagnostics.iter().any(|diagnostic| {
                diagnostic.site.graph == 0x0056 || diagnostic.site.graph == 0x0057
            }),
            "no report may come from the mine graphs: {:?}",
            snapshot.diagnostics
        );
    }
}

pub(super) fn assert_deployed_mine_payload(updates: &[EntityUpdate], surface: &str) {
    use crate::{
        bits::BitReader,
        world::{FrameCandidates, select_frame},
    };

    pub(super) fn angle(reader: &mut BitReader<'_>) -> i16 {
        if !reader.bit().unwrap() {
            return 0;
        }
        assert_eq!(reader.bits(3).unwrap(), 4);
        reader.bits(16).unwrap() as i16
    }

    pub(super) fn angles(reader: &mut BitReader<'_>, create: bool) -> [i16; 3] {
        assert_eq!(reader.bits(2).unwrap(), 0); // no body flags; default grid
        assert_eq!(reader.bit().unwrap(), create); // frame-back present
        if create {
            // Mirrors the movement writer: a short count keeps four bits, a
            // long count announces its ten or thirty-two bit width first.
            // The decoded count must be non-zero: a pose block only exists
            // when the deployed actor carries a real back-reference, and a
            // zero count means the bit stream drifted out of the encoder's
            // shape rather than that the flight was short.
            let frame_back = if reader.bit().unwrap() {
                reader.bits(4).unwrap()
            } else if reader.bit().unwrap() {
                reader.bits(10).unwrap()
            } else {
                reader.bits(32).unwrap()
            };
            assert_ne!(frame_back, 0, "frame-back must be a real reference count");
        }
        assert!(!reader.bit().unwrap());
        let aim = angle(reader);
        assert_eq!(reader.bits(8).unwrap(), 0); // default auxiliary input fields
        [aim, angle(reader), angle(reader)]
    }

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/escort-assembly-seat-pose-v1.json"
    ))
    .unwrap();
    let hex = fixture["expected"]["movement_bytes"].as_str().unwrap();
    let control: Vec<_> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    assert_eq!(
        angles(&mut BitReader::new(&control), false),
        [0, 8192, -4836]
    );

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/venom-mine-surface-pose-v1.json"
    ))
    .unwrap();
    let expected = &contract["expected"];
    let expected_angles = &expected[format!("{surface}_aim_yaw_body")];
    let actors: Vec<_> = updates
        .iter()
        .filter(|record| {
            matches!(&record.operation, Some(crate::world::Operation::Create(create))
            if create.definition == PREPARED_MINE.deploy_definition)
        })
        .cloned()
        .collect();
    assert_eq!(actors.len(), 1, "one deployed create");
    let actor = &actors[0];
    assert!(
        !updates.iter().any(|record| record.entity == actor.entity
            && record.operation.is_none()
            && record.movement.is_some()),
        "no deferred pose"
    );
    let selected = select_frame(
        FrameCandidates {
            tick: 100,
            reliable: &[],
            unreliable: &[],
            queued: &actors,
            movements: &[],
            owner_correction: false,
            priority_movements: 0,
            reliable_only: false,
        },
        |_| 0,
    )
    .unwrap();
    assert_eq!(selected.entities.len(), 1);
    let mut reader = BitReader::new(&selected.payload);
    assert_eq!(reader.var_a().unwrap(), 100);
    assert!(!reader.bit().unwrap());
    assert_eq!(reader.var_a().unwrap(), 0);
    assert_eq!(reader.bits(7).unwrap(), 0b010_0000);
    assert_eq!(reader.bits(7).unwrap(), 1);
    assert_eq!(reader.entity_id().unwrap(), Some(actor.entity));
    assert_eq!(reader.bits(9).unwrap(), 0b1_0100_1011); // no separate movement
    assert_eq!(reader.bits(2).unwrap(), 1);
    let len = reader.bits(14).unwrap() as usize;
    let start = reader.position();
    assert!(!reader.bit().unwrap());
    assert_eq!(reader.guid_index().unwrap(), 0x00ae);
    assert_eq!(reader.bits(8).unwrap(), 0x0e);
    assert!((0..3).all(|_| reader.f32().unwrap().is_finite()));
    let quat: [f32; 4] = std::array::from_fn(|_| reader.f32().unwrap());
    assert_eq!(
        quat,
        std::array::from_fn(|axis| {
            expected["transform_quaternion"][axis].as_f64().unwrap() as f32
        })
    );
    assert!((0..3).all(|_| reader.f32().unwrap() == 1.0));
    assert_eq!(
        angles(&mut reader, true),
        std::array::from_fn(|axis| { expected_angles[axis].as_i64().unwrap() as i16 })
    );
    assert!(!reader.bit().unwrap()); // no roll
    for _ in 0..3 {
        assert_eq!(reader.bits(4).unwrap(), 9);
        reader.advance(24).unwrap();
    }
    assert!(!reader.bit().unwrap()); // no velocity
    reader.advance(len - (reader.position() - start)).unwrap();
}

///(pack): a real hostile hitscan from a distinct enemy wire
/// resolves through the production `room.hitscan` against the mounted plate:
/// the bullet is absorbed by the mesh (no returned actor impact), the pool
/// dies, the owner stream carries the terminal `478` projection as the
/// stream-framed full chunk before the `Destroy`, and no poison settles.
/// A later throw re-creates on the same wire with a clean baseline (silent
/// replacement through the shot path).
/// The contract's terminal frame, mirroring exactly what `mine_terminal`
/// merges at retirement: authored end flag, owner-cleared deployment latch
///(; the fixture names it 1859), the authored end chain
/// riding the projection, and ended visual states (phase 18) ? framed as
/// the second full on the acknowledged baseline stream. The untouched
/// baseline bytes are written to `plain_out` on the way.
pub(super) fn authored_terminal_reference(
    mine_wire: u32,
    baseline: &crate::script_snapshot_wire::ProjectedSnapshot,
    graphs: &orpheus_statescript::script_graph::GraphStore,
    codecs: &orpheus_statescript::script_codecs::CodecTable,
    end_variable: u32,
    end_callouts: &[crate::script_init::FrameCallout],
    plain_out: &mut Vec<u8>,
) -> (Vec<u8>, Vec<u8>) {
    let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs);
    let patched = baseline.with_declared_variable(
        graphs,
        end_variable,
        crate::script_wire::Value::Bool(true),
    );
    let merged = patched
        .with_deployment_latch_cleared(1859)
        .for_scene_entity(mine_wire)
        .with_appended_callouts(end_callouts.iter().cloned().map(|callout| {
            crate::script_init::FrameAction {
                callout,
                values: Default::default(),
            }
        }))
        .with_visual_states_ended(graphs, codecs);
    let control = {
        let patched = baseline.with_declared_variable(
            graphs,
            end_variable,
            crate::script_wire::Value::Bool(true),
        );
        patched
            .with_deployment_latch_cleared(1859)
            .for_scene_entity(mine_wire)
            .with_visual_states_ended(graphs, codecs)
    };
    let plain = baseline.for_scene_entity(mine_wire);
    let plain_payload = encoder.full(&plain).expect("the baseline re-encodes");
    let mut replay = crate::script_stream::BodyStream::new(mine_wire);
    replay.create_arrived();
    let first_chunk = replay.full(&plain_payload, plain).expect("baseline full");
    *plain_out = first_chunk
        .update
        .chunk
        .as_ref()
        .expect("the baseline full carries bytes")
        .clone()
        .into_bytes();
    let first = first_chunk.last;
    replay.arrived(first);
    // Recovery-era carrier: an acknowledged observer delta on the room
    // frame grid ? what the terminal submission and the late pass emit.
    let frame_delta =
        |replay: &mut crate::script_stream::BodyStream<
            crate::script_snapshot_wire::ProjectedSnapshot,
        >,
         snapshot: &crate::script_snapshot_wire::ProjectedSnapshot| {
            encoder
                .queue_delta(
                    replay,
                    snapshot,
                    crate::script_stream::DeltaKind::Observer { resend: true },
                    16,
                )
                .ok()
                .flatten()
                .expect("the terminal frames as an acknowledged observer delta")
                .update
                .chunk
                .expect("the terminal delta carries bytes")
                .into_bytes()
        };
    let terminal = frame_delta(&mut replay, &merged);
    // Independent no-actions control: the same acknowledged rebase with the
    // authored end callouts withheld.
    let control = {
        let mut replay = crate::script_stream::BodyStream::new(mine_wire);
        replay.create_arrived();
        let payload = encoder
            .full(&baseline.for_scene_entity(mine_wire))
            .expect("the baseline re-encodes");
        let base = replay
            .full(&payload, baseline.for_scene_entity(mine_wire))
            .expect("control baseline full");
        replay.arrived(base.last);
        frame_delta(&mut replay, &control)
    };
    (terminal, control)
}

/// One authored enemy volley node's ballistics, parsed through the same
/// production entry the player volley stage uses. The blast amount rides an
/// instigator-scoped expression that needs a running ability VM; the accepted
/// Junkenstein fixture evaluates the very same node to 25.0 (see
/// `scene_assets::tests::junkenstein`), so the probe pins that authored value
/// as a plain float and every other field keeps its raw authored form.
pub(super) fn authored_grenade_ballistics(
    store: &crate::script_graph::GraphStore,
) -> crate::projectile_flight::ProjectileBallistics {
    let source = store
        .graph(0x01e9)
        .expect("prepared flashbang volley graph")
        .nodes
        .iter()
        .find(|node| {
            node.class == "STUStatescriptStateWeaponVolley"
                && node.field("m_D2D11CE9.m_0D30E40C").is_some()
        })
        .expect("volley node with an authored blast ring");
    let mut fields = source.fields.clone();
    let constant = serde_json::json!({
        "$": "STUConfigVarFloat", "m_EE729DCB": 0, "m_value": 25.0
    });
    fields["m_D2D11CE9"]["m_modifyHealth"]["m_amount"] = constant.clone();
    if let Some(direct) = fields.get_mut("m_6396149F") {
        if direct
            .get("m_amount")
            .is_some_and(|value| value.get("m_configVars").is_some())
        {
            direct["m_amount"] = constant;
        }
    }
    crate::projectile_flight::ProjectileBallistics::from_fields(&fields, |value| {
        crate::script_expr::evaluate(value, &mut crate::script_expr::EmptyContext)
    })
    .unwrap()
    .expect("authored explosive")
}

/// Lane geometry for the splash matrix: the shelf the plate deploys on, a
/// world floor for the grenades to land on, and one vertical fin so a blast
/// can be occluded without touching the mine.
pub(super) fn splash_cache(wall_z: f64) -> crate::collision_cache::CollisionCache {
    use crate::collision_cache::CollisionCache;
    let tri = |corners: [i32; 3]| crate::collision_cache::Triangle {
        corners,
        wings: [-1; 3],
        mask: 0x18,
        surface: 0,
    };
    let vertices: Vec<[f32; 3]> = vec![
        // shelf under which the plate deploys (normal -z),
        [-2.0, 0.0, wall_z as f32],
        [-2.0, 4.0, wall_z as f32],
        [2.0, 0.0, wall_z as f32],
        [2.0, 4.0, wall_z as f32],
        // world floor (normal +z)
        [-8.0, -8.0, 0.0],
        [8.0, -8.0, 0.0],
        [-8.0, 8.0, 0.0],
        [8.0, 8.0, 0.0],
        // vertical fin at x = 1 (normal +x), between the mine and the far side
        [1.0, 0.0, 0.0],
        [1.0, 4.0, 0.0],
        [1.0, 0.0, 4.0],
        [1.0, 4.0, 4.0],
    ];
    CollisionCache {
        header: serde_json::from_str(
            r#"{"meshes":[[12,12]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
        )
        .unwrap(),
        meshes: vec![crate::collision_cache::Mesh {
            vertices,
            triangles: vec![
                tri([0, 1, 2]),
                tri([2, 1, 3]),
                tri([0, 2, 1]),
                tri([2, 3, 1]), // shelf, solid from both sides
                tri([4, 5, 6]),
                tri([6, 5, 7]),
                tri([4, 6, 5]),
                tri([6, 7, 5]), // floor, solid from both sides
                tri([8, 9, 10]),
                tri([10, 9, 11]),
                tri([8, 10, 9]),
                tri([10, 11, 9]), // fin, solid from both sides
            ],
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    }
}

pub(super) fn is_deployed(wire: u32) -> bool {
    crate::game_combat::mine_room::is_deployed_identity(wire)
}
