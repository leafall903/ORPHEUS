use super::*;

#[test]
fn hitscan_pierces_and_breaks_breakable_placement_then_clears_projectile_sweeps() {
    use crate::collision_cache::{
        CollisionCache, Mesh, Placement, RAY_GEOMETRY, RAY_PROP_SCOPE, RayCacheIdentity, Shape,
        Triangle, chunk_guid,
    };
    use crate::collision_scene::BreakableState;
    use crate::game_hitscan::{DamageTags, HurtVolumeCatalog};
    use crate::mover_settings::{MoverCatalog, MoverSettings};
    use std::collections::BTreeSet;

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/map-breakable-placement-v1.json"
    ))
    .unwrap();
    let placement = contract["movement_support"]["placement"].as_u64().unwrap() as usize;
    let movement_ids = &contract["movement"]["breakable_placement_ids"];
    let ray_ids = &contract["weapon_rays"]["breakable_placement_ids"];

    let map = 0x0800_0000_0000_4242;
    let identity = RayCacheIdentity {
        map_guid: map,
        collision_ckey: "synthetic-map",
        placement_ckey: None,
        prop_records_sha256: None,
    };
    let glass = Mesh {
        vertices: vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.5, 0.0]],
        triangles: vec![Triangle {
            corners: [0, 1, 2],
            wings: [-1; 3],
            mask: MOVER_CATEGORY,
            surface: 0,
        }],
    };
    let cache = CollisionCache {
        header: serde_json::from_value(serde_json::json!({
            "meshes": [],
            "hulls": 0,
            "models": 1,
            "placements": 3,
            "identifiers": [],
            "geometry": RAY_GEOMETRY,
            "category_mask": 0xffff,
            "prop_scope": RAY_PROP_SCOPE,
            "map": format!("0x{map:016X}"),
            "chunk": format!("0x{:016X}", chunk_guid(map)),
            "ckey": "synthetic-map",
            "breakable_model_shapes": { "0": [0] },
            "breakable_placement_ids": ray_ids,
        }))
        .unwrap(),
        meshes: vec![],
        hulls: vec![],
        models: vec![vec![Shape::Mesh {
            mesh: glass,
            mask: MOVER_CATEGORY,
        }]],
        placements: vec![Placement {
            model: 0,
            group: 0,
            translation: [0.0, 0.0, 2.0],
            scale: [1.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }],
    };
    let mut cache = cache;
    let panel = cache.placements[0];
    cache.placements.insert(0, Placement { model: 1, ..panel });
    cache.models.push(Vec::new());
    cache.header.models = cache.models.len();
    cache.placements.push(Placement {
        translation: [5.0, 0.0, 2.0],
        ..panel
    });
    let mut movement_cache = cache.clone();
    movement_cache.placements.remove(0);
    movement_cache.header.source.remove("geometry");
    movement_cache.header.placements = movement_cache.placements.len();
    movement_cache.header.breakable_placement_ids =
        serde_json::from_value(movement_ids.clone()).unwrap();
    let contacts =
        crate::contact_world::ContactWorld::from_movement_cache(movement_cache, &BTreeSet::new())
            .unwrap();
    let rays = Arc::new(CollisionScene::expanded_rays(&cache, &BTreeSet::new(), identity).unwrap());
    let sweeps = Arc::new(
        crate::contact_world::ContactWorld::from_expanded_ray_cache(
            cache,
            &BTreeSet::new(),
            identity,
        )
        .unwrap(),
    );
    let breakables = Arc::new(BreakableState::new());
    let bots = crate::game_bots::BotCatalog::from_json(
        r#"{
            "heroes":{"0x01":{"name":"Test bot","body":"0x02","health":200}},
            "maps":{"0x03":{"hints":{},"spawners":[
                {"hero":"0x01","team":1,"position":[0,0,4],"rotation":[0,0,0,1],"graphs":[]}
            ]}}
        }"#,
    )
    .unwrap()
    .make(3, |_| crate::game_bots::BotWalk::default());
    let bot_entity = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_spatial_queries(false, Arc::clone(&rays), RoomSpatialNeeds::Queries);
    room.set_breakables(Arc::clone(&breakables));
    let movers =
        MoverCatalog::from_json(r#"{"0x02":{"stand_height":2.0,"stand_radius":0.5}}"#).unwrap();
    let hurt_volumes = HurtVolumeCatalog::default();
    let queries = BotQueries::new(false, &movers, &rays, None)
        .with_combat_geometry(&rays, Some(&sweeps))
        .with_breakables(&breakables)
        .with_hurt_volumes(&hurt_volumes);

    let owner = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    let mover = crate::mover::Mover::new(
        MoverSettings::default(),
        Arc::clone(&sweeps),
        [0.0, 0.0, 0.0],
        0,
        0x18,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        owner, 1, 0, 0, SOLDIER, mover, None, 1, None,
    ))
    .unwrap();

    // First projectile hits the unbroken breakable panel and shatters it.
    assert!(
        queries
            .projectile_wall([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 5.0, 0.0)
            .unwrap()
            .is_some()
    );
    assert!(breakables.is_broken(placement));
    let sweep = |x: f32, breaks| {
        contacts
            .scene_sweep_with_breakables(
                crate::contact_gjk::sweep::MeshProbe {
                    points: &[[0.0; 3]],
                    start: [x, 1.0, 0.0],
                    end: [x, 1.0, 5.0],
                    radius: 0.05,
                    category: MOVER_CATEGORY,
                },
                breaks,
            )
            .unwrap()
    };
    assert!(sweep(0.0, None).is_some());
    assert!(sweep(0.0, Some(&breakables)).is_none());
    assert!(sweep(5.0, Some(&breakables)).is_some());
    assert!(
        queries
            .projectile_wall([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 5.0, 0.0)
            .unwrap()
            .is_none()
    );

    // Reset breakable state, then verify hitscan pierces the intact panel, hits the bot, and breaks it.
    breakables.clear();
    assert!(!breakables.is_broken(placement));
    let shot = PosedHitscan {
        source: owner.entity,
        origin: [0.0, 1.0, 0.0],
        direction: [0.0, 0.0, 1.0],
        command: crate::commands::Command {
            frame: 1,
            ..Default::default()
        },
        shot_frame: 1,
        reach: 20.0,
        hit: HitDefinition {
            tags: DamageTags::EMPTY,
            amount: 20.0,
            loadout: None,
            critical: 1.0,
            falloff: None,
        },
        knockback: None,
    };
    let hit = room
        .hitscan(
            &queries,
            shot,
            ShotContext {
                team: 0,
                quanta: 16,
                tick: 1,
                now: Duration::ZERO,
            },
            |_| true,
        )
        .unwrap();
    assert!(hit.is_some());
    assert!(breakables.is_broken(placement));
    assert_eq!(room.body_healths().unwrap()[&bot_entity], 180.0);
}

#[test]
fn live_room_interactive_props_authored_blast_breakables_and_pvp_objective() {
    use crate::{
        collision_cache::{
            CollisionCache, Placement, RAY_GEOMETRY, RAY_PROP_SCOPE, RayCacheIdentity, Shape,
            chunk_guid,
        },
        collision_scene::{BreakableState, CollisionScene},
        contact_world::ContactWorld,
        game_hitscan::DamageTags,
        mover::Mover,
        mover_settings::{MoverCatalog, MoverSettings},
        projectile_flight::{Blast, ProjectileBallistics, ProjectileFlight},
        pvp_mode::{AssaultRound, CapturePointSpec, MatchPhase, PvpObjectiveRuntime},
        room_primitives::{INTERACT_BUTTON_BIT, ObbTrigger, ObbZone, PhysicsProp, ResetButtonProp},
    };
    const TEST_MOVER_CATEGORY: u16 = 0x0018;
    use std::collections::BTreeSet;

    let map = 0x0800_0000_0000_4243;
    let identity = RayCacheIdentity {
        map_guid: map,
        collision_ckey: "synthetic-blast-map",
        placement_ckey: None,
        prop_records_sha256: None,
    };
    let cache = CollisionCache {
        header: serde_json::from_value(serde_json::json!({
            "meshes": [],
            "hulls": 0,
            "models": 2,
            "placements": 2,
            "identifiers": [],
            "geometry": RAY_GEOMETRY,
            "category_mask": 0xffff,
            "prop_scope": RAY_PROP_SCOPE,
            "map": format!("0x{map:016X}"),
            "chunk": format!("0x{:016X}", chunk_guid(map)),
            "ckey": "synthetic-blast-map",
            "breakable_model_shapes": { "0": [0] },
        }))
        .unwrap(),
        meshes: Vec::new(),
        hulls: Vec::new(),
        models: vec![
            vec![Shape::Sphere {
                center: [0.0, 0.0, 0.0],
                radius: 0.4,
                mask: TEST_MOVER_CATEGORY,
            }],
            vec![Shape::Sphere {
                center: [0.0, 0.0, 0.0],
                radius: 0.5,
                mask: TEST_MOVER_CATEGORY,
            }],
        ],
        placements: vec![
            // Placement 0: breakable prop 2.4m to the right of projectile wall impact
            Placement {
                model: 0,
                group: 0,
                translation: [2.4, 1.0, 5.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
            },
            // Placement 1: solid wall hit by projectile at z=5.0
            Placement {
                model: 1,
                group: 0,
                translation: [0.0, 1.0, 5.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
            },
        ],
    };
    let scene =
        Arc::new(CollisionScene::expanded_rays(&cache, &BTreeSet::new(), identity).unwrap());
    let breakables = Arc::new(BreakableState::new());
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_1403,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0050_0102,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0050_0202,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0052_0402,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let queries = BotQueries::new(false, &movers, &scene, None)
        .with_combat_geometry(&scene, None)
        .with_breakables(&breakables);

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(false, Arc::clone(&scene), RoomSpatialNeeds::Queries);
    room.set_breakables(Arc::clone(&breakables));

    // Register a basketball prop, reset button, and Assault capture point.
    room.set_interactive_prop_floor_y(0.0);
    room.interactive_props_mut()
        .props
        .insert(9001, PhysicsProp::new(9001, [0.0, 1.0, 2.0], 0.2));
    room.interactive_props_mut().buttons.insert(
        9002,
        ResetButtonProp::new(9002, [0.0, 0.0, 0.5], vec![9001], 0x0300_0000_0000_BEEF),
    );
    let mut assault = AssaultRound::new(
        vec![CapturePointSpec {
            placeable: 1,
            position: [0.0, 0.0, 0.0],
            zone: ObbZone::new(vec![ObbTrigger::from_raw([
                0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 4.0, 4.0, 4.0,
            ])]),
            round_seconds: 240.0,
            capture_seconds: 10.0,
            segments: 3,
        }],
        1.0,
    );
    assault.phase = MatchPhase::Active;
    assault.deadline = 300.0;
    assault.last_update = 0.0;
    room.set_pvp_objective(PvpObjectiveRuntime::Assault(assault), false);

    let owner = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        0x08,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        owner, 1, 0, 1, SOLDIER, mover, None, 1, None,
    ))
    .unwrap();

    // 1. Hitscan ray shoots the basketball prop -> imparts velocity.
    let shot = PosedHitscan {
        source: owner.entity,
        origin: [0.0, 1.0, 0.0],
        direction: [0.0, 0.0, 1.0],
        command: crate::commands::Command {
            frame: 1,
            ..Default::default()
        },
        shot_frame: 1,
        reach: 20.0,
        hit: HitDefinition {
            tags: DamageTags::EMPTY,
            amount: 20.0,
            loadout: None,
            critical: 1.0,
            falloff: None,
        },
        knockback: None,
    };
    let _ = room
        .hitscan(
            &queries,
            shot,
            ShotContext {
                team: 1,
                quanta: 16,
                tick: 1,
                now: Duration::from_secs(1),
            },
            |_| true,
        )
        .unwrap();
    assert!(room.interactive_props().props[&9001].velocity[2] > 0.0);

    // 2. Finish tick steps interactive props AND advances Assault capture point progress!
    room.finish_tick(&queries, 2, Duration::from_secs(2))
        .unwrap();
    assert_ne!(
        room.interactive_props().props[&9001].position,
        [0.0, 1.0, 2.0]
    );
    match room.pvp_objective().unwrap() {
        PvpObjectiveRuntime::Assault(round) => {
            assert!(
                round.current().progress > 0.0,
                "live attacker inside Assault OBB must advance capture progress"
            );
        }
        _ => panic!("expected Assault PvP objective"),
    }

    // 3. Player presses Interact button near reset button -> resets basketball cleanly.
    room.player_body_mut(owner).unwrap().pending_pressed_buttons = INTERACT_BUTTON_BIT;
    room.finish_tick(&queries, 3, Duration::from_secs(3))
        .unwrap();
    assert_eq!(
        room.interactive_props().props[&9001].position,
        [0.0, 1.0, 2.0]
    );
    assert!(!room.take_prop_cues().is_empty());

    // 4. Projectile with authored 3.0m blast radius detonates on wall at z=5.0 -> smashes breakable 2.4m away!
    let flight = ProjectileFlight::new(
        ProjectileBallistics {
            speed: 400.0,
            lifetime: 2.0,
            max_distance: None,
            radius: 0.1,
            terrain_radius: 0.0,
            definition: None,
            direct: None,
            blast: Some(Blast {
                hit: HitDefinition {
                    tags: DamageTags::EMPTY,
                    amount: 80.0,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                },
                rings: vec![(0.5, 1.0), (3.0, 0.5)],
                self_damage_scale: 0.0,
                self_knockback_scale: 0.0,
                knockback: None,
                detonate_on_expiry: false,
            }),
            sticks_on_impact: false,
            terrain_rebound: None,
        },
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        Some(3),
    )
    .unwrap();
    assert!(!breakables.is_broken(0));
    let (outcomes, _) = room
        .advance_projectiles(
            &queries,
            1,
            owner,
            vec![AdmittedFlight {
                expiry_volley: None,
                token: crate::game_projectiles::ProjectileToken::server_only(1),
                launch_frame: 4,
                flight,
                stun: None,
                hit_effect: None,
                impact_spawn: None,
                mine: None,
                presentation: None,
            }],
            ShotContext {
                team: 1,
                quanta: 16,
                tick: 4,
                now: Duration::from_secs(4),
            },
            |_| true,
        )
        .unwrap();
    assert_eq!(outcomes.len(), 1);
    assert!(
        breakables.is_broken(0),
        "projectile splash must smash breakables within its authored 3.0m blast radius"
    );
}

#[cfg(feature = "lua-mods")]
#[test]
fn live_room_lua_mods_apply_rules_hooks_actions_and_hot_reload() {
    use crate::{
        commands::JUMP,
        contact_world::ContactWorld,
        game_hitscan::DamageTags,
        mod_script::ModHost,
        mover::Mover,
        mover_settings::{MoverCatalog, MoverSettings},
        room_primitives::PhysicsProp,
        vitals::Vitals,
    };
    use std::sync::Mutex;

    let low_grav_src = include_str!("../../../../../../assets/mods/low_gravity_arena.lua");
    let headshot_src = include_str!("../../../../../../assets/mods/headshot_only_practice.lua");

    let host = Arc::new(Mutex::new(
        ModHost::from_source("low_gravity_arena.lua", low_grav_src).unwrap(),
    ));

    let bots = fixture_bots();
    let bot_entity = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let ground = Arc::new(fixture_ground());
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_1403,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0050_0102,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0050_0202,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0052_0402,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    room.enable_spatial_queries(false, Arc::clone(&ground), RoomSpatialNeeds::Queries);
    room.attach_mod_host(
        Arc::clone(&host),
        0x0800_0000_0000_0688,
        0x0230_0000_0000_0012,
    );

    // Spawn a living player body with vitals so heal actions can be observed.
    let owner = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        0x08,
    )
    .unwrap();
    let mut player_state = PlayerBodyState::new(owner, 1, 0, 0, SOLDIER, mover, None, 1, None);
    let mut vitals = Vitals::new(200.0, 0.0, 0.0);
    vitals.damage(
        50.0,
        Death {
            time: 0.0,
            frame: 1,
            killer: 0,
        },
    );
    assert_eq!(vitals.total(), 150.0);
    player_state.set_test_halted_vitals(vitals);
    room.spawn_player_body(player_state).unwrap();

    // Verify Low-Gravity Arena rules immediately synced to Mover!
    assert_eq!(room.mod_active_rules().gravity_scale, 0.45);
    assert_eq!(room.mod_active_rules().speed_scale, 1.2);
    assert_eq!(
        room.player_body(owner).unwrap().mover.mod_scales(),
        (0.45, 1.2)
    );
    assert!((room.player_body(owner).unwrap().mover.pose().gravity - 1.75 * 0.45).abs() < 1e-6);

    // Step first tick -> triggers on_room_start + Jump button impulse!
    room.player_body_mut(owner).unwrap().pending_pressed_buttons = JUMP;
    room.finish_tick(&queries, 2, Duration::from_secs(1))
        .unwrap();
    assert!(
        room.mod_broadcast_log()
            .iter()
            .any(|msg| msg.contains("Low-Gravity Arena active")),
        "on_room_start broadcast missing: {:?}",
        room.mod_broadcast_log()
    );

    // Verify Jump button queued vertical impulse onto Mover (+4.5 m/s).
    let mut poses = crate::mover_kinematics::poses(
        None,
        crate::commands::Command {
            frame: 2,
            ..Default::default()
        },
    );
    room.player_body_mut(owner)
        .unwrap()
        .mover
        .step_pending(ground.triangles(), &mut poses, 0.016, 1, || &[], |_, _| {})
        .unwrap();
    assert!(
        room.player_body(owner).unwrap().mover.pose().velocity[1] > 3.5,
        "Jump on_button impulse must launch player upward, got {:?}",
        room.player_body(owner).unwrap().mover.pose().velocity
    );

    // Chat command !help works live.
    room.mod_dispatch_chat("Player", "!help", 3, Duration::from_secs(2));
    assert!(
        room.mod_broadcast_log()
            .iter()
            .any(|msg| msg.contains("!grav")),
        "on_chat !help broadcast missing"
    );

    // Hot-reload shared ModHost to Headshot-Only Practice!
    let status = host
        .lock()
        .unwrap()
        .reload_source("headshot_only_practice.lua", headshot_src)
        .unwrap();
    assert!(status.changed);
    assert_eq!(status.generation, 2);

    // Next finish_tick automatically detects generation 2, resets Mover scales to 1.0, and runs on_room_start.
    room.finish_tick(&queries, 4, Duration::from_secs(3))
        .unwrap();
    assert_eq!(
        room.player_body(owner).unwrap().mover.mod_scales(),
        (1.0, 1.0)
    );
    assert!(
        room.mod_broadcast_log()
            .iter()
            .any(|msg| msg.contains("Headshot-Only Practice enabled"))
    );

    // Bodyshot on bot -> Headshot-Only mod reduces damage to 0.0!
    let bodyshot = Impact {
        boost_sources: Default::default(),
        entity: bot_entity,
        distance: 1.0,
        damage: 60.0,
        critical: false,
        loadout: None,
        tags: DamageTags::EMPTY,
        geometry: None,
        impulse: None,
    };
    let hit = room
        .apply_bot_impact(
            owner.entity,
            4,
            ShotContext {
                team: 0,
                quanta: 16,
                tick: 4,
                now: Duration::from_secs(3),
            },
            &bodyshot,
        )
        .unwrap();
    assert!(
        hit.is_none(),
        "bodyshot must deal 0 damage under Headshot-Only mod"
    );
    assert_eq!(room.body_healths().unwrap()[&bot_entity], 100.0);

    // Headshot on bot (100 damage -> kill!) -> kills bot, heals attacker +25 HP (150 -> 175), broadcasts kill!
    let headshot = Impact {
        boost_sources: Default::default(),
        entity: bot_entity,
        distance: 1.0,
        damage: 100.0,
        critical: true,
        loadout: None,
        tags: DamageTags::EMPTY,
        geometry: None,
        impulse: None,
    };
    let hit = room
        .apply_bot_impact(
            owner.entity,
            5,
            ShotContext {
                team: 0,
                quanta: 16,
                tick: 5,
                now: Duration::from_secs(4),
            },
            &headshot,
        )
        .unwrap();
    assert!(hit.is_some(), "headshot must deal full damage and kill");
    assert_eq!(
        room.player_body(owner).unwrap().vitals().unwrap().total(),
        175.0,
        "headshot mod must heal attacker +25 HP (150 -> 175)"
    );
    assert!(
        room.mod_broadcast_log()
            .iter()
            .any(|msg| msg.contains("Crisp headshot! Total headshot eliminations: 1"))
    );

    // Verify ResetInteractiveProp action works cleanly against RoomSimulation interactive props.
    room.interactive_props_mut()
        .props
        .insert(77, PhysicsProp::new(77, [1.0, 2.0, 3.0], 0.2));
    room.interactive_props_mut()
        .props
        .get_mut(&77)
        .unwrap()
        .position = [9.0, 9.0, 9.0];
    host.lock()
        .unwrap()
        .reload_source(
            "prop_reset.lua",
            r#"
            return {
                abi = 1,
                on_room_start = function(ctx)
                    return { { kind = "reset_interactive_prop", prop_id = 77 } }
                end,
            }
            "#,
        )
        .unwrap();
    room.finish_tick(&queries, 6, Duration::from_secs(5))
        .unwrap();
    assert_eq!(
        room.interactive_props().props[&77].position,
        [1.0, 2.0, 3.0]
    );
}

#[cfg(feature = "lua-mods")]
#[test]
fn lua_mod_abi_v2_dance_party_chat_bots_status_and_voice_cues() {
    use crate::{
        contact_world::ContactWorld,
        game_heroes::HeroCatalog,
        mod_script::ModHost,
        mover_settings::{MoverCatalog, MoverSettings},
        vitals::Vitals,
    };
    use std::sync::Mutex;

    let dance_src = include_str!("../../../../../../assets/mods/dance_party_workshop.lua");
    let host = Arc::new(Mutex::new(
        ModHost::from_source("dance_party_workshop.lua", dance_src).unwrap(),
    ));
    let heroes = Arc::new(
        HeroCatalog::from_json(
            r#"{
                "0x02E000000000006E": {"name":"Soldier: 76", "class":"Damage", "body":"0x04000000000003CF"},
                "0x02E0000000000003": {"name":"Tracer", "class":"Damage", "body":"0x040000000000002B"}
            }"#,
        )
        .unwrap(),
    );

    let bots = fixture_bots();
    let bot_entity = bots[0].entity;
    let initial_bot_yaw = bots[0].yaw;
    let mut room = RoomSimulation::new(bots).unwrap();
    let ground = Arc::new(fixture_ground());
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_1403,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0050_0102,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0050_0202,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0052_0402,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    room.enable_spatial_queries(false, Arc::clone(&ground), RoomSpatialNeeds::Queries);
    room.set_mod_world_assets(Arc::clone(&heroes), Arc::clone(&ground));
    room.set_player_names(HashMap::from([(1, String::from("HeroTester"))]));
    room.attach_mod_host(
        Arc::clone(&host),
        0x0800_0000_0000_0688,
        0x0230_0000_0000_0012,
    );

    let owner = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        0x08,
    )
    .unwrap();
    let mut player_state = PlayerBodyState::new(owner, 1, 0, 0, SOLDIER, mover, None, 1, None);
    player_state.set_test_halted_vitals(Vitals::new(200.0, 0.0, 0.0));
    room.spawn_player_body(player_state).unwrap();
    assert_eq!(room.player_body(owner).unwrap().name, "HeroTester");

    // 1. Live in-room chat `!danceall` makes bots enter dance mode and returns broadcast replies!
    let replies = room.mod_dispatch_chat_from(
        Some(1),
        "HeroTester",
        "!danceall",
        2,
        Duration::from_secs(1),
    );
    assert!(
        replies.iter().any(|r| r.contains("DANCE PARTY")),
        "expected dance party reply, got {replies:?}"
    );
    room.finish_tick(&queries, 3, Duration::from_millis(1016))
        .unwrap();
    let danced_yaw = room.state_mut(bot_entity).unwrap().unwrap().bot.yaw;
    assert_ne!(
        danced_yaw, initial_bot_yaw,
        "dancing bot must visibly rotate/animate"
    );

    // 2. `!hero tracer` resolves Tracer via HeroCatalog and queues a live hero switch for owner 1!
    let replies = room.mod_dispatch_chat_from(
        Some(1),
        "HeroTester",
        "!hero tracer",
        4,
        Duration::from_millis(1032),
    );
    assert!(replies.iter().any(|r| r.contains("Tracer")));
    assert_eq!(room.take_mod_hero_switch(1), Some(0x02E0_0000_0000_0003));

    // 3. `!slowmo 0.5` sets time_scale to 0.5x and scales mover speed & gravity proportionally!
    let _ = room.mod_dispatch_chat_from(
        Some(1),
        "HeroTester",
        "!slowmo 0.5",
        5,
        Duration::from_millis(1048),
    );
    assert!((room.mod_active_rules().time_scale - 0.5).abs() < 1e-6);
    let (g_scale, s_scale) = room.player_body(owner).unwrap().mover.mod_scales();
    assert!((g_scale - 0.25).abs() < 1e-6 && (s_scale - 0.5).abs() < 1e-6);

    // 4. `!bot tracer 1` spawns a brand-new bot dynamically and queues its EntityUpdate create!
    let bot_count_before = room.actors_index().by_wire.len();
    let _ = room.mod_dispatch_chat_from(
        Some(1),
        "HeroTester",
        "!bot tracer 1",
        6,
        Duration::from_millis(1064),
    );
    assert_eq!(room.actors_index().by_wire.len(), bot_count_before + 1);
    assert!(!room.take_created().is_empty());

    // 5. Verify OW 1.74 ability1 (0x0008) -> PlayVoiceCue, and reload (0x0400) -> lethal Kill -> PlayerDeath!
    host.lock()
        .unwrap()
        .reload_source(
            "abi2_edges.lua",
            r#"
            return {
                abi = 2,
                on_button = function(ctx, player, button, pressed)
                    if pressed and button == "ability1" then
                        return {
                            { kind = "play_voice_cue", entity = player.entity, stimulus = 12345 },
                        }
                    elseif pressed and button == "reload" then
                        return {
                            { kind = "kill", entity = player.entity },
                        }
                    end
                    return {}
                end,
            }
            "#,
        )
        .unwrap();
    room.player_body_mut(owner).unwrap().pending_pressed_buttons = 0x0008; // OW 1.74 ability1
    room.finish_tick(&queries, 7, Duration::from_millis(1080))
        .unwrap();
    let cues = room.take_player_cues();
    assert!(
        cues.iter().any(|c| matches!(
            c.notice,
            crate::game_combat_messages::CombatNotice::Voice {
                stimulus: 12345,
                ..
            }
        )),
        "PlayVoiceCue must emit CombatNotice::Voice, got {cues:?}"
    );
    room.player_body_mut(owner).unwrap().pending_pressed_buttons = 0x0400; // OW 1.74 reload
    room.finish_tick(&queries, 8, Duration::from_millis(1096))
        .unwrap();
    let deaths = room.take_player_deaths();
    assert_eq!(
        deaths.len(),
        1,
        "lethal ModAction::Kill must emit PlayerDeath"
    );
    assert_eq!(deaths[0].body, owner);
}

#[test]
fn transfer_owner_syncs_embedded_world_for_pet_and_deployable() {
    use crate::{
        contact_world::ContactWorld, game_heroes::HeroCatalog, game_projectiles::ImpactSpawn,
        game_replication::BodyId, mover::Mover, mover_settings::MoverSettings,
        scene_assets::PreparedScene, script_expr::Value, script_graph::GraphStore,
    };
    const BODY_GRAPH: u32 = 0x0033;
    use serde_json::{Value as Json, json};

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-swap-embedded-owner-v1.json"
    ))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["case_id"], "room-swap-embedded-owner.synthetic.v1");
    assert_eq!(contract["evidence"], "synthetic-rust");
    let input = &contract["input"];
    let expected = &contract["expected"];

    let controller = u32::try_from(input["controller"].as_u64().unwrap()).unwrap();
    let old_body = u32::try_from(input["old_body"].as_u64().unwrap()).unwrap();
    let new_body = u32::try_from(input["new_body"].as_u64().unwrap()).unwrap();
    let other_controller = u32::try_from(input["other_controller"].as_u64().unwrap()).unwrap();
    let other_body = u32::try_from(input["other_body"].as_u64().unwrap()).unwrap();
    let pet_def = orpheus_core::parse_guid(input["pet_definition"].as_str().unwrap()).unwrap();
    let dep_def =
        orpheus_core::parse_guid(input["deployable_definition"].as_str().unwrap()).unwrap();
    let before_swap_creator =
        u32::try_from(expected["before_swap_creator"].as_u64().unwrap()).unwrap();
    let after_swap_creator =
        u32::try_from(expected["after_swap_creator"].as_u64().unwrap()).unwrap();
    let other_creator = u32::try_from(expected["other_creator"].as_u64().unwrap()).unwrap();
    let retired_after_owner_retire = expected["retired_after_owner_retire"].as_bool().unwrap();

    let graphs = json!({
        "version": 1, "missing": [],
        "graphs": [{
            "index": BODY_GRAPH, "items": 2,
            "nodes": [
                {
                    "pos": 0, "uid": 0, "rid": 0, "state": null,
                    "remote": -1, "client_only": false, "server_only": true,
                    "class": "STUStatescriptEntry",
                    "fields": {"m_2BBEEAB8": false, "m_ADEB6E05": false, "m_outPlug": {"$": "Plug", "links": []}}
                },
                {
                    "pos": 1, "uid": 1, "rid": 1, "state": 0,
                    "remote": -1, "client_only": false, "server_only": true,
                    "class": "STUStatescriptState",
                    "fields": {"m_2BBEEAB8": false, "m_ADEB6E05": false}
                }
            ],
            "states": [1],
            "entries": [0], "remote": [], "sync_vars": [], "containers": {},
            "unknown_nodes": [],
            "header": {
                "m_nodesBitCount": 2, "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 1, "m_syncVarsBitCount": 1
            },
            "fields": {"m_publicSchema": {"m_entries": [{
                "m_0D09D2D9": "0x0D800000000000C7",
                "m_value": {"m_value": 100.0}
            }]}}
        }],
        "bodies": {
            (format!("0x{pet_def:016X}")): {
                "name": "Synthetic pet", "manager": null,
                "graphs": [{"graph": BODY_GRAPH, "m_75408640": 0}], "weapons": []
            },
            (format!("0x{dep_def:016X}")): {
                "name": "Synthetic deployable", "manager": null,
                "graphs": [{"graph": BODY_GRAPH, "m_75408640": 0}], "weapons": []
            }
        }
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&graphs).unwrap()).unwrap());
    let mut scene = PreparedScene::fixture_for_owner_admission(HeroCatalog::default());
    let mode = scene.map().mode_guid;
    let contacts = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let make_body = |entity: u32, ctrl: u32, generation: u64| {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::clone(&contacts),
            [0.0, 0.0, 0.0],
            0,
            0,
        )
        .unwrap();
        PlayerBodyState::new(
            BodyId { entity, generation },
            ctrl,
            0,
            1,
            0x02e0_0000_0000_0004,
            mover,
            None,
            10,
            None,
        )
    };

    let pet = next_pet_wire_id();
    let other_pet = next_pet_wire_id();
    let room = scene.simulation_mut();
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    room.set_script_graphs(graphs, mode);
    room.spawn_player_body(make_body(old_body, controller, 1))
        .unwrap();
    room.spawn_player_body(make_body(other_body, other_controller, 1))
        .unwrap();

    room.spawn_room_pet(
        old_body,
        0,
        pet,
        pet_def,
        Some(old_body),
        [1.0, 0.0, 1.0],
        0,
        None,
        None,
        10,
    );
    room.spawn_room_pet(
        other_body,
        1,
        other_pet,
        pet_def,
        None,
        [2.0, 0.0, 2.0],
        0,
        None,
        None,
        10,
    );
    room.spawn_impact_deployable(
        old_body,
        0,
        ImpactSpawn {
            definition: dep_def,
            on_spawn_graph: None,
        },
        [3.0, 0.0, 3.0],
        0,
        10,
    );
    let dep = room
        .iter_deployables()
        .find(|(_, d)| d.owner == old_body)
        .map(|(id, _)| id)
        .unwrap();

    let creator_query = json!({
        "$": "STU_2B2E2F6D",
        "m_81A364DE": {"$": "STU_B5A0CAF0"},
        "m_7BDB02D1": 0
    });
    let eval_pet = |room: &mut RoomSimulation, id: u32| {
        let entity = room.actors_index().pet_entities[&id];
        let comp = room
            .world
            .get_mut::<super::deployables::RoomPet>(entity)
            .unwrap()
            .component
            .take()
            .unwrap();
        let instance = *comp.snapshot().unwrap().instances.keys().next().unwrap();
        let res = {
            let mut host = crate::room_script_world::RoomScriptWorld::new(&mut room.world, entity);
            comp.evaluate_state_config(instance, 0, &creator_query, &mut host)
        };
        room.world
            .get_mut::<super::deployables::RoomPet>(entity)
            .unwrap()
            .component = Some(comp);
        res
    };
    let eval_dep = |room: &mut RoomSimulation, id: u32| {
        let entity = room.actors_index().deployable_entities[&id];
        let comp = room
            .world
            .get_mut::<super::deployables::RoomDeployable>(entity)
            .unwrap()
            .component
            .take()
            .unwrap();
        let instance = *comp.snapshot().unwrap().instances.keys().next().unwrap();
        let res = {
            let mut host = crate::room_script_world::RoomScriptWorld::new(&mut room.world, entity);
            comp.evaluate_state_config(instance, 0, &creator_query, &mut host)
        };
        room.world
            .get_mut::<super::deployables::RoomDeployable>(entity)
            .unwrap()
            .component = Some(comp);
        res
    };

    assert_eq!(eval_pet(room, pet), Ok(Value::Entity(before_swap_creator)));
    assert_eq!(eval_dep(room, dep), Ok(Value::Entity(before_swap_creator)));
    assert_eq!(eval_pet(room, other_pet), Ok(Value::Entity(other_creator)));

    assert!(
        room.swap_player_body(make_body(new_body, controller, 1))
            .is_err()
    );
    assert_eq!(room.pet(pet).unwrap().owner, old_body);
    assert_eq!(eval_pet(room, pet), Ok(Value::Entity(before_swap_creator)));

    room.swap_player_body(make_body(new_body, controller, 2))
        .unwrap();
    assert_eq!(room.pet(pet).unwrap().owner, new_body);
    assert_eq!(room.pet(pet).unwrap().attach, Some(new_body));
    assert_eq!(eval_pet(room, pet), Ok(Value::Entity(after_swap_creator)));
    assert_eq!(room.deployable(dep).unwrap().owner, new_body);
    assert_eq!(eval_dep(room, dep), Ok(Value::Entity(after_swap_creator)));

    assert_eq!(room.pet(other_pet).unwrap().owner, other_body);
    assert_eq!(eval_pet(room, other_pet), Ok(Value::Entity(other_creator)));

    assert_eq!(
        room.retire_player_owner(controller),
        Some(BodyId {
            entity: new_body,
            generation: 2
        })
    );
    assert_eq!(
        !room.actors_index().pet_entities.contains_key(&pet)
            && !room.actors_index().deployable_entities.contains_key(&dep),
        retired_after_owner_retire
    );
    assert!(room.actors_index().pet_entities.contains_key(&other_pet));
}
