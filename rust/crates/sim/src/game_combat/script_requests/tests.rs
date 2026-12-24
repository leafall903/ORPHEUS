use std::{collections::HashMap, sync::Arc};

use super::*;
use crate::game_combat::tests::fixture_ground;

#[test]
fn room_cues_reach_only_selected_live_player_generations() {
    use crate::{
        contact_world::ContactWorld, game_combat::tests::fixture_bots, mover::Mover,
        mover_settings::MoverSettings, script_graph::RoomSpatialNeeds,
    };

    let bots = fixture_bots();
    let speaker = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let first = BodyId {
        entity: 30,
        generation: 1,
    };
    let second = BodyId {
        entity: 31,
        generation: 1,
    };
    let outsider = BodyId {
        entity: 32,
        generation: 1,
    };
    let spawn = |room: &mut RoomSimulation, id, owner, slot| {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(Vec::new()).unwrap()),
            [1.0, 0.0, 0.0],
            0,
            8,
        )
        .unwrap();
        room.spawn_player_body(PlayerBodyState::new(
            id, owner, slot, 1, 1, mover, None, 1, None,
        ))
        .unwrap();
    };
    spawn(&mut room, first, 2, 0);
    spawn(&mut room, second, 3, 1);
    spawn(&mut room, outsider, 4, 2);
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    room.prepare_spatial_frame(1).unwrap();

    let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
    let source = frame.script_targets[&speaker].entity;
    let sender = SampledBody {
        wire: speaker,
        entity: source,
    };
    let cue = RoomCue {
        stimulus: 41,
        line: 42,
        speaker: RoomCueSpeaker::Actor,
    };
    let mode_cue = RoomCue {
        speaker: RoomCueSpeaker::Mode,
        ..cue
    };
    let mut outbox = RoomScriptRequests::default();
    assert!(outbox.queue_cue(
        frame,
        speaker,
        &[first.entity, speaker, second.entity, first.entity],
        cue
    ));
    assert!(outbox.queue_cue(frame, speaker, &[second.entity], cue));
    assert!(outbox.queue_cue(frame, speaker, &[first.entity], mode_cue));
    assert!(outbox.queue_cue(frame, speaker, &[], cue));
    let [
        valid,
        expires_after_settlement,
        expires_before_settlement,
        mode,
    ]: [RoomScriptRequest; 4] = outbox.take().try_into().ok().unwrap();
    assert_eq!(valid.wire, first.entity);
    assert_eq!(expires_after_settlement.wire, second.entity);

    for request in [valid, expires_after_settlement, mode] {
        room.settle_script_request(request, sender, 1, Duration::ZERO)
            .unwrap();
    }
    assert!(room.retire_player_body(second));
    spawn(
        &mut room,
        BodyId {
            generation: 2,
            ..second
        },
        3,
        1,
    );
    room.settle_script_request(expires_before_settlement, sender, 1, Duration::ZERO)
        .unwrap();
    assert_eq!(
        room.take_player_cues(),
        [
            PlayerRoomCue {
                owner: 2,
                listener: first,
                source: sender.identity(),
                notice: CombatNotice::Voice {
                    anchor: speaker,
                    speaker,
                    listener: first.entity,
                    stimulus: 41,
                    line: 42,
                },
            },
            PlayerRoomCue {
                owner: 2,
                listener: first,
                source: sender.identity(),
                notice: CombatNotice::Voice {
                    anchor: GAME_MODE_ENTITY,
                    speaker: GAME_MODE_ENTITY,
                    listener: first.entity,
                    stimulus: 41,
                    line: 42,
                },
            }
        ]
    );
    assert!(room.take_player_cues().is_empty());

    room.prepare_spatial_frame(2).unwrap();
    let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
    assert!(outbox.queue_cue(frame, outsider.entity, &[first.entity], mode_cue));
    let request = outbox.take().pop().unwrap();
    let outsider_sender = room.sample_health_body(outsider.entity).unwrap();
    room.settle_script_request(request, outsider_sender, 2, Duration::ZERO)
        .unwrap();
    assert!(room.retire_player_body(outsider));
    spawn(
        &mut room,
        BodyId {
            generation: 2,
            ..outsider
        },
        4,
        2,
    );
    assert!(room.take_player_cues().is_empty());
}

pub(in crate::game_combat) fn request_frame(bodies: &[(u32, bool, bool)]) -> RoomSpatialFrame {
    let mut world = bevy_ecs::world::World::new();
    let mut target = |candidate_index, health, messages| RoomScriptTarget {
        pet_owner: None,
        creator_body: None,
        entity: world.spawn_empty().id(),
        hero: 0,
        model: None,
        controller: None,
        candidate_index: Some(candidate_index),
        position: [0.0; 3],
        angles: [0; 2],
        velocity: [0.0; 3],
        eye_position: None,
        filter_flags: None,
        script_state: Default::default(),
        health,
        health_snapshot: None,
        messages,
        cue_listener: health,
        voice: None,
    };
    RoomSpatialFrame {
        candidates: bodies
            .iter()
            .map(|&(entity, _, _)| crate::script_expr::SpatialCandidate {
                entity,
                position: [0.0; 3],
                team: None,
            })
            .collect(),
        actor_capsules: None,
        entity_facts: None,
        dead_bodies: HashMap::new(),
        dead_voice: HashMap::new(),
        script_targets: bodies
            .iter()
            .enumerate()
            .map(|(index, &(wire, health, messages))| (wire, target(index, health, messages)))
            .collect(),
        player_wires: HashMap::new(),
        placement_bodies: HashMap::new(),
        persistent_messages: Vec::new(),
        ground: Arc::new(fixture_ground()),
        breakables: None,
        sight_breakables: None,
        sight_receivers: Vec::new(),
        actor_voice: None,
        map_guid: None,
        retired: Arc::default(),
        captured_tick: 0,
        debug_rays: Arc::default(),
    }
}

#[test]
fn play_on_pending_pet_is_bounded_and_keeps_queue_order() {
    use crate::script_init::{PlayScript, Site};
    #[derive(serde::Deserialize)]
    struct Case {
        owner: u32,
        other: u32,
        pending_pet: u32,
        unrelated_target: u32,
        definition: u64,
        graph: u32,
    }
    let case: Case = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pending-pet-script-v1.json"
    ))
    .unwrap();
    let frame = request_frame(&[(case.owner, true, true), (case.other, true, true)]);
    let site = Site {
        entity: case.owner,
        instance: 1,
        graph: case.graph,
        node: None,
    };
    let play = || PlayScript {
        graph: case.graph,
        source: case.owner,
        policy: 0,
        overrides: vec![],
        parameters: vec![],
        auto_retire: false,
    };
    let mut outbox = RoomScriptRequests::default();
    assert!(!outbox.queue_play_script(&frame, site, case.pending_pet, play()));
    assert!(outbox.queue_spawn_pet(
        &frame,
        case.owner,
        case.pending_pet,
        None,
        case.definition,
        None,
        [0.0; 3],
        0,
        None,
        None,
        None,
    ));
    assert!(!outbox.queue_play_script(&frame, site, case.unrelated_target, play()));
    assert!(outbox.queue_play_script(&frame, site, case.pending_pet, play()));
    assert_eq!(outbox.work_len(), 2);
    assert!(outbox.queue_health(&frame, case.other, -1.0));
    assert!(!outbox.queue_play_script(&frame, site, case.pending_pet, play()));
    for _ in 0..MAX_BODY_SCRIPT_REQUESTS - 3 {
        assert!(outbox.queue_health(&frame, case.other, -1.0));
    }
    assert!(!outbox.queue_health(&frame, case.other, -1.0));
    assert_eq!(outbox.work_len(), MAX_BODY_SCRIPT_REQUESTS);
}

#[test]
fn invalid_batches_leave_mixed_outbox_work_and_capacity_intact() {
    let frame = request_frame(&[(1, true, false), (2, true, false), (3, false, true)]);
    let mut outbox = RoomScriptRequests::default();
    let message = RoomMessage {
        id: 71,
        parameters: Default::default(),
    };
    assert!(outbox.queue_message(&frame, 3, message));

    for invalid in [(0, -2.0), (3, -2.0), (2, f64::NAN), (2, 0.0), (1, 2.0)] {
        assert!(!outbox.queue_health_changes(&frame, &[(1, -1.0), invalid]));
        assert_eq!(outbox.0.len(), 1);
    }
    for _ in 0..MAX_BODY_SCRIPT_REQUESTS - 2 {
        assert!(outbox.queue_health(&frame, 1, -1.0));
    }
    assert!(!outbox.queue_health_changes(&frame, &[(1, -1.0), (2, 2.0)]));
    assert_eq!(outbox.0.len(), MAX_BODY_SCRIPT_REQUESTS - 1);
    assert!(outbox.queue_health_changes(&frame, &[(2, 2.0)]));
    assert!(outbox.queue_health_changes(&frame, &[]));
    assert!(!outbox.queue_cue(
        &frame,
        3,
        &[2],
        RoomCue {
            stimulus: 9,
            line: 10,
            speaker: RoomCueSpeaker::Actor,
        }
    ));

    let queued = outbox.take();
    assert_eq!(queued.len(), MAX_BODY_SCRIPT_REQUESTS);
    assert!(matches!(queued[0].effect, ScriptEffect::Message(_)));
    assert_eq!(queued.last().unwrap().wire, 2);
}

#[test]
fn room_script_broadcast_is_ordered_and_atomic_at_capacity() {
    #[derive(serde::Deserialize)]
    struct Case {
        sender: u32,
        message_id: u64,
        message_receivers: Vec<u32>,
        cue_only_listener: u32,
        expected_recipients: Vec<u32>,
    }
    let case: Case = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-room-broadcast-v1.json"
    ))
    .unwrap();
    let mut bodies: Vec<_> = case
        .message_receivers
        .iter()
        .map(|&wire| (wire, false, true))
        .collect();
    bodies.push((case.cue_only_listener, true, false));
    let message = RoomMessage {
        id: case.message_id,
        parameters: Default::default(),
    };
    let needed = case.expected_recipients.len();
    let first = request_frame(&bodies);
    bodies.reverse();
    for frame in [first, request_frame(&bodies)] {
        for available in [needed - 1, needed] {
            let mut outbox = RoomScriptRequests::default();
            let queued = MAX_BODY_SCRIPT_REQUESTS - available;
            for _ in 0..queued {
                assert!(outbox.queue_health(&frame, case.cue_only_listener, -1.0));
            }
            let accepted = outbox.queue_broadcast_others(&frame, case.sender, message.clone());
            assert_eq!(accepted, available == needed);
            let requests = outbox.take();
            assert!(requests[..queued].iter().all(|request| {
                request.wire == case.cue_only_listener
                    && matches!(request.effect, ScriptEffect::Health(..))
            }));
            let delivered: Vec<_> = requests[queued..]
                .iter()
                .map(|request| {
                    assert!(matches!(&request.effect, ScriptEffect::Message(m) if m == &message));
                    assert_eq!(request.entity, frame.script_targets[&request.wire].entity);
                    request.wire
                })
                .collect();
            if accepted {
                assert_eq!(delivered, case.expected_recipients);
            } else {
                assert!(delivered.is_empty());
            }
        }
    }
}

#[test]
fn room_script_broadcast_without_receivers_uses_no_capacity() {
    let frame = request_frame(&[(1, false, true), (2, true, false)]);
    let mut outbox = RoomScriptRequests::default();
    for _ in 0..MAX_BODY_SCRIPT_REQUESTS {
        assert!(outbox.queue_health(&frame, 2, -1.0));
    }
    let message = RoomMessage {
        id: 0,
        parameters: Default::default(),
    };
    assert!(!outbox.queue_broadcast_others(&frame, 1, message.clone()));
    assert!(outbox.queue_broadcast_others(&frame, 1, RoomMessage { id: 5, ..message }));
    assert_eq!(outbox.take().len(), MAX_BODY_SCRIPT_REQUESTS);
}

#[test]
fn captured_flight_modifiers_reach_authored_health_with_tags_and_combat_source() {
    use crate::game_hitscan::{RayAmplification, RayModifier, SurfaceCrossing};
    use crate::script_init::HitTags;

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/projectile-authored-amplification-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let source = input["source"].as_u64().unwrap() as u32;
    let reflected = input["reflector"].as_u64().unwrap() as u32;
    let target = input["target"].as_u64().unwrap() as u32;
    let guid = |field: &str| crate::script_graph::asset_guid(&input[field]).unwrap();
    let tag = |value: u64| {
        let mut tags = HitTags::EMPTY;
        assert!(tags.push(value));
        tags
    };
    let required = guid("required");
    let excluded = guid("excluded");
    let added = guid("added");
    let loadout = guid("loadout");
    let mut context = RayAmplification::default();
    context.cross(SurfaceCrossing {
        distance: 2.0,
        receiver: input["receiver"].as_u64().unwrap() as u32,
        modifiers: [0x0d80_0000_0000_0317, 0x0d80_0000_0000_0319]
            .into_iter()
            .map(|stat| RayModifier {
                stat,
                multiplicative: false,
                value: input["additive_modifier"].as_f64().unwrap(),
                required: tag(required),
                excluded: tag(excluded),
                added: tag(added),
                source: Some(source),
            })
            .collect(),
    });
    let context = Arc::new(context);
    for case in fixture["cases"].as_array().unwrap() {
        let kind = case["kind"].as_str().unwrap();
        let amount = case["amount"].as_f64().unwrap();
        let mut tags = if kind == "missing_required" {
            HitTags::EMPTY
        } else {
            tag(required)
        };
        if kind == "excluded" {
            assert!(tags.push(excluded));
        }
        let effect = if kind == "contact" {
            ScriptEffect::Contact {
                source_frame: 91,
                instigator: None,
                damage: amount,
                loadout: Some(loadout),
                tags,
                impulse: Some([0.0, 3.0, 0.0]),
            }
        } else {
            ScriptEffect::Health(HealthEffect::Heal(amount), tags, None)
        };
        let original = SampledBody {
            wire: source,
            entity: Entity::from_raw(2),
        };
        let reflector = SampledBody {
            wire: reflected,
            entity: Entity::from_raw(3),
        };
        let request = RoomScriptRequest {
            wire: target,
            entity: Entity::from_raw(4),
            instigator: Some(original),
            message_sender: Some(original),
            effect,
            projectile_amplification: None,
        };
        let mut outbox = RoomScriptRequests(vec![request]);
        outbox.capture_last_projectile_context(Some(Arc::clone(&context)), Some(reflector));
        let mut request = outbox.0.pop().unwrap();
        assert_eq!(request.instigator.unwrap().wire, reflected);
        assert_eq!(request.instigator.unwrap().entity, reflector.entity);
        assert_eq!(
            request.message_sender.unwrap().wire,
            source,
            "transport sender must stay authored"
        );
        let boosts = request.apply_projectile_amplification();
        let expected = case["expected"].as_f64().unwrap();
        let (actual, tags) = match request.effect {
            ScriptEffect::Contact {
                source_frame,
                damage,
                loadout: actual_loadout,
                tags,
                impulse,
                ..
            } => {
                assert_eq!(source_frame, 91);
                assert_eq!(actual_loadout, Some(loadout));
                assert_eq!(impulse, Some([0.0, 3.0, 0.0]));
                (damage, tags)
            }
            ScriptEffect::Health(HealthEffect::Heal(amount), tags, _) => (amount, tags),
            _ => panic!("authored effect kind changed"),
        };
        assert_eq!(actual, expected, "{kind}");
        let expected_sources = if expected > amount {
            vec![source]
        } else {
            vec![]
        };
        assert_eq!(boosts.as_slice(), expected_sources.as_slice());
        assert_eq!(tags.as_slice().contains(&added), expected > amount);
        assert!(
            request.projectile_amplification.is_none(),
            "captured context is consumed exactly once"
        );
    }
}

#[test]
fn dead_and_retired_bodies_answer_foreign_variable_reads() {
    use crate::script_entity_state::EntityScriptState;
    use crate::script_wire::{Value, Variables};
    let case: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/dead-body-foreign-variable-v1.json"
    ))
    .unwrap();
    let id = case["variable"].as_u64().unwrap() as u32;
    let running = |value: Option<bool>| {
        let mut variables = Variables::new();
        if let Some(value) = value {
            variables.insert(id, Value::Bool(value));
        }
        EntityScriptState::Running(Arc::new(variables))
    };
    for (index, case) in case["cases"].as_array().unwrap().iter().enumerate() {
        let wire = 0xc000_1000 + index as u32;
        let value = case["value"].as_bool();
        let mut frame = request_frame(&[]);
        match case["state"].as_str().unwrap() {
            "alive" => {
                frame = request_frame(&[(wire, true, true)]);
                frame.script_targets.get_mut(&wire).unwrap().script_state = running(value);
            }
            state @ ("dead" | "dead-unavailable") => {
                frame.dead_bodies.insert(
                    wire,
                    super::super::DeadCombatBody {
                        position: [0.0; 3],
                        filter_flags: None,
                        script_state: if state == "dead" {
                            running(value)
                        } else {
                            EntityScriptState::Unavailable
                        },
                    },
                );
            }
            "retired" => frame.retired = Arc::new([wire].into()),
            "unknown" => {}
            other => panic!("unknown state {other}"),
        }
        let expected = match &case["expected"] {
            serde_json::Value::Bool(value) => Some(Value::Bool(*value)),
            serde_json::Value::Null => Some(Value::Null),
            _ => None,
        };
        assert_eq!(frame.actor_variable(wire, id), expected, "{}", case["name"]);
    }
}

#[test]
fn pending_spawn_pet_and_play_work_without_spatial_frame() {
    let mut outbox = RoomScriptRequests::default();
    let owner_wire = 0xa000_0101;
    let pet_id = 0xc008_0000;
    let pet_def = 0x0400_0000_0000_2284;
    assert!(outbox.queue_spawn_pet_for_owner(
        None,
        owner_wire,
        pet_id,
        Some(owner_wire),
        pet_def,
        None,
        [1.0, 2.0, 3.0],
        0,
        Some(250.0),
        None,
        None,
    ));
    let caller = crate::script_init::Site {
        entity: owner_wire,
        instance: 1,
        graph: 0x0ee3,
        node: None,
    };
    assert!(outbox.queue_pending_pet_play(
        caller,
        pet_id,
        crate::script_init::PlayScript {
            policy: 0,
            overrides: Vec::new(),
            graph: 0x0ee4,
            source: owner_wire,
            parameters: Vec::new(),
            auto_retire: false,
        },
    ));
    let requests = outbox.take();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].entity, Entity::PLACEHOLDER);
    assert_eq!(requests[0].wire, owner_wire);
    match &requests[0].effect {
        ScriptEffect::SpawnPet { pending_plays, .. } => {
            assert_eq!(pending_plays.len(), 1);
            assert_eq!(pending_plays[0].2, Entity::PLACEHOLDER);
        }
        _ => panic!("expected SpawnPet"),
    }
}
