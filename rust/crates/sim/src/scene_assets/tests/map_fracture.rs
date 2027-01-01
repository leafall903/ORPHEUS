use super::*;
use crate::pvp_mode::{MODE_ASSAULT, START_IMMEDIATELY};

#[test]
fn fracture_mask_uses_authored_ranges_and_preserves_intact_zones() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/map-breakable-placement-v1.json"
    ))
    .unwrap();
    let mut scene = PreparedScene::fixture_for_bots(Vec::new());
    scene.fracture_zones =
        Arc::new(serde_json::from_value(contract["fracture_zones"].clone()).unwrap());
    assert_eq!(scene.map_fracture_mask(), [u8::MAX; 256]);
    scene.breakables.mark_broken(2);
    scene.breakables.mark_broken(25); // No authored zones.
    let mask = scene.map_fracture_mask();
    assert_eq!(&mask[..3], &[0x7f, 0x02, 0xff]);
    scene.breakables.mark_broken(3);
    assert_eq!(&scene.map_fracture_mask()[..3], &[0x7f, 0, 0xff]);
    scene.breakables.clear();
    assert_eq!(scene.map_fracture_mask(), [u8::MAX; 256]);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 runtime with expanded static roots"]
fn prepared_kanezaka_loads_the_ray_only_breakable_root() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let map = maps
        .game_map(
            0x0800_0000_0000_0CD3,
            0x0230_0000_0000_001E,
            "Deathmatch",
            true,
            &[8],
        )
        .unwrap();
    let scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    assert!(!Arc::ptr_eq(&scene.combat_rays, &scene.ground));

    // Sample one authored face of client placement 59 from 5 cm in front of it.
    let placement = 59;
    let origin = [-15.675456, 12.128140, 12.808833];
    let direction = [-0.44147525, -0.46946599, -0.76465763];
    let category = 0x04;
    let query = |geometry: &CollisionScene| {
        geometry
            .cast_weapon_ray(origin, direction, 0.075, category, Some(&scene.breakables))
            .unwrap()
    };
    let result = query(&scene.combat_rays);
    assert!(result.wall.is_none());
    let distance = result
        .breakables
        .iter()
        .find_map(|&(distance, id)| (id == placement).then_some(distance))
        .unwrap();
    assert!((distance - 0.05).abs() < 0.001);
    let movement = query(&scene.ground);
    assert!(movement.wall.is_none() && movement.breakables.is_empty());

    assert_eq!(
        scene.fracture_zones.get(&(placement as u32)),
        Some(&(21, 1))
    );
    scene.breakables.mark_broken(placement);
    let broken = query(&scene.combat_rays);
    assert!(broken.wall.is_none() && broken.breakables.is_empty());
    assert_eq!(scene.map_fracture_mask()[2], 0b1101_1111);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 runtime with fracture ranges"]
fn prepared_paris_fracture_clears_the_fence_support_and_sets_the_world_mask() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let map = maps
        .game_map(
            0x0800_0000_0000_0891,
            MODE_ASSAULT,
            "Assault",
            false,
            &[6, 6],
        )
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    assert!(!Arc::ptr_eq(&scene.combat_rays, &scene.ground));

    let x = -117.259766;
    let z = -80.785156;
    let placement = 791;
    let origin = [x, 14.25, z];
    let direction = [0.0, -1.0, 0.0];
    let weapon_mask = crate::scene_assets::weapon_terrain_category(&scene.combat_rays);
    let before = scene
        .combat_rays
        .cast_weapon_ray(origin, direction, 1.5, weapon_mask, Some(&scene.breakables))
        .unwrap();
    assert!(before.breakables.iter().any(|&(_, id)| id == placement));
    let height = |scene: &PreparedScene| {
        scene
            .movement_index()
            .ground_with_breakables(x, z, 14.25, 12.75, 0x10, Some(&scene.breakables))
            .unwrap()
            .y
    };
    assert!((height(&scene) - 14.0).abs() < 0.01);
    let (_, queries) = scene.bot_simulation();
    assert!(
        queries
            .projectile_wall(origin, direction, 1.5, 0.0)
            .unwrap()
            .is_some()
    );
    assert!(scene.breakables.is_broken(placement));
    assert!((height(&scene) - 13.0367).abs() < 0.02);
    let after = scene
        .combat_rays
        .cast_weapon_ray(origin, direction, 1.5, weapon_mask, Some(&scene.breakables))
        .unwrap();
    assert!(!after.breakables.iter().any(|&(_, id)| id == placement));
    let &(first, count) = scene.fracture_zones.get(&(placement as u32)).unwrap();
    assert_ne!(count, 0);
    let mask = scene.map_fracture_mask();
    for bit in usize::from(first)..usize::from(first) + usize::from(count) {
        assert_eq!(mask[bit / 8] & (1 << (bit % 8)), 0);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 runtime with fracture ranges"]
fn prepared_practice_range_keeps_railings_the_client_cannot_break() {
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = SceneAssets::load(&runtime).unwrap();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    // The ramp railing has no fracture zone, so the client always shows it.
    for railing in [242, 243, 255] {
        assert!(!scene.fracture_zones.contains_key(&railing));
        assert!(!scene.breakables.mark_broken(railing as usize));
    }
    let (&zoned, _) = scene.fracture_zones.iter().next().unwrap();
    assert!(scene.breakables.mark_broken(zoned as usize));
    assert_ne!(scene.map_fracture_mask(), [u8::MAX; 256]);
}
