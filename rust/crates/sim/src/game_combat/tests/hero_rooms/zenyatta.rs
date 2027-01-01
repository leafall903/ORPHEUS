use super::*;

#[test]
fn destruction_orb_hits_only_the_first_enemy_in_the_lane() {
    let mut s = Scenario::at(
        volley_factory(20, projectile_fields(1, 1., 48.), true),
        [(0, [1., 2., 5.]), (1, [1., 2., 11.]), (1, [1., 2., 13.])],
    );
    let orb = s.projectile(1, crate::commands::FIRE);
    let hits = s.resolve(orb);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].damage.target_facts.target, s.bots[1]);
    assert_eq!(s.healths(), [100., 52., 100.]);
}

#[test]
fn charged_volley_waits_for_release_and_emits_each_of_five_projectiles_once() {
    let mut graph = volley_graph(29, projectile_fields(5, 16., 48.), false);
    let input = &mut graph["nodes"][1]["fields"];
    input["m_onComingUpPlug"] = input["m_onGoingDownPlug"].take();
    input["m_onGoingDownPlug"] = json!({"$":"Plug","links":[]});
    let mut s = Scenario::at(factory(graph, json!([])), []);
    for i in 1..=30 {
        assert_eq!(s.step(i, crate::commands::SECONDARY), 0);
    }
    let mut emitted = vec![];
    for i in 31..=65 {
        for shot in s.shots(i, 0) {
            let PosedShot::Projectile(orb) = shot else {
                panic!("unexpected hitscan")
            };
            assert_eq!(orb.ballistics.direct.unwrap().amount, 48.);
            emitted.push(i);
        }
    }
    assert_eq!(emitted.len(), 5);
    assert_eq!(emitted[0], 31);
    assert!(emitted.windows(2).all(|pair| pair[1] > pair[0]));
}

const DISCORD: u64 = 0x0580_0000_0000_00d0;
const HARMONY: u64 = 0x0580_0000_0000_00d1;

fn orbs() -> Scenario {
    let mut interval = fixture!("script-interval-health")["input"]["bundle"].take();
    let mut harmony = interval["graphs"][0].take();
    harmony["index"] = json!(209);
    harmony["nodes"].as_array_mut().unwrap().truncate(3);
    harmony["nodes"][1]["fields"]["delta"] = json!(8.);
    harmony["nodes"][2]["class"] = json!("STUStatescriptEntry");
    harmony["nodes"][2]["fields"] = json!({"m_outPlug":{"$":"Plug","links":[[0,"m_beginPlug"]]}});
    harmony["nodes"][2]
        .as_object_mut()
        .unwrap()
        .remove("room_message_entry");
    harmony["entries"] = json!([2]);
    harmony["items"] = json!(3);
    let discord = modifier_graph(208, &[(INCOMING, 1.25)]);
    Scenario::status_room_with(
        [(1, [1., 2., 7.]), (0, [2., 2., 5.])],
        volley_graph(20, gun(1, 8., 20.), true),
        vec![discord, harmony],
        interval["authored_classes"].take(),
    )
}

fn orb(s: &mut Scenario, effect: u64, attach: bool) {
    let owner = s.id.entity;
    let source = if effect == DISCORD {
        s.bots[0]
    } else {
        s.bots[1]
    };
    let site = crate::script_init::Site {
        entity: source,
        ..SCRIPT_RAY_SITE
    };
    let frame = s.room.spatial_frame().unwrap();
    let mut messages = RoomScriptRequests::default();
    if attach {
        assert!(messages.queue_attach_aura_status(&frame, owner, site, effect, Default::default()));
    } else {
        assert!(messages.queue_detach_aura_status(&frame, owner, site, effect));
    }
    let tick = s.room.player_body(s.id).unwrap().frame;
    s.room
        .settle_test_script_requests(source, messages.take(), tick)
        .unwrap();
}

#[test]
fn discord_does_not_stack_and_detaching_restores_incoming_damage() {
    let mut s = orbs();
    s.hit(0, 20.);
    orb(&mut s, DISCORD, true);
    orb(&mut s, DISCORD, true);
    s.step(1, 0);
    s.hit(1, 20.);
    assert_eq!(s.hp(), 155.);
    orb(&mut s, DISCORD, false);
    s.step(2, 0);
    s.hit(2, 20.);
    assert_eq!(s.hp(), 135.);
}

#[test]
fn harmony_survives_hostile_cleanse_respects_anti_heal_and_ends_on_detach() {
    let mut s = orbs();
    s.hit(0, 100.);
    orb(&mut s, HARMONY, true);
    orb(&mut s, HARMONY, true);
    orb(&mut s, DISCORD, true);
    for i in 1..=13 {
        if i == 4 {
            s.room.cleanse_actor_statuses(s.id.entity, s.start + i);
            s.room.step_status_effects(s.start + i);
            s.hit(i, 20.);
        }
        if i == 5 {
            s.room
                .actor_status_mut(s.id.entity)
                .unwrap()
                .anti_heal_until = Some(s.start + 8);
        }
        if i == 11 {
            orb(&mut s, HARMONY, false);
        }
        s.pulse(i);
        if i == 4 {
            assert_eq!(s.hp(), 88.);
        }
        if i == 7 {
            assert_eq!(s.hp(), 88.);
        }
    }
    assert_eq!(s.hp(), 96.);
}

#[test]
fn transcendence_tracks_moving_allies_without_granting_them_caster_immunity() {
    let contract = fixture!("transcendence-aura");
    let radius = contract["radius"].as_f64().unwrap();
    let damage = contract["damage_probe"].as_f64().unwrap();
    let amount = contract["healing_per_second"].as_f64().unwrap()
        * 3.
        * crate::game_clock::TICK_PERIOD.as_secs_f64();
    let duration = (contract["seconds"].as_f64().unwrap()
        / crate::game_clock::TICK_PERIOD.as_secs_f64())
    .round() as u32;
    let mut s = Scenario::at(
        pulse_factory(radius, amount, "ally", true, None),
        [(1, [1., 2., 5.]), (0, [1., 2., 6.]), (0, [1., 2., 18.])],
    );
    for index in 0..3 {
        s.change(0, s.bots[index], 0, HealthEffect::Damage(60.));
    }
    s.room
        .actor_status_mut(s.id.entity)
        .unwrap()
        .invulnerable_until = Some(s.start + duration);
    s.signal(0x34);
    for i in 1..=duration {
        if i == 5 {
            s.hit(i, damage);
            assert_eq!(s.hp(), 200.);
            assert_eq!(
                s.change(s.bots[0], s.bots[1], i, HealthEffect::Damage(damage)),
                -damage
            );
            s.move_bot(1, [1., 2., 17.]);
            s.move_bot(2, [1., 2., 6.]);
        }
        if i == duration {
            s.signal(0x33);
        }
        s.pulse(i);
        if i == 4 {
            assert!((s.healths()[1] - 40. - amount).abs() < 1e-5);
            assert_eq!(s.healths()[2], 40.);
        }
    }
    assert_eq!(s.healths()[0], 40.);
    assert!((s.healths()[1] - (40. + amount - damage)).abs() < 1e-5);
    assert_eq!(s.healths()[2], 100.);
    s.hit(duration, damage);
    assert_eq!(s.hp(), 200. - damage);
    s.change(s.bots[0], s.bots[2], duration, HealthEffect::Damage(damage));
    for i in 1..=4 {
        s.pulse(duration + i);
    }
    assert_eq!(s.healths()[2], 100. - damage);
}

#[test]
fn a_new_body_on_the_same_wire_inherits_neither_discord_nor_harmony_ticks() {
    let mut s = orbs();
    orb(&mut s, DISCORD, true);
    orb(&mut s, HARMONY, true);
    s.step(1, 0);
    s.hit(1, 20.);
    assert_eq!(s.hp(), 175.);
    for i in 2..=5 {
        s.pulse(i);
    }
    assert_eq!(s.hp(), 183.);
    s.replace_body(6);
    s.hit(7, 20.);
    for i in 7..=19 {
        s.pulse(i);
        assert_eq!(s.hp(), 180., "+{i}");
    }
}
