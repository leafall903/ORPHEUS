//! Deployed Venom Mine ECS presentation: the authored host, its producer
//! message and the frozen idle baseline, exercised through the room's own
//! deploy path against a synthetic entity record.

use crate::script_init::WorldEntities as _;
use std::{
    io,
    sync::{Arc, Mutex},
};

use serde_json::{Value as Json, json};

use super::*;
use crate::contact_world::ContactWorld;
use crate::game_combat::impact_mine::tests::RELOCATED as CONTRACT;
use crate::game_projectiles::ImpactSpawn;
use crate::game_replication::{BodyStep, OwnerBodyRuntime};
use crate::mover::Mover;
use crate::mover_settings::{MoverCatalog, MoverSettings};
use crate::script_codecs::CodecTable;
use crate::script_graph::{GraphStore, RoomSpatialNeeds};
use crate::script_init::{RoomMessage, Snapshot};
use crate::script_snapshot_wire::SnapshotEncoder;
use crate::script_wire::Value;
use crate::vitals::Vitals;

const FIXTURE: &str =
    include_str!("../../../../../../fixtures/behavior/venom-mine-ecs-presentation-v1.json");

/// The thrower's body VM, reduced to the one observable that matters here:
/// which directed room messages arrived, and under which sender wire.
#[derive(Clone, Default)]
struct DeliveredMessages(Arc<Mutex<Vec<(u32, u64)>>>);

struct RecordingBody {
    vitals: Vitals,
    delivered: DeliveredMessages,
    component: crate::script_init::Component,
}

impl OwnerBodyRuntime for RecordingBody {
    fn begin_state(&mut self, _: u16, _: u16) -> Result<(), crate::script_init::InitFault> {
        Ok(())
    }
    fn receive_applied_damage(&mut self, _: AppliedDamage) -> io::Result<()> {
        Ok(())
    }
    fn receive_room_message(
        &mut self,
        source: u32,
        message: RoomMessage,
    ) -> Result<usize, crate::script_init::InitFault> {
        self.delivered.0.lock().unwrap().push((source, message.id));
        Ok(1)
    }
    fn receive_deployment_message(
        &mut self,
        source: u32,
        message: RoomMessage,
    ) -> Result<usize, crate::script_init::InitFault> {
        let count =
            self.component
                .queue_entity_message_from(source, message.id, message.parameters)?;
        if count != 0 {
            self.delivered.0.lock().unwrap().push((source, message.id));
        }
        Ok(count)
    }
    fn receive_host_event(
        &mut self,
        _: crate::script_init::HostEvent,
        _: crate::script_init::HostHealthContext,
    ) -> Result<usize, crate::script_init::InitFault> {
        Ok(0)
    }
    fn receive_authored_hit_feedback(
        &mut self,
        _: crate::script_init::HostEvent,
        _: &crate::script_init::HostHealthContext,
        _: f32,
    ) -> Result<usize, crate::script_init::InitFault> {
        Ok(0)
    }
    fn receive_authored_elimination_feedback(
        &mut self,
        _: Arc<HealthTargetFacts>,
    ) -> Result<usize, crate::script_init::InitFault> {
        Ok(0)
    }
    fn set_spatial_frame(&mut self, _: Arc<RoomSpatialFrame>) {}
    fn vitals(&self) -> Option<&Vitals> {
        Some(&self.vitals)
    }
    fn take_vitals(&mut self) -> Option<Vitals> {
        None
    }
    fn snapshot(&self) -> Option<&Snapshot> {
        self.component.snapshot()
    }
    fn encoder(&self) -> SnapshotEncoder<'_> {
        panic!("recording body carries no projection surface")
    }
    fn advance(&mut self, _: crate::commands::Command, _: &Mover, _: BodyStep) -> io::Result<()> {
        Ok(())
    }
    fn frame_ms(&self) -> u32 {
        16
    }
}

/// The pack shape the handoff deploys against: the volley on-spawn script
/// carries the authored producer node, addressed through the fixture's
/// entity-scoped dynamic variable, and the definition's own record binds the
/// idle graph. Identities come from the fixture, never hardcoded here.
struct Pack {
    json: Vec<u8>,
    script: u32,
    presentation: u32,
    topic: u64,
    sender_variable: u32,
}

fn presentation_pack() -> Pack {
    let fixture: Json = serde_json::from_str(FIXTURE).unwrap();
    let definition = fixture["actor"]["definition"].as_str().unwrap();
    let index = |value: &Json| {
        u32::try_from(
            u64::from_str_radix(value.as_str().unwrap().trim_start_matches("0x"), 16).unwrap(),
        )
        .unwrap()
    };
    let script = index(&fixture["idle_graph"]);
    let presentation = index(&fixture["presentation_graph"]);
    let producer = &fixture["producer"];
    let topic = orpheus_core::parse_guid(producer["topic"].as_str().unwrap()).unwrap();
    let sender_variable = u32::try_from(producer["sender_variable"].as_u64().unwrap()).unwrap();
    let graphs = json!({
        "version": 1, "missing": [],
        "graphs": [
            {
                "index": script, "items": 2,
                "fields": {}, "containers": {}, "states": [], "entries": [0],
                "remote": [], "sync_vars": [], "unknown_nodes": [],
                "header": {"m_nodesBitCount": 4, "m_statesBitCount": 4,
                    "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4},
                "nodes": [
                    {"pos": 0, "rid": 0, "uid": 0, "class": "STUStatescriptEntry",
                        "state": null, "remote": -1, "client_only": false, "server_only": false,
                        "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_inPlug"]]}}},
                    {"pos": producer["pos"], "rid": 1, "uid": 1,
                        "class": producer["class"],
                        "state": null, "remote": -1, "client_only": false, "server_only": false,
                        "fields": {
                            "m_gameMessage": {"$": "STUConfigVarGameMessage",
                                "m_EE729DCB": 0, "m_gameMessage": producer["topic"],
                                "m_resourceKey": null},
                            "m_targets": {"$": "STUConfigVarDynamic", "m_60DB8F99":
                                producer["sender_variable_scope"].as_str() == Some("entity"),
                                "m_identifier": sender_variable},
                             "m_params": null,
                            "m_inPlug": {"$": "Plug", "links": []}
                        }}
                ]
            },
            {
                "index": presentation, "items": 1,
                "fields": {}, "containers": {}, "states": [], "entries": [0],
                "remote": [], "sync_vars": [], "unknown_nodes": [],
                "header": {"m_nodesBitCount": 4, "m_statesBitCount": 4,
                    "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4},
                "nodes": [{
                    "pos": 0, "rid": 0, "uid": 0, "class": "STUStatescriptEntry",
                    "state": null, "remote": -1, "client_only": false, "server_only": false,
                    "fields": {"m_outPlug": {"$": "Plug", "links": []}}
                }]
            },
            {
                "index": 771, "items": 1,
                "fields": {}, "containers": {}, "states": [], "entries": [0],
                "remote": [], "sync_vars": [], "unknown_nodes": [],
                "header": {"m_nodesBitCount": 4, "m_statesBitCount": 4,
                    "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4},
                "nodes": [{"pos":0,"rid":0,"uid":0,"class":"STUStatescriptEntryGameMessage",
                    "state":null,"remote":-1,"client_only":false,"server_only":false,
                    "fields":{"m_gameMessage":{"$":"STUConfigVarGameMessage","m_gameMessage":producer["topic"],"m_resourceKey":null},"m_params":null,"m_outPlug":{"$":"Plug","links":[]}}}]
            }
        ],
        "bodies": {},
        "entities": {
            (definition): {
                "hero": null, "name": "synthetic deployed mine", "manager": null,
                "weapons": [],
                "graphs": [{"graph": presentation, "m_1EB5A024": null, "m_75408640": 0}],
                "script_component": {"$": "STUStatescriptComponent", "m_clientOnly": 0,
                    "m_B634821A": [{"$": "STUStatescriptGraphWithOverrides",
                        "m_1EB5A024": null, "m_75408640": 0,
                        "m_graph": fixture["presentation_graph"]}],
                    "m_2D9815BA": {"$": "STUStatescriptSchema", "m_entries": null}}
            }
        }
    });
    Pack {
        json: serde_json::to_vec(&graphs).unwrap(),
        script,
        presentation,
        topic,
        sender_variable,
    }
}

/// A room wired for the presentation lane: spatial queries on the fixture
/// ground, the synthetic pack and one live thrower body with the recording
/// runtime attached.
struct MineLane {
    room: RoomSimulation,
    movers: MoverCatalog,
    ground: Arc<crate::collision_scene::CollisionScene>,
    body: BodyId,
    delivered: DeliveredMessages,
}

impl MineLane {
    fn open(pack: &Pack) -> Self {
        Self::open_with(pack, true)
    }

    fn open_with(pack: &Pack, authored_record: bool) -> Self {
        Self::open_with_receivers(pack, authored_record, 1)
    }

    fn open_with_receivers(pack: &Pack, authored_record: bool, receiver_count: u16) -> Self {
        let mut json: Json = serde_json::from_slice(&pack.json).unwrap();
        if !authored_record {
            json["entities"] = json!({});
        }
        let movers = MoverCatalog::with_entries([
            (
                crate::mover_settings::SOLDIER_BODY,
                crate::mover_settings::MoverSettings::default(),
            ),
            (
                0x0400_0000_0000_1403,
                crate::mover_settings::MoverSettings::default(),
            ),
            (
                0x0000_0000_0000_0002,
                crate::mover_settings::MoverSettings::default(),
            ),
        ]);
        let ground = Arc::new(fixture_ground());
        let delivered = DeliveredMessages::default();
        let mut room = RoomSimulation::new(fixture_bots()).unwrap();
        let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&json).unwrap()).unwrap());
        room.set_script_graphs(Arc::clone(&graphs), 0x0590_0000_0000_0012);
        room.set_script_codecs(Arc::new(
            CodecTable::from_json(r#"{"classes":{}}"#).unwrap(),
        ));
        let body = BodyId {
            entity: orpheus_core::parse_guid(
                serde_json::from_str::<Json>(FIXTURE).unwrap()["creator_body"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap() as u32,
            generation: 1,
        };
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
        room.spawn_player_body(PlayerBodyState::new(
            body,
            1,
            0,
            0,
            0x02E0_0000_0000_000A,
            mover,
            Some(Box::new(RecordingBody {
                vitals: Vitals::new(200.0, 0.0, 0.0),
                delivered: delivered.clone(),
                component: crate::script_init::Component::start(
                    Arc::clone(&graphs),
                    body.entity,
                    Default::default(),
                    (1..=receiver_count)
                        .map(|id| crate::script_init::Root::new(id, 771))
                        .collect(),
                    FIXTURE_CONTEXT.tick,
                    &mut crate::script_init::EmptyWorld,
                    crate::script_init::MAX_INIT_WORK,
                )
                .unwrap(),
            })),
            FIXTURE_CONTEXT.tick,
            None,
        ))
        .unwrap();
        room.enable_spatial_queries(false, Arc::clone(&ground), RoomSpatialNeeds::Queries);
        MineLane {
            room,
            movers,
            ground,
            body,
            delivered,
        }
    }

    fn throw_mine(&mut self) -> u32 {
        self.room
            .prepare_movement_frame(FIXTURE_CONTEXT.tick)
            .unwrap();
        self.room
            .prepare_spatial_frame(FIXTURE_CONTEXT.tick)
            .unwrap();
        let mut landing = flight_fixture(self.body, 100.0);
        landing.impact_spawn = Some(ImpactSpawn {
            definition: CONTRACT.deploy_definition,
            on_spawn_graph: None,
        });
        landing.mine = Some(crate::game_combat::impact_mine::ActorSpawn {
            definition: CONTRACT.deploy_definition,
            script: CONTRACT.deploy_script,
            contract: CONTRACT,
        });
        landing.flight = ProjectileFlight::new(
            ProjectileBallistics {
                speed: 100.0,
                lifetime: 1.0,
                max_distance: None,
                sticks_on_impact: false,
                terrain_rebound: None,
                terrain_radius: 0.0,
                radius: 0.0,
                definition: None,
                direct: None,
                blast: None,
            },
            [0.0, 1.0, 0.25],
            [-1.0, 0.0, 0.0],
            None,
        )
        .unwrap();
        let queries = BotQueries::new(false, &self.movers, &self.ground, None);
        let (outcomes, hits) = self
            .room
            .advance_projectiles(
                &queries,
                FIXTURE_CONTEXT.tick,
                self.body,
                vec![landing],
                FIXTURE_CONTEXT,
                |_| true,
            )
            .unwrap();
        assert!(hits.is_empty(), "the thrown mine never damages the wall");
        assert!(
            matches!(
                outcomes.as_slice(),
                [
                    FlightOutcome::Handoff(..),
                    FlightOutcome::Ended { impact: true, .. }
                ]
            ),
            "the flight reports the handoff and retires on the impact"
        );
        self.room.live_mines()[0].entity
    }

    fn settle(&mut self) {
        self.room
            .settle_authored_requests(FIXTURE_CONTEXT.tick, FIXTURE_CONTEXT.now)
            .unwrap();
    }

    fn messages(&self) -> Vec<(u32, u64)> {
        std::mem::take(&mut *self.delivered.0.lock().unwrap())
    }
}

#[test]
fn a_deployed_mine_starts_its_authored_host_and_sends_its_producer_message() {
    let pack = presentation_pack();
    let mut lane = MineLane::open(&pack);
    let wire = lane.throw_mine();
    assert!(lane.room.mine_baseline(wire).is_none());
    lane.settle();
    let baseline = lane
        .room
        .mine_baseline(wire)
        .expect("the authored record yields an idle baseline");
    assert_eq!(baseline.snapshot.entity(), wire);
    assert!(
        baseline.snapshot.has_graph(pack.presentation) && baseline.snapshot.has_graph(pack.script),
        "the host runs the definition record graph and the volley on-spawn script",
    );
    assert_ne!(
        baseline.snapshot.entity_variable(pack.sender_variable),
        Some(&Value::Entity(lane.body.entity)),
        "the relay does not seed an unrelated dynamic variable"
    );
    let idle_vars: Vec<u32> = baseline
        .snapshot
        .instances
        .values()
        .filter(|instance| instance.graph == pack.presentation)
        .flat_map(|instance| {
            instance
                .variables
                .values
                .keys()
                .copied()
                .chain(instance.variables.bindings.keys().copied())
        })
        .collect();
    assert!(
        !idle_vars.iter().any(|id| *id == 0x377E || *id == 0x7191),
        "no world-marker sync var ever lands in the actor's own idle instance, \
         measured: {idle_vars:?}"
    );

    assert_eq!(
        lane.messages(),
        vec![(wire, pack.topic)],
        "one authored message, sent by the deployed actor itself",
    );

    // The host is presentation-only: later room work never advances it.
    for tick in FIXTURE_CONTEXT.tick + 1..FIXTURE_CONTEXT.tick + 4 {
        let queries = BotQueries::new(false, &lane.movers, &lane.ground, None);
        lane.room
            .step_mines(tick, FIXTURE_CONTEXT.now, &queries)
            .unwrap();
        lane.settle();
    }
    assert!(
        Arc::ptr_eq(
            &baseline,
            &lane.room.mine_baseline(wire).expect("baseline survives")
        ),
        "the room keeps the single frozen baseline; the VM is never re-projected",
    );
    assert!(
        lane.messages().is_empty(),
        "the producer fired exactly once at deploy",
    );
}

#[test]
fn a_replaced_owner_body_drops_the_queued_producer_message() {
    let pack = presentation_pack();
    let mut lane = MineLane::open(&pack);
    let wire = lane.throw_mine();
    lane.room
        .arm_mine_actor_presentation(wire, FIXTURE_CONTEXT.tick);
    assert!(lane.room.mine_baseline(wire).is_some());
    assert!(lane.room.retire_player_body(lane.body));
    lane.settle();
    assert!(
        lane.messages().is_empty(),
        "a message queued against a retired body is dropped, not rerouted",
    );
}

#[test]
fn a_second_throw_replaces_the_host_with_the_new_actor() {
    let pack = presentation_pack();
    let mut lane = MineLane::open(&pack);
    let first = lane.throw_mine();
    lane.settle();
    assert_eq!(lane.messages(), vec![(first, pack.topic)]);
    let second = lane.throw_mine();
    assert_ne!(first, second, "the replacement takes a fresh identity");
    assert_eq!(lane.room.live_mines().len(), 1);
    assert!(
        lane.room.mine_baseline(first).is_none(),
        "the retired actor's baseline retired with it",
    );
    assert!(lane.room.mine_baseline(second).is_none());
    lane.settle();
    assert!(lane.room.mine_baseline(second).is_some());
    assert_eq!(
        lane.messages(),
        vec![(second, pack.topic)],
        "the replacement announces itself as the sender",
    );
}

#[test]
fn a_definition_without_an_authored_record_deploys_without_a_host() {
    let pack = presentation_pack();
    let mut lane = MineLane::open_with(&pack, false);
    let wire = lane.throw_mine();
    assert!(
        lane.room.mine_baseline(wire).is_none(),
        "no authored record means no baseline: the lane degrades to plain gameplay",
    );
    lane.settle();
    assert_eq!(
        lane.messages(),
        vec![(wire, pack.topic)],
        "the authored relay is independent of the absent idle record"
    );
}

#[test]
fn startup_relay_rejects_replaced_body_generation_before_settlement() {
    let pack = presentation_pack();
    let mut lane = MineLane::open(&pack);
    let wire = lane.throw_mine();
    let old = lane.body;
    assert!(lane.room.retire_player_body(old));
    let next = BodyId {
        generation: old.generation + 1,
        ..old
    };
    let graphs = Arc::new(GraphStore::from_json(&pack.json).unwrap());
    let component = crate::script_init::Component::start(
        Arc::clone(&graphs),
        next.entity,
        Default::default(),
        vec![crate::script_init::Root::new(1, 771)],
        FIXTURE_CONTEXT.tick,
        &mut crate::script_init::EmptyWorld,
        crate::script_init::MAX_INIT_WORK,
    )
    .unwrap();
    lane.room
        .spawn_player_body(PlayerBodyState::new(
            next,
            1,
            0,
            0,
            0x02E0_0000_0000_000A,
            Mover::new(
                MoverSettings {
                    gravity_scale: 0.0,
                    ..MoverSettings::default()
                },
                Arc::new(ContactWorld::new(vec![]).unwrap()),
                [0.0; 3],
                0,
                0x18,
            )
            .unwrap(),
            Some(Box::new(RecordingBody {
                vitals: Vitals::new(200.0, 0.0, 0.0),
                delivered: lane.delivered.clone(),
                component,
            })),
            FIXTURE_CONTEXT.tick,
            None,
        ))
        .unwrap();
    lane.settle();
    assert!(
        lane.messages().is_empty(),
        "stale body generation cannot receive the relay"
    );
    assert!(lane.room.mine_baseline(wire).is_none());
}

#[test]
fn startup_relay_refuses_ambiguous_mounted_receivers() {
    let mut pack = presentation_pack();
    let mut json: Json = serde_json::from_slice(&pack.json).unwrap();
    let mut second = json["graphs"][2]["nodes"][0].clone();
    second["pos"] = json!(1);
    second["rid"] = json!(1);
    second["uid"] = json!(1);
    json["graphs"][2]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(second);
    json["graphs"][2]["items"] = json!(2);
    json["graphs"][2]["entries"] = json!([0, 1]);
    pack.json = serde_json::to_vec(&json).unwrap();
    let mut lane = MineLane::open(&pack);
    let wire = lane.throw_mine();
    lane.settle();
    assert!(lane.messages().is_empty());
    assert!(
        lane.room.mine_baseline(wire).is_some(),
        "idle remains independent"
    );
}

#[test]
fn startup_relay_refuses_duplicate_mounted_instances() {
    let pack = presentation_pack();
    let mut lane = MineLane::open_with_receivers(&pack, true, 2);
    let wire = lane.throw_mine();
    lane.settle();
    assert!(lane.messages().is_empty());
    assert!(lane.room.mine_baseline(wire).is_some());
}

#[test]
fn retired_actor_cannot_emit_its_pending_startup_relay() {
    let pack = presentation_pack();
    let mut lane = MineLane::open(&pack);
    let first = lane.throw_mine();
    let second = lane.throw_mine();
    lane.settle();
    assert_eq!(lane.messages(), vec![(second, pack.topic)]);
    assert!(lane.room.mine_baseline(first).is_none());
    lane.settle();
    assert!(lane.messages().is_empty());
}

#[test]
fn presentation_outbox_cannot_settle_a_health_request() {
    use crate::room_script_world::components::ScriptRequestsOutboxComponent;

    let pack = presentation_pack();
    let mut lane = MineLane::open(&pack);
    let wire = lane.throw_mine();
    lane.room
        .arm_mine_actor_presentation(wire, FIXTURE_CONTEXT.tick);
    let entity = crate::game_combat::mine_room::mine_ecs_entity(&lane.room.world, wire).unwrap();
    lane.room
        .world
        .get_mut::<ScriptRequestsOutboxComponent>(entity)
        .unwrap()
        .script_requests
        .take();
    let frame = lane.room.spatial_frame().unwrap();
    assert!(
        lane.room
            .world
            .get_mut::<ScriptRequestsOutboxComponent>(entity)
            .unwrap()
            .script_requests
            .queue_health(&frame, lane.body.entity, -25.0)
    );
    crate::game_combat::mine_room::drain_mine_outboxes(&mut lane.room.world);
    assert!(
        lane.room
            .world
            .get_mut::<ScriptRequestsOutboxComponent>(entity)
            .unwrap()
            .script_requests
            .take()
            .is_empty()
    );
}

#[test]
fn unbound_dynamic_message_target_is_not_filled_by_presentation_startup() {
    let mut pack = presentation_pack();
    let mut content: Json = serde_json::from_slice(&pack.json).unwrap();
    content["graphs"][2]["nodes"][0]["fields"]["m_gameMessage"]["m_gameMessage"] =
        json!("0x024000000000007D");
    pack.json = serde_json::to_vec(&content).unwrap();
    let mut lane = MineLane::open(&pack);
    let wire = lane.throw_mine();
    lane.settle();
    let baseline = lane
        .room
        .mine_baseline(wire)
        .expect("idle baseline is independent of the message target");
    assert_ne!(
        baseline.snapshot.entity_variable(pack.sender_variable),
        Some(&Value::Entity(lane.body.entity))
    );
    assert!(
        lane.messages().is_empty(),
        "an unbound dynamic target is not the creator"
    );
}

#[test]
fn unvalidated_presentation_message_does_not_enter_room_settlement() {
    use crate::room_script_world::components::ScriptRequestsOutboxComponent;
    let pack = presentation_pack();
    let mut lane = MineLane::open(&pack);
    let wire = lane.throw_mine();
    lane.room
        .arm_mine_actor_presentation(wire, FIXTURE_CONTEXT.tick);
    let entity = crate::game_combat::mine_room::mine_ecs_entity(&lane.room.world, wire).unwrap();
    let frame = lane.room.spatial_frame().unwrap();
    {
        let mut outbox = lane
            .room
            .world
            .get_mut::<ScriptRequestsOutboxComponent>(entity)
            .unwrap();
        assert!(outbox.script_requests.queue_message(
            &frame,
            lane.body.entity,
            RoomMessage {
                id: pack.topic,
                parameters: Default::default()
            }
        ));
    }
    crate::game_combat::mine_room::drain_mine_outboxes(&mut lane.room.world);
    assert!(
        lane.room
            .world
            .get_mut::<ScriptRequestsOutboxComponent>(entity)
            .unwrap()
            .script_requests
            .take()
            .is_empty()
    );
}

#[test]
fn mine_subject_does_not_treat_creator_body_as_controller() {
    use crate::script_expr::EntityRelation;
    use crate::script_init::Site;

    let pack = presentation_pack();
    let mut lane = MineLane::open(&pack);
    let wire = lane.throw_mine();
    lane.room
        .arm_mine_actor_presentation(wire, FIXTURE_CONTEXT.tick);
    let entity = crate::game_combat::mine_room::mine_ecs_entity(&lane.room.world, wire).unwrap();
    let site = Site {
        entity: wire,
        instance: 1,
        graph: pack.script,
        node: Some(0),
    };
    let mut host = crate::room_script_world::RoomScriptWorld::new(&mut lane.room.world, entity);
    assert_ne!(
        host.related_entity(site, EntityRelation::OwningController, wire),
        Some(lane.body.entity)
    );
    assert_ne!(
        host.related_entity(site, EntityRelation::PossessedBody, lane.body.entity),
        Some(lane.body.entity)
    );
}

fn hero_bodies(declarations: &[(&str, &str)]) -> Json {
    Json::Object(
        declarations
            .iter()
            .map(|(definition, hero)| {
                (
                    (*definition).to_owned(),
                    json!({
                        "hero": hero,
                        "name": "synthetic hero body",
                        "manager": null,
                        "weapons": [],
                        "graphs": [],
                    }),
                )
            })
            .collect(),
    )
}

/// The hero-definition lookup resolves only while exactly one body
/// definition declares the hero; a second declaration removes the answer
/// rather than silently picking the first record.
#[test]
fn hero_definition_resolves_only_an_unambiguous_body_declaration() {
    use crate::script_init::Site;

    let hero = "0x02E000000000000A";
    let mut pack = presentation_pack();
    let mut json: Json = serde_json::from_slice(&pack.json).unwrap();
    json["bodies"] = hero_bodies(&[("0x0400000000000201", hero)]);
    pack.json = serde_json::to_vec(&json).unwrap();
    let site = Site {
        entity: 0,
        instance: 1,
        graph: pack.script,
        node: Some(0),
    };
    {
        let mut lane = MineLane::open(&pack);
        let wire = lane.throw_mine();
        lane.room
            .arm_mine_actor_presentation(wire, FIXTURE_CONTEXT.tick);
        let entity =
            crate::game_combat::mine_room::mine_ecs_entity(&lane.room.world, wire).unwrap();
        let host = crate::room_script_world::RoomScriptWorld::new(&mut lane.room.world, entity);
        assert_eq!(
            host.hero_definition(site, orpheus_core::parse_guid(hero).unwrap()),
            Some(0x0400_0000_0000_0201),
            "one authored declaration is the answer"
        );
        assert_eq!(
            host.hero_definition(
                site,
                orpheus_core::parse_guid("0x02E0000000000111").unwrap()
            ),
            None,
            "a hero no body declares has no definition"
        );
    }

    json["bodies"] = hero_bodies(&[("0x0400000000000201", hero), ("0x0400000000000202", hero)]);
    pack.json = serde_json::to_vec(&json).unwrap();
    let mut lane = MineLane::open(&pack);
    let wire = lane.throw_mine();
    lane.room
        .arm_mine_actor_presentation(wire, FIXTURE_CONTEXT.tick);
    let entity = crate::game_combat::mine_room::mine_ecs_entity(&lane.room.world, wire).unwrap();
    let host = crate::room_script_world::RoomScriptWorld::new(&mut lane.room.world, entity);
    assert_eq!(
        host.hero_definition(site, orpheus_core::parse_guid(hero).unwrap()),
        None,
        "two declarations of one hero cannot be told apart from the query"
    );
}

/// The pr226 regression shape: the throw definition's record carries a
/// script component but binds no root graphs (the fixture's
/// ``flight_controller`` record). Its flight controller must stay scriptless
/// at creation so the idle sweep never reads an empty snapshot as a finished
/// script; the flight lives past the no-active grace. The record lists the
/// script component class in ``components``, the field the store actually
/// deserializes and the mount gate reads: without it the record never
/// mounted a VM even before the fix, and the test would pass on the
/// unfixed base instead of pinning the regression.
#[test]
fn a_graphless_record_flight_controller_survives_the_idle_sweep() {
    let mut pack = presentation_pack();
    let fixture: Json = serde_json::from_str(FIXTURE).unwrap();
    let controller = fixture["flight_controller"].clone();
    let definition = orpheus_core::parse_guid(controller["definition"].as_str().unwrap()).unwrap();
    let mut json: Json = serde_json::from_slice(&pack.json).unwrap();
    json["entities"][controller["definition"].as_str().unwrap()] = json!({
        "hero": null, "name": "synthetic thrown mine", "manager": null,
        "weapons": [],
        "components": ["STUStatescriptComponent"],
        "graphs": controller["bindings"],
        "script_component": {"$": "STUStatescriptComponent", "m_clientOnly": 0,
            "m_B634821A": [], "m_2D9815BA": {"$": "STUStatescriptSchema",
                "m_entries": null}}
    });
    pack.json = serde_json::to_vec(&json).unwrap();
    let mut lane = MineLane::open(&pack);
    let token = flight_fixture(lane.body, 50.0).token;
    let wire = lane
        .room
        .spawn_scripted_projectile_actor(
            lane.body.entity,
            0,
            definition,
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            0,
            FIXTURE_CONTEXT.tick,
            token,
            None,
        )
        .expect("a native flight controller registers");
    assert!(
        lane.room.deployable(wire).unwrap().component.is_none(),
        "a record without root graphs mounts no VM",
    );
    for tick in FIXTURE_CONTEXT.tick + 1..FIXTURE_CONTEXT.tick + 9 {
        lane.room.advance_deployables_at(tick, FIXTURE_CONTEXT.now);
        assert!(
            lane.room.deployable(wire).is_some(),
            "the controller of a live native flight is idle-retired at tick {tick}",
        );
    }
    lane.room.retire_projectile_controller(wire);
    assert!(
        lane.room.deployable(wire).is_none(),
        "explicit retirement still reaches the controller",
    );
}

/// A binding is not a root when the pack carries no graph for it. The
/// controller must stay scriptless in this missing-data case for exactly
/// the same reason as an empty binding list: mounting the VM would leave a
/// snapshot without active states for the idle sweep to misread, retiring
/// the live flight. Like the empty-binding record above, this one declares
/// the script component class in ``components`` so the unfixed base mounts
/// the empty VM and the assertion actually guards the gate.
#[test]
fn a_missing_graph_reference_leaves_the_flight_controller_scriptless() {
    let mut pack = presentation_pack();
    let fixture: Json = serde_json::from_str(FIXTURE).unwrap();
    let controller = fixture["graphless_reference"].clone();
    let definition = orpheus_core::parse_guid(controller["definition"].as_str().unwrap()).unwrap();
    let binding_graph = u32::try_from(
        u64::from_str_radix(
            controller["binding_graph"]
                .as_str()
                .unwrap()
                .trim_start_matches("0x"),
            16,
        )
        .unwrap(),
    )
    .unwrap();
    let mut json: Json = serde_json::from_slice(&pack.json).unwrap();
    json["entities"][controller["definition"].as_str().unwrap()] = json!({
        "hero": null, "name": "synthetic thrown mine", "manager": null,
        "weapons": [],
        "components": ["STUStatescriptComponent"],
        "graphs": [{"graph": binding_graph, "m_1EB5A024": null,
            "m_75408640": 0}],
        "script_component": {"$": "STUStatescriptComponent", "m_clientOnly": 0,
            "m_B634821A": [controller["binding_graph"]],
            "m_2D9815BA": {"$": "STUStatescriptSchema", "m_entries": null}}
    });
    pack.json = serde_json::to_vec(&json).unwrap();
    let mut lane = MineLane::open(&pack);
    let token = flight_fixture(lane.body, 50.0).token;
    let wire = lane
        .room
        .spawn_scripted_projectile_actor(
            lane.body.entity,
            0,
            definition,
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            0,
            FIXTURE_CONTEXT.tick,
            token,
            None,
        )
        .expect("a native flight controller registers");
    assert!(
        lane.room.deployable(wire).unwrap().component.is_none(),
        "a binding without pack graph data mounts no VM",
    );
    for tick in FIXTURE_CONTEXT.tick + 1..FIXTURE_CONTEXT.tick + 9 {
        lane.room.advance_deployables_at(tick, FIXTURE_CONTEXT.now);
        assert!(
            lane.room.deployable(wire).is_some(),
            "the controller of a live native flight is idle-retired at tick {tick}",
        );
    }
}

/// The same sweep must still retire a controller whose record does bind
/// roots: once its script has nothing active left it has completed, and the
/// deployable goes the way of every other finished script.
#[test]
fn a_rooted_record_flight_controller_retires_when_its_script_completes() {
    let pack = presentation_pack();
    let mut lane = MineLane::open(&pack);
    let token = flight_fixture(lane.body, 50.0).token;
    let definition = orpheus_core::parse_guid(
        serde_json::from_str::<Json>(FIXTURE).unwrap()["actor"]["definition"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let wire = lane
        .room
        .spawn_scripted_projectile_actor(
            lane.body.entity,
            0,
            definition,
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            0,
            FIXTURE_CONTEXT.tick,
            token,
            None,
        )
        .expect("the record with a bound root graph mounts its VM");
    assert!(
        lane.room.deployable(wire).unwrap().component.is_some(),
        "a nonempty record mounts its controller script",
    );
    for tick in FIXTURE_CONTEXT.tick + 1..FIXTURE_CONTEXT.tick + 12 {
        lane.room.advance_deployables_at(tick, FIXTURE_CONTEXT.now);
    }
    assert!(
        lane.room.deployable(wire).is_none(),
        "the completed controller is retired by the idle sweep",
    );
}
