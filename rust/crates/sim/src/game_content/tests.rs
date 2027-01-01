use super::*;

const WAYPOINT_CONTRACT: &str =
    include_str!("../../../../../fixtures/behavior/payload-waypoint-placement-v1.json");

#[test]
fn payload_rail_preserves_authored_waypoint_placement_and_rejects_conflicts() {
    let contract: serde_json::Value = serde_json::from_str(WAYPOINT_CONTRACT).unwrap();
    let mut row = contract["input"]["map"].clone();
    let route = |row: &serde_json::Value| {
        let text = serde_json::json!({"0x80": row}).to_string();
        let catalog = MapCatalog::from_json(&text).unwrap();
        let map = &catalog.entries[&0x80];
        map.payload_route(&map.placeables, false)
    };
    let payload = route(&row).unwrap();
    assert_eq!(
        payload.nodes.len() as u64,
        contract["expected"]["node_count"].as_u64().unwrap()
    );
    let expected: BTreeMap<usize, u32> =
        serde_json::from_value(contract["expected"]["waypoint_placeables"].clone()).unwrap();
    let actual = payload
        .waypoints
        .iter()
        .map(|(&index, waypoint)| (index, waypoint.placeable))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(actual, expected);
    assert_eq!(payload.waypoints[&1].script_bindings[0].variables[&955], 0);
    assert_eq!(payload.waypoints[&2].script_bindings[0].variables[&955], 7);

    row["escort_rail"][0]["waypoint"] = row["escort_rail"][1]["waypoint"].clone();
    assert_eq!(
        route(&row).is_none(),
        contract["expected"]["reject_duplicate_placeable"]
            .as_bool()
            .unwrap()
    );
    row["escort_rail"][0]["waypoint"] = serde_json::Value::Null;
    row["escort_rail"][2]["waypoint"]["placeable"] = 18.into();
    assert_eq!(
        route(&row).is_none(),
        contract["expected"]["reject_checkpoint_mismatch"]
            .as_bool()
            .unwrap()
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires a freshly derived 104319 runtime with payload waypoint bindings"]
fn prepared_payload_route_resolves_authored_waypoints_by_node() {
    let contract: serde_json::Value = serde_json::from_str(WAYPOINT_CONTRACT).unwrap();
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::scene_assets::SceneAssets::load(&runtime).unwrap();
    for case in contract["prepared_cases"].as_array().unwrap() {
        let guid = |key: &str| parse_guid(case[key].as_str().unwrap()).unwrap();
        let map = catalog
            .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
            .unwrap();
        let route = map.payload_route.as_ref().unwrap();
        let expected: BTreeMap<usize, u32> =
            serde_json::from_value(case["waypoint_placeables"].clone()).unwrap();
        let graph = case["graph"].as_u64().unwrap() as u32;
        assert_eq!(route.waypoints.len(), expected.len());
        for (index, placeable) in expected {
            let waypoint = &route.waypoints[&index];
            assert_eq!(waypoint.placeable, placeable);
            assert_eq!(
                waypoint
                    .script_bindings
                    .iter()
                    .filter(|binding| binding.graph == graph)
                    .count(),
                1
            );
        }
        let sample = &case["sample"];
        let index = sample["node"].as_u64().unwrap() as usize;
        let vars = &route.waypoints[&index]
            .script_bindings
            .iter()
            .find(|binding| binding.graph == graph)
            .unwrap()
            .variables;
        assert_eq!(vars[&0x03bb], sample["wait_seconds"]);
        if sample["auto_drive_to"].is_number() {
            assert_eq!(vars[&0x0df4], true);
        }
        assert_eq!(
            vars[&0x3120]["m_7D7C86A1"],
            format!("0x0D600000{:08X}", sample["open_gate"].as_u64().unwrap())
        );
        assert_eq!(
            route.nodes[index].wait_seconds,
            sample["wait_seconds"].as_f64().unwrap()
        );
        assert_eq!(
            route.nodes[index].auto_drive_to,
            sample["auto_drive_to"].as_u64().map(|n| n as usize)
        );
        assets
            .prepare_custom(map, 0, crate::pvp_mode::START_IMMEDIATELY)
            .unwrap();
    }
}

const ARENA: &str = r#"{
    "0x80": {
        "name": "Fixture Arena",
        "modes": ["20", "0x21", "0X22", "0x0230000000000025"],
        "placeables": [8, 4, 8],
        "placeables_by_mode": {"0x20": [], "21": [3, 1, 3]},
        "spawns": [
            {"team": 1, "position": [8, 1, 0], "objectives": [[1, "attack"]]},
            {"team": 0, "position": [1, 1, 0], "objectives": [[2, "defense"]]},
            {"team": 0, "position": [9, 1, 0], "objectives": [[0, "defense"]], "ffa": true},
            {"team": 0, "position": [2, 1, 0], "objectives": [[0, "defense"]], "yaw": 90},
            {"team": 1, "position": [3, 1, 0], "objectives": null},
            {"team": 0, "position": [4, 1, 0], "objectives": [[1, "defense"], [0, "defense"]]},
            {"team": null, "position": [5, 1, 0]},
            {"position": [6, 1, 0], "ffa": false},
            {"team": 1, "position": [7, 1, 0], "ffa": true}
        ]
    },
    "0x81": {"name": "No points", "modes": ["20"], "spawns": null}
}"#;

#[test]
fn loads_external_catalog_and_keeps_the_practice_fallback() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("game_maps_174.json");
    let missing = MapCatalog::load(&path).unwrap();
    let practice = GameMap::practice_range();
    assert_eq!(missing.map_name(PRACTICE_RANGE_MAP), Some("Practice Range"));
    assert_eq!(
        missing.game_map(
            PRACTICE_RANGE_MAP,
            SCRIPTED_LOADING_MODES[0],
            "Ignored",
            true,
            &[9]
        ),
        Some(practice.clone())
    );
    assert_eq!(practice.placeables, [0x88, 0x22e, 0x234, 0x289]);
    assert_eq!(practice.team_sizes, [1, 0]);
    assert_eq!(
        practice.spawn_point(0, 0),
        Some(([54.56507, 1.0, 42.14788], -170.3434))
    );

    fs::write(&path, ARENA).unwrap();
    assert_eq!(
        MapCatalog::load(&path).unwrap().map_name(0x80),
        Some("Fixture Arena")
    );
    fs::write(&path, "{").unwrap();
    assert_eq!(
        MapCatalog::load(&path).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn dashboard_listing_sorts_stably_and_deduplicates_practice() {
    let catalog = MapCatalog::from_json(
        r#"{
        "0x9": {"name": "Same"},
        "0008": {"name": "Same"},
        "0x7": {},
        "0x0800000000000688": {"name": "Override"},
        "6": {"name": ""}
    }"#,
    )
    .unwrap();
    let listing = catalog.map_catalog();
    assert_eq!(
        listing
            .iter()
            .map(|entry| (entry.guid, entry.name.as_str()))
            .collect::<Vec<_>>(),
        [
            (6, "0x6"),
            (7, "0x7"),
            (PRACTICE_RANGE_MAP, "Practice Range"),
            (9, "Same"),
            (8, "Same")
        ]
    );
    assert_eq!(catalog.map_name(6), Some(""));
    assert_eq!(catalog.map_name(7), None);
    assert_eq!(catalog.map_name(50), None);
}

#[test]
fn uses_mode_placeables_and_first_objective_in_team_order() {
    let catalog = MapCatalog::from_json(ARENA).unwrap();
    let arena = catalog
        .game_map(0x80, 0x20, "Team Fixture", false, &[6, 5])
        .unwrap();
    assert_eq!(arena.mode_name, "Team Fixture");
    assert_eq!(arena.team_sizes, [6, 5]);
    assert!(arena.placeables.is_empty());
    assert_eq!(
        arena
            .spawns
            .iter()
            .map(|spawn| (spawn.team, spawn.position[0]))
            .collect::<Vec<_>>(),
        [
            (Some(0), 2.0),
            (Some(0), 4.0),
            (Some(1), 8.0),
            (Some(1), 3.0)
        ]
    );
    let mode_placeables = catalog.game_map(0x80, 0x21, "", false, &[]).unwrap();
    assert_eq!(mode_placeables.placeables, [3, 1, 3]);
    let fallback = catalog.game_map(0x80, 0x22, "", false, &[]).unwrap();
    assert_eq!(fallback.placeables, [8, 4, 8]);
    assert!(catalog.game_map(0x80, 0x23, "", false, &[]).is_none());
    assert!(
        catalog
            .game_map(0x80, 0x0230_0000_0000_0025, "", false, &[])
            .is_none()
    );
    assert!(catalog.game_map(0x81, 0x20, "", false, &[]).is_none());
}

#[test]
fn free_for_all_keeps_tagged_or_teamless_points_in_source_order() {
    let catalog = MapCatalog::from_json(ARENA).unwrap();
    let arena = catalog
        .game_map(0x80, 0x20, "FFA Fixture", true, &[8])
        .unwrap();
    assert!(arena.free_for_all);
    assert_eq!(arena.team_sizes, [8]);
    assert_eq!(
        arena
            .spawns
            .iter()
            .map(|spawn| (spawn.team, spawn.position[0]))
            .collect::<Vec<_>>(),
        [(Some(0), 9.0), (None, 5.0), (None, 6.0), (Some(1), 7.0)]
    );
    assert_eq!(arena.spawn_point(3, 0), Some(([5.0, 1.0, 0.0], 0.0)));
    assert_eq!(arena.spawn_point(0, 0), Some(([9.0, 1.0, 0.0], 0.0)));
}

#[test]
fn repeated_spawns_offset_along_local_right_and_left() {
    let catalog = MapCatalog::from_json(ARENA).unwrap();
    let arena = catalog.game_map(0x80, 0x20, "", false, &[]).unwrap();
    for (number, expected_z) in [(0, 0.0), (2, 1.5), (4, -1.5), (6, 3.0), (8, -3.0)] {
        let ([x, y, z], yaw) = arena.spawn_point(0, number).unwrap();
        assert!((x - 2.0).abs() < 1.0e-12);
        assert_eq!(y, 1.0);
        assert_eq!(z, expected_z);
        assert_eq!(yaw, 90.0);
    }
    assert_eq!(arena.spawn_point(0, 3), Some(([2.5, 1.0, 0.0], 0.0)));
    assert_eq!(arena.spawn_point(2, 3), Some(([3.0, 1.0, 0.0], 0.0)));
    assert_eq!(arena.spawn_point(2, 7), Some(([1.5, 1.0, 0.0], 0.0)));
    let empty = GameMap {
        spawns: Vec::new(),
        ..arena
    };
    assert_eq!(empty.spawn_point(0, 0), None);
}

#[test]
fn health_pack_placements_keep_identity_with_pose_and_roots() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/health-pack-placement-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let map = input["map"].as_str().unwrap();
    let catalog = |packs: serde_json::Value| {
        MapCatalog::from_json(
            &serde_json::json!({
                (map): {
                    "mirrored": input["mirrored"],
                    "health_packs": packs,
                }
            })
            .to_string(),
        )
        .unwrap()
    };
    let good = catalog(input["health_packs"].clone());
    let map = hex_guid(map).unwrap();
    let actual: Vec<_> = good
        .health_pack_placements(map)
        .unwrap()
        .iter()
        .map(|pack| {
            let root = &pack.scripts[0];
            serde_json::json!({
                "placeable": pack.spec.placeable, "mega": pack.spec.mega,
                "position": pack.spec.position,
                "graph": root.graph, "variables": root.variables,
            })
        })
        .collect();
    assert_eq!(
        actual.as_slice(),
        expected["placements"].as_array().unwrap()
    );
    let duplicate = catalog(serde_json::json!([
        input["health_packs"][0],
        input["health_packs"][0]
    ]));
    assert_eq!(
        duplicate.health_pack_placements(map).is_err(),
        expected["duplicate_placement_is_invalid"]
            .as_bool()
            .unwrap()
    );
}

#[test]
fn spawn_room_area_bindings_follow_authored_mode() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/spawn-room-area-bindings-v1.json"
    ))
    .unwrap();
    let catalog = MapCatalog::from_json(&fixture["input"]["catalog"].to_string()).unwrap();
    for (mode, case) in [(0x20, "selected"), (0x21, "other")] {
        let map = catalog.game_map(0x80, mode, "", false, &[]).unwrap();
        let expected: Vec<AreaScriptPlacement> =
            serde_json::from_value(fixture["expected"][case].clone()).unwrap();
        assert_eq!(map.spawn_room_script_placements, expected);
    }
}

#[test]
fn malformed_guids_are_invalid_data() {
    for input in [
        r#"{"not-hex":{}}"#,
        r#"{"0x1":{"modes":["not-hex"]}}"#,
        r#"{"0x1":{"placeables_by_mode":{"not-hex":[]}}}"#,
    ] {
        assert_eq!(
            MapCatalog::from_json(input).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the separately prepared 104319 map catalog"]
fn map_catalog_and_mode_selections_match_the_python_corpus() {
    use sha2::{Digest, Sha256};

    fn count(digest: &mut Sha256, value: usize) {
        digest.update(u32::try_from(value).unwrap().to_le_bytes());
    }

    fn text(digest: &mut Sha256, value: &str) {
        count(digest, value.len());
        digest.update(value.as_bytes());
    }

    let _root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let listing = catalog.map_catalog();
    let mut digest = Sha256::new();
    count(&mut digest, listing.len());
    let mut cases = 0;
    let mut accepted = 0;
    for entry in &listing {
        digest.update(entry.guid.to_le_bytes());
        text(&mut digest, &entry.name);
        let name = catalog.map_name(entry.guid);
        digest.update([u8::from(name.is_some())]);
        if let Some(name) = name {
            text(&mut digest, name);
        }
        let modes = if entry.guid == PRACTICE_RANGE_MAP {
            &[PRACTICE_RANGE_MODE]
        } else {
            catalog.entries[&entry.guid].modes.as_slice()
        };
        count(&mut digest, modes.len());
        for &mode in modes {
            digest.update(mode.to_le_bytes());
            for ffa in [false, true] {
                cases += 1;
                let sizes: &[u8] = if ffa { &[8] } else { &[6, 6] };
                let game = catalog.game_map(entry.guid, mode, "Fixture", ffa, sizes);
                digest.update([u8::from(game.is_some())]);
                let Some(game) = game else { continue };
                accepted += 1;
                digest.update(game.map_guid.to_le_bytes());
                digest.update(game.mode_guid.to_le_bytes());
                text(&mut digest, &game.name);
                text(&mut digest, &game.mode_name);
                digest.update([u8::from(game.free_for_all)]);
                count(&mut digest, game.team_sizes.len());
                digest.update(&game.team_sizes);
                count(&mut digest, game.placeables.len());
                for placeable in game.placeables {
                    digest.update(placeable.to_le_bytes());
                }
                count(&mut digest, game.spawns.len());
                for spawn in game.spawns {
                    digest.update([spawn.team.unwrap_or(u8::MAX)]);
                    for value in spawn.position.into_iter().chain([spawn.yaw]) {
                        digest.update((value as f32).to_le_bytes());
                    }
                }
            }
        }
    }
    assert_eq!((listing.len(), cases), (95, 698));
    let actual = format!("{:x}", digest.finalize());
    // Python game.content catalog and selection outputs, with geometry as LE f32.
    match accepted {
        551 => assert_eq!(
            actual,
            "414daebdec686669243271e7cadf40c5ca7f0cb2a0e41b7c3d434c7c82b17e4a"
        ),
        // Python cc620be (enUS), legacy zhCN, and pure-CASC 104319 (zhCN, zero
        // hardcoded English map-name overrides) with native-unsupported scripted
        // mission entrances excluded.
        553 => assert!(
            matches!(
                actual.as_str(),
                "cc5274f79b5eb1ed76f9255ff72cf02ba59e6647bcebf270cb148136ffad4ecd"
                    | "bac5a30785429a330081b34c07928e832dd1e5d05e4dbcc1a1d5662fe7df2aab"
                    | "38000415af893e5f7a32c2270fc27ebfd1668dad09650827bb5a98c3485247e7"
                    | "4f73d1e9c159547f59c5aa9d74216c450c0bbf1765c6c370174064b97deb43d1"
                    // Native 104319 enUS. The 95-map input differs from the
                    // zhCN catalog only in 80 localized name fields.
                    | "39400b50ea9d38830c9cbe8c53a5da976793679b4061c10d3df1f16f2a435f0b"
            ),
            "unexpected 553-selection map corpus digest: {actual}"
        ),
        count => panic!("no Python reference vector for the {count}-selection map corpus"),
    }
}

const TAGGED_POSE_CONTRACT: &str =
    include_str!("../../../../../fixtures/behavior/tagged-placement-pose-v1.json");

#[test]
fn tagged_placement_mode_scope_distinguishes_unrestricted_and_empty() {
    let contract: serde_json::Value = serde_json::from_str(TAGGED_POSE_CONTRACT).unwrap();
    let rows = &contract["expected"]["rows"];
    let text = serde_json::json!({"0x80":{"tagged_placement_positions":rows}}).to_string();
    let catalog = MapCatalog::from_json(&text).unwrap();
    let entry = &catalog.entries[&0x80];
    let mode = rows[1]["mode_guids"][0].as_u64().unwrap();
    for (guid, key) in [(mode, "mode_placeables"), (mode + 1, "other_placeables")] {
        let selected = entry.tagged_placements(guid);
        let ids: Vec<_> = selected.iter().map(|row| row.placeable).collect();
        assert_eq!(serde_json::json!(ids), contract["expected"][key]);
    }
    assert_eq!(
        entry.tagged_placements(mode)[1].rotation,
        Some([0.0, -0.5, 0.0, 0.875])
    );
    assert_eq!(entry.tagged_placement_positions[2].rotation, None);
    assert_eq!(
        entry.tagged_placements(mode)[1].definition,
        rows[1]["definition"].as_u64()
    );
    assert_eq!(entry.tagged_placement_positions[2].definition, None);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a freshly derived 104319 runtime with tagged placement rotations"]
fn prepared_mirrored_anchors_keep_authored_orientation_without_network_spawns() {
    let contract: serde_json::Value = serde_json::from_str(TAGGED_POSE_CONTRACT).unwrap();
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    for case in contract["prepared_cases"].as_array().unwrap() {
        let guid = |key: &str| parse_guid(case[key].as_str().unwrap()).unwrap();
        let map = catalog
            .game_map(guid("map"), guid("mode"), "Test", false, &[6, 6])
            .unwrap();
        let expected: [f64; 4] = serde_json::from_value(case["rotation"].clone()).unwrap();
        let first = case["first"].as_u64().unwrap() as u32;
        let anchors: Vec<_> = map
            .tagged_placement_positions
            .iter()
            .filter(|row| row.target_tags.contains(&guid("tag")))
            .collect();
        assert_eq!(anchors.len(), case["count"].as_u64().unwrap() as usize);
        for (index, row) in anchors.iter().enumerate() {
            assert_eq!(row.placeable, first + index as u32);
            assert!(
                catalog.entries[&map.map_guid]
                    .mirrored
                    .contains(&row.placeable)
            );
            assert!(!map.placeables.contains(&row.placeable));
            assert!(row.mode_guids.is_none());
            assert_eq!(row.rotation, Some(expected));
        }
    }
}
