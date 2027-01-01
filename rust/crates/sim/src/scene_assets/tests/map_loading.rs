use super::*;

#[test]
fn weapon_queries_preserve_openings_in_the_prepared_combat_geometry() {
    use crate::collision_cache::{CollisionCache, Mesh, Triangle};
    use serde_json::{Value as Json, json};

    let input: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/map-combat-ray-geometry-v1.json"
    ))
    .unwrap();
    let triangles: Vec<[[f32; 3]; 3]> =
        serde_json::from_value(input["combat_triangles"].clone()).unwrap();
    let movement: Vec<[[f32; 3]; 3]> =
        serde_json::from_value(input["movement_triangles"].clone()).unwrap();
    let category = input["layered_weapon_terrain_category"].as_u64().unwrap() as u16;
    let cache = |triangles: Vec<[[f32; 3]; 3]>, weapon_category: Option<u16>| {
        let mut header = json!({
            "meshes":[[triangles.len()*3, triangles.len()]],
            "hulls":0,"models":0,"placements":0,"identifiers":[]
        });
        if let Some(category) = weapon_category {
            header["weapon_terrain_category"] = json!(category);
            header["geometry"] = json!("expanded-static-rays");
            header["category_mask"] = json!(65535);
            header["prop_scope"] = json!("indexed-static-models");
            header["map"] = json!("0x0800000000004242");
            header["chunk"] = json!(format!("0x{:016X}", chunk_guid(0x0800_0000_0000_4242)));
            header["ckey"] = json!("synthetic-map");
        }
        CollisionCache {
            header: serde_json::from_value(header).unwrap(),
            meshes: vec![Mesh {
                vertices: triangles.iter().flatten().copied().collect(),
                triangles: (0..triangles.len() as i32)
                    .map(|i| Triangle {
                        corners: [3 * i, 3 * i + 2, 3 * i + 1],
                        wings: [-1; 3],
                        mask: weapon_category.unwrap_or(MOVER_CATEGORY),
                        surface: 0,
                    })
                    .collect(),
            }],
            hulls: vec![],
            models: vec![],
            placements: vec![],
        }
    };
    let identity = RayCacheIdentity {
        map_guid: 0x0800_0000_0000_4242,
        collision_ckey: "synthetic-map",
        placement_ckey: None,
        prop_records_sha256: None,
    };
    let mut scene = PreparedScene::fixture_for_bots(Vec::new());
    let groups = BTreeSet::new();
    let movement = cache(movement, None);
    scene.ground = Arc::new(CollisionScene::movement_probe(&movement, &groups).unwrap());
    let mut combat = cache(triangles, Some(category));
    combat
        .header
        .meshes
        .extend_from_slice(&movement.header.meshes);
    combat.meshes.extend(movement.meshes.iter().cloned());
    let movement_contacts = Arc::new(ContactWorld::from_movement_cache(movement, &groups).unwrap());
    scene.contacts = Some(Arc::clone(&movement_contacts));
    scene.combat_rays =
        Arc::new(CollisionScene::expanded_rays(&combat, &groups, identity).unwrap());
    scene.combat_sweeps = Some(Arc::new(
        ContactWorld::from_expanded_ray_cache(combat, &groups, identity).unwrap(),
    ));
    assert_eq!(scene.combat_rays.weapon_terrain_category(), Some(category));
    assert_eq!(scene.ground.weapon_terrain_category(), None);
    for row in input["rays"].as_array().unwrap() {
        let origin = serde_json::from_value(row["origin"].clone()).unwrap();
        let direction = [0.0, 0.0, 1.0];
        let legacy = scene
            .movement_index()
            .cast_ray(origin, direction, 4.0, MOVER_CATEGORY)
            .unwrap();
        assert!(legacy.is_some());
        let fallback = BotQueries::new(
            false,
            &scene.movers,
            &scene.ground,
            Some(&movement_contacts),
        );
        assert!(
            fallback
                .projectile_wall(origin, direction, 4.0, 0.2)
                .unwrap()
                .is_some()
        );
        assert_eq!(fallback.combat_ray_geometry(), "movement");
        let (_, queries) = scene.bot_simulation();
        assert_eq!(queries.combat_ray_geometry(), "expanded");
        let expected = row["distance"].as_f64();
        assert_eq!(
            queries.hitscan_wall(origin, direction, 4.0).unwrap(),
            expected
        );
        assert_eq!(
            queries
                .projectile_wall(origin, direction, 4.0, 0.0)
                .unwrap()
                .map(|hit| hit.distance),
            expected
        );
        for (radius, key) in [(0.2, "narrow_sweep_blocked"), (0.6, "wide_sweep_blocked")] {
            assert_eq!(
                queries
                    .projectile_wall(origin, direction, 4.0, radius)
                    .unwrap()
                    .is_some(),
                row[key].as_bool().unwrap(),
                "{} ({radius})",
                row["origin"],
            );
        }
    }

    let gap = &input["small_projectile_gap"];
    let origin = serde_json::from_value(gap["origin"].clone()).unwrap();
    let (_, queries) = scene.bot_simulation();
    for (key, blocked) in [("clear_radius", false), ("blocked_radius", true)] {
        let radius = serde_json::from_value(gap[key].clone()).unwrap();
        assert_eq!(
            queries
                .projectile_wall(origin, [0.0, 0.0, 1.0], 4.0, radius)
                .unwrap()
                .is_some(),
            blocked,
            "{key}"
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 Practice Range expanded ray geometry"]
fn prepared_map_selects_the_validated_combat_ray_side_cache() {
    let _dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let prepared = assets
        .map_collision(&GameMap::practice_range(), true)
        .unwrap();
    assert!(!Arc::ptr_eq(&prepared.combat_rays, &prepared.ground));
    let movement = prepared.contacts.unwrap();
    let sweeps = prepared.combat_sweeps.unwrap();
    assert!(!Arc::ptr_eq(&movement, &sweeps));
    assert!(!sweeps.shapes().is_empty());
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 Practice Range movement geometry"]
fn prepared_map_fallback_preserves_projectile_sweeps_without_mover_contacts() {
    let input: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/map-combat-ray-geometry-v1.json"
    ))
    .unwrap();
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let mut assets = SceneAssets::load(&dir).unwrap();
    let map = GameMap::practice_range();
    let movement_name = format!("{:04X}.col", map.map_guid as u32);
    let isolated = tempfile::tempdir().unwrap();
    let collision = isolated.path().join("collision");
    fs::create_dir(&collision).unwrap();
    let data = isolated.path().join("data");
    fs::create_dir(&data).unwrap();
    let keys = "collision_keys_174.json";
    fs::copy(dir.join("data").join(keys), data.join(keys)).unwrap();
    let movement = collision.join(&movement_name);
    fs::copy(assets.collision.join(movement_name), &movement).unwrap();
    assets.collision = collision;

    for case in input["movement_fallback"].as_array().unwrap() {
        if case["expanded_cache"] == "rejected" {
            fs::write(movement.with_extension("rays.col"), b"incomplete cache").unwrap();
        }
        let mover_contacts = case["mover_contacts"].as_bool().unwrap();
        let prepared = assets.map_collision(&map, mover_contacts).unwrap();
        assert!(Arc::ptr_eq(&prepared.combat_rays, &prepared.ground));
        let sweeps = prepared.combat_sweeps.as_ref().unwrap();
        assert!(!sweeps.shapes().is_empty());
        assert_eq!(prepared.contacts.is_some(), mover_contacts);
        if let Some(contacts) = prepared.contacts {
            assert!(Arc::ptr_eq(&contacts, sweeps));
        }
    }
}

#[test]
fn practice_only_omits_owner_runtime_when_all_owner_content_is_absent() {
    use serde_json::json;

    #[derive(Deserialize)]
    struct Case {
        name: String,
        codecs: bool,
        bodies: BTreeMap<String, Option<String>>,
        expected: String,
    }
    #[derive(Deserialize)]
    struct Contract {
        schema_version: u32,
        hero: String,
        catalog_body: String,
        cases: Vec<Case>,
    }

    let contract: Contract = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/practice-owner-content-v1.json"
    ))
    .unwrap();
    assert_eq!(contract.schema_version, 1);
    let heroes = Arc::new(
        HeroCatalog::from_json(
            &json!({
                (contract.hero.clone()): {
                    "name": "Fixture owner", "class": "Damage", "body": contract.catalog_body,
                },
            })
            .to_string(),
        )
        .unwrap(),
    );
    let hero = heroes.get(parse_guid(&contract.hero).unwrap()).unwrap();
    let spawn = OwnerBodySpawn {
        slot: 0,
        controller: OWNER_PROBE_CONTROLLER,
        entity: 0xa000_0101,
        body_filter: team_bit(0).unwrap(),
        frame: FIRST_TICK,
        pose: Default::default(),
        eye_position: None,
        skin: 0,
        quanta: RETAIL_QUANTA,
    };
    for case in contract.cases {
        let bodies: serde_json::Map<_, _> = case
            .bodies
            .into_iter()
            .map(|(key, hero)| {
                (
                    key,
                    json!({"hero": hero, "name": "Fixture", "graphs": [], "weapons": []}),
                )
            })
            .collect();
        let bundle = json!({"version": 1, "graphs": [], "bodies": bodies, "missing": []});
        let assets = SceneAssets {
            runtime_root: PathBuf::new(),
            junkenstein_validation: None,
            collision: PathBuf::new(),
            trace_contacts: false,
            shared: Arc::new(SharedSceneAssets {
                maps: Default::default(),
                environment: EnvironmentCatalog::default(),
                status_scripts: crate::status_catalog::StatusScriptsCatalog::empty_shared(),
                junkenstein_map_world: PathBuf::new(),
                collisions: Mutex::default(),
                mode_props: BTreeMap::new(),
                graphs: Arc::new(
                    GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap(),
                ),
                codecs: case
                    .codecs
                    .then(|| Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap())),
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
                heroes: Arc::clone(&heroes),
                pools: Arc::new(PoolCatalog::default()),
                combat_voice: Arc::new(CombatVoiceCatalog::default()),
                game_params: Arc::default(),
                skin_resolver: Arc::default(),
            }),
        };
        let mut scene = PreparedScene::fixture_for_bots(Vec::new());
        scene.movers = Arc::new(MoverCatalog::with_entries([(
            hero.body,
            crate::mover_settings::MoverSettings::default(),
        )]));
        scene.initial_board.index = crate::game_stats::GMP_STATS;
        scene.owner_body_factory = assets.compile_owner_factories(&scene);
        assert_eq!(
            scene.owner_body_factory.is_none(),
            case.expected == "scriptless",
            "{}",
            case.name
        );
        let runtime = scene.owner_body_runtime(hero, spawn);
        if case.expected == "scriptless" {
            assert!(matches!(runtime, Ok(None)), "{}", case.name);
            continue;
        }
        let Err(error) = runtime else {
            panic!(
                "{} did not reject an incomplete owner configuration",
                case.name
            );
        };
        assert_eq!(error.kind(), io::ErrorKind::Unsupported, "{}", case.name);
        let source = error
            .get_ref()
            .and_then(|source| source.downcast_ref::<Arc<SceneOwnerPreparationError>>())
            .map(Arc::as_ref);
        match (case.expected.as_str(), source) {
            ("missing_codecs", Some(SceneOwnerPreparationError::Codecs)) => {}
            ("missing_body", Some(SceneOwnerPreparationError::Body(error)))
                if matches!(error.as_ref(), OwnerBodyPreparationError::MissingBody) => {}
            _ => panic!("{} produced unexpected rejection: {error}", case.name),
        }
    }
}

#[test]
fn owner_factory_selector_starts_the_validated_actor_definition() {
    use serde_json::{Map, json};

    #[derive(Deserialize)]
    struct Actor {
        hero: String,
        body: String,
        root: u32,
    }
    #[derive(Deserialize)]
    struct Contract {
        schema_version: u32,
        accepted: [Actor; 2],
        rejected: Actor,
        unlisted: Actor,
    }

    let contract: Contract = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/practice-owner-selector-v1.json"
    ))
    .unwrap();
    assert_eq!(contract.schema_version, 1);
    let [first, second] = &contract.accepted;
    let bodies: Map<_, _> = [
        (first, &first.hero),
        (second, &second.hero),
        (&contract.rejected, &first.hero),
        (&contract.unlisted, &contract.unlisted.hero),
    ]
    .into_iter()
    .map(|(actor, declared_hero)| {
        (
            actor.body.clone(),
            json!({
                "name": "Fixture",
                "hero": declared_hero,
                "weapons": [],
                "graphs": [{"graph": actor.root, "m_75408640": 0}],
            }),
        )
    })
    .collect();
    let graphs = contract.accepted.each_ref().map(|actor| {
        json!({
            "index": actor.root, "items": 0, "nodes": [], "states": [], "entries": [],
            "remote": [], "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {"m_nodesBitCount": 4, "m_statesBitCount": 4,
                       "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4}
        })
    });
    let bundle = json!({"version": 1, "graphs": graphs, "bodies": bodies, "missing": []});
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    let make_hero = |actor: &Actor| Hero {
        guid: parse_guid(&actor.hero).unwrap(),
        name: format!("Fixture actor {}", actor.hero),
        en_name: None,
        role: "Damage".into(),
        body: parse_guid(&actor.body).unwrap(),
    };
    let mut scene = PreparedScene::fixture_for_bots(Vec::new());
    scene.fixture_set_movers(MoverCatalog::with_entries(
        contract
            .accepted
            .iter()
            .chain([&contract.rejected, &contract.unlisted])
            .map(|actor| {
                (
                    parse_guid(&actor.body).unwrap(),
                    crate::mover_settings::MoverSettings::default(),
                )
            }),
    ));
    let definitions = [first, second, &contract.rejected].map(|actor| {
        let hero = make_hero(actor);
        let prepared = PlayerBodyFactory::from_body(
            Arc::clone(&graphs),
            Arc::clone(&codecs),
            scene.map().mode_guid,
            &hero,
            None,
            false,
        );
        (
            (hero.guid, hero.body),
            prepared
                .map(Arc::new)
                .map_err(|error| Arc::new(SceneOwnerPreparationError::Body(Box::new(error)))),
        )
    });
    assert!(definitions[0].1.is_ok() && definitions[1].1.is_ok());
    let invalid = definitions[2].1.as_ref().err().map(Arc::as_ref);
    assert!(
        matches!(invalid, Some(SceneOwnerPreparationError::Body(error))
        if matches!(error.as_ref(), OwnerBodyPreparationError::MissingBody))
    );
    scene.owner_body_factory = Some(owner_factory_selector(
        definitions.into_iter().collect(),
        Arc::clone(&graphs),
        Some(Arc::clone(&codecs)),
        scene.map().mode_guid,
        Arc::new(PoolCatalog::default()),
        Some(false),
        None,
    ));
    let spawn = OwnerBodySpawn {
        slot: 0,
        controller: OWNER_PROBE_CONTROLLER,
        entity: 0xa000_0101,
        body_filter: team_bit(0).unwrap(),
        frame: FIRST_TICK,
        pose: Default::default(),
        eye_position: None,
        skin: 0,
        quanta: RETAIL_QUANTA,
    };

    for actor in &contract.accepted {
        let runtime = scene
            .owner_body_runtime(&make_hero(actor), spawn)
            .unwrap()
            .unwrap();
        let snapshot = runtime.snapshot().unwrap();
        assert_eq!(snapshot.entity, spawn.entity);
        assert_eq!(
            snapshot
                .instances
                .values()
                .map(|instance| instance.graph)
                .collect::<Vec<_>>(),
            [actor.root]
        );
    }
    assert!(matches!(
        scene.owner_body_runtime(&make_hero(&contract.rejected), spawn),
        Err(error) if error.kind() == io::ErrorKind::Unsupported
    ));
    assert!(
        scene
            .owner_body_runtime(&make_hero(&contract.unlisted), spawn)
            .unwrap()
            .is_none()
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein runtime"]
fn normal_cassidy_primary_and_fan_damage_all_boss_bodies() {
    use crate::pve_encounter::navigation::{JUNKRAT, REAPER, ROADHOG, SUMMONER, WITCH};
    junkenstein::verify_normal_cassidy_damage_and_charge(
        &[REAPER, ROADHOG, JUNKRAT, WITCH, SUMMONER],
        &[(false, false), (false, true), (true, true)],
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Practice Range runtime"]
fn prepared_practice_firing_lane_stops_at_the_front_bot() {
    use crate::{
        game_hitscan::direction_for_angles,
        static_ray::{along, norm},
    };

    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    let bots: Vec<_> = scene.bots().unwrap().collect();
    let (shooter, front, rear_position) = bots
        .iter()
        .filter(|bot| bot.spawn.team == 1 && !bot.spawn.placement_graphs.is_empty())
        .find_map(|shooter| {
            let direction = direction_for_angles(shooter.spawn.yaw, 0);
            bots.iter()
                .filter(|bot| bot.spawn.team == 0 && bot.spawn.placement_graphs.is_empty())
                .find_map(|target| {
                    let delta: [f64; 3] =
                        std::array::from_fn(|axis| target.position[axis] - shooter.position[axis]);
                    let distance: f64 = delta.into_iter().zip(direction).map(|(a, b)| a * b).sum();
                    let miss = std::array::from_fn(|axis| delta[axis] - direction[axis] * distance);
                    (distance > 0.0 && norm(miss) < 0.05).then(|| {
                        (
                            shooter.entity,
                            target.entity,
                            along(target.position, direction, 1.5),
                        )
                    })
                })
        })
        .expect("an authored enemy firing lane through a friendly bot");

    check_practice_firing_lane(scene, shooter, front, rear_position, true);
    check_practice_firing_lane(
        assets.prepare(GameMap::practice_range()).unwrap(),
        shooter,
        front,
        rear_position,
        false,
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the local 104319 Practice Range runtime with authored mode rules"]
fn prepared_reaper_primary_projects_the_authored_pellet_count() {
    use crate::{
        commands::{Command, FIRE},
        game_clock::FIRST_TICK,
        game_combat::PosedShot,
        game_replication::BodyStep,
    };

    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    let hero = scene.heroes().find_hero("Reaper").unwrap();
    let mover = scene.player_spawn_mover(hero.body, 0).unwrap();
    let mut owner = scene
        .owner_body_runtime(
            hero,
            OwnerBodySpawn {
                slot: 0,
                controller: 0xa000_0100,
                entity: 0xa000_0101,
                body_filter: team_bit(0).unwrap(),
                frame: FIRST_TICK,
                pose: mover.pose(),
                eye_position: script_eye_position(hero.guid, &mover),
                skin: 0,
                quanta: RETAIL_QUANTA,
            },
        )
        .unwrap()
        .unwrap();

    for frame in FIRST_TICK + 1..=FIRST_TICK + 90 {
        let command = Command {
            frame,
            buttons: FIRE,
            ..Command::default()
        };
        owner.advance(command, &mover, BodyStep::Posed).unwrap();
        let shots = owner.take_shots(Some(command), &mover);
        if shots.is_empty() {
            continue;
        }
        assert_eq!(shots.len(), 20);
        let mut directions = BTreeSet::new();
        for shot in shots {
            let PosedShot::Hitscan(shot) = shot else {
                panic!("expected a shotgun ray");
            };
            assert_eq!(shot.shot_frame, frame);
            assert!(shot.hit.amount > 0.0);
            directions.insert(shot.direction.map(f64::to_bits));
        }
        assert_eq!(directions.len(), 20);
        return;
    }
    panic!(
        "the prepared Reaper body did not fire: {:?}",
        owner.snapshot().unwrap().diagnostics
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the local 104319 Practice Range runtime"]
fn prepared_cassidy_fan_uses_authored_cone_and_falloff() {
    use crate::{
        commands::{Command, SECONDARY},
        game_clock::FIRST_TICK,
        game_combat::{PosedShot, ShotContext},
        game_combat_messages::CombatNotice,
        game_replication::BodyStep,
    };

    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    let hero = scene.heroes().find_hero("Cassidy").unwrap();
    let mover = Mover::new(
        *scene.movers.require_for_body(hero.body).unwrap(),
        Arc::clone(scene.contacts.as_ref().unwrap()),
        [0.0; 3],
        0,
        MOVER_CATEGORY,
    )
    .unwrap();
    let mut owner = scene
        .owner_body_runtime(
            hero,
            OwnerBodySpawn {
                slot: 0,
                controller: 0xa000_0100,
                entity: 0xa000_0101,
                body_filter: team_bit(0).unwrap(),
                frame: FIRST_TICK,
                pose: mover.pose(),
                eye_position: script_eye_position(hero.guid, &mover),
                skin: 0,
                quanta: RETAIL_QUANTA,
            },
        )
        .unwrap()
        .unwrap();
    let mut directions = BTreeSet::new();
    let mut volley = Vec::new();
    for frame in FIRST_TICK + 1..=FIRST_TICK + 90 {
        let command = Command {
            frame,
            buttons: SECONDARY,
            ..Command::default()
        };
        owner.advance(command, &mover, BodyStep::Posed).unwrap();
        for shot in owner.take_shots(Some(command), &mover) {
            let PosedShot::Hitscan(shot) = shot else {
                panic!("expected hitscan from the authored alternate fire");
            };
            volley.push((*shot).clone());
            directions.insert(shot.direction.map(f64::to_bits));
            assert!(shot.direction[2] >= 6.0_f64.to_radians().cos() - 1e-6);
            assert_eq!(shot.hit.damage_at(15.0, false), 50.0);
            assert!((shot.hit.damage_at(30.0, false) - 32.5).abs() < 1e-5);
            assert!((shot.hit.damage_at(50.0, false) - 15.0).abs() < 1e-5);
        }
    }
    assert_eq!(volley.len(), 6);
    assert_eq!(directions.len(), volley.len());

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/cassidy-fan-falloff-v1.json"
    ))
    .unwrap();
    for case in contract["cases"].as_array().unwrap() {
        let range = case["contact_distance"].as_f64().unwrap();
        let per_round = case["raw_damage_per_round"].as_f64().unwrap();
        let bot = Bot::fixture_walker([0.0, 0.0, 1.0]);
        let target = bot.entity;
        let health = bot.spawn.health;
        let mut room = PreparedScene::fixture_for_bots(vec![bot]);
        let (simulation, queries) = room.bot_simulation();
        let target_pose = queries.target(simulation.bodies().unwrap().next().unwrap());
        let [x, y, z] = target_pose.feet;
        let centre = [x, y + target_pose.height * 0.5, z];
        // Match the torso hurt-volume radius (`hurt_volumes::for_each_capsule`, `r * 0.94`)
        // so each round contacts the torso at the exact requested falloff distance.
        let torso_radius = (target_pose.radius.max(0.25) * 0.94).max(0.24);
        let mut total = 0.0;
        let mut eliminated = false;
        for mut shot in volley.iter().cloned() {
            // Keep the authored spread. Translate the ray so that each round
            // goes through the torso and contacts it at the requested range.
            // This measures the full burst even if natural spread would miss.
            let [dx, _, dz] = shot.direction;
            let axis_range = range + torso_radius / dx.hypot(dz);
            shot.origin = crate::static_ray::along(centre, shot.direction, -axis_range);
            let context = ShotContext {
                team: 0,
                quanta: RETAIL_QUANTA,
                tick: shot.shot_frame,
                now: std::time::Duration::ZERO,
            };
            let hit = simulation
                .hitscan(&queries, shot.clone(), context, |id| id == target)
                .unwrap();
            if eliminated {
                assert!(hit.is_none());
                continue;
            }
            let hit = hit.unwrap_or_else(|| panic!("miss at {range} m"));
            let expected = per_round.min(health - total);
            assert!(
                (hit.damage.amount - expected).abs() < 1e-5,
                "at {range} m: {} vs {expected}",
                hit.damage.amount
            );
            assert!(matches!(
                hit.notices[0],
                Some(CombatNotice::Hit { target: victim, critical: false, shot_frame, .. })
                    if victim == target && shot_frame == shot.shot_frame
            ));
            total += hit.damage.amount;
            eliminated = matches!(hit.notices[1], Some(CombatNotice::Elimination { victim, .. }) if victim == target);
        }
        let expected = case["settled_damage"].as_f64().unwrap();
        assert!(
            (total - expected).abs() < 1e-5,
            "at {range} m: {total} vs {expected}"
        );
        assert_eq!(
            eliminated,
            case["elimination"].as_bool().unwrap(),
            "at {range} m"
        );
        assert_eq!(
            simulation.bodies().unwrap().next().unwrap().dead,
            eliminated
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein runtime"]
fn normal_cassidy_common_npc_damage_charge_and_retirement() {
    use crate::pve_encounter::navigation::{SHOCK_TIRE, ZOMBARDIER};
    const ZOMNIC: u64 = 0x02e0_0000_0000_0175;
    junkenstein::verify_normal_cassidy_damage_and_charge(
        &[ZOMNIC, ZOMBARDIER, SHOCK_TIRE],
        &[(false, false)],
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack"]
fn repeated_rooms_share_collision_indexes_and_keep_independent_bodies() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let first = assets.prepare(GameMap::practice_range()).unwrap();
    let mut second = assets.prepare(GameMap::practice_range()).unwrap();
    assert!(Arc::ptr_eq(&first.ground, &second.ground));
    assert!(Arc::ptr_eq(
        first.contacts.as_ref().unwrap(),
        second.contacts.as_ref().unwrap()
    ));
    let before = first.bots().unwrap().next().unwrap().position;
    let after = [before[0] + 1.0, before[1], before[2]];
    second
        .bot_simulation()
        .0
        .body_mut(BOT_ENTITY)
        .unwrap()
        .position = after;
    assert_eq!(first.bots().unwrap().next().unwrap().position, before);
    assert_eq!(second.bots().unwrap().next().unwrap().position, after);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack"]
fn prepared_practice_debug_view_contains_real_collision_layers() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    let view = serde_json::to_value(scene.debug_geometry().view()).unwrap();

    assert_eq!(view["map"], "0800000000000688");
    assert_eq!(view["sources"]["movement_cache"], "0688.col");
    assert_eq!(
        view["origin"],
        serde_json::to_value(scene.map().spawn_point(0, 0).unwrap().0).unwrap()
    );
    assert!(view["counts"]["triangles"].as_u64().unwrap() > 100);
    assert!(view["counts"]["proxies"].as_u64().unwrap() > 10);
    assert_eq!(
        view["totals"]["triangles"],
        scene.movement_index().triangle_count()
    );
    assert_eq!(
        view["totals"]["proxies"],
        scene.contacts.as_ref().unwrap().shapes().len()
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack without bot VM graphs"]
fn stock_soldier_owner_session_idles_fires_reloads_and_sprints() {
    use crate::commands::Command;
    use crate::game_replication::BodyStep;
    use crate::mover_modifiers::SPEED_SLOT;
    use crate::script_init::{Snapshot, StateKind};
    use crate::script_snapshot_wire::identity_test_reader::IdentityReader;
    use crate::script_snapshot_wire::{View, uncertain_polled_switch};
    use crate::script_stream::{BodyStream, DeltaKind};
    use crate::script_wire::Value;
    use std::collections::BTreeSet;

    const SESSION_FRAMES: u32 = 1513;
    #[cfg(feature = "inspector")]
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    #[cfg(feature = "inspector")]
    let coverage = script_coverage::Capture::from_env(&runtime);
    #[cfg(not(feature = "inspector"))]
    assert!(
        std::env::var_os("ORPHEUS_SCRIPT_COVERAGE").is_none(),
        "script coverage capture requires the inspector feature"
    );
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    assert!(scene.movement_ready());
    let hero = scene.heroes().get(SOLDIER).unwrap();
    let mover = scene.player_spawn_mover(hero.body, 0).unwrap();
    let spawn = OwnerBodySpawn {
        slot: 0,
        controller: 0xa000_0100,
        entity: 0xa000_0101,
        body_filter: team_bit(0).unwrap(),
        frame: FIRST_TICK,
        pose: mover.pose(),
        eye_position: script_eye_position(hero.guid, &mover),
        skin: 0,
        quanta: RETAIL_QUANTA,
    };
    if assets.graphs.bodies()[&hero.body].target_tags.is_some() {
        let mut runtime = scene.owner_body_runtime(hero, spawn).unwrap().unwrap();
        let snapshot = runtime.snapshot().unwrap();
        let encoder = runtime.encoder();
        let root = |graph| unique_script_instance(snapshot, graph, None);
        let manager = root(0x004b);
        let child = |graph, raw| unique_script_instance(snapshot, graph, Some((manager, raw)));
        let table_id = child(0x05ad, 7);
        let idle_id = child(0x02c5, 5);
        let rifle_id = root(0x0254);
        let sprint_id = root(0x0255);
        // The authored message table stays in the VM for lookups.
        let table = &snapshot.instances[&table_id];
        assert_eq!(table.graph, 0x05ad);
        assert!(matches!(&table.variables[&29859], Value::Map(entries) if entries.len() == 20));
        let mut streams = Vec::new();
        let probe_path = std::env::var_os("ORPHEUS_SPRINT_WIRE_PROBE");
        let mut probe = Vec::new();
        for view in [View::Owner, View::Observer] {
            let projected = encoder.project(snapshot, view).unwrap();
            let mut stream = BodyStream::new(spawn.entity);
            let baseline = encoder.queue_full(&mut stream, &projected).unwrap();
            if probe_path.is_some() && view == View::Owner {
                let bits = baseline.update.chunk.as_ref().unwrap();
                probe.push(
                    serde_json::json!({"t": 0, "bits": bits.bit_len(), "data": bits.as_bytes()}),
                );
            }
            stream.create_arrived();
            let mut wire = IdentityReader::default();
            wire.apply(
                baseline.update.chunk.as_ref().unwrap(),
                true,
                view == View::Owner,
            )
            .unwrap();
            wire.verify(snapshot, &assets.graphs);
            stream.arrived(baseline.last);
            // Only the unbound table is omitted, as Python omits its None.
            let sent = projected.instance_variables(table_id).unwrap();
            assert!(!sent.contains_key(&29859));
            for (&variable, value) in &table.variables {
                let value = snapshot
                    .resolved_bindings
                    .get(&(table_id, variable))
                    .unwrap_or(value);
                if variable != 29859 && !matches!(value, Value::Null) {
                    assert_eq!(sent.get(&variable), Some(value), "{variable}");
                }
            }
            streams.push((stream, projected, wire));
        }
        // A live session: idle for about 3 s, hold fire for 1.5 s, reload,
        // fire briefly, stand until the idle fidget plays, fire through it,
        // then hold forward and Sprint. Both streams project and encode
        // every frame, as the worker sends them.
        let int = |value: Option<&Value>| match value {
            None => None,
            Some(Value::Integer(value)) => Some(*value),
            Some(value) => panic!("unexpected integer {value:?}"),
        };
        let flag = |value: Option<&Value>| match value {
            None => None,
            Some(Value::Bool(value)) => Some(*value),
            Some(value) => panic!("unexpected flag {value:?}"),
        };
        // A switch polled on a native the owner client may answer
        // differently stays off the owner stream.
        let uncertain = |snapshot: &Snapshot| {
            let mut found = BTreeSet::new();
            for (&id, instance) in &snapshot.instances {
                let graph = assets.graphs.graph(instance.graph).unwrap();
                for (&raw, state) in &instance.states {
                    let node = graph.state(usize::from(raw)).unwrap();
                    if state.active && uncertain_polled_switch(node, state) {
                        found.insert((id, raw));
                    }
                }
            }
            found
        };
        // The reference withholds these switches too, and two more in
        // instance 9, which is absent from this startup snapshot. The 0ba4 child is
        // one of the tagged weapon-manager subgraphs the reference lacks.
        let root_0033 = root(0x0033);
        let child_01c7 = child(0x01c7, 0);
        let child_01cf = child(0x01cf, 3);
        let child_0ba4 = child(0x0ba4, 11);
        let mut withheld = BTreeSet::from([
            (root_0033, 10),
            (root_0033, 15),
            (root_0033, 20),
            (root_0033, 21),
            (root_0033, 22),
            (root_0033, 23),
            (manager, 12),
            (manager, 13),
            (manager, 14),
            (child_01c7, 25),
            (child_01c7, 28),
            (child_01c7, 30),
            (child_01c7, 48),
            (child_01cf, 17),
            (child_0ba4, 0),
        ]);
        if let Some((&id, _)) = snapshot
            .instances
            .iter()
            .find(|(_, inst)| inst.parent == Some((child_01cf, 29)) && inst.graph == 0x0d24)
        {
            withheld.insert((id, 0));
        } else if snapshot.instances.get(&15).is_some_and(|inst| {
            inst.parent.map(|(p, _)| p) == Some(manager)
                || inst.parent.map(|(p, _)| p) == Some(child_01cf)
        }) {
            withheld.insert((15, 0));
        }
        assert_eq!(uncertain(snapshot), withheld);
        for (_, projected, _) in &streams {
            for &(id, raw) in &withheld {
                assert!(!projected.instance_states(id).unwrap().contains(&raw));
            }
        }
        let mut mover = scene.player_spawn_mover(hero.body, 0).unwrap();
        let mut owner = Vec::new();
        let mut owner_hud = Vec::new();
        for t in 1..=SESSION_FRAMES {
            let frame = FIRST_TICK + t;
            let (forward, buttons) = match t {
                188..=281 | 520..=540 | 1213..=1253 => (0, 1),
                300 => (0, 0x400),
                // Match the observed two-frame combined mask and the
                // subsequent held Shift before forward-only movement.
                1313..=1314 => (127, 0x2008),
                1315..=1322 => (127, 0x8),
                1323..=1373 => (127, 0),
                _ => (0, 0),
            };
            let command = Command {
                frame,
                forward,
                buttons,
                ..Command::default()
            };
            mover
                .step(scene.movement_index(), command, 0.016, |_, _| {})
                .unwrap();
            runtime.advance(command, &mover, BodyStep::Posed).unwrap();
            if let Some(modifiers) = runtime.movement_modifiers() {
                mover.track_modifiers(frame, modifiers);
            }
            runtime.take_shots(Some(command), &mover);
            let snapshot = runtime.snapshot().unwrap();
            // The worker cancels the body script at the first diagnostic.
            assert!(
                snapshot.diagnostics.is_empty(),
                "{t}: {:?}",
                snapshot.diagnostics
            );
            // The idle fidget animation has no authored duration. Like
            // the reference, it stays on without a timer until held fire
            // ends it.
            let idle = &snapshot.instances[&idle_id];
            assert_eq!(idle.graph, 0x02c5);
            let playing = idle.states.get(&19).is_some_and(|state| state.active);
            if playing {
                assert_eq!(idle.states[&19].kind, StateKind::Anim);
                assert!(
                    snapshot
                        .pending_timers
                        .get(&idle_id)
                        .into_iter()
                        .flatten()
                        .all(|timer| timer.raw_state != 19)
                );
            }
            // Firing and reloading hold var[33], suspending 0x02c5 pos=49
            // until the 520..=540 burst releases it at t=541; the re-armed
            // random(6, 12) wait fires at t=1199.
            assert_eq!(playing, (1199..1213).contains(&t), "{t}");
            // Sprint starts on the press with forward held, runs while
            // forward stays held and drives its HUD flag, as in the
            // reference.
            let sprint = &snapshot.instances[&sprint_id];
            assert_eq!(sprint.graph, 0x0255);
            let (flags, hud) = match t {
                1313..=1322 => (5, Some(1)),
                1323..=1373 => (1, Some(1)),
                1374.. => (0, Some(0)),
                _ => (0, None),
            };
            assert_eq!(
                (sprint.states[&1].kind, int(sprint.variables.get(&699))),
                (StateKind::Ability { flags }, hud),
                "{t}"
            );
            let speed_modifier = runtime
                .movement_modifiers()
                .expect("complete owner movement state")
                .iter()
                .find(|(key, value)| key.instance == sprint_id && value.index == SPEED_SLOT)
                .map(|(_, value)| value);
            assert_eq!(
                speed_modifier.is_some_and(|modifier| modifier.apply(1.0) > 1.0),
                (1313..=1373).contains(&t),
                "Sprint speed modifier at {t}"
            );
            let excluded = uncertain(snapshot);
            let encoder = runtime.encoder();
            for (stream, initial, wire) in &mut streams {
                let next = encoder.project_next(snapshot, initial).unwrap();
                let kind = match initial.view() {
                    View::Owner => stream.owner_kind(frame, false, false).unwrap(),
                    View::Observer => Some(DeltaKind::Observer { resend: false }),
                };
                let Some(kind) = kind else { continue };
                let delta = encoder.queue_delta(stream, &next, kind, runtime.frame_ms());
                if let Some(chunk) = delta.unwrap() {
                    if probe_path.is_some() && next.view() == View::Owner {
                        let bits = chunk.update.chunk.as_ref().unwrap();
                        probe.push(serde_json::json!({"t": t, "bits": bits.bit_len(), "data": bits.as_bytes()}));
                    }
                    stream.sent(chunk.last);
                    wire.apply(
                        chunk.update.chunk.as_ref().unwrap(),
                        false,
                        next.view() == View::Owner,
                    )
                    .unwrap();
                    wire.verify(snapshot, &assets.graphs);
                    stream.arrived(chunk.last);
                }
                if next.view() != View::Owner {
                    continue;
                }
                for &(id, raw) in &excluded {
                    assert!(!next.instance_states(id).unwrap().contains(&raw), "{t}");
                }
                let rifle = next.instance_variables(rifle_id).unwrap();
                let fact = (int(rifle.get(&53)), flag(rifle.get(&51)));
                if owner.last().is_none_or(|&(_, last)| last != fact) {
                    owner.push((t, fact));
                }
                let hud = int(next.instance_variables(sprint_id).unwrap().get(&699));
                if owner_hud.last().is_none_or(|&(_, last)| last != hud) {
                    owner_hud.push((t, hud));
                }
            }
        }
        assert_eq!(streams[0].0.command_frame(), FIRST_TICK + SESSION_FRAMES);
        // The owner frames carry the Sprint HUD flag the client shows.
        assert_eq!(owner_hud, [(1, None), (1313, Some(1)), (1374, Some(0))]);
        // The frozen reference produces the same rifle ammo and reload
        // transitions from these inputs: 14 rounds in 1.5 s, the magazine
        // refilled 47 frames after the reload press, the reload ended 46
        // frames later, and six rounds through the idle fidget.
        let mut expected = vec![(1, (Some(30), None))];
        for (t, ammo) in [
            188, 195, 201, 208, 215, 222, 229, 236, 243, 250, 257, 264, 271, 278,
        ]
        .into_iter()
        .zip((16..30).rev())
        {
            expected.push((t, (Some(ammo), None)));
        }
        expected.extend([
            (300, (Some(16), Some(true))),
            (347, (Some(30), Some(true))),
            (393, (Some(30), Some(false))),
            (520, (Some(29), Some(false))),
            (527, (Some(28), Some(false))),
            (533, (Some(27), Some(false))),
            (540, (Some(26), Some(false))),
            (1213, (Some(25), Some(false))),
            (1220, (Some(24), Some(false))),
            (1226, (Some(23), Some(false))),
            (1233, (Some(22), Some(false))),
            (1240, (Some(21), Some(false))),
            (1247, (Some(20), Some(false))),
        ]);
        assert_eq!(owner, expected);
        if let Some(path) = probe_path {
            std::fs::write(path, serde_json::to_vec(&probe).unwrap()).unwrap();
        }
        #[cfg(feature = "inspector")]
        if let Some(coverage) = coverage {
            coverage.save(hero.guid, SESSION_FRAMES, runtime.snapshot().unwrap());
        }
    } else {
        #[cfg(feature = "inspector")]
        assert!(
            coverage.is_none(),
            "script coverage requires a target-tagged pack"
        );
        assert!(
            std::env::var_os("ORPHEUS_SPRINT_WIRE_PROBE").is_none(),
            "Sprint wire probe requires a target-tagged pack"
        );
        let Err(blocked) = scene.owner_body_runtime(hero, spawn) else {
            panic!("the untagged stock owner body was expected to stop before attach");
        };
        assert_eq!(blocked.kind(), io::ErrorKind::Unsupported);
        assert!(
            blocked
                .to_string()
                .contains("UnsupportedConfig(\"STU_AC829876\")"),
            "{blocked}"
        );
    }
    let unknown_actor = Hero {
        guid: u64::MAX,
        ..hero.clone()
    };
    assert!(scene.heroes().get(unknown_actor.guid).is_none());
    assert!(
        scene
            .owner_body_runtime(&unknown_actor, spawn)
            .unwrap()
            .is_none()
    );
}
