use super::*;
use crate::{
    game_content::GameMap, game_heroes::SOLDIER, game_instance::RETAIL_QUANTA,
    scene_assets::SceneAssets,
};

const SCRIPT_RAY_SITE: crate::script_init::Site = crate::script_init::Site {
    entity: 91,
    instance: 2,
    graph: 93,
    node: Some(4),
};

pub(super) fn fixture_bots() -> Vec<Bot> {
    fixture_bots_at([(1, [1.0, 0.0, 0.0]), (1, [2.0, 0.0, 0.0])])
}

pub(super) fn fixture_bots_at(spawns: impl IntoIterator<Item = (u8, [f64; 3])>) -> Vec<Bot> {
    let spawners: Vec<_> = spawns
        .into_iter()
        .map(|(team, position)| {
            serde_json::json!({
                "hero": "0x01", "team": team, "position": position,
                "rotation": [0, 0, 0, 1], "graphs": []
            })
        })
        .collect();
    let catalog = serde_json::json!({
        "heroes": {"0x01": {"name": "Test bot", "body": "0x02", "health": 100}},
        "maps": {"0x03": {"hints": {}, "spawners": spawners}}
    });
    crate::game_bots::BotCatalog::from_json(&catalog.to_string())
        .unwrap()
        .make(3, |_| crate::game_bots::BotWalk::default())
}

fn check_spatial_candidates_frame(free_for_all: bool) {
    use crate::{contact_world::ContactWorld, mover::Mover, mover_settings::MoverSettings};

    let bots = fixture_bots();
    let moving_bot = bots[0].entity;
    let initial_bot_position = bots[0].position;
    let dying_bot = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let frame = FIXTURE_CONTEXT.tick;
    let player = BodyId {
        entity: 9,
        generation: 1,
    };
    let player_position = [4.0, 0.0, 2.0];
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        player_position,
        0,
        0x08,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        player, 8, 0, 0, 1, mover, None, frame, None,
    ))
    .unwrap();

    room.prepare_spatial_frame(frame).unwrap();
    assert!(room.spatial().spatial_frame.is_none());

    room.enable_spatial_queries(
        free_for_all,
        Arc::new(fixture_ground()),
        crate::script_graph::RoomSpatialNeeds::EntityTags,
    );
    room.prepare_spatial_frame(frame).unwrap();
    let (captured, initial) = room.spatial().spatial_frame.as_ref().unwrap();
    assert_eq!(*captured, frame);
    assert_eq!(initial.candidates().len(), 3);
    assert!(!RoomScriptRequests::default().queue_health(initial, player.entity, -1.0));
    let bot_team = (!free_for_all).then_some(1);
    assert!(
        initial
            .candidates()
            .iter()
            .any(|row| row.entity == dying_bot && row.team == bot_team)
    );
    let initial_bot = SpatialCandidate {
        entity: moving_bot,
        position: initial_bot_position,
        team: bot_team,
    };
    assert!(initial.candidates().contains(&initial_bot));
    assert!(initial.candidates().contains(&SpatialCandidate {
        entity: player.entity,
        position: player_position,
        team: (!free_for_all).then_some(0),
    }));
    let initial_facts = initial.entity_facts().unwrap();
    assert_eq!(initial_facts.len(), 3);
    assert_eq!(initial_facts[&moving_bot].team, bot_team);
    assert!(initial_facts[&dying_bot].alive);
    assert_eq!(
        initial_facts[&player.entity].team,
        (!free_for_all).then_some(0)
    );
    let initial = Arc::clone(initial);

    let new_position = [10.0, 0.0, -2.0];
    room.body_mut(moving_bot).unwrap().position = new_position;
    room.apply_bot_impact(
        7,
        frame,
        FIXTURE_CONTEXT,
        &fixture_impact(dying_bot, 10000.0),
    )
    .unwrap()
    .unwrap();
    assert!(room.retire_player_body(player));
    room.prepare_spatial_frame(frame).unwrap();
    let (_, same_frame) = room.spatial().spatial_frame.as_ref().unwrap();
    assert!(Arc::ptr_eq(same_frame, &initial));

    room.prepare_spatial_frame(frame + 1).unwrap();
    let (captured, next) = room.spatial().spatial_frame.as_ref().unwrap();
    assert_eq!(*captured, frame + 1);
    assert_eq!(
        next.candidates(),
        &[SpatialCandidate {
            entity: moving_bot,
            position: new_position,
            team: bot_team,
        }]
    );
    assert!(initial.candidates().contains(&initial_bot));
    let next_facts = next.entity_facts().unwrap();
    assert!(!next_facts[&dying_bot].alive);
    assert_eq!(next_facts[&dying_bot].team, bot_team);
    assert!(!next_facts.contains_key(&player.entity));
    assert!(initial.entity_facts().unwrap()[&dying_bot].alive);
    // A shot can land after its shooter died, and the victim's script asks who controlled it.
    assert_eq!(next.actor_controller(dying_bot), None);
    assert_eq!(next.last_controller(dying_bot), Some(0));
    assert_eq!(next.actor_owner(dying_bot), Some(0));
}

mod aim_samples;
mod deflect_trajectory;
mod encounter_ecs;
mod faulted_owner_vitals;
mod hardpoint_fallback;
mod junkenstein;
mod mine_presentation;
mod placed_radius;
mod placement_recipients;
mod profiled_radius;
mod projectile_expiry;
mod settled_bonus;
mod swept_displacement;

pub(super) fn fixture_impact(entity: u32, damage: f64) -> Impact {
    Impact {
        boost_sources: Default::default(),
        tags: crate::game_hitscan::DamageTags::EMPTY,
        entity,
        distance: 1.0,
        damage,
        critical: false,
        loadout: None,
        impulse: None,
        geometry: None,
    }
}

pub(super) const FIXTURE_CONTEXT: ShotContext = ShotContext {
    team: 0,
    quanta: RETAIL_QUANTA,
    tick: 1000,
    now: Duration::from_secs(4),
};

pub(super) fn state(bots: &RoomSimulation, wire_id: u32) -> Option<&BotState> {
    bots.world.get(*bots.actors_index().by_wire.get(&wire_id)?)
}

pub(super) fn flight_fixture(owner: BodyId, speed: f64) -> AdmittedFlight {
    use crate::game_projectiles::{OwnerProjectiles, ProjectileLeases};

    let frame = FIXTURE_CONTEXT.tick;
    let definition = 0x0400_0000_0000_072c;
    let leases = ProjectileLeases::new(0, frame, [definition]).unwrap();
    let token = OwnerProjectiles::new(owner.entity, leases)
        .admit(
            ShotEvent {
                entity: owner.entity,
                instance: 1,
                graph: 42,
                raw_state: 0,
                frame,
                time_ms: 0,
                activation: 1,
                activation_ms: 0,
                ordinal: 0,
            },
            definition,
            3,
        )
        .unwrap();
    let flight = ProjectileFlight::new(
        ProjectileBallistics {
            speed,
            lifetime: 0.04,
            max_distance: None,
            sticks_on_impact: false,
            terrain_rebound: None,
            terrain_radius: 0.0,
            radius: 0.0,
            definition: Some(definition),
            direct: None,
            blast: None,
        },
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        None,
    )
    .unwrap();
    AdmittedFlight {
        expiry_volley: None,
        token,
        launch_frame: 0,
        flight,
        stun: None,
        hit_effect: None,
        impact_spawn: None,
        mine: None,
        presentation: None,
    }
}

fn finish_controller_fixture(
    termination: bool,
    pull: bool,
) -> (RoomSimulation, bevy_ecs::entity::Entity, u32) {
    use crate::game_combat::projectile_controllers::{FlightPull, PROJECTILE_TERMINATED};
    use crate::script_graph::GraphStore;
    use serde_json::json;

    let definition = 0x0400_0000_0000_072c_u64;
    let message = if termination {
        PROJECTILE_TERMINATED
    } else {
        0x0240_0000_0000_0701
    };
    let graph = json!({
        "index": 30, "items": 1,
        "nodes": [{"pos": 0, "uid": 0, "rid": 0, "remote": -1, "state": null,
            "class": "STUStatescriptEntryGameMessage",
            "fields": {"m_2BBEEAB8": false, "m_ADEB6E05": false,
                "m_gameMessage": {"m_gameMessage": format!("0x{message:016X}")}},
            "server_only": false, "client_only": false}],
        "states": [], "entries": [0], "remote": [], "sync_vars": [],
        "unknown_nodes": [], "fields": {}, "containers": {},
        "header": {"m_nodesBitCount": 4, "m_statesBitCount": 4,
            "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4}
    });
    let bundle = json!({"version": 1, "bodies": {}, "graphs": [graph], "missing": [],
        "persistent_projectiles": {(format!("0x{definition:016X}")): {
            "components": ["STUStatescriptComponent"],
            "graphs": [{"graph": 30, "m_75408640": 0}]
        }}
    });
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_script_graphs(
        Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap()),
        1,
    );
    let owner = BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    let mut launch = flight_fixture(owner, 100.0);
    let pull = pull.then_some(FlightPull {
        activate: message,
        radius: 4.0,
        speed: 12.0,
        delay: 1,
        move_timeout: 1,
        requested: false,
        since: None,
        targets: Vec::new(),
    });
    let wire = room
        .spawn_scripted_projectile_actor(
            owner.entity,
            0,
            definition,
            launch.flight.position(),
            launch.flight.velocity(),
            0,
            FIXTURE_CONTEXT.tick,
            launch.token,
            pull,
        )
        .unwrap();
    assert!(room.deployable(wire).unwrap().component.is_some());
    launch.flight.script_entity = Some(wire);
    let entity = room.world.spawn(launch).id();
    (room, entity, wire)
}

fn check_pull_activation_routes_only_from_owner(authored: bool) {
    use crate::{
        contact_world::ContactWorld, mover_settings::MoverSettings, script_init::RoomMessage,
    };

    let (mut room, _, wire) = finish_controller_fixture(false, true);
    let owner = 0xa000_0101;
    let other = 0xa000_0102;
    for entity in [owner, other] {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(Vec::new()).unwrap()),
            [0.0, 0.0, 0.0],
            0,
            0x08,
        )
        .unwrap();
        room.spawn_player_body(PlayerBodyState::new(
            BodyId {
                entity,
                generation: 1,
            },
            entity + 100,
            0,
            0,
            1,
            mover,
            None,
            FIXTURE_CONTEXT.tick,
            None,
        ))
        .unwrap();
    }
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    room.prepare_spatial_frame(FIXTURE_CONTEXT.tick).unwrap();
    let send = |room: &mut RoomSimulation, sender| {
        let source = room.sample_health_body(sender).unwrap();
        let frame = room.spatial_frame().unwrap();
        let mut outbox = RoomScriptRequests::default();
        let message = RoomMessage {
            id: 0x0240_0000_0000_0701,
            parameters: Default::default(),
        };
        let queued = if authored {
            outbox.queue_authored_message(&frame, wire, message)
        } else {
            outbox.queue_message(&frame, wire, message)
        };
        assert!(queued);
        room.settle_script_request(
            outbox.take().pop().unwrap(),
            source,
            FIXTURE_CONTEXT.tick,
            FIXTURE_CONTEXT.now,
        )
        .unwrap();
    };
    send(&mut room, other);
    assert!(
        !room
            .deployable(wire)
            .unwrap()
            .pull
            .as_ref()
            .unwrap()
            .requested
    );
    send(&mut room, owner);
    assert!(
        room.deployable(wire)
            .unwrap()
            .pull
            .as_ref()
            .unwrap()
            .requested,
        "authored={authored}"
    );
}

pub(super) fn fixture_ground() -> crate::collision_scene::CollisionScene {
    use crate::{
        collision_cache::{CollisionCache, Mesh, Triangle},
        collision_scene::CollisionScene,
    };

    let cache = CollisionCache {
        header: serde_json::from_str(
            r#"{"meshes":[[3,1]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
        )
        .unwrap(),
        meshes: vec![Mesh {
            vertices: vec![[-1.0, 0.0, 0.0], [-1.0, 2.0, 0.0], [-1.0, 0.0, 1.0]],
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: 0x18,
                surface: 0,
            }],
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    CollisionScene::movement_probe(&cache, &Default::default()).unwrap()
}

// Temporary-control coverage drives the delivery through its public input and
// presentation entry points: the delivery-private record tags and refresh/drive
// helpers are not nameable from this sibling module.
struct ControlLeaseOwner {
    inner: Box<dyn crate::game_replication::OwnerBodyRuntime>,
    lease: Arc<std::sync::Mutex<Option<crate::game_replication::TemporaryControl>>>,
}

impl crate::game_replication::OwnerBodyRuntime for ControlLeaseOwner {
    fn temporary_control(&mut self) -> Option<crate::game_replication::TemporaryControl> {
        *self.lease.lock().unwrap()
    }
    fn receive_applied_damage(
        &mut self,
        damage: crate::game_combat::AppliedDamage,
    ) -> std::io::Result<()> {
        self.inner.receive_applied_damage(damage)
    }
    fn receive_applied_heal(
        &mut self,
        source: u32,
        target: u32,
        amount: f64,
    ) -> std::io::Result<()> {
        self.inner.receive_applied_heal(source, target, amount)
    }
    fn begin_state(
        &mut self,
        instance: u16,
        raw: u16,
    ) -> Result<(), crate::script_init::InitFault> {
        self.inner.begin_state(instance, raw)
    }
    fn receive_room_message(
        &mut self,
        sender: u32,
        message: crate::script_init::RoomMessage,
    ) -> Result<usize, crate::script_init::InitFault> {
        self.inner.receive_room_message(sender, message)
    }
    fn receive_host_event(
        &mut self,
        event: crate::script_init::HostEvent,
        context: crate::script_init::HostHealthContext,
    ) -> Result<usize, crate::script_init::InitFault> {
        self.inner.receive_host_event(event, context)
    }
    fn receive_authored_hit_feedback(
        &mut self,
        event: crate::script_init::HostEvent,
        context: &crate::script_init::HostHealthContext,
        variant: f32,
    ) -> Result<usize, crate::script_init::InitFault> {
        self.inner
            .receive_authored_hit_feedback(event, context, variant)
    }
    fn receive_authored_elimination_feedback(
        &mut self,
        target: Arc<crate::script_init::HealthTargetFacts>,
    ) -> Result<usize, crate::script_init::InitFault> {
        self.inner.receive_authored_elimination_feedback(target)
    }
    fn snapshot(&self) -> Option<&crate::script_init::Snapshot> {
        self.inner.snapshot()
    }
    fn encoder(&self) -> crate::script_snapshot_wire::SnapshotEncoder<'_> {
        self.inner.encoder()
    }
    fn advance(
        &mut self,
        command: crate::commands::Command,
        mover: &crate::mover::Mover,
        step: crate::game_replication::BodyStep,
    ) -> std::io::Result<()> {
        self.inner.advance(command, mover, step)
    }
    fn frame_ms(&self) -> u32 {
        self.inner.frame_ms()
    }
    fn vitals(&self) -> Option<&crate::vitals::Vitals> {
        self.inner.vitals()
    }
    fn take_vitals(&mut self) -> Option<crate::vitals::Vitals> {
        self.inner.take_vitals()
    }
    fn heal(&mut self, amount: f64) -> f64 {
        self.inner.heal(amount)
    }
    fn receive_damage(
        &mut self,
        amount: f64,
        source: crate::vitals::Death,
        tags: &crate::script_init::HitTags,
    ) -> crate::vitals::Damage {
        self.inner.receive_damage(amount, source, tags)
    }
    fn receive_damage_with_options(
        &mut self,
        amount: f64,
        source: crate::vitals::Death,
        tags: &crate::script_init::HitTags,
        options: crate::vitals::DamageOptions,
    ) -> crate::vitals::Damage {
        self.inner
            .receive_damage_with_options(amount, source, tags, options)
    }
    fn publish_death(
        &mut self,
        killer: u32,
        impact: Option<&Impact>,
        source: Option<crate::game_combat::DeathSourceFacts>,
    ) -> Result<(), crate::script_init::InitFault> {
        self.inner.publish_death(killer, impact, source)
    }
    fn take_health_update(&mut self) -> Option<crate::world::Component> {
        self.inner.take_health_update()
    }
    fn take_script_requests(&mut self) -> Vec<crate::game_combat::RoomScriptRequest> {
        self.inner.take_script_requests()
    }
    fn set_spatial_frame(&mut self, frame: Arc<crate::game_combat::RoomSpatialFrame>) {
        self.inner.set_spatial_frame(frame);
    }
    fn set_team_member_counts(&mut self, counts: crate::game_instance::TeamMemberCounts) {
        self.inner.set_team_member_counts(counts);
    }
    fn owner_move(&self) -> Option<(crate::script_init::MoveToKey, [f64; 3], f64)> {
        self.inner.owner_move()
    }
    fn authored_facing(&self) -> Option<[i32; 2]> {
        self.inner.authored_facing()
    }
    fn move_request(&self) -> Option<([f64; 3], f64)> {
        self.inner.move_request()
    }
    fn mover_override(&self) -> Option<crate::mover_settings::MoverSettings> {
        self.inner.mover_override()
    }
    fn take_body_swap(&mut self) -> Option<u64> {
        self.inner.take_body_swap()
    }
    fn take_started_abilities(&mut self) -> u64 {
        self.inner.take_started_abilities()
    }
    fn set_room_activity(&mut self, activity: crate::game_replication::OwnerRoomActivity) {
        self.inner.set_room_activity(activity);
    }
    fn receive_respawn(&mut self) -> Result<usize, crate::script_init::InitFault> {
        self.inner.receive_respawn()
    }
    fn wheel_actions_available(&self) -> bool {
        self.inner.wheel_actions_available()
    }
}

fn temporary_control_forward(frame: u32) -> crate::commands::Command {
    crate::commands::Command {
        frame,
        forward: 127,
        ..crate::commands::Command::default()
    }
}

struct ControlFixture {
    scene: crate::scene_assets::PreparedScene,
    source: crate::game_replication::BodyId,
    pet: u32,
    lease: Arc<std::sync::Mutex<Option<crate::game_replication::TemporaryControl>>>,
    controller: u32,
    create: crate::world::EntityUpdate,
}

fn control_fixture() -> ControlFixture {
    use crate::{
        contact_world::ContactWorld, game_heroes::HeroCatalog, mover::Mover,
        mover_settings::MoverSettings, scene_assets::PreparedScene, script_codecs::CodecTable,
        script_graph::GraphStore, script_init::MoveToKey,
    };
    use serde_json::{Value as Json, json};

    const BODY_GRAPH: u32 = 0x0033;
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/room-pet-movement-delivery-v1.json"
    ))
    .unwrap();
    let definition =
        orpheus_core::parse_guid(fixture["input"]["definition"].as_str().unwrap()).unwrap();
    let position: [f64; 3] = serde_json::from_value(fixture["input"]["position"].clone()).unwrap();
    let graphs = json!({
        "version": 1, "missing": [],
        "graphs": [{
            "index": BODY_GRAPH, "items": 0, "nodes": [], "states": [],
            "entries": [], "remote": [], "sync_vars": [], "containers": {},
            "unknown_nodes": [],
            "header": {
                "m_nodesBitCount": 1, "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 1, "m_syncVarsBitCount": 1
            },
            "fields": {"m_publicSchema": {"$": "STUStatescriptSchema", "m_entries": []}}
        }],
        "bodies": {(fixture["input"]["definition"].as_str().unwrap()): {
            "name": "Synthetic controllable pet", "manager": null,
            "graphs": [{"graph": BODY_GRAPH, "m_75408640": 0}], "weapons": []
        }}
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&graphs).unwrap()).unwrap());
    let mut scene = PreparedScene::fixture_for_owner_admission(HeroCatalog::default());
    let mode = scene.map().mode_guid;
    let room = scene.simulation_mut();
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    room.set_script_graphs(graphs, mode);
    room.set_script_codecs(Arc::new(
        CodecTable::from_json(crate::script_snapshot_wire::FIXTURE_CODECS).unwrap(),
    ));

    let (factory, spawn) = crate::script_player::fixture_body_factory();
    let source = crate::game_replication::BodyId {
        entity: spawn.entity,
        generation: 1,
    };
    let lease = Arc::new(std::sync::Mutex::new(Some(
        crate::game_replication::TemporaryControl {
            key: MoveToKey {
                instance: 1,
                raw: 0,
                activation: 1,
                start_ms: 0,
            },
            target: 0,
        },
    )));
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 2.0],
        0,
        0x18,
    )
    .unwrap();
    let runtime = factory.start(spawn).unwrap();
    scene
        .simulation_mut()
        .spawn_player_body(PlayerBodyState::new(
            source,
            spawn.controller,
            0,
            0,
            crate::game_heroes::SOLDIER,
            mover,
            Some(Box::new(ControlLeaseOwner {
                inner: Box::new(runtime),
                lease: Arc::clone(&lease),
            })),
            10,
            None,
        ))
        .unwrap();

    let pet = super::deployables::next_pet_wire_id();
    scene.simulation_mut().spawn_room_pet(
        source.entity,
        0,
        pet,
        definition,
        None,
        position,
        0,
        Some(100.0),
        None,
        10,
    );
    let create = scene
        .simulation_mut()
        .take_created()
        .into_iter()
        .find(|update| update.entity == pet)
        .expect("pet create record");
    let mut requested = lease.lock().unwrap();
    if let Some(control) = requested.as_mut() {
        control.target = pet;
    }
    drop(requested);
    ControlFixture {
        scene,
        source,
        pet,
        lease,
        controller: spawn.controller,
        create,
    }
}

fn control_possession_targets(world: &crate::game_replication::WorldDelivery) -> Vec<u32> {
    use crate::world::{ComponentValue, Operation};
    use std::borrow::Borrow;

    let owner = world.owner();
    world
        .ready()
        .iter()
        .filter_map(|ready| {
            let update: &crate::world::EntityUpdate =
                <crate::game_replication::Ready<'_> as Borrow<crate::world::EntityUpdate>>::borrow(
                    ready,
                );
            if update.entity != owner {
                return None;
            }
            let Operation::Update(parts) = update.operation.as_ref()? else {
                return None;
            };
            let possession = parts.iter().find(|part| part.index == 44)?;
            match possession.fields.first() {
                Some(Some(ComponentValue::Entity(target))) => Some(*target),
                _ => None,
            }
        })
        .collect()
}

fn control_possession_record(
    world: &crate::game_replication::WorldDelivery,
    target: u32,
) -> Option<std::sync::Arc<crate::game_replication::Record>> {
    use crate::world::{ComponentValue, Operation};
    use std::borrow::Borrow;

    let owner = world.owner();
    world.ready().iter().find_map(|ready| {
        let update: &crate::world::EntityUpdate = <crate::game_replication::Ready<'_> as Borrow<
            crate::world::EntityUpdate,
        >>::borrow(ready);
        if update.entity != owner {
            return None;
        }
        let Operation::Update(parts) = update.operation.as_ref()? else {
            return None;
        };
        let matches = parts
            .iter()
            .find(|part| part.index == 44)
            .and_then(|part| part.fields.first())
            .is_some_and(
                |field| matches!(field, Some(ComponentValue::Entity(wire)) if *wire == target),
            );
        matches.then(|| ready.tracked())
    })
}

fn control_script_record_count(world: &crate::game_replication::WorldDelivery, pet: u32) -> usize {
    use std::borrow::Borrow;

    world
        .ready()
        .iter()
        .filter(|ready| {
            let update: &crate::world::EntityUpdate =
                <crate::game_replication::Ready<'_> as Borrow<crate::world::EntityUpdate>>::borrow(
                    *ready,
                );
            update.entity == pet && update.chunk.is_some()
        })
        .count()
}

// Spawns a second scripted-controller flight (with its own pulled actor wire)
// into an existing room and tags it with the given connection, as
// start_projectile_controller would leave it.
fn attach_pulled_controller_flight(
    room: &mut RoomSimulation,
    connection: u32,
    owner_entity: u32,
    sequence: u64,
) -> (bevy_ecs::entity::Entity, u32) {
    use crate::game_combat::projectile_controllers::FlightPull;

    let definition = 0x0400_0000_0000_072c_u64;
    let owner = BodyId {
        entity: owner_entity,
        generation: 1,
    };
    let mut launch = flight_fixture(owner, 100.0);
    let wire = room
        .spawn_scripted_projectile_actor(
            owner.entity,
            0,
            definition,
            launch.flight.position(),
            launch.flight.velocity(),
            0,
            FIXTURE_CONTEXT.tick,
            launch.token,
            Some(FlightPull {
                activate: 0x0240_0000_0000_0701,
                radius: 4.0,
                speed: 12.0,
                delay: 1,
                move_timeout: 1,
                requested: false,
                since: None,
                targets: Vec::new(),
            }),
        )
        .unwrap();
    assert!(room.deployable(wire).unwrap().component.is_some());
    launch.flight.script_entity = Some(wire);
    let entity = room.world.spawn(launch).id();
    room.world.entity_mut(entity).insert(FlightOwnerComponent {
        connection,
        owner,
        sequence,
    });
    (entity, wire)
}

mod barrier_combat;
mod bot_lifecycle;
mod hitscan_combat;
mod practice_range_combat;
mod projectile_combat;
mod repro_and_environment;
mod status_and_cc;

mod hero_rooms;
