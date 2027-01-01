use super::*;
use crate::collision_cache::{HalfEdge, RAY_GEOMETRY, RAY_PROP_SCOPE, Triangle, chunk_guid};
use serde_json::json;

const MAP: u64 = 0x0800_0000_0000_0688;
const MODE_PROP: u64 = 0x2345;
const TEAM0: u16 = 0x08;
const TEAM1: u16 = 0x10;
const EXTRA: u16 = 0x80;
const ORIGIN: Vec3 = [0.0; 3];
const FORWARD: Vec3 = [0.0, 0.0, 1.0];

fn identity() -> RayCacheIdentity<'static> {
    RayCacheIdentity {
        map_guid: MAP,
        collision_ckey: "synthetic",
        placement_ckey: None,
        prop_records_sha256: None,
    }
}

fn wall(x: f32, z: f32, mask: u16, surface: u16) -> Mesh {
    Mesh {
        vertices: vec![[x - 1.0, -1.0, z], [x + 1.0, -1.0, z], [x, 1.0, z]],
        triangles: vec![Triangle {
            corners: [0, 1, 2],
            wings: [-1; 3],
            mask,
            surface,
        }],
    }
}

fn placement(group: u16, scale: [f32; 3]) -> Placement {
    Placement {
        model: 0,
        group,
        translation: [0.0, 0.0, 3.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale,
    }
}

fn fixture(expanded: bool) -> CollisionCache {
    let mut header = json!({
        "meshes": [[3, 1], [3, 1]], "hulls": 0, "models": 1, "placements": 1,
        "identifiers": [format!("{MODE_PROP:X}")],
    });
    if expanded {
        header["geometry"] = json!(RAY_GEOMETRY);
        header["category_mask"] = json!(0xffff);
        header["prop_scope"] = json!(RAY_PROP_SCOPE);
        header["map"] = json!(format!("0x{MAP:016X}"));
        header["chunk"] = json!(format!("0x{:016X}", chunk_guid(MAP)));
        header["ckey"] = json!("synthetic");
    }
    CollisionCache {
        header: serde_json::from_value(header).unwrap(),
        meshes: vec![wall(0.0, 1.0, TEAM0, 7), wall(0.0, 5.0, TEAM1, 11)],
        hulls: vec![],
        models: vec![vec![
            Shape::Sphere {
                center: [0.0; 3],
                radius: 1.0,
                mask: TEAM1,
            },
            Shape::Mesh {
                mask: TEAM1,
                mesh: wall(2.0, 0.0, EXTRA, 23),
            },
        ]],
        placements: vec![placement(1, [2.0; 3])],
    }
}

#[test]
fn segment_visibility_reports_unaddressable_or_over_budget_rays() {
    let scene = CollisionScene::movement_probe(&fixture(false), &BTreeSet::new()).unwrap();
    let outside = [f64::MAX, 0.0, 0.0];
    assert_eq!(scene.segment_clear(ORIGIN, outside, TEAM0), None);
    assert_eq!(scene.segment_clear(outside, ORIGIN, TEAM0), None);
    assert_eq!(scene.segment_clear(outside, outside, TEAM0), None);
    assert_eq!(
        scene.segment_clear([10.0, 0.0, 0.0], [10.0, 0.0, 1_000_000.0], TEAM0),
        None
    );
}

#[test]
fn checked_ray_distinguishes_bounded_hits_misses_and_unavailable_queries() {
    let scene =
        CollisionScene::expanded_rays(&fixture(true), &BTreeSet::from([MODE_PROP]), identity())
            .unwrap();
    let hit = scene
        .checked_cast_ray(ORIGIN, FORWARD, 1.0, TEAM1)
        .unwrap()
        .unwrap();
    assert_eq!(hit.distance, 1.0);
    assert_eq!(hit.point, [0.0, 0.0, 1.0]);
    assert_eq!(hit.normal, [0.0, 0.0, -1.0]);
    assert_eq!(
        scene.checked_cast_ray(ORIGIN, FORWARD, 0.5, TEAM1),
        Some(None)
    );
    for (origin, direction, length) in [
        (ORIGIN, FORWARD, 0.0),
        (ORIGIN, FORWARD, f64::NAN),
        (ORIGIN, [0.0; 3], 1.0),
        (ORIGIN, [f64::INFINITY, 0.0, 0.0], 1.0),
        ([f64::MAX, 0.0, 0.0], FORWARD, 1.0),
        (ORIGIN, [1.0, 0.0, 0.0], f64::MAX),
        ([10.0, 0.0, 0.0], FORWARD, 1_000_000.0),
    ] {
        assert_eq!(
            scene.checked_cast_ray(origin, direction, length, TEAM1),
            None
        );
    }
}

#[test]
fn expanded_scene_checks_provenance_filters_groups_and_prefers_triangle_ties() {
    let cache = fixture(true);
    assert!(matches!(
        CollisionScene::movement_probe(&cache, &BTreeSet::new()),
        Err(SceneError::Cache(_))
    ));
    let mut wrong = identity();
    wrong.collision_ckey = "wrong";
    assert!(matches!(
        CollisionScene::expanded_rays(&cache, &BTreeSet::new(), wrong),
        Err(SceneError::Cache(_))
    ));

    let baseline = CollisionScene::expanded_rays(&cache, &BTreeSet::new(), identity()).unwrap();
    let core = baseline
        .cast_ray(ORIGIN, FORWARD, 8.0, TEAM1)
        .unwrap()
        .unwrap();
    assert_eq!((core.distance, core.surface), (5.0, 11));
    assert_eq!(
        baseline.ray_source(core),
        Some(StaticRaySource::Mesh { index: 1 })
    );

    let mode =
        CollisionScene::expanded_rays(&cache, &BTreeSet::from([MODE_PROP]), identity()).unwrap();
    let round = mode.cast_ray(ORIGIN, FORWARD, 8.0, TEAM1).unwrap().unwrap();
    assert_eq!(
        (round.distance, round.point, round.normal, round.surface),
        (1.0, FORWARD, [0.0, 0.0, -1.0], 0)
    );
    let placed = Some(StaticRaySource::Placement {
        index: 0,
        model: 0,
        group: 1,
    });
    assert_eq!(mode.ray_source(round), placed);
    let tie = mode
        .cast_ray(ORIGIN, FORWARD, 8.0, TEAM0 | TEAM1)
        .unwrap()
        .unwrap();
    assert_eq!((tie.distance, tie.surface), (1.0, 7));
    assert_eq!(
        mode.ray_source(tie),
        Some(StaticRaySource::Mesh { index: 0 })
    );
    let mesh = mode
        .cast_ray([4.0, 0.0, 0.0], FORWARD, 8.0, EXTRA)
        .unwrap()
        .unwrap();
    assert_eq!((mesh.distance, mesh.mask, mesh.surface), (3.0, EXTRA, 23));
    assert_eq!(mode.ray_source(mesh), placed);

    use crate::{contact_gjk::sweep::MeshProbe, contact_world::ContactWorld};
    let fixture_data: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/map-combat-ray-geometry-v1.json"
    )))
    .unwrap();
    let sweep_contract = &fixture_data["placed_mesh_sweep"];
    let category = sweep_contract["query_category"].as_u64().unwrap() as u16;
    let excluded = sweep_contract["excluded_category"].as_u64().unwrap() as u16;
    let radius = sweep_contract["radius"].as_f64().unwrap() as f32;
    let identifiers = BTreeSet::from([MODE_PROP]);
    let sweep = |world: &ContactWorld, category| {
        world
            .projectile_sweep(MeshProbe {
                points: &[[0.0; 3]],
                radius,
                start: [4.0, 0.0, 0.0],
                end: [4.0, 0.0, 8.0],
                category,
            })
            .unwrap()
    };
    let expanded = ContactWorld::from_expanded_ray_cache(cache, &identifiers, identity()).unwrap();
    assert_eq!(category, mesh.mask);
    let hit = sweep(&expanded, category).expect("same placed face as the point ray");
    assert_eq!(hit.triangle, Some(0));
    assert!(sweep(&expanded, excluded).is_none());
    let movement = ContactWorld::from_movement_cache(fixture(false), &identifiers).unwrap();
    assert!(sweep(&movement, category).is_none());
}

#[test]
fn expanded_sphere_keeps_its_world_radius_at_a_scaled_placement() {
    use crate::{contact_gjk::sweep::MeshProbe, contact_world::ContactWorld};

    let fixture_data: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/map-combat-ray-geometry-v1.json"
    )))
    .unwrap();
    let contract = &fixture_data["scaled_placed_mesh_sweep"];
    let mut cache = fixture(true);
    cache.placements[0].scale = serde_json::from_value(contract["scale"].clone()).unwrap();
    let radius = serde_json::from_value(contract["radius"].clone()).unwrap();
    let mode = BTreeSet::from([MODE_PROP]);
    let rays = CollisionScene::expanded_rays(&cache, &mode, identity()).unwrap();
    let sweeps = ContactWorld::from_expanded_ray_cache(cache, &mode, identity()).unwrap();

    for path in contract["paths"].as_array().unwrap() {
        let origin: [f32; 3] = serde_json::from_value(path["origin"].clone()).unwrap();
        let ray = rays
            .cast_ray(origin.map(f64::from), FORWARD, 8.0, EXTRA)
            .unwrap();
        let sweep = sweeps
            .projectile_sweep(MeshProbe {
                points: &[[0.0; 3]],
                radius,
                start: origin,
                end: [origin[0], origin[1], 8.0],
                category: EXTRA,
            })
            .unwrap();
        assert_eq!(
            ray.is_some(),
            path["point_blocked"].as_bool().unwrap(),
            "{origin:?}"
        );
        assert_eq!(
            sweep.is_some(),
            path["sphere_blocked"].as_bool().unwrap(),
            "{origin:?}"
        );
    }
}

#[test]
fn movement_and_nonuniform_placement_keep_prisms_and_movement_strips_prop_surfaces() {
    let mode = BTreeSet::from([MODE_PROP]);
    let probe = CollisionScene::movement_probe(&fixture(false), &mode).unwrap();
    let round = probe
        .cast_ray(ORIGIN, FORWARD, 8.0, TEAM1)
        .unwrap()
        .unwrap();
    assert!((round.distance - 0.929_447_639_179_834_1).abs() < 2e-15);
    let mesh = probe
        .cast_ray([4.0, 0.0, 0.0], FORWARD, 8.0, EXTRA)
        .unwrap()
        .unwrap();
    assert_eq!((mesh.distance, mesh.surface), (3.0, 0));

    let mut cache = fixture(true);
    cache.placements[0].scale[0] = 1.0;
    let expanded = CollisionScene::expanded_rays(&cache, &mode, identity()).unwrap();
    let nonuniform = expanded
        .cast_ray(ORIGIN, FORWARD, 8.0, TEAM1)
        .unwrap()
        .unwrap();
    assert_eq!(nonuniform.distance, round.distance);
}

#[test]
fn hull_face_fan_preserves_order_and_rejects_a_nonclosing_cycle() {
    let mut hull = Hull {
        mask: TEAM1,
        centroid: [1.0, 0.0, 1.0],
        vertices: vec![
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 0.0, 2.0],
            [0.0, 0.0, 2.0],
        ],
        planes: vec![[0.0, 1.0, 0.0, 0.0]],
        faces: vec![0],
        half_edges: (0..4)
            .map(|origin| HalfEdge {
                twin: -1,
                origin,
                face: 0,
                next: (origin + 1) % 4,
            })
            .collect(),
    };
    let mut out = Vec::new();
    append_hull(&mut out, &hull).unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(
        out[0].vertices,
        [hull.vertices[0], hull.vertices[1], hull.vertices[2]].map(|point| point.map(f64::from))
    );
    assert_eq!(
        out[1].vertices,
        [hull.vertices[0], hull.vertices[2], hull.vertices[3]].map(|point| point.map(f64::from))
    );
    assert_eq!((out[0].mask, out[0].surface), (TEAM1, 0));
    hull.half_edges[3].next = 2;
    assert!(matches!(
        append_hull(&mut Vec::new(), &hull),
        Err(SceneError::InvalidGeometry(_))
    ));
}

#[test]
fn placement_applies_scale_xyzw_rotation_and_translation_in_reference_order() {
    let transform = Transform::from(Placement {
        translation: [4.0, 5.0, 6.0],
        scale: [2.0, 3.0, 4.0],
        rotation: [
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
        ],
        ..placement(0, [1.0; 3])
    });
    assert_eq!(
        transform.place([1.0, 2.0, 3.0]),
        [15.999_999_657_714_582, 11.0, 4.000_000_479_199_585]
    );
}

#[test]
fn weapon_ray_pierces_breakable_panels_until_solid_wall_and_tracks_broken_state() {
    let mut cache = fixture(true);
    cache.header.breakable_model_shapes.insert(0, vec![0]);
    cache.meshes = vec![wall(0.0, 6.0, TEAM0, 7)];
    cache.models = vec![vec![
        Shape::Mesh {
            mesh: wall(0.0, 0.0, TEAM0, 1),
            mask: TEAM0,
        },
        Shape::Mesh {
            mesh: wall(3.0, 0.5, TEAM0, 2),
            mask: TEAM0,
        },
    ]];
    cache.placements = vec![placement(0, [1.0; 3])];
    let scene = CollisionScene::expanded_rays(&cache, &BTreeSet::new(), identity()).unwrap();
    let state = BreakableState::new();

    let hit = scene
        .cast_weapon_ray(ORIGIN, FORWARD, 10.0, TEAM0, Some(&state))
        .unwrap();
    assert_eq!(hit.breakables, vec![(3.0, 0)]);
    let solid = hit.wall.expect("solid wall behind breakable");
    assert!((solid.distance - 6.0).abs() < 1e-6);

    assert!(state.mark_broken(0));
    assert!(!state.mark_broken(0));
    assert_eq!(state.broken_count(), 1);

    let after_break = scene
        .cast_weapon_ray(ORIGIN, FORWARD, 10.0, TEAM0, Some(&state))
        .unwrap();
    assert!(after_break.breakables.is_empty());
    assert!((after_break.wall.unwrap().distance - 6.0).abs() < 1e-6);

    let ray = scene
        .cast_ray_with_breakables(ORIGIN, FORWARD, 10.0, TEAM0, Some(&state))
        .unwrap()
        .unwrap();
    assert!((ray.distance - 6.0).abs() < 1e-6);
}

#[test]
fn cast_weapon_ray_pierces_more_than_sixteen_breakable_layers() {
    let mut cache = fixture(true);
    cache.header.breakable_model_shapes.insert(0, vec![0]);
    cache.meshes = vec![wall(0.0, 30.0, TEAM0, 7)];
    cache.models = vec![vec![Shape::Mesh {
        mesh: wall(0.0, 0.0, TEAM0, 1),
        mask: TEAM0,
    }]];
    cache.placements = (1..=20)
        .map(|i| Placement {
            model: 0,
            group: 0,
            translation: [0.0, 0.0, i as f32],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        })
        .collect();
    let scene = CollisionScene::expanded_rays(&cache, &BTreeSet::new(), identity()).unwrap();
    let state = BreakableState::new();

    let hit = scene
        .cast_weapon_ray(ORIGIN, FORWARD, 40.0, TEAM0, Some(&state))
        .unwrap();
    assert_eq!(hit.breakables.len(), 20);
    for (i, &(dist, idx)) in hit.breakables.iter().enumerate() {
        assert_eq!(idx, i);
        assert!((dist - (i + 1) as f64).abs() < 1e-5);
    }
    let solid = hit.wall.expect("solid wall behind all 20 breakables");
    assert!((solid.distance - 30.0).abs() < 1e-5);
}

#[test]
fn breakables_in_ground_wave_selects_only_cone_and_vertical_band() {
    let mut cache = fixture(true);
    cache.header.breakable_model_shapes.insert(0, vec![0]);
    cache.meshes = vec![];
    cache.models = vec![vec![Shape::Mesh {
        mesh: wall(0.0, 0.0, TEAM0, 1),
        mask: TEAM0,
    }]];
    cache.placements = vec![
        // Inside forward (+Z) cone at z=4.
        Placement {
            model: 0,
            group: 0,
            translation: [0.0, 0.0, 4.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        },
        // Behind origin (-Z) at z=-4.
        Placement {
            model: 0,
            group: 0,
            translation: [0.0, 0.0, -4.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        },
        // Beyond reach at z=12.
        Placement {
            model: 0,
            group: 0,
            translation: [0.0, 0.0, 12.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        },
        // Far above vertical band.
        Placement {
            model: 0,
            group: 0,
            translation: [0.0, 10.0, 4.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        },
    ];
    let scene = CollisionScene::expanded_rays(&cache, &BTreeSet::new(), identity()).unwrap();
    let state = BreakableState::new();
    let hit =
        scene.breakables_in_ground_wave([0.0, 0.0, 0.0], 0.0, 60.0, 8.0, -2.0, 2.5, Some(&state));
    assert_eq!(hit, vec![0]);
    assert!(state.mark_broken(0));
    let after =
        scene.breakables_in_ground_wave([0.0, 0.0, 0.0], 0.0, 60.0, 8.0, -2.0, 2.5, Some(&state));
    assert!(after.is_empty());
    state.clear();
    let reset =
        scene.breakables_in_ground_wave([0.0, 0.0, 0.0], 0.0, 60.0, 8.0, -2.0, 2.5, Some(&state));
    assert_eq!(reset, vec![0]);
}
