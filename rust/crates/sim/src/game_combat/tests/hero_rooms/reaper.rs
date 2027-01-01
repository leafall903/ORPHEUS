use super::*;

fn blossom_factory(input: &Json, require_sight: bool) -> PlayerBodyFactory {
    pulse_factory(
        input["radius"].as_f64().unwrap(),
        -input["pulse_damage"].as_f64().unwrap(),
        "opponent",
        require_sight,
        None,
    )
}

fn passive_factory() -> PlayerBodyFactory {
    // Reuse the settled damage binding. Multiply the actual loss by a fixture rate.
    let mut graph = fixture!("passive-damage-routing")["input"]["listener"].take();
    graph["nodes"][1]["class"] = json!("authored.adjust");
    graph["nodes"][1]["fields"] = json!({
        "target":{"$":"STUConfigVarDynamic","m_identifier":1,"m_60DB8F99":true},
        "delta":{"$":"STU_919FD47C","m_expression":{
            "m_opcodes":[8,0,8,1,25,0],
            "m_dynamicVars":[
                {"$":"STUConfigVarDynamic","m_identifier":81,"m_60DB8F99":false},
                {"$":"STUConfigVarDynamic","m_identifier":2,"m_60DB8F99":true}
            ]
        }},
        "m_outPlug":{"$":"Plug","links":[]}
    });
    factory(
        graph,
        json!([{"class":"authored.adjust","behavior":"health_change_action"}]),
    )
}

#[test]
fn reaping_heals_from_settled_contact_damage_including_lethal_hits() {
    let contract = fixture!("reaper-room");
    let input = &contract["input"];
    for case in contract["expected"]["reaping"].as_array().unwrap() {
        let mut s = Scenario::new(passive_factory(), input);
        let owner = s.id.entity;
        let target = s.bots[0];
        s.room
            .player_body_mut(s.id)
            .unwrap()
            .runtime
            .as_mut()
            .unwrap()
            .set_entity_variable(
                2,
                Value::Float(input["self_heal_fraction"].as_f64().unwrap()),
            )
            .unwrap();
        s.hit(0, case["wound"].as_f64().unwrap());
        if case["case"] == "anti_heal" {
            s.room.actor_status_mut(owner).unwrap().anti_heal_until = Some(s.start + 2);
        }
        if case["case"] == "immune" {
            s.room.actor_status_mut(target).unwrap().invulnerable_until = Some(s.start + 2);
        }
        let mut requests = RoomScriptRequests::default();
        let frame = s.room.spatial_frame().unwrap();
        assert!(requests.queue_contact_damage(
            &frame,
            s.start,
            case["damage"].as_f64().unwrap(),
            &[(target, None)]
        ));
        s.room
            .settle_test_script_requests(owner, requests.take(), s.start)
            .unwrap();
        assert_eq!(s.settle(0), usize::from(case["case"] != "immune"), "{case}");
        assert_eq!(s.hp(), case["owner_hp"].as_f64().unwrap(), "{case}");
        assert_eq!(
            s.room.body_healths().unwrap()[&target],
            case["target_hp"].as_f64().unwrap(),
            "{case}"
        );
        assert_eq!(s.settle(0), 0);
    }
}

#[test]
fn wraith_cleanse_preserves_protection_and_expires_before_the_next_hit() {
    let contract = fixture!("reaper-room");
    let input = &contract["input"];
    let expected = &contract["expected"];
    let hit = input["hit"].as_f64().unwrap();
    let mut s = Scenario::new(fixture_hitscan_factory(hit), input);
    let owner = s.id.entity;
    let duration = input["protection_frames"].as_u64().unwrap() as u32;
    let until = s.start + duration;
    s.hit(0, hit);
    s.room.apply_actor_stun(owner, s.start, 20);
    assert_eq!(s.step(1, crate::commands::FIRE), 0);
    {
        let mut status = s.room.actor_status_mut(owner).unwrap();
        status.anti_heal_until = Some(until + 10);
        status.rooted_until = Some(until + 10);
        status.dot_ticks = 12;
        status.dot_source = s.bots[0];
        status.dot_per_tick = 3.0;
        status.heal_boost_until = Some(until + 10);
        status.invulnerable_until = Some(until);
        status.cc_immune_until = Some(until);
    }
    let topic = u64::from_str_radix(input["cleanse_topic"].as_str().unwrap(), 16).unwrap();
    let mut requests = RoomScriptRequests::default();
    assert!(requests.queue_message(&s.room.spatial_frame().unwrap(), owner, message(topic)));
    s.room
        .settle_test_script_requests(owner, requests.take(), s.start + 1)
        .unwrap();
    let status = s.room.actor_status(owner).unwrap();
    assert!(status.anti_heal_until.is_none() && status.rooted_until.is_none());
    assert_eq!(status.dot_ticks, 0);
    assert_eq!(status.heal_boost_until, Some(until + 10));
    for offset in 1..duration {
        s.room.apply_actor_stun(owner, s.start + offset, 10);
        assert!(s.room.actor_status(owner).unwrap().stunned_until.is_none());
        s.hit(offset, hit);
        assert_eq!(s.hp(), expected["protected_hp"].as_f64().unwrap());
        if offset > 1 {
            assert_eq!(s.step(offset, 0), 0);
        }
    }
    s.hit(duration, hit);
    assert_eq!(s.hp(), expected["after_exit_hp"].as_f64().unwrap());
    assert_eq!(s.step(duration, crate::commands::FIRE), 1);
    s.room.apply_actor_stun(owner, until, 10);
    assert_eq!(
        s.room.actor_status(owner).unwrap().stunned_until,
        Some(until + 10)
    );
    s.room.step_status_effects(until + 1);
    assert_eq!(s.hp(), expected["after_exit_hp"].as_f64().unwrap());
}

#[test]
fn wraith_abort_releases_both_scripted_immunities_on_the_cancel_frame() {
    let contract = fixture!("reaper-room");
    let input = &contract["input"];
    let hit = input["hit"].as_f64().unwrap();
    let mut s = Scenario::new(factory(input["protection_graph"].clone(), json!([])), input);
    let owner = s.id.entity;
    s.hit(0, hit);
    s.step(1, 0);
    for offset in 2..=3 {
        s.step(offset, if offset == 2 { 0x08 } else { 0 });
        assert_eq!(s.settle(offset), 0);
        assert!(s.room.actor_is_invulnerable(owner, s.start + offset));
        s.room.apply_actor_stun(owner, s.start + offset, 10);
        assert!(
            s.room
                .actor_status(owner)
                .is_none_or(|status| status.stunned_until.is_none())
        );
        s.hit(offset, hit);
        assert_eq!(
            s.hp(),
            contract["expected"]["protected_hp"].as_f64().unwrap()
        );
    }
    s.step(4, crate::commands::FIRE);
    assert_eq!(s.settle(4), 0);
    assert!(!s.room.actor_is_cc_immune(owner, s.start + 4));
    s.hit(4, hit);
    assert_eq!(
        s.hp(),
        contract["expected"]["after_exit_hp"].as_f64().unwrap()
    );
}

impl Scenario {
    fn check_bots(&self, expected: &Json, offset: u32) {
        let health = self.room.body_healths().unwrap();
        let values: Vec<f64> = self.bots.iter().map(|wire| health[wire]).collect();
        assert_eq!(
            values,
            serde_json::from_value::<Vec<f64>>(expected.clone()).unwrap(),
            "frame +{offset}"
        );
        assert_eq!(self.hp(), 200.0);
    }
}

#[test]
fn blossom_pulses_only_hit_opponents_in_range_and_stop_on_abort() {
    let contract = fixture!("reaper-room");
    let input = &contract["input"];
    let expected = &contract["expected"];
    let mut s = Scenario::new(blossom_factory(input, true), input);
    s.signal(0x34);
    for offset in 1..=12 {
        if offset == 8 {
            s.signal(0x33);
        }
        s.step(offset, 0);
        let count = s.settle(offset);
        assert_eq!(
            count,
            if matches!(offset, 4 | 7) { 3 } else { 0 },
            "frame +{offset}"
        );
        let stage = match offset {
            1..=3 => "before_pulse",
            4..=6 => "first_pulse",
            _ => "second_pulse",
        };
        s.check_bots(&expected[stage], offset);
    }
}

#[test]
fn blossom_sight_distinguishes_hostile_and_allied_panels_in_the_same_frame() {
    let contract = fixture!("reaper-room");
    let input = &contract["input"];
    let expected = &contract["expected"];
    // Only an opposing panel with an explicit sight requirement should block.
    for (team, require_sight, blocked) in [(0, true, false), (1, true, true), (1, false, false)] {
        let mut s = Scenario::new(blossom_factory(input, require_sight), input);
        s.signal(0x34);
        for offset in 1..=3 {
            s.step(offset, 0);
            assert_eq!(s.settle(offset), 0);
        }
        let panel = 0xc008_7102;
        let owner = if team == 1 { s.bots[1] } else { s.bots[4] };
        s.room.spawn_room_pet(
            owner,
            team,
            panel,
            0x0400_0000_0000_7102,
            Some(owner),
            [1.0, 2.0, 3.5],
            0,
            Some(500.0),
            Some([0.0, 0.0, 1.0]),
            s.start + 4,
        );
        let hit = s
            .room
            .probe_barrier_ray(Some(0), false, [1.0, 2.0, 3.0], [0.0, 0.0, 1.0], 3.0);
        assert_eq!(hit.map(|h| h.0), (team == 1).then_some(panel));
        s.step(4, 0);
        assert_eq!(s.settle(4), if blocked { 2 } else { 3 });
        s.check_bots(
            &expected[if blocked {
                "protected_pulse"
            } else {
                "first_pulse"
            }],
            4,
        );
        s.room.despawn_room_pet(panel);
        for offset in 5..=7 {
            s.step(offset, 0);
            assert_eq!(s.settle(offset), if offset == 7 { 3 } else { 0 });
        }
        s.check_bots(
            &expected[if blocked {
                "after_removal"
            } else {
                "second_pulse"
            }],
            7,
        );
    }
}

#[test]
fn shotgun_pattern_settles_at_the_actual_contact_point_for_each_pellet() {
    let config = fixture!("player-pellet-rings")["reaper_primary"].take();
    let amount = config["damage_per_pellet"].as_f64().unwrap();
    let mut fields = gun(1, 1., amount);
    fields["m_numProjectilesPerShot"] = config["pellets"].clone();
    let rings = config["rings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            json!({
                "m_6425FFB9":row[0],"m_B19BD35D":row[1]
            })
        })
        .collect::<Vec<_>>();
    fields["m_5EC1EB38"] =
        json!({"$":"STU_613BDDB0","m_spread":config["cone_degrees"],"m_0D30E40C":rings});
    let mut totals = Vec::new();
    for distance in [2., 18.] {
        let mut s = Scenario::at(
            volley_factory(20, fields.clone(), true),
            [
                (0, [1., 2., 4.]),
                (1, [1., 2., 3. + distance]),
                (1, [1., 2., 3. + distance + 5.]),
            ],
        );
        let shots = s.shots(1, crate::commands::FIRE);
        assert_eq!(shots.len(), 20);
        let mut contacts = 0;
        for shot in shots {
            let PosedShot::Hitscan(ray) = shot else {
                panic!("expected pellets")
            };
            if let Some(hit) = s.resolve_ray(*ray, HitTargetPolicy::default()) {
                assert_eq!(hit.damage.target_facts.target, s.bots[1]);
                assert_eq!(hit.damage.amount, amount);
                contacts += 1;
            }
        }
        assert_eq!(
            s.healths(),
            [100., 100. - f64::from(contacts) * amount, 100.]
        );
        assert!(s.shots(2, 0).is_empty());
        totals.push(contacts);
    }
    assert_eq!(totals[0], 20);
    assert!(totals[1] > 0 && totals[1] < totals[0], "{totals:?}");
}
