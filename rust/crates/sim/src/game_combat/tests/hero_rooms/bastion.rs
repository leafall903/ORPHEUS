use super::*;
use crate::commands::{FIRE, SECONDARY};
use crate::game_hitscan::{HurtPosture, HurtVolumeCatalog, SkeletalStance, TargetPose};

#[test]
fn recon_and_sentry_volley_cadence_stops_on_release_and_restarts_on_press() {
    for (rate, shots) in [(8., 4), (16., 8)] {
        let mut s = Scenario::at(volley_factory(20, gun(50, rate, 15.), true), []);
        s.step(1, 0);
        let fired: usize = (2..=32).map(|i| s.step(i, FIRE)).sum();
        assert_eq!(fired, shots);
        for i in 33..=48 {
            assert_eq!(s.step(i, 0), 0);
        }
        assert_eq!(s.step(49, FIRE), 1);
        assert_eq!(s.step(50, 0), 0);
        assert_eq!(s.settle(50), 0);
    }
}

#[test]
fn sentry_core_rotates_with_facing_and_reverts_to_the_standing_head() {
    let volumes = json!({"version":1,"bodies":{"0x02":{
        "body":{"lower":0.4,"upper":1.35,"radius":0.35},
        "head":{"lower":1.85,"upper":1.85,"radius":0.18},
        "sentry":{"body":{"lower":0.38,"upper":1.05,"radius":0.56},
            "head":{"lower":0.92,"upper":0.96,"radius":0.22,"forward_offset":-0.48},
            "capsules":[
                {"a":[0.,0.38,0.],"b":[0.,1.05,0.05],"radius":0.56},
                {"a":[0.,0.92,-0.44],"b":[0.,0.96,-0.52],"radius":0.22,"critical":true}
            ]}
    }}});
    let base = HurtVolumeCatalog::from_json(&volumes.to_string())
        .unwrap()
        .pose(
            2,
            TargetPose {
                feet: [0.; 3],
                height: 2.,
                radius: 0.5,
                eye: 1.7,
            },
            false,
        );
    for (yaw, critical) in [(0, true), (32768, false), (0, true)] {
        let stance = SkeletalStance {
            yaw,
            crouched: true,
            head_protected: false,
            speed: 0.,
            posture: HurtPosture::Sentry,
        };
        let pose = base.clone().with_stance(stance);
        let core = [0., 0.94, -3.];
        let head = [0., 1.85, -3.];
        assert_eq!(pose.contact(core, FORWARD, 10., 0.).unwrap().head, critical);
        assert!(pose.contact(head, FORWARD, 10., 0.).is_none());
        let recon = pose.with_stance(SkeletalStance {
            posture: HurtPosture::Standard,
            crouched: false,
            ..stance
        });
        assert!(!recon.contact(core, FORWARD, 10., 0.).unwrap().head);
        assert!(recon.contact(head, FORWARD, 10., 0.).unwrap().head);
    }
}

fn ironclad() -> Scenario {
    let graph = graph(
        42,
        vec![
            entry(1..3),
            button_node(1, 35, json!([[3, "m_beginPlug"]])),
            button_node(2, 20, json!([[3, "m_F198FD3A"]])),
            modifier(3, INCOMING, 0.8),
        ],
    );
    Scenario::at(factory(graph, json!([])), [(1, [1., 2., 6.])])
}

#[test]
fn ironclad_damage_reduction_is_removed_on_transform_exit() {
    let mut s = ironclad();
    for (offset, buttons, expected) in [(1, 0, 150.), (2, 8, 110.), (3, 0, 70.), (4, FIRE, 20.)] {
        s.step(offset, buttons);
        s.hit(offset, 50.);
        assert!((s.hp() - expected).abs() < 1e-5, "+{offset} {}", s.hp());
        assert!(!s.room.actor_is_cc_immune(s.id.entity, s.start + offset));
    }
}

#[test]
fn repair_respects_anti_heal_caps_at_max_and_cancels_without_a_late_tick() {
    let mut s = Scenario::at(self_heal_factory(25.), [(1, [1., 2., 6.])]);
    s.hit(0, 40.);
    s.room
        .actor_status_mut(s.id.entity)
        .unwrap()
        .anti_heal_until = Some(s.start + 7);
    s.signal(0x34);
    for i in 1..=14 {
        if i == 11 {
            s.signal(0x33);
            s.hit(i, 50.);
        }
        s.pulse(i);
        assert_eq!(
            s.hp(),
            match i {
                1..=6 => 160.,
                7..=9 => 185.,
                10 => 200.,
                _ => 150.,
            },
            "+{i}"
        );
    }
}

#[test]
fn tank_shell_applies_direct_and_radial_damage_once_and_spares_allies() {
    let mut s = Scenario::at(
        crate::script_player::fixture_projectile_factory(10.),
        [
            (1, [1., 2., 10.]),
            (1, [2.6, 2., 10.]),
            (0, [0., 2., 10.]),
            (1, [5., 2., 10.]),
        ],
    );
    let flight = s.projectile(1, SECONDARY);
    assert_eq!(s.healths(), [100.; 4]);
    let hits = s.resolve(flight);
    let hp = s.healths();
    assert_eq!(hp[0], 10., "{hp:?}");
    assert!(hp[1] > 20. && hp[1] < 60.);
    assert_eq!(hp[2..], [100., 100.]);
    assert_eq!(
        hits.iter()
            .filter(|h| h.damage.target_facts.target == s.bots[0])
            .map(|h| h.damage.amount)
            .sum::<f64>(),
        90.
    );
}

#[test]
fn consecutive_transform_cycles_neither_stack_resistance_nor_transfer_it_to_a_new_body() {
    let mut s = ironclad();
    s.step(1, 0);
    for cycle in 0..3 {
        let start = cycle * 4 + 2;
        let hp = s.hp();
        s.step(start, 8);
        s.hit(start, 10.);
        assert!((s.hp() - (hp - 8.)).abs() < 1e-5);
        s.step(start + 1, 0);
        s.step(start + 2, FIRE);
        s.hit(start + 2, 10.);
        assert!((s.hp() - (hp - 18.)).abs() < 1e-5);
        s.step(start + 3, 0);
    }
    s.step(14, 8);
    s.hit(14, 10.);
    assert!((s.hp() - 138.).abs() < 1e-5);
    s.replace_body(15);
    s.hit(16, 10.);
    assert_eq!(s.hp(), 190.);
}
