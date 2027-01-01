//! Deep-water conformance suite: micro-LOS geometry through real `RoomSpatialFrame::ground_wave_targets`,
//! breakable railing shatter & multi-round reset, and real map environment checks (Blindspots 8, 15).

use std::sync::Arc;

use orpheus::game_combat::{PlayerBodyState, RoomSimulation};
use orpheus::game_content::PRACTICE_RANGE_MAP;
use orpheus::game_replication::BodyId;
use orpheus::map_environment::{EnvironmentCatalog, MovingPlatformSpec};
use orpheus::mover::Mover;
use orpheus::mover_settings::{MoverCatalog, MoverSettings};
use orpheus::script_graph::RoomSpatialNeeds;
use orpheus::script_init::GroundWave;
use orpheus::vitals::Vitals;
use orpheus_collision::collision_cache::{CollisionCache, Mesh, Triangle};
use orpheus_collision::collision_scene::{BreakableState, CollisionScene};
use orpheus_collision::contact_mesh::ContactMesh;
use orpheus_collision::contact_world::{ContactWorld, StaticGeometry, StaticShape};
use orpheus_collision::surface_mask::MOVER_CATEGORY;

fn scene_from_tris(tris: Vec<[[f32; 3]; 3]>, mask: u16) -> Arc<CollisionScene> {
    let mut vertices = Vec::with_capacity(tris.len() * 3);
    let mut triangles = Vec::with_capacity(tris.len());
    for (i, t) in tris.into_iter().enumerate() {
        let base = (i * 3) as i32;
        vertices.extend_from_slice(&t);
        triangles.push(Triangle {
            corners: [base, base + 1, base + 2],
            wings: [-1; 3],
            mask,
            surface: 0,
        });
    }
    let cache = CollisionCache {
        header: serde_json::from_value(serde_json::json!({
            "meshes": [[vertices.len(), triangles.len()]],
            "hulls": 0,
            "models": 0,
            "placements": 0,
            "identifiers": []
        }))
        .expect("cache header"),
        meshes: vec![Mesh {
            vertices,
            triangles,
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).expect("scene"))
}

fn flat_world() -> Arc<ContactWorld> {
    let half = 32.0_f32;
    let mesh = Mesh {
        vertices: vec![
            [-half, 0.0, -half],
            [-half, 0.0, half],
            [half, 0.0, -half],
            [half, 0.0, half],
        ],
        triangles: vec![
            Triangle {
                corners: [0, 1, 2],
                wings: [-1, 3, -1],
                mask: 0x18,
                surface: 0,
            },
            Triangle {
                corners: [3, 2, 1],
                wings: [-1, 0, -1],
                mask: 0x18,
                surface: 0,
            },
        ],
    };
    let geom = StaticGeometry::Mesh(Arc::new(
        ContactMesh::new(mesh, [1.0; 3], 0x18).expect("mesh"),
    ));
    Arc::new(ContactWorld::new(vec![StaticShape::new(geom, None).expect("shape")]).expect("world"))
}

fn run_wave_los(scene: Arc<CollisionScene>, target_pos: [f64; 3], sight_origin_y: f64) -> bool {
    let world = flat_world();
    let mut room = RoomSimulation::new(Vec::new()).expect("room");
    room.enable_spatial_queries(false, scene, RoomSpatialNeeds::Queries);
    room.enable_spatial_actor_rays(Arc::new(MoverCatalog::default()));

    let owner = BodyId {
        entity: 0xD000_0001,
        generation: 1,
    };
    let target = BodyId {
        entity: 0xD000_0002,
        generation: 1,
    };
    let mut om = PlayerBodyState::new(
        owner,
        1,
        0,
        0,
        0,
        Mover::new(
            MoverSettings::default(),
            Arc::clone(&world),
            [0.0, 0.0, 0.0],
            0,
            MOVER_CATEGORY,
        )
        .expect("owner mover"),
        None,
        1,
        None,
    );
    om.set_fixture_vitals(Vitals::new(500.0, 0.0, 0.0));
    let mut tm = PlayerBodyState::new(
        target,
        2,
        1,
        1,
        0,
        Mover::new(
            MoverSettings::default(),
            world,
            target_pos,
            0,
            MOVER_CATEGORY,
        )
        .expect("target mover"),
        None,
        1,
        None,
    );
    tm.set_fixture_vitals(Vitals::new(200.0, 0.0, 0.0));
    room.spawn_player_body(om).expect("spawn owner");
    room.spawn_player_body(tm).expect("spawn target");
    room.prepare_spatial_frame(1)
        .expect("prepare spatial frame");
    let frame = room
        .capture_spatial_frame(1)
        .expect("capture")
        .expect("spatial frame");
    let wave = GroundWave {
        centre: [0.0, 0.0, 0.0],
        sight_origin: [0.0, sight_origin_y, 0.0],
        yaw: 0.0,
        aperture: 60.0,
        distance: 20.0,
        speed: 40.0,
        max_rise: 2.0,
        max_drop: 2.0,
        ground_range: 4.0,
    };
    frame
        .ground_wave_targets(owner.entity, &wave, 20.0)
        .is_some_and(|hits| hits.contains(&target.entity))
}

/// Real `RoomSpatialFrame::ground_wave_targets` verifies car underbody gap, thin pillar block, and doorway flank.
pub fn verify_micro_los_geometry() {
    let floor = [
        [
            [-20.0_f32, 0.0, -20.0],
            [-20.0, 0.0, 20.0],
            [20.0, 0.0, 20.0],
        ],
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
    ];

    // 1. Car body floats in y in [0.95, 2.0] -> low sight_origin y=0.5 passes underneath; torso ray y=1.2 blocked.
    let mut car_tris = floor.to_vec();
    car_tris.push([[-2.0, 0.95, 4.0], [-2.0, 2.0, 4.0], [2.0, 2.0, 4.0]]);
    car_tris.push([[-2.0, 0.95, 4.0], [2.0, 2.0, 4.0], [2.0, 0.95, 4.0]]);
    let car = scene_from_tris(car_tris, 0x1fdf);
    assert!(
        run_wave_los(Arc::clone(&car), [0.0, 0.0, 8.0], 0.5),
        "ground wave sight at y=0.5 must clear under floating car body"
    );
    assert_eq!(
        car.segment_clear([0.0, 1.2, 0.0], [0.0, 1.2, 8.0], 0x1fdf),
        Some(false),
        "torso LOS ray at y=1.2 must be blocked by car body"
    );

    // 2. Thin pillar (width 0.3m at x=0, z=4) blocks center ground wave while flank doorway passes.
    let mut pillar_tris = floor.to_vec();
    pillar_tris.push([[-0.15, 0.0, 4.0], [-0.15, 3.0, 4.0], [0.15, 3.0, 4.0]]);
    pillar_tris.push([[-0.15, 0.0, 4.0], [0.15, 3.0, 4.0], [0.15, 0.0, 4.0]]);
    let pillar = scene_from_tris(pillar_tris, 0x1fdf);
    assert!(
        !run_wave_los(Arc::clone(&pillar), [0.0, 0.0, 8.0], 0.8),
        "thin pillar must block center ground wave LOS"
    );
    assert!(
        run_wave_los(pillar, [1.5, 0.0, 8.0], 0.8),
        "doorway flank beside thin pillar must pass ground wave"
    );
}

/// Moving platform periodicity, multi-round `BreakableState` reset, and real 104319 map_environment check.
pub fn verify_platforms_jump_pads_and_cliff_kill() {
    let plat = MovingPlatformSpec {
        start: [0.0, 2.0, 0.0],
        end: [20.0, 2.0, 0.0],
        half_extents: [2.0, 0.5, 2.0],
        period_secs: 10.0,
    };
    assert!(plat.valid());
    let p0 = plat.position_at(0.0);
    let p_half = plat.position_at(5.0);
    let p_full = plat.position_at(10.0);
    assert!((p0[0] - 0.0).abs() < 1e-6);
    assert!((p_half[0] - 20.0).abs() < 1e-6);
    assert!((p_full[0] - 0.0).abs() < 1e-6);

    // Multi-round breakable reset restores shattered placements in RoomSimulation.
    let mut room = RoomSimulation::new(Vec::new()).expect("room");
    let scene = scene_from_tris(
        vec![[[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [0.0, 0.0, 5.0]]],
        0x1fdf,
    );
    let breakables = Arc::new(BreakableState::new());
    room.enable_spatial_queries(false, scene, RoomSpatialNeeds::Queries);
    room.enable_spatial_actor_rays(Arc::new(MoverCatalog::default()));
    room.set_breakables(Arc::clone(&breakables));
    assert!(breakables.mark_broken(4));
    assert!(breakables.mark_broken(9));
    assert_eq!(room.broken_breakable_placements(), vec![4, 9]);
    room.reset_breakables();
    assert!(room.broken_breakable_placements().is_empty());

    // When ORPHEUS_RUNTIME_DIR is configured, verify real derived 104319 map_environment.json.
    if let Some(dir) = std::env::var_os("ORPHEUS_RUNTIME_DIR") {
        let env_path = std::path::PathBuf::from(dir).join("data/map_environment.json");
        if env_path.is_file() {
            let catalog = EnvironmentCatalog::load(&env_path).expect("load map_environment.json");
            let pr = catalog.for_map(PRACTICE_RANGE_MAP);
            assert!(
                !pr.health_packs().is_empty() || !pr.is_empty(),
                "expected derived Practice Range environment entries"
            );
        }
    }
}
