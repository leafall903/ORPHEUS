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
        knockback_scales: HashMap::new(),
        placement_bodies: HashMap::new(),
        persistent_messages: Vec::new(),
        ground: Arc::new(fixture_ground()),
        breakables: None,
        sight_breakables: None,
        sight_receivers: Vec::new(),
        actor_voice: None,
        map_guid: None,
        tagged_placements: None,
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
                        controller: None,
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

#[test]
fn pending_pet_play_attaches_across_intervening_assign_team() {
    let mut outbox = RoomScriptRequests::default();
    let owner_wire = 0xa000_0101;
    let pet_id = 0xc008_0001;
    let pet_def = 0x0400_0000_0000_0932;
    assert!(outbox.queue_spawn_pet_for_owner(
        None,
        owner_wire,
        pet_id,
        Some(owner_wire),
        pet_def,
        None,
        [1.0, 2.0, 3.0],
        0,
        None,
        None,
        None,
    ));
    outbox.0.push(RoomScriptRequest {
        entity: Entity::PLACEHOLDER,
        wire: owner_wire,
        instigator: None,
        message_sender: None,
        effect: ScriptEffect::AssignTeam {
            entity: pet_id,
            team: -1,
        },
        projectile_amplification: None,
    });
    let caller = crate::script_init::Site {
        entity: owner_wire,
        instance: 1,
        graph: 1570,
        node: Some(138),
    };
    assert!(outbox.queue_pending_pet_play(
        caller,
        pet_id,
        crate::script_init::PlayScript {
            policy: 0,
            overrides: Vec::new(),
            graph: 1590,
            source: owner_wire,
            parameters: Vec::new(),
            auto_retire: false,
        },
    ));
    let requests = outbox.take();
    assert_eq!(requests.len(), 2);
    match &requests[0].effect {
        ScriptEffect::SpawnPet { pending_plays, .. } => {
            assert_eq!(pending_plays.len(), 1);
            assert_eq!(pending_plays[0].1.graph, 1590);
        }
        _ => panic!("expected SpawnPet"),
    }
}

#[test]
fn view_ultvo_01_room_audience_routing_standard_and_self_friendly() {
    use crate::{
        actor_voice::ActorVoiceCatalog, contact_world::ContactWorld, mover::Mover,
        mover_settings::MoverSettings, script_graph::RoomSpatialNeeds,
    };

    let hero = 0x02e0_0000_0000_0029_u64;
    let friendly_crit = 0x0d80_0000_0000_9001_u64;
    let hostile_crit = 0x0d80_0000_0000_9002_u64;
    let stim = 0x0ee0_0000_0000_0101_u64;
    let line_friendly = 0x0760_0000_0001_0001_u64;
    let line_hostile = 0x0760_0000_0001_0002_u64;
    let catalog: Arc<ActorVoiceCatalog> = Arc::new(
        serde_json::from_value(serde_json::json!({
            "criteria": {
                "0x0D80000000009001": ["0x0EE0000000000101"],
                "0x0D80000000009002": ["0x0EE0000000000101"]
            },
            "heroes": { "0x02E0000000000029": "0x07A0000000000054" },
            "sets": {
                "0x07A0000000000054": {
                    "0x0EE0000000000101": ["0x0760000000000001"]
                }
            }
        }))
        .unwrap(),
    );

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let spawn = |room: &mut RoomSimulation, entity, owner, slot, team| {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(Vec::new()).unwrap()),
            [0.0, 0.0, 0.0],
            0,
            8,
        )
        .unwrap();
        let id = BodyId {
            entity,
            generation: 1,
        };
        let mut body = PlayerBodyState::new(id, owner, slot, team, hero, mover, None, 1, None);
        body.set_test_halted_vitals(crate::vitals::Vitals::new(200.0, 0.0, 0.0));
        room.spawn_player_body(body).unwrap();
        id
    };
    let caster = spawn(&mut room, 40, 1, 0, 0);
    let ally = spawn(&mut room, 41, 2, 1, 0);
    let enemy = spawn(&mut room, 42, 3, 2, 1);
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    room.enable_actor_voice(catalog);
    room.prepare_spatial_frame(1).unwrap();

    let frame = room.spatial().spatial_frame.as_ref().unwrap().1.clone();
    let sender = room.sample_health_body(caster.entity).unwrap();

    // Standard ult: [caster, enemy] receive hostile line, [ally] receives friendly line.
    let mut outbox = RoomScriptRequests::default();
    let (_, hostile_listeners) = frame
        .actor_voice_request_with_audience(
            caster.entity,
            ActorVoiceQuery::Criterion(hostile_crit),
            None,
            Some(&[caster.entity, enemy.entity]),
            &mut |_| 0,
        )
        .unwrap();
    assert_eq!(hostile_listeners, [caster.entity, enemy.entity]);
    assert!(outbox.queue_cue(
        &frame,
        caster.entity,
        &hostile_listeners,
        RoomCue {
            stimulus: stim,
            line: line_hostile,
            speaker: RoomCueSpeaker::Actor,
        },
    ));
    let (_, friendly_listeners) = frame
        .actor_voice_request_with_audience(
            caster.entity,
            ActorVoiceQuery::Criterion(friendly_crit),
            None,
            Some(&[ally.entity]),
            &mut |_| 0,
        )
        .unwrap();
    assert_eq!(friendly_listeners, [ally.entity]);
    assert!(outbox.queue_cue(
        &frame,
        caster.entity,
        &friendly_listeners,
        RoomCue {
            stimulus: stim,
            line: line_friendly,
            speaker: RoomCueSpeaker::Actor,
        },
    ));
    for req in outbox.take() {
        room.settle_script_request(req, sender, 1, Duration::ZERO)
            .unwrap();
    }
    let cues = room.take_player_cues();
    assert_eq!(cues.len(), 3);
    for cue in &cues {
        if let CombatNotice::Voice { listener, line, .. } = cue.notice {
            let expected = if listener == ally.entity {
                line_friendly
            } else {
                line_hostile
            };
            assert_eq!(line, expected, "wrong line for listener {listener}");
        } else {
            panic!("expected voice notice");
        }
    }

    // Self-hears-friendly exception: [caster, ally] receive friendly line, [enemy] receives hostile.
    let (_, sf_listeners) = frame
        .actor_voice_request_with_audience(
            caster.entity,
            ActorVoiceQuery::Criterion(friendly_crit),
            None,
            Some(&[caster.entity, ally.entity]),
            &mut |_| 0,
        )
        .unwrap();
    assert_eq!(sf_listeners, [caster.entity, ally.entity]);
    assert!(outbox.queue_cue(
        &frame,
        caster.entity,
        &sf_listeners,
        RoomCue {
            stimulus: stim,
            line: line_friendly,
            speaker: RoomCueSpeaker::Actor,
        },
    ));
    assert!(outbox.queue_cue(
        &frame,
        caster.entity,
        &[enemy.entity],
        RoomCue {
            stimulus: stim,
            line: line_hostile,
            speaker: RoomCueSpeaker::Actor,
        },
    ));
    for req in outbox.take() {
        room.settle_script_request(req, sender, 2, Duration::ZERO)
            .unwrap();
    }
    let cues = room.take_player_cues();
    assert_eq!(cues.len(), 3);
    for cue in &cues {
        if let CombatNotice::Voice { listener, line, .. } = cue.notice {
            let expected = if listener == enemy.entity {
                line_hostile
            } else {
                line_friendly
            };
            assert_eq!(line, expected, "wrong self-friendly line for {listener}");
        } else {
            panic!("expected voice notice");
        }
    }
}

#[test]
fn vo_fall_01_boundary_death_emits_scream_to_victim_and_attacker_with_env_credit() {
    use crate::{
        actor_voice::{ActorVoiceCatalog, STIMULUS_FALL_SCREAM},
        contact_world::ContactWorld,
        mover::Mover,
        mover_settings::MoverSettings,
        script_graph::RoomSpatialNeeds,
        vitals::Death,
    };

    let hero = 0x02e0_0000_0000_0029_u64;
    let fall_line = 0x0760_0000_0000_3001_u64;
    let catalog: Arc<ActorVoiceCatalog> = Arc::new(
        serde_json::from_value(serde_json::json!({
            "criteria": {},
            "heroes": { "0x02E0000000000029": "0x07A0000000000054" },
            "sets": {
                "0x07A0000000000054": {
                    format!("0x{:016X}", STIMULUS_FALL_SCREAM): ["0x0760000000003001"]
                }
            }
        }))
        .unwrap(),
    );
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let spawn = |room: &mut RoomSimulation, entity, owner, slot, team| {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(Vec::new()).unwrap()),
            [0.0, 0.0, 0.0],
            0,
            8,
        )
        .unwrap();
        let id = BodyId {
            entity,
            generation: 1,
        };
        let mut body = PlayerBodyState::new(id, owner, slot, team, hero, mover, None, 1, None);
        body.set_test_halted_vitals(crate::vitals::Vitals::new(200.0, 0.0, 0.0));
        room.spawn_player_body(body).unwrap();
        id
    };
    let attacker = spawn(&mut room, 50, 1, 0, 0);
    let victim = spawn(&mut room, 51, 2, 1, 1);
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    room.enable_actor_voice(catalog);
    room.record_recent_attacker(attacker.entity, victim.entity, 100);

    let killer = room
        .recent_attacker_for_environmental_kill(victim.entity, 120)
        .unwrap();
    assert_eq!(killer, attacker.entity);

    let outcome = room
        .apply_boundary_death(
            victim.entity,
            Death {
                time: 2.0,
                frame: 120,
                killer,
            },
            Duration::from_secs(2),
        )
        .unwrap()
        .unwrap();
    assert!(outcome.killed);

    let cues = room.take_player_cues();
    let fall_listeners: Vec<u32> = cues
        .iter()
        .filter_map(|c| match c.notice {
            CombatNotice::Voice {
                speaker,
                listener,
                stimulus,
                line,
                ..
            } if speaker == victim.entity
                && stimulus == STIMULUS_FALL_SCREAM
                && line == fall_line =>
            {
                Some(listener)
            }
            _ => None,
        })
        .collect();
    assert!(
        fall_listeners.contains(&victim.entity),
        "dying victim must hear own fall scream, got {fall_listeners:?}"
    );
    assert!(
        fall_listeners.contains(&attacker.entity),
        "attacker must hear victim fall scream, got {fall_listeners:?}"
    );
    let deaths = room.take_player_deaths();
    assert_eq!(deaths.len(), 1);
    assert_eq!(deaths[0].body, victim);
    assert_eq!(deaths[0].source, attacker.entity);
    assert!(deaths[0].killed_by);
}

#[test]
fn vo_bot_01_dead_bot_emits_single_death_voice_no_post_death_spam() {
    use crate::{
        combat_voice::CombatVoiceCatalog, contact_world::ContactWorld,
        game_combat::tests::fixture_bots, mover::Mover, mover_settings::MoverSettings,
        script_graph::RoomSpatialNeeds, vitals::Death,
    };

    let bots = fixture_bots();
    let bot_wire = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        8,
    )
    .unwrap();
    let attacker = BodyId {
        entity: 60,
        generation: 1,
    };
    room.spawn_player_body(PlayerBodyState::new(
        attacker, 1, 0, 0, 1, mover, None, 1, None,
    ))
    .unwrap();
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    room.set_combat_voice(Arc::new(
        CombatVoiceCatalog::from_json(
            r#"{
                "hurt_cooldown_ticks": 30,
                "hurt": {
                    "minor": { "stimulus": "0x0EE0000000000003", "lines": ["0x0760000000000006"] },
                    "bot_death": { "stimulus": "0x0EE0000000000001", "lines": ["0x076000000000819E"] }
                }
            }"#,
        )
        .unwrap(),
    ));

    let death = Death {
        time: 1.0,
        frame: 60,
        killer: attacker.entity,
    };
    let kill = room
        .apply_health(
            bot_wire,
            HealthEffect::Damage(10_000.0),
            death,
            Duration::from_secs(1),
            None,
        )
        .unwrap()
        .unwrap();
    assert!(kill.killed);
    // Subsequent hit on already-dead bot must not emit extra death voice cues.
    let after = room
        .apply_health(
            bot_wire,
            HealthEffect::Damage(50.0),
            Death { frame: 65, ..death },
            Duration::from_secs(1),
            None,
        )
        .unwrap()
        .unwrap();
    assert_eq!(after.delta, 0.0);
    assert!(!after.killed);

    let death_cues: Vec<_> = room
        .take_player_cues()
        .into_iter()
        .filter(|c| {
            matches!(
                c.notice,
                CombatNotice::Voice {
                    speaker,
                    stimulus: 0x0ee0_0000_0000_0001,
                    line: 0x0760_0000_0000_819e,
                    ..
                } if speaker == bot_wire
            )
        })
        .collect();
    assert_eq!(death_cues.len(), 1, "bot death must emit exactly 1 cue");
}
