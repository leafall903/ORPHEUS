use super::observe::{self, Observed, Owned};
use super::*;
use crate::{combat_roundtrip_schemas, wire_client::apply_world_frame_payload};
use orpheus::{game_combat_messages::CombatNotice, world::frame};

fn actor(entity: u32, team: u8) -> Actor {
    Actor {
        entity,
        generation: 1,
        team,
        hero_guid: 100 + u64::from(entity),
        position: [0., 2., entity as f32],
        yaw: 0,
        pitch: 0,
        health: 100.,
        max_health: 200.,
        alive: true,
        buttons: 0,
        invulnerable: false,
        cc_immune: false,
        stunned: false,
        sleeping: false,
        anti_heal: false,
        incoming_damage_mult: 1.,
        script_active: true,
        ult_charge: Some(100.),
    }
}

fn baseline() -> View {
    View {
        caster: actor(1, 0),
        ally: actor(2, 0),
        enemy: actor(3, 1),
    }
}

fn turn(key: Key) -> Observed {
    let mut start = baseline();
    start.caster.buttons = u32::from(key.mask());
    let mut released = baseline();
    if key == Key::Ultimate {
        released.caster.ult_charge = Some(0.);
    }
    let mut seen = Observed {
        samples: vec![start, released],
        ..Observed::default()
    };
    seen.delivery.animation = 1;
    seen
}

fn deliver(w: &mut WireTelemetry, tick: u32, notice: CombatNotice) {
    let schemas = combat_roundtrip_schemas();
    let bytes = frame(
        tick,
        tick - 1,
        &[(1, notice.encode(&schemas).unwrap())],
        &[],
        &[],
    )
    .unwrap();
    apply_world_frame_payload(w, &schemas, &bytes).unwrap();
}

#[test]
fn client_rounds_cover_every_catalog_slot_and_each_input_has_a_release() {
    let catalog: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/conformance/v2/cases/heroes_32_slots_v2.json"
    ))
    .unwrap();
    let rounds = rounds().unwrap();
    let mut ids = BTreeSet::new();
    let mut count = 0;
    for r in rounds {
        let hero = crate::roster::hero_guid(&r.hero);
        assert!(ids.insert(hero));
        let declared: BTreeSet<_> = catalog["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| {
                row["polarity"] == "positive"
                    && row["hero"] == crate::l3_client::hero_guid_hex(hero)
            })
            .map(|row| row["slot"].as_str().unwrap())
            .collect();
        assert!(!declared.is_empty(), "{}", r.id());
        count += declared.len();
        let mut tested = BTreeSet::new();
        for cast in std::iter::once(Cast(Key::Primary, r.primary, 75)).chain(r.casts) {
            tested.insert(format!("{:?}", cast.0).to_ascii_lowercase());
            assert_eq!(cast.buttons(0), cast.0.mask());
            assert_eq!(cast.buttons(cast.2 - 1), 0);
            if cast.1.needs_confirm() {
                assert_eq!(cast.buttons(20), 0);
                assert_eq!(cast.buttons(30), Key::Primary.mask());
            }
            // Accepted input and a generic animation alone must never pass.
            assert!(turn(cast.0).check(baseline(), cast).is_err());
        }
        for name in declared {
            assert!(tested.contains(name), "{} {name}", r.hero);
        }
    }
    assert_eq!((ids.len(), count), (10, 41));
}

#[test]
fn rejects_wrong_hero_team_identity_and_unobserved_input() {
    let b = baseline();
    b.validate(101).unwrap();
    assert!(b.validate(102).is_err());
    let mut wrong = b;
    wrong.ally.team = 1;
    assert!(wrong.validate(101).is_err());
    wrong = b;
    wrong.enemy.entity = wrong.ally.entity;
    assert!(wrong.validate(101).is_err());
    let mut seen = turn(Key::Primary);
    let cast = Cast(Key::Primary, Effect::Damage, 75);
    seen.samples[1].enemy.health = 92.;
    assert!(seen.check(b, cast).is_err());
    seen.delivery.hit = true;
    seen.check(b, cast).unwrap();
    seen.samples[1].enemy.entity = 55;
    assert!(seen.check(b, cast).is_err());
    seen.samples[1].enemy.entity = b.enemy.entity;
    seen.samples[1].enemy.generation += 1;
    assert!(seen.check(b, cast).is_err());
    seen.samples[1].enemy = b.enemy;
    seen.samples[1].enemy.health -= 8.;
    seen.samples[0].caster.buttons = 0;
    assert!(seen.check(b, cast).is_err());
}

#[test]
fn healing_confirm_and_audio_event_roundtrip_without_elimination_or_ghost_feedback() {
    let (mut caster, mut ally, enemy) = (
        WireTelemetry::default(),
        WireTelemetry::default(),
        WireTelemetry::default(),
    );
    let b = baseline();
    let cast = Cast(Key::Primary, Effect::Heal, 80);
    let mut seen = turn(cast.0);
    seen.samples[1].ally.health = 140.;
    ally.entities.entry(1).or_default().anim_chunks = 2;
    for i in 1..=4 {
        deliver(
            &mut caster,
            i * 2,
            CombatNotice::HealConfirm {
                target: 2,
                amount: 10.,
                shot_frame: i,
            },
        );
        if i == 1 {
            seen.delivery = observe::delivery(b, Some(&caster), &ally, &enemy, (0, 0));
            assert!(seen.check(b, cast).is_err());
        }
        deliver(
            &mut caster,
            i * 2 + 1,
            CombatNotice::HealEvent {
                healer: 1,
                target: 2,
                amount: 10.,
                full: false,
                loadout: 0,
            },
        );
    }
    assert_eq!(
        caster.heal_confirms.iter().map(|h| h.amount).sum::<u64>(),
        40
    );
    assert_eq!(caster.heal_events.iter().map(|h| h.amount).sum::<u64>(), 40);
    assert!(caster.hits.is_empty() && caster.deaths.is_empty() && caster.eliminations.is_empty());
    seen.delivery = observe::delivery(b, Some(&caster), &ally, &enemy, (0, 0));
    seen.check(b, cast).unwrap();
    deliver(
        &mut caster,
        11,
        CombatNotice::Elimination {
            killer: 1,
            victim: 2,
            loadout: 0,
            fire: 1,
            assist: false,
        },
    );
    seen.delivery = observe::delivery(b, Some(&caster), &ally, &enemy, (0, 0));
    assert!(seen.check(b, cast).is_err());
    caster.clear_events();
    assert!(!observe::delivery(b, Some(&caster), &ally, &enemy, (0, 0)).healed);
}

#[test]
fn ultimate_needs_spent_charge_and_current_speaker_for_all_three_listeners() {
    let [mut caster, mut ally, mut enemy] = std::array::from_fn(|_| WireTelemetry::default());
    let b = baseline();
    let cast = Cast(Key::Ultimate, Effect::AreaDamage, 100);
    let mut seen = turn(cast.0);
    seen.samples[1].enemy.health = 80.;
    ally.entities.entry(1).or_default().anim_chunks = 1;
    deliver(
        &mut caster,
        1,
        CombatNotice::Hit {
            target: 3,
            dealt: 20.,
            critical: false,
            killed: false,
            shot_frame: 1,
        },
    );
    let voice = |speaker, listener| CombatNotice::Voice {
        anchor: speaker,
        speaker,
        listener,
        stimulus: 11,
        line: 12,
    };
    deliver(&mut caster, 2, voice(1, 1));
    deliver(&mut ally, 2, voice(1, 2));
    deliver(&mut enemy, 2, voice(2, 3));
    seen.delivery = observe::delivery(b, Some(&caster), &ally, &enemy, (0, 0));
    assert!(seen.check(b, cast).is_err());
    deliver(&mut enemy, 3, voice(1, 3));
    seen.delivery = observe::delivery(b, Some(&caster), &ally, &enemy, (0, 0));
    seen.check(b, cast).unwrap();
    seen.samples[1].caster.ult_charge = Some(100.);
    assert!(seen.check(b, cast).is_err());
}

#[test]
fn immunity_must_start_and_end_and_stasis_must_also_heal() {
    let b = baseline();
    let mut seen = turn(Key::Ability1);
    let phase = Cast(Key::Ability1, Effect::Phase, 230);
    let stasis = Cast(Key::Ability1, Effect::Stasis, 305);
    seen.samples[0].caster.invulnerable = true;
    seen.samples[0].caster.cc_immune = true;
    seen.check(b, phase).unwrap();
    assert!(seen.check(b, stasis).is_err());
    seen.samples[1].caster.health += 10.;
    seen.check(b, stasis).unwrap();
    seen.samples[1].caster.invulnerable = true;
    assert!(seen.check(b, phase).is_err());
    assert!(seen.check(b, stasis).is_err());
}

#[test]
fn old_wrong_owner_hidden_and_server_only_objects_do_not_count_as_visible_pads() {
    let b = baseline();
    let mut seen = turn(Key::Ability2);
    let mut confirm = b;
    confirm.caster.buttons = 1;
    seen.samples.push(confirm);
    seen.samples.push(b);
    let pads = Cast(Key::Ability2, Effect::Pads, 130);
    let obj = |entity, owner, hidden_by_script| Owned {
        entity,
        owner,
        definition: 41,
        solid_wall: false,
        position: [0., 2., entity as f32 * 5.],
        health: None,
        hidden_by_script,
    };
    let rows = [
        obj(5, 1, false),
        obj(6, 3, false),
        obj(7, 1, true),
        obj(8, 1, false),
        obj(9, 1, false),
    ];
    let mut wire = WireTelemetry::default();
    for entity in 5..=8 {
        wire.entities.entry(entity).or_default();
    }
    seen.record_objects(rows.iter(), &BTreeSet::from([5]), [1, 11], &wire);
    assert_eq!(seen.visible, BTreeSet::from([8]));
    assert!(seen.check(b, pads).is_err());
    wire.entities.entry(9).or_default();
    // Seeing different pads at different times cannot prove a live pair.
    wire.entities.get_mut(&8).unwrap().destroyed = true;
    seen.record_objects(rows.iter(), &BTreeSet::from([5]), [1, 11], &wire);
    assert!(seen.check(b, pads).is_err());
    wire.entities.get_mut(&8).unwrap().destroyed = false;
    seen.record_objects(rows.iter(), &BTreeSet::from([5]), [1, 11], &wire);
    seen.check(b, pads).unwrap();
}

#[test]
fn a_visible_lamp_needs_survival_against_a_would_be_lethal_shot() {
    let mut b = baseline();
    b.ally.health = 45.;
    let cast = Cast(Key::Ability2, Effect::Field, 145);
    let mut seen = turn(cast.0);
    seen.visible.insert(42);
    seen.samples[0].ally = b.ally;
    seen.samples[1].ally.health = 25.;
    for shots in [None, Some([30., 20.]), Some([70., 0.]), Some([70., 15.])] {
        seen.test_shots = shots;
        assert!(seen.check(b, cast).is_err());
    }
    seen.test_shots = Some([70., 20.]);
    seen.check(b, cast).unwrap();
    seen.samples[1].ally.alive = false;
    assert!(seen.check(b, cast).is_err());
}

#[test]
fn matrix_requires_a_larger_confirmed_body_hit_and_matching_health_loss() {
    let mut b = baseline();
    b.enemy.health = 200.;
    let cast = Cast(Key::Ultimate, Effect::Matrix, 145);
    let mut seen = turn(cast.0);
    seen.samples[0].enemy = b.enemy;
    seen.samples[1].enemy = b.enemy;
    seen.samples[1].caster.buttons = 1;
    let mut end = seen.samples[1];
    end.caster.buttons = 0;
    end.enemy.health = 60.;
    seen.samples.push(end);
    seen.delivery.voices = [1; 3];
    seen.visible.insert(42);
    for shots in [None, Some([70., 70.]), Some([0., 140.]), Some([70., 120.])] {
        seen.test_shots = shots;
        assert!(seen.check(b, cast).is_err());
    }
    seen.test_shots = Some([70., 140.]);
    seen.check(b, cast).unwrap();
    seen.visible.clear();
    assert!(seen.check(b, cast).is_err());
}

#[test]
fn a_transform_requires_reentry_input_and_removal_of_the_damage_modifier() {
    let b = baseline();
    let cast = Cast(Key::Ability1, Effect::Transform, 260);
    let mut seen = turn(cast.0);
    seen.delivery.hit = true;
    let mut sentry = b;
    sentry.caster.incoming_damage_mult = 0.8;
    sentry.caster.buttons = 1;
    sentry.enemy.health = 80.;
    seen.samples.push(sentry);
    sentry.caster.buttons = 0;
    seen.samples.push(sentry);
    assert!(seen.check(b, cast).is_err());
    let mut exit = sentry;
    exit.caster.buttons = u32::from(cast.0.mask());
    seen.samples.push(exit);
    seen.samples.push(sentry);
    assert!(seen.check(b, cast).is_err());
    seen.samples.last_mut().unwrap().caster.incoming_damage_mult = 1.;
    seen.check(b, cast).unwrap();
}
