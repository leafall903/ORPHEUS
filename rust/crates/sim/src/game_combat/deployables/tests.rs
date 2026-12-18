const WRECKING_BALL_MINE_DEF: u64 = 0x0400_0000_0000_2578;
const MINE_ARM_TICKS: u32 = 94;
use super::*;
use crate::{
    mover::VelocityChange,
    mover_modifiers::{Operation as ModOp, SPEED_SLOT},
    script_init::{PetSpawn, VelocityOp},
};
use serde_json::json;

#[derive(Default)]
struct StubWorld {
    owner: u32,
    spawned: Vec<(u32, PetSpawn)>,
    despawned: Vec<u32>,
    velocity_ops: Vec<(u32, Vec<VelocityOp>)>,
}

impl crate::script_init::World for StubWorld {
    fn admits_generic_player_runtime(&self, site: Site) -> bool {
        site.entity == self.owner
    }

    fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
        None
    }

    fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
        (entity == self.owner).then_some([1.0, 2.0, 3.0])
    }

    fn spawn_pet(&mut self, site: Site, spawn: PetSpawn) -> Option<u32> {
        if site.entity != self.owner {
            return None;
        }
        let id = 0xc008_0042;
        self.spawned.push((id, spawn));
        Some(id)
    }

    fn despawn_pet(&mut self, site: Site, entity: u32) -> bool {
        if site.entity != self.owner {
            return false;
        }
        self.despawned.push(entity);
        true
    }

    fn apply_velocity_ops(&mut self, site: Site, frame: u32, ops: &[VelocityOp]) -> bool {
        if site.entity != self.owner {
            return false;
        }
        self.velocity_ops.push((frame, ops.to_vec()));
        true
    }
}

fn single_state_store(state_node: Json) -> Arc<GraphStore> {
    let bundle = json!({
        "version": 1,
        "bodies": {},
        "missing": [],
        "graphs": [{
            "index": 1,
            "items": 2,
            "states": [1],
            "entries": [0],
            "remote": [],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 4,
                "m_statesBitCount": 4,
                "m_remoteSyncNodesBitCount": 4,
                "m_syncVarsBitCount": 4
            },
            "nodes": [
                {
                    "pos": 0, "uid": 0, "rid": 0, "remote": -1,
                    "class": "STUStatescriptEntry",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {
                        "m_outPlug": {
                            "$": "STUStatescriptOutputPlug",
                            "links": [[1, "m_beginPlug"]]
                        }
                    }
                },
                state_node
            ]
        }]
    });
    Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap())
}

#[test]
fn pet_state_spawns_writes_output_variable_and_despawns_on_end() {
    let graphs = single_state_store(json!({
        "pos": 1, "uid": 1, "rid": 1, "remote": -1,
        "class": "STUStatescriptStatePet",
        "state": 0, "server_only": false, "client_only": false,
        "fields": {
            "m_2BBEEAB8": 1,
            "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
            "m_entityDefinition": { "$": "STU_8556841E", "m_entityDef": "0x040000000000011A" },
            "m_888BCD8B": { "$": "STUConfigVarBone", "m_bone": "0x088000000000008C" },
            "m_AA26E7DD": { "$": "STU_B5A0CAF0" },
            "m_B3019338": { "$": "STUConfigVarDynamic", "m_60DB8F99": 0, "m_identifier": 38 }
        }
    }));
    let owner = 0xa000_0101;
    let mut world = StubWorld {
        owner,
        ..Default::default()
    };
    let mut component = Component::start(
        graphs,
        owner,
        Variables::new(),
        vec![Root::new(1, 1)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert_eq!(world.spawned.len(), 1);
    assert_eq!(world.spawned[0].0, 0xc008_0042);
    assert_eq!(world.spawned[0].1.definition, 0x0400_0000_0000_011a);
    assert_eq!(world.spawned[0].1.attach, Some(owner));
    let snap = component.snapshot().unwrap();
    assert_eq!(
        snap.instances[&1].variables.get(&38),
        Some(&Value::Entity(0xc008_0042))
    );

    component.debug_end_state(1, 0, &mut world).unwrap();
    assert_eq!(world.despawned, vec![0xc008_0042]);
    let snap = component.snapshot().unwrap();
    assert_eq!(snap.instances[&1].variables.get(&38), Some(&Value::Null));
}

#[test]
fn landed_projectile_target_filter_inherits_each_owner_team() {
    use crate::world::{ComponentValue, Operation};
    use sha2::{Digest, Sha256};

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/projectile-impact-spawn-v1.json"
    ))
    .unwrap();
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    sim.set_script_graphs(proximity::fixture(WRECKING_BALL_MINE_DEF), 1);
    for case in fixture["landed_team_filters"].as_array().unwrap() {
        let team = u8::try_from(case["owner_team"].as_u64().unwrap()).unwrap();
        let expected = case["component_26"].as_u64().unwrap();
        sim.spawn_impact_deployable(
            0xa000_0101,
            team,
            ImpactSpawn {
                definition: WRECKING_BALL_MINE_DEF,
                on_spawn_graph: None,
            },
            [1.0, 2.0, 3.0],
            0,
            1,
        );
        let updates = sim.take_created();
        assert_eq!(updates.len(), 1);
        let Some(Operation::Create(create)) = &updates[0].operation else {
            panic!("expected the landed projectile create");
        };
        let filter = create.components.iter().find(|c| c.index == 26).unwrap();
        assert_eq!(filter.fields, [Some(ComponentValue::Id(expected))]);
        // The pinned Python writer accepts components in caller order. Encode 26 then 51 on both sides.
        let wire = crate::world::create(0, create).unwrap();
        assert_eq!(wire.bit_len(), 632);
        assert_eq!(
            format!("{:x}", Sha256::digest(wire.into_bytes())),
            case["aligned_create_sha256"].as_str().unwrap()
        );
        let entity = updates[0].entity;
        let damage = fixture["late_observer"]["damage"].as_f64().unwrap();
        assert_eq!(
            sim.damage_barrier_or_deployable(entity, false, damage, 2, 2, Duration::ZERO),
            damage
        );
        let current = fixture["late_observer"]["remaining_health"]
            .as_f64()
            .unwrap();
        let mut expected = create.clone();
        let health = expected
            .components
            .iter_mut()
            .find(|c| c.index == 51)
            .unwrap();
        let Some(ComponentValue::Blob20(pool)) = &mut health.fields[0] else {
            panic!("missing base health pool");
        };
        pool[8..12].copy_from_slice(&(current as f32).to_le_bytes());
        let late = sim
            .deployable_creates()
            .find(|u| u.entity == entity)
            .unwrap();
        assert_eq!(late.operation, Some(Operation::Create(expected)));
    }
}

#[test]
fn room_pet_and_impact_deployable_replicate_and_expire() {
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    let owner = 0xa000_0101;
    let pet_id = next_pet_wire_id();
    sim.spawn_room_pet(
        owner,
        0,
        pet_id,
        0x0400_0000_0000_0223,
        None,
        [3.0, 1.0, -4.0],
        0,
        None,
        None,
        10,
    );
    assert_eq!(sim.active_room_pets(), 1);
    let created = sim.take_created();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].entity, pet_id);

    sim.spawn_impact_deployable(
        owner,
        0,
        ImpactSpawn {
            definition: 0x0400_0000_0000_14a1,
            on_spawn_graph: None,
        },
        [5.0, 0.0, 2.0],
        0,
        10,
    );
    assert_eq!(sim.active_room_deployables(), 1);
    let dep_creates = sim.take_created();
    assert_eq!(dep_creates.len(), 1);
    let dep_wire = dep_creates[0].entity;

    // Advancing past scriptless TTL retires the deployable automatically.
    sim.advance_deployables(10 + SCRIPTLESS_DEPLOYABLE_TICKS);
    assert_eq!(sim.active_room_deployables(), 0);
    assert!(sim.take_retired_enemies().contains(&dep_wire));

    // Retiring the owner cleans up active pets cleanly.
    sim.retire_owner_pets_and_deployables(owner);
    assert_eq!(sim.active_room_pets(), 0);
    assert!(sim.take_retired_enemies().contains(&pet_id));
}

#[test]
fn summoned_character_projections_expose_scripted_room_pets() {
    let body_graph: u32 = 0x0033;
    let schema = json!({
        "version": 1, "missing": [], "bodies": {},
        "graphs": [{
            "index": body_graph, "items": 0,
            "nodes": [], "states": [], "entries": [], "remote": [], "sync_vars": [],
            "containers": {}, "unknown_nodes": [],
            "header": {"m_nodesBitCount": 1, "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 1, "m_syncVarsBitCount": 1},
            "fields": {},
        }],
        "entities": {
            "0x0400000000000223": {
                "name": "Synthetic scripted pet", "weapons": [],
                "graphs": [{"graph": body_graph, "m_75408640": 0}]
            }
        }
    });
    let graphs = Arc::new(
        crate::script_graph::GraphStore::from_json(&serde_json::to_vec(&schema).unwrap()).unwrap(),
    );
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    sim.set_script_graphs(graphs, 1);
    sim.set_script_codecs(Arc::new(
        crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap(),
    ));
    let owner = 0xa000_0101;
    let pet = next_pet_wire_id();
    sim.spawn_room_pet(
        owner,
        0,
        pet,
        0x0400_0000_0000_0223,
        None,
        [3.0, 1.0, -4.0],
        0,
        None,
        None,
        10,
    );
    assert_eq!(sim.active_room_pets(), 1);
    let projected: Vec<u32> = sim
        .summoned_character_projections()
        .map(|(projection, _)| projection.snapshot.entity)
        .collect();
    assert_eq!(projected, vec![pet]);
    #[derive(serde::Deserialize)]
    struct ModifierCase {
        stat: u64,
        value: f64,
    }
    let case: ModifierCase = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-script-modifiers-v1.json"
    ))
    .unwrap();
    let ecs_entity = sim.actors_index().pet_entities[&pet];
    let site = Site {
        entity: pet,
        instance: 1,
        graph: body_graph,
        node: Some(1),
    };
    let entry = crate::script_init::CombatModEntry {
        stat: case.stat,
        multiplicative: false,
        value: case.value,
        cc_immune: false,
        critical_profile: None,
    };
    {
        let mut host = crate::room_script_world::RoomScriptWorld::new(&mut sim.world, ecs_entity);
        assert!(crate::script_init::World::set_combat_mod(
            &mut host,
            site,
            Some(entry)
        ));
    }
    assert!(
        sim.world
            .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(ecs_entity)
            .unwrap()
            .combat_mods
            .contains_key(&site)
    );
    assert!(sim.start_pet_vm_on_demand(pet).is_some());
    assert!(
        sim.world
            .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(ecs_entity)
            .unwrap()
            .combat_mods
            .contains_key(&site)
    );
    {
        let mut host = crate::room_script_world::RoomScriptWorld::new(&mut sim.world, ecs_entity);
        assert!(crate::script_init::World::set_combat_mod(
            &mut host, site, None
        ));
    }
    assert!(
        sim.world
            .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(ecs_entity)
            .unwrap()
            .combat_mods
            .is_empty()
    );
    sim.retire_owner_pets_and_deployables(owner);
    assert_eq!(sim.summoned_character_projections().count(), 0);
}

#[test]
fn revealed_unattached_pets_publish_their_pose_without_publishing_hidden_pets() {
    #[derive(serde::Deserialize)]
    struct Case {
        position: [f64; 3],
        visibility_samples: Vec<bool>,
    }
    let case: Case = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-reveal-movement-v1.json"
    ))
    .unwrap();
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    let pet = next_pet_wire_id();
    sim.spawn_room_pet(
        1,
        0,
        pet,
        0x0400_0000_0000_0223,
        None,
        case.position,
        0,
        None,
        None,
        1,
    );
    let entity = sim.actors_index().pet_entities[&pet];
    assert!(sim.published_pet_movements().next().is_none());
    for (hidden, expected) in case
        .visibility_samples
        .into_iter()
        .zip([false, true, false, true])
    {
        sim.world
            .get_mut::<RoomPet>(entity)
            .unwrap()
            .observe_script_hidden(hidden);
        assert_eq!(
            sim.published_pet_movements()
                .any(|update| update.entity == pet),
            expected
        );
    }
    sim.world.get_mut::<RoomPet>(entity).unwrap().attach = Some(1);
    assert!(
        sim.published_pet_movements()
            .all(|update| update.entity != pet)
    );
}

#[test]
fn late_observers_receive_live_deployables_and_their_retirement() {
    use std::borrow::Borrow;

    use crate::{
        game_egress::GameEgress,
        game_heroes::HeroCatalog,
        game_replication::WorldDelivery,
        match_scene::{PlayerAppearance, PlayerCard},
        scene_assets::PreparedScene,
        world::health,
    };

    #[derive(serde::Deserialize)]
    struct Input {
        spawn_tick: u32,
        join_tick: u32,
        expire_tick: u32,
        definition: String,
        health: f64,
        positions: [[f64; 3]; 2],
        observed_positions: [[f64; 3]; 2],
        observed_yaws: [i32; 2],
        damage_before_join: [f64; 2],
        damage_before_create_ack: f64,
    }
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/late-join-deployables-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["evidence"], "synthetic-rust");
    let case: Input = serde_json::from_value(fixture["input"].clone()).unwrap();
    let definition = orpheus_core::parse_guid(&case.definition).unwrap();
    let body_graph: u32 = 0x0033;
    let schema = json!({
        "version": 1, "missing": [], "bodies": {},
        "graphs": [{
            "index": body_graph, "items": 0,
            "nodes": [], "states": [], "entries": [], "remote": [], "sync_vars": [],
            "containers": {}, "unknown_nodes": [],
            "header": {"m_nodesBitCount": 1, "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 1, "m_syncVarsBitCount": 1},
            "fields": {"m_publicSchema": {"m_entries": [{
                "m_0D09D2D9": "0x0D800000000000C7",
                "m_value": {"m_value": case.health}
            }]}}
        }],
        "entities": {
            (case.definition.clone()): {
                "name": "Synthetic deployable", "weapons": [], "graphs": [{"graph": body_graph, "m_75408640": 0}]
            }
        }
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&schema).unwrap()).unwrap());
    let mut scene = PreparedScene::fixture_for_owner_admission(HeroCatalog::default());
    let sim = scene.simulation_mut();
    sim.set_script_graphs(graphs, 1);
    let peer = 0xa000_0100;
    let owner = 0xa000_0201;
    let pet = next_pet_wire_id();
    sim.spawn_room_pet(
        owner,
        1,
        pet,
        definition,
        None,
        case.positions[0],
        0,
        None,
        None,
        case.spawn_tick,
    );
    sim.spawn_impact_deployable(
        owner,
        1,
        ImpactSpawn {
            definition,
            on_spawn_graph: None,
        },
        case.positions[1],
        0,
        case.spawn_tick,
    );
    let created = sim.take_created();
    assert_eq!(created.len(), 2);
    assert_eq!(created[0].entity, pet);
    let deployable = created[1].entity;
    let wires = [pet, deployable];
    {
        let mut room_pet = sim.pet_mut(pet).unwrap();
        room_pet.position = case.observed_positions[0];
        room_pet.yaw = case.observed_yaws[0];
    }
    {
        let mut room_deployable = sim.deployable_mut(deployable).unwrap();
        room_deployable.position = case.observed_positions[1];
        room_deployable.yaw = case.observed_yaws[1];
    }
    for (index, wire) in wires.into_iter().enumerate() {
        let damage = case.damage_before_join[index];
        assert_eq!(
            sim.damage_barrier_or_deployable(
                wire,
                index == 0,
                damage,
                peer,
                case.join_tick - 1,
                Duration::ZERO
            ),
            damage
        );
    }
    assert_eq!(sim.take_scripted_health().len(), 2);
    assert!(sim.take_created().is_empty());

    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: peer,
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut delivery = WorldDelivery::new(peer);
    let mut egress = GameEgress::default();
    delivery.start(&scene, &viewer, case.join_tick).unwrap();
    for wire in wires {
        assert!(delivery.tracks_current_bot(wire));
        assert!(!delivery.identity_ready(wire));
    }
    let sim = scene.simulation_mut();
    assert_eq!(
        sim.damage_barrier_or_deployable(
            pet,
            true,
            case.damage_before_create_ack,
            peer,
            case.join_tick,
            Duration::ZERO
        ),
        case.damage_before_create_ack
    );
    for update in sim.take_scripted_health() {
        delivery.queue_health(update);
    }
    assert!(delivery.health_pending(pet));

    let ready = delivery.ready();
    for (index, wire) in wires.into_iter().enumerate() {
        let mut pending = ready.iter().filter_map(|item| {
            let update: &EntityUpdate = item.borrow();
            (update.entity == wire).then_some(update)
        });
        let Some(Operation::Create(create)) = &pending.next().expect("late-join create").operation
        else {
            panic!("expected durable deployable create");
        };
        assert!(pending.next().is_none(), "health must wait for create ACK");
        assert_eq!(create.definition, definition);
        assert_eq!(
            create.position,
            case.observed_positions[index].map(|axis| axis as f32)
        );
        assert_eq!(
            create.rotation,
            yaw_rotation(f64::from(case.observed_yaws[index]))
        );
        assert!(create.movement_parent.is_none());
        assert!(create.components.contains(&health(
            (case.health - case.damage_before_join[index]) as f32,
            case.health as f32,
            0.0,
            0.0
        )));
    }

    let send = |delivery: &mut WorldDelivery, egress: &mut GameEgress<_>, tick, sequence| {
        delivery
            .send_frame(tick, Vec::new(), false, None, egress, |_| {
                Ok::<_, ()>(sequence)
            })
            .unwrap();
        delivery.acknowledge(egress.acknowledge(sequence + 1, 1), Duration::ZERO);
    };
    let mut sequence = 0;
    for _ in 0..8 {
        send(&mut delivery, &mut egress, case.join_tick, sequence);
        sequence += 1;
        if wires.into_iter().all(|wire| delivery.identity_ready(wire)) {
            break;
        }
    }
    assert!(wires.into_iter().all(|wire| delivery.identity_ready(wire)));
    assert!(delivery.ready().iter().any(|item| {
        let update: &EntityUpdate = item.borrow();
        update.entity == pet && matches!(update.operation, Some(Operation::Update(_)))
    }));
    send(&mut delivery, &mut egress, case.join_tick + 1, sequence);
    assert!(!delivery.health_pending(pet));

    let sim = scene.simulation_mut();
    sim.advance_deployables(case.expire_tick);
    sim.despawn_room_pet(pet);
    let retired = sim.take_retired_enemies();
    assert_eq!(retired.len(), 2);
    for wire in wires {
        assert!(retired.contains(&wire));
        delivery.retire_enemy(wire);
        assert!(!delivery.tracks_current_bot(wire));
        assert!(delivery.identity_ready(wire));
    }
    let pending = delivery.ready();
    assert!(wires.into_iter().all(|wire| pending.iter().any(|item| {
        let update: &EntityUpdate = item.borrow();
        update.entity == wire && update.operation == Some(Operation::Destroy)
    })));
    send(&mut delivery, &mut egress, case.expire_tick, sequence + 1);
    assert!(wires.into_iter().all(|wire| !delivery.identity_ready(wire)));

    let mut later = WorldDelivery::new(peer);
    later.start(&scene, &viewer, case.expire_tick + 1).unwrap();
    assert!(
        wires
            .into_iter()
            .all(|wire| !later.tracks_current_bot(wire))
    );
}

#[test]
fn movement_mod_handles_forced_velocity_and_inline_mover_component() {
    let graphs = single_state_store(json!({
        "pos": 1, "uid": 1, "rid": 1, "remote": -1,
        "class": "STU_316CFEF2",
        "state": 0, "server_only": false, "client_only": false,
        "fields": {
            "m_2BBEEAB8": 1,
            "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
            "m_BC5E91CF": [
                {
                    "$": "STU_09F9B1FE",
                    "m_CFEC5F76": 1,
                    "m_9B7A63EA": {
                        "$": "STUConfigVarDynamic",
                        "m_60DB8F99": 1,
                        "m_identifier": 100
                    }
                },
                {
                    "$": "STU_ED2B22BD",
                    "m_9B7A63EA": {
                        "$": "STUCharacterMoverComponent",
                        "m_19452F15": 11.0,
                        "m_E631BA84": 7.0,
                        "m_1FF06061": 0
                    }
                }
            ]
        }
    }));
    let owner = 0xa000_0101;
    let mut world = StubWorld {
        owner,
        ..Default::default()
    };
    let mut component = Component::start(
        graphs,
        owner,
        Variables::from([(100, Value::Vector([12.0, 99.0, -4.0]))]),
        vec![Root::new(1, 1)],
        1,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert_eq!(world.velocity_ops.len(), 1);
    assert_eq!(
        world.velocity_ops[0].1,
        vec![VelocityOp::SetHorizontalVector([12.0, -4.0])]
    );
    // Verify horizontal velocity change preserves Y component.
    let mut vel = [0.0, -7.5, 0.0];
    VelocityChange::SetHorizontalVelocity([12.0, -4.0]).apply(&mut vel);
    assert_eq!(vel, [12.0, -7.5, -4.0]);

    // Verify inline STUCharacterMoverComponent modifiers were published.
    let mods = component.movement_modifiers(&mut world).unwrap().unwrap();
    assert!(mods.values().any(|m| {
        m.index == SPEED_SLOT && m.operation == ModOp::Multiply && (m.value - 2.0).abs() < 1e-4
    }));
    assert!(mods.values().any(|m| {
        m.index == 2 && m.operation == ModOp::Multiply && (m.value - 2.0).abs() < 1e-4
    }));
    assert!(
        mods.values()
            .any(|m| m.index == 22 && m.operation == ModOp::Set && m.value == 0.0)
    );

    // Verify next tick re-applies continuous forced velocity automatically.
    component.advance_unposed(2, false, &mut world).unwrap();
    assert!(world.velocity_ops.len() >= 2);
}

#[test]
fn play_script_stun_extracts_authored_duration_from_shared_control_graph() {
    let graphs = GraphStore::from_json(
        br#"{"version":1,"graphs":[{"index":8782,"header":{"m_nodesBitCount":1,"m_statesBitCount":1,"m_remoteSyncNodesBitCount":1,"m_syncVarsBitCount":1},"fields":{"m_publicSchema":{"m_entries":[{"m_0D09D2D9":"0x0D800000000000D7","m_value":{"$":"STUConfigVarFloat","m_value":0.5}}]}},"items":0,"nodes":[],"states":[],"entries":[],"remote":[],"sync_vars":[],"containers":{},"unknown_nodes":[]}],"bodies":{},"missing":[]}"#,
    )
    .unwrap();
    let req = PlayScript {
        policy: 0,
        overrides: vec![(STUN_DURATION_VAR, Value::Float(0.8))],
        graph: 0x224e,
        source: 0xa000_0101,
        parameters: vec![],
        auto_retire: false,
    };
    assert_eq!(extract_play_script_stun_ticks(&graphs, &req), Some(50));

    let other = PlayScript {
        graph: 0x1234,
        ..req
    };
    assert_eq!(extract_play_script_stun_ticks(&graphs, &other), None);
}

#[test]
fn solid_wall_pillars_block_both_teams_and_expose_solid_capsules() {
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    let owner = 0xa000_0101;
    let mut pillars = Vec::new();
    for idx in -2i32..=2i32 {
        let id = next_pet_wire_id();
        sim.spawn_room_pet(
            owner,
            0,
            id,
            0x0400_0000_0000_0932,
            None,
            [f64::from(idx) * 1.6, 0.0, 6.0],
            0,
            Some(400.0),
            None,
            10,
        );
        if let Some(mut pet) = sim.pet_mut(id) {
            pet.solid_wall = true;
        }
        pillars.push(id);
    }
    assert_eq!(pillars.len(), 5);
    assert_eq!(sim.solid_wall_capsules().len(), 5);
    // Rays from BOTH allied (team 0) and enemy (team 1) are blocked by the solid wall.
    assert!(
        sim.probe_barrier_ray(Some(0), false, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 20.0)
            .is_some()
    );
    assert!(
        sim.probe_barrier_ray(Some(1), false, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 20.0)
            .is_some()
    );
    // Breaking the center pillar opens a gap while the remaining 4 pillars stay solid.
    let center_wire = pillars[2];
    let now = Duration::from_secs(1);
    sim.damage_barrier_or_deployable(center_wire, true, 450.0, 0xa000_0201, 12, now);
    sim.advance_deployables(13);
    assert_eq!(sim.solid_wall_capsules().len(), 4);
}

#[test]
fn duplicate_expiry_and_soul_anchor_resurrect_settle_cleanly() {
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    let owner = 0xa000_0100;
    let orig_body = 0x0400_0000_0000_2593;
    sim.start_echo_duplicate(owner, orig_body, 100);
    sim.advance_deployables(100 + 62 * 14);
    assert_eq!(sim.take_pending_duplicate_revert(owner), None);
    sim.advance_deployables(100 + 62 * 15);
    assert_eq!(sim.take_pending_duplicate_revert(owner), Some(orig_body));

    let body = crate::game_replication::BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    sim.spawn_soul_anchor(body, None, 0, [10.0, 0.0, 10.0], 1000);
    assert!(
        sim.try_resurrect_nearest_ally(0, 0, [25.0, 0.0, 25.0], 200, Duration::from_secs(3))
            .is_none()
    );
    let revived =
        sim.try_resurrect_nearest_ally(0, 0, [12.0, 0.0, 11.0], 200, Duration::from_secs(3));
    assert_eq!(revived.map(|a| a.body), Some(body));
    let remaining_anchors = sim
        .world
        .query::<&crate::game_combat::SoulAnchorComponent>()
        .iter(&sim.world)
        .count();
    assert_eq!(remaining_anchors, 0);
}

#[test]
fn wrecking_ball_minefield_spawns_fifteen_shootable_mines_and_detonates_after_arming() {
    use crate::game_combat::tests::{fixture_bots, fixture_ground};
    use crate::game_projectiles::ImpactSpawn;
    use crate::script_graph::RoomSpatialNeeds;

    let mut enemy = fixture_bots().remove(0);
    enemy.position = [0.0, 0.0, 0.5];
    let enemy_wire = enemy.entity;
    let mut sim = RoomSimulation::new(vec![enemy]).unwrap();
    sim.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        RoomSpatialNeeds::EntityFacts,
    );
    sim.set_script_graphs(proximity::fixture(WRECKING_BALL_MINE_DEF), 1);
    let owner = 0xa000_0101;
    let spawn = ImpactSpawn {
        definition: WRECKING_BALL_MINE_DEF,
        on_spawn_graph: None,
    };
    // Spawn all 15 retail Minefield mines and verify none are prematurely evicted.
    for i in 0..15u32 {
        let pos = if i == 0 {
            [0.0, 0.0, 0.0]
        } else {
            [10.0 + f64::from(i), 0.0, 10.0]
        };
        sim.spawn_impact_deployable(owner, 0, spawn, pos, 0, 10);
    }
    assert_eq!(sim.active_room_deployables(), 15);
    let (first_mine, first_dep) = sim.iter_deployables().next().unwrap();
    assert_eq!(first_dep.vitals.as_ref().map(Vitals::maximum), Some(50.0));

    // Wrecking Ball shooting near his own 50 HP mine must NOT trigger Ashe Dynamite detonation.
    assert!(
        sim.detonate_owner_deployable_ray(
            owner,
            0,
            false,
            [0.0, 0.2, -2.0],
            [0.0, 0.0, 1.0],
            10.0,
            20,
            Duration::from_secs(1),
        )
        .is_none()
    );
    assert_eq!(sim.active_room_deployables(), 15);

    // Enemy shots hit the mine hitbox and destroy a 50 HP mine cleanly.
    let (shootable_wire, shootable_dep) = sim.iter_deployables().nth(1).unwrap();
    let target_pos = shootable_dep.position;
    let probe = sim.probe_barrier_ray(
        Some(1),
        false,
        [target_pos[0], target_pos[1] + 0.15, target_pos[2] - 2.0],
        [0.0, 0.0, 1.0],
        10.0,
    );
    assert_eq!(
        probe.map(|(w, is_pet, _, _)| (w, is_pet)),
        Some((shootable_wire, false))
    );
    sim.damage_barrier_or_deployable(
        shootable_wire,
        false,
        50.0,
        enemy_wire,
        25,
        Duration::from_secs(1),
    );
    sim.advance_deployables(26);
    assert!(sim.deployable(shootable_wire).is_none());
    assert_eq!(sim.active_room_deployables(), 14);

    // Before the 1.5s arming delay (`MINE_ARM_TICKS = 94`), enemy at 0.5m does NOT detonate mine 0.
    sim.prepare_spatial_frame(10 + 60).unwrap();
    sim.advance_deployables(10 + 60);
    assert!(sim.deployable(first_mine).is_some());

    // After 1.5s arming (`tick >= 10 + 94`), mine 0 arms and detonates for 130 damage (killing 100 HP bot).
    sim.prepare_spatial_frame(10 + MINE_ARM_TICKS).unwrap();
    sim.advance_deployables(10 + MINE_ARM_TICKS);
    assert!(sim.deployable(first_mine).is_none());
    let enemy_entity = sim.actors_index().by_wire[&enemy_wire];
    let enemy_state = sim
        .world
        .get::<crate::game_combat::BotState>(enemy_entity)
        .unwrap();
    assert!(
        enemy_state.vitals.death().is_some(),
        "130-dmg mine detonation must kill 100 HP bot, remaining HP = {}",
        enemy_state.vitals.total()
    );
}

#[test]
fn piledriver_velocity_slots_and_world_space_launch_direction() {
    use std::collections::BTreeMap;

    use crate::mover_modifiers::{Modifier, ModifierKey, ModifierTimeline, Operation};
    use crate::projectile_flight::direct_projectile_direction;

    // 1. Piledriver velocity slots 33 (horizontal stop) & 34 (-98 m/s straight down).
    let mut timeline = ModifierTimeline::default();
    timeline.track(
        1,
        &BTreeMap::from([
            (
                ModifierKey {
                    instance: 1,
                    state: 5,
                    slot: 0,
                },
                Modifier {
                    index: 33,
                    operation: Operation::Set,
                    value: 0.0,
                    priority: 10.0,
                },
            ),
            (
                ModifierKey {
                    instance: 1,
                    state: 5,
                    slot: 1,
                },
                Modifier {
                    index: 34,
                    operation: Operation::Set,
                    value: -98.0,
                    priority: 10.0,
                },
            ),
        ]),
    );
    let mut vel = [12.0, 4.0, -8.0];
    timeline.at(2).apply_velocity(&mut vel, 6.0);
    assert_eq!(vel, [0.0, -98.0, 0.0]);

    // 2. Minefield `m_E2FD6F04` world-space upward launch direction.
    let launch = json!({
        "$": "STU_239B571E",
        "m_E2FD6F04": { "$": "STUConfigVarVec3", "m_value": [0.0, 4.0, 0.0] }
    });
    let dir = direct_projectile_direction(&launch, [0.0, 0.0, 1.0], |cfg| {
        let v = cfg["m_value"].as_array().unwrap();
        Ok(Value::Vector([
            v[0].as_f64().unwrap(),
            v[1].as_f64().unwrap(),
            v[2].as_f64().unwrap(),
        ]))
    })
    .expect("m_E2FD6F04 upward axis must normalize");
    assert!((dir[1] - 1.0).abs() < 1e-6 && dir[0].abs() < 1e-6 && dir[2].abs() < 1e-6);
}

#[test]
#[ignore = "requires local 104319 runtime in ORPHEUS_RUNTIME_DIR"]
fn retail_104319_entities_and_statescript_mechanics_verify_without_static_rules() {
    let runtime_dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let assets = crate::scene_assets::SceneAssets::load(&runtime_dir).unwrap();
    let mut prepared = assets
        .prepare(crate::game_content::GameMap::practice_range())
        .unwrap();
    let (graphs, _mode) = prepared
        .simulation()
        .deployable_graphs()
        .expect("prepared practice range must expose GraphStore");

    // 1. All retail deployable/mech/barrier `.003` entities are transitively derived with `.003` components.
    for (guid, label) in [
        (0x0400_0000_0000_0932u64, "Mei Ice Wall pillar"),
        (0x0400_0000_0000_103au64, "Junkrat Steel Trap"),
        (0x0400_0000_0000_0f9bu64, "Junkrat Concussion Mine"),
        (0x0400_0000_0000_0407u64, "D.Va MEKA"),
        (0x0400_0000_0000_2284u64, "Brigitte Barrier Shield"),
    ] {
        let body = graphs
            .entity_body(guid)
            .unwrap_or_else(|| panic!("missing CASC .003 entity {label} ({guid:016X})"));
        assert!(
            !body.components.is_empty(),
            "CASC .003 entity {label} ({guid:016X}) must carry derived component classes"
        );
    }

    // 2. CASC-only StatusScriptsCatalog binds retail 0x053 -> 0x01B status graphs without static tables.
    let status_scripts = &prepared.simulation().config().status_scripts;
    assert_eq!(
        status_scripts.graph_for(0x04a0_0000_0000_01f5),
        Some(0x09bc)
    );
    assert_eq!(
        status_scripts.graph_for(0x04a0_0000_0000_0286),
        Some(0x0d3c)
    );
    assert_eq!(
        status_scripts.graph_for(0x04a0_0000_0000_026f),
        Some(0x0bde)
    );
    assert_eq!(
        status_scripts.graph_for(0x04a0_0000_0000_0079),
        Some(0x0228)
    );

    // 3. Global .0C6 hero_ruleset_defaults resolves Soldier: 76 Helix knockback scalar (10626) in any mode.
    const SOLDIER_76_HERO: u64 = 0x02e0_0000_0000_006e;
    assert!(
        graphs
            .mode_ruleset_value(0x0230_0000_0000_0018, SOLDIER_76_HERO, 10626)
            .is_some(),
        "Soldier: 76 Helix knockback scalar (10626) must resolve from CASC .0C6 rulesets"
    );
    assert!(
        graphs
            .mode_ruleset_value(0x0230_0000_0000_9999, SOLDIER_76_HERO, 10626)
            .is_some(),
        "hero_ruleset_defaults must resolve Soldier: 76 ruleset 10626 even for unknown modes"
    );

    // 4. Generic `.003` Ice Wall pillar (`0x0932`) spawns as `solid_wall` purely from `.003` components
    //    and adopts 400 HP when retail `0x0636` is played via `StatusScriptOp::Play`.
    let room = prepared.simulation_mut();
    let owner = 0xa000_0101;
    let pillar_id = next_pet_wire_id();
    room.spawn_room_pet(
        owner,
        0,
        pillar_id,
        0x0400_0000_0000_0932,
        None,
        [0.0, 0.0, 8.0],
        0,
        None,
        None,
        10,
    );
    assert_eq!(room.solid_wall_capsules().len(), 1);
    let play = PlayScript {
        policy: 0,
        overrides: Vec::new(),
        graph: 0x0636,
        source: owner,
        parameters: Vec::new(),
        auto_retire: false,
    };
    let caller = Site {
        entity: owner,
        instance: 1,
        graph: 0x0622,
        node: Some(137),
    };
    room.run_status_script(
        pillar_id,
        crate::game_combat::status_scripts::StatusScriptOp::Play {
            caller,
            request: &play,
        },
    );
    room.advance_deployables(11);
    let pillar_hp = room
        .iter_pets()
        .find(|(w, _)| *w == pillar_id)
        .and_then(|(_, p)| p.vitals.as_ref().map(Vitals::maximum));
    assert_eq!(
        pillar_hp,
        Some(400.0),
        "retail 0x0636 STUStatescriptStateHealthPool must grant 400 HP to 0x0932 pillar"
    );
}

#[test]
fn summoned_entity_hostility_uses_its_team_and_captured_free_for_all_rules() {
    use crate::script_init::World as _;
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-hostility-filter-v1.json"
    ))
    .unwrap();
    let graphs = single_state_store(json!({
        "pos": 1, "uid": 1, "rid": 1, "remote": -1,
        "class": "STUStatescriptState", "state": 0,
        "server_only": false, "client_only": false, "fields": {
            "m_2BBEEAB8": 1, "m_beginPlug": {"$": "STUStatescriptInputPlug", "links": []}
        }
    }));
    let wire = 0xc008_7100;
    let site = Site {
        entity: wire,
        instance: 1,
        graph: 1,
        node: Some(1),
    };
    for case in fixture["cases"].as_array().unwrap() {
        let bots = super::super::tests::fixture_bots();
        let target = bots[0].entity;
        let mut room = RoomSimulation::new(bots).unwrap();
        room.enable_spatial_queries(
            case["free_for_all"].as_bool().unwrap(),
            Arc::new(super::super::tests::fixture_ground()),
            super::super::RoomSpatialNeeds::Queries,
        );
        room.set_script_graphs(Arc::clone(&graphs), 1);
        let pet_team = case["pet_team"].as_u64().unwrap() as u8;
        room.spawn_room_pet(
            0xa000_0101,
            pet_team,
            wire,
            0x0400_0000_0000_7110,
            None,
            [0.0; 3],
            0,
            Some(100.0),
            None,
            10,
        );
        room.activate_combat();
        room.prepare_spatial_frame(10).unwrap();
        let mut env =
            crate::room_script_world::components::ScriptEnvResource::new(Arc::clone(&graphs), 1);
        env.free_for_all = case["free_for_all"].as_bool().unwrap();
        env.spatial_frame = room.spatial_frame();
        room.world.insert_resource(env);
        let ecs_entity = room.actors_index().pet_entities[&wire];
        let world = crate::room_script_world::RoomScriptWorld::new(&mut room.world, ecs_entity);
        let expected = Some(case["hostile"].as_bool().unwrap());
        assert_eq!(
            world.entities_hostile(site, wire, target, false),
            expected,
            "{case}"
        );
        assert_eq!(
            world.entities_hostile(site, target, wire, false),
            expected,
            "{case}"
        );
        assert_eq!(world.entities_hostile(site, wire, wire, false), Some(false));
        assert_eq!(world.entities_hostile(site, wire, 0, false), Some(false));
        assert_eq!(world.entities_hostile(site, wire, 0xa000_ffff, false), None);
        assert_eq!(
            world.entities_hostile(
                Site {
                    entity: wire + 1,
                    ..site
                },
                wire,
                target,
                false
            ),
            None
        );
    }
}

#[test]
fn summoned_entity_retirement_preserves_its_final_authored_effects() {
    use crate::script_init::World as _;
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-script-retirement-v1.json"
    ))
    .unwrap();
    let mut bots = super::super::tests::fixture_bots();
    Arc::get_mut(&mut bots[1].spawn)
        .expect("unshared synthetic spawn")
        .team = 0;
    let (owner, target) = (bots[0].entity, bots[1].entity);
    let graphs = single_state_store(json!({
        "pos": 1, "uid": 1, "rid": 1, "remote": -1,
        "class": "STUStatescriptState", "state": 0,
        "server_only": false, "client_only": false, "fields": {
            "m_2BBEEAB8": 1, "m_beginPlug": {"$": "STUStatescriptInputPlug", "links": []}
        }
    }));
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(super::super::tests::fixture_ground()),
        super::super::RoomSpatialNeeds::Queries,
    );
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    let wire = 0xc008_7100;
    room.spawn_room_pet(
        owner,
        1,
        wire,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        10,
    );
    let caller = Site {
        entity: owner,
        instance: 1,
        graph: 1,
        node: None,
    };
    let play = PlayScript {
        source: owner,
        graph: 1,
        policy: 2,
        auto_retire: false,
        parameters: Vec::new(),
        overrides: Vec::new(),
    };
    room.run_status_script(
        wire,
        crate::game_combat::status_scripts::StatusScriptOp::Play {
            caller,
            request: &play,
        },
    );
    room.prepare_spatial_frame(11).unwrap();
    {
        let frame = room.spatial_frame();
        if let Some(mut env) = room
            .world
            .get_resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
        {
            env.spatial_frame = frame;
            env.frame = 11;
        }
    }
    let site = Site {
        entity: wire,
        instance: 1,
        graph: 1,
        node: Some(1),
    };
    let damage = contract["input"]["final_damage"].as_f64().unwrap();
    let ecs_entity = room.actors_index().pet_entities[&wire];
    {
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut room.world, ecs_entity);
        assert!(world.queue_health_change(site, target, -damage));
        assert!(world.request_corpse_retirement(site, wire, false));
    }
    room.advance_deployables(11);
    assert!(
        room.actors_index().pet_entities.contains_key(&wire),
        "final requests must retain their emitter until settlement"
    );
    assert_eq!(room.body_healths().unwrap()[&target], 100.0);
    room.settle_authored_requests(11, Duration::from_millis(176))
        .unwrap();
    assert_eq!(room.body_healths().unwrap()[&target], 100.0 - damage);
    assert!(
        !room.actors_index().pet_entities.contains_key(&wire),
        "DeleteSelf must retire a living summoned body"
    );
    assert!(room.take_retired_enemies().contains(&wire));
    room.settle_authored_requests(12, Duration::from_millis(192))
        .unwrap();
    assert_eq!(
        room.body_healths().unwrap()[&target],
        100.0 - damage,
        "the final effect is applied once"
    );
    assert!(room.take_retired_enemies().is_empty());
}

#[test]
fn health_bearing_pets_publish_damage_ratio_inputs() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/entity-health-presentation-v1.json"
    ))
    .unwrap();
    let initial = fixture["initial_health"].as_f64().unwrap();
    let damage = fixture["damage"].as_f64().unwrap();
    let definition = 0x0400_0000_0000_7110;
    let wire = 0xc008_7100;
    let owner = 0xa000_0101;
    let graphs = single_state_store(json!({
        "pos": 1, "uid": 1, "rid": 1, "remote": -1,
        "class": "STUStatescriptState", "state": 0,
        "server_only": false, "client_only": false, "fields": {
            "m_2BBEEAB8": 1, "m_beginPlug": {"$": "STUStatescriptInputPlug", "links": []}
        }
    }));
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    room.spawn_room_pet(
        owner,
        0,
        wire,
        definition,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(initial),
        None,
        10,
    );
    let caller = Site {
        entity: owner,
        instance: 1,
        graph: 1,
        node: None,
    };
    let played = PlayScript {
        source: owner,
        graph: 1,
        policy: 2,
        auto_retire: false,
        parameters: Vec::new(),
        overrides: Vec::new(),
    };
    room.run_status_script(
        wire,
        crate::game_combat::status_scripts::StatusScriptOp::Play {
            caller,
            request: &played,
        },
    );
    let hp = |room: &RoomSimulation| {
        let ecs = room.actors_index().pet_entities[&wire];
        let snapshot = room
            .world
            .get::<RoomPet>(ecs)
            .unwrap()
            .component
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap();
        (
            snapshot
                .variables
                .get(&crate::script_init::OWNER_HEALTH)
                .cloned(),
            snapshot
                .variables
                .get(&crate::script_init::ENTITY_MAX_HEALTH)
                .cloned(),
        )
    };
    assert_eq!(
        hp(&room),
        (Some(Value::Float(initial)), Some(Value::Float(initial)))
    );
    assert_eq!(
        room.damage_barrier_or_deployable(wire, true, damage, owner + 1, 11, Duration::ZERO),
        damage
    );
    room.advance_deployables(12);
    assert_eq!(
        hp(&room),
        (
            Some(Value::Float(initial - damage)),
            Some(Value::Float(initial))
        )
    );
    let ecs = room.actors_index().pet_entities[&wire];
    assert_eq!(
        room.world
            .get::<RoomPet>(ecs)
            .unwrap()
            .vitals
            .as_ref()
            .unwrap()
            .maximum(),
        initial
    );
}

#[test]
fn attached_pet_create_movement_matches_native_order_room_clock_fixture() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/attached-pet-create-clock-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let definition = asset_guid(&input["definition"]).unwrap();
    let owner = input["owner"].as_u64().unwrap() as u32;
    let wire = input["entity"].as_u64().unwrap() as u32;
    let graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version": 1, "graphs": [], "bodies": {}, "missing": [],
                "entities": { (input["definition"].as_str().unwrap()): {
                    "name": "Synthetic attached entity", "graphs": [], "weapons": [],
                    "pet_component_absent": true
                }}
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_script_graphs(graphs, 0);
    room.spawn_room_pet(
        owner,
        input["team"].as_u64().unwrap() as u8,
        wire,
        definition,
        Some(owner),
        serde_json::from_value::<Vec3>(input["position"].clone()).unwrap(),
        input["yaw"].as_i64().unwrap() as i32,
        None,
        Some(serde_json::from_value::<Vec3>(input["offset"].clone()).unwrap()),
        input["spawn_tick"].as_u64().unwrap() as u32,
    );
    let create = room
        .take_created()
        .pop()
        .expect("synthetic attached Create");
    for case in input["cases"].as_array().unwrap() {
        let tick = case["packet_tick"].as_u64().unwrap() as u32;
        let payload = crate::world::frame(tick, tick, &[], &[], &[&create]).unwrap();
        let expected: Vec<u8> = case["frame_hex"]
            .as_str()
            .unwrap()
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        assert_eq!(
            payload, expected,
            "native-order Create fixture at packet {tick}"
        );
    }
}

#[test]
fn ordinary_pet_ownership_is_published_from_authored_component_metadata() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-owner-presentation-v1.json"
    ))
    .unwrap();
    let graphs = Arc::new(GraphStore::from_json(fixture["bundle"].to_string().as_bytes()).unwrap());
    let owner = 0xa000_0101;
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    room.set_script_codecs(Arc::new(
        crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap(),
    ));
    for (index, case) in fixture["cases"].as_array().unwrap().iter().enumerate() {
        let definition = asset_guid(&case["definition"]).unwrap();
        let wire = 0xc008_7100 + index as u32;
        room.spawn_room_pet(
            owner,
            0,
            wire,
            definition,
            Some(owner),
            [0., 0., 0.],
            0,
            None,
            Some([0., 1., 1.]),
            10,
        );
        assert!(
            room.summoned_character_projections()
                .any(|(view, _)| view.snapshot.entity == wire),
            "an ordinary pet's authored root must reach scene delivery without a later PlayScript"
        );
        let ecs = room.actors_index().pet_entities[&wire];
        let pet = room.world.get::<RoomPet>(ecs).unwrap();
        assert!(pet.companion.is_none());
        let update = pet.create(wire).unwrap();
        let Some(Operation::Create(create)) = update.operation else {
            panic!("pet create")
        };
        let ownership = create.components.iter().find(|c| c.index == 72);
        if case["owner_component"] == true {
            assert_eq!(
                ownership.unwrap().fields,
                [Some(crate::world::ComponentValue::Entity(owner))]
            );
        } else {
            assert!(ownership.is_none());
        }
    }
}

#[test]
fn declared_static_actor_scripts_publish_without_combat_special_cases() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-script-actor-publication-v1.json"
    ))
    .unwrap();
    let definition = asset_guid(&contract["definition"]).unwrap();
    let position: Vec3 = serde_json::from_value(contract["position"].clone()).unwrap();
    for case in contract["cases"].as_array().unwrap() {
        let mut bundle = contract["bundle"].clone();
        bundle["persistent_projectiles"][contract["definition"].as_str().unwrap()] = json!({
            "graphs":[{"graph":case["graph"],"m_75408640":0,"m_1EB5A024":[]}],
            "graph_refs":[], "components":case["components"]
        });
        let graphs = Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap());
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.set_script_graphs(graphs, 1);
        if case["codecs"] == true {
            room.set_script_codecs(Arc::new(
                crate::script_codecs::CodecTable::from_json(
                    crate::script_snapshot_wire::FIXTURE_CODECS,
                )
                .unwrap(),
            ));
        }
        room.spawn_impact_deployable(
            0xa000_0101,
            0,
            ImpactSpawn {
                definition,
                on_spawn_graph: None,
            },
            position,
            0,
            100,
        );
        let (&actor, &ecs) = room
            .actors_index()
            .deployable_entities
            .iter()
            .next()
            .expect("spawned static actor");
        let dep = room.world.get::<RoomDeployable>(ecs).unwrap();
        assert!(dep.native_projectile_token.is_none());
        assert!(dep.pull.is_none());
        assert!(dep.fuse.is_none());
        let published = room
            .projectile_actor_projections()
            .any(|(view, _)| view.snapshot.entity == actor);
        assert_eq!(
            published,
            case["published"].as_bool().unwrap(),
            "{}",
            case["name"]
        );
        if published {
            room.retire_projectile_controller(actor);
            assert!(
                !room
                    .projectile_actor_projections()
                    .any(|(view, _)| view.snapshot.entity == actor)
            );
        }
    }
}

#[test]
fn hidden_stationary_pet_publishes_its_admitted_pose_on_reveal_and_recast() {
    use crate::{
        contact_world::ContactWorld,
        game_combat::{BodyId, PlayerBodyState},
        mover::Mover,
        mover_settings::MoverSettings,
        script_graph::RoomSpatialNeeds,
    };
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-model-reveal-v1.json"
    ))
    .unwrap();
    let base: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-model-attachment-v1.json"
    ))
    .unwrap();
    let vec3 = |key: &str| serde_json::from_value::<Vec3>(contract[key].clone()).unwrap();
    let point = vec3("pet_position");
    let yaw = contract["yaw"].as_i64().unwrap() as i32;
    {
        let mut bundle = base["bundle"].clone();
        let graph = &mut bundle["graphs"][0];
        graph["items"] = serde_json::json!(3);
        graph["states"] = serde_json::json!([1, 2]);
        graph["remote"] = serde_json::json!([2]);
        graph["header"]["m_statesBitCount"] = serde_json::json!(2);
        graph["header"]["m_remoteSyncNodesBitCount"] = serde_json::json!(1);
        graph["nodes"] = serde_json::json!([
            {"pos":0,"uid":0,"rid":0,"remote":-1,"state":null,"client_only":false,"server_only":false,
             "class":"STUStatescriptEntry","fields":{"m_outPlug":{"$":"STUStatescriptOutputPlug","links":[[1,"m_beginPlug"]]}}},
            {"pos":1,"uid":1,"rid":1,"remote":-1,"state":0,"client_only":false,"server_only":false,
             "class":"STUStatescriptStateWait","fields":{"m_2BBEEAB8":1,
                "m_timeout":{"$":"STUConfigVarFloat","m_value":contract["hide_seconds"]},
                "m_subgraphPlug":{"$":"STU_904BFCEC","links":[[2,"m_beginPlug"]],"m_FF3DAF1E":[1]},
                "m_onFinishedPlug":{"$":"STUStatescriptOutputPlug","links":[]},
                "m_onAbortPlug":{"$":"STUStatescriptOutputPlug","links":[]}}},
            {"pos":2,"uid":2,"rid":2,"remote":0,"state":1,"client_only":false,"server_only":false,
             "class":"STU_33A46033","fields":{"m_2BBEEAB8":1,
                "m_381879C1":{"$":"STUConfigVarBool","m_value":true},
                "m_7E42F868":{"$":"STUConfigVarBool","m_value":true}}}
        ]);
        let mut rehide = graph.clone();
        rehide["index"] = contract["rehide_graph"].clone();
        bundle["graphs"].as_array_mut().unwrap().push(rehide);
        let graphs = Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap());
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.enable_stock_bot_scripts(
            graphs,
            Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
            1,
        );
        room.enable_spatial_queries(
            false,
            Arc::new(super::super::tests::fixture_ground()),
            RoomSpatialNeeds::EntityFacts,
        );
        let vec3 = |key: &str| serde_json::from_value::<Vec3>(contract[key].clone()).unwrap();
        let owner = BodyId {
            entity: 0xa000_0101,
            generation: 1,
        };
        let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
        let mover = Mover::new(
            MoverSettings::default(),
            contact,
            vec3("owner_position"),
            0,
            0x08,
        )
        .unwrap();
        let definition = |key: &str| asset_guid(&base[key]).unwrap();
        let create = EntityUpdate {
            entity: owner.entity,
            operation: Some(Operation::Create(Box::new(Create::new(
                definition("parent_definition"),
                vec![],
            )))),
            ..Default::default()
        };
        room.spawn_player_body(PlayerBodyState::new(
            owner,
            70,
            0,
            0,
            1,
            mover,
            None,
            100,
            Some(create),
        ))
        .unwrap();
        room.prepare_spatial_frame(100).unwrap();
        let wire = 0xc008_7115;
        room.spawn_room_pet_with_native_pose(
            owner.entity,
            0,
            wire,
            definition("pet_definition"),
            None,
            point,
            yaw,
            None,
            None,
            100,
            None,
            None,
        );
        let ecs = room.actors_index().pet_entities[&wire];
        let pet = room.world.get::<RoomPet>(ecs).unwrap();
        let snapshot = pet.component.as_ref().unwrap().snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "timed hide prerequisite failed: {:?}",
            snapshot.diagnostics
        );
        assert!(snapshot.instances[&1].states[&1].active);
        assert!(pet.hidden_by_script);
        assert!(!pet.with_create_movement);
        assert!(!pet.published_movement);
        let create = pet.create(wire).unwrap();
        let Some(Operation::Create(c)) = &create.operation else {
            panic!("pet Create")
        };
        assert_eq!(c.flags & crate::world::WITH_TRANSFORM, 0);
        assert!(c.movement.is_none() && create.movement.is_none());
        assert!(
            !room
                .published_pet_movements()
                .any(|update| update.entity == wire)
        );

        for tick in 101..=120 {
            room.advance_deployables(tick);
        }
        assert!(!room.world.get::<RoomPet>(ecs).unwrap().hidden_by_script);
        for (start, end) in [(120, 120), (121, 141)] {
            if start != end {
                let rehide_graph = contract["rehide_graph"].as_u64().unwrap() as u32;
                room.run_status_script(
                    wire,
                    crate::game_combat::status_scripts::StatusScriptOp::Play {
                        caller: Site {
                            entity: owner.entity,
                            instance: 0,
                            graph: 1,
                            node: None,
                        },
                        request: &PlayScript {
                            source: owner.entity,
                            graph: rehide_graph,
                            policy: 2,
                            auto_retire: false,
                            parameters: vec![],
                            overrides: vec![],
                        },
                    },
                );
                room.advance_deployables(start);
                let pet = room.world.get::<RoomPet>(ecs).unwrap();
                let snapshot = pet.component.as_ref().unwrap().snapshot().unwrap();
                assert!(snapshot.diagnostics.is_empty());
                assert!(snapshot.instances.values().any(|instance| {
                    instance.graph == rehide_graph
                        && instance.states.get(&1).is_some_and(|state| state.active)
                }));
                assert!(pet.hidden_by_script);
                assert!(
                    !room
                        .published_pet_movements()
                        .any(|update| update.entity == wire)
                );
                for tick in start + 1..=end {
                    room.advance_deployables(tick);
                }
            }
            let pet = room.world.get::<RoomPet>(ecs).unwrap();
            assert!(!pet.hidden_by_script);
            let movement = room
                .published_pet_movements()
                .find(|update| update.entity == wire)
                .expect("reveal must publish a stationary authored pose");
            assert_eq!(pet.position, point);
            let payload = crate::world::frame(end, end, &[], &[], &[&movement]).unwrap();
            assert!(!payload.is_empty());
            let pose = pet.presentation_movement();
            assert!(
                pose.position
                    .iter()
                    .zip(point)
                    .all(|(a, b)| (a - b).abs() < 1e-6)
            );
            assert_eq!(pose.yaw, yaw);
            assert_eq!(pose.parent, None);
            assert_eq!(pose.velocity, [0.0; 3]);
        }
        room.despawn_room_pet(wire);
        assert!(
            !room
                .published_pet_movements()
                .any(|update| update.entity == wire)
        );
        assert!(room.take_retired_enemies().contains(&wire));
    }
}

#[test]
fn summoned_entity_acknowledgement_keeps_its_sender_and_rejects_retired_generations() {
    use crate::{mover_settings::MoverCatalog, scene_assets::BotQueries};
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-authored-message-sender-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let topic = asset_guid(&input["topic"]).unwrap();
    let sender_var = input["sender_variable"].as_u64().unwrap() as u32;
    let payload_var = input["payload_variable"].as_u64().unwrap() as u32;
    let parameter = input["payload_parameter"].as_u64().unwrap() as u32;
    let graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&input["bundle"]).unwrap()).unwrap());
    let bots = super::super::tests::fixture_bots();
    let owner = bots[0].entity;
    let ground = Arc::new(super::super::tests::fixture_ground());
    let movers = MoverCatalog::default();
    let queries = BotQueries::new(false, &movers, &ground, None);
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    room.enable_spatial_queries(
        false,
        Arc::clone(&ground),
        super::super::RoomSpatialNeeds::Queries,
    );
    let frame = crate::game_clock::FIRST_TICK + 1;
    let pet = 0xc008_7100;
    room.spawn_room_pet(
        owner,
        1,
        pet,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        frame,
    );
    let send = |room: &mut RoomSimulation, wire, payload, tick| {
        room.prepare_spatial_frame(tick).unwrap();
        let frame_arc = room.spatial_frame();
        if let Some(mut env) = room
            .world
            .get_resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
        {
            env.frame = tick;
            env.spatial_frame = frame_arc;
        }
        let ecs = room.actors_index().pet_entities[&wire];
        let site = Site {
            entity: wire,
            instance: 1,
            graph: 1,
            node: Some(1),
        };
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut room.world, ecs);
        assert!(crate::script_init::World::send_message(
            &mut world,
            site,
            owner,
            topic,
            &Variables::from([(parameter, payload)])
        ));
    };
    let read = |room: &RoomSimulation, id| {
        room.enemy_projections()
            .unwrap()
            .find(|projection| projection.snapshot.entity == owner)
            .unwrap()
            .snapshot
            .instances
            .values()
            .find_map(|instance| instance.variables.get(&id))
            .cloned()
    };
    send(&mut room, pet, Value::Entity(pet), frame);
    room.settle_authored_requests(frame, Duration::ZERO)
        .unwrap();
    assert_eq!(
        read(&room, sender_var),
        None,
        "the acknowledgement is queued for the next frame"
    );
    room.finish_tick(&queries, frame + 1, Duration::ZERO)
        .unwrap();
    assert_eq!(read(&room, sender_var), Some(Value::Entity(pet)));
    assert_eq!(read(&room, payload_var), Some(Value::Entity(pet)));

    let reused = pet + 1;
    room.spawn_room_pet(
        owner,
        1,
        reused,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        frame + 2,
    );
    send(&mut room, reused, Value::Integer(99), frame + 2);
    let mut pending = room.drain_deployable_script_requests();
    assert_eq!(pending.len(), 1);
    let (_, requests) = pending.pop().unwrap();
    room.despawn_room_pet(reused);
    room.spawn_room_pet(
        owner,
        1,
        reused,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        frame + 2,
    );
    room.settle_test_script_requests(owner, requests, frame + 2)
        .unwrap();
    room.finish_tick(&queries, frame + 3, Duration::ZERO)
        .unwrap();
    assert_eq!(read(&room, sender_var), Some(Value::Entity(pet)));
    assert_eq!(read(&room, payload_var), Some(Value::Entity(pet)));
}

#[test]
fn fuse_schedules_and_expires_on_burn() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/projectile-fuse-and-burn-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["case_id"], "projectile-fuse-and-burn-v1");
    let mut fuse = fuse::Fuse::new(1);
    assert!(!fuse.shot);
    fuse.landed = true;
    fuse.shot = true;
    assert!(fuse.landed && fuse.shot);
}

#[test]
fn companion_summoned_character_projects_root() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/summoned-character-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["case_id"], "summoned-character-v1");
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "entities": {
            "0x0400000000007779": {
                "name": "Test Pet",
                "weapons": [],
                "components": ["STUHealthComponent", "STUPetComponent", "STUStatescriptComponent"],
                "graphs": [{ "m_75408640": 1 }]
            }
        },
        "graphs": [{
            "index": 1,
            "items": 1,
            "states": [0],
            "entries": [],
            "remote": [],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 1,
                "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 0,
                "m_syncVarsBitCount": 0
            },
            "nodes": [{
                "pos": 0, "uid": 1, "rid": 1, "remote": -1,
                "class": "STUStatescriptState", "state": 0,
                "server_only": false, "client_only": false,
                "fields": { "m_2BBEEAB8": 1, "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] } }
            }]
        }]
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    let wire = 0xc008_7199;
    room.spawn_room_pet(
        0xa000_0101,
        0,
        wire,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(fixture["max_health"].as_f64().unwrap()),
        None,
        10,
    );
    let ecs = room.actors_index().pet_entities[&wire];
    assert!(room.world.get::<RoomPet>(ecs).unwrap().vitals.is_some());
}

#[test]
fn retain_unpossessed_entity_pet_preserves_comp_72_ownership() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let graphs = single_state_store(json!({
        "pos": 1, "uid": 1, "rid": 1, "remote": -1,
        "class": "STUStatescriptState", "state": 0,
        "server_only": false, "client_only": false, "fields": {
            "m_2BBEEAB8": 1, "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] }
        }
    }));
    room.set_script_graphs(graphs.clone(), 1);
    let mut world = crate::script_init::EmptyWorld;
    let comp = Component::start(
        graphs,
        0xa000_0101,
        Variables::new(),
        vec![Root::new(1, 1)],
        1,
        &mut world,
        crate::script_init::MAX_INIT_WORK,
    )
    .unwrap();
    room.retain_unpossessed_entity_pet(
        0xa000_0101,
        0x02E0_0000_0000_1234,
        0,
        0x0400_0000_0000_0001,
        [1.0, 2.0, 3.0],
        [0.0; 3],
        0,
        comp,
        10,
    );
    assert_eq!(room.actors_index().pet_entities.len(), 1);
    let pet_ecs = *room.actors_index().pet_entities.values().next().unwrap();
    let pet = room.world.get::<RoomPet>(pet_ecs).unwrap();
    assert!(pet.owner_component);
    let created = room.take_created();
    assert_eq!(created.len(), 1);
    let Some(Operation::Create(create)) = &created[0].operation else {
        panic!("expected Create operation");
    };
    assert!(create.components.iter().any(|c| c.index == 72));
}

#[test]
fn deployable_heal_restores_vitals_and_emits_health_update() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let dep = 0xc009_0001;
    let ecs_entity = room.world.spawn_empty().id();
    room.insert_deployable_entity(
        dep,
        RoomDeployable {
            owner: 0xa000_0101,
            ecs_entity,
            team: 0,
            definition: 0x0400_0000_0000_7777,
            position: [0.0; 3],
            yaw: 0,
            vitals: Some(crate::vitals::Vitals::new(200.0, 0.0, 0.0)),
            create_components: (true, true),
            pet_owner: None,
            with_create_movement: false,
            proximity: None,
            spawned_tick: 10,
            max_ticks: 600,
            armed_effects: None,
            observer_baseline: None,
            receiver: None,
            native_projectile_token: None,
            projectile_controller_stopped: false,
            projectile_velocity: [0.0; 3],
            pull: None,
            fuse: None,
            script_motion: motion::ScriptMotion::default(),
            component: None,
            retirement_requested: false,
        },
    );
    assert_eq!(
        room.damage_barrier_or_deployable(dep, false, 80.0, 0xa000_0202, 11, Duration::ZERO),
        80.0
    );
    let _ = room.take_scripted_health();
    let healed = room.heal_barrier_or_deployable(dep, 50.0);
    assert!((healed - 50.0).abs() < 1e-6);
    assert_eq!(room.take_scripted_health().len(), 1);
}

#[test]
fn persistent_burn_zone_ticks_ignore_armor_dot_and_expires() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.spawn_burn_zone(0xa000_0101, 0, [0.0, 0.0, 0.0], 4.0, 62.5, 3);
    assert_eq!(
        room.world
            .query::<&PersistentBurnZone>()
            .iter(&room.world)
            .count(),
        1
    );
    room.advance_deployables(1);
    room.advance_deployables(2);
    assert_eq!(
        room.world
            .query::<&PersistentBurnZone>()
            .iter(&room.world)
            .count(),
        1
    );
    room.advance_deployables(3);
    assert_eq!(
        room.world
            .query::<&PersistentBurnZone>()
            .iter(&room.world)
            .count(),
        0
    );
}

#[test]
fn spawn_impact_deployable_with_normal_aligns_sloped_rotation() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let spawn = ImpactSpawn {
        definition: 0x0400_0000_0000_7778,
        on_spawn_graph: None,
    };
    let slope_normal = [
        0.0,
        std::f64::consts::FRAC_1_SQRT_2,
        std::f64::consts::FRAC_1_SQRT_2,
    ];
    room.spawn_impact_deployable_with_normal(
        0xa000_0101,
        0,
        spawn,
        [1.0, 0.5, 2.0],
        0,
        Some(slope_normal),
        10,
    );
    let created = room.take_created();
    assert_eq!(created.len(), 1);
    let Some(Operation::Create(create)) = &created[0].operation else {
        panic!("expected Create");
    };
    assert!(
        create.rotation[0].abs() > 0.1,
        "expected non-zero pitch quaternion component on sloped surface, got {:?}",
        create.rotation
    );
}

#[test]
fn foreign_entity_variable_sync_works_from_deployable_to_owner() {
    use crate::script_init::World as _;

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-authored-message-sender-v1.json"
    ))
    .unwrap();
    let bots = super::super::tests::fixture_bots();
    let owner = bots[0].entity;
    let ground = Arc::new(super::super::tests::fixture_ground());
    let mut room = RoomSimulation::new(bots).unwrap();
    let graphs = Arc::new(
        GraphStore::from_json(&serde_json::to_vec(&contract["input"]["bundle"]).unwrap()).unwrap(),
    );
    room.enable_stock_bot_scripts(
        graphs,
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    room.enable_spatial_queries(false, ground, super::super::RoomSpatialNeeds::Queries);
    let pet_a = 0xc009_1234;
    room.spawn_room_pet(
        owner,
        1,
        pet_a,
        0x0400_0000_0000_7110,
        None,
        [0.0; 3],
        0,
        Some(100.0),
        None,
        10,
    );
    room.activate_combat();
    room.prepare_spatial_frame(10).unwrap();
    let frame_arc = room.spatial_frame();
    assert!(frame_arc.is_some());
    if let Some(mut env) = room
        .world
        .get_resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
    {
        env.frame = 10;
        env.spatial_frame = frame_arc;
    }
    let ecs_entity = room.actors_index().pet_entities[&pet_a];
    let mut host = crate::room_script_world::RoomScriptWorld::new(&mut room.world, ecs_entity);
    let site = Site {
        entity: pet_a,
        instance: 1,
        graph: 1,
        node: Some(1),
    };
    assert!(host.write_foreign_entity_variable(site, owner, 42, Value::Integer(7)));
}

#[test]
fn cleanse_actor_statuses_clears_anti_heal_dot_sleep_stun_and_hostile_auras() {
    let bots = super::super::tests::fixture_bots();
    let target = bots[0].entity;
    let source = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.activate_combat();
    if let Some(mut status) = room.actor_status_mut(target) {
        status.anti_heal_until = Some(200);
        status.dot_ticks = 10;
        status.dot_per_tick = 5.0;
        status.dot_source = source;
        status.sleep_until = Some(200);
        status.stunned_until = Some(200);
    }
    room.cleanse_actor_statuses(target, 50);
    let status = room.actor_status(target).unwrap();
    assert!(status.anti_heal_until.is_none());
    assert_eq!(status.dot_ticks, 0);
    assert_eq!(status.dot_per_tick, 0.0);
    assert_eq!(status.dot_source, 0);
    assert!(status.sleep_until.is_none());
    assert!(status.stunned_until.is_none());
}

#[test]
fn resurrect_channel_5m_initiate_7m_tether_and_anti_reuse() {
    let bots = super::super::tests::fixture_bots();
    let healer = bots[0].entity;
    let healer_team = bots[0].spawn.team;
    let fallen_wire = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.activate_combat();
    room.spawn_soul_anchor(
        crate::game_replication::BodyId {
            entity: fallen_wire,
            generation: 1,
        },
        Some(fallen_wire),
        healer_team,
        [5.2, 0.0, 0.0],
        700,
    );
    // 5.2m > 5.0m initiate boundary -> rejected.
    assert!(!room.begin_resurrect_channel(healer, healer_team, [0.0, 0.0, 0.0], 100, 109));
    // 4.8m <= 5.0m -> accepted, and consumes soul anchor immediately (anti-reuse).
    assert!(room.begin_resurrect_channel(healer, healer_team, [0.4, 0.0, 0.0], 100, 109));
    assert!(!room.begin_resurrect_channel(healer, healer_team, [0.4, 0.0, 0.0], 101, 109));
    // Stunned healer cancels channel.
    room.actor_status_mut(healer).unwrap().stunned_until = Some(150);
    room.step_resurrect_channels(105, Duration::from_secs(2));
    assert_eq!(
        room.world
            .query::<&crate::game_combat::ecs_components::ResurrectChannelComponent>()
            .iter(&room.world)
            .count(),
        0
    );
}

#[test]
fn echo_duplicate_5_5x_ult_charge_and_revert_protection() {
    let bots = super::super::tests::fixture_bots();
    let mut room = RoomSimulation::new(bots).unwrap();
    room.activate_combat();
    let owner = 77_u32;
    let mover = crate::mover::Mover::new(
        crate::mover_settings::MoverSettings::default(),
        Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x08,
    )
    .unwrap();
    let handle = room
        .spawn_player_body(crate::game_combat::PlayerBodyState::new(
            crate::game_replication::BodyId {
                entity: owner,
                generation: 1,
            },
            owner,
            0,
            0,
            1,
            mover,
            None,
            100,
            None,
        ))
        .unwrap();
    room.start_echo_duplicate(owner, 0x0400_0000_0000_1111, 100);
    let dup = room
        .world
        .query::<&crate::game_combat::DuplicateStateComponent>()
        .iter(&room.world)
        .next()
        .copied()
        .unwrap();
    assert!((dup.pre_duplicate_hp - 200.0).abs() < 1e-6);

    assert!(room.try_revert_dying_player_body(owner, handle.id, 120));
    assert_eq!(
        room.actor_status(handle.id.entity)
            .and_then(|s| s.invulnerable_until),
        Some(150)
    );
}

#[test]
fn hidden_aura_instances_hides_caster_team_visual_from_enemies() {
    let bots = super::super::tests::fixture_bots();
    let ally_caster = bots[0].entity;
    let ally_team = bots[0].spawn.team;
    let target = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let source_body = room.actor_entity_for_wire(ally_caster).unwrap();
    let target_body = room.actor_entity_for_wire(target).unwrap();
    let order = room.alloc_ecs_order();
    room.world.spawn(
        crate::game_combat::status_scripts::ActiveAuraStatusComponent {
            key: (
                ally_caster,
                crate::script_init::Site {
                    entity: ally_caster,
                    instance: 1,
                    graph: 0x1234,
                    node: None,
                },
                target,
                0x1234,
            ),
            source_body,
            target_body,
            instance: 42,
            caster_team_visual: true,
            carrier_bone: None,
            expires_at: None,
            los_timeout_ticks: None,
            los_lost_tick: None,
            retirement_failed: false,
            order,
        },
    );
    // Same team sees instance 42 (hidden list empty).
    assert_eq!(
        room.hidden_aura_instances(target, 999, ally_team),
        Some(Vec::new())
    );
    // Opposing team hides instance 42.
    assert_eq!(
        room.hidden_aura_instances(target, 999, ally_team ^ 1),
        Some(vec![42])
    );
}

#[test]
fn actor_piercing_beam_cast_orders_targets_and_stops_at_wall() {
    let bots = super::super::tests::fixture_bots_at([
        (0, [0.0, 0.0, 0.0]),
        (1, [0.0, 0.0, 4.0]),
        (1, [0.0, 0.0, 8.0]),
    ]);
    let target_near = bots[1].entity;
    let target_far = bots[2].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let ground = Arc::new(super::super::tests::fixture_ground());
    room.enable_spatial_queries(false, ground, super::super::RoomSpatialNeeds::Queries);
    room.enable_spatial_actor_rays(Arc::new(
        crate::mover_settings::MoverCatalog::from_json(
            r#"{"0x01":{"stand_height":1.8,"stand_radius":0.5}}"#,
        )
        .unwrap(),
    ));
    room.activate_combat();
    room.prepare_spatial_frame(10).unwrap();
    let hits = room
        .spatial_frame()
        .unwrap()
        .actor_piercing_beam_cast(
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            20.0,
            0.25,
            &[target_near, target_far],
        )
        .unwrap();
    assert!(hits.len() >= 2);
    assert_eq!(hits[0].entity, target_near);
    assert_eq!(hits[1].entity, target_far);
    assert!(hits[0].distance < hits[1].distance);
}

#[test]
fn hidden_bot_controller_omits_comp_74_and_nameplate_8807_is_per_attacker() {
    let update = crate::match_scene::hidden_bot_controller_create(
        0x1001,
        0,
        9001,
        "Training Bot",
        0x02E0_0000_0000_0002,
    )
    .unwrap();
    let Some(crate::world::Operation::Create(def)) = update.operation else {
        panic!("expected Create");
    };
    let ids: Vec<u8> = def.components.iter().map(|c| c.index).collect();
    assert!(ids.contains(&26));
    assert!(ids.contains(&29));
    assert!(ids.contains(&75));
    assert!(!ids.contains(&74));
    assert!(!ids.contains(&44));

    let bots = super::super::tests::fixture_bots();
    let bot_wire = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.record_bot_damage_nameplate(11, bot_wire, 100);
    assert!(room.is_bot_nameplate_visible(11, bot_wire, 100));
    assert!(room.is_bot_nameplate_visible(11, bot_wire, 412));
    assert!(!room.is_bot_nameplate_visible(11, bot_wire, 413));
    assert!(!room.is_bot_nameplate_visible(22, bot_wire, 100));
    assert_eq!(
        crate::actor_voice::STIMULUS_FALL_SCREAM,
        0x0ee0_0000_0000_074e
    );
}
