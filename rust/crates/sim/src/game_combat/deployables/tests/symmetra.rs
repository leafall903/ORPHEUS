use super::*;
use crate::game_combat::{
    RoomSpatialNeeds,
    tests::{fixture_bots_at, fixture_ground},
};

#[test]
fn sentry_switches_to_an_unobstructed_enemy_then_releases_fire_when_none_are_visible() {
    let bots = fixture_bots_at([(0, [0., 0., 1.]), (1, [0., 0., 6.]), (1, [9., 0., 0.])]);
    let lateral = bots[2].entity;
    let enemy = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let source = sentry::Source {
        entity: 0xc008_8171,
        owner: 0xa000_0101,
        team: 0,
    };
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    let aim = |room: &mut RoomSimulation, tick| {
        room.prepare_spatial_frame(tick).unwrap();
        let frame = room.spatial_frame().unwrap();
        let target = room.sentry_aim(&frame, tick, source, [0.; 3]);
        sentry::command(tick, 77, target)
    };
    let first = aim(&mut room, 1);
    assert_eq!((first.yaw, first.buttons), (0, crate::commands::FIRE));
    let panel = 0xc008_8172;
    room.spawn_room_pet(
        enemy,
        1,
        panel,
        0x0400_0000_0000_8182,
        None,
        [0., 0., 1.],
        0,
        Some(300.),
        None,
        2,
    );
    room.pet_mut(panel).unwrap().receiver = Some(synthetic_barrier_receiver());
    let second = aim(&mut room, 2);
    assert_eq!((second.yaw, second.buttons), (16384, crate::commands::FIRE));
    room.state_mut(lateral).unwrap().unwrap().bot.position = [50., 0., 0.];
    let lost = aim(&mut room, 3);
    assert_eq!((lost.yaw, lost.buttons), (77, 0));
    room.despawn_room_pet(panel);
    assert_eq!(aim(&mut room, 4).yaw, 0);
}

#[test]
fn photon_barrier_blocks_hostile_rays_from_both_sides_until_destroyed() {
    let mut room = RoomSimulation::new(vec![]).unwrap();
    let panel = 0xc008_8210;
    room.spawn_room_pet(
        0xa000_0101,
        0,
        panel,
        0x0400_0000_0000_8211,
        None,
        [0.; 3],
        0,
        Some(500.),
        None,
        1,
    );
    room.pet_mut(panel).unwrap().receiver = Some(synthetic_barrier_receiver());
    let mut ray = |team, x, z, dz, damage| {
        room.intercept_barrier_ray(
            Some(team),
            false,
            [x, 1., z],
            [0., 0., dz],
            12.,
            damage,
            0xa000_0201,
            2,
            Duration::ZERO,
        )
        .map(|h| h.0)
    };
    assert_eq!(ray(0, 0., 0., 1., 500.), None);
    assert_eq!(ray(1, 5., 0., 1., 500.), None);
    assert_eq!(ray(1, 0., 0., 1., 250.), Some(panel));
    assert_eq!(ray(1, 0., 6., -1., 250.), Some(panel));
    assert_eq!(ray(1, 0., 0., 1., 1.), None);
}
