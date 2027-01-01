use super::*;
use crate::{commands::FIRE, mover::VelocityChange, script_init::VelocityAxis};

fn rocket(knockback: bool) -> PlayerBodyFactory {
    let mut fields = projectile_fields(1, 1., if knockback { 0. } else { 30. });
    let blast = if knockback {
        json!({"m_amount":0.,"m_E33EFEE1":12.,"m_10399AE7":5.})
    } else {
        json!({"m_amount":60.})
    };
    fields["m_D2D11CE9"] = json!({
        "m_modifyHealth":blast,"m_8A3E3883":0.5,
        "m_0D30E40C":[{"m_radius":1,"m_B399CACB":1},{"m_radius":3,"m_B399CACB":0.25}]
    });
    volley_factory(if knockback { 36 } else { 20 }, fields, true)
}

#[test]
fn rocket_contacts_once_at_close_range_deals_scaled_self_damage_and_excludes_allies() {
    let mut s = Scenario::at(
        rocket(false),
        [(1, [1., 2., 4.]), (0, [1., 2., 4.]), (1, [1., 2., 8.])],
    );
    let launch = s.projectile(1, FIRE);
    assert_eq!(s.hp(), 200.);
    let hits = s.resolve(launch);
    assert_eq!(s.healths(), [10., 100., 100.]);
    assert_eq!(s.hp(), 170.);
    // Self damage updates health without crediting an enemy hit.
    assert!(!hits.is_empty());
    assert!(
        hits.iter()
            .all(|h| h.damage.target_facts.target == s.bots[0])
    );
    assert_eq!(hits.iter().map(|h| h.damage.amount).sum::<f64>(), 90.);
}

#[test]
fn rocket_keeps_flying_after_a_dodge_then_detonates_at_the_new_point_of_contact() {
    let mut s = Scenario::at(
        rocket(false),
        [(1, [1., 2., 11.]), (1, [1., 2., 20.]), (1, [3., 2., 20.])],
    );
    let launch = s.projectile(1, FIRE);
    let (ended, hits) = s.fly(1, vec![launch]);
    assert!(ended.is_empty() && hits.is_empty());
    s.move_bot(0, [6., 2., 11.]);
    let mut impacts = 0;
    for i in 2..=30 {
        let (ended, _) = s.fly(i, vec![]);
        if !ended.is_empty() {
            assert!(matches!(
                ended.as_slice(),
                [FlightOutcome::Ended { impact: true, .. }]
            ));
            impacts += 1;
        }
    }
    assert_eq!(impacts, 1);
    let hp = s.healths();
    assert_eq!(hp[..2], [100., 10.]);
    assert!(hp[2] > 40. && hp[2] < 85.);
    assert_eq!(s.hp(), 200.);
}

#[test]
fn concussion_blast_displaces_only_susceptible_targets_without_health_loss() {
    let mut s = Scenario::at(
        rocket(true),
        [
            (1, [1., 2., 10.]),
            (1, [2.5, 2., 10.]),
            (1, [-0.5, 2., 10.]),
            (0, [2., 2., 10.]),
        ],
    );
    s.room.actor_status_mut(s.bots[2]).unwrap().cc_immune_until = Some(s.start + 100);
    let launch = s.projectile(1, 0x10);
    s.resolve(launch);
    assert_eq!(s.healths(), [100.; 4]);
    let impulses = &s.room.services().combat_impulse_trace;
    assert_eq!(impulses.len(), 2, "{impulses:?}");
    assert!(
        impulses
            .iter()
            .any(|(w, _, v)| *w == s.bots[0] && v[1] > 0.)
    );
    assert!(
        impulses
            .iter()
            .any(|(w, _, v)| *w == s.bots[1] && v[0] > 0.)
    );
}

#[test]
fn jump_jet_transitions_to_capped_hover_and_free_fall_on_release() {
    let mut s = Scenario::at(launch_factory(35, [0., 12., 2.]), []);
    s.motion(1, 0);
    s.motion(2, 8);
    let (pos, velocity) = s.motion(3, 0);
    assert!(velocity[1] >= 11.);
    for i in 4..=12 {
        let body = s.room.player_body_mut(s.id).unwrap();
        let frame = s.start + i;
        body.mover
            .queue_script_velocity_change(frame, VelocityChange::Delta([0., 1., 0.]), false);
        body.mover.queue_script_velocity_change(
            frame,
            VelocityChange::CapAxisSpeed {
                axis: VelocityAxis::VerticalUp,
                max: 5.5,
            },
            false,
        );
        let (hover, v) = s.motion(i, crate::commands::JUMP);
        assert!(hover[1] > pos[1] && (v[1] - 5.5).abs() < 0.01, "{i} {v:?}");
    }
    let mut speed = 5.5;
    for i in 13..=40 {
        let (_, v) = s.motion(i, 0);
        assert!(v[1] < speed);
        speed = v[1];
    }
    assert!(speed < 0.);
}

#[test]
fn barrage_fires_a_finite_projectile_sequence_and_release_aborts_remaining_shots() {
    for (release, expected) in [(9, 3), (35, 6)] {
        let mut s = Scenario::at(volley_factory(37, projectile_fields(6, 16., 12.), true), []);
        let mut frames = vec![];
        for i in 1..=40 {
            for shot in s.shots(i, if i < release { 0x20 } else { 0 }) {
                assert!(matches!(shot, PosedShot::Projectile(_)));
                frames.push(i);
            }
        }
        assert_eq!(frames.len(), expected, "{frames:?}");
        assert!(frames.windows(2).all(|pair| pair[1] > pair[0]));
        assert!(frames.iter().all(|&i| i < release));
    }
}

#[test]
fn rocket_is_consumed_by_the_first_hostile_barrier_and_passes_an_allied_one() {
    for team in [0, 1] {
        let mut s = Scenario::at(rocket(false), [(1, [1., 2., 14.])]);
        let owner = if team == 0 { s.id.entity } else { s.bots[0] };
        let panel = 0xc008_7211;
        s.room.spawn_room_pet(
            owner,
            team,
            panel,
            0x0400_0000_0000_7212,
            Some(owner),
            [1., 2., 6.],
            0,
            Some(500.),
            None,
            s.start,
        );
        let launch = s.projectile(1, FIRE);
        let hits = s.resolve(launch);
        if team == 1 {
            assert!(hits.is_empty());
            assert_eq!(s.healths(), [100.]);
            assert!(s.room.pet(panel).unwrap().vitals.as_ref().unwrap().total() < 500.);
        } else {
            assert!(!hits.is_empty());
            assert_eq!(s.healths(), [10.]);
            assert_eq!(
                s.room.pet(panel).unwrap().vitals.as_ref().unwrap().total(),
                500.
            );
        }
    }
}

#[test]
fn a_rocket_in_flight_retires_with_its_shooter_before_the_wire_is_reused() {
    let mut s = Scenario::at(rocket(false), [(1, [1., 2., 12.])]);
    let launch = s.projectile(1, FIRE);
    let (ended, hits) = s.fly(1, vec![launch]);
    assert!(ended.is_empty() && hits.is_empty());
    let mut flights = s.room.world.query::<&AdmittedFlight>();
    assert_eq!(flights.iter(&s.room.world).count(), 1);
    s.replace_body(2);
    assert_eq!(flights.iter(&s.room.world).count(), 0);
    for i in 3..=30 {
        let (ended, hits) = s.fly(i, vec![]);
        assert!(ended.is_empty() && hits.is_empty());
    }
    assert_eq!(s.healths(), [100.]);
}
