use std::{collections::BTreeSet, fs::File, path::PathBuf, sync::Arc};

use sha2::{Digest, Sha256};

use super::*;
use crate::{
    collision_cache::{CollisionCache, Mesh, Placement, Shape, Triangle, read_movement_cache},
    collision_index::SceneTriangle,
    collision_scene::CollisionScene,
    contact_mesh::ContactMesh,
};

#[test]
fn room_layer_centre_support_takes_precedence_over_the_street() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/room-layer-support-v1.json"
    ))
    .unwrap();
    let height = fixture["platform_height"].as_f64().unwrap();
    let pitch = fixture["rotation_about_z"].as_f64().unwrap();
    let x = fixture["mover_x"].as_f64().unwrap();
    let error = fixture["maximum_height_error"].as_f64().unwrap();
    let corners = [[-2.0, 0.0, -2.0], [-2.0, 0.0, 5.0], [5.0, 0.0, -2.0]];
    let rays = TriangleIndex::new([SceneTriangle {
        vertices: corners,
        mask: MOVER,
        surface: 0,
    }])
    .unwrap();
    let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let settings = MoverSettings {
        ground_circle_rays: 0,
        ..MoverSettings::default()
    };
    let probe = GroundProbe::new(&settings).unwrap();
    for (mask, surface, expected) in [
        (MOVER, 0, height + x * pitch.tan()),
        (MOVER, 1, 0.0),
        (0x8, 0, 0.0),
    ] {
        let mesh = Arc::new(
            ContactMesh::new(
                Mesh {
                    vertices: corners.map(|point| point.map(|axis| axis as f32)).to_vec(),
                    triangles: vec![Triangle {
                        corners: [0, 1, 2],
                        wings: [-1; 3],
                        mask,
                        surface,
                    }],
                },
                [1.0; 3],
                mask,
            )
            .unwrap(),
        );
        let shape = StaticShape::new(
            StaticGeometry::Mesh(mesh),
            Some(ContactFrame {
                translation: [0.0, height as f32, 0.0],
                rotation: [
                    0.0,
                    0.0,
                    (pitch * 0.5).sin() as f32,
                    (pitch * 0.5).cos() as f32,
                ],
            }),
        )
        .unwrap();
        let layer = ContactWorld::with_layer(Arc::clone(&world), vec![shape]).unwrap();
        let result = probe
            .probe(
                &rays,
                &layer,
                &settings,
                ProbePose {
                    feet: [x, height, 0.0],
                    velocity: [0.0; 3],
                    spring: 0.0,
                    crouched: false,
                    airborne: false,
                },
                0.016,
                0x10,
            )
            .unwrap();
        assert_eq!(result.supporting_shape, (expected != 0.0).then_some(0));
        let found = result.ground.unwrap();
        assert!(
            (found.y - expected).abs() < error,
            "{found:?}, expected {expected}"
        );
        if expected != 0.0 {
            assert!((found.normal[0] + pitch.sin()).abs() < error, "{found:?}");
        }
    }

    let edge = &fixture["hull_edge_witness"];
    let hull = Hull {
        mask: MOVER,
        centroid: [0.0; 3],
        vertices: Vec::new(),
        planes: serde_json::from_value(edge["planes"].clone()).unwrap(),
        faces: Vec::new(),
        half_edges: Vec::new(),
    };
    let witness: Vec3 = serde_json::from_value(edge["point"].clone()).unwrap();
    let normals: [Vec3; 2] = serde_json::from_value(edge["cast_normals"].clone()).unwrap();
    let x = edge["probe_x"].as_f64().unwrap() as f32;
    let rotation = [
        0.0,
        0.0,
        (pitch * 0.5).sin() as f32,
        (pitch * 0.5).cos() as f32,
    ];
    let frame = ContactFrame {
        translation: [0.0, height as f32, 0.0],
        rotation,
    };
    let expected = frame.place([x, witness[1], 0.0]);
    let centre = frame.place([-x, witness[1], 0.0]);
    let centre_face = |point: Vec3| {
        hull_centre_face(
            &hull,
            frame,
            [f64::from(point[0]), f64::from(point[2])],
            [f64::from(point[1] + 1.0), f64::from(point[1] - 1.0)],
        )
    };
    assert!(centre_face(expected).is_none());
    let (point, _) = centre_face(centre).unwrap();
    assert!((point[1] - centre[1]).abs() < FACE_SLACK);
    for normal in normals {
        let normal = rotate(frame.rotation, normal);
        let padded = add(frame.place(witness), scale(normal, SKIN));
        let (point, normal) =
            hull_support_face(&hull, frame, padded, normal, probe.slope_cos32).unwrap();
        let actual = plane_height(
            add(expected, [0.0, 1.0, 0.0]),
            sub(expected, [0.0, 1.0, 0.0]),
            point,
            normal,
        );
        assert!((actual - expected[1]).abs() < FACE_SLACK);
    }
}

#[test]
fn swept_platform_carry_preserves_subgrid_motion() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/room-layer-support-v1.json"
    ))
    .unwrap();
    let height = fixture["platform_height"].as_f64().unwrap();
    let error = fixture["maximum_height_error"].as_f64().unwrap();
    let corners = [[-2.0, 0.0, -2.0], [-2.0, 0.0, 5.0], [5.0, 0.0, -2.0]];
    let rays = TriangleIndex::new([SceneTriangle {
        vertices: corners,
        mask: MOVER,
        surface: 0,
    }])
    .unwrap();
    let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let settings = MoverSettings {
        ground_circle_rays: 0,
        ..MoverSettings::default()
    };
    let mesh = Arc::new(
        ContactMesh::new(
            Mesh {
                vertices: corners.map(|point| point.map(|axis| axis as f32)).to_vec(),
                triangles: vec![Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: MOVER,
                    surface: 0,
                }],
            },
            [1.0; 3],
            MOVER,
        )
        .unwrap(),
    );
    let translated_layer = |offset: f64| {
        let shape = StaticShape::new(
            StaticGeometry::Mesh(Arc::clone(&mesh)),
            Some(ContactFrame {
                translation: [offset as f32, height as f32, 0.0],
                ..ContactFrame::IDENTITY
            }),
        )
        .unwrap();
        Arc::new(ContactWorld::with_layer(Arc::clone(&world), vec![shape]).unwrap())
    };
    let mut mover =
        crate::mover::Mover::new(settings, translated_layer(0.0), [0.0, height, 0.0], 0, 0x10)
            .unwrap();
    let dx = fixture["carry_per_tick"].as_f64().unwrap();
    let ticks = fixture["carry_ticks"].as_u64().unwrap() as u32;
    for frame in 1..=ticks {
        mover
            .set_room_contacts(
                translated_layer(f64::from(frame) * dx),
                Some(([dx, 0.0, 0.0], &world)),
                0.016,
            )
            .unwrap();
        mover
            .step(
                &rays,
                crate::commands::Command {
                    frame,
                    ..Default::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        assert!(
            (mover.pose().position[1] - height).abs() < error,
            "{}",
            frame
        );
    }
    assert!(
        (mover.pose().position[0] - f64::from(ticks) * dx).abs() < error,
        "{:?}",
        mover.pose()
    );
}

#[test]
fn edge_sweep_supports_walkable_faces_and_rejects_non_ground_surfaces() {
    let vertices = [[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [3.0, 0.0, 0.0]];
    let settings = MoverSettings::default();
    let probe = GroundProbe::new(&settings).unwrap();
    for (x, surface, height, under) in [
        (1.0, 0, Some(0.0), false),
        (-0.125, 0, Some(0.0), false),
        (-0.5, 0, None, false),
        (1.0, 1, None, true),
    ] {
        let rays = TriangleIndex::new([SceneTriangle {
            vertices,
            mask: MOVER,
            surface,
        }])
        .unwrap();
        let mesh = Mesh {
            vertices: vertices
                .map(|vertex| vertex.map(|axis| axis as f32))
                .to_vec(),
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: MOVER,
                surface,
            }],
        };
        let mesh = Arc::new(ContactMesh::new(mesh, [1.0; 3], MOVER).unwrap());
        let world = ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(mesh), None).unwrap(),
        ])
        .unwrap();
        let pose = ProbePose {
            feet: [x, 0.125, 1.0],
            velocity: [0.0; 3],
            spring: 0.0,
            crouched: false,
            airborne: false,
        };
        let result = probe
            .probe(&rays, &world, &settings, pose, 0.016, MOVER)
            .unwrap();
        match height {
            Some(height) => assert!((result.ground.unwrap().y - height).abs() < 1e-6),
            None => assert!(result.ground.is_none()),
        }
        assert_eq!(result.non_ground_under, under);
    }
}

#[test]
fn sloped_mesh_support_uses_the_same_height_at_the_centre_and_edge() {
    use crate::{commands::Command, mover::Mover, mover_posture::IN_AIR};

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/ground-support-v1.json"
    ))
    .unwrap();
    let edge = &fixture["sloped_edge"];
    let vertices: [[f64; 3]; 3] = serde_json::from_value(edge["vertices"].clone()).unwrap();
    let centre_x = edge["centre_x"].as_f64().unwrap();
    let edge_x = edge["edge_x"].as_f64().unwrap();
    let z = edge["z"].as_f64().unwrap();
    let slope = edge["slope"].as_f64().unwrap();
    let initial_y = edge["initial_feet_y"].as_f64().unwrap();
    let tolerance = edge["maximum_height_error"].as_f64().unwrap();
    let ticks = edge["ticks"].as_u64().unwrap() as u32;
    let mesh = ContactMesh::new(
        Mesh {
            vertices: vertices.map(|point| point.map(|axis| axis as f32)).to_vec(),
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: MOVER,
                surface: 0,
            }],
        },
        [1.0; 3],
        MOVER,
    )
    .unwrap();
    let shape = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap();
    let settings = MoverSettings::default();
    let probe = GroundProbe::new(&settings).unwrap();

    let rays = TriangleIndex::new([SceneTriangle {
        vertices,
        mask: MOVER,
        surface: 0,
    }])
    .unwrap();
    let world = Arc::new(ContactWorld::new(vec![shape]).unwrap());
    for x in [centre_x, edge_x] {
        let expected_y = vertices[0][1] + x * slope;
        let feet = [x, initial_y, z];
        let support = probe
            .probe(
                &rays,
                &world,
                &settings,
                ProbePose {
                    feet,
                    velocity: [0.0; 3],
                    spring: 0.0,
                    crouched: false,
                    airborne: false,
                },
                0.016,
                MOVER,
            )
            .unwrap()
            .ground
            .unwrap();
        assert!((support.y - expected_y).abs() < tolerance, "{support:?}");

        let mut mover =
            Mover::new(settings, Arc::clone(&world), [x, expected_y, z], 0, MOVER).unwrap();
        for frame in 1..=ticks {
            mover
                .step(
                    &rays,
                    Command {
                        frame,
                        ..Command::default()
                    },
                    0.016,
                    |_, _| {},
                )
                .unwrap();
            let pose = mover.pose();
            assert_eq!(pose.flags & IN_AIR, 0, "{frame}: {pose:?}");
            assert!(
                (pose.position[1] - expected_y).abs() < tolerance,
                "{frame}: {pose:?}, expected height {expected_y}"
            );
        }

        let gap = edge["raised_panel_gap"].as_f64().unwrap();
        let penetration = edge["landing_penetration"].as_f64().unwrap();
        let descent = edge["landing_velocity"].as_f64().unwrap();
        let airborne_probe = |feet_y, airborne| {
            probe
                .probe(
                    &rays,
                    &world,
                    &settings,
                    ProbePose {
                        feet: [x, feet_y, z],
                        velocity: [0.0, descent, 0.0],
                        spring: 0.0,
                        crouched: false,
                        airborne,
                    },
                    0.016,
                    MOVER,
                )
                .unwrap()
                .ground
        };
        assert!(airborne_probe(expected_y - gap, true).is_none());
        let landing = airborne_probe(expected_y - penetration, true).unwrap();
        assert!((landing.y - expected_y).abs() < tolerance, "{landing:?}");
        if x == edge_x {
            assert!(airborne_probe(expected_y - gap, false).is_none());
        }
    }
}

#[test]
fn broken_placement_stops_supporting_centre_ray_and_edge_sweep() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/map-breakable-placement-v1.json"
    ))
    .unwrap();
    let support = &fixture["movement_support"];
    let placement = support["placement"].as_u64().unwrap() as usize;
    let intact = support["intact_height"].as_f64().unwrap();
    let broken = support["broken_height"].as_f64().unwrap();
    let floor = Mesh {
        vertices: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [3.0, 0.0, 0.0]],
        triangles: vec![Triangle {
            corners: [0, 1, 2],
            wings: [-1; 3],
            mask: MOVER,
            surface: 0,
        }],
    };
    let cache = CollisionCache {
        header: serde_json::from_value(serde_json::json!({
            "meshes": [[3, 1]], "hulls": 0, "models": 1, "placements": 1,
            "identifiers": [], "breakable_model_shapes": { "0": [0] },
            "breakable_placement_ids": { "0": placement },
        }))
        .unwrap(),
        meshes: vec![floor.clone()],
        hulls: vec![],
        models: vec![vec![Shape::Mesh {
            mesh: floor,
            mask: MOVER,
        }]],
        placements: vec![Placement {
            model: 0,
            group: 0,
            translation: [0.0, intact as f32, 0.0],
            scale: [1.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }],
    };
    let identifiers = BTreeSet::new();
    let scene = CollisionScene::movement_probe(&cache, &identifiers).unwrap();
    let world = ContactWorld::from_movement_cache(cache, &identifiers).unwrap();
    let settings = MoverSettings::default();
    let probe = GroundProbe::new(&settings).unwrap();
    for x in [1.0, -0.125] {
        let breaks = BreakableState::new();
        let pose = ProbePose {
            feet: [x, intact, 1.0],
            velocity: [0.0; 3],
            spring: 0.0,
            crouched: false,
            airborne: false,
        };
        let height = || {
            probe
                .probe_with_breakables(
                    scene.triangles(),
                    &world,
                    &settings,
                    pose,
                    0.016,
                    MOVER,
                    Some(&breaks),
                )
                .unwrap()
                .ground
                .unwrap()
                .y
        };
        assert!((height() - intact).abs() < 0.02);
        breaks.mark_broken(placement);
        assert!((height() - broken).abs() < 0.02);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range movement cache"]
fn practice_range_ground_probes_match_face_projected_reference() {
    let path =
        PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap()).join("collision/0688.col");
    let cache = read_movement_cache(File::open(path).unwrap()).unwrap();
    let identifiers = BTreeSet::new();
    let scene = CollisionScene::movement_probe(&cache, &identifiers).unwrap();
    let world = ContactWorld::from_movement_cache(cache, &identifiers).unwrap();
    let rays = scene.triangles();
    let base = MoverSettings::default();
    let probe = GroundProbe::new(&base).unwrap();
    let mut digest = Sha256::new();
    let (mut hits, mut under_count) = (0, 0);
    for n in 0..1536 {
        let x = 54.0 + f64::from(n * 39 % 161 - 80) / 4.0;
        let z = 42.0 + f64::from(n * 67 % 177 - 88) / 4.0;
        let category = [8, 16, 24][(n % 3) as usize];
        let centre = rays.ground(x, z, 20.0, -8.0, category);
        let reference = rays.ground(
            x + f64::from(n % 3 - 1) * 0.25,
            z + 0.25,
            20.0,
            -8.0,
            category,
        );
        let level = if n % 2 == 0 { centre } else { reference };
        let y = level.map_or(1.0, |hit| (hit.y * 64.0 + 0.5).floor() / 64.0)
            + [-0.25, -0.046875, 0.0, 0.0625, 0.25, 0.375, 0.875][(n % 7) as usize];
        let pose = ProbePose {
            feet: [x, y, z],
            velocity: [
                f64::from(n % 19 - 9) / 2.0,
                f64::from(n % 13 - 6) / 2.0,
                f64::from(n % 23 - 11) / 2.0,
            ],
            spring: [0.0, 0.0625, -0.0625, 0.125][(n % 4) as usize],
            crouched: n % 4 == 1,
            airborne: n % 5 == 1,
        };
        let dt = [0.016, 0.032, 0.064][(n / 3 % 3) as usize];
        let settings = if n % 23 == 1 {
            MoverSettings {
                gravity_scale: 0.0,
                ..base
            }
        } else {
            base
        };
        let result = probe
            .probe(rays, &world, &settings, pose, dt, category)
            .unwrap();
        digest.update([
            u8::from(result.ground.is_some()),
            u8::from(result.non_ground_under),
        ]);
        under_count += u32::from(result.non_ground_under);
        if let Some(ground) = result.ground {
            hits += 1;
            digest.update(ground.mask.to_le_bytes());
            digest.update(ground.surface.to_le_bytes());
            for value in std::iter::once(ground.y)
                .chain(ground.normal)
                .chain([ground.plane_offset])
            {
                digest.update(((value * 1048576.0 + 0.5).floor() as i64).to_le_bytes());
            }
        }
    }
    // Standing ground-probe rise is capped to `step_up` (commit 453dc36c), which drops
    // 2 overhead ceiling-snap false hits (636 -> 634) on Practice Range.
    assert_eq!((hits, under_count), (634, 78));
    assert_eq!(
        format!("{:x}", digest.finalize()),
        "e50beb9277c42cda097ce0d87eeb60afe5c02714898503b0a4086039dff67931"
    );
}

#[test]
fn slope_probe_handles_combined_approach_overhangs_scaled_meshes_and_hull_edges() {
    let settings = MoverSettings::default();
    let probe = GroundProbe::new(&settings).unwrap();

    // 1. Airborne horizontal + vertical approach onto a 40-deg slope (slope=0.8)
    let ramp = [[0.0, 0.0, -3.0], [0.0, 0.0, 3.0], [4.0, 3.2, -3.0]];
    let rays = TriangleIndex::new([SceneTriangle {
        vertices: ramp,
        mask: MOVER,
        surface: 0,
    }])
    .unwrap();
    let mesh = ContactMesh::new(
        Mesh {
            vertices: ramp.map(|p| p.map(|v| v as f32)).to_vec(),
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: MOVER,
                surface: 0,
            }],
        },
        [1.0; 3],
        MOVER,
    )
    .unwrap();
    let world = ContactWorld::new(vec![
        StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
    ])
    .unwrap();
    // At x=1.0, ramp_y = 0.80. Falling vy=-5.5 while moving vx=5.5 closes by ~0.16m in 16ms.
    let hit = probe
        .probe(
            &rays,
            &world,
            &settings,
            ProbePose {
                feet: [1.0, 0.66, -1.0],
                velocity: [5.5, -5.5, 0.0],
                spring: 0.0,
                crouched: false,
                airborne: true,
            },
            0.016,
            MOVER,
        )
        .unwrap()
        .ground
        .expect("combined horizontal+vertical slope approach should land");
    assert!((hit.y - 0.80).abs() < 1e-4, "{hit:?}");

    // 2. Overhead raised panel above max_landing_y must not mask a real floor at feet_y.
    let floor = [[-2.0, 0.0, -2.0], [-2.0, 0.0, 2.0], [2.0, 0.0, -2.0]];
    let overhang = [[-2.0, 0.35, -2.0], [-2.0, 0.35, 2.0], [2.0, 0.35, -2.0]];
    let stacked_rays = TriangleIndex::new([
        SceneTriangle {
            vertices: floor,
            mask: MOVER,
            surface: 0,
        },
        SceneTriangle {
            vertices: overhang,
            mask: MOVER,
            surface: 0,
        },
    ])
    .unwrap();
    let empty_world = ContactWorld::new(Vec::new()).unwrap();
    let under = probe
        .probe(
            &stacked_rays,
            &empty_world,
            &settings,
            ProbePose {
                feet: [-0.5, 0.0, -0.5],
                velocity: [0.0, -1.0, 0.0],
                spring: 0.0,
                crouched: false,
                airborne: true,
            },
            0.016,
            MOVER,
        )
        .unwrap()
        .ground
        .expect("lower floor under overhead placement should still support landing");
    assert!(under.y.abs() < 1e-6, "{under:?}");

    // 3. Large uniform placement scale (> 5x) must still resolve face() on edge sweeps.
    let scaled_mesh = Arc::new(
        ContactMesh::new(
            Mesh {
                vertices: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.4, 0.0]],
                triangles: vec![Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: MOVER,
                    surface: 0,
                }],
            },
            [8.0; 3],
            MOVER,
        )
        .unwrap(),
    );
    let scaled_world = ContactWorld::new(vec![
        StaticShape::new(StaticGeometry::Mesh(scaled_mesh), None).unwrap(),
    ])
    .unwrap();
    let empty_rays = TriangleIndex::new([]).unwrap();
    let scaled_hit = probe
        .probe(
            &empty_rays,
            &scaled_world,
            &settings,
            ProbePose {
                feet: [-0.125, -0.05, 1.0],
                velocity: [0.0; 3],
                spring: 0.0,
                crouched: false,
                airborne: false,
            },
            0.016,
            MOVER,
        )
        .unwrap()
        .ground
        .expect("scaled sloped placement mesh should resolve face()");
    assert!((scaled_hit.y - (-0.05)).abs() < 2e-3, "{scaled_hit:?}");

    // 4. Pitched hull edge witness prefers the walkable slope face over a steep side face.
    let slope_n = [-0.5_f32, 0.866_025_4, 0.0];
    let steep_n = [0.965_925_8_f32, 0.258_819_04, 0.0];
    let edge_pt = [1.0_f32, 1.0, 0.0];
    let hull = Hull {
        mask: MOVER,
        centroid: [0.0; 3],
        vertices: Vec::new(),
        planes: vec![
            [steep_n[0], steep_n[1], steep_n[2], dot(steep_n, edge_pt)],
            [slope_n[0], slope_n[1], slope_n[2], dot(slope_n, edge_pt)],
        ],
        faces: Vec::new(),
        half_edges: Vec::new(),
    };
    // Blended GJK normal leans slightly more toward the steep side wall than the top slope.
    let blended = orpheus_collision::contact_math::normalize([0.75, 0.66, 0.0]);
    let padded = add(edge_pt, scale(blended, SKIN));
    let (_, chosen_normal) = hull_support_face(
        &hull,
        ContactFrame::IDENTITY,
        padded,
        blended,
        probe.slope_cos32,
    )
    .expect("walkable hull face should be chosen");
    assert!(
        chosen_normal[1] > probe.slope_cos32,
        "expected walkable slope normal, got {chosen_normal:?}"
    );
}

#[test]
fn standing_probe_does_not_snap_through_overhead_slab() {
    let settings = MoverSettings::default();
    let probe = GroundProbe::new(&settings).unwrap();
    let floor = |y: f64| {
        [
            SceneTriangle {
                vertices: [[-4.0, y, -4.0], [-4.0, y, 4.0], [4.0, y, 4.0]],
                mask: MOVER,
                surface: 0,
            },
            SceneTriangle {
                vertices: [[-4.0, y, -4.0], [4.0, y, 4.0], [4.0, y, -4.0]],
                mask: MOVER,
                surface: 0,
            },
        ]
    };
    // Lower ramp floor at y=0.0 and overhead slab at y=1.20 (inside pogo+radius, above step_up).
    let mut tris = Vec::new();
    tris.extend(floor(0.0));
    tris.extend(floor(1.20));
    let rays = TriangleIndex::new(tris).unwrap();
    let world = ContactWorld::new(Vec::new()).unwrap();
    let hit = probe
        .probe(
            &rays,
            &world,
            &settings,
            ProbePose {
                feet: [0.0, 0.0, 0.0],
                velocity: [0.0, 0.0, 0.0],
                spring: 0.0,
                crouched: false,
                airborne: false,
            },
            0.016,
            MOVER,
        )
        .unwrap()
        .ground
        .expect("lower floor should be detected beneath overhead slab");
    assert!(
        hit.y.abs() < 1e-3,
        "standing probe must stay on lower floor y=0.0, got y={}",
        hit.y
    );
}
