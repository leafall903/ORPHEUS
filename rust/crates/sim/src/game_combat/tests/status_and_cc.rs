use super::*;

#[test]
fn bot_damage_history_and_respawn_follow_identity_after_scene_reorder() {
    use crate::game_hitscan::TargetPose;

    let mut bots = RoomSimulation::new(fixture_bots()).unwrap();
    bots.activate_combat();
    let first = BOT_ENTITY;
    let second = BOT_ENTITY + 1;
    let first_handle = bots.actors_index().by_wire[&first];
    let second_handle = bots.actors_index().by_wire[&second];
    let context = FIXTURE_CONTEXT;
    let pose = TargetPose {
        feet: state(&bots, first).unwrap().bot.position,
        height: 1.8,
        radius: 0.5,
        eye: 1.6,
    };
    let second_pose = TargetPose {
        feet: state(&bots, second).unwrap().bot.position,
        ..pose
    };
    bots.state_mut(first)
        .unwrap()
        .unwrap()
        .history
        .record(context.tick, pose);
    bots.state_mut(second)
        .unwrap()
        .unwrap()
        .history
        .record(context.tick, second_pose);

    bots.actors_index_mut().by_wire.swap_indices(0, 1);
    bots.body_mut(first).unwrap().position = [7.0, 0.0, 0.0];
    let result = bots
        .apply_bot_impact(7, context.tick, context, &fixture_impact(first, 100.0))
        .unwrap()
        .unwrap();
    let due = context.now + BOT_RESPAWN_TIME;
    let view = ViewFrame::from_command(
        &Command {
            frame: context.tick,
            ..Command::default()
        },
        context.quanta,
    );
    assert_eq!(result.damage.target_facts.target, first);
    assert_eq!(
        result.notices[1],
        Some(CombatNotice::Elimination {
            killer: 7,
            victim: first,
            loadout: 0,
            fire: 100,
            assist: false,
        })
    );
    let actors = bots.debug_actors().unwrap().collect::<Vec<_>>();
    assert_eq!(actors[0].entity, second);
    assert!(actors[0].alive);
    assert_eq!(actors[0].health, Some(100.0));
    assert_eq!(actors[1].entity, first);
    assert_eq!(actors[1].position, [7.0, 0.0, 0.0]);
    assert!(!actors[1].alive);
    assert_eq!(actors[1].health, Some(0.0));
    let target = state(&bots, first).unwrap();
    assert_eq!(target.respawn_at, Some(due));
    assert_eq!(target.history.at(view, second_pose), Some(pose));
    let other = state(&bots, second).unwrap();
    assert_eq!(other.respawn_at, None);
    assert_eq!(other.history.at(view, pose), Some(second_pose));

    let replacements = bots.respawn_due(context.tick + 1, due).unwrap();
    let [replacement] = replacements.as_slice() else {
        panic!("expected one due replacement");
    };
    let fresh = replacement.created.entity;
    assert_eq!(replacement.retired, first);
    assert_eq!(fresh, BOT_ENTITY + 2);
    assert_eq!(
        bots.actors_index()
            .by_wire
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [second, fresh]
    );
    assert!(state(&bots, first).is_none());
    assert!(bots.world.get::<BotState>(first_handle).is_none());
    assert_eq!(bots.actors_index().by_wire[&second], second_handle);
    let target = state(&bots, fresh).unwrap();
    assert!(!target.bot.dead);
    assert_eq!(target.bot.position, pose.feet);
    assert_eq!(target.vitals.total(), 100.0);
    assert_eq!(target.respawn_at, None);
    assert_eq!(target.history.at(view, pose), None);
    assert_eq!(
        state(&bots, second).unwrap().history.at(view, pose),
        Some(second_pose)
    );
    assert!(
        bots.apply_bot_impact(7, context.tick, context, &fixture_impact(first, 100.0))
            .unwrap()
            .is_none()
    );
}

#[test]
fn failed_respawn_batch_preserves_all_due_bodies() {
    let mut bots = RoomSimulation::new(fixture_bots()).unwrap();
    let identities = [BOT_ENTITY, BOT_ENTITY + 1];
    let handles = [
        bots.actors_index().by_wire[&identities[0]],
        bots.actors_index().by_wire[&identities[1]],
    ];
    let context = FIXTURE_CONTEXT;
    for identity in identities {
        bots.apply_bot_impact(7, context.tick, context, &fixture_impact(identity, 100.0))
            .unwrap();
    }
    let due = context.now + BOT_RESPAWN_TIME;
    let first_free = u32::MAX - 1;
    bots.actors_index_mut().next_bot = first_free;

    assert!(bots.respawn_due(context.tick + 1, due).is_err());
    assert_eq!(bots.actors_index().next_bot, first_free);
    assert_eq!(
        bots.actors_index()
            .by_wire
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        identities
    );
    for (identity, handle) in identities.into_iter().zip(handles) {
        assert_eq!(bots.actors_index().by_wire[&identity], handle);
        let target = state(&bots, identity).unwrap();
        assert!(target.bot.dead);
        assert_eq!(target.vitals.total(), 0.0);
        assert_eq!(target.respawn_at, Some(due));
    }
}

#[test]
fn biotic_field_ticks_are_bounded_and_capsule_scoped() {
    let mut field = BioticField::new([0.0; 3]);
    for tick in [100, 111, 112] {
        let (pulse, expired) = field.advance(tick);
        assert!(pulse.is_none() && !expired);
    }
    let (pulse, expired) = field.advance(115);
    assert!(!expired);
    let pulse = pulse.unwrap();
    assert_eq!(pulse.amount, 3.0 * HEAL_PER_TICK);
    let pose = TargetPose {
        feet: [5.5, 0.0, 0.0],
        height: 2.0,
        radius: 0.5,
        eye: 1.55,
    };
    assert!(pulse.reaches(pose));
    assert!(!pulse.reaches(TargetPose {
        feet: [5.501, 0.0, 0.0],
        ..pose
    }));
    assert!(field.advance(115).0.is_none());
    let (tail, expired) = field.advance(900);
    assert!(expired);
    assert!((pulse.amount + tail.unwrap().amount - 312.0 * HEAL_PER_TICK).abs() < 1e-9);
    assert!(field.advance(901).0.is_none());
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range scene"]
fn biotic_field_replicates_healing_only_for_live_allies_in_range() {
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let mut scene = SceneAssets::load(runtime)
        .unwrap()
        .prepare(GameMap::practice_range())
        .unwrap();
    let (bots, queries) = scene.bot_simulation();
    let [near, far, dead] = {
        let mut allies = bots
            .bodies()
            .unwrap()
            .filter(|bot| bot.spawn.team == 0)
            .map(|bot| bot.entity);
        std::array::from_fn(|_| allies.next().unwrap())
    };
    let enemy = bots
        .bodies()
        .unwrap()
        .find(|bot| bot.spawn.team == 1)
        .unwrap()
        .entity;
    for (id, position) in [
        (near, [1.0, 0.0, 0.0]),
        (far, [7.0, 0.0, 0.0]),
        (dead, [1.0, 0.0, 0.0]),
        (enemy, [1.0, 0.0, 0.0]),
    ] {
        let state = bots.state_mut(id).unwrap().unwrap();
        state.bot.position = position;
        state.vitals.damage(
            if id == dead { 1_000.0 } else { 20.0 },
            Death {
                frame: 100,
                time: 1.6,
                killer: 1,
            },
        );
    }
    bots.body_mut(dead).unwrap().died(100);
    let mut field = BioticField::new([0.0; 3]);
    field.advance(100);
    let pulse = field.advance(117).0.unwrap();
    let near_idx = bots.actors_index().by_wire.get_index_of(&near).unwrap();
    let enemy_idx = bots.actors_index().by_wire.get_index_of(&enemy).unwrap();
    bots.actors_index_mut()
        .by_wire
        .swap_indices(near_idx, enemy_idx);
    let updates = bots.heal_bots(&queries, 0, &[pulse]).unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].entity, near);
    let near = state(bots, near).unwrap();
    let far = state(bots, far).unwrap();
    let enemy = state(bots, enemy).unwrap();
    assert_eq!(
        near.vitals.total(),
        near.bot.spawn.health - 20.0 + pulse.amount
    );
    assert_eq!(far.vitals.total(), far.bot.spawn.health - 20.0);
    assert_eq!(enemy.vitals.total(), enemy.bot.spawn.health - 20.0);
    assert_eq!(state(bots, dead).unwrap().vitals.total(), 0.0);
}

#[test]
fn respawn_encoding_failure_preserves_its_source_and_the_entire_batch() {
    let mut bots = fixture_bots();
    std::sync::Arc::get_mut(&mut bots[1].spawn).unwrap().team = u8::MAX;
    let mut simulation = RoomSimulation::new(bots).unwrap();
    let before = simulation.actors_index().by_wire.clone();
    let next_bot = simulation.actors_index().next_bot;
    let context = FIXTURE_CONTEXT;
    for identity in [BOT_ENTITY, BOT_ENTITY + 1] {
        simulation
            .apply_bot_impact(7, context.tick, context, &fixture_impact(identity, 100.0))
            .unwrap();
    }
    let error = simulation
        .respawn_due(context.tick + 1, context.now + BOT_RESPAWN_TIME)
        .err()
        .unwrap();
    assert!(matches!(&error, CombatError::RespawnCreate { wire, .. } if *wire == next_bot + 1));
    assert!(std::error::Error::source(&error).unwrap().is::<io::Error>());
    assert_eq!(simulation.actors_index().by_wire, before);
    assert_eq!(simulation.actors_index().next_bot, next_bot);
    assert!(simulation.bodies().unwrap().all(|bot| bot.dead));
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range scene"]
fn repeated_rifle_hits_retire_and_respawn_only_the_hit_bot() {
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let mut scene = SceneAssets::load(runtime)
        .unwrap()
        .prepare(GameMap::practice_range())
        .unwrap();
    let (bots, queries) = scene.bot_simulation();
    let slot = bots
        .bodies()
        .unwrap()
        .position(|bot| bot.spawn.team == 1)
        .unwrap();
    let bot = bots.bodies().unwrap().nth(slot).unwrap();
    let entity = bot.entity;
    let [x, _, z] = bot.position;
    let head_y = queries
        .hurt_pose(bot.spawn.body, queries.target(bot))
        .head_probe_height()
        .expect("training body supports head hits");
    let count = bots.bodies().unwrap().len();
    let mut context = ShotContext {
        team: 0,
        quanta: RETAIL_QUANTA,
        tick: 1000,
        now: Duration::from_secs(4),
    };
    // Before combat activation, moving bodies must not seed rewind history.
    let cold_frame = context.tick - 1;
    let mut fallback = queries.target(&state(bots, entity).unwrap().bot);
    fallback.feet[0] += 1.0;
    let view = ViewFrame::from_command(
        &Command {
            frame: cold_frame,
            ..Command::default()
        },
        context.quanta,
    );
    assert!(
        bots.finish_tick(&queries, cold_frame, context.now)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        state(bots, entity).unwrap().history.at(view, fallback),
        Some(fallback)
    );
    bots.activate_combat();
    bots.finish_tick(&queries, context.tick, context.now)
        .unwrap();
    let mut shot = PosedHitscan {
        source: 0xa000_0101,
        origin: [x - 8.0, head_y, z],
        direction: [1.0, 0.0, 0.0],
        command: Command {
            frame: context.tick,
            yaw: 16384,
            ..Command::default()
        },
        shot_frame: 999,
        reach: 180.0,
        hit: HitDefinition {
            tags: crate::game_hitscan::DamageTags::EMPTY,
            amount: 20.0,
            loadout: None,
            critical: 2.0,
            falloff: None,
        },
        knockback: None,
    };
    assert!(
        bots.hitscan(&queries, shot.clone(), context, |_| false)
            .unwrap()
            .is_none()
    );
    assert!(
        bots.hitscan(
            &queries,
            shot.clone(),
            ShotContext { team: 1, ..context },
            |_| { true }
        )
        .unwrap()
        .is_none()
    );
    for index in 0..5 {
        let result = bots
            .hitscan(&queries, shot.clone(), context, |_| true)
            .unwrap()
            .unwrap();
        let terminal = index == 4;
        assert_eq!(result.damage.target_facts.target, entity);
        assert_eq!(
            result.notices[0],
            Some(CombatNotice::Hit {
                target: entity,
                dealt: 40.0,
                critical: true,
                killed: terminal,
                shot_frame: shot.shot_frame,
            })
        );
        assert_eq!(
            result.notices[1],
            terminal.then_some(CombatNotice::Elimination {
                killer: shot.source,
                victim: entity,
                loadout: 0,
                fire: 100,
                assist: false,
            })
        );
        assert_eq!(
            state(bots, entity).unwrap().vitals.total(),
            160.0 - f64::from(index) * 40.0
        );
        assert_eq!(bots.bodies().unwrap().nth(slot).unwrap().dead, terminal);
    }
    assert!(
        bots.hitscan(&queries, shot.clone(), context, |_| true)
            .unwrap()
            .is_none()
    );
    let due = context.now + BOT_RESPAWN_TIME;
    assert!(
        bots.finish_tick(&queries, 1187, due - Duration::from_millis(1))
            .unwrap()
            .is_empty()
    );
    let [replacement] = bots
        .finish_tick(&queries, 1188, due)
        .unwrap()
        .try_into()
        .ok()
        .unwrap();
    assert_eq!(replacement.retired, entity);
    let next = BOT_ENTITY + count as u32;
    assert_eq!(replacement.created.entity, next);
    assert!(matches!(
        replacement.created.operation,
        Some(Operation::Create(_))
    ));
    assert!(!bots.bodies().unwrap().nth(slot).unwrap().dead);
    assert_eq!(state(bots, next).unwrap().vitals.total(), 200.0);
    context.tick = 1188;
    context.now = due;
    assert!(
        bots.hitscan(&queries, shot.clone(), context, |_| true)
            .unwrap()
            .is_none()
    );
    context.tick = 1188 + crate::game_bots::BOT_RECORD_DELAY;
    context.now = due + Duration::from_millis(u64::from(crate::game_bots::BOT_RECORD_DELAY) * 16);
    bots.finish_tick(&queries, context.tick, context.now)
        .unwrap();
    shot.command.frame = context.tick;
    assert!(
        bots.hitscan(&queries, shot.clone(), context, |visible| visible == next)
            .unwrap()
            .is_some()
    );
    assert_eq!(state(bots, next).unwrap().vitals.total(), 160.0);
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein runtime"]
fn normal_common_enemy_death_updates_authored_team_score() {
    junkenstein::normal_common_enemy_death_updates_authored_team_score();
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein runtime"]
fn normal_encounter_first_reaper_finishes_intro_and_pursues_live_defender() {
    junkenstein::normal_encounter_first_reaper_finishes_intro_and_pursues_live_defender();
}

#[test]
fn debug_physics_records_hitscan_rays_and_enforces_ring_cap() {
    use crate::{
        collision_cache::{CollisionCache, Mesh, Triangle},
        collision_scene::CollisionScene,
        game_debug::MAX_DEBUG_RAYS,
        mover_settings::MoverCatalog,
    };

    let cache = CollisionCache {
        header: serde_json::from_str(
            r#"{"meshes":[[4,2]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
        )
        .unwrap(),
        meshes: vec![Mesh {
            vertices: vec![
                [10.0, -2.0, -5.0],
                [10.0, 5.0, -5.0],
                [10.0, 5.0, 5.0],
                [10.0, -2.0, 5.0],
            ],
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: 0x18,
                    surface: 0,
                },
                Triangle {
                    corners: [0, 2, 3],
                    wings: [-1; 3],
                    mask: 0x18,
                    surface: 0,
                },
            ],
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let ground = CollisionScene::movement_probe(&cache, &Default::default()).unwrap();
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

    let bots = fixture_bots();
    let target = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    assert!(room.debug_physics().unwrap().is_none());

    let make_shot = |tick: u32, origin: [f64; 3], direction: [f64; 3], reach: f64| PosedHitscan {
        source: 0xa000_0101,
        origin,
        direction,
        command: Command {
            frame: tick,
            ..Command::default()
        },
        shot_frame: tick,
        reach,
        hit: HitDefinition {
            tags: crate::game_hitscan::DamageTags::EMPTY,
            amount: 20.0,
            loadout: None,
            critical: 2.0,
            falloff: None,
        },
        knockback: None,
    };

    // 1) Hit bot target at (1, 0, 0).
    let ctx = ShotContext {
        team: 0,
        quanta: RETAIL_QUANTA,
        tick: 10,
        now: Duration::from_secs(1),
    };
    assert!(
        room.hitscan(
            &queries,
            make_shot(10, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 50.0),
            ctx,
            |_| true
        )
        .unwrap()
        .is_some()
    );
    // 2) Miss bots and hit wall at X = 10.
    let ctx_wall = ShotContext { tick: 11, ..ctx };
    assert!(
        room.hitscan(
            &queries,
            make_shot(11, [0.0, 1.0, 3.0], [1.0, 0.0, 0.0], 50.0),
            ctx_wall,
            |_| true,
        )
        .unwrap()
        .is_none()
    );
    // 3) Miss bots and walls cleanly (-X).
    let ctx_miss = ShotContext { tick: 12, ..ctx };
    assert!(
        room.hitscan(
            &queries,
            make_shot(12, [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], 25.0),
            ctx_miss,
            |_| true,
        )
        .unwrap()
        .is_none()
    );

    // 4) Find an actor behind the wall, then report the wall as the endpoint.
    room.body_mut(target).unwrap().position = [11.0, 0.0, 0.0];
    assert!(
        room.hitscan(
            &queries,
            make_shot(13, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 50.0),
            ShotContext { tick: 13, ..ctx },
            |entity| entity == target,
        )
        .unwrap()
        .is_none()
    );

    let overlay = room.debug_physics().unwrap().unwrap();
    assert!(!overlay.truncated.rays);
    assert_eq!(overlay.rays.len(), 4);
    assert_eq!(overlay.rays[0].hit, "actor");
    assert_eq!(overlay.rays[0].target, Some(target));
    assert!(overlay.rays[0].surface.is_none());
    assert_eq!(overlay.rays[1].hit, "world");
    assert!((overlay.rays[1].end[0] - 10.0).abs() < 1e-6);
    assert_eq!(overlay.rays[2].hit, "none");
    assert!(overlay.rays[2].surface.is_none());
    assert_eq!(overlay.rays[2].end, [-25.0, 1.0, 0.0]);
    assert_eq!(overlay.rays[3].hit, "world");
    assert!((overlay.rays[3].end[0] - 10.0).abs() < 1e-6);
    assert_eq!(overlay.rays[3].target, None);
    for ray in [&overlay.rays[1], &overlay.rays[3]] {
        let surface = ray.surface.unwrap();
        assert_eq!(surface.geometry, "movement");
        assert_eq!(surface.mask, 0x18);
        assert_eq!(surface.surface_flags, 0);
        assert!(matches!(
            surface.cache_source,
            Some(crate::collision_scene::StaticRaySource::Mesh { .. })
        ));
        assert_eq!(surface.normal.map(f64::abs), [1.0, 0.0, 0.0]);
    }
    assert!(overlay.rays.iter().all(|ray| ray.script.is_none()));

    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    let captured = room.capture_spatial_frame(14).unwrap().unwrap();
    captured
        .ray_cast(SCRIPT_RAY_SITE, 15, [-2.0, 0.5, 0.25], [1.0, 0.0, 0.0], 1.0)
        .unwrap()
        .unwrap();
    let shared = room.debug_physics().unwrap().unwrap();
    assert_eq!(shared.rays.len(), 5);
    assert_eq!(shared.rays[4].kind, "script_static");
    assert_eq!(shared.rays[4].tick, 14);
    assert_eq!(shared.rays[4].script.unwrap().vm_frame, 15);
    assert!(
        serde_json::to_value(shared.rays[0])
            .unwrap()
            .get("script")
            .is_none()
    );

    // Overflow ring buffer and assert truncation flag + newest ticks retained.
    for i in 0..(MAX_DEBUG_RAYS + 5) {
        let tick = 100 + i as u32;
        let _ = room
            .hitscan(
                &queries,
                make_shot(tick, [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], 10.0),
                ShotContext { tick, ..ctx },
                |_| true,
            )
            .unwrap();
    }
    let capped = room.debug_physics().unwrap().unwrap();
    assert!(capped.truncated.rays);
    assert_eq!(capped.rays.len(), MAX_DEBUG_RAYS);
    assert_eq!(
        capped.rays.last().unwrap().tick,
        100 + (MAX_DEBUG_RAYS as u32 + 4)
    );
}

#[test]
fn debug_navigation_reports_patrol_routes_and_caps_waypoints() {
    use crate::game_debug::MAX_DEBUG_ROUTE_WAYPOINTS;

    let mut hints = serde_json::Map::new();
    let mut keys = Vec::new();
    for i in 0..40 {
        let name = format!("h{i}");
        hints.insert(
            name.clone(),
            serde_json::json!([f64::from(i) * 2.0, 0.0, 0.0]),
        );
        keys.push(serde_json::Value::String(name));
    }
    let catalog_json = serde_json::json!({
        "heroes": {"0x01": {"name": "Patrol bot", "body": "0x02", "health": 100}},
        "maps": {"0x03": {
            "hints": hints,
            "spawners": [{
                "hero": "0x01",
                "team": 1,
                "position": [0.0, 0.0, 0.0],
                "rotation": [0.0, 0.0, 0.0, 1.0],
                "graphs": ["0x0580000000000B8E"],
                "vars": {"0x0D80000000001B23": keys}
            }]
        }}
    });
    let mut bots = crate::game_bots::BotCatalog::from_json(&catalog_json.to_string())
        .unwrap()
        .make(3, |_| {
            crate::game_bots::BotWalk::from_mover(4.5, 10.0, 10.0)
        });
    let patrol = crate::patrol_script::PatrolScript::load().unwrap();
    for tick in 1..=200 {
        bots[0].step(tick, &patrol, |_, _, _, _| Some(0.0)).unwrap();
    }
    let room = RoomSimulation::new(bots).unwrap();
    let nav = room.debug_navigation().unwrap().unwrap();
    assert!(!nav.truncated.routes);
    assert_eq!(nav.routes.len(), 1);
    let route = &nav.routes[0];
    assert_eq!(route.kind, "patrol");
    assert_eq!(route.waypoints.len(), MAX_DEBUG_ROUTE_WAYPOINTS);
    assert!(route.truncated);
    assert!(route.target.is_some());
}

#[test]
fn debug_scripts_is_read_only_and_enforces_summary_caps() {
    use indexmap::IndexMap;

    use crate::{
        game_debug::{MAX_DEBUG_VM_STATES, MAX_DEBUG_VM_VARS, summarize_script_snapshot},
        script_enemy::{EnemySpawn, fixture},
        script_graph::GraphStore,
        script_init::{Component, EmptyWorld, Root, Snapshot, State, StateKind},
        script_wire::{Value, Variables},
    };

    // Part 1: RoomSimulation::debug_scripts reads live enemy scripts without mutating VM state.
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let (graphs, codecs, definition, request) = fixture(false);
    let entity = room
        .create_enemy(EnemySpawn {
            graphs,
            codecs,
            definition: &definition,
            request: &request,
            mode: 0x0230_0000_0000_019f,
            mode_variables: Arc::new(Variables::new()),
            tick: 1000,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap();
    let before_body = state(&room, entity)
        .unwrap()
        .enemy
        .as_ref()
        .unwrap()
        .scripts
        .body
        .snapshot()
        .unwrap()
        .clone();
    let (first, truncated) = room.debug_scripts().unwrap();
    let (second, truncated_again) = room.debug_scripts().unwrap();
    assert!(!truncated);
    assert!(!truncated_again);
    assert!(
        first
            .iter()
            .any(|entry| entry.entity == entity && entry.kind == "enemy_body")
    );
    assert!(
        first
            .iter()
            .any(|entry| entry.entity == entity + 1 && entry.kind == "enemy_controller")
    );
    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        serde_json::to_value(&second).unwrap()
    );
    let after_body = state(&room, entity)
        .unwrap()
        .enemy
        .as_ref()
        .unwrap()
        .scripts
        .body
        .snapshot()
        .unwrap();
    assert_eq!(before_body.now_ms, after_body.now_ms);
    assert_eq!(before_body.variables, after_body.variables);
    assert_eq!(before_body.instances.len(), after_body.instances.len());

    // Part 2: summarize_script_snapshot omits dormant states, preserves flags/resolved bindings,
    // and enforces state/variable/string caps.
    let graph_payload = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "graphs": [{
            "index": 0x0043,
            "items": 2,
            "nodes": [
                {
                    "pos": 0,
                    "class": "STUStatescriptEntry",
                    "uid": 0,
                    "rid": 0,
                    "remote": -1,
                    "state": null,
                    "client_only": false,
                    "server_only": false,
                    "fields": {
                        "m_2BBEEAB8": false,
                        "m_ADEB6E05": false,
                        "m_outPlug": {
                            "$": "Plug",
                            "links": [[1, "m_beginPlug"]],
                            "m_FF3DAF1E": [0]
                        }
                    }
                },
                {
                    "pos": 1,
                    "class": "STUStatescriptState",
                    "uid": 1,
                    "rid": 1,
                    "remote": -1,
                    "state": 0,
                    "client_only": false,
                    "server_only": false,
                    "fields": {
                        "m_2BBEEAB8": true,
                        "m_ADEB6E05": false
                    }
                }
            ],
            "states": [1],
            "entries": [0],
            "remote": [],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 4,
                "m_statesBitCount": 4,
                "m_remoteSyncNodesBitCount": 4,
                "m_syncVarsBitCount": 4
            }
        }],
        "bodies": {},
        "missing": []
    }))
    .unwrap();
    let graphs = Arc::new(GraphStore::from_json(&graph_payload).unwrap());
    let mut empty_world = EmptyWorld;
    let component = Component::start(
        graphs,
        0xa000_0001,
        Variables::new(),
        vec![Root::new(1, 0x0043)],
        0,
        &mut empty_world,
        10_000,
    )
    .unwrap();
    let mut synthetic: Snapshot = component.snapshot().unwrap().clone();
    synthetic.now_ms = 480;
    for var_id in 1..=(MAX_DEBUG_VM_VARS as u32 + 5) {
        synthetic
            .variables
            .insert(var_id, Value::Integer(i64::from(var_id)));
    }
    synthetic.variables.insert(2, Value::String("ä".repeat(80)));
    synthetic
        .resolved_bindings
        .insert((0, 1), Value::Integer(999));

    let template_inst = synthetic.instances.get(&1).unwrap().clone();
    let template_state: State = template_inst.states.get(&0).unwrap().clone();
    let mut states = IndexMap::new();
    for raw in 0..u16::try_from(MAX_DEBUG_VM_STATES + 4).unwrap() {
        let mut s = template_state.clone();
        s.active = raw != 1;
        s.activation = raw + 1;
        s.start_ms = u64::from(raw) * 16;
        s.kind = if raw == 0 {
            StateKind::Ability { flags: 7 }
        } else {
            StateKind::Plain
        };
        states.insert(raw, s);
    }
    let mut inst = template_inst;
    inst.parent = Some((0, 2));
    inst.states = states;
    synthetic.instances.insert(1, inst);

    let summary = summarize_script_snapshot(synthetic.entity, "player", &synthetic);
    assert_eq!(summary.now_ms, 480);
    assert!(summary.variables_truncated);
    assert_eq!(summary.variables.len(), MAX_DEBUG_VM_VARS);
    assert!(summary.variables[0].resolved);
    assert_eq!(summary.variables[0].value, "999");
    assert!(summary.variables[1].value.ends_with("..."));
    assert_eq!(summary.variables[1].value.chars().count(), 67);
    let inst_summary = &summary.instances[0];
    assert!(inst_summary.states_truncated);
    assert_eq!(inst_summary.active_states.len(), MAX_DEBUG_VM_STATES);
    assert_eq!(inst_summary.active_states[0].kind, "Ability");
    assert_eq!(inst_summary.active_states[0].flags, Some(7));
    assert!(inst_summary.active_states.iter().all(|s| s.raw != 1));
}

#[test]
fn spatial_frame_honors_weapon_terrain_category() {
    use crate::collision_cache::{CollisionCache, Mesh, RayCacheIdentity, Triangle};
    use serde_json::json;
    use std::collections::BTreeSet;

    let triangles = [
        [[-1.0, 0.0, 2.0], [1.0, 0.0, 2.0], [0.0, 3.0, 2.0]],
        [[-1.0, 0.0, 6.0], [1.0, 0.0, 6.0], [0.0, 3.0, 6.0]],
    ];
    let header = json!({
        "meshes": [[6, 2]],
        "hulls": 0,
        "models": 0,
        "placements": 0,
        "identifiers": [],
        "weapon_terrain_category": 0x0200,
        "geometry": "expanded-static-rays",
        "category_mask": 65535,
        "prop_scope": "indexed-static-models",
        "map": "0x0800000000004242",
        "chunk": "0x0DD0001100004242",
        "ckey": "synthetic-map"
    });
    let cache = CollisionCache {
        header: serde_json::from_value(header).unwrap(),
        meshes: vec![Mesh {
            vertices: triangles.iter().flatten().copied().collect(),
            triangles: vec![
                Triangle {
                    corners: [0, 2, 1],
                    wings: [-1; 3],
                    mask: MOVER_CATEGORY,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 5, 4],
                    wings: [-1; 3],
                    mask: 0x0200,
                    surface: 0,
                },
            ],
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let identity = RayCacheIdentity {
        map_guid: 0x0800_0000_0000_4242,
        collision_ckey: "synthetic-map",
        placement_ckey: None,
        prop_records_sha256: None,
    };
    let ground =
        Arc::new(CollisionScene::expanded_rays(&cache, &BTreeSet::new(), identity).unwrap());
    let target = 0xc000_0001;
    let frame = RoomSpatialFrame {
        candidates: vec![SpatialCandidate {
            entity: target,
            position: [0.0, 0.0, 4.0],
            team: Some(1),
        }],
        actor_capsules: Some(BTreeMap::from([(
            target,
            TargetPose {
                feet: [0.0, 0.0, 4.0],
                height: 2.0,
                eye: 1.5,
                radius: 0.5,
            },
        )])),
        entity_facts: None,
        dead_bodies: HashMap::new(),
        dead_voice: HashMap::new(),
        placement_bodies: HashMap::new(),
        script_targets: HashMap::from([(
            target,
            RoomScriptTarget {
                pet_owner: None,
                creator_body: None,
                entity: Entity::from_raw(target),
                hero: 0,
                model: None,
                controller: None,
                candidate_index: Some(0),
                position: [0.0, 0.0, 4.0],
                health: true,
                health_snapshot: None,
                angles: [0, 0],
                velocity: [0.0; 3],
                eye_position: Some([0.0, 1.5, 4.0]),
                filter_flags: Some(0),
                script_state: Default::default(),
                messages: false,
                cue_listener: true,
                voice: None,
            },
        )]),
        player_wires: HashMap::new(),
        knockback_scales: HashMap::new(),
        persistent_messages: Vec::new(),
        ground,
        breakables: None,
        sight_breakables: None,
        sight_receivers: Vec::new(),
        actor_voice: None,
        map_guid: None,
        tagged_placements: None,
        retired: Arc::default(),
        captured_tick: 1,
        #[cfg(any(test, feature = "inspector", feature = "test-support"))]
        debug_rays: Arc::default(),
    };
    assert_eq!(
        frame.line_clear([0.0, 1.0, 0.0], [0.0, 1.0, 4.0]),
        Some(true)
    );
    assert_eq!(
        frame.line_clear([0.0, 1.0, 0.0], [0.0, 1.0, 8.0]),
        Some(false)
    );
    let site = crate::script_init::Site {
        entity: target,
        instance: 0,
        graph: 0,
        node: None,
    };
    let world_hit = frame
        .ray_cast(site, 1, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 10.0)
        .unwrap()
        .unwrap();
    assert!((world_hit.distance - 6.0).abs() < 1e-4);
    let actor_hit = frame
        .actor_ray_cast(site, 1, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 10.0, &[target])
        .unwrap()
        .unwrap();
    assert_eq!(actor_hit.entity, target);
}
