use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 runtime"]
fn prepared_all_32_heroes_compile_start_and_step_cleanly() {
    use crate::{
        commands::Command, game_clock::FIRST_TICK, game_combat::RoomSimulation,
        game_content::GameMap, game_replication::BodyId, script_graph::RoomSpatialNeeds,
    };

    let _runtime_dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let heroes: Vec<_> = assets.heroes().heroes().cloned().collect();
    assert_eq!(heroes.len(), 32, "expected 32 retail heroes");

    let map = GameMap::practice_range();
    let scene = assets.prepare(map).unwrap();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(false, scene.test_combat_rays(), RoomSpatialNeeds::Queries);
    room.prepare_spatial_frame(FIRST_TICK).unwrap();

    let mut failures = Vec::new();
    for (idx, hero) in heroes.iter().enumerate() {
        let owner = BodyId {
            entity: 0xa000_0200 + (idx as u32),
            generation: 1,
        };
        let factory = match assets.compile_owner_factory(&scene, hero) {
            Ok(f) => f,
            Err(err) => {
                failures.push(format!("{} compile: {err}", hero.name));
                continue;
            }
        };
        let mover = scene.player_spawn_mover(hero.body, 0).unwrap();
        let mut player = match factory.start_with_setup(
            OwnerBodySpawn {
                controller: 0xa000_0100 + (idx as u32),
                entity: owner.entity,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                slot: idx as u8,
                frame: FIRST_TICK,
                pose: Movement::default(),
                eye_position: Some([0.0, crate::game_combat::eye_height(hero.guid, false), 0.0]),
                quanta: RETAIL_QUANTA,
                skin: 0,
            },
            OwnerBodySetup {
                spatial_frame: room.spatial_frame(),
                team_member_counts: Some(TeamMemberCounts::from_teams(false, [0])),
                room_activity: Some(scene.owner_room_activity()),
                mover_settings: Default::default(),
                is_transfer_spawn: false,
            },
        ) {
            Ok(p) => p,
            Err(err) => {
                failures.push(format!("{} start: {err}", hero.name));
                continue;
            }
        };

        // Strict live-server baseline check: Owner + Observer projection AND full wire encode
        // (this is the exact check that rejects a hero in live `WorldDelivery::start_owner_body`).
        let snapshot = player.snapshot().expect("started hero snapshot");
        let encoder = player.encoder();
        match encoder.project(snapshot, View::Owner) {
            Ok(projected) => {
                if matches!(
                    hero.guid,
                    0x02e0_0000_0000_0005 | 0x02e0_0000_0000_0221 | 0x02e0_0000_0000_0068
                ) {
                    match projected
                        .variables
                        .values
                        .get(&crate::script_init::OWNER_HEALTH)
                    {
                        Some(&Value::Float(hp)) if hp > 0.0 => {}
                        other => {
                            failures.push(format!(
                                "{} owner-crosshair-health-253 missing or zero: {other:?}",
                                hero.name
                            ));
                            continue;
                        }
                    }
                }
                if let Err(err) = encoder.full(&projected) {
                    failures.push(format!("{} owner-wire: {err}", hero.name));
                    continue;
                }
            }
            Err(err) => {
                failures.push(format!("{} owner-baseline: {err}", hero.name));
                continue;
            }
        }
        match encoder.project(snapshot, View::Observer) {
            Ok(projected) => {
                if let Err(err) = encoder.full(&projected) {
                    failures.push(format!("{} observer-wire: {err}", hero.name));
                    continue;
                }
            }
            Err(err) => {
                failures.push(format!("{} observer-baseline: {err}", hero.name));
                continue;
            }
        }

        // Deep multi-frame exercise across EVERY combat & mobility input:
        // primary (0x1), secondary (0x2), jump (0x4), ability1 (0x8), ability2 (0x10),
        // ult (0x20), reload (0x100), melee (0x800). Hold each for multiple frames + release
        // so delayed states, velocity impulses, blinks, beams, heals, and multi-pellet volleys run.
        let mut frame = FIRST_TICK;
        let phases: &[(u32, u32, i8)] = &[
            (0x0, 2, 0),
            (0x1, 6, 0), // primary fire hold
            (0x0, 4, 0), // release
            (0x2, 6, 0), // secondary fire hold
            (0x0, 4, 0),
            (0x8, 6, 127), // ability 1 (with forward throttle for dash/blink/roll)
            (0x0, 6, 0),
            (0x10, 6, 127), // ability 2
            (0x0, 6, 0),
            (0x20, 6, 0), // ultimate
            (0x0, 6, 0),
            (0x800, 4, 0), // quick melee
            (0x0, 4, 0),
            (0x4, 4, 127), // jump / double-jump / hover
            (0x0, 4, 0),
            (0x100, 4, 0), // reload
            (0x0, 4, 0),
        ];
        let mut total_shots = 0usize;
        let mut total_vel = 0usize;
        let mut total_motion = 0usize;
        'hero_loop: for &(buttons, ticks, forward) in phases {
            for _ in 0..ticks {
                frame += 1;
                let cmd = Command {
                    frame,
                    buttons,
                    forward,
                    ..Command::default()
                };
                if let Err(err) = player.advance(cmd, &mover, BodyStep::Posed) {
                    failures.push(format!("{} step({buttons:#x}@f{frame}): {err}", hero.name));
                    break 'hero_loop;
                }
                total_shots += player.take_shots(Some(cmd), &mover).len();
                total_vel += player.take_velocity_changes().len();
                if player.take_scripted_motion().is_some() {
                    total_motion += 1;
                }
                let snap = player.snapshot().expect("stepped hero snapshot");
                if !snap.initialization_complete() {
                    failures.push(format!(
                        "{} step({buttons:#x}@f{frame}) diags: {:?}",
                        hero.name, snap.diagnostics
                    ));
                    break 'hero_loop;
                }
                if let Err(err) = player.encoder().project(snap, View::Owner) {
                    failures.push(format!(
                        "{} step({buttons:#x}@f{frame}) owner-proj: {err}",
                        hero.name
                    ));
                    break 'hero_loop;
                }
                if let Err(err) = player.encoder().project(snap, View::Observer) {
                    failures.push(format!(
                        "{} step({buttons:#x}@f{frame}) observer-proj: {err}",
                        hero.name
                    ));
                    break 'hero_loop;
                }
            }
        }
        eprintln!(
            "  hero {:<16} shots={:<3} vel_ops={:<3} motions={:<2}",
            hero.name, total_shots, total_vel, total_motion
        );
    }

    assert!(
        failures.is_empty(),
        "32-hero generic matrix failures ({}/32):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 runtime"]
fn all_32_heroes_targeted_abilities_crouch_emotes_and_refuse_audit() {
    use crate::{
        commands::Command,
        game_clock::FIRST_TICK,
        game_combat::{PlayerBodyState, RoomSimulation},
        game_content::GameMap,
        game_replication::BodyId,
        script_graph::RoomSpatialNeeds,
        script_init::UnknownsPolicy,
    };

    let _runtime_dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let heroes: Vec<_> = assets.heroes().heroes().cloned().collect();
    assert_eq!(heroes.len(), 32, "expected 32 retail heroes");

    let map = GameMap::practice_range();
    let scene = assets.prepare(map).unwrap();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(false, scene.test_combat_rays(), RoomSpatialNeeds::Queries);

    // Place a live enemy and a live ally directly in front (+Z) so targeted
    // abilities (Discord/Harmony Orb, Nano Boost, Guardian Angel, Hack, Hook,
    // Repair Pack, Projected Barrier, etc.) exercise their real target paths.
    let enemy_body = BodyId {
        entity: 0xa000_0900,
        generation: 1,
    };
    let ally_body = BodyId {
        entity: 0xa000_0901,
        generation: 1,
    };
    let solder = assets.heroes().find_hero("Soldier: 76").unwrap();
    let enemy_mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 8.0],
        0,
        0x18,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        enemy_body,
        0xa000_0800,
        20,
        1,
        solder.guid,
        enemy_mover,
        None,
        FIRST_TICK,
        None,
    ))
    .unwrap();
    let ally_mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [1.0, 0.0, 6.0],
        0,
        0x18,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        ally_body,
        0xa000_0801,
        21,
        0,
        solder.guid,
        ally_mover,
        None,
        FIRST_TICK,
        None,
    ))
    .unwrap();
    room.prepare_spatial_frame(FIRST_TICK).unwrap();

    let mut failures = Vec::new();
    for (idx, hero) in heroes.iter().enumerate() {
        let owner = BodyId {
            entity: 0xa000_0200 + (idx as u32),
            generation: 1,
        };
        let factory = match assets.compile_owner_factory(&scene, hero) {
            Ok(f) => f,
            Err(err) => {
                failures.push(format!("{} compile: {err}", hero.name));
                continue;
            }
        };
        let mover = scene.player_spawn_mover(hero.body, 0).unwrap();
        let mut player = match factory.start_with_setup(
            OwnerBodySpawn {
                controller: 0xa000_0100 + (idx as u32),
                entity: owner.entity,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                slot: idx as u8,
                frame: FIRST_TICK,
                pose: Movement::default(),
                eye_position: Some([0.0, crate::game_combat::eye_height(hero.guid, false), 0.0]),
                quanta: RETAIL_QUANTA,
                skin: 0,
            },
            OwnerBodySetup {
                spatial_frame: room.spatial_frame(),
                team_member_counts: Some(TeamMemberCounts::from_teams(false, [0, 1])),
                room_activity: Some(scene.owner_room_activity()),
                mover_settings: Default::default(),
                is_transfer_spawn: false,
            },
        ) {
            Ok(p) => p,
            Err(err) => {
                failures.push(format!("{} start: {err}", hero.name));
                continue;
            }
        };
        // Switch the live player component into strict `UnknownsPolicy::Refuse`
        // so any unmodeled state/action/config expression surfaces loudly.
        player.component.set_unknowns_policy(UnknownsPolicy::Refuse);
        assert_eq!(
            player.snapshot().unwrap().unknowns_policy,
            UnknownsPolicy::Refuse,
            "{} must run audit under UnknownsPolicy::Refuse",
            hero.name
        );
        // Grant 100% ultimate charge so Ultimate (`0x20`) actually enters its ult state.
        drop(player.set_entity_variable(342, Value::Float(100.0)));

        let mut frame = FIRST_TICK;
        // Include Crouch (`0x200`) + all targeted combat/ability/ult inputs.
        let phases: &[(u32, u32, i8)] = &[
            (0x0, 2, 0),
            (0x200, 4, 0), // crouch hold
            (0x0, 2, 0),
            (0x8, 6, 127), // ability 1 (towards enemy/ally)
            (0x0, 4, 0),
            (0x10, 6, 127), // ability 2
            (0x0, 4, 0),
            (0x20, 8, 0), // ultimate at 100% charge
            (0x0, 4, 0),
            (0x1, 6, 0), // primary fire
            (0x0, 4, 0),
            (0x2, 6, 0), // secondary fire
            (0x0, 4, 0),
            (0x800, 4, 0), // quick melee
            (0x0, 4, 0),
        ];
        'hero_loop: for &(buttons, ticks, forward) in phases {
            for _ in 0..ticks {
                frame += 1;
                let cmd = Command {
                    frame,
                    buttons,
                    forward,
                    ..Command::default()
                };
                if let Err(err) = player.advance(cmd, &mover, BodyStep::Posed) {
                    failures.push(format!("{} step({buttons:#x}@f{frame}): {err}", hero.name));
                    break 'hero_loop;
                }
                let snap = player.snapshot().expect("stepped hero snapshot");
                if !snap.initialization_complete() {
                    failures.push(format!(
                        "{} refuse-diags({buttons:#x}@f{frame}): {:?}",
                        hero.name, snap.diagnostics
                    ));
                    break 'hero_loop;
                }
                if let Err(err) = player.encoder().project(snap, View::Owner) {
                    failures.push(format!(
                        "{} owner-proj({buttons:#x}@f{frame}): {err}",
                        hero.name
                    ));
                    break 'hero_loop;
                }
            }
        }
    }

    assert!(
        failures.is_empty(),
        "32-hero targeted/ult/crouch Refuse audit failures ({}/32):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn cone_targets_directed_adds_yaw_offset_for_entity_origin_and_swept_falls_back_without_capsules() {
    use crate::{
        game_clock::FIRST_TICK,
        game_combat::{PlayerBodyState, RoomSimulation},
        game_replication::BodyId,
        script_graph::RoomSpatialNeeds,
    };
    let (factory, spawn) = fixture_body_factory();
    let mut body = factory.start(spawn).unwrap();
    let cache = crate::collision_cache::CollisionCache {
        header: serde_json::from_value(serde_json::json!({
            "meshes": [[3, 1]], "hulls": 0, "models": 0, "placements": 0, "identifiers": []
        }))
        .unwrap(),
        meshes: vec![crate::collision_cache::Mesh {
            vertices: vec![[-10.0, 0.0, -10.0], [10.0, 0.0, -10.0], [10.0, 0.0, 10.0]],
            triangles: vec![crate::collision_cache::Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: 0x18,
                surface: 0,
            }],
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let ground = Arc::new(
        crate::collision_scene::CollisionScene::movement_probe(&cache, &BTreeSet::new()).unwrap(),
    );
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(false, ground, RoomSpatialNeeds::Queries);
    let owner_mover = crate::mover::Mover::new(
        MoverSettings::default(),
        Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0x4000,
        0x18,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        BodyId {
            entity: spawn.entity,
            generation: 1,
        },
        spawn.controller,
        0,
        0,
        factory.hero,
        owner_mover,
        None,
        FIRST_TICK,
        None,
    ))
    .unwrap();
    let enemy = BodyId {
        entity: spawn.entity + 1,
        generation: 1,
    };
    let enemy_mover = crate::mover::Mover::new(
        MoverSettings::default(),
        Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        [2.0, 0.0, 0.0],
        0,
        0x18,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        enemy,
        spawn.controller + 1,
        1,
        1,
        factory.hero,
        enemy_mover,
        None,
        FIRST_TICK + 1,
        None,
    ))
    .unwrap();
    let frame = room.capture_spatial_frame(FIRST_TICK + 1).unwrap().unwrap();
    body.env_mut().spatial_frame = Some(frame);
    body.pose_mut().position = [0.0, 0.0, 0.0];
    // Facing east (+X, yaw = +0x4000 = +90 deg).
    body.pose_mut().movement.yaw = 0x4000;
    body.pose_mut().movement.pitch = 0;
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 0x1203,
        node: Some(58),
    };
    let enemy_filter = serde_json::json!({
        "$": "STUConfigVarFilter",
        "m_66747E7D": 2,
        "m_89831602": 0
    });
    // Entity-anchored cone with 0 deg yaw offset looks along entity yaw (+X) -> finds enemy at +X.
    let relative_hits = body
        .script_world()
        .cone_targets_directed(
            site,
            spawn.entity,
            [0.0, 1.0, 0.0],
            5.0,
            30.0,
            0.0,
            Some(0.0),
            Some(0.0),
            false,
            &enemy_filter,
        )
        .expect("relative cone targets");
    assert_eq!(
        relative_hits.iter().map(|t| t.entity).collect::<Vec<_>>(),
        vec![enemy.entity]
    );
    // World-space cone (`origin == 0`) with 0 deg yaw looks north (+Z) -> misses enemy at +X.
    let world_north = body
        .script_world()
        .cone_targets_directed(
            site,
            0,
            [0.0, 1.0, 0.0],
            5.0,
            30.0,
            0.0,
            Some(0.0),
            Some(0.0),
            false,
            &enemy_filter,
        )
        .expect("world cone targets");
    assert!(world_north.is_empty());
    // `swept_tracked_targets` still finds enemy without `actor_capsules` enabled.
    let swept = body
        .script_world()
        .swept_tracked_targets(
            site,
            spawn.entity,
            [0.0, 1.0, 0.0],
            None,
            false,
            5.0,
            None,
            false,
            &enemy_filter,
        )
        .expect("swept targets without actor_capsules");
    assert_eq!(
        swept.iter().map(|t| t.entity).collect::<Vec<_>>(),
        vec![enemy.entity]
    );
}

#[test]
fn transfer_startup_hides_current_possessor_only_during_init() {
    use crate::script_expr::EntityRelation;

    let (factory, spawn) = fixture_body_factory();
    let setup = OwnerBodySetup {
        is_transfer_spawn: true,
        ..Default::default()
    };
    let mut runtime = factory.start_with_setup(spawn, setup).unwrap();
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: Some(0),
    };
    // After startup completes, `in_transfer_startup` resets to false so live frames see controller.
    assert!(!runtime.subject_comp().in_transfer_startup);
    assert_eq!(
        runtime
            .script_world()
            .related_entity(site, EntityRelation::CurrentPossessor, spawn.entity),
        Some(spawn.controller)
    );
    // During transfer startup, `CurrentPossessor(self)` evaluates as unbound (0) while
    // `OwningController(self)` still resolves to the owning controller.
    runtime.subject_comp_mut().in_transfer_startup = true;
    assert_eq!(
        runtime
            .script_world()
            .related_entity(site, EntityRelation::CurrentPossessor, spawn.entity),
        Some(0)
    );
    assert_eq!(
        runtime
            .script_world()
            .related_entity(site, EntityRelation::OwningController, spawn.entity),
        Some(spawn.controller)
    );
}

#[test]
fn corpse_retirement_on_alternate_body_queues_swap_to_primary() {
    let (factory, spawn) = fixture_body_factory();
    let mut runtime = factory.start(spawn).unwrap();
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: Some(0),
    };
    let primary = runtime
        .script_world()
        .owner_primary_hero_body()
        .expect("fixture hero has a primary body");
    assert_eq!(runtime.subject_comp().body_definition, primary);
    // Retiring the primary body itself must not queue a self-swap.
    assert!(
        !runtime
            .script_world()
            .request_corpse_retirement(site, spawn.entity, false)
    );
    assert_eq!(runtime.tags_mods().pending_body_swap, None);

    // Retiring a possessed alternate body (`body_definition != primary`) swaps back to primary.
    runtime.subject_comp_mut().body_definition = primary ^ 1;
    assert!(
        runtime
            .script_world()
            .request_corpse_retirement(site, spawn.entity, false)
    );
    assert_eq!(runtime.tags_mods().pending_body_swap, Some(primary));
}

#[test]
fn body_world_hardpoint_provider_preserves_selected_frame_and_body_yaw() {
    let frame_case: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/hardpoint-frame-v1.json"
    ))
    .unwrap();
    let mut fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/pet-model-attachment-v1.json"
    ))
    .unwrap();
    let body_key = fixture["parent_definition"].as_str().unwrap().to_string();
    let hp = frame_case["hardpoint"].as_str().unwrap();
    fixture["bundle"]["bodies"][&body_key]["model_hardpoints"] = serde_json::json!([{
        "skin": "0x0000000000000000",
        "hardpoints": [hp],
        "reference_positions": {(hp): [11, 12, 13]},
        "reference_frames": {(hp): frame_case["frame"]}
    }]);
    let graphs =
        crate::script_graph::GraphStore::from_json(fixture["bundle"].to_string().as_bytes())
            .unwrap();
    let definition = orpheus_core::parse_guid(&body_key).unwrap();
    let model = graphs.bodies()[&definition].model_geometry(0).unwrap();
    let point = orpheus_core::parse_guid(hp).unwrap();
    for case in frame_case["body_transforms"].as_array().unwrap() {
        let (factory, spawn) = fixture_body_factory();
        let mut body = factory.start(spawn).unwrap();
        body.pose_mut().position = serde_json::from_value(case["position"].clone()).unwrap();
        body.pose_mut().movement.yaw = case["yaw"].as_i64().unwrap() as i32;
        body.pose_mut().model_hardpoints = Some(Arc::clone(&model));
        let expected: [f64; 16] = serde_json::from_value(case["expected"].clone()).unwrap();
        let actual = body
            .script_world()
            .body_hardpoint_frame(spawn.entity, point)
            .unwrap();
        assert!(
            actual
                .into_iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-10)
        );
        let site = Site {
            entity: spawn.entity,
            instance: 1,
            graph: 42,
            node: None,
        };
        for class in ["STU_FC99C77E", "STU_EE66D6C3", "STU_24087C9E"] {
            let configured = serde_json::json!({
                "$": class,
                "m_entity": {"$": "STU_B5A0CAF0"},
                "m_hardPoint": {"$": "STUConfigVarHardPoint", "m_hardPoint": hp}
            });
            assert!(
                body.script_world().native(site, &configured).is_none(),
                "configured hardpoints must reach the shared evaluator"
            );
        }
    }
}

#[test]
fn pet_body_runtime_reports_controller_as_pet_owner_for_component_72() {
    let (_, mut spawn) = fixture_body_factory();
    spawn.controller = 0xa012_3400;
    let body_guid = 0x0400_0000_0000_0407_u64;
    let pet_bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {
            "0x0400000000000407": {
                "name": "D.Va MEKA",
                "hero": "0x02E000000000007A",
                "weapons": [],
                "components": ["STUHealthComponent", "STUPetComponent", "STUStatescriptComponent"],
                "graphs": []
            }
        },
        "entities": {},
        "graphs": []
    });
    let graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&pet_bundle).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    let hero = crate::game_heroes::Hero {
        guid: 0x02E0_0000_0000_007A,
        name: "D.Va".to_string(),
        en_name: None,
        role: "Tank".to_string(),
        body: body_guid,
    };
    let factory = PlayerBodyFactory::from_body(graphs, codecs, 0, &hero, None, false).unwrap();
    let runtime = factory.start(spawn).unwrap();
    assert_eq!(runtime.pet_owner(), Some(spawn.controller));

    let (regular_factory, regular_spawn) = fixture_body_factory();
    let regular = regular_factory.start(regular_spawn).unwrap();
    assert_eq!(regular.pet_owner(), None);
}

#[test]
fn mounted_blockers_pin_only_active_capable_state_sites() {
    let node = |pos: u16, rid: u16, state: Option<u16>, class: &str, fields: serde_json::Value| {
        serde_json::json!({
            "pos": pos, "uid": pos, "rid": rid, "remote": -1, "state": state,
            "class": class, "client_only": false, "server_only": false,
            "fields": fields
        })
    };
    let bundle = serde_json::json!({
        "version": 1,
        "graphs": [
            {
                "index": 621, "items": 4,
                "header": {"m_nodesBitCount": 3, "m_statesBitCount": 2,
                           "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
                "fields": {}, "containers": {}, "unknown_nodes": [],
                "states": [], "entries": [0], "remote": [], "sync_vars": [],
                "nodes": [
                    node(0, 0, None, "STUStatescriptEntryGameMessage", serde_json::json!({})),
                    node(1, 1, Some(1), "STUStatescriptStateMoveTo", serde_json::json!({})),
                    node(2, 2, None, "STU_316CFEF2",
                         serde_json::json!({"m_9B7A63EA": {"$": "STU_ED2B22BD"}})),
                    node(3, 3, Some(3), "STU_6154B909", serde_json::json!({}))
                ]
            },
            {
                "index": 630, "items": 1,
                "header": {"m_nodesBitCount": 1, "m_statesBitCount": 1,
                           "m_remoteSyncNodesBitCount": 1, "m_syncVarsBitCount": 1},
                "fields": {}, "containers": {}, "unknown_nodes": [],
                "states": [], "entries": [0], "remote": [], "sync_vars": [],
                "nodes": [
                    node(0, 0, None, "STUStatescriptEntryGameMessage", serde_json::json!({}))
                ]
            }
        ],
        "bodies": {},
        "missing": []
    });
    let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    let roots = [Root::new(0, 621), Root::new(1, 630)];
    // Only real states of blocker classes mount; plain action variants of the
    // camera-aim class and unrelated graphs do not veto anything.
    assert_eq!(
        mount_movement_blockers(&graphs, &roots),
        BTreeSet::from([(621u32, 1u16), (621, 3)])
    );
}

#[test]
fn spawn_verdict_blanks_only_for_an_initially_active_mobility_state() {
    let (_, spawn) = fixture_body_factory();
    let setup = OwnerBodySetup::default();
    // Dormant mount: the MoveTo site is mounted but not begun at spawn.
    let dormant = movement_blocker_spawn_factory(vec![Root::new(1, 621)]);
    let runtime = dormant.start_runtime(spawn, setup.clone()).unwrap();
    assert!(
        runtime.continuous_corrections(),
        "a dormant mobility state keeps the spawned owner eligible"
    );
    // Initially active mount: the same site begun at mount (the production
    // route for run-start mobility roots) blanks the spawn verdict.
    let active = movement_blocker_spawn_factory(vec![Root::listener(1, 621, Some(1))]);
    let runtime = active.start_runtime(spawn, setup).unwrap();
    assert!(
        !runtime.continuous_corrections(),
        "an initially active mobility state must blank eligibility at spawn"
    );
}
#[test]
fn jump_cancellation_requires_a_surviving_drive_and_a_fresh_press() {
    // Positive: the VM alone retired a live drive on a fresh press.
    assert!(super::lifecycle::is_jump_cancellation(
        true, true, false, false, true
    ));
    // Negative controls: replacement leaves the drive live after the VM...
    assert!(!super::lifecycle::is_jump_cancellation(
        true, true, true, false, true
    ));
    // ...a coincident natural completion is gone before the VM step...
    assert!(!super::lifecycle::is_jump_cancellation(
        true, false, false, false, true
    ));
    // ...an absent drive never classifies...
    assert!(!super::lifecycle::is_jump_cancellation(
        false, false, false, false, true
    ));
    // ...a held jump button never fires...
    assert!(!super::lifecycle::is_jump_cancellation(
        true, true, false, true, true
    ));
    // ...and no press, no cancellation.
    assert!(!super::lifecycle::is_jump_cancellation(
        true, true, false, false, false
    ));
}

#[test]
fn owner_motion_release_requires_its_own_present_frame_once() {
    use crate::game_replication::OwnerBodyRuntime as _;
    let (_, spawn) = fixture_body_factory();
    let factory = movement_blocker_spawn_factory(vec![Root::new(1, 621)]);
    let mut runtime = factory
        .start_runtime(spawn, OwnerBodySetup::default())
        .unwrap();
    // Absent stamp: nothing to consume, with or without a frame.
    assert!(!runtime.take_owner_motion_release(Some(10)));
    assert!(!runtime.take_owner_motion_release(None));
    // A stale frame consumes the stamp but does not release.
    runtime.drive_jump_cancelled = Some(10);
    assert!(!runtime.take_owner_motion_release(Some(11)));
    runtime.drive_jump_cancelled = Some(10);
    // A missing current frame never matches a present stamp (None/None rule).
    assert!(!runtime.take_owner_motion_release(None));
    runtime.drive_jump_cancelled = Some(10);
    // The matching frame releases exactly once...
    assert!(runtime.take_owner_motion_release(Some(10)));
    // ...and a repeated consumption on the same frame does not release again.
    assert!(!runtime.take_owner_motion_release(Some(10)));
}

/// A clip size of zero means unlimited ammo: firing no longer spends a round,
/// and setting the old size gives the clip back.
#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 runtime"]
fn prepared_weapon_clip_size_of_zero_is_unlimited_ammo() {
    use crate::{
        commands::Command, game_clock::FIRST_TICK, game_combat::RoomSimulation,
        game_content::GameMap, script_graph::RoomSpatialNeeds,
    };
    const PRIMARY_FIRE: u32 = 0x1;

    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(false, scene.test_combat_rays(), RoomSpatialNeeds::Queries);
    room.prepare_spatial_frame(FIRST_TICK).unwrap();

    for name in ["Soldier: 76", "Cassidy", "Tracer", "Widowmaker"] {
        let hero = assets
            .heroes()
            .heroes()
            .find(|hero| hero.name == name)
            .unwrap_or_else(|| panic!("{name} is a prepared hero"));
        let mover = scene.player_spawn_mover(hero.body, 0).unwrap();
        let mut player = assets
            .compile_owner_factory(&scene, hero)
            .unwrap()
            .start_with_setup(
                OwnerBodySpawn {
                    controller: 0xa000_0100,
                    entity: 0xa000_0200,
                    body_filter: crate::match_scene::team_bit(0).unwrap(),
                    slot: 0,
                    frame: FIRST_TICK,
                    pose: Movement::default(),
                    eye_position: Some([
                        0.0,
                        crate::game_combat::eye_height(hero.guid, false),
                        0.0,
                    ]),
                    quanta: RETAIL_QUANTA,
                    skin: 0,
                },
                OwnerBodySetup {
                    spatial_frame: room.spatial_frame(),
                    team_member_counts: Some(TeamMemberCounts::from_teams(false, [0])),
                    room_activity: Some(scene.owner_room_activity()),
                    mover_settings: Default::default(),
                    is_transfer_spawn: false,
                },
            )
            .unwrap();
        let mut frame = FIRST_TICK;
        let mut hold = |player: &mut PlayerBodyRuntime, buttons, ticks| {
            for _ in 0..ticks {
                frame += 1;
                let command = Command {
                    frame,
                    buttons,
                    ..Command::default()
                };
                player.advance(command, &mover, BodyStep::Posed).unwrap();
            }
        };

        hold(&mut player, 0, 90);
        let full = player.weapon_clip().unwrap();
        assert!(full[1] > 0, "{name} starts with a clip, not {full:?}");

        player.set_weapon_clip_size(0).unwrap();
        hold(&mut player, 0, 2);
        let open = player.weapon_clip().unwrap();
        assert_eq!(open[1], 0, "{name} has no clip size left");
        hold(&mut player, PRIMARY_FIRE, 120);
        assert_eq!(player.weapon_clip().unwrap(), open, "{name} spent a round");

        player.set_weapon_clip_size(full[1]).unwrap();
        player.set_weapon_clip(full[1]).unwrap();
        hold(&mut player, 0, 90);
        assert_eq!(
            player.weapon_clip().unwrap(),
            full,
            "{name} got its clip back"
        );
        hold(&mut player, PRIMARY_FIRE, 60);
        assert!(
            player.weapon_clip().unwrap()[0] < full[0],
            "{name} spends rounds again"
        );
    }
}
