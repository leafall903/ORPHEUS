//! Synthetic ability inputs exercise the real body VM, movement and room settlement.
use super::*;
use crate::{
    contact_world::ContactWorld,
    game_content::PRACTICE_RANGE_MODE,
    game_heroes::Hero,
    game_hitscan::{DamageFalloff, DamageTags, HitTargetPolicy},
    game_replication::{BodyStep, OwnerBodyRuntime},
    mover_settings::MoverSettings,
    script_codecs::CodecTable,
    script_expr::Value,
    script_graph::GraphStore,
    script_init::RoomMessage,
    script_player::{PlayerBodyFactory, fixture_body_factory, fixture_hitscan_factory},
};
use serde_json::{Value as Json, json};

macro_rules! fixture {
    ($name:literal) => {
        serde_json::from_str::<Json>(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../fixtures/behavior/",
            $name,
            "-v1.json"
        )))
        .unwrap()
    };
}

mod scripts;
use scripts::*;

fn message(id: u64) -> RoomMessage {
    RoomMessage {
        id,
        parameters: Default::default(),
    }
}

fn round(amount: f64) -> HitDefinition {
    HitDefinition {
        tags: DamageTags::EMPTY,
        amount,
        loadout: None,
        critical: 1.,
        falloff: None,
    }
}

const FORWARD: Vec3 = [0.0, 0.0, 1.0];
const EYE: Vec3 = [1.0, 3.0, 3.0];

struct Scenario {
    room: RoomSimulation,
    id: BodyId,
    bots: Vec<u32>,
    start: u32,
}

impl Scenario {
    fn new(factory: PlayerBodyFactory, input: &Json) -> Self {
        Self::at(
            factory,
            serde_json::from_value::<Vec<(u8, Vec3)>>(input["bots"].clone()).unwrap(),
        )
    }

    fn at(factory: PlayerBodyFactory, spawns: impl IntoIterator<Item = (u8, Vec3)>) -> Self {
        let bots = fixture_bots_at(spawns);
        let wires = bots.iter().map(|bot| bot.entity).collect();
        let mut room = RoomSimulation::new(bots).unwrap();
        room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
        let (id, start) = Self::spawn(&mut room, factory, 1, 0);
        room.prepare_spatial_frame(start).unwrap();
        Self {
            room,
            id,
            bots: wires,
            start,
        }
    }

    fn spawn(
        room: &mut RoomSimulation,
        factory: PlayerBodyFactory,
        generation: u64,
        offset: u32,
    ) -> (BodyId, u32) {
        let (_, mut spawn) = fixture_body_factory();
        spawn.frame += offset;
        let id = BodyId {
            entity: spawn.entity,
            generation,
        };
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(Vec::new()).unwrap()),
            spawn.pose.position,
            0,
            MOVER_CATEGORY,
        )
        .unwrap();
        let mut runtime = factory.start(spawn).unwrap();
        runtime
            .set_entity_variable(1, Value::Entity(id.entity))
            .unwrap();
        room.spawn_player_body(PlayerBodyState::new(
            id,
            spawn.controller,
            spawn.slot,
            0,
            SOLDIER,
            mover,
            Some(Box::new(runtime)),
            spawn.frame,
            None,
        ))
        .unwrap();
        (id, spawn.frame)
    }

    /// Respawn on the same wire so stale effects cannot hide behind a new ID.
    fn replace_body(&mut self, offset: u32) {
        let old = self.id;
        let (id, frame) = Self::spawn(
            &mut self.room,
            fixture_hitscan_factory(20.),
            old.generation + 1,
            offset,
        );
        assert_eq!(frame, self.start + offset);
        assert_eq!(id.entity, old.entity);
        assert!(self.room.player_body(old).is_none());
        self.id = id;
        self.room.prepare_spatial_frame(frame).unwrap();
        assert_eq!(self.hp(), 200.);
    }

    fn hp(&self) -> f64 {
        self.room
            .player_body(self.id)
            .unwrap()
            .vitals()
            .unwrap()
            .total()
    }

    fn hit(&mut self, offset: u32, damage: f64) {
        let frame = self.start + offset;
        self.room
            .apply_health(
                self.id.entity,
                HealthEffect::Damage(damage),
                Death {
                    frame,
                    time: 0.0,
                    killer: self.bots[0],
                },
                Duration::ZERO,
                None,
            )
            .unwrap()
            .unwrap();
    }

    fn settle(&mut self, offset: u32) -> usize {
        let runtime = self
            .room
            .player_body_mut(self.id)
            .unwrap()
            .runtime
            .as_mut()
            .unwrap();
        let snap = runtime.snapshot().unwrap();
        assert!(snap.diagnostics.is_empty(), "{:?}", snap.diagnostics);
        let requests = runtime.take_script_requests();
        let count = requests.len();
        self.room
            .settle_test_script_requests(self.id.entity, requests, self.start + offset)
            .unwrap();
        count
    }

    fn step(&mut self, offset: u32, buttons: u32) -> usize {
        self.shots(offset, buttons).len()
    }

    fn shots(&mut self, offset: u32, buttons: u32) -> Vec<PosedShot> {
        let frame = self.start + offset;
        self.room.prepare_spatial_frame(frame).unwrap();
        let body = self.room.player_body_mut(self.id).unwrap();
        let runtime = body.runtime.as_mut().unwrap();
        let command = Command {
            frame,
            buttons,
            ..Default::default()
        };
        runtime
            .advance(command, &body.mover, BodyStep::Posed)
            .unwrap();
        body.frame = frame;
        runtime.take_shots(Some(command), &body.mover)
    }

    fn signal(&mut self, topic: u64) {
        let runtime = self
            .room
            .player_body_mut(self.id)
            .unwrap()
            .runtime
            .as_mut()
            .unwrap();
        assert_eq!(
            runtime
                .receive_deployment_message(self.id.entity, message(topic))
                .unwrap(),
            1
        );
    }

    fn combat(spawns: impl IntoIterator<Item = (u8, Vec3)>) -> Self {
        Self::at(fixture_hitscan_factory(20.0), spawns)
    }

    fn contact(&mut self, source: u32, offset: u32, damage: f64, changes: &[(u32, Option<Vec3>)]) {
        let frame = self.start + offset;
        self.room.prepare_spatial_frame(frame).unwrap();
        let mut requests = RoomScriptRequests::default();
        assert!(requests.queue_contact_damage(
            &self.room.spatial_frame().unwrap(),
            frame,
            damage,
            changes
        ));
        self.room
            .settle_test_script_requests(source, requests.take(), frame)
            .unwrap();
    }

    fn move_bot(&mut self, index: usize, position: Vec3) {
        self.room
            .state_mut(self.bots[index])
            .unwrap()
            .unwrap()
            .bot
            .position = position;
    }

    fn healths(&self) -> Vec<f64> {
        let health = self.room.body_healths().unwrap();
        self.bots.iter().map(|w| health[w]).collect()
    }

    // Check the post-settlement queue the owner actually receives. A heal has
    // both a hit-confirm and a recipient event, never an elimination.
    fn healing_feedback(&mut self) -> Vec<(u32, f64, bool)> {
        use crate::game_combat_messages::CombatNotice;
        let mut confirms = Vec::new();
        let mut events = Vec::new();
        for cue in self.room.take_player_cues() {
            assert_eq!(cue.listener, self.id);
            match cue.notice {
                CombatNotice::HealConfirm { target, amount, .. } => confirms.push((target, amount)),
                CombatNotice::HealEvent {
                    healer,
                    target,
                    amount,
                    full,
                    ..
                } => {
                    assert_eq!(healer, self.id.entity);
                    assert_ne!(healer, target);
                    assert!(amount.is_finite() && amount > 0.);
                    events.push((target, amount, full));
                }
                CombatNotice::Voice { .. } => {}
                other => panic!("unexpected feedback during healing: {other:?}"),
            }
        }
        assert_eq!(
            confirms,
            events.iter().map(|&(t, a, _)| (t, a)).collect::<Vec<_>>()
        );
        events
    }

    fn motion(&mut self, offset: u32, buttons: u32) -> (Vec3, Vec3) {
        let index = crate::collision_index::TriangleIndex::new([]).unwrap();
        self.motion_on(&index, offset, buttons, 0)
    }

    fn motion_on(
        &mut self,
        index: &crate::collision_index::TriangleIndex,
        offset: u32,
        buttons: u32,
        right: i8,
    ) -> (Vec3, Vec3) {
        self.step(offset, buttons);
        let body = self.room.player_body_mut(self.id).unwrap();
        for (frame, change, server_only) in body.runtime.as_mut().unwrap().take_velocity_changes() {
            body.mover
                .queue_script_velocity_change(frame, change, server_only);
        }
        body.mover
            .step(
                index,
                Command {
                    frame: self.start + offset,
                    buttons,
                    right,
                    ..Default::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        let pose = body.mover.pose();
        (pose.position, pose.velocity)
    }

    fn shoot(
        &mut self,
        offset: u32,
        origin: Vec3,
        reach: f64,
        hit: HitDefinition,
        policy: HitTargetPolicy,
    ) -> Option<BotHit> {
        let tick = self.start + offset;
        self.resolve_ray(
            PosedHitscan {
                source: self.id.entity,
                origin,
                direction: FORWARD,
                command: Command {
                    frame: tick,
                    ..Default::default()
                },
                shot_frame: tick,
                reach,
                hit,
                knockback: None,
            },
            policy,
        )
    }

    fn resolve_ray(&mut self, shot: PosedHitscan, policy: HitTargetPolicy) -> Option<BotHit> {
        let movers =
            crate::mover_settings::MoverCatalog::with_entries([(2, MoverSettings::default())]);
        let ground = fixture_ground();
        let queries = BotQueries::new(false, &movers, &ground, None);
        let tick = shot.shot_frame;
        self.room.activate_combat();
        self.room.prepare_spatial_frame(tick).unwrap();
        self.room
            .hitscan_with_policy(
                &queries,
                shot,
                policy,
                ShotContext {
                    team: 0,
                    quanta: RETAIL_QUANTA,
                    tick,
                    now: Duration::ZERO,
                },
                |_| true,
            )
            .unwrap()
    }

    fn change(&mut self, source: u32, target: u32, offset: u32, effect: HealthEffect) -> f64 {
        self.room
            .apply_health(
                target,
                effect,
                Death {
                    frame: self.start + offset,
                    time: 0.,
                    killer: source,
                },
                Duration::ZERO,
                None,
            )
            .unwrap()
            .map_or(0., |change| change.delta)
    }

    fn pulse(&mut self, offset: u32) -> usize {
        assert_eq!(self.step(offset, 0), 0);
        self.settle(offset)
    }

    fn projectile(&mut self, offset: u32, button: u32) -> AdmittedFlight {
        let mut shots = self.shots(offset, button);
        assert_eq!(shots.len(), 1);
        let PosedShot::Projectile(projectile) = shots.remove(0) else {
            panic!("expected projectile")
        };
        let launch_frame = self.start + offset;
        let mut flight = ProjectileFlight::new(
            projectile.ballistics,
            projectile.origin,
            projectile.direction,
            Some(launch_frame),
        )
        .unwrap()
        .with_target_policy(projectile.target_policy)
        .with_piercing(projectile.piercing)
        .with_post_bounce_fuse(projectile.post_bounce_fuse)
        .with_sticky_delay(projectile.sticky_delay)
        .with_direct_knockback(projectile.direct_knockback)
        .with_effects(projectile.direct_effect, projectile.blast_effect);
        if let Some(gravity) = projectile.gravity {
            flight = flight.with_gravity(gravity);
        }
        flight.source_volley = Some(projectile.shot);
        AdmittedFlight {
            flight,
            token: ProjectileToken::server_only(7101 + u64::from(offset)),
            launch_frame,
            expiry_volley: projectile.expiry_volley,
            stun: projectile.stun,
            hit_effect: projectile.hit_effect,
            impact_spawn: projectile.impact_spawn,
            mine: projectile.mine,
            presentation: projectile.presentation,
        }
    }

    fn fly(
        &mut self,
        offset: u32,
        launches: Vec<AdmittedFlight>,
    ) -> (Vec<FlightOutcome>, Vec<BotHit>) {
        let movers =
            crate::mover_settings::MoverCatalog::with_entries([(2, MoverSettings::default())]);
        let ground = fixture_ground();
        let queries = BotQueries::new(false, &movers, &ground, None);
        let tick = self.start + offset;
        self.room.activate_combat();
        self.room.prepare_spatial_frame(tick).unwrap();
        self.room
            .advance_projectiles(
                &queries,
                7,
                self.id,
                launches,
                ShotContext {
                    team: 0,
                    quanta: RETAIL_QUANTA,
                    tick,
                    now: Duration::ZERO,
                },
                |_| true,
            )
            .unwrap()
    }

    fn resolve(&mut self, launch: AdmittedFlight) -> Vec<BotHit> {
        let start = launch.launch_frame - self.start;
        let mut launches = vec![launch];
        for tick in start..=start + 150 {
            let (ended, hits) = self.fly(tick, std::mem::take(&mut launches));
            if ended.is_empty() {
                assert!(hits.is_empty());
                continue;
            }
            assert!(
                matches!(
                    ended.as_slice(),
                    [FlightOutcome::Ended { impact: true, .. }]
                ),
                "expected a single impact at +{tick}"
            );
            let (late, extra) = self.fly(tick + 1, vec![]);
            assert!(late.is_empty() && extra.is_empty());
            return hits;
        }
        panic!("projectile never resolved");
    }

    /// Load through the same catalog reader as a prepared room. The node
    /// lists are inert, so only status classification reads these fields.
    fn status_room(spawns: impl IntoIterator<Item = (u8, Vec3)>) -> Self {
        Self::status_room_with(
            spawns,
            volley_graph(20, gun(1, 8., 20.), true),
            vec![],
            json!([]),
        )
    }

    fn status_room_with(
        spawns: impl IntoIterator<Item = (u8, Vec3)>,
        root: Json,
        mut extra: Vec<Json>,
        classes: Json,
    ) -> Self {
        let mut graphs = status_graphs();
        graphs.append(&mut extra);
        let data = json!({"version":1,"graphs":graphs,"missing":[],"bodies":{},"authored_classes":classes});
        let catalog = crate::status_catalog::StatusScriptsCatalog::load(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../fixtures/behavior/hero-room-status-v1.json"
        ))
        .unwrap();
        let mut s = Self::at(
            factory_with_graphs(root, classes, graphs).with_status_scripts(Arc::clone(&catalog)),
            spawns,
        );
        s.room.set_status_scripts(catalog);
        s.room.set_script_graphs(
            Arc::new(GraphStore::from_json(&serde_json::to_vec(&data).unwrap()).unwrap()),
            PRACTICE_RANGE_MODE,
        );
        s
    }

    fn status(&mut self, effect: u64, source: u32, target: u32, ally: bool, offset: u32) {
        self.room
            .apply_projectile_status_effect(effect, source, target, ally, self.start + offset);
    }
}

mod ana;
mod ashe;
mod baptiste;
mod bastion;
mod mei;
mod pharah;
mod reaper;
mod symmetra;
mod winston;
mod zenyatta;
