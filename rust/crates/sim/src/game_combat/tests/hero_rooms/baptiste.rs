use super::*;
use crate::commands::{FIRE, SECONDARY};

#[test]
fn burst_rifle_finishes_each_three_round_burst_after_a_short_press() {
    let mut s = Scenario::at(
        volley_factory(20, gun(3, 16., 20.), false),
        [(1, [1., 2., 8.])],
    );
    let mut frames = Vec::new();
    for i in 1..=30 {
        for shot in s.shots(i, if matches!(i, 1 | 16) { FIRE } else { 0 }) {
            let PosedShot::Hitscan(ray) = shot else {
                panic!("expected hitscan")
            };
            frames.push(i);
            s.shoot(i, EYE, ray.reach, ray.hit, HitTargetPolicy::default());
        }
    }
    assert_eq!(frames, [1, 4, 8, 16, 19, 23]);
    assert_eq!(s.healths(), [0.]);
}

#[test]
fn healing_grenade_splashes_wounded_allies_only_and_honors_anti_heal() {
    let mut fields = projectile_fields(1, 1., 0.);
    fields["m_D2D11CE9"] = json!({"m_modifyHealth":{"m_amount":40.,"m_93CDFD2F":0},
        "m_0D30E40C":[{"m_radius":3,"m_B399CACB":1}]});
    let mut s = Scenario::at(
        volley_factory(29, fields, true),
        [
            (0, [1., 2., 10.]),
            (0, [2., 2., 10.]),
            (1, [0., 2., 10.]),
            (0, [5., 2., 10.]),
            (0, [0., 2., 11.]),
        ],
    );
    for idx in 0..s.bots.len() {
        s.change(
            0,
            s.bots[idx],
            0,
            HealthEffect::Damage(if idx == 1 { 15. } else { 60. }),
        );
    }
    s.room.actor_status_mut(s.bots[4]).unwrap().anti_heal_until = Some(s.start + 50);
    let launch = s.projectile(1, SECONDARY);
    assert!(launch.flight.target_policy().healing);
    let hits = s.resolve(launch);
    assert!(hits.is_empty());
    assert_eq!(s.healths(), [80., 100., 40., 40., 40.]);
    let mut feedback = s.healing_feedback();
    feedback.sort_by_key(|e| e.0);
    assert_eq!(feedback, [(s.bots[0], 40., false), (s.bots[1], 15., true)]);
    assert!(s.healing_feedback().is_empty());
}

#[test]
fn regenerative_burst_ticks_heal_wounded_targets_cap_and_expire() {
    let mut s = Scenario::at(
        pulse_factory(10., 15., "ally", true, Some(15.)),
        [
            (0, [1., 2., 8.]),
            (1, [1., 2., 6.]),
            (0, [1., 2., 16.]),
            (0, [1., 2., 7.]),
        ],
    );
    for i in 0..4 {
        s.change(0, s.bots[i], 0, HealthEffect::Damage(35.));
    }
    s.hit(0, 80.);
    s.room.actor_status_mut(s.bots[3]).unwrap().anti_heal_until = Some(s.start + 8);
    s.signal(0x34);
    for i in 1..=14 {
        if i == 11 {
            s.signal(0x33);
        }
        s.pulse(i);
    }
    assert_eq!(s.healths(), [100., 65., 65., 80.]);
    assert_eq!(s.hp(), 165.);
}

fn field() -> Scenario {
    let contract = fixture!("baptiste-authored-health-floor");
    let mut graph = modifier_graph(210, &[(INCOMING, 1.)]);
    let stack = &mut graph["nodes"][1];
    stack["class"] = json!("STUStatescriptStateStack");
    stack["fields"] = json!({
        "m_2BBEEAB8":true,
        "m_out_Var":{"$":"STUConfigVarDynamic","m_identifier":contract["floor_variable"],"m_60DB8F99":true},
        "m_value":{"$":"STUConfigVarFloat","m_value":200.*contract["fraction"].as_f64().unwrap()}
    });
    Scenario::status_room_with(
        [(1, [1., 2., 7.]), (0, [2., 2., 6.])],
        volley_graph(20, gun(1, 8., 20.), true),
        vec![graph],
        json!([]),
    )
}

#[test]
fn immortality_field_floor_survives_repeated_lethal_hits_and_clears_at_exact_expiry() {
    let mut s = field();
    let owner = s.id.entity;
    let ally = s.bots[1];
    assert_eq!(s.room.actor_minimum_health(owner), None);
    assert!(
        s.room
            .attach_timed_recipient_effect(ally, owner, 0x0580_0000_0000_00d2, s.start, 5)
    );
    assert_eq!(s.room.actor_minimum_health(owner), Some(20.));
    assert_eq!(s.room.actor_minimum_health(s.bots[0]), None);
    for tick in 1..=4 {
        s.room.step_status_effects(s.start + tick);
        s.hit(tick, 300.);
        assert_eq!(s.hp(), 20.);
        assert!(!s.room.actor_is_invulnerable(owner, s.start + tick));
        if tick == 2 {
            assert_eq!(s.change(ally, owner, tick, HealthEffect::Heal(30.)), 30.);
        }
    }
    s.room.step_status_effects(s.start + 5);
    assert_eq!(s.room.actor_minimum_health(owner), None);
    s.hit(5, 20.);
    assert_eq!(s.hp(), 0.);
}

#[test]
fn leaving_the_field_drops_the_floor_and_boundary_death_ignores_it() {
    for boundary in [false, true] {
        let mut s = field();
        let (owner, ally) = (s.id.entity, s.bots[1]);
        let site = crate::script_init::Site {
            entity: ally,
            ..SCRIPT_RAY_SITE
        };
        let effect = 0x0580_0000_0000_00d2;
        s.room.attach_aura_status_script(ally, site, owner, effect);
        assert_eq!(s.room.actor_minimum_health(owner), Some(20.));
        if boundary {
            let outcome = s
                .room
                .apply_boundary_death(
                    owner,
                    Death {
                        frame: s.start + 1,
                        killer: 0,
                        time: 0.,
                    },
                    Duration::ZERO,
                )
                .unwrap()
                .unwrap();
            assert!(outcome.killed);
        } else {
            s.room.detach_aura_status_script(ally, site, owner, effect);
            assert_eq!(s.room.actor_minimum_health(owner), None);
            s.hit(1, 999.);
        }
        assert_eq!(s.hp(), 0.);
    }
}

#[test]
fn exo_boot_impulse_scales_with_the_supplied_charge_and_does_not_repeat_while_held() {
    let mut speeds = vec![];
    for charge in [4., 9., 14.] {
        let mut s = Scenario::at(launch_factory(11, [0., charge, 0.]), []);
        s.motion(1, crate::commands::CROUCH);
        s.motion(2, crate::commands::JUMP);
        let (_, v) = s.motion(3, crate::commands::JUMP);
        assert!((v[1] - charge).abs() < 0.01);
        assert!(s.motion(4, crate::commands::JUMP).1[1] < v[1]);
        speeds.push(v[1]);
    }
    assert!(speeds.windows(2).all(|pair| pair[1] > pair[0]));
}

fn matrix(s: &mut Scenario, team: u8, position: Vec3) -> u32 {
    let contract = fixture!("ray-amplification-surface");
    let surface = &contract["surface"];
    let modifiers = &contract["modifiers"];
    let def = surface["definition"].as_str().unwrap();
    let graph_id = surface["graph"].as_u64().unwrap() as u32;
    let mut graph = modifier_graph(graph_id, &[(OUTGOING, 2.), ("0x0D80000000000319", 2.)]);
    for pos in 1..=2 {
        graph["nodes"][pos]["fields"]["m_5CFFCBAE"] = modifiers["excluded_tags"].clone();
    }
    let bundle = json!({"version":1,"missing":[],"bodies":{},"graphs":[graph],
        "entities":{def:{"name":"Fixture","weapons":[],"graphs":[{"graph":graph_id,"m_75408640":0}],
            "components":["STUStatescriptComponent","STUPetComponent","STURayCastReceiverComponent"],
            "raycast_receiver":{"model":"000000007101.00C","resource":"000000007102.098",
                "triangles":surface["triangles"],"default_flags":surface["default_flags"],
                "overrides":[{"queries":[surface["query"]],"m_8EB25F67":1,"m_C258455A":1}]}
        }}
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    s.room.set_script_graphs(graphs, PRACTICE_RANGE_MODE);
    let panel = 0xc008_7110;
    let owner = if team == 0 { s.id.entity } else { s.bots[0] };
    s.room.spawn_room_pet(
        owner,
        team,
        panel,
        orpheus_core::parse_guid(def).unwrap(),
        None,
        position,
        0,
        None,
        None,
        s.start,
    );
    assert!(s.room.pet(panel).unwrap().component.is_some());
    panel
}

#[test]
fn amplification_matrix_requires_a_friendly_crossing_and_drops_excluded_damage_tags() {
    for (team, pos, excluded, damage) in [
        (0, [1., 2., 7.], false, 40.),
        (1, [1., 2., 7.], false, 20.),
        (0, [1., 2., 15.], false, 20.),
        (0, [5., 2., 7.], false, 20.),
        (0, [1., 2., 7.], true, 20.),
    ] {
        let mut s = Scenario::combat([(1, [1., 2., 11.])]);
        let panel = matrix(&mut s, team, pos);
        let mut hit = round(20.);
        if excluded {
            assert!(hit.tags.push(0x0d80_0000_0000_3fce));
        }
        s.shoot(1, EYE, 50., hit, HitTargetPolicy::default());
        assert_eq!(
            s.healths(),
            [100. - damage],
            "team {team}, {pos:?}, excluded {excluded}"
        );
        s.room.despawn_room_pet(panel);
        s.shoot(2, EYE, 50., hit, HitTargetPolicy::default());
        assert_eq!(s.healths(), [80. - damage]);
    }
}

#[test]
fn matrix_crossing_amplifies_healing_and_a_projectile_once_across_multiple_frames() {
    for healing in [true, false] {
        let team = u8::from(!healing);
        let mut s = Scenario::at(
            volley_factory(20, projectile_fields(1, 1., 20.), true),
            [(team, [1., 2., 11.])],
        );
        matrix(&mut s, 0, [1., 2., 7.]);
        if healing {
            s.change(0, s.bots[0], 0, HealthEffect::Damage(80.));
            let policy = HitTargetPolicy {
                healing: true,
                affects_allies: true,
                affects_enemies: false,
                status_effect: None,
            };
            assert!(s.shoot(1, EYE, 50., round(20.), policy).is_none());
        } else {
            let flight = s.projectile(1, FIRE);
            s.resolve(flight);
        }
        assert_eq!(s.healths(), [60.], "healing={healing}");
    }
}

#[test]
fn field_reentry_protects_again_but_the_floor_does_not_survive_body_replacement() {
    let mut s = field();
    let (owner, ally) = (s.id.entity, s.bots[1]);
    let site = crate::script_init::Site {
        entity: ally,
        ..SCRIPT_RAY_SITE
    };
    let effect = 0x0580_0000_0000_00d2;
    s.room.attach_aura_status_script(ally, site, owner, effect);
    s.hit(1, 999.);
    assert_eq!(s.hp(), 20.);
    s.room.detach_aura_status_script(ally, site, owner, effect);
    assert_eq!(s.room.actor_minimum_health(owner), None);
    s.room.attach_aura_status_script(ally, site, owner, effect);
    s.hit(2, 999.);
    assert_eq!(s.room.actor_minimum_health(owner), Some(20.));
    assert_eq!(s.hp(), 20.);
    s.replace_body(3);
    assert_eq!(s.room.actor_minimum_health(owner), None);
    s.hit(4, 999.);
    assert_eq!(s.hp(), 0.);
}
