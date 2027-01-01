use super::*;
use crate::{
    collision_scene::StaticRaySource,
    commands::Command,
    contact_gjk::sweep::MeshProbe,
    game_clock::TICK_PERIOD,
    game_content::MapCatalog,
    pvp_mode::{MODE_ASSAULT, MODE_ESCORT, START_IMMEDIATELY},
};
use serde_json::{Value, json};

#[test]
fn fixed_collision_follows_the_mode_and_spawned_placeables() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/fixed-scene-collision-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let expected = &fixture["expected"];
    let maps = MapCatalog::from_json(&json!({"0x80": input["map"]}).to_string()).unwrap();
    let assault = maps
        .game_map(0x80, MODE_ASSAULT, "Assault", false, &[6, 6])
        .unwrap();
    let escort = maps
        .game_map(0x80, MODE_ESCORT, "Escort", false, &[6, 6])
        .unwrap();
    assert!(escort.placeables.contains(&41));
    for (map, placements) in [
        (&assault, &expected["assault_placements"]),
        (&escort, &expected["escort_placements"]),
    ] {
        let actual: Vec<_> = map
            .scene_collision
            .iter()
            .map(|row| row.placeable)
            .collect();
        assert_eq!(&json!(actual), placements);
    }

    let mut cache = CollisionCache {
        header: serde_json::from_value(json!({
            "meshes": [], "hulls": 0, "models": 1, "placements": 0, "identifiers": [],
            "breakable_model_shapes": {"0": [0]}
        }))
        .unwrap(),
        meshes: Vec::new(),
        hulls: Vec::new(),
        models: vec![assault.scene_collision[0].shapes.to_vec()],
        placements: Vec::new(),
    };
    append_scene_collision(&mut cache, &assault.scene_collision);
    assert_eq!(cache.placements[0].model, 1);
    assert_eq!(
        json!(cache.header.is_breakable_shape(0, 0)),
        expected["original_shape_breakable"]
    );
    assert_eq!(
        json!(cache.header.is_breakable_shape(1, 0)),
        expected["appended_shape_breakable"]
    );

    let world = CollisionScene::movement_probe(&cache, &BTreeSet::new()).unwrap();
    for (probe, height) in [
        (&input["present_probe"], &expected["present_ground_y"]),
        (&input["absent_probe"], &expected["absent_ground_y"]),
    ] {
        let [x, z] = serde_json::from_value::<[f64; 2]>(probe.clone()).unwrap();
        let actual = world.triangles().ground(x, z, 2.0, 0.0, 0x10);
        assert_eq!(&json!(actual.map(|hit| hit.y)), height);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 runtime with fixed scene models"]
fn prepared_paris_vehicle_blocks_player_and_weapon_queries() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let mut map = maps
        .game_map(
            0x0800_0000_0000_0891,
            MODE_ASSAULT,
            "Assault",
            false,
            &[6, 6],
        )
        .unwrap();
    let car = map
        .scene_collision
        .iter()
        .find(|row| row.placeable == 1582)
        .unwrap();
    assert_eq!(car.placement.model, 0x7C40);
    let [x, y, z] = car.placement.translation.map(f64::from);
    let scene = assets
        .prepare_custom(map.clone(), 0, START_IMMEDIATELY)
        .unwrap();
    // Build the historical composition under the same map and mode to also exercise the cache key.
    map.scene_collision.clear();
    let baseline = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let body = scene.heroes.get(SOLDIER).unwrap().body;

    for (dx, dz, yaw) in [
        (1.0, 0.0, 16384),
        (-1.0, 0.0, -16384),
        (0.0, 1.0, 0),
        (0.0, -1.0, 32768),
    ] {
        let [sx, sz] = [x - dx * 3.0, z - dz * 3.0];
        let floor = baseline
            .movement_index()
            .ground(sx, sz, y + 0.5, y - 1.0, 0x10)
            .unwrap()
            .y;
        let walk = |scene: &PreparedScene| {
            let mut mover = scene
                .player_spawn_mover_at(body, 1, [sx, floor, sz], yaw)
                .unwrap();
            let mut nearest = f64::INFINITY;
            for frame in 1..=240 {
                mover
                    .step(
                        scene.movement_index(),
                        Command {
                            frame,
                            yaw,
                            forward: 127,
                            ..Command::default()
                        },
                        TICK_PERIOD.as_secs_f64(),
                        |_, _| {},
                    )
                    .unwrap();
                let [px, _, pz] = mover.pose().position;
                nearest = nearest.min((px - x).hypot(pz - z));
            }
            nearest
        };
        let (before, after) = (walk(&baseline), walk(&scene));
        eprintln!("Paris vehicle {dx} {dz}: {before:.3} m before, {after:.3} m after");
        assert!(
            before < 0.1 && after > 1.45,
            "Paris vehicle {dx} {dz}: {before:.3} m before, {after:.3} m after"
        );
    }

    assert!(
        !Arc::ptr_eq(&scene.combat_rays, &scene.ground),
        "expanded weapon cache must be active"
    );
    let origin = [x, y + 3.0, z];
    let direction = [0.0, -1.0, 0.0];
    let category = weapon_terrain_category(&scene.combat_rays);
    let hit = scene
        .combat_rays
        .cast_weapon_ray(origin, direction, 2.9, category, None)
        .unwrap()
        .wall
        .expect("the shot should hit the chassis");
    assert!(matches!(
        scene.combat_rays.ray_source(hit),
        Some(StaticRaySource::Placement { .. })
    ));
    assert!(
        baseline
            .combat_rays
            .cast_weapon_ray(origin, direction, 2.9, category, None)
            .unwrap()
            .wall
            .is_none()
    );
    let projectile = MeshProbe {
        points: &[[0.0; 3]],
        start: origin.map(|axis| axis as f32),
        end: [x as f32, (y + 0.1) as f32, z as f32],
        radius: 0.05,
        category,
    };
    assert!(
        scene
            .combat_sweeps
            .as_ref()
            .unwrap()
            .projectile_sweep(projectile)
            .unwrap()
            .is_some()
    );
    assert!(
        baseline
            .combat_sweeps
            .as_ref()
            .unwrap()
            .projectile_sweep(projectile)
            .unwrap()
            .is_none()
    );
}
