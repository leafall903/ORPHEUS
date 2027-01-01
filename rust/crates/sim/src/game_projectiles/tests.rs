use super::*;
use crate::script_init::{
    Component, EmptyWorld, MAX_INIT_WORK, player_entity_variables, player_roots,
};
use std::sync::Arc;

const BODY: u32 = 0xa000_0101;
const CANISTER: u64 = 0x0400_0000_0000_072d;
const VISOR: u64 = 0x0400_0000_0000_1c86;
const HELIX: u64 = 0x0400_0000_0000_072c;

fn shot(frame: u32) -> ShotEvent {
    ShotEvent {
        entity: BODY,
        instance: 11,
        graph: 0x0254,
        raw_state: 30,
        frame,
        time_ms: u64::from(frame) * 16,
        activation: 2,
        activation_ms: u64::from(frame) * 16,
        ordinal: 0,
    }
}

#[test]
fn lease_windows_follow_body_slots_and_reserve_one_entity_per_frame() {
    let frame = LEASE_SPAN + 1234;
    let leases = ProjectileLeases::new(0, frame, [CANISTER, CANISTER, VISOR, HELIX]).unwrap();
    assert_eq!(leases.blocks().len(), 6);
    assert_eq!(
        leases.blocks()[4],
        LeaseBlock {
            definition: HELIX,
            start: LEASE_SPAN,
            stop: 2 * LEASE_SPAN,
            first_id: 0x0090_0000,
            per_frame: 1,
        }
    );
    assert_eq!(leases.entity(HELIX, frame, 0), Some(0xa090_04d2));
    assert_eq!(
        leases.entity(HELIX, frame + LEASE_SPAN, 0),
        Some(0xa090_04d2)
    );
    assert_eq!(leases.entity(HELIX, frame - LEASE_SPAN, 0), None);
    assert_eq!(leases.entity(HELIX, frame, 1), None);
    let next = ProjectileLeases::new(1, frame, [CANISTER, VISOR, HELIX]).unwrap();
    assert_eq!(next.entity(HELIX, frame, 0), Some(0xa190_04d2));
    assert!(ProjectileLeases::new(u8::MAX, frame, [HELIX]).is_err());
    assert!(ProjectileLeases::new(0, MAX_LEASE_FRAME + 1, [HELIX]).is_err());
    assert!(ProjectileLeases::new(0, MAX_LEASE_FRAME, [HELIX]).is_ok());
}

#[test]
#[ignore = "tier:t3a-runtime: requires the separately prepared 104319 statescript catalog"]
fn authored_soldier_leases_match_python_and_exclude_the_rifle() {
    let _root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let body = &graphs.bodies()[&0x0400_0000_0000_03cf];
    let mut component = Component::start(
        Arc::clone(&graphs),
        BODY,
        player_entity_variables(body, 200.0, 200.0),
        player_roots(body, &graphs).unwrap(),
        1000,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.advance_frame(1000, &mut EmptyWorld).unwrap();
    let leases = ProjectileLeases::from_authored(
        &graphs,
        component.snapshot().unwrap(),
        0,
        1000,
        |instance, raw, config| {
            component.evaluate_state_config(instance, raw, config, &mut EmptyWorld)
        },
    )
    .unwrap();
    assert_eq!(
        leases
            .blocks()
            .chunks_exact(2)
            .map(|windows| windows[0].definition)
            .collect::<Vec<_>>(),
        [CANISTER, VISOR, HELIX]
    );
    assert_eq!(leases.entity(0x0400_0000_0000_03d4, 1000, 0), None);
    assert_eq!(leases.entity(HELIX, 1234, 0), Some(0xa090_04d2));
}

#[test]
fn each_prediction_releases_at_its_own_confirmation_after_contact() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/projectile-alias-release-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let read = |row: &Json, key| u32::try_from(row[key].as_u64().unwrap()).unwrap();
    let frame = read(input, "shot_frame");
    let shot = shot(frame);
    let leases = ProjectileLeases::new(0, frame, [CANISTER, VISOR, HELIX]).unwrap();
    let original = leases.entity(HELIX, frame, 0).unwrap();
    let alias = leases.entity(HELIX, frame + 4, 0).unwrap();
    let mut tracker = OwnerProjectiles::new(BODY, leases);
    let token = tracker.admit(shot, HELIX, 80).unwrap();
    assert!(tracker.admit(shot, HELIX, 80).is_none());
    let identity = |instance, state| {
        (instance == shot.instance && state == shot.raw_state)
            .then_some((shot.activation, shot.activation_ms))
    };
    tracker.owner_sent(2, frame + 2, identity, |_, _| true);
    tracker.owner_sent(3, frame + 4, identity, |_, _| true);
    tracker.owner_sent(4, frame + 5, identity, |_, _| false);
    assert!(tracker.advance(frame + 5).is_empty());
    tracker.owner_arrival(2, false);
    tracker.owner_arrival(3, true);
    tracker.owner_arrival(4, true);
    assert_eq!(
        tracker.advance(frame + 5),
        [
            ProjectileDelivery::Confirm {
                token,
                entity: original,
                definition: HELIX
            },
            ProjectileDelivery::Confirm {
                token,
                entity: alias,
                definition: HELIX
            },
        ]
    );
    let impact_at = read(input, "contact_tick");
    tracker.flight_ended(token, 2, impact_at, true);
    tracker.create_arrived(token, original);
    let original_at = read(expected, "first_release_tick");
    assert_eq!(
        tracker.advance(original_at),
        [ProjectileDelivery::Destroy {
            token,
            entity: original,
            explosion_frame: Some(projectile_wire::release_frame(
                original_at,
                projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW,
            )),
            impact_point: None,
            authoritative_explosion: false,
            impact_count: 1,
        },]
    );
    tracker.create_arrived(token, original);
    assert!(!tracker.confirmation_current(token, original));
    assert!(tracker.advance(original_at + 1).is_empty());
    assert!(tracker.confirmation_current(token, alias));
    tracker.create_arrived(token, alias);
    let alias_at = read(expected, "second_release_tick");
    assert_eq!(
        tracker.advance(alias_at),
        [ProjectileDelivery::Destroy {
            token,
            entity: alias,
            explosion_frame: Some(projectile_wire::release_frame(
                alias_at,
                projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW,
            )),
            impact_point: None,
            authoritative_explosion: false,
            impact_count: 1,
        },]
    );
    assert!(!tracker.confirmation_current(token, alias));
    assert!(tracker.advance(alias_at + 1).is_empty());
}

#[test]
fn an_introduction_in_flight_keeps_its_prediction_eligible_after_original_release() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/projectile-alias-release-v1.json"
    ))
    .unwrap();
    let late = &contract["late_introduction"];
    let frame = contract["input"]["shot_frame"].as_u64().unwrap() as u32;
    let impact_tick = contract["input"]["contact_tick"].as_u64().unwrap() as u32;
    let introduction = late["introduction_frame"].as_u64().unwrap() as u32;
    let receipt_tick = late["report_receipt_tick"].as_u64().unwrap() as u32;
    let alias_release = late["alias_release_tick"].as_u64().unwrap() as u32;
    let definition = 0x0400_0000_0000_abc1;
    let shot = shot(frame);
    let leases = ProjectileLeases::new(0, frame, [definition]).unwrap();
    let original = leases.entity(definition, frame, 0).unwrap();
    let alias = leases.entity(definition, introduction, 0).unwrap();
    let identity = |instance, state| {
        (instance == shot.instance && state == shot.raw_state)
            .then_some((shot.activation, shot.activation_ms))
    };

    for arrives in [false, true] {
        let mut tracker = OwnerProjectiles::new(BODY, leases.clone());
        let token = tracker.admit(shot, definition, 80).unwrap();
        tracker.owner_sent(1, frame, identity, |_, _| true);
        tracker.owner_sent(2, introduction, identity, |_, _| true);
        tracker.owner_arrival(1, true);
        assert_eq!(
            tracker.advance(impact_tick - 1),
            [ProjectileDelivery::Confirm {
                token,
                entity: original,
                definition
            }]
        );
        tracker.create_arrived(token, original);
        tracker.flight_ended(token, 2, impact_tick, true);
        assert_eq!(
            tracker.advance(impact_tick),
            [ProjectileDelivery::Destroy {
                token,
                entity: original,
                explosion_frame: Some(projectile_wire::release_frame(
                    impact_tick,
                    projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW,
                )),
                impact_point: None,
                authoritative_explosion: false,
                impact_count: 1,
            },]
        );
        assert!(!tracker.confirmation_current(token, original));
        assert!(tracker.advance(receipt_tick - 1).is_empty());
        tracker.owner_arrival(2, arrives);
        if arrives {
            assert_eq!(
                tracker.advance(receipt_tick),
                [ProjectileDelivery::Confirm {
                    token,
                    entity: alias,
                    definition
                }]
            );
            assert!(tracker.advance(alias_release - 1).is_empty());
            tracker.create_arrived(token, alias);
            assert_eq!(
                tracker.advance(alias_release),
                [ProjectileDelivery::Destroy {
                    token,
                    entity: alias,
                    explosion_frame: Some(projectile_wire::release_frame(
                        alias_release,
                        projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW,
                    )),
                    impact_point: None,
                    authoritative_explosion: false,
                    impact_count: 1,
                },]
            );
        } else {
            assert!(tracker.advance(receipt_tick).is_empty());
        }
        assert!(!tracker.confirmation_current(token, alias));
        assert!(tracker.pending.is_empty());
        assert!(tracker.occupied.is_empty());
        assert!(tracker.advance(alias_release + 1).is_empty());
    }
}

#[test]
fn lost_reports_fall_back_and_unacknowledged_confirmation_destroys_without_explosion() {
    let frame = 1000;
    let shot = shot(frame);
    let leases = ProjectileLeases::new(0, frame, [HELIX]).unwrap();
    let entity = leases.entity(HELIX, frame, 0).unwrap();
    let mut tracker = OwnerProjectiles::new(BODY, leases);
    let token = tracker.admit(shot, HELIX, 20).unwrap();
    tracker.owner_sent(
        2,
        frame + 1,
        |_, _| Some((shot.activation, shot.activation_ms)),
        |_, _| true,
    );
    tracker.owner_arrival(2, false);
    tracker.flight_ended(token, 2, frame + 2, true);
    assert!(tracker.advance(frame + UNREPORTED_TICKS - 1).is_empty());
    assert_eq!(
        tracker.advance(frame + UNREPORTED_TICKS),
        [ProjectileDelivery::Confirm {
            token,
            entity,
            definition: HELIX
        }]
    );
    assert!(tracker.advance(frame + 4 + DELIVERY_GRACE - 1).is_empty());
    assert_eq!(
        tracker.advance(frame + 4 + DELIVERY_GRACE),
        [ProjectileDelivery::Destroy {
            token,
            entity,
            explosion_frame: None,
            impact_point: None,
            authoritative_explosion: false,
            impact_count: 1,
        }]
    );
    tracker.create_arrived(token, entity);
    assert!(!tracker.confirmation_current(token, entity));
    assert!(tracker.retire().is_empty());
}

#[test]
fn confirmed_impact_releases_without_delaying_for_later_owner_report_frame() {
    let frame = 1000;
    let shot = shot(frame);
    let leases = ProjectileLeases::new(0, frame, [HELIX]).unwrap();
    let original = leases.entity(HELIX, frame, 0).unwrap();
    let alias = leases.entity(HELIX, frame + 6, 0).unwrap();
    let mut tracker = OwnerProjectiles::new(BODY, leases);
    let token = tracker.admit(shot, HELIX, 80).unwrap();
    let identity = |instance, state| {
        (instance == shot.instance && state == shot.raw_state)
            .then_some((shot.activation, shot.activation_ms))
    };
    tracker.owner_sent(2, frame + 6, identity, |_, _| true);
    tracker.owner_arrival(2, true);
    assert_eq!(
        tracker.advance(frame + 6).len(),
        2,
        "confirm both original and alias"
    );
    tracker.create_arrived(token, original);
    tracker.create_arrived(token, alias);
    tracker.flight_ended(token, 5, frame + 7, true);

    let due = frame + 5 + IMPACT_RELEASE_MARGIN;
    assert_eq!(due, frame + 7);
    let explosion_frame = Some(projectile_wire::release_frame(
        due,
        projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW,
    ));
    assert_eq!(
        tracker.advance(due),
        [
            ProjectileDelivery::Destroy {
                token,
                entity: original,
                explosion_frame,
                impact_point: None,
                authoritative_explosion: false,
                impact_count: 1,
            },
            ProjectileDelivery::Destroy {
                token,
                entity: alias,
                explosion_frame,
                impact_point: None,
                authoritative_explosion: false,
                impact_count: 1,
            },
        ]
    );
}

#[test]
fn confirmed_natural_expiry_destroys_without_impact_state() {
    let frame = 1000;
    let leases = ProjectileLeases::new(0, frame, [HELIX]).unwrap();
    let entity = leases.entity(HELIX, frame, 0).unwrap();
    let mut tracker = OwnerProjectiles::new(BODY, leases);
    let shot = shot(frame);
    let token = tracker.admit(shot, HELIX, 80).unwrap();
    tracker.owner_sent(
        1,
        frame,
        |_, _| Some((shot.activation, shot.activation_ms)),
        |_, _| true,
    );
    tracker.owner_arrival(1, true);
    assert_eq!(tracker.advance(frame).len(), 1);
    tracker.create_arrived(token, entity);
    tracker.flight_ended(token, 4, frame + 4, false);
    let due = frame + 4 + IMPACT_RELEASE_MARGIN;
    assert_eq!(
        tracker.advance(due),
        [ProjectileDelivery::Destroy {
            token,
            entity,
            explosion_frame: None,
            impact_point: None,
            authoritative_explosion: false,
            impact_count: 1,
        },]
    );
    assert!(tracker.advance(due + 1).is_empty());
}

#[test]
fn scripted_handoff_waits_for_volley_ack_and_retires_its_single_identity() {
    const HELIX: u64 = 0x0400_0000_0000_072c;
    let frame = 100;
    let leases = ProjectileLeases::new(0, frame, [HELIX]).unwrap();
    let entity = leases.entity(HELIX, frame, 0).unwrap();
    let shot = ShotEvent {
        entity: 7,
        frame,
        graph: 1,
        instance: 1,
        raw_state: 2,
        time_ms: 2000,
        activation: 3,
        activation_ms: 2000,
        ordinal: 0,
    };
    let mut tracker = OwnerProjectiles::new(7, leases);
    let token = tracker
        .admit_with_report_policy(shot, HELIX, 100, true)
        .unwrap();
    assert_eq!(tracker.original_entity(token), Some(entity));
    assert!(
        tracker
            .admit_with_report_policy(shot, HELIX, 100, true)
            .is_none()
    );
    assert!(tracker.advance(frame + UNREPORTED_TICKS).is_empty());
    tracker.owner_sent(1, frame + 1, |_, _| Some((3, 2000)), |_, _| true);
    assert!(tracker.advance(frame + UNREPORTED_TICKS).is_empty());
    tracker.owner_arrival(1, false);
    assert!(tracker.advance(frame + UNREPORTED_TICKS).is_empty());
    tracker.owner_sent(2, frame + 2, |_, _| Some((3, 2000)), |_, _| true);
    tracker.owner_arrival(2, true);
    assert_eq!(
        tracker.advance(frame + UNREPORTED_TICKS),
        [ProjectileDelivery::Confirm {
            token,
            entity,
            definition: HELIX,
        }]
    );
    tracker.flight_ended(token, 40, frame + 40, false);
    assert!(tracker.advance(frame + 42).is_empty());
    tracker.create_arrived(token, entity);
    assert_eq!(
        tracker.advance(frame + 42),
        [ProjectileDelivery::Destroy {
            token,
            entity,
            explosion_frame: None,
            impact_point: None,
            authoritative_explosion: false,
            impact_count: 1,
        },]
    );
    assert!(!tracker.contains(token));
    assert!(tracker.advance(frame + 43).is_empty());
}

#[test]
fn live_projectile_script_holds_its_alias_past_the_physical_bound() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/projectile-script-alias-v1.json"
    ))
    .unwrap();
    let case = &fixture["lifecycle"];
    let frame = case["shot_frame"].as_u64().unwrap() as u32;
    let bound = case["physical_bound"].as_u64().unwrap() as u32;
    let end = case["script_finishes"].as_u64().unwrap() as u32;
    let shot = shot(frame);
    let leases = ProjectileLeases::new(0, frame, [HELIX]).unwrap();
    let entity = leases.entity(HELIX, frame, 0).unwrap();
    let mut tracker = OwnerProjectiles::new(BODY, leases);
    let token = tracker.admit(shot, HELIX, bound).unwrap();
    tracker.owner_sent(
        1,
        frame,
        |_, _| Some((shot.activation, shot.activation_ms)),
        |_, _| true,
    );
    tracker.owner_arrival(1, true);
    assert!(matches!(
        tracker.advance(frame).as_slice(),
        [ProjectileDelivery::Confirm { .. }]
    ));
    tracker.create_arrived(token, entity);
    for tick in frame + 1..end {
        tracker.retain_scripted_flight(token, tick);
        assert!(
            tracker.advance(tick).is_empty(),
            "script alias retired at {tick}"
        );
        assert_eq!(
            tracker.confirmed_entities(token).collect::<Vec<_>>(),
            [entity]
        );
    }
    tracker.flight_ended(token, 0, end, false);
    assert!(matches!(
        tracker.advance(end).as_slice(),
        [ProjectileDelivery::Destroy {
            entity: retired,
            explosion_frame: None,
            ..
        }] if *retired == entity
    ));
}

#[test]
fn terminal_projectile_position_survives_late_aliases_and_reliable_release() {
    use crate::bits::BitReader;
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/projectile-terminal-position-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let frame = input["shot_frame"].as_u64().unwrap() as u32;
    let contact = input["contact_tick"].as_u64().unwrap() as u32;
    let point: [f32; 3] = serde_json::from_value(input["point"].clone()).unwrap();
    let shot = shot(frame);
    let leases = ProjectileLeases::new(0, frame, [HELIX]).unwrap();
    let original = leases.entity(HELIX, frame, 0).unwrap();
    let alias = leases.entity(HELIX, frame + 4, 0).unwrap();
    let mut tracker = OwnerProjectiles::new(BODY, leases);
    let token = tracker.admit(shot, HELIX, 80).unwrap();
    tracker.owner_sent(
        3,
        frame + 4,
        |_, _| Some((shot.activation, shot.activation_ms)),
        |_, _| true,
    );
    tracker.owner_arrival(3, true);
    assert_eq!(tracker.advance(frame + 5).len(), 2);
    tracker.create_arrived(token, original);
    tracker.flight_ended_at(token, 2, contact, true, Some(point));
    // duplicate outcome cannot move a settled impact to another location
    tracker.flight_ended_at(token, 2, contact, true, Some([900., 800., 700.]));
    let first = tracker.advance(contact);
    assert_eq!(first.len(), 1);
    assert_eq!(
        first[0],
        ProjectileDelivery::Destroy {
            token,
            entity: original,
            explosion_frame: Some(projectile_wire::release_frame(
                contact,
                projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW,
            )),
            impact_point: Some(point),
            authoritative_explosion: false,
            impact_count: 1,
        }
    );
    assert!(tracker.advance(contact + 1).is_empty());
    tracker.create_arrived(token, alias);
    let second = tracker.advance(contact + 2);
    assert_eq!(second.len(), 1);
    assert_eq!(
        second[0],
        ProjectileDelivery::Destroy {
            token,
            entity: alias,
            explosion_frame: Some(projectile_wire::release_frame(
                contact + 2,
                projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW,
            )),
            impact_point: Some(point),
            authoritative_explosion: false,
            impact_count: 1,
        }
    );
    for (offset, delivery) in [(0, first[0]), (2, second[0])] {
        let update = delivery.update().unwrap();
        assert_eq!(delivery.update().unwrap(), update);
        let state = update.ch2.unwrap();
        let mut r = BitReader::with_range(state.as_bytes(), 0, state.bit_len()).unwrap();
        assert!(!r.bit().unwrap());
        assert!(r.bit().unwrap());
        assert_eq!(r.var_b().unwrap(), u32::MAX);
        assert_eq!(
            r.var_b().unwrap(),
            projectile_wire::release_frame(
                contact + offset,
                projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW
            ) + 1
        );
        assert_eq!(r.bits(2).unwrap(), 0);
        let received: [f32; 3] = std::array::from_fn(|_| r.f32().unwrap());
        assert_eq!(received, [0., -1000., 0.]);
        assert!(!r.bit().unwrap());
        assert_eq!(r.bits(4).unwrap(), 0);
        assert!(r.bit().unwrap());
        assert!(r.bit().unwrap());
        assert_eq!(r.bits(4).unwrap(), 1);
        assert_eq!(r.bits(6).unwrap(), 0);
        assert_eq!(r.left(), 0);
    }
    for (impact, invalid) in [(false, point), (true, [f32::NAN, 0., 0.])] {
        let leases = ProjectileLeases::new(0, frame, [HELIX]).unwrap();
        let entity = leases.entity(HELIX, frame, 0).unwrap();
        let mut tracker = OwnerProjectiles::new(BODY, leases);
        let token = tracker.admit(shot, HELIX, 80).unwrap();
        tracker.owner_sent(
            1,
            frame,
            |_, _| Some((shot.activation, shot.activation_ms)),
            |_, _| true,
        );
        tracker.owner_arrival(1, true);
        assert_eq!(tracker.advance(frame).len(), 1);
        tracker.create_arrived(token, entity);
        tracker.flight_ended_at(token, 2, contact, impact, Some(invalid));
        let ended = tracker.advance(contact);
        assert_eq!(ended.len(), 1);
        assert!(matches!(
            ended[0],
            ProjectileDelivery::Destroy {
                impact_point: None,
                ..
            }
        ));
        assert_eq!(ended[0].update().unwrap().ch2.is_some(), impact);
    }
}

#[test]
fn predicted_owner_release_does_not_replay_extra_impact_fx_at_world_coordinates() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/projectile-predicted-release-visual-v1.json"
    ))
    .unwrap();
    let frame = fixture["input"]["frame"].as_u64().unwrap() as u32;
    let point: [f32; 3] =
        serde_json::from_value(fixture["input"]["physical_point"].clone()).unwrap();
    let bytes = fixture["expected"]["wire_hex"].as_str().unwrap();
    let expected: Vec<u8> = (0..bytes.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&bytes[i..i + 2], 16).unwrap())
        .collect();
    for kind in fixture["cases"].as_array().unwrap() {
        for entity in fixture["input"]["aliases"].as_array().unwrap() {
            let update = ProjectileDelivery::Destroy {
                token: ProjectileToken::server_only(123),
                entity: entity.as_u64().unwrap() as u32,
                explosion_frame: Some(frame),
                impact_point: Some(point),
                authoritative_explosion: false,
                impact_count: 1,
            }
            .update()
            .unwrap();
            let state = update
                .ch2
                .expect("native delayed-impact release remains available");
            assert_eq!(
                state.bit_len(),
                fixture["expected"]["bits"].as_u64().unwrap() as usize
            );
            assert_eq!(state.as_bytes(), expected.as_slice(), "{kind}");
        }
    }
}

#[test]
fn authoritative_explosion_encodes_world_position_not_hidden_position() {
    let pos = [12.5_f32, 3.25, -7.75];
    let auth = ProjectileDelivery::Destroy {
        token: ProjectileToken::server_only(1),
        entity: 42,
        explosion_frame: Some(5000),
        impact_point: Some(pos),
        authoritative_explosion: true,
        impact_count: 1,
    }
    .update()
    .unwrap();
    assert_eq!(
        auth.ch2,
        Some(crate::projectile_wire::release_at(5000, pos, 1).unwrap())
    );

    let pred = ProjectileDelivery::Destroy {
        token: ProjectileToken::server_only(2),
        entity: 43,
        explosion_frame: Some(5000),
        impact_point: Some(pos),
        authoritative_explosion: false,
        impact_count: 1,
    }
    .update()
    .unwrap();
    assert_eq!(
        pred.ch2,
        Some(crate::projectile_wire::release_suppressed(5000, 1).unwrap())
    );
    assert_eq!(
        crate::projectile_wire::release_at(5000, [f32::NAN, 0.0, 0.0], 1).unwrap_err(),
        crate::bits::BitError::NonFiniteFloat
    );

    let bounced = ProjectileDelivery::Destroy {
        token: ProjectileToken::server_only(3),
        entity: 44,
        explosion_frame: Some(5000),
        impact_point: Some(pos),
        authoritative_explosion: true,
        impact_count: 3,
    }
    .update()
    .unwrap();
    assert_eq!(
        bounced.ch2,
        Some(crate::projectile_wire::release_at(5000, pos, 3).unwrap())
    );
}
