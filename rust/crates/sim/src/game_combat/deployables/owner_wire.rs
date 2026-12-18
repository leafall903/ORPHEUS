#![cfg(test)]

use super::*;
use crate::world::{ComponentValue, Operation};

fn owner(create: &crate::world::Create) -> Option<u32> {
    create
        .components
        .iter()
        .find(|c| c.index == 72)
        .map(|component| {
            let [Some(ComponentValue::Entity(entity))] = component.fields.as_slice() else {
                panic!("unexpected component 72 fields");
            };
            *entity
        })
}

#[test]
fn component_72_keeps_zero_and_rejects_invalid_ids() {
    for (raw, expected) in [
        (None, None),
        (Some(0), Some(0)),
        (Some(0xa000_0202), Some(0xa000_0202)),
        (Some(u32::MAX), None),
    ] {
        let update = entity_create_update_ext(
            0xc008_9001,
            0,
            0,
            0x0400_0000_0000_0223,
            None,
            [1.0, 2.0, 3.0],
            0,
            None,
            None,
            (false, false),
            raw,
            false,
        )
        .unwrap();
        let Some(Operation::Create(create)) = update.operation else {
            panic!("expected create");
        };
        assert_eq!(owner(&create), expected);
    }
}

#[test]
fn authored_owner_survives_late_join_and_creator_transfer() {
    use crate::script_graph::RoomSpatialNeeds;
    const CREATOR: u32 = 0xa000_0101;
    const AUTHORED: u32 = 0xa000_0202;
    const MARKED: u64 = 0x0400_0000_0000_0aa1;
    const UNMARKED: u64 = 0x0400_0000_0000_0aa2;
    let bundle = serde_json::json!({"version":1,"missing":[],"bodies":{},"graphs":[],"entities":{
        format!("0x{MARKED:016X}"):{"name":"Synthetic pet","weapons":[],"graphs":[],"components":["STUPetComponent"]},
        format!("0x{UNMARKED:016X}"):{"name":"Synthetic entity","weapons":[],"graphs":[],"components":[]}
    }});
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    sim.set_script_graphs(
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap()),
        1,
    );
    let ids: Vec<_> = (0..4).map(|_| next_pet_wire_id()).collect();
    for (index, (definition, authored)) in [
        (MARKED, Some(AUTHORED)),
        (MARKED, Some(0)),
        (MARKED, None),
        (UNMARKED, Some(AUTHORED)),
    ]
    .into_iter()
    .enumerate()
    {
        sim.spawn_room_pet_with_owner(
            CREATOR,
            0,
            ids[index],
            definition,
            None,
            [index as f64, 0.0, 0.0],
            0,
            None,
            None,
            10,
            authored,
        );
    }
    let created = sim.take_created();
    for (id, expected) in ids
        .iter()
        .zip([Some(AUTHORED), Some(0), Some(CREATOR), None])
    {
        let update = created.iter().find(|update| update.entity == *id).unwrap();
        let Some(Operation::Create(create)) = &update.operation else {
            panic!("expected create");
        };
        assert_eq!(owner(create), expected);
    }
    let owner_for = |sim: &RoomSimulation, wire| {
        let update = sim
            .initial_deployable_creates()
            .find(|update| update.entity == wire)
            .unwrap();
        let Some(Operation::Create(create)) = update.operation else {
            panic!("expected create");
        };
        owner(&create)
    };
    for (id, expected) in ids
        .iter()
        .zip([Some(AUTHORED), Some(0), Some(CREATOR), None])
    {
        assert_eq!(owner_for(&sim, *id), expected);
    }
    sim.enable_spatial_queries(
        false,
        Arc::new(crate::game_combat::tests::fixture_ground()),
        RoomSpatialNeeds::EntityFacts,
    );
    sim.prepare_spatial_frame(20).unwrap();
    let frame = sim.spatial_frame().unwrap();
    for (id, expected) in ids
        .iter()
        .zip([Some(AUTHORED), Some(0), Some(CREATOR), None])
    {
        assert_eq!(frame.actor_owner(*id), expected);
        assert_eq!(frame.actor_creator(*id), Some(CREATOR));
    }
    drop(frame);
    let replacement = 0xa000_0301;
    sim.transfer_owner_pets_and_deployables(CREATOR, replacement);
    sim.prepare_spatial_frame(21).unwrap();
    let frame = sim.spatial_frame().unwrap();
    for (id, expected) in ids
        .iter()
        .zip([Some(AUTHORED), Some(0), Some(replacement), None])
    {
        assert_eq!(owner_for(&sim, *id), expected);
        assert_eq!(frame.actor_owner(*id), expected);
        assert_eq!(frame.actor_creator(*id), Some(replacement));
    }
}

#[test]
fn casc_component_flags_drive_create_movement_and_solid_attachment_policy() {
    use crate::world::KEEP_MOVEMENT_ROTATION;
    const CREATOR: u32 = 0xa000_0101;
    const MOVER_WORLD_DEF: u64 = 0x0400_0000_0000_0bb1; // STU_50BA775C + STUPetComponent
    const STATIC_NO_MOVER_DEF: u64 = 0x0400_0000_0000_0bb2; // STUProjectileVisualComponent only (no mover)
    const SOLID_MOVER_PET_DEF: u64 = 0x0400_0000_0000_0bb3; // STUCharacterMoverComponent + STUContactSetComponent + STUPetComponent
    const HELD_SHIELD_DEF: u64 = 0x0400_0000_0000_0bb4; // STUContactSetComponent + STUPetComponent (no mover)
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "graphs": [],
        "entity_component_flags": {
            format!("0x{MOVER_WORLD_DEF:016X}"): 0x01 | 0x08,
            format!("0x{SOLID_MOVER_PET_DEF:016X}"): 0x02 | 0x04 | 0x08,
            format!("0x{HELD_SHIELD_DEF:016X}"): 0x04 | 0x08
        },
        "persistent_projectiles": {
            format!("0x{STATIC_NO_MOVER_DEF:016X}"): {
                "name": "Static projectile visual",
                "graphs": [],
                "components": ["STUModelComponent", "STUProjectileVisualComponent"]
            }
        }
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    sim.set_script_graphs(graphs, 1);

    let mover_id = next_pet_wire_id();
    sim.spawn_room_pet_with_owner(
        CREATOR,
        0,
        mover_id,
        MOVER_WORLD_DEF,
        None,
        [4.0, 1.0, -2.0],
        1024,
        None,
        None,
        50,
        None,
    );
    let solid_id = next_pet_wire_id();
    sim.spawn_room_pet_with_owner(
        CREATOR,
        0,
        solid_id,
        SOLID_MOVER_PET_DEF,
        Some(CREATOR), // must be stripped because solid + mover + pet
        [6.0, 2.0, 3.0],
        2048,
        None,
        Some([0.0, 1.0, 0.0]),
        50,
        None,
    );
    let shield_id = next_pet_wire_id();
    sim.spawn_room_pet_with_owner(
        CREATOR,
        0,
        shield_id,
        HELD_SHIELD_DEF,
        Some(CREATOR), // must remain attached because no mover/50BA775C
        [6.0, 2.0, 3.0],
        2048,
        None,
        Some([0.0, 1.15, 1.35]),
        50,
        None,
    );
    sim.spawn_impact_deployable(
        CREATOR,
        0,
        ImpactSpawn {
            definition: STATIC_NO_MOVER_DEF,
            on_spawn_graph: None,
        },
        [8.0, 0.5, -1.0],
        512,
        50,
    );

    let created = sim.take_created();
    let create_of = |wire: u32| -> &crate::world::Create {
        let update = created.iter().find(|u| u.entity == wire).unwrap();
        assert!(
            update.movement.is_none(),
            "movement must live inside OP_CREATE WITH_MOVEMENT, not Channel 3"
        );
        let Some(Operation::Create(create)) = &update.operation else {
            panic!("expected OP_CREATE");
        };
        create
    };

    // 1. STU_50BA775C pet: WITH_MOVEMENT + frame_lead=Some(0) + KEEP_MOVEMENT_ROTATION + Component 72
    let mover_create = create_of(mover_id);
    assert_eq!(mover_create.movement_parent, None);
    assert_eq!(mover_create.frame_lead, Some(0));
    let mv = mover_create
        .movement
        .as_ref()
        .expect("requires WITH_MOVEMENT");
    assert_eq!(mv.flags, KEEP_MOVEMENT_ROTATION);
    assert_eq!(mv.position, [4.0, 1.0, -2.0]);
    assert_eq!(owner(mover_create), Some(CREATOR));

    // 2. Solid mover deployable (STUContactSetComponent + STUCharacterMoverComponent + STUPetComponent):
    //    parent stripped -> world space + WITH_MOVEMENT + frame_lead=Some(0) + Component 72
    let solid_create = create_of(solid_id);
    assert_eq!(solid_create.movement_parent, None);
    assert_eq!(solid_create.frame_lead, Some(0));
    assert_eq!(
        solid_create.movement.as_ref().map(|m| m.position),
        Some([6.0, 2.0, 3.0])
    );
    assert_eq!(owner(solid_create), Some(CREATOR));

    // 3. Held barrier (STUContactSetComponent + STUPetComponent without mover):
    //    keeps movement_parent=Some(CREATOR) + frame_lead=Some(0) + Component 72
    let shield_create = create_of(shield_id);
    assert_eq!(shield_create.movement_parent, Some(CREATOR));
    assert_eq!(shield_create.frame_lead, Some(0));
    assert!(shield_create.movement.is_some());
    assert_eq!(owner(shield_create), Some(CREATOR));

    // 4. Static projectile visual without STU_50BA775C / STUCharacterMoverComponent:
    //    MUST NOT carry WITH_MOVEMENT (prevents model disappearing on landing)
    let static_update = created
        .iter()
        .find(|u| matches!(&u.operation, Some(Operation::Create(c)) if c.definition == STATIC_NO_MOVER_DEF))
        .unwrap();
    let Some(Operation::Create(static_create)) = &static_update.operation else {
        panic!("expected OP_CREATE");
    };
    assert!(static_create.movement.is_none());
    assert_eq!(static_create.frame_lead, None);
    assert!(static_update.movement.is_none());
}

#[test]
fn camera_orbit_state_evaluates_ground_lift_and_vertical_clearance() {
    use orpheus_statescript::script_init::{
        CameraOrbitSettings, Component, EmptyWorld, MAX_INIT_WORK, Root,
    };
    use orpheus_statescript::script_wire::Variables;

    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "graphs": [{
            "index": 42,
            "header": {
                "m_nodesBitCount": 2,
                "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 1,
                "m_syncVarsBitCount": 1
            },
            "fields": {},
            "containers": {},
            "items": 2,
            "unknown_nodes": [],
            "states": [1],
            "entries": [0],
            "remote": [null],
            "sync_vars": [],
            "nodes": [
                {
                    "pos": 0, "uid": 0, "rid": 0, "remote": -1, "state": null,
                    "client_only": 0, "server_only": 0,
                    "class": "STUStatescriptEntry",
                    "fields": { "m_outPlug": { "$": "Plug", "links": [[1, "m_beginPlug"]] } }
                },
                {
                    "pos": 1, "uid": 1, "rid": 1, "remote": -1, "state": 0,
                    "client_only": 0, "server_only": 0,
                    "class": "STU_582E0D5F",
                    "fields": {
                        "m_2BBEEAB8": true,
                        "m_F4669F53": { "$": "STUConfigVarBool", "m_value": true },
                        "m_1A76C130": { "$": "STUConfigVarFloat", "m_value": 0.5 }
                    }
                }
            ]
        }]
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let mut world = EmptyWorld;
    let component = Component::start(
        graphs,
        0xa000_0101,
        Variables::new(),
        vec![Root::new(1, 42)],
        10,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert_eq!(
        component.active_camera_orbit(),
        Some(CameraOrbitSettings {
            ground_collision_lift: true,
            vertical_clearance: 0.5,
            offset: [0.0; 3],
        })
    );
}

#[test]
fn owner_transfer_emits_component_72_wire_update_and_retire_cascades_nested_pets() {
    const CREATOR: u32 = 0xa000_0101;
    const REPLACEMENT: u32 = 0xa000_0201;
    const MARKED: u64 = 0x0400_0000_0000_0cc1;
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "graphs": [],
        "entities": {
            format!("0x{MARKED:016X}"): {
                "name": "Synthetic pet",
                "weapons": [],
                "graphs": [],
                "components": ["STUPetComponent"]
            }
        }
    });
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    sim.set_script_graphs(
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap()),
        1,
    );
    let parent_pet = next_pet_wire_id();
    let child_pet = next_pet_wire_id();
    sim.spawn_room_pet_with_owner(
        CREATOR,
        0,
        parent_pet,
        MARKED,
        None,
        [1.0, 0.0, 0.0],
        0,
        None,
        None,
        10,
        None,
    );
    // Child pet spawned by `parent_pet`'s own VM (chained ownership).
    sim.spawn_room_pet_with_owner(
        parent_pet,
        0,
        child_pet,
        MARKED,
        None,
        [2.0, 0.0, 0.0],
        0,
        None,
        None,
        11,
        None,
    );
    let _ = sim.take_created();
    let _ = sim.take_scripted_health();

    sim.transfer_owner_pets_and_deployables(CREATOR, REPLACEMENT);
    let updates = sim.take_scripted_health();
    let comp72 = updates
        .iter()
        .find(|u| u.entity == parent_pet)
        .and_then(|u| match &u.operation {
            Some(Operation::Update(parts)) => parts.iter().find(|p| p.index == 72),
            _ => None,
        })
        .expect(
            "transfer must emit Component 72 wire update for pet whose effective owner changed",
        );
    assert_eq!(
        comp72.fields,
        vec![Some(ComponentValue::Entity(REPLACEMENT))]
    );

    // Retiring REPLACEMENT must transitively despawn both parent_pet and its nested child_pet.
    sim.retire_owner_pets_and_deployables(REPLACEMENT);
    assert!(sim.pet(parent_pet).is_none());
    assert!(sim.pet(child_pet).is_none());
}

#[test]
fn skin_override_flag_gates_deployable_skin_from_casc_components() {
    use crate::script_graph::EntityCreateComponents;
    const SKINNED_DEF: u64 = 0x0400_0000_0000_0cc1;
    const UNSKINNED_DEF: u64 = 0x0400_0000_0000_0cc2;
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "graphs": [],
        "entity_component_flags": {
            format!("0x{SKINNED_DEF:016X}"): EntityCreateComponents::BIT_SKIN_OVERRIDE,
            format!("0x{UNSKINNED_DEF:016X}"): EntityCreateComponents::BIT_PET
        }
    });
    let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    assert!(
        graphs
            .entity_create_components(SKINNED_DEF)
            .has_skin_override
    );
    assert!(
        !graphs
            .entity_create_components(UNSKINNED_DEF)
            .has_skin_override
    );
    assert_eq!(
        EntityCreateComponents::from_component_names(["STU_F6AAC17F"]),
        EntityCreateComponents::from_bits(EntityCreateComponents::BIT_SKIN_OVERRIDE)
    );
}

#[test]
fn spawn_room_pet_seeds_vitals_and_hud_variables_before_vm_start() {
    use orpheus_statescript::script_init::{HUD_HEALTH, HUD_MAX_HEALTH, OWNER_HEALTH};
    use orpheus_statescript::script_wire::Value;

    const PET_DEF: u64 = 0x0400_0000_0000_011A;
    const PET_ID: u32 = 0xC000_0001;
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "entities": {
            format!("0x{PET_DEF:016X}"): {
                "name": "Barrier pet",
                "weapons": [],
                "components": ["STUHealthComponent", "STUPetComponent", "STUStatescriptComponent"],
                "graphs": [{ "m_75408640": 7 }]
            }
        },
        "graphs": [{
            "index": 7,
            "header": {
                "m_nodesBitCount": 2,
                "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 1,
                "m_syncVarsBitCount": 1
            },
            "fields": {},
            "containers": {},
            "items": 1,
            "unknown_nodes": [],
            "states": [],
            "entries": [0],
            "remote": [null],
            "sync_vars": [],
            "nodes": [{
                "pos": 0, "uid": 0, "rid": 0, "remote": -1, "state": null,
                "client_only": 0, "server_only": 0,
                "class": "STUStatescriptEntry",
                "fields": {}
            }]
        }]
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_script_graphs(graphs, 0x0160_0000_0000_0001);
    room.spawn_room_pet(
        0xA000_0001,
        0,
        PET_ID,
        PET_DEF,
        None,
        [0.0; 3],
        0,
        Some(1600.0),
        None,
        10,
    );

    let pet = room.pet(PET_ID).expect("pet spawned");
    let snap = pet
        .component
        .as_ref()
        .and_then(|c| c.snapshot())
        .expect("pet snapshot");
    assert_eq!(
        snap.variables.get(&OWNER_HEALTH),
        Some(&Value::Float(1600.0))
    );
    assert_eq!(snap.variables.get(&HUD_HEALTH), Some(&Value::Float(1600.0)));
    assert_eq!(
        snap.variables.get(&HUD_MAX_HEALTH),
        Some(&Value::Float(1600.0))
    );

    if let Some(mut p) = room.pet_mut(PET_ID) {
        if let Some(v) = p.vitals.as_mut() {
            v.damage(
                400.0,
                crate::vitals::Death {
                    time: 0.0,
                    frame: 11,
                    killer: 0xA000_0002,
                },
            );
        }
    }
    room.advance_deployables(11);
    let pet = room.pet(PET_ID).expect("pet alive");
    let snap = pet
        .component
        .as_ref()
        .and_then(|c| c.snapshot())
        .expect("pet snapshot");
    assert_eq!(
        snap.variables.get(&OWNER_HEALTH),
        Some(&Value::Float(1200.0))
    );
    assert_eq!(snap.variables.get(&HUD_HEALTH), Some(&Value::Float(1200.0)));
}

#[test]
fn noncandidate_projectile_ownership_uses_authored_component72() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/projectile-owner-existence-v1.json"
    ))
    .unwrap();
    let graphs = Arc::new(GraphStore::from_json(fixture["bundle"].to_string().as_bytes()).unwrap());
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_script_graphs(graphs, 1);
    room.set_script_codecs(Arc::new(
        crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap(),
    ));
    room.enable_spatial_queries(
        false,
        Arc::new(crate::game_combat::tests::fixture_ground()),
        crate::game_combat::RoomSpatialNeeds::Queries,
    );
    let owner = fixture["owner"].as_u64().unwrap() as u32;
    let mut actors = std::collections::BTreeSet::new();
    for case in fixture["cases"].as_array().unwrap() {
        let definition =
            orpheus_runtime::format::parse_guid(case["definition"].as_str().unwrap()).unwrap();
        room.spawn_impact_deployable(
            owner,
            0,
            crate::game_projectiles::ImpactSpawn {
                definition,
                on_spawn_graph: None,
            },
            [0.0; 3],
            0,
            1,
        );
        let wire = room
            .iter_deployables()
            .filter(|(_, d)| d.definition == definition)
            .map(|(w, _)| w)
            .max()
            .unwrap();
        actors.insert(wire);
        let frame = room.capture_spatial_frame(1).unwrap().unwrap();
        assert!(frame.actor_alive(wire));
        assert!(
            !frame
                .candidates()
                .iter()
                .any(|candidate| candidate.entity == wire)
        );
        assert_eq!(
            frame.actor_owner(wire),
            None,
            "an unknown source has no captured primary possessor"
        );
        assert_eq!(
            frame.actor_creator(wire),
            Some(owner),
            "creator identity remains available independently of component72"
        );
        assert_eq!(
            frame.actor_variable(wire, 253),
            Some(crate::script_wire::Value::Float(10.0))
        );
    }
    assert_eq!(actors.len(), 2);
}

#[test]
fn persistent_projectile_owner_captures_primary_possessor_without_replacing_credit() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/persistent-projectile-owner-v1.json"
    ))
    .unwrap();
    let graphs = Arc::new(GraphStore::from_json(fixture["bundle"].to_string().as_bytes()).unwrap());
    for case in fixture["cases"].as_array().unwrap() {
        let bots = crate::game_combat::tests::fixture_bots();
        let known_creator = bots[0].entity;
        let creator = if case["known_creator"] == true {
            known_creator
        } else {
            0xa000_ffff
        };
        let controller = fixture["controller"].as_u64().unwrap() as u32;
        let mut room = RoomSimulation::new(bots).unwrap();
        room.set_script_graphs(Arc::clone(&graphs), 1);
        room.enable_spatial_queries(
            false,
            Arc::new(crate::game_combat::tests::fixture_ground()),
            crate::game_combat::RoomSpatialNeeds::Queries,
        );
        let mut frame = room.capture_spatial_frame(10).unwrap().unwrap();
        if case["controller"] == true {
            let sampled = Arc::make_mut(&mut frame);
            sampled
                .script_targets
                .get_mut(&known_creator)
                .unwrap()
                .controller = Some(controller);
            sampled.player_wires.insert(controller, known_creator);
        }
        room.spatial_mut().spatial_frame = Some((10, frame));
        let expected = match case["owner"].as_str().unwrap() {
            "controller" => Some(controller),
            "zero" => Some(0),
            "absent" => None,
            other => panic!("unknown owner case {other}"),
        };
        let definition =
            orpheus_runtime::format::parse_guid(case["definition"].as_str().unwrap()).unwrap();
        room.spawn_impact_deployable(
            creator,
            0,
            crate::game_projectiles::ImpactSpawn {
                definition,
                on_spawn_graph: None,
            },
            [0.0; 3],
            0,
            10,
        );
        let wire = room
            .iter_deployables()
            .filter(|(_, d)| d.definition == definition)
            .map(|(w, _)| w)
            .max()
            .unwrap();
        let dep = room.deployable(wire).unwrap();
        assert_eq!(
            dep.owner, creator,
            "damage credit keeps the physical creator"
        );
        assert_eq!(dep.pet_owner, expected, "{}", case["name"]);
        let published = room.capture_spatial_frame(11).unwrap().unwrap();
        assert_eq!(published.actor_owner(wire), expected);
        assert_eq!(published.actor_creator(wire), Some(creator));
        let read_owner = |update: EntityUpdate| {
            let Some(Operation::Create(create)) = update.operation else {
                panic!("Create");
            };
            create
                .components
                .iter()
                .find(|component| component.index == 72)
                .map(|component| component.fields.clone())
        };
        let expected_fields =
            expected.map(|owner| vec![Some(crate::world::ComponentValue::Entity(owner))]);
        assert_eq!(
            read_owner(
                room.deployable_creates()
                    .find(|update| update.entity == wire)
                    .unwrap()
            ),
            expected_fields
        );
        room.spatial_mut().spatial_frame = None;
        room.transfer_owner_pets_and_deployables(creator, creator + 0x1000);
        let dep = room.deployable(wire).unwrap();
        assert_eq!((dep.owner, dep.pet_owner), (creator + 0x1000, expected));
        assert_eq!(
            read_owner(
                room.initial_deployable_creates()
                    .find(|update| update.entity == wire)
                    .unwrap()
            ),
            expected_fields,
            "a late observer uses the captured raw owner after creator-body replacement"
        );
    }
}
