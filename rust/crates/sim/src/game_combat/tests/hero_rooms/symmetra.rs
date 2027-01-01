use super::*;

#[test]
fn projector_beam_reacquires_the_nearest_opponent_and_breaks_at_max_range() {
    let mut s = Scenario::combat([(1, [1., 2., 8.]), (1, [1., 2., 12.]), (0, [1., 2., 6.])]);
    let movers = crate::mover_settings::MoverCatalog::with_entries([(2, MoverSettings::default())]);
    s.room.enable_spatial_actor_rays(Arc::new(movers));
    s.room.activate_combat();
    let owner = s.id.entity;
    let site = crate::script_init::Site {
        entity: owner,
        ..SCRIPT_RAY_SITE
    };
    let beam = |s: &mut Scenario, offset: u32| {
        let tick = s.start + offset;
        s.room.prepare_spatial_frame(tick).unwrap();
        let frame = s.room.spatial_frame().unwrap();
        let opponents: Vec<_> = frame
            .candidates()
            .iter()
            .filter(|c| c.team == Some(1))
            .map(|c| c.entity)
            .collect();
        frame
            .actor_beam_cast(site, tick, EYE, FORWARD, 12., 0.15, &opponents)
            .unwrap()
            .map(|hit| hit.entity)
    };
    for i in 1..=3 {
        let hit = beam(&mut s, i).unwrap();
        assert_eq!(hit, s.bots[0]);
        s.contact(owner, i, 10., &[(hit, None)]);
    }
    s.move_bot(0, [4., 2., 8.]);
    let next = beam(&mut s, 4).unwrap();
    assert_eq!(next, s.bots[1]);
    s.contact(owner, 4, 10., &[(next, None)]);
    s.move_bot(1, [1., 2., 17.]);
    assert_eq!(beam(&mut s, 5), None);
    assert_eq!(s.healths(), [70., 90., 100.]);
}

#[test]
fn charged_orb_combines_direct_and_splash_without_hitting_a_nearby_ally() {
    for (direct, blast) in [(5., 10.), (30., 60.)] {
        let mut fields = projectile_fields(1, 1., direct);
        fields["m_D2D11CE9"] = json!({"m_modifyHealth":{"m_amount":blast},"m_0D30E40C":[{"m_radius":2.5,"m_B399CACB":1}]});
        let mut s = Scenario::at(
            volley_factory(29, fields, true),
            [
                (1, [1., 2., 10.]),
                (1, [2.5, 2., 10.]),
                (0, [-0.5, 2., 10.]),
            ],
        );
        let flight = s.projectile(1, crate::commands::SECONDARY);
        s.resolve(flight);
        assert_eq!(s.healths(), [100. - direct - blast, 100. - blast, 100.]);
    }
}

fn pad(s: &mut Scenario, owner: u32, id: u32, pos: Vec3) {
    s.room.spawn_room_pet(
        owner,
        0,
        id,
        0x0400_0000_0000_7090,
        None,
        pos,
        0,
        Some(200.),
        None,
        s.start,
    );
}

#[test]
fn interact_requires_a_nearby_allied_pair_and_relocates_on_the_next_pose() {
    let mut s = Scenario::combat([(0, [3., 2., 3.])]);
    let owner = s.bots[0];
    let entrance = [1., 2., 3.];
    let exit = [1., 2., 18.];
    pad(&mut s, owner, 0xc008_7090, entrance);
    assert_eq!(s.room.teleporter_exit_for(entrance, 0), None);
    pad(&mut s, owner, 0xc008_7091, exit);
    assert_eq!(s.room.teleporter_exit_for(entrance, 1), None);
    assert_eq!(s.room.teleporter_exit_for([1., 2., 5.51], 0), None);
    assert_eq!(
        s.room.teleporter_exit_for([1., 2., 5.5], 0),
        Some(([1., 2.1, 18.], owner))
    );
    assert_eq!(
        s.room.teleporter_exit_for(exit, 0),
        Some(([1., 2.1, 3.], owner))
    );
    s.room
        .player_body_mut(s.id)
        .unwrap()
        .pending_pressed_buttons = crate::room_primitives::INTERACT_BUTTON_BIT;
    let movers = crate::mover_settings::MoverCatalog::with_entries([(2, MoverSettings::default())]);
    let ground = fixture_ground();
    let queries = BotQueries::new(false, &movers, &ground, None);
    s.room
        .step_interactive_props_and_pvp(s.start, Duration::ZERO, &queries)
        .unwrap();
    let (pos, _) = s.motion(1, 0);
    assert!((pos[2] - 18.).abs() < 0.01, "{pos:?}");
    s.room.despawn_room_pet(0xc008_7090);
    assert_eq!(s.room.active_room_pets(), 0);
    assert_eq!(s.room.teleporter_exit_for(pos, 0), None);
}

#[test]
fn different_allied_owners_never_cross_link_or_remove_each_others_pads() {
    let mut s = Scenario::combat([(0, [3., 2., 3.])]);
    let (a, b) = (s.id.entity, s.bots[0]);
    let contract = fixture!("hero-room-status");
    let [pad_a, pad_b, end_a, end_b]: [Vec3; 4] =
        serde_json::from_value(contract["input"]["pads"].clone()).unwrap();
    let [exit_a, exit_b]: [Vec3; 2] =
        serde_json::from_value(contract["expected"]["paired_exits"].clone()).unwrap();
    pad(&mut s, a, 0xc008_7090, pad_a);
    pad(&mut s, b, 0xc008_7091, pad_b);
    assert_eq!(s.room.teleporter_exit_for(pad_a, 0), None);
    pad(&mut s, b, 0xc008_7092, end_b);
    pad(&mut s, a, 0xc008_7093, end_a);
    assert_eq!(s.room.teleporter_exit_for(pad_a, 0), Some((exit_a, a)));
    assert_eq!(s.room.teleporter_exit_for(pad_b, 0), Some((exit_b, b)));
    s.room.despawn_room_pet(0xc008_7093);
    assert_eq!(s.room.active_room_pets(), 2);
    assert_eq!(s.room.teleporter_exit_for(pad_b, 0), Some((exit_b, b)));
}

#[test]
fn adjacent_solid_columns_do_not_form_a_teleporter_pair() {
    let mut s = Scenario::combat([]);
    let owner = s.id.entity;
    for i in 0..2 {
        let id = 0xc008_7090 + i;
        pad(&mut s, owner, id, [1. + f64::from(i), 2., 3.]);
        s.room.pet_mut(id).unwrap().solid_wall = true;
    }
    assert_eq!(s.room.teleporter_exit_for([1., 2., 3.], 0), None);
}

fn sentry_room() -> (Scenario, [Vec3; 3]) {
    let mut s = Scenario::combat([]);
    let bundle = json!({
        "version":1,"missing":[],"graphs":[],"bodies":{},
        "entities":{"0x0400000000007090":{
            "name":"Sentry","graphs":[],"weapons":[],
            "components":["STUPetComponent","STUWeaponComponent",crate::schema::classes::SENTRY_TURRET_STATE]
        }}
    });
    let store = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    s.room
        .set_script_graphs(Arc::new(store), PRACTICE_RANGE_MODE);
    let points =
        serde_json::from_value(fixture!("hero-room-status")["input"]["sentries"].clone()).unwrap();
    (s, points)
}

#[test]
fn dismantling_one_autonomous_sentry_keeps_the_other_same_owner_sentries() {
    let (mut s, points) = sentry_room();
    let owner = s.id.entity;
    let ids = [0xc008_7081, 0xc008_7082, 0xc008_7083];
    for (i, id) in ids.into_iter().enumerate() {
        pad(&mut s, owner, id, points[i]);
    }
    assert_eq!(s.room.active_room_pets(), 3);
    assert_eq!(s.room.teleporter_exit_for(points[0], 0), None);
    s.room.despawn_room_pet(ids[1]);
    assert_eq!(s.room.take_retired_enemies(), [ids[1]]);
    assert_eq!(
        fixture!("hero-room-status")["expected"]["surviving_sentries"],
        s.room.active_room_pets()
    );
    assert!(s.room.pet(ids[0]).is_some() && s.room.pet(ids[2]).is_some());
    assert!(s.room.retire_player_body(s.id));
    assert_eq!(s.room.active_room_pets(), 0);
}

#[test]
fn deployed_sentries_do_not_offer_an_exit_or_detonate_when_their_owner_fires() {
    let (mut s, points) = sentry_room();
    for pos in points {
        s.room.spawn_impact_deployable(
            s.id.entity,
            0,
            crate::game_projectiles::ImpactSpawn {
                definition: 0x0400_0000_0000_7090,
                on_spawn_graph: None,
            },
            pos,
            0,
            s.start,
        );
    }
    assert_eq!(s.room.active_room_deployables(), 3);
    assert_eq!(s.room.teleporter_exit_for(points[0], 0), None);
    assert_eq!(
        s.room.detonate_owner_deployable_ray(
            s.id.entity,
            0,
            false,
            EYE,
            FORWARD,
            10.,
            s.start + 1,
            Duration::ZERO
        ),
        None
    );
    assert_eq!(s.room.active_room_deployables(), 3);
    assert!(s.room.take_retired_enemies().is_empty());
}
