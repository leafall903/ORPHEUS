use super::*;

#[test]
fn prepare_scene_filters_health_packs_and_ultimate_station_by_mode() {
    use serde_json::json;
    let map_guid = 0x0800_0000_0000_0688_u64;
    let mode_a = 0x0230_0000_0000_0018_u64;
    let mode_b = 0x0230_0000_0000_0014_u64;
    let env_json = json!({
        "version": 1,
        "maps": {
            format!("0x{map_guid:016X}"): {
                "lethal_volumes": [],
                "ultimate_station": {
                    "mode": format!("0x{mode_a:016X}"),
                    "position": [51.0, 1.0, 38.7],
                    "radius": 1.35,
                    "height": 1.8,
                    "visuals": [
                        { "definition": "0x0400000000007701", "height_offset": 0.0 },
                        { "definition": "0x0400000000007702", "height_offset": 1.5 }
                    ]
                },
                "health_packs": [
                    { "position": [1.0, 0.0, 1.0], "mega": false, "placeable": 100 },
                    { "position": [2.0, 0.0, 2.0], "mega": true,  "placeable": 101, "modes": [format!("0x{mode_a:016X}")] },
                    { "position": [3.0, 0.0, 3.0], "mega": false, "placeable": 102, "modes": [format!("0x{mode_b:016X}")] }
                ]
            }
        }
    });
    let environment = EnvironmentCatalog::from_json(&env_json.to_string()).unwrap();
    let mode_entry = json!({
        "teams": {
            "0": { "controller": "0x0580000000000001" }
        }
    });
    let node = |pos: usize, class: &str, state: usize, fields: serde_json::Value| {
        json!({
            "pos": pos,
            "uid": pos,
            "rid": pos,
            "remote": -1,
            "state": state,
            "client_only": false,
            "server_only": false,
            "class": class,
            "fields": fields
        })
    };
    let graph = |index: u32,
                 nodes: Vec<serde_json::Value>,
                 states: serde_json::Value,
                 sync_vars: serde_json::Value| {
        json!({
            "index": index,
            "items": nodes.len(),
            "nodes": nodes,
            "entries": [],
            "states": states,
            "remote": [],
            "sync_vars": sync_vars,
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 4,
                "m_statesBitCount": 4,
                "m_remoteSyncNodesBitCount": 4,
                "m_syncVarsBitCount": 4
            }
        })
    };
    let subscript = |pos: usize, state: usize, target: &str| {
        node(
            pos,
            "STU_37D754C8",
            state,
            json!({ "m_36F7B64C": { "m_36F7B64C": { "m_C974E369": { "m_graph": target } } } }),
        )
    };
    let bundle = json!({
        "version": 1,
        "graphs": [
            graph(
                1,
                vec![
                    node(0, "STU_0E913A0B", 0, json!({ "m_0FC04765": { "m_identifier": 8419 } })),
                    subscript(1, 1, "0x0580000000000002"),
                ],
                json!([0, 1]),
                json!([[8419, 0, 1]]),
            ),
            graph(
                2,
                vec![
                    subscript(0, 0, "0x0580000000000003"),
                    subscript(1, 1, "0x0580000000000004"),
                ],
                json!([0, 1]),
                json!([]),
            ),
            graph(3, vec![], json!([]), json!([[25377, 0, 1]])),
            graph(4, vec![], json!([]), json!([])),
            json!({
                "index": 5,
                "items": 1,
                "nodes": [
                    {
                        "pos": 0,
                        "uid": 0,
                        "rid": 0,
                        "remote": 0,
                        "state": 0,
                        "client_only": false,
                        "server_only": false,
                        "class": "STU_9D7BF987",
                        "fields": { "m_2BBEEAB8": true }
                    }
                ],
                "entries": [],
                "states": [0],
                "remote": [0],
                "sync_vars": [[14206, 0, 1], [14463, 0, 1]],
                "containers": {},
                "unknown_nodes": [],
                "fields": {},
                "header": {
                    "m_nodesBitCount": 4,
                    "m_statesBitCount": 4,
                    "m_remoteSyncNodesBitCount": 4,
                    "m_syncVarsBitCount": 4
                }
            }),
        ],
        "modes": {
            format!("0x{mode_a:016X}"): mode_entry,
            format!("0x{mode_b:016X}"): mode_entry
        },
        "mode_scripts": {
            format!("0x{mode_a:016X}"): {
                "pve": false,
                "scripted_loading": false,
                "teams": { "0": { "controller": "0x0580000000000001" } }
            },
            format!("0x{mode_b:016X}"): {
                "pve": false,
                "scripted_loading": false,
                "teams": { "0": { "controller": "0x0580000000000001" } }
            }
        },
        "bodies": {},
        "missing": []
    });
    let collision_dir = std::env::temp_dir().join(format!(
        "orpheus-prepare-scene-mode-filter-{}",
        std::process::id()
    ));
    fs::create_dir_all(&collision_dir).unwrap();
    let col_path = collision_dir.join(format!("{:04X}.col", map_guid as u32));
    fs::write(&col_path, b"").unwrap();
    let empty_cache = crate::collision_cache::CollisionCache {
        header: serde_json::from_value(json!({
            "meshes": [],
            "hulls": 0,
            "models": 0,
            "placements": 0,
            "identifiers": []
        }))
        .unwrap(),
        meshes: vec![],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let empty_scene =
        Arc::new(CollisionScene::movement_probe(&empty_cache, &BTreeSet::new()).unwrap());
    let empty_collision = MapCollision {
        movement_cache: format!("{:04X}.col", map_guid as u32),
        ground: Arc::clone(&empty_scene),
        combat_rays: Arc::clone(&empty_scene),
        combat_sweeps: None,
        fracture_zones: Default::default(),
        contacts: None,
    };
    let stamp = file_stamp(&col_path);
    let collisions: Vec<(CollisionCacheEntryKey, MapCollision)> = [mode_a, mode_b]
        .into_iter()
        .map(|mode| {
            (
                CollisionCacheEntryKey {
                    path: col_path.clone(),
                    key: CollisionKey {
                        map: map_guid,
                        mode,
                        scene: Vec::new(),
                        contacts: true,
                    },
                    movement: stamp.clone(),
                    rays: None,
                    keys: None,
                },
                empty_collision.clone(),
            )
        })
        .collect();
    let mut assets = SceneAssets {
        runtime_root: PathBuf::new(),
        junkenstein_validation: None,
        collision: collision_dir.clone(),
        trace_contacts: false,
        shared: Arc::new(SharedSceneAssets {
            environment,
            maps: Default::default(),
            status_scripts: crate::status_catalog::StatusScriptsCatalog::empty_shared(),
            junkenstein_map_world: PathBuf::new(),
            collisions: Mutex::new(collisions),
            mode_props: BTreeMap::new(),
            graphs: Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap()),
            codecs: None,
            owner_body_factories: Mutex::default(),
            bots: BotCatalog::default(),
            movers: Arc::new(MoverCatalog::with_entries([
                (
                    crate::mover_settings::SOLDIER_BODY,
                    crate::mover_settings::MoverSettings::default(),
                ),
                (
                    0x0400_0000_0000_1403,
                    crate::mover_settings::MoverSettings::default(),
                ),
            ])),
            hurt_volumes: Arc::new(HurtVolumeCatalog::default()),
            actor_voice: None,
            anim_timing: None,
            stats: Arc::new(StatsCatalog::default()),
            heroes: Arc::new(HeroCatalog::default()),
            pools: Arc::new(PoolCatalog::default()),
            combat_voice: Arc::new(CombatVoiceCatalog::default()),
            game_params: Arc::default(),
            skin_resolver: Arc::default(),
        }),
    };
    let make_map = |mode_guid: u64| {
        let mut map = GameMap::practice_range();
        map.map_guid = map_guid;
        map.mode_guid = mode_guid;
        map
    };

    let matching = assets
        .prepare_scene(make_map(mode_a), None, None, None)
        .unwrap();
    let matching_packs: Vec<u32> = matching.simulation().configured_health_pack_ids();
    assert_eq!(
        matching_packs,
        vec![100, 101],
        "matching mode must include common and mode-specific health packs only"
    );
    let matching_station_creates: Vec<(u32, u64)> = matching
        .simulation()
        .initial_creates()
        .unwrap()
        .into_iter()
        .filter_map(|u| match (u.entity, u.operation) {
            (id @ (0xa000_00e8 | 0xa000_00e9), Some(crate::world::Operation::Create(c))) => {
                Some((id, c.definition))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        matching_station_creates,
        vec![
            (0xa000_00e8, 0x0400_0000_0000_7701),
            (0xa000_00e9, 0x0400_0000_0000_7702),
        ],
        "matching mode must emit configured ultimate_station visual definitions verbatim"
    );

    let other = assets
        .prepare_scene(make_map(mode_b), None, None, None)
        .unwrap();
    let other_packs: Vec<u32> = other.simulation().configured_health_pack_ids();
    assert_eq!(
        other_packs,
        vec![100, 102],
        "non-matching mode must exclude mode_a pack and keep common + mode_b packs"
    );
    let other_station_creates: Vec<u32> = other
        .simulation()
        .initial_creates()
        .unwrap()
        .into_iter()
        .map(|u| u.entity)
        .filter(|id| matches!(*id, 0xa000_00e8 | 0xa000_00e9))
        .collect();
    assert!(
        other_station_creates.is_empty(),
        "non-matching mode must not emit ultimate_station visual creates"
    );
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/scene-collision-fall-height-v1.json"
    ))
    .unwrap();
    let lowest = fixture["lowest"].as_f64().unwrap();
    let fallback = fixture["fallback_height"].as_f64().unwrap();
    let authored = fixture["authored_height"].as_f64().unwrap();
    assert_eq!(fallback, lowest - 100.0);
    let empty_env = &matching.simulation().config().environment;
    assert!(!empty_env.lethal_at([0.0, fallback, 0.0]));
    assert!(!empty_env.lethal_at([0.0, 0.0, 0.0]));

    let triangles: Vec<[[f32; 3]; 3]> =
        serde_json::from_value(fixture["movement_triangles"].clone()).unwrap();
    let cache = crate::collision_cache::CollisionCache {
        header: serde_json::from_value(json!({
            "meshes": [[triangles.len() * 3, triangles.len()]],
            "hulls": 0, "models": 0, "placements": 0, "identifiers": []
        }))
        .unwrap(),
        meshes: vec![crate::collision_cache::Mesh {
            vertices: triangles.iter().flatten().copied().collect(),
            triangles: (0..triangles.len() as i32)
                .map(|i| crate::collision_cache::Triangle {
                    corners: [3 * i, 3 * i + 2, 3 * i + 1],
                    wings: [-1; 3],
                    mask: MOVER_CATEGORY,
                    surface: 0,
                })
                .collect(),
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let ground = Arc::new(CollisionScene::movement_probe(&cache, &BTreeSet::new()).unwrap());
    assert_eq!(ground.triangles().lowest(), lowest);
    assert!(ground.triangles().triangle_count() > 0);
    {
        let mut collisions = assets.shared.collisions.lock().unwrap();
        for (_, collision) in collisions.iter_mut() {
            collision.ground = Arc::clone(&ground);
        }
    }
    let prepared = assets
        .prepare_scene(make_map(mode_a), None, None, None)
        .unwrap();
    let env = &prepared.simulation().config().environment;
    assert!(!env.lethal_at([0.0, fallback, 0.0]));
    assert!(!env.lethal_at([0.0, fallback + 0.01, 0.0]));

    let shared = Arc::get_mut(&mut assets.shared).unwrap();
    shared.environment = EnvironmentCatalog::from_json(
        &json!({"version": 1, "maps": {
            format!("0x{map_guid:016X}"): {"fall_height": authored, "lethal_volumes": []}
        }})
        .to_string(),
    )
    .unwrap();
    let prepared = assets
        .prepare_scene(make_map(mode_a), None, None, None)
        .unwrap();
    let env = &prepared.simulation().config().environment;
    assert!(env.lethal_at([0.0, authored, 0.0]));
    assert!(!env.lethal_at([0.0, authored + 0.01, 0.0]));
    drop(fs::remove_dir_all(&collision_dir));
}

#[test]
fn prepare_scene_filters_spawn_room_visuals_against_barriers_and_replaced_placements() {
    use crate::game_content::CaptureCourse;
    use crate::room_primitives::{BarrierEntry, BarrierKind};
    use serde_json::json;

    let map_guid = 0x0800_0000_0000_0688_u64;
    let mode_a = 0x0230_0000_0000_0018_u64;
    let mode_b = 0x0230_0000_0000_0014_u64;
    // Health packs use distinct placeables: the catalog rejects one placeable
    // being claimed by both a health pack and a spawn room visual.
    let env_json = json!({
        "version": 1,
        "maps": {
            format!("0x{map_guid:016X}"): {
                "lethal_volumes": [],
                "ultimate_station": {
                    "mode": format!("0x{mode_a:016X}"),
                    "position": [51.0, 1.0, 38.7],
                    "radius": 1.35,
                    "height": 1.8,
                    "visuals": [
                        { "definition": "0x0400000000007701", "height_offset": 0.0 },
                        { "definition": "0x0400000000007702", "height_offset": 1.5 }
                    ]
                },
                "health_packs": [
                    { "position": [1.0, 0.0, 1.0], "mega": false, "placeable": 200 },
                    { "position": [2.0, 0.0, 2.0], "mega": true,  "placeable": 201, "modes": [format!("0x{mode_a:016X}")] },
                    { "position": [3.0, 0.0, 3.0], "mega": false, "placeable": 202, "modes": [format!("0x{mode_b:016X}")] }
                ],
                "spawn_room_visuals": [
                    { "placeable": 100, "graph": 1, "hidden": [false, true] },
                    { "placeable": 101, "graph": 1, "hidden": [false, true] },
                    { "placeable": 102, "graph": 1, "hidden": [false, true], "modes": [format!("0x{mode_b:016X}")] },
                    { "placeable": 103, "graph": 1, "hidden": [false, true] }
                ]
            }
        }
    });
    let environment = EnvironmentCatalog::from_json(&env_json.to_string()).unwrap();
    let mode_entry = json!({
        "teams": {
            "0": { "controller": "0x0580000000000001" }
        }
    });
    let node = |pos: usize, class: &str, state: usize, fields: serde_json::Value| {
        json!({
            "pos": pos,
            "uid": pos,
            "rid": pos,
            "remote": -1,
            "state": state,
            "client_only": false,
            "server_only": false,
            "class": class,
            "fields": fields
        })
    };
    let graph = |index: u32,
                 nodes: Vec<serde_json::Value>,
                 states: serde_json::Value,
                 sync_vars: serde_json::Value| {
        json!({
            "index": index,
            "items": nodes.len(),
            "nodes": nodes,
            "entries": [],
            "states": states,
            "remote": [],
            "sync_vars": sync_vars,
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 4,
                "m_statesBitCount": 4,
                "m_remoteSyncNodesBitCount": 4,
                "m_syncVarsBitCount": 4
            }
        })
    };
    let subscript = |pos: usize, state: usize, target: &str| {
        node(
            pos,
            "STU_37D754C8",
            state,
            json!({ "m_36F7B64C": { "m_36F7B64C": { "m_C974E369": { "m_graph": target } } } }),
        )
    };
    let bundle = json!({
        "version": 1,
        "graphs": [
            graph(
                1,
                vec![
                    node(0, "STU_0E913A0B", 0, json!({ "m_0FC04765": { "m_identifier": 8419 } })),
                    subscript(1, 1, "0x0580000000000002"),
                ],
                json!([0, 1]),
                json!([[8419, 0, 1]]),
            ),
            graph(
                2,
                vec![
                    subscript(0, 0, "0x0580000000000003"),
                    subscript(1, 1, "0x0580000000000004"),
                ],
                json!([0, 1]),
                json!([]),
            ),
            graph(3, vec![], json!([]), json!([[25377, 0, 1]])),
            graph(4, vec![], json!([]), json!([])),
            json!({
                "index": 5,
                "items": 1,
                "nodes": [
                    {
                        "pos": 0,
                        "uid": 0,
                        "rid": 0,
                        "remote": 0,
                        "state": 0,
                        "client_only": false,
                        "server_only": false,
                        "class": "STU_9D7BF987",
                        "fields": { "m_2BBEEAB8": true }
                    }
                ],
                "entries": [],
                "states": [0],
                "remote": [0],
                "sync_vars": [[14206, 0, 1], [14463, 0, 1]],
                "containers": {},
                "unknown_nodes": [],
                "fields": {},
                "header": {
                    "m_nodesBitCount": 4,
                    "m_statesBitCount": 4,
                    "m_remoteSyncNodesBitCount": 4,
                    "m_syncVarsBitCount": 4
                }
            }),
        ],
        "modes": {
            format!("0x{mode_a:016X}"): mode_entry,
            format!("0x{mode_b:016X}"): mode_entry
        },
        "mode_scripts": {
            format!("0x{mode_a:016X}"): {
                "pve": false,
                "scripted_loading": false,
                "teams": { "0": { "controller": "0x0580000000000001" } }
            },
            format!("0x{mode_b:016X}"): {
                "pve": false,
                "scripted_loading": false,
                "teams": { "0": { "controller": "0x0580000000000001" } }
            }
        },
        "bodies": {},
        "missing": []
    });
    let collision_dir = std::env::temp_dir().join(format!(
        "orpheus-prepare-scene-visual-filter-{}",
        std::process::id()
    ));
    fs::create_dir_all(&collision_dir).unwrap();
    let col_path = collision_dir.join(format!("{:04X}.col", map_guid as u32));
    fs::write(&col_path, b"").unwrap();
    let empty_cache = crate::collision_cache::CollisionCache {
        header: serde_json::from_value(json!({
            "meshes": [],
            "hulls": 0,
            "models": 0,
            "placements": 0,
            "identifiers": []
        }))
        .unwrap(),
        meshes: vec![],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let empty_scene =
        Arc::new(CollisionScene::movement_probe(&empty_cache, &BTreeSet::new()).unwrap());
    let empty_collision = MapCollision {
        movement_cache: format!("{:04X}.col", map_guid as u32),
        ground: Arc::clone(&empty_scene),
        combat_rays: Arc::clone(&empty_scene),
        combat_sweeps: None,
        fracture_zones: Default::default(),
        contacts: None,
    };
    let stamp = file_stamp(&col_path);
    let collisions: Vec<(CollisionCacheEntryKey, MapCollision)> = [mode_a, mode_b]
        .into_iter()
        .map(|mode| {
            (
                CollisionCacheEntryKey {
                    path: col_path.clone(),
                    key: CollisionKey {
                        map: map_guid,
                        mode,
                        scene: Vec::new(),
                        contacts: true,
                    },
                    movement: stamp.clone(),
                    rays: None,
                    keys: None,
                },
                empty_collision.clone(),
            )
        })
        .collect();
    let assets = SceneAssets {
        runtime_root: PathBuf::new(),
        junkenstein_validation: None,
        collision: collision_dir.clone(),
        trace_contacts: false,
        shared: Arc::new(SharedSceneAssets {
            environment,
            maps: Default::default(),
            status_scripts: crate::status_catalog::StatusScriptsCatalog::empty_shared(),
            junkenstein_map_world: PathBuf::new(),
            collisions: Mutex::new(collisions),
            mode_props: BTreeMap::new(),
            graphs: Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap()),
            codecs: None,
            owner_body_factories: Mutex::default(),
            bots: BotCatalog::default(),
            movers: Arc::new(MoverCatalog::with_entries([
                (
                    crate::mover_settings::SOLDIER_BODY,
                    crate::mover_settings::MoverSettings::default(),
                ),
                (
                    0x0400_0000_0000_1403,
                    crate::mover_settings::MoverSettings::default(),
                ),
            ])),
            hurt_volumes: Arc::new(HurtVolumeCatalog::default()),
            actor_voice: None,
            anim_timing: None,
            stats: Arc::new(StatsCatalog::default()),
            heroes: Arc::new(HeroCatalog::default()),
            pools: Arc::new(PoolCatalog::default()),
            combat_voice: Arc::new(CombatVoiceCatalog::default()),
            game_params: Arc::default(),
            skin_resolver: Arc::default(),
        }),
    };
    let make_map = |mode_guid: u64| {
        let mut map = GameMap::practice_range();
        map.map_guid = map_guid;
        map.mode_guid = mode_guid;
        map.placeables = vec![100, 101, 102, 103];
        map.practice_barriers = vec![BarrierEntry::new(103, BarrierKind::Overlay, Vec::new())];
        map.capture_course = Some(CaptureCourse {
            barriers: vec![BarrierEntry::new(100, BarrierKind::Overlay, Vec::new())],
            later_spawns: Vec::new(),
            room_models: BTreeMap::new(),
            speed_scale: 1.0,
            barrier_scripts: Default::default(),
            control: None,
        });
        map
    };

    let scene = assets
        .prepare_scene(make_map(mode_a), None, None, None)
        .unwrap();
    assert_eq!(
        scene.map().placeables,
        vec![100, 102, 103],
        "barrier-owned and mode-mismatched visuals keep their base placements; only a clean visual replaces one"
    );
    let retained: Vec<u32> = scene
        .simulation()
        .config()
        .environment
        .spawn_room_visuals
        .iter()
        .map(|visual| visual.placeable)
        .collect();
    assert_eq!(
        retained,
        vec![101],
        "only the mode-applicable visual with no objective barrier survives preparation"
    );
    drop(fs::remove_dir_all(&collision_dir));
}

#[test]
fn plan_walk_prefers_navigation_world_and_falls_back_around_dynamic_hull() {
    use orpheus_collision::{
        collision_cache::{CollisionCache, Mesh, Triangle},
        contact_hull::box_hull,
        contact_math::ContactFrame,
        contact_world::{StaticGeometry, StaticShape},
    };
    use orpheus_physics::{
        nav_chunks::{MapNavigation, TacticalVolume},
        nav_pathfinding::NavigationWorld,
    };

    let floor = Mesh {
        vertices: vec![
            [-10.0, 0.0, -10.0],
            [-10.0, 0.0, 10.0],
            [10.0, 0.0, -10.0],
            [10.0, 0.0, 10.0],
        ],
        triangles: vec![
            Triangle {
                corners: [0, 1, 2],
                wings: [-1, 1, -1],
                mask: MOVER_CATEGORY,
                surface: 0,
            },
            Triangle {
                corners: [3, 2, 1],
                wings: [-1, 0, -1],
                mask: MOVER_CATEGORY,
                surface: 0,
            },
        ],
    };
    let cache = CollisionCache {
        header: serde_json::from_value(serde_json::json!({
            "meshes": [[4, 2]],
            "hulls": 0,
            "models": 0,
            "placements": 0,
            "identifiers": [],
        }))
        .unwrap(),
        meshes: vec![floor],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let ground = Arc::new(CollisionScene::movement_probe(&cache, &BTreeSet::new()).unwrap());
    let movers = MoverCatalog::with_entries([(
        crate::mover_settings::SOLDIER_BODY,
        crate::mover_settings::MoverSettings::default(),
    )]);
    let vol = |x: f64, z: f64, neighbours: Vec<u32>| TacticalVolume {
        floor: [x, 0.0, z],
        origin: [0, 0, 0],
        size: [2, 1, 2],
        neighbours,
        walkable: vec![0xF],
        bounds: None,
        flags: 0,
    };
    let nav = NavigationWorld::from_map_navigation(
        MapNavigation {
            map: "TEST".into(),
            chunk: "0x0BC0001200000000".into(),
            volumes: vec![
                vol(0.0, 0.0, vec![1]),
                vol(3.0, 2.0, vec![0, 2]),
                vol(0.0, 4.0, vec![1]),
            ],
        },
        None,
    );

    // Clear floor: plan_walk follows the tactical volume detour through (3.0, 0.0, 2.0).
    let open = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let queries = BotQueries::new(false, &movers, &ground, Some(&open)).with_navigation(Some(&nav));
    match queries.plan_walk(
        crate::mover_settings::SOLDIER_BODY,
        MOVER_CATEGORY,
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 4.0],
    ) {
        crate::navigation::PathQuery::Found(path) => {
            assert!(
                path.iter().any(|p| p[0] > 2.5 && (p[2] - 2.0).abs() < 0.5),
                "expected tactical volume waypoint (3, 0, 2), got {path:?}"
            );
        }
        other => panic!("expected PathQuery::Found, got {other:?}"),
    }

    // Dynamic ContactWorld Hull blocking the tactical waypoint (3, 0, 2) -> falls back to grid A*.
    let wall = StaticShape::new(
        StaticGeometry::Hull(Arc::new(box_hull([1.5, 1.5, 1.5], MOVER_CATEGORY))),
        Some(ContactFrame {
            translation: [3.0, 1.5, 2.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }),
    )
    .unwrap();
    let blocked = Arc::new(ContactWorld::new(vec![wall]).unwrap());
    let queries =
        BotQueries::new(false, &movers, &ground, Some(&blocked)).with_navigation(Some(&nav));
    match queries.plan_walk(
        crate::mover_settings::SOLDIER_BODY,
        MOVER_CATEGORY,
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 4.0],
    ) {
        crate::navigation::PathQuery::Found(path) => {
            assert!(
                path.iter().all(|p| p[0] < 1.5),
                "expected fallback straight path avoiding blocked (3, 0, 2), got {path:?}"
            );
        }
        other => panic!("expected fallback PathQuery::Found, got {other:?}"),
    }
}

#[test]
fn validate_completeness_rejects_missing_assets_and_accepts_complete_scene() {
    use serde_json::json;

    let hero_guid = 0x02E0_0000_0000_006E_u64;
    let body_guid = 0x0400_0000_0000_03CF_u64;
    let empty_assets = SceneAssets {
        junkenstein_validation: None,
        runtime_root: PathBuf::new(),
        collision: PathBuf::new(),
        trace_contacts: false,
        shared: Arc::new(SharedSceneAssets {
            maps: crate::game_content::MapCatalog::from_json("{}").unwrap(),
            junkenstein_map_world: PathBuf::new(),
            collisions: Mutex::new(Vec::new()),
            mode_props: BTreeMap::new(),
            environment: EnvironmentCatalog::default(),
            status_scripts: Arc::new(crate::status_catalog::StatusScriptsCatalog::default()),
            graphs: Arc::new(
                GraphStore::from_json(br#"{"version":1,"missing":[],"graphs":[],"bodies":{}}"#)
                    .unwrap(),
            ),
            codecs: None,
            owner_body_factories: Mutex::new(BTreeMap::new()),
            bots: BotCatalog::default(),
            movers: Arc::new(MoverCatalog::default()),
            hurt_volumes: Arc::new(HurtVolumeCatalog::default()),
            actor_voice: None,
            anim_timing: None,
            combat_voice: Arc::new(CombatVoiceCatalog::default()),
            stats: Arc::new(StatsCatalog::default()),
            heroes: Arc::new(HeroCatalog::default()),
            pools: Arc::new(PoolCatalog::default()),
            game_params: Arc::new(crate::game_params::GameParamsCatalog::default()),
            skin_resolver: Arc::new(crate::skin_resolver::SkinResolver::default()),
        }),
    };
    let err = empty_assets.validate_completeness().unwrap_err();
    assert!(err.to_string().contains("hero catalog is empty"));

    let heroes = HeroCatalog::from_json(
        &json!({
            format!("0x{hero_guid:016X}"): {
                "name": "Fixture",
                "class": "Damage",
                "body": format!("0x{body_guid:016X}")
            }
        })
        .to_string(),
    )
    .unwrap();
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version": 1,
            "missing": [],
            "graphs": [{
                "index": 51,
                "items": 0,
                "nodes": [],
                "states": [],
                "entries": [],
                "remote": [],
                "sync_vars": [],
                "containers": {},
                "unknown_nodes": [],
                "fields": {
                    "m_publicSchema": {
                        "m_entries": [
                            {"m_varID": "0x00000000000000C7", "m_defaultValue": 200.0},
                            {"m_varID": "0x00000000000006C8", "m_defaultValue": 0.0},
                            {"m_varID": "0x00000000000000DD", "m_defaultValue": 0.0}
                        ]
                    }
                },
                "header": {
                    "m_nodesBitCount": 4,
                    "m_statesBitCount": 4,
                    "m_remoteSyncNodesBitCount": 4,
                    "m_syncVarsBitCount": 4
                }
            }],
            "bodies": {
                format!("0x{body_guid:016X}"): {
                    "hero": format!("0x{hero_guid:016X}"),
                    "name": "Fixture",
                    "graphs": [{"graph": 51, "m_75408640": 0}],
                    "weapons": []
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    // Missing pools and mover settings must fail fast.
    let mut partial = empty_assets;
    let shared = Arc::get_mut(&mut partial.shared).unwrap();
    shared.heroes = Arc::new(heroes);
    shared.graphs = Arc::new(graphs);
    assert!(partial.validate_completeness().is_err());

    // Add pools without mover -> still fails fast.
    let pools = PoolCatalog::from_graphs(&partial.graphs).unwrap();
    let shared = Arc::get_mut(&mut partial.shared).unwrap();
    shared.pools = Arc::new(pools);
    assert!(partial.validate_completeness().is_err());

    // Add mover for the body -> complete scene passes.
    let shared = Arc::get_mut(&mut partial.shared).unwrap();
    shared.movers = Arc::new(MoverCatalog::with_entries([(
        body_guid,
        crate::mover_settings::MoverSettings::default(),
    )]));
    assert!(partial.validate_completeness().is_ok());
}
