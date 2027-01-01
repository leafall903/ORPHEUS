use super::*;

#[test]
fn bob_is_not_classified_as_barrier_and_projectile_barrier_ray_uses_attacker_out_dmg() {
    use crate::room_script_world::components::ScriptTagsAndModsComponent;
    use crate::script_init::{CombatModEntry, Site};

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let bob_wire = next_pet_wire_id();
    room.spawn_room_pet(
        0xa000_0101,
        0,
        bob_wire,
        0x0400_0000_0000_2200,
        None,
        [50.0, 0.0, 0.0],
        0,
        Some(1200.0),
        None,
        1,
    );
    let bob_ent = *room.actors_index().pet_entities.get(&bob_wire).unwrap();
    room.world
        .get_mut::<RoomPet>(bob_ent)
        .unwrap()
        .ai_fire_cooldown = 0;

    let attacker_wire = 0xa000_0202u32;
    let barrier_wire = next_pet_wire_id();
    room.spawn_room_pet(
        0xa000_0101,
        0,
        barrier_wire,
        0x0400_0000_0000_26b0,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(1000.0),
        None,
        1,
    );
    let barrier_ent = *room.actors_index().pet_entities.get(&barrier_wire).unwrap();
    room.world.get_mut::<RoomPet>(barrier_ent).unwrap().receiver =
        Some(synthetic_barrier_receiver());

    // Damaging B.O.B. must NOT emit barrier defense events.
    let dealt =
        room.damage_barrier_or_deployable(bob_wire, true, 100.0, attacker_wire, 5, Duration::ZERO);
    assert!((dealt - 100.0).abs() < 1e-6);
    assert!(
        room.debug_defense_events().is_empty(),
        "B.O.B. must not be misclassified as a barrier"
    );

    // Attach +50% OUT_DMG modifier on attacker and verify intercept_barrier_ray scales damage.
    let attacker_ent = room.world.spawn_empty().id();
    let mut tags = ScriptTagsAndModsComponent::default();
    tags.combat_mods.insert(
        Site {
            entity: attacker_wire,
            instance: 1,
            graph: 1,
            node: Some(1),
        },
        CombatModEntry {
            stat: 0x0d80_0000_0000_0317,
            multiplicative: false,
            value: 0.5,
            cc_immune: false,
            critical_profile: None,
        },
    );
    room.world.entity_mut(attacker_ent).insert(tags);
    room.actors_index_mut()
        .by_wire
        .insert(attacker_wire, attacker_ent);
    room.actors_index_mut()
        .pet_entities
        .insert(attacker_wire, attacker_ent);

    let hit = room.intercept_barrier_ray(
        Some(1),
        false,
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        10.0,
        100.0,
        attacker_wire,
        10,
        Duration::from_millis(160),
    );
    assert!(hit.is_some());
    let remaining = room
        .pet(barrier_wire)
        .unwrap()
        .vitals
        .as_ref()
        .unwrap()
        .total();
    assert!(
        (remaining - 850.0).abs() < 1e-6,
        "100 * 1.5 boosted projectile must deal 150 to barrier, remaining={remaining}"
    );
}

#[test]
fn cleanse_clears_anti_heal_cc_dot_pull_and_hostile_auras_while_preserving_hack() {
    let bots = super::super::super::tests::fixture_bots();
    let wire = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let ent = *room.actors_index().by_wire.get(&wire).unwrap();

    room.world
        .entity_mut(ent)
        .insert(crate::game_combat::ActorStatusComponent {
            anti_heal_until: Some(200),
            sleep_until: Some(200),
            stunned_until: Some(200),
            rooted_until: Some(200),
            chill_stacks: 3,
            dot_ticks: 10,
            dot_per_tick: 5.0,
            dot_source: 0xa000_0202,
            hacked_until: Some(200),
            ..Default::default()
        });

    room.cleanse_actor_statuses(wire, 50);
    let status = room.actor_status(wire).unwrap();
    assert_eq!(status.anti_heal_until, None);
    assert_eq!(status.sleep_until, None);
    assert_eq!(status.stunned_until, None);
    assert_eq!(status.rooted_until, None);
    assert_eq!(status.chill_stacks, 0);
    assert_eq!(status.dot_ticks, 0);
    assert_eq!(status.dot_per_tick, 0.0);
    assert_eq!(
        status.hacked_until,
        Some(200),
        "cleanse must preserve Hack status per OW1 rules"
    );
}

#[test]
fn beam_armor_rule_applies_thirty_percent_reduction_on_armored_pet() {
    use crate::vitals::{ArmorRule, Death};

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let pet_wire = next_pet_wire_id();
    room.spawn_room_pet(
        0xa000_0101,
        0,
        pet_wire,
        0x0400_0000_0000_0111,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(100.0),
        None,
        1,
    );
    let pet_ent = *room.actors_index().pet_entities.get(&pet_wire).unwrap();
    room.world.get_mut::<RoomPet>(pet_ent).unwrap().vitals = Some(Vitals::new(100.0, 100.0, 0.0));

    let out = room
        .apply_health_with_armor(
            pet_wire,
            crate::game_combat::HealthEffect::Damage(100.0),
            Death {
                time: 0.2,
                frame: 12,
                killer: 0xa000_0202,
            },
            Duration::from_millis(200),
            None,
            ArmorRule::Beam,
        )
        .unwrap()
        .unwrap();
    assert!(
        (out.delta + 70.0).abs() < 1e-6,
        "Beam against armored pet must deal 70 (-30%), got {}",
        -out.delta
    );
}

#[test]
fn pet_script_projections_allows_non_remote_diagnostic_on_visual_graph() {
    use crate::script_init::{Component, EmptyWorld, MAX_INIT_WORK, Root};
    use crate::script_wire::Variables;

    const PET_DEF: u64 = 0x0400_0000_0000_0f55;
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "entities": {
            format!("0x{PET_DEF:016X}"): {
                "name": "Visual Pet",
                "weapons": [],
                "components": ["STUStatescriptComponent", "STUPetComponent", "STUContactSetComponent"],
                "graphs": []
            }
        },
        "graphs": [{
            "index": 1,
            "items": 3,
            "fields": {},
            "header": {
                "m_nodesBitCount": 2,
                "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 2,
                "m_syncVarsBitCount": 0
            },
            "entries": [0],
            "remote": [1],
            "states": [1, 2],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "nodes": [
                {
                    "pos": 0, "rid": 0, "uid": 1, "state": null, "remote": -1,
                    "server_only": 0, "client_only": 0,
                    "class": "STUStatescriptEntry",
                    "fields": {
                        "m_outPlug": { "$": "STUStatescriptOutputPlug", "links": [[1, "m_beginPlug"], [2, "m_beginPlug"]] }
                    }
                },
                {
                    "pos": 1, "rid": 1, "uid": 2, "state": 0, "remote": 0,
                    "server_only": 0, "client_only": 0,
                    "class": "STU_691BFA55",
                    "fields": {
                        "m_2BBEEAB8": 1,
                        "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] }
                    }
                },
                {
                    "pos": 2, "rid": 2, "uid": 3, "state": 1, "remote": -1,
                    "server_only": 0, "client_only": 0,
                    "class": "STU_96F1DBCF",
                    "fields": {
                        "m_2BBEEAB8": 1,
                        "m_entity": { "$": "STUConfigVarDynamic", "m_identifier": 40 }
                    }
                }
            ]
        }]
    });
    let graphs = Arc::new(
        crate::script_graph::GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap(),
    );
    let codecs = Arc::new(
        crate::script_codecs::CodecTable::from_json(
            r#"{"classes":{"691BFA55":{"name":"STU_691BFA55","codec":"counter2","stec":false,"status":"VERIFIED","layout":[{"op":"bits","f":"counter","n":2}]}}}"#,
        )
        .unwrap(),
    );
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_stock_bot_scripts(Arc::clone(&graphs), Arc::clone(&codecs), 1);

    let pet_wire = next_pet_wire_id();
    room.spawn_room_pet(
        0xa000_0101,
        0,
        pet_wire,
        PET_DEF,
        None,
        [0.0, 0.0, 0.0],
        0,
        None,
        None,
        10,
    );
    let component = Component::start(
        Arc::clone(&graphs),
        pet_wire,
        Variables::new(),
        vec![Root::new(1, 1)],
        10,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let snap = component.snapshot().unwrap();
    assert!(
        !snap.diagnostics.is_empty(),
        "test fixture should produce a non-remote diagnostic on node 2"
    );
    let pet_ent = *room.actors_index().pet_entities.get(&pet_wire).unwrap();
    room.world.get_mut::<RoomPet>(pet_ent).unwrap().component = Some(component);

    let projected: Vec<_> = room.pet_script_projections().collect();
    let pet_ref = room.world.get::<RoomPet>(pet_ent).unwrap();
    let snap_ref = pet_ref.component.as_ref().unwrap().snapshot().unwrap();
    assert_eq!(
        projected.len(),
        1,
        "visual pet graph with non-remote diagnostic must project; hidden={} control={} diags={:?} instances={:?}",
        pet_ref.hidden_by_script,
        pet_ref.control_mover.is_some(),
        snap_ref.diagnostics,
        snap_ref
            .instances
            .iter()
            .map(|(id, i)| (
                id,
                i.graph,
                i.states
                    .iter()
                    .map(|(r, s)| (r, s.active))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>()
    );
    let (proj, selected) = &projected[0];
    let selected = selected
        .as_deref()
        .expect("non-empty diagnostics must select non-blocked instances for scene_instances");
    let encoded = proj.encoder.scene_instances(proj.snapshot, selected, None);
    assert!(
        encoded.is_ok(),
        "SnapshotEncoder::scene_instances must succeed for visual pet graph: {encoded:?}"
    );
}

#[test]
fn stage_pet_create_for_collision_script_drops_create_pose_and_preserves_server_pos() {
    use crate::script_graph::GraphStore;
    use crate::script_init::{Component, EmptyWorld, MAX_INIT_WORK, Root};
    use crate::world::Operation;

    let pet_def = 0x0400_0000_0000_0f01_u64;
    let owner_wire = 0xa000_0101_u32;
    let pet_wire = 0xc008_0055_u32;
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "entities": {
            format!("0x{pet_def:016X}"): {
                "name": "Synthetic collision-exempt pet",
                "weapons": [],
                "graphs": [],
                "components": ["STUContactSetComponent", "STUStatescriptComponent"]
            }
        },
        "graphs": [{
            "index": 4001,
            "items": 2,
            "entries": [0],
            "remote": [1],
            "states": [1],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 2,
                "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 1,
                "m_syncVarsBitCount": 1
            },
            "nodes": [
                {
                    "pos": 0, "rid": 0, "uid": 1, "state": null, "remote": -1,
                    "server_only": 0, "client_only": 0,
                    "class": "STUStatescriptEntry",
                    "fields": {
                        "m_outPlug": { "$": "STUStatescriptOutputPlug", "links": [[1, "m_beginPlug"]] }
                    }
                },
                {
                    "pos": 1, "rid": 1, "uid": 2, "state": 0, "remote": 0,
                    "server_only": 0, "client_only": 0,
                    "class": "STU_316CFEF2",
                    "fields": {
                        "m_2BBEEAB8": 1,
                        "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] },
                        "m_BC5E91CF": [
                            { "$": "STU_56DEE1BB", "m_A9561CA0": 23, "m_9B7A63EA": { "$": "STUConfigVarInt", "m_value": 0 } }
                        ]
                    }
                }
            ]
        }]
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_script_graphs(Arc::clone(&graphs), 1);
    let server_pos = [10.0, 1.0, 20.0];
    room.spawn_room_pet(
        owner_wire, 0, pet_wire, pet_def, None, server_pos, 0, None, None, 10,
    );
    let component = Component::start(
        Arc::clone(&graphs),
        pet_wire,
        crate::script_wire::Variables::new(),
        vec![Root::new(1, 4001)],
        10,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let pet_ent = *room.actors_index().pet_entities.get(&pet_wire).unwrap();
    room.world.get_mut::<RoomPet>(pet_ent).unwrap().component = Some(component);

    room.stage_pet_create_for_collision_script(pet_wire);

    let snap_dbg = room
        .world
        .get::<RoomPet>(pet_ent)
        .unwrap()
        .component
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap();
    assert!(
        room.pet_staged_reveal_frame(pet_wire).is_some(),
        "expected staged pet; instances={:?} diags={:?} body={:?}",
        snap_dbg
            .instances
            .iter()
            .map(|(k, v)| (
                k,
                v.graph,
                v.states
                    .iter()
                    .map(|(r, s)| (r, s.active))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>(),
        snap_dbg.diagnostics,
        graphs.entity_body(pet_def).map(|b| &b.components),
    );
    assert_eq!(
        room.world.get::<RoomPet>(pet_ent).unwrap().position,
        server_pos,
        "server pet position must stay at its true world coordinate"
    );
    let created = room.take_created();
    let create_update = created.iter().find(|u| u.entity == pet_wire).unwrap();
    let Some(Operation::Create(create)) = &create_update.operation else {
        panic!("expected Create operation");
    };
    assert_eq!(
        create.position[1],
        (server_pos[1] - super::super::super::projectile_controllers::STAGED_SCRIPT_POSE_DROP_Y)
            as f32
    );
    let mv = room
        .published_pet_movements()
        .find(|u| u.entity == pet_wire)
        .expect("staged pet must publish its true pose for delivery after SceneScript ACK");
    assert_eq!(mv.movement.unwrap().position, server_pos);
}
