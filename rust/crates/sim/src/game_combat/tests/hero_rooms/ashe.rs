use super::*;

#[test]
fn viper_hip_and_scoped_shots_respect_range_and_the_first_hostile_body() {
    for (base, start, end) in [(40., 10., 20.), (75., 20., 40.)] {
        let rifle = HitDefinition {
            falloff: Some(DamageFalloff {
                start,
                end,
                floor: 0.3,
            }),
            critical: 2.,
            ..round(base)
        };
        for (distance, scale) in [(start - 1., 1.), (end + 2., 0.3)] {
            let mut s = Scenario::combat([
                (0, [1., 2., 6.]),
                (1, [1., 2., 3. + distance]),
                (1, [1., 2., 6. + distance]),
            ]);
            assert!(
                s.shoot(0, EYE, distance - 2., rifle, HitTargetPolicy::default())
                    .is_none()
            );
            let hit = s
                .shoot(1, EYE, 100., rifle, HitTargetPolicy::default())
                .unwrap();
            assert_eq!(hit.damage.target_facts.target, s.bots[1]);
            assert!(
                (hit.damage.amount - base * scale).abs() < 1e-6,
                "{base} {distance} {}",
                hit.damage.amount
            );
            assert_eq!(s.healths(), [100., 100. - base * scale, 100.]);
        }
    }
}

#[test]
fn coach_gun_recoil_moves_the_owner_away_even_when_target_resists_knockback() {
    for immune in [false, true] {
        let mut s = Scenario::at(launch_factory(35, [0., 6., -9.]), [(1, [1., 2., 7.])]);
        let target = s.bots[0];
        if immune {
            s.room.actor_status_mut(target).unwrap().cc_immune_until = Some(s.start + 5);
        }
        s.motion(1, 0);
        s.motion(2, 8);
        s.contact(s.id.entity, 2, 30., &[(target, Some([0., 4., 12.]))]);
        let (pos, v) = s.motion(3, 0);
        assert!(v[2] < 0. && pos[2] < 3. && v[1] > 0., "{v:?}");
        assert_eq!(s.healths(), [70.]);
        let trace = &s.room.services().combat_impulse_trace;
        assert_eq!(trace.len(), usize::from(!immune));
        if !immune {
            assert_eq!(trace[0], (target, s.start + 2, [0., 4., 12.]));
        }
    }
}

fn dynamite() -> Scenario {
    let mut s = Scenario::combat([
        (1, [1., 2., 6.]),
        (0, [1., 2., 6.]),
        (1, [1., 2., 12.]),
        (1, [1., 2., 7.]),
    ]);
    s.room.spawn_impact_deployable(
        s.id.entity,
        0,
        crate::game_projectiles::ImpactSpawn {
            definition: 0x0400_0000_0000_7788,
            on_spawn_graph: None,
        },
        [1., 2.65, 6.],
        0,
        s.start,
    );
    s.room.prepare_spatial_frame(s.start + 1).unwrap();
    s
}

fn detonate(s: &mut Scenario, source: u32, range: f64) -> Option<f64> {
    s.room.detonate_owner_deployable_ray(
        source,
        0,
        false,
        EYE,
        FORWARD,
        range,
        s.start + 1,
        Duration::ZERO,
    )
}

#[test]
fn dynamite_is_owner_shootable_once_burns_nearby_enemies_and_reduces_self_damage() {
    let mut s = dynamite();
    let owner = s.id.entity;
    let ally = s.bots[1];
    assert_eq!(detonate(&mut s, ally, 10.), None);
    assert_eq!(detonate(&mut s, owner, 1.), None);
    assert!(detonate(&mut s, owner, 10.).is_some());
    assert_eq!(detonate(&mut s, owner, 10.), None);
    let hp = s.healths();
    assert!((hp[0] - 25.).abs() < 1e-6);
    assert!(hp[3] > hp[0] && hp[3] < 100.);
    assert_eq!(hp[1..3], [100., 100.]);
    assert!((s.hp() - 176.).abs() < 1e-6);
    let before = s.hp();
    for tick in 2..=311 {
        s.room.step_status_effects(s.start + tick);
    }
    assert_eq!(s.healths(), [0., 100., 100., 0.]);
    assert!((before - s.hp() - 50.).abs() < 1e-6);
    let after = s.hp();
    s.room.step_status_effects(s.start + 312);
    assert_eq!(after, s.hp());
}

#[test]
fn dynamite_cannot_leave_a_delayed_burn_on_an_invulnerable_target() {
    let mut s = dynamite();
    let target = s.bots[0];
    let owner = s.id.entity;
    let contract = fixture!("hero-room-status");
    let case = &contract["input"]["dynamite"];
    let expiry = s.start + case["immune_until_offset"].as_u64().unwrap() as u32;
    let detonation = s.start + case["detonation_offset"].as_u64().unwrap() as u32;
    s.room.actor_status_mut(target).unwrap().invulnerable_until = Some(expiry);
    assert!(s.room.actor_is_invulnerable(target, detonation));
    assert!(
        s.room
            .detonate_owner_deployable_ray(
                owner,
                0,
                false,
                EYE,
                FORWARD,
                10.,
                detonation,
                Duration::ZERO
            )
            .is_some()
    );
    assert_eq!(s.healths()[0], case["initial_hp"].as_f64().unwrap());
    s.room.step_status_effects(expiry);
    assert!(!s.room.actor_is_invulnerable(target, expiry));
    assert_eq!(
        s.healths()[0],
        contract["expected"]["immune_hp_after_expiry"]
            .as_f64()
            .unwrap()
    );
    assert!(s.healths()[3] < 34.);
}

#[test]
fn bob_absorbs_damage_can_be_healed_and_retires_without_harming_the_owner() {
    let mut s = Scenario::combat([(1, [1., 2., 10.])]);
    let (owner, enemy, bob) = (s.id.entity, s.bots[0], 0xc008_2200);
    s.room.spawn_room_pet(
        owner,
        0,
        bob,
        0x0400_0000_0000_2200,
        None,
        [1., 2., 7.],
        0,
        Some(1200.),
        None,
        s.start,
    );
    assert_eq!(s.room.active_room_pets(), 1);
    assert_eq!(s.change(enemy, bob, 1, HealthEffect::Damage(300.)), -300.);
    assert_eq!(s.change(owner, bob, 2, HealthEffect::Heal(500.)), 300.);
    assert_eq!(s.change(enemy, bob, 3, HealthEffect::Damage(1300.)), -1200.);
    s.room.advance_deployables(s.start + 4);
    assert_eq!(s.room.active_room_pets(), 0);
    assert_eq!(s.change(owner, bob, 5, HealthEffect::Heal(100.)), 0.);
    assert_eq!(s.hp(), 200.);
}

#[test]
fn own_explosive_must_be_the_first_contact_before_a_weapon_ray_can_detonate_it() {
    for blocker in ["enemy", "barrier", "inside", "clear"] {
        let mut s = dynamite();
        // Leave a clear segment between the muzzle and the explosive.
        s.move_bot(0, [1., 2., 8.]);
        s.move_bot(3, [1., 2., 9.]);
        match blocker {
            "enemy" => s.move_bot(0, [1., 2., 4.]),
            "barrier" | "inside" => s.room.spawn_room_pet(
                s.bots[0],
                1,
                0xc008_7441,
                0x0400_0000_0000_7441,
                None,
                [1., 2., if blocker == "inside" { 4. } else { 5.5 }],
                0,
                Some(300.),
                None,
                s.start + 1,
            ),
            _ => {}
        }
        let hit = s.shoot(2, EYE, 20., round(15.), HitTargetPolicy::default());
        if blocker == "clear" {
            assert!(hit.is_none());
            assert_eq!(s.room.active_room_deployables(), 0);
            assert!(s.hp() < 200.);
        } else {
            assert_eq!(s.room.active_room_deployables(), 1, "{blocker}");
            assert_eq!(s.hp(), 200.);
            assert_eq!(hit.is_some(), blocker == "enemy");
            assert_eq!(s.healths()[0], if blocker == "enemy" { 85. } else { 100. });
        }
    }
}

fn advance_companion(s: &mut Scenario, offset: u32) {
    let tick = s.start + offset;
    s.room.prepare_spatial_frame(tick).unwrap();
    s.room.step_hero_mechanics(tick, Duration::ZERO);
}

fn charged_companion() -> (Scenario, u32) {
    let mut s = Scenario::combat([(0, [1., 2., 5.5]), (1, [1., 2., 8.]), (1, [1., 2., 13.])]);
    let (bob, definition) = (0xc008_2255, 0x0400_0000_0000_2255_u64);
    // The mover capsule selects the companion role at spawn. No AI state
    // is injected after the room instantiates the body.
    let bundle = json!({
        "version":1, "missing":[], "graphs":[],
        "bodies": {format!("0x{definition:016X}"): {
            "name":"Moving companion", "manager":null, "mover_capsule":fixture!("hero-room-status")["input"]["companion"]["mover_capsule"],
            "graphs":[], "weapons":[]
        }}
    });
    let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    s.room
        .set_script_graphs(Arc::new(graphs), PRACTICE_RANGE_MODE);
    s.room.spawn_room_pet(
        s.id.entity,
        0,
        bob,
        definition,
        None,
        [1., 2., 5.],
        0,
        Some(1200.),
        None,
        s.start,
    );
    for i in 1..=3 {
        advance_companion(&mut s, i);
        assert_eq!(s.healths(), [100., 100., 100.]);
    }
    advance_companion(&mut s, 4);
    assert_eq!(s.healths(), [100., 0., 100.]);
    // The initial 16-tick firing delay only counts down after the charge.
    for i in 5..=20 {
        advance_companion(&mut s, i);
        assert_eq!(s.healths(), [100., 0., 100.]);
    }
    (s, bob)
}

#[test]
fn bob_charges_past_allies_then_shoots_the_next_enemy_until_destroyed() {
    let (mut s, bob) = charged_companion();
    advance_companion(&mut s, 21);
    assert_eq!(s.healths(), [100., 0., 86.]);
    for i in 22..=29 {
        advance_companion(&mut s, i);
        assert_eq!(s.healths(), [100., 0., 86.]);
    }
    advance_companion(&mut s, 30);
    assert_eq!(s.healths(), [100., 0., 72.]);
    assert_eq!(
        s.change(s.bots[2], bob, 31, HealthEffect::Damage(1300.)),
        -1200.
    );
    for i in 31..=41 {
        advance_companion(&mut s, i);
    }
    assert_eq!(s.healths(), [100., 0., 72.]);
}

#[test]
fn bob_respects_an_opposing_panel_and_can_reacquire_after_it_retires() {
    let contract = fixture!("hero-room-status");
    let position: Vec3 =
        serde_json::from_value(contract["input"]["companion"]["panel_position"].clone()).unwrap();
    let damage = contract["expected"]["companion_shot_damage"]
        .as_f64()
        .unwrap();
    for team in [0, 1] {
        let (mut s, _) = charged_companion();
        let owner = if team == 0 { s.id.entity } else { s.bots[2] };
        let panel = 0xc008_7751;
        s.room.spawn_room_pet(
            owner,
            team,
            panel,
            0x0400_0000_0000_7751,
            Some(owner),
            position,
            0,
            Some(300.),
            None,
            s.start + 21,
        );
        let probe = s
            .room
            .probe_barrier_ray(Some(0), false, [1., 2.9, 6.], FORWARD, 6.);
        assert_eq!(probe.map(|hit| hit.0), (team == 1).then_some(panel));
        advance_companion(&mut s, 21);
        let hp = if team == 0 { 100. - damage } else { 100. };
        assert_eq!(s.healths(), [100., 0., hp]);
        s.room.despawn_room_pet(panel);
        for i in 22..=30 {
            advance_companion(&mut s, i);
        }
        assert_eq!(s.healths(), [100., 0., hp - damage]);
    }
}

#[test]
fn removing_the_caster_retires_both_companion_and_unlit_dynamite_once() {
    let mut s = dynamite();
    let owner = s.id.entity;
    let companion = 0xc008_7223;
    s.room.spawn_room_pet(
        owner,
        0,
        companion,
        0x0400_0000_0000_2277,
        None,
        [5., 2., 7.],
        0,
        Some(1200.),
        None,
        s.start,
    );
    assert_eq!(s.room.active_room_deployables(), 1);
    assert_eq!(s.room.active_room_pets(), 1);
    assert!(s.room.retire_player_body(s.id));
    assert!(!s.room.retire_player_body(s.id));
    assert_eq!(s.room.active_room_deployables(), 0);
    assert_eq!(s.room.active_room_pets(), 0);
    let retired = s.room.take_retired_enemies();
    assert_eq!(retired.iter().filter(|&&id| id == companion).count(), 1);
    assert_eq!(detonate(&mut s, owner, 20.), None);
    s.room.advance_deployables(s.start + 400);
    assert!(s.room.take_retired_enemies().is_empty());
    assert_eq!(s.healths(), [100.; 4]);
}

fn throw_fuses(s: &mut Scenario) -> [bevy_ecs::entity::Entity; 2] {
    let input = fixture!("hero-room-status")["input"]["airborne_fuse"].take();
    let listen = |i: usize| {
        node(
            i,
            "STUStatescriptEntryGameMessage",
            None,
            json!({"m_gameMessage":{"m_gameMessage":input["messages"][i]}}),
        )
    };
    let timer = graph(
        42,
        vec![
            listen(0),
            listen(1),
            node(
                2,
                "STUStatescriptStateChaseVar",
                Some(0),
                json!({"m_onFinishedPlug":{"$":"Plug","links":[[3,"m_beginPlug"]]}}),
            ),
            node(3, "STUStatescriptStateWait", Some(1), json!({})),
        ],
    );
    let definition = flight_fixture(s.id, 10.).flight.definition().unwrap();
    let data = json!({"version":1,"missing":[],"bodies":{},"graphs":[timer],
        "persistent_projectiles":{(format!("0x{definition:016X}")):{
            "components":["STUStatescriptComponent"], "graphs":[{"graph":42,"m_75408640":0}]
        }}
    });
    let graphs = GraphStore::from_json(&serde_json::to_vec(&data).unwrap()).unwrap();
    s.room
        .set_script_graphs(Arc::new(graphs), PRACTICE_RANGE_MODE);
    std::array::from_fn(|i| {
        let mut active = flight_fixture(s.id, 10.);
        active.token = ProjectileToken::server_only(8101 + i as u64);
        active.flight = ProjectileFlight::new(
            ProjectileBallistics {
                speed: 10.,
                lifetime: 2.,
                max_distance: None,
                radius: 0.,
                terrain_radius: 0.,
                sticks_on_impact: false,
                terrain_rebound: None,
                definition: Some(definition),
                direct: None,
                blast: None,
            },
            serde_json::from_value(input["positions"][i].clone()).unwrap(),
            FORWARD,
            Some(s.start),
        )
        .unwrap();
        s.room
            .world
            .spawn((
                active,
                FlightOwnerComponent {
                    connection: 7,
                    owner: s.id,
                    sequence: i as u64,
                },
            ))
            .id()
    })
}

#[test]
fn rifle_detonates_the_nearest_airborne_fuse_once_even_when_launched_last() {
    let mut s = Scenario::combat([]);
    let owner = s.id.entity;
    let [far, near] = throw_fuses(&mut s);
    s.room
        .world
        .entity_mut(near)
        .insert(ServerProjectileWireComponent(0xc008_7270));
    s.room
        .world
        .entity_mut(far)
        .insert(ServerProjectileWireComponent(0xc008_7271));
    let [first, second]: [f64; 2] =
        serde_json::from_value(fixture!("hero-room-status")["expected"]["air_contacts"].clone())
            .unwrap();
    assert_eq!(detonate(&mut s, owner, 3.), None);
    let distance = detonate(&mut s, owner, 15.).unwrap();
    assert!((distance - first).abs() < 1e-5, "{distance}");
    assert!(s.room.world.get::<AdmittedFlight>(near).is_none());
    assert!(s.room.world.get::<AdmittedFlight>(far).is_some());
    assert_eq!(s.room.take_retired_enemies(), [0xc008_7270]);
    assert!((detonate(&mut s, owner, 15.).unwrap() - second).abs() < 1e-5);
    assert_eq!(s.room.take_retired_enemies(), [0xc008_7271]);
    assert_eq!(detonate(&mut s, owner, 15.), None);
    assert!(s.room.take_retired_enemies().is_empty());
}

#[test]
fn shooting_a_closer_grounded_fuse_keeps_both_airborne_flights_alive() {
    let mut s = dynamite();
    let owner = s.id.entity;
    let flights = throw_fuses(&mut s);
    assert!(detonate(&mut s, owner, 15.).unwrap() < 3.);
    assert_eq!(s.room.active_room_deployables(), 0);
    for id in flights {
        assert!(s.room.world.get::<AdmittedFlight>(id).is_some());
    }
}
