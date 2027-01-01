use super::*;
use crate::commands::{FIRE, SECONDARY};

const CHILL: u64 = 0x04a0_0000_0000_0001;

#[test]
fn spray_stacks_decay_cleanse_and_freeze_only_on_the_threshold_hit() {
    let expected = fixture!("hero-room-status")["expected"].take();
    let mut s = Scenario::status_room([(1, [1., 2., 7.])]);
    let (source, target) = (s.bots[0], s.id.entity);
    let chill = |s: &mut Scenario, i| s.status(CHILL, source, target, false, i);
    for i in 1..=10 {
        s.step(i, 0);
        if (3..10).contains(&i) {
            continue;
        }
        chill(&mut s, i);
        let status = s.room.actor_status(target).unwrap();
        assert_eq!(status.chill_stacks, if i == 2 { 2 } else { 1 });
        assert!(status.stunned_until.is_none());
    }
    s.room.cleanse_actor_statuses(target, s.start + 11);
    assert_eq!(s.room.actor_status(target).unwrap().chill_stacks, 0);
    s.room.actor_status_mut(target).unwrap().cc_immune_until = Some(s.start + 14);
    for i in 11..14 {
        s.step(i, 0);
        chill(&mut s, i);
    }
    assert_eq!(s.room.actor_status(target).unwrap().chill_stacks, 0);
    let end = 13 + expected["freeze_on_hit"].as_u64().unwrap() as u32;
    for i in 14..=end {
        s.step(i, 0);
        chill(&mut s, i);
    }
    let until = end + expected["freeze_ticks"].as_u64().unwrap() as u32;
    let status = s.room.actor_status(target).unwrap();
    assert_eq!(status.chill_stacks, 0);
    assert_eq!(status.stunned_until, Some(s.start + until));
    assert_eq!(s.step(end + 1, FIRE), 0);
    s.hit(end + 2, 10.);
    assert_eq!(
        s.room.actor_status(target).unwrap().stunned_until,
        Some(s.start + until)
    );
    for i in end + 2..until {
        s.step(i, 0);
    }
    s.room.step_status_effects(s.start + until);
    assert_eq!(s.step(until, FIRE), 1);
}

#[test]
fn icicle_travels_to_the_first_opponent_without_splash_or_chill() {
    let fields = projectile_fields(1, 1., 75.);
    let mut s = Scenario::at(
        volley_factory(29, fields, true),
        [
            (0, [1., 2., 6.]),
            (1, [1., 2., 10.]),
            (1, [1., 2., 12.]),
            (1, [2., 2., 10.]),
        ],
    );
    let launch = s.projectile(1, SECONDARY);
    let hits = s.resolve(launch);
    assert_eq!(hits.len(), 1);
    assert_eq!(s.healths(), [100., 25., 100., 100.]);
    assert!(
        s.room
            .actor_status(s.bots[1])
            .is_none_or(|a| a.chill_stacks == 0)
    );
}

#[test]
fn cryo_freeze_self_heal_and_damage_immunity_end_together_when_cancelled() {
    let mut interval = fixture!("script-interval-health")["input"]["bundle"].take();
    let mut pulse = interval["graphs"][0]["nodes"][0].take();
    pulse["fields"]["on_interval"]["links"] = json!([[6, "m_inPlug"]]);
    pulse["state"] = json!(4);
    let mut heal = interval["graphs"][0]["nodes"][1].take();
    heal["fields"]["delta"] = json!(30.);
    for key in ["pos", "uid", "rid"] {
        pulse[key] = json!(5);
        heal[key] = json!(6);
    }
    let graph = graph(
        42,
        vec![
            entry(1..3),
            button_node(
                1,
                35,
                json!([[3, "m_beginPlug"], [4, "m_beginPlug"], [5, "m_beginPlug"]]),
            ),
            button_node(
                2,
                20,
                json!([[3, "m_F198FD3A"], [4, "m_F198FD3A"], [5, "m_F198FD3A"]]),
            ),
            modifier(3, INCOMING, 0.),
            node(4, "STU_C5D842D8", Some(3), json!({"m_2BBEEAB8":true})),
            pulse,
            heal,
        ],
    );
    let mut s = Scenario::at(
        factory(graph, interval["authored_classes"].take()),
        [(1, [1., 2., 8.])],
    );
    s.hit(0, 85.);
    for i in 1..=12 {
        s.step(
            i,
            match i {
                2 => 8,
                9 => FIRE,
                _ => 0,
            },
        );
        s.settle(i);
        if (2..9).contains(&i) {
            s.hit(i, 100.);
            assert!(s.room.actor_is_cc_immune(s.id.entity, s.start + i));
        }
        if i == 9 {
            s.hit(i, 20.);
        }
        assert_eq!(
            s.hp(),
            match i {
                1..=4 => 115.,
                5..=7 => 145.,
                8 => 175.,
                _ => 155.,
            },
            "+{i}"
        );
    }
}

#[test]
fn wall_blocks_both_teams_and_only_a_broken_column_reopens_radial_sight() {
    let mut s = Scenario::combat([(1, [1., 2., 9.]), (1, [3., 2., 9.])]);
    for team in [0, 1] {
        let ids = [0xc008_8011, 0xc008_8012];
        for (idx, &wire) in ids.iter().enumerate() {
            let owner = if team == 0 { s.id.entity } else { s.bots[0] };
            s.room.spawn_room_pet(
                owner,
                team,
                wire,
                0x0400_0000_0000_7103,
                None,
                [1. + idx as f64, 2., 6.],
                0,
                Some(400.),
                None,
                s.start,
            );
            s.room.pet_mut(wire).unwrap().solid_wall = true;
        }
        let sight = |s: &Scenario| {
            [0, 1].map(|idx| {
                s.room
                    .spatial_frame()
                    .unwrap()
                    .radial_health_line_clear(
                        s.id.entity,
                        s.bots[idx],
                        EYE,
                        [1. + idx as f64 * 2., 3., 9.],
                    )
                    .unwrap()
            })
        };
        let tick = s.start + u32::from(team) * 3 + 1;
        s.room.prepare_spatial_frame(tick).unwrap();
        assert_eq!(sight(&s), [false, false]);
        s.room
            .damage_barrier_or_deployable(ids[0], true, 400., s.bots[0], tick, Duration::ZERO);
        s.room.advance_deployables(tick + 1);
        s.room.prepare_spatial_frame(tick + 1).unwrap();
        assert_eq!(sight(&s), [true, false]);
        s.room.despawn_room_pet(ids[1]);
        s.room.prepare_spatial_frame(tick + 2).unwrap();
        assert_eq!(sight(&s), [true, true]);
    }
}

#[test]
fn blizzard_pulses_stop_affecting_targets_that_leave_the_area() {
    let mut s = Scenario::at(
        pulse_factory(5., -10., "opponent", true, None),
        [(1, [1., 2., 6.]), (1, [1., 2., 10.]), (0, [1., 2., 5.])],
    );
    s.signal(0x34);
    for i in 1..=13 {
        if i == 5 {
            s.move_bot(0, [1., 2., 12.]);
            s.move_bot(1, [1., 2., 5.]);
        }
        if i == 11 {
            s.signal(0x33);
        }
        s.pulse(i);
        if i == 4 {
            assert_eq!(s.healths(), [90., 100., 100.]);
        }
    }
    assert_eq!(s.healths(), [90., 80., 100.]);
}

#[test]
fn idle_chill_stacks_retire_after_the_authored_decay_window_without_another_hit() {
    let mut s = Scenario::status_room([(1, [1., 2., 7.])]);
    let target = s.id.entity;
    s.status(CHILL, s.bots[0], target, false, 1);
    // The fixture supplies a five-frame grace period, refreshed by a new contact.
    s.room.step_status_effects(s.start + 6);
    assert_eq!(s.room.actor_status(target).unwrap().chill_stacks, 1);
    s.status(CHILL, s.bots[0], target, false, 6);
    s.room.step_status_effects(s.start + 11);
    assert_eq!(s.room.actor_status(target).unwrap().chill_stacks, 2);
    s.room.step_status_effects(s.start + 12);
    assert!(
        s.room
            .actor_status(target)
            .is_none_or(|status| status.chill_stacks == 0)
    );
}

#[test]
fn repeated_chilling_projectiles_advance_the_status_catalog_and_freeze_at_threshold() {
    let mut fields = projectile_fields(1, 3., 4.);
    fields["m_6396149F"]["m_modifyHealth"]["m_277A4ECA"] = json!({
        "$":"STU_0E766B33","m_A76A8CF6":format!("0x{CHILL:016X}")
    });
    let mut s = Scenario::status_room_with(
        [(1, [1., 2., 4.])],
        volley_graph(20, fields, true),
        vec![],
        json!([]),
    );
    let target = s.bots[0];
    for i in 1..=5 {
        if i % 2 == 0 {
            s.step(i, 0);
            continue;
        }
        let launch = s.projectile(i, FIRE);
        assert_eq!(launch.flight.direct_effect(), Some(CHILL));
        s.resolve(launch);
        let status = s.room.actor_status(target).unwrap();
        assert_eq!(status.stunned_until.is_some(), i == 5);
    }
    assert_eq!(s.healths(), [88.]);
}

#[test]
fn cleansing_one_frozen_target_does_not_release_the_other_or_block_a_second_freeze() {
    let mut s = Scenario::status_room([(1, [1., 2., 7.]), (0, [2., 2., 3.])]);
    let (caster, ally, player) = (s.bots[0], s.bots[1], s.id.entity);
    for i in 1..=3 {
        s.step(i, 0);
        for victim in [player, ally] {
            s.status(CHILL, caster, victim, false, i);
        }
    }
    for victim in [player, ally] {
        assert_eq!(
            s.room.actor_status(victim).unwrap().stunned_until,
            Some(s.start + 13)
        );
    }
    assert_eq!(s.step(4, FIRE), 0);
    s.room.cleanse_actor_statuses(player, s.start + 5);
    s.room.step_status_effects(s.start + 5);
    s.step(5, 0);
    assert_eq!(s.step(6, FIRE), 1);
    for i in 7..=9 {
        s.step(i, 0);
        s.status(CHILL, caster, player, false, i);
    }
    assert_eq!(
        s.room.actor_status(ally).unwrap().stunned_until,
        Some(s.start + 13)
    );
    assert_eq!(
        s.room.actor_status(player).unwrap().stunned_until,
        Some(s.start + 19)
    );
    assert_eq!(s.step(10, FIRE), 0);
}
