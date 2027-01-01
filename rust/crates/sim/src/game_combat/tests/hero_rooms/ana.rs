use super::*;
use crate::commands::FIRE;

const SLEEP: u64 = 0x04a0_0000_0000_0003;
const GRENADE: u64 = 0x04a0_0000_0000_0004;
const RIFLE: u64 = 0x04a0_0000_0000_0005;

fn rifle_fields() -> Json {
    let mut fields = projectile_fields(1, 1., 40.);
    let direct = &mut fields["m_6396149F"];
    direct["m_09528B11"] = json!(1);
    direct["m_modifyHealth"]["m_277A4ECA"] = json!({
        "$":"STU_0E766B33","m_A76A8CF6":format!("0x{RIFLE:016X}")
    });
    fields
}

fn policy() -> HitTargetPolicy {
    HitTargetPolicy::from_authored(&rifle_fields()["m_6396149F"])
}

fn rifle_room(team: u8) -> Scenario {
    Scenario::status_room_with(
        [(team, [1., 2., 8.])],
        volley_graph(20, rifle_fields(), true),
        vec![],
        json!([]),
    )
}

fn fire(s: &mut Scenario, scoped: bool) {
    if scoped {
        s.shoot(1, EYE, 60., round(40.), policy());
    } else {
        let launch = s.projectile(1, FIRE);
        assert_eq!(launch.flight.direct_effect(), Some(RIFLE));
        assert_eq!(launch.flight.target_policy(), policy());
        s.resolve(launch);
    }
}

#[test]
fn rifle_scoped_and_projectile_darts_split_impact_and_periodic_change_for_both_teams() {
    for scoped in [true, false] {
        for team in [0, 1] {
            let mut s = rifle_room(team);
            let target = s.bots[0];
            if team == 0 {
                s.change(0, target, 0, HealthEffect::Damage(60.));
            }
            fire(&mut s, scoped);
            assert_eq!(
                s.healths(),
                [if team == 0 { 50. } else { 90. }],
                "scoped={scoped}, team={team}"
            );
            let status = s.room.actor_status(target).unwrap();
            assert_eq!(status.periodic_hits.len(), 1);
            assert_eq!(status.periodic_hits[0].ticks, 37);
            assert_eq!(status.periodic_hits[0].is_heal(), team == 0);
            for tick in 10..=46 {
                s.room.step_status_effects(s.start + tick);
            }
            let expected = if team == 0 { 80. } else { 60. };
            assert!((s.healths()[0] - expected).abs() < 1e-6);
            let hp = s.healths();
            s.room.step_status_effects(s.start + 47);
            assert_eq!(s.healths(), hp);
        }
    }
}

#[test]
fn a_repeated_dart_keeps_the_first_darts_unspent_damage_and_cleanse_stops_both() {
    for cleanse in [true, false] {
        let mut s = rifle_room(1);
        fire(&mut s, true);
        for i in 2..12 {
            s.room.step_status_effects(s.start + i);
        }
        s.shoot(12, EYE, 60., round(40.), policy());
        let after = s.healths()[0];
        assert!((after - (80. - 300. / 37.)).abs() < 1e-6);
        if cleanse {
            s.room.cleanse_actor_statuses(s.bots[0], s.start + 12);
        }
        for i in 13..=50 {
            s.room.step_status_effects(s.start + i);
        }
        assert!((s.healths()[0] - if cleanse { after } else { 20. }).abs() < 1e-6);
    }
}

#[test]
fn invulnerability_at_impact_prevents_new_dart_damage_after_it_expires() {
    for scoped in [false, true] {
        let mut s = rifle_room(1);
        s.room
            .actor_status_mut(s.bots[0])
            .unwrap()
            .invulnerable_until = Some(s.start + 10);
        fire(&mut s, scoped);
        assert_eq!(s.healths(), [100.]);
        for i in 10..=47 {
            s.room.step_status_effects(s.start + i);
        }
        assert_eq!(s.healths(), [100.], "scoped={scoped}");
    }
}

#[test]
fn sleep_wakes_on_damage_but_neither_healing_nor_waking_cancels_a_separate_stun() {
    let mut s = Scenario::status_room([(1, [1., 2., 7.])]);
    let (enemy, owner) = (s.bots[0], s.id.entity);
    s.hit(0, 20.);
    s.status(SLEEP, enemy, owner, false, 1);
    let duration = fixture!("hero-room-status")["expected"]["sleep_ticks"]
        .as_u64()
        .unwrap() as u32;
    assert_eq!(
        s.room.actor_status(owner).unwrap().sleep_until,
        Some(s.start + 1 + duration)
    );
    assert_eq!(s.step(1, FIRE), 0);
    s.change(owner, owner, 2, HealthEffect::Heal(5.));
    assert!(s.room.actor_status(owner).unwrap().sleep_until.is_some());
    s.step(2, 0);
    s.room.apply_actor_stun(owner, s.start + 3, 3);
    s.hit(3, 1.);
    assert!(s.room.actor_status(owner).unwrap().sleep_until.is_none());
    assert_eq!(s.step(3, FIRE), 0);
    for i in 4..6 {
        s.step(i, 0);
    }
    s.room.step_status_effects(s.start + 6);
    assert_eq!(s.step(6, FIRE), 1);
    s.room.actor_status_mut(owner).unwrap().cc_immune_until = Some(s.start + 20);
    s.status(SLEEP, enemy, owner, false, 7);
    assert!(s.room.actor_status(owner).unwrap().sleep_until.is_none());
}

#[test]
fn biotic_grenade_boosts_allies_blocks_enemies_and_does_not_stack_on_refresh() {
    let mut s = Scenario::status_room([(0, [1., 2., 6.]), (1, [1., 2., 8.])]);
    let owner = s.id.entity;
    for i in 0..2 {
        let target = s.bots[i];
        s.change(0, target, 0, HealthEffect::Damage(90.));
        for offset in [1, 3] {
            s.status(GRENADE, owner, target, i == 0, offset);
        }
        let delta = s.change(owner, target, 4, HealthEffect::Heal(20.));
        assert_eq!(delta, if i == 0 { 30. } else { 0. });
    }
    assert_eq!(s.healths(), [40., 10.]);
    let until = s
        .room
        .actor_status(s.bots[0])
        .unwrap()
        .heal_boost_until
        .unwrap();
    assert_eq!(until, s.start + 3 + 250);
    assert_eq!(
        s.room.actor_status(s.bots[1]).unwrap().anti_heal_until,
        Some(until)
    );
    s.room.step_status_effects(until);
    for i in 0..2 {
        assert_eq!(
            s.change(owner, s.bots[i], until - s.start, HealthEffect::Heal(20.)),
            20.
        );
    }
}

#[test]
fn nano_recipient_gains_damage_and_resistance_then_loses_both_on_expiry() {
    let nano = modifier_graph(207, &[(OUTGOING, 1.5), (INCOMING, 0.5)]);
    let mut s = Scenario::status_room_with(
        [(1, [1., 2., 7.]), (0, [2., 2., 6.])],
        volley_graph(20, gun(1, 8., 20.), true),
        vec![nano],
        json!([]),
    );
    let (caster, owner, enemy) = (s.bots[1], s.id.entity, s.bots[0]);
    assert!(
        s.room
            .attach_timed_recipient_effect(caster, owner, 0x0580_0000_0000_00cf, s.start, 4)
    );
    for i in 1..=4 {
        s.room.step_status_effects(s.start + i);
        s.step(i, 0);
        s.hit(i, 20.);
        s.contact(owner, i, 10., &[(enemy, None)]);
    }
    assert_eq!(s.hp(), 150.);
    assert_eq!(s.healths(), [45., 100.]);
}

#[test]
fn sleep_dart_impact_uses_one_wakeable_control_even_with_a_wrapper_duration() {
    let mut fields = projectile_fields(1, 1., 5.);
    fields["m_6396149F"]["m_modifyHealth"]["m_277A4ECA"] = json!({
        "$":"STU_0E766B33","m_A76A8CF6":format!("0x{SLEEP:016X}")
    });
    let mut s = Scenario::status_room_with(
        [(1, [1., 2., 8.])],
        volley_graph(35, fields, true),
        vec![],
        json!([]),
    );
    let target = s.bots[0];
    let dart = s.projectile(1, 8);
    assert_eq!(dart.flight.direct_effect(), Some(SLEEP));
    assert_eq!(dart.stun.unwrap().ticks, 40);
    s.resolve(dart);
    assert_eq!(s.healths(), [95.]);
    let status = s.room.actor_status(target).unwrap();
    assert!(status.sleep_until.is_some() && status.stunned_until.is_none());
    s.contact(s.id.entity, 10, 10., &[(target, None)]);
    assert_eq!(s.healths(), [85.]);
    assert!(
        s.room
            .actor_status(target)
            .is_none_or(|a| a.sleep_until.is_none() && a.stunned_until.is_none())
    );
}

#[test]
fn biotic_grenade_blast_routes_its_status_and_health_change_by_team() {
    let mut fields = projectile_fields(1, 1., 0.);
    fields["m_D2D11CE9"] = json!({
        "m_09528B11":1, "m_50C84E9E":1, "m_3E7A533D":1,
        "m_modifyHealth":{"m_amount":10., "m_277A4ECA":{
            "$":"STU_0E766B33","m_A76A8CF6":format!("0x{GRENADE:016X}")
        }},
        "m_0D30E40C":[{"m_radius":2.5,"m_B399CACB":1}]
    });
    let mut s = Scenario::status_room_with(
        [(1, [1., 2., 9.]), (0, [2., 2., 9.]), (1, [5., 2., 9.])],
        volley_graph(36, fields, true),
        vec![],
        json!([]),
    );
    let (enemy, ally, outside) = (s.bots[0], s.bots[1], s.bots[2]);
    s.change(0, ally, 0, HealthEffect::Damage(50.));
    let launch = s.projectile(1, 0x10);
    assert_eq!(launch.flight.blast_effect(), Some(GRENADE));
    s.resolve(launch);
    assert_eq!(s.healths(), [90., 60., 100.]);
    let hostile = s.room.actor_status(enemy).unwrap();
    assert!(hostile.anti_heal_until.is_some() && hostile.heal_boost_until.is_none());
    let friendly = s.room.actor_status(ally).unwrap();
    assert!(friendly.anti_heal_until.is_none() && friendly.heal_boost_until.is_some());
    assert!(
        s.room
            .actor_status(outside)
            .is_none_or(|a| a.anti_heal_until.is_none() && a.heal_boost_until.is_none())
    );
}

#[test]
fn rifle_feedback_credits_only_the_healed_amount_and_stops_at_full_health() {
    for scoped in [false, true] {
        for wound in [0., 5., 28.] {
            let mut s = rifle_room(0);
            let ally = s.bots[0];
            if wound > 0. {
                s.change(0, ally, 0, HealthEffect::Damage(wound));
            }
            fire(&mut s, scoped);
            let mut feedback = s.healing_feedback();
            let expected = wound.min(10.);
            assert_eq!(feedback.iter().map(|e| e.1).sum::<f64>(), expected);
            for tick in 10..=48 {
                s.room.step_status_effects(s.start + tick);
                feedback.extend(s.healing_feedback());
            }
            assert!((s.healths()[0] - 100.).abs() < 1e-5);
            assert!(feedback.iter().all(|e| e.0 == ally));
            assert!((feedback.iter().map(|e| e.1).sum::<f64>() - wound).abs() < 1e-5);
            if wound > 0. {
                assert!(feedback.last().unwrap().2);
            } else {
                assert!(feedback.is_empty());
            }
            assert!(s.healing_feedback().is_empty());
        }
    }
}

#[test]
fn blocked_dart_never_delivers_a_heal_or_kill_notification() {
    for scoped in [false, true] {
        let mut s = rifle_room(0);
        let ally = s.bots[0];
        s.change(0, ally, 0, HealthEffect::Damage(80.));
        s.room.actor_status_mut(ally).unwrap().anti_heal_until = Some(s.start + 60);
        fire(&mut s, scoped);
        for tick in 10..=61 {
            s.room.step_status_effects(s.start + tick);
        }
        assert_eq!(s.healths(), [20.]);
        assert!(s.healing_feedback().is_empty());
    }
}

#[test]
fn darts_and_a_teammates_burn_tick_independently_in_either_impact_order() {
    for burn_first in [false, true] {
        let mut s = Scenario::status_room([(1, [1., 2., 8.]), (0, [2., 2., 2.])]);
        let source = s.bots[1];
        let burn = |s: &mut Scenario| {
            s.room.spawn_impact_deployable(
                source,
                0,
                crate::game_projectiles::ImpactSpawn {
                    definition: 0x0400_0000_0000_7788,
                    on_spawn_graph: None,
                },
                [1., 2.65, 3.5],
                0,
                s.start,
            );
            assert!(
                s.room
                    .detonate_owner_deployable_ray(
                        source,
                        0,
                        false,
                        EYE,
                        FORWARD,
                        1.,
                        s.start + 1,
                        Duration::ZERO
                    )
                    .is_some()
            );
        };
        if burn_first {
            burn(&mut s);
        }
        fire(&mut s, true);
        if !burn_first {
            burn(&mut s);
        }
        let initial = s.healths()[0];
        assert!((initial - 55.5).abs() < 1e-5);
        for tick in 1..=40 {
            s.room.step_status_effects(s.start + tick + 1);
            let expected =
                initial - 30. * f64::from(tick.min(37)) / 37. - 100. * f64::from(tick) / 310.;
            assert!(
                (s.healths()[0] - expected).abs() < 1e-5,
                "burn_first={burn_first} tick={tick} {:?}",
                s.healths()
            );
        }
        let hp = s.healths();
        s.room.cleanse_actor_statuses(s.bots[0], s.start + 42);
        s.room.step_status_effects(s.start + 43);
        let after = s.healths();
        assert_eq!(after[0], hp[0]);
        assert!((hp[1] - after[1] - 50. / 310.).abs() < 1e-5);
    }
}

#[test]
fn a_second_healer_cannot_take_credit_for_pending_dart_healing() {
    let contract = fixture!("hero-room-status");
    let input = &contract["input"]["split_impact"];
    let expected = &contract["expected"];
    let mut s = Scenario::status_room([(0, [1., 2., 8.]), (0, [2., 2., 2.])]);
    let (target, other) = (s.bots[0], s.bots[1]);
    s.change(
        0,
        target,
        0,
        HealthEffect::Damage(input["wound"].as_f64().unwrap()),
    );
    fire(&mut s, true);
    let mut credited = s.healing_feedback();
    for i in 2..=49 {
        if i == input["overlap_offset"].as_u64().unwrap() as u32 {
            let immediate = s.room.begin_periodic_hit(
                other,
                target,
                s.start + i,
                HealthEffect::Heal(input["amount"].as_f64().unwrap()),
            );
            s.change(other, target, i, HealthEffect::Heal(immediate));
        }
        s.room.step_status_effects(s.start + i);
        credited.extend(s.healing_feedback());
    }
    assert!((s.healths()[0] - expected["hp_after_both_healers"].as_f64().unwrap()).abs() < 1e-5);
    let received = credited.iter().map(|c| c.1).sum::<f64>();
    assert!(
        (received - expected["first_healer_credit"].as_f64().unwrap()).abs() < 1e-5,
        "{received}"
    );
}

#[test]
fn a_cleanse_keeps_pending_healing_and_a_replacement_body_starts_without_ticks() {
    let mut s = Scenario::combat([(1, [1., 2., 8.]), (0, [2., 2., 2.])]);
    let old = s.id.entity;
    s.hit(0, 80.);
    for (source, effect) in [
        (s.bots[0], HealthEffect::Damage(40.)),
        (s.bots[1], HealthEffect::Heal(40.)),
    ] {
        let initial = s.room.begin_periodic_hit(source, old, s.start + 1, effect);
        assert_eq!(initial, 10.);
        let immediate = match effect {
            HealthEffect::Damage(_) => HealthEffect::Damage(initial),
            HealthEffect::Heal(_) => HealthEffect::Heal(initial),
        };
        assert_eq!(s.change(source, old, 1, immediate).abs(), initial);
    }
    s.room.cleanse_actor_statuses(old, s.start + 2);
    s.room.step_status_effects(s.start + 2);
    assert!((s.hp() - 120. - 30. / 37.).abs() < 1e-5);
    s.replace_body(3);
    s.hit(4, 30.);
    for i in 4..=41 {
        s.room.step_status_effects(s.start + i);
        assert_eq!(s.hp(), 170.);
    }
}
