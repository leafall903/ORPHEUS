use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires a tagged 104319 Practice Range pack"]
fn stock_soldier_casts_biotic_field() {
    use crate::{commands::Command, game_replication::BodyStep};

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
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
    let mut owner = scene.owner_body_runtime(hero, spawn).unwrap().unwrap();
    let mut shots = Vec::new();
    for frame in FIRST_TICK + 1..=FIRST_TICK + 120 {
        let command = Command {
            frame,
            buttons: if frame == FIRST_TICK + 40 { 0x10 } else { 0 },
            ..Command::default()
        };
        owner.advance(command, &mover, BodyStep::Posed).unwrap();
        let snapshot = owner.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "frame {frame}: {:?}",
            snapshot.diagnostics
        );
        shots.extend(owner.take_shots(Some(command), &mover));
    }
    let [crate::game_combat::PosedShot::BioticField(field)] = shots.as_slice() else {
        panic!("the actual ability must emit exactly one Biotic Field");
    };
    assert_eq!(field.shot.graph, 0x0257);
    assert_eq!(field.feet, mover.pose().position);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a tagged 104319 Practice Range pack"]
fn stock_soldier_quick_melee_runs_and_projects_on_owner_and_observer_streams() {
    use crate::{
        commands::Command,
        game_replication::BodyStep,
        script_init::StateKind,
        script_snapshot_wire::{View, identity_test_reader::IdentityReader},
        script_stream::{BodyStream, DeltaKind},
        script_wire::Value,
    };
    use std::collections::BTreeSet;

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();
    let hero = scene.heroes().get(SOLDIER).unwrap();
    let mut mover = scene.player_spawn_mover(hero.body, 0).unwrap();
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
    let mut owner = scene.owner_body_runtime(hero, spawn).unwrap().unwrap();
    let snapshot = owner.snapshot().unwrap();
    let melee_id = unique_script_instance(snapshot, 0x0043, None);
    let encoder = owner.encoder();
    let mut streams = Vec::new();
    for view in [View::Owner, View::Observer] {
        let projected = encoder.project(snapshot, view).unwrap();
        let mut stream = BodyStream::new(spawn.entity);
        let baseline = encoder.queue_full(&mut stream, &projected).unwrap();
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
        streams.push((stream, projected, wire));
    }

    let mut melee_owner_sent = 0usize;
    let mut active_on_press = BTreeSet::new();
    let mut saw_hit_window_exit = false;
    let mut saw_ability_stop = false;
    let mut saw_cooldown_zero = false;
    let mut owner_cooldown_ticks = Vec::new();
    for t in 1..=120 {
        let frame = FIRST_TICK + t;
        let command = Command {
            frame,
            buttons: if t == 20 { 0x800 } else { 0 },
            ..Command::default()
        };
        mover
            .step(scene.movement_index(), command, 0.016, |_, _| {})
            .unwrap();
        owner.advance(command, &mover, BodyStep::Posed).unwrap();
        if let Some(modifiers) = owner.movement_modifiers() {
            mover.track_modifiers(frame, modifiers);
        }
        owner.take_shots(Some(command), &mover);
        let snapshot = owner.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "t={t} frame={frame}: {:?}",
            snapshot.diagnostics
        );
        let melee = &snapshot.instances[&melee_id];
        assert_eq!(melee.graph, 0x0043);
        let cooldown = snapshot
            .resolved_bindings
            .get(&(melee_id, 61))
            .or_else(|| melee.variables.get(&61));
        let active: BTreeSet<u16> = melee
            .states
            .iter()
            .filter_map(|(&raw, state)| state.active.then_some(raw))
            .collect();
        if t == 20 {
            assert_eq!(melee.states[&6].kind, StateKind::Ability { flags: 7 });
            assert_eq!(
                snapshot.resolved_bindings.get(&(0, 32)),
                Some(&Value::Bool(true))
            );
            assert!(
                matches!(cooldown, Some(Value::Float(v)) if *v > 0.9 && *v <= 1.0),
                "{cooldown:?}"
            );
            assert!(
                active.contains(&5),
                "TrackTargets state 5 missing: {active:?}"
            );
            assert!(
                active.contains(&24),
                "STU_77E13026 state 24 missing: {active:?}"
            );
            active_on_press = active.clone();
        } else if t == 21 {
            assert_eq!(melee.states[&6].kind, StateKind::Ability { flags: 3 });
        } else if t > 20 && !saw_hit_window_exit && !active.contains(&5) && active.contains(&9) {
            assert!(!active.contains(&8));
            assert!(!active.contains(&24));
            assert_eq!(t, 32, "0.2s wait should finish at t=32");
            saw_hit_window_exit = true;
        } else if t > 32
            && !saw_ability_stop
            && melee.states[&6].kind == (StateKind::Ability { flags: 0 })
        {
            assert_eq!(t, 53, "0.53s ability should stop at t=53");
            saw_ability_stop = true;
        } else if t > 20 && !saw_cooldown_zero && cooldown == Some(&Value::Float(0.0)) {
            assert_eq!(melee.states[&6].kind, StateKind::Ability { flags: 0 });
            saw_cooldown_zero = true;
        }

        let encoder = owner.encoder();
        for (stream, initial, wire) in &mut streams {
            let next = encoder.project_next(snapshot, initial).unwrap();
            let kind = match initial.view() {
                View::Owner => stream.owner_kind(frame, false, false).unwrap(),
                View::Observer => Some(DeltaKind::Observer { resend: false }),
            };
            let Some(kind) = kind else { continue };
            if next.view() == View::Owner {
                if t >= 20 {
                    melee_owner_sent += 1;
                }
                if let Some(Value::Float(value)) =
                    next.instance_variables(melee_id).unwrap().get(&61)
                {
                    if owner_cooldown_ticks
                        .last()
                        .is_none_or(|&(_, last): &(u32, f64)| last != *value)
                    {
                        owner_cooldown_ticks.push((t, *value));
                    }
                }
            }
            let delta = encoder
                .queue_delta(stream, &next, kind, owner.frame_ms())
                .unwrap();
            if let Some(chunk) = delta {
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
        }
    }
    assert_eq!(melee_owner_sent, 101);
    // The untimed continuation completes on press. Its on-finished edge
    // starts the contact state in the same VM turn.
    let graph = assets
        .graphs
        .graph(owner.snapshot().unwrap().instances[&melee_id].graph)
        .unwrap();
    let continuation = graph.state(19).unwrap();
    assert!(continuation.links("m_subgraphPlug").next().is_none());
    assert!(continuation.links("m_onFinishedPlug").any(|(pos, input)| {
        input == "m_beginPlug" && pos == Some(graph.state(0).unwrap().pos)
    }));
    assert_eq!(
        active_on_press,
        BTreeSet::from([
            0, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15, 16, 20, 21, 22, 23, 24, 26
        ])
    );
    assert!(
        saw_hit_window_exit,
        "did not observe 0.2s TrackTargets window exit"
    );
    assert!(saw_ability_stop, "did not observe 0.53s Ability stop");
    assert!(
        saw_cooldown_zero,
        "did not observe cooldown returning to 0.0"
    );
    assert!(
        owner_cooldown_ticks
            .iter()
            .any(|&(tick, v)| tick == 20 && v > 0.9 && v <= 1.0),
        "owner_cooldown_ticks={owner_cooldown_ticks:?}"
    );
    assert!(
        owner_cooldown_ticks.iter().any(|&(_, v)| v == 0.0),
        "owner_cooldown_ticks={owner_cooldown_ticks:?}"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack"]
fn elevated_practice_patrols_reach_their_hints_without_crossing_walls() {
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let mut assets = SceneAssets::load(runtime).unwrap();
    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    assets.enable_contact_trace();
    let mut traced = assets.prepare(GameMap::practice_range()).unwrap();
    assert_eq!(scene.bots().unwrap().len(), 15);
    let scripted = match assets.graphs.graph_indexes().count() {
        373 | 699 | 700 => 0,
        405 | 736 | 793 | 1046 => 15,
        count => panic!("no patrol reference profile for the {count}-graph bundle"),
    };
    assert_eq!(scene.scripted_bots(), scripted);
    let bots = [BOT_ENTITY + 4, BOT_ENTITY + 9];
    let mut previous = bots.map(|entity| {
        scene
            .bots()
            .unwrap()
            .find(|bot| bot.entity == entity)
            .unwrap()
            .position
    });
    let goals = [[3, 4], [0, 1]];
    let mut visited = [0; 2];
    let patrol = PatrolScript::load().unwrap();
    for tick in 1001..=2900 {
        scene.step_bots(tick, &patrol).unwrap();
        traced.step_bots(tick, &patrol).unwrap();
        for (slot, entity) in bots.into_iter().enumerate() {
            let bot = scene
                .bots()
                .unwrap()
                .find(|bot| bot.entity == entity)
                .unwrap();
            let traced_bot = traced
                .bots()
                .unwrap()
                .find(|bot| bot.entity == entity)
                .unwrap();
            assert_eq!(
                traced_bot.movement(tick),
                bot.movement(tick),
                "contact trace changed bot {entity:x} at {tick}"
            );
            let before = previous[slot];
            previous[slot] = bot.position;
            let delta = std::array::from_fn::<_, 3, _>(|axis| bot.position[axis] - before[axis]);
            let length = delta[0].hypot(delta[1]).hypot(delta[2]);
            if length > 0.001 {
                let origin = [before[0], before[1] + 1.05, before[2]];
                let category = mover_category(scene.map(), bot.spawn.team);
                let hit = scene
                    .ground
                    .cast_ray(origin, delta.map(|axis| axis / length), length, category)
                    .unwrap();
                assert!(
                    hit.is_none_or(|hit| hit.normal[1].abs() >= 0.1),
                    "bot {entity:x} crossed a wall at {tick}: {before:?} -> {:?}, {hit:?}",
                    bot.position
                );
            }
            if let Some(&index) = goals[slot].get(visited[slot]) {
                let hint = bot.spawn.route[index];
                if (bot.position[0] - hint[0]).hypot(bot.position[2] - hint[2]) < 0.06
                    && (bot.position[1] - hint[1]).abs() < 0.15
                {
                    visited[slot] += 1;
                }
            }
        }
    }
    assert_eq!(visited, [2; 2], "last positions {previous:?}");
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 runtime pack with 0688.col and 00D4.col"]
fn prepared_practice_range_and_kings_row_navigation_queries_route_around_walls_and_validate_spawns()
{
    use crate::navigation::{
        ClearanceQuery, EdgeQuery, GroundQuery, PathOptions, PathQuery, SpawnQuery,
        SpawnSearchRequest, capsule_clearance, find_path, snap_spawn_points, valid_spawns,
        walk_edge, walkable_ground,
    };

    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let practice = assets.prepare(GameMap::practice_range()).unwrap();
    let soldier_mover = assets
        .movers
        .require_for_body(crate::mover_settings::SOLDIER_BODY)
        .unwrap();

    // 1. Practice Range (0688.col): player spawn + all 15 AI spawners + upstairs patrol wall detour.
    let player_spawn = practice.map().spawn_point(0, 0).unwrap().0;
    let player_agent = soldier_mover.nav_agent(mover_category(practice.map(), 0));
    assert!(matches!(
        walkable_ground(
            &practice.ground,
            &player_agent,
            player_spawn[0],
            player_spawn[2],
            player_spawn[1] + 1.0,
            player_spawn[1] - 2.0,
        ),
        GroundQuery::Walkable(_)
    ));

    let bot_spawns: Vec<[f64; 3]> = practice
        .bots()
        .unwrap()
        .map(|bot| bot.spawn.position)
        .collect();
    let bot_agent = soldier_mover.nav_agent(MOVER_CATEGORY);
    match snap_spawn_points(
        &practice.ground,
        practice.contacts.as_deref(),
        &bot_agent,
        &bot_spawns,
        15,
    ) {
        SpawnQuery::Found(snapped) => assert_eq!(snapped.len(), 15),
        other => panic!("expected all 15 Practice Range bot spawns to be valid, got {other:?}"),
    }

    // Upstairs patrolling bot (BOT_ENTITY + 4, y ≈ 11.0): verify wall-blocked spawn->route[1]
    // leg and all cyclic patrol legs via find_path detour.
    let upstairs_bot = practice
        .bots()
        .unwrap()
        .find(|bot| bot.entity == BOT_ENTITY + 4)
        .expect("upstairs patrol bot");
    let upstairs_agent = assets
        .movers
        .require_for_body(upstairs_bot.spawn.body)
        .unwrap()
        .nav_agent(mover_category(practice.map(), upstairs_bot.spawn.team));
    let route = &upstairs_bot.spawn.route;
    let options = PathOptions::default();

    // Direct line from upstairs spawn.position to first patrol target route[1] crosses an upstairs wall.
    assert_eq!(
        capsule_clearance(
            &practice.ground,
            practice.contacts.as_deref(),
            &upstairs_agent,
            upstairs_bot.spawn.position,
            route[1],
        ),
        ClearanceQuery::Blocked
    );
    assert_eq!(
        walk_edge(
            &practice.ground,
            practice.contacts.as_deref(),
            &upstairs_agent,
            upstairs_bot.spawn.position,
            route[1][0],
            route[1][2],
        ),
        EdgeQuery::Blocked
    );
    let PathQuery::Found(upstairs_detour) = find_path(
        &practice.ground,
        practice.contacts.as_deref(),
        &upstairs_agent,
        upstairs_bot.spawn.position,
        route[1],
        &options,
    ) else {
        panic!("expected find_path to route around upstairs wall from spawn to route[1]");
    };
    assert!(
        upstairs_detour.len() >= 3,
        "wall-blocked upstairs spawn->route[1] must detour around wall: {upstairs_detour:?}"
    );
    for segment in upstairs_detour.windows(2) {
        assert_eq!(
            walk_edge(
                &practice.ground,
                practice.contacts.as_deref(),
                &upstairs_agent,
                segment[0],
                segment[1][0],
                segment[1][2],
            ),
            EdgeQuery::Walkable(segment[1]),
            "upstairs detour segment not walkable: {segment:?}"
        );
    }

    for index in 0..route.len() {
        let from = route[(index + route.len() - 1) % route.len()];
        let to = route[index];
        let PathQuery::Found(path) = find_path(
            &practice.ground,
            practice.contacts.as_deref(),
            &upstairs_agent,
            from,
            to,
            &options,
        ) else {
            panic!("upstairs patrol leg {index} ({from:?} -> {to:?}) failed pathfinding");
        };
        for segment in path.windows(2) {
            assert_eq!(
                walk_edge(
                    &practice.ground,
                    practice.contacts.as_deref(),
                    &upstairs_agent,
                    segment[0],
                    segment[1][0],
                    segment[1][2],
                ),
                EdgeQuery::Walkable(segment[1]),
                "upstairs leg {index} segment not walkable: {segment:?}"
            );
        }
    }
    assert_eq!(
        find_path(
            &practice.ground,
            practice.contacts.as_deref(),
            &upstairs_agent,
            route[0],
            [route[0][0], route[0][1] + 25.0, route[0][2]],
            &options,
        ),
        PathQuery::NoPath
    );
    assert_eq!(
        find_path(
            &practice.ground,
            practice.contacts.as_deref(),
            &upstairs_agent,
            route[0],
            [65_000.0, 0.0, 65_000.0],
            &options,
        ),
        PathQuery::Unknown
    );

    // 2. King's Row (00D4.col) + optional additional maps in the prepared pack (005B, 0165, 0CD3).
    let map_catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let kings_row_guid: u64 = 0x0800_0000_0000_00d4;
    let kings_row_mode: u64 = 0x0230_0000_0000_0010; // Skirmish
    let kings_row = map_catalog
        .game_map(kings_row_guid, kings_row_mode, "Skirmish", false, &[6, 6])
        .expect("King's Row map entry");
    let kr_collision = assets.map_collision(&kings_row, true).unwrap();
    let kr_contacts = kr_collision.contacts.as_deref();
    let kr_agent = assets
        .movers
        .require_for_body(crate::mover_settings::SOLDIER_BODY)
        .unwrap()
        .nav_agent(MOVER_CATEGORY);

    let kr_spawns: Vec<[f64; 3]> = kings_row.spawns.iter().map(|s| s.position).collect();
    let SpawnQuery::Found(kr_valid_spawns) =
        snap_spawn_points(&kr_collision.ground, kr_contacts, &kr_agent, &kr_spawns, 4)
    else {
        panic!("expected walkable King's Row spawns");
    };
    let anchor = kr_valid_spawns[0];
    let radial = valid_spawns(
        &kr_collision.ground,
        kr_contacts,
        &kr_agent,
        &SpawnSearchRequest {
            origin: anchor,
            direction: [1.0, 0.0, 0.0],
            radius: 4.0,
            half_angle_rad: std::f64::consts::PI,
            minimum: 2,
            maximum: 12,
        },
    );
    let SpawnQuery::Found(radial_points) = radial else {
        panic!("expected valid radial spawn candidates around King's Row spawn {anchor:?}");
    };
    let goal = *radial_points
        .iter()
        .max_by(|a, b| {
            let da = (a[0] - anchor[0]).hypot(a[2] - anchor[2]);
            let db = (b[0] - anchor[0]).hypot(b[2] - anchor[2]);
            da.total_cmp(&db)
        })
        .unwrap();
    let PathQuery::Found(kr_path) = find_path(
        &kr_collision.ground,
        kr_contacts,
        &kr_agent,
        anchor,
        goal,
        &options,
    ) else {
        panic!("expected path on King's Row between {anchor:?} and {goal:?}");
    };
    assert!(kr_path.len() >= 2);
    for segment in kr_path.windows(2) {
        assert_eq!(
            walk_edge(
                &kr_collision.ground,
                kr_contacts,
                &kr_agent,
                segment[0],
                segment[1][0],
                segment[1][2],
            ),
            EdgeQuery::Walkable(segment[1])
        );
    }
    assert_eq!(
        find_path(
            &kr_collision.ground,
            kr_contacts,
            &kr_agent,
            anchor,
            [anchor[0], anchor[1] + 40.0, anchor[2]],
            &options,
        ),
        PathQuery::NoPath
    );

    // 3. Also verify any additional prepared maps present in the multi-map pack (Temple of Anubis 005B, Hanamura 0165, Kanezaka 0CD3).
    for (hex, guid, mode) in [
        (
            "005B.col",
            0x0800_0000_0000_005b_u64,
            0x0230_0000_0000_0010_u64,
        ),
        (
            "0165.col",
            0x0800_0000_0000_0165_u64,
            0x0230_0000_0000_0010_u64,
        ),
        (
            "0CD3.col",
            0x0800_0000_0000_0cd3_u64,
            0x0230_0000_0000_001e_u64,
        ),
    ] {
        if !runtime.join("collision").join(hex).is_file() {
            continue;
        }
        let ffa = mode == 0x0230_0000_0000_001e;
        let map = map_catalog
            .game_map(guid, mode, "Navigation Probe", ffa, &[6, 6])
            .expect(hex);
        let col = assets.map_collision(&map, true).unwrap();
        let raw_spawns: Vec<[f64; 3]> = map.spawns.iter().map(|s| s.position).collect();
        let SpawnQuery::Found(valid) = snap_spawn_points(
            &col.ground,
            col.contacts.as_deref(),
            &kr_agent,
            &raw_spawns,
            2,
        ) else {
            panic!("expected walkable spawns on {hex}");
        };
        let SpawnQuery::Found(cone) = valid_spawns(
            &col.ground,
            col.contacts.as_deref(),
            &kr_agent,
            &SpawnSearchRequest {
                origin: valid[0],
                direction: [1.0, 0.0, 0.0],
                radius: 3.5,
                half_angle_rad: std::f64::consts::PI,
                minimum: 1,
                maximum: 8,
            },
        ) else {
            panic!(
                "expected valid cone spawn around {hex} spawn {:?}",
                valid[0]
            );
        };
        assert!(matches!(
            find_path(
                &col.ground,
                col.contacts.as_deref(),
                &kr_agent,
                valid[0],
                cone[0],
                &options,
            ),
            PathQuery::Found(_)
        ));
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack"]
fn practice_range_stock_bots_drive_overhead_nameplates_through_death_and_respawn() {
    use std::time::Duration;

    use crate::script_snapshot_wire::View;

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    assert!(scene.movement_ready());

    let initial: Vec<(u32, usize)> = scene
        .enemy_projections()
        .unwrap()
        .map(|projection| {
            let projected = projection
                .encoder
                .project(projection.snapshot, View::Observer)
                .unwrap();
            assert!(
                projected.has_graph(0x0c18) && projected.has_graph(0x0d24),
                "bot {:08X} missing 0x0C18/0x0D24 nameplate",
                projection.snapshot.entity
            );
            (
                projection.snapshot.entity,
                projection.snapshot.diagnostics.len(),
            )
        })
        .collect();
    assert_eq!(initial.len(), 15);
    assert!(initial.iter().all(|&(_, diagnostics)| diagnostics == 0));

    let patrol = PatrolScript::load().unwrap();
    let mut tick = crate::game_clock::FIRST_TICK + 1;
    let mut now = Duration::from_secs(1);
    scene.step_bots(tick, &patrol).unwrap();
    {
        let (simulation, queries) = scene.bot_simulation();
        assert!(
            simulation
                .finish_tick(&queries, tick, now)
                .unwrap()
                .is_empty()
        );
    }

    // Project the corpse while the delayed death handler is still running.
    let target = initial[0].0;
    tick += 1;
    scene.simulation_mut().kill_bot_for_test(target, tick, now);
    let death_frame = tick;
    let mut saw_kill_feed_pulse = false;
    for _ in 0..10 {
        tick += 1;
        now += crate::game_clock::TICK_PERIOD;
        scene.step_bots(tick, &patrol).unwrap();
        let (simulation, queries) = scene.bot_simulation();
        assert!(
            simulation
                .finish_tick(&queries, tick, now)
                .unwrap()
                .is_empty()
        );
        assert!(simulation.is_bot_dead(target));
        let projection = scene
            .enemy_projections()
            .unwrap()
            .find(|projection| projection.snapshot.entity == target)
            .unwrap_or_else(|| {
                panic!(
                    "missing corpse projection at death + {}",
                    tick - death_frame
                )
            });
        if let Some(parent) = projection
            .snapshot
            .instances
            .values()
            .find(|instance| instance.graph == 0x0c18)
        {
            if parent.states.get(&8).is_some_and(|state| {
                state.active
                    && matches!(
                        state.kind,
                        crate::script_init::StateKind::ClientPulse { count: 1, .. }
                    )
            }) {
                assert_eq!(
                    parent.variables.get(&392).unwrap(),
                    &crate::script_wire::Value::Entity(0xa000_0100)
                );
                saw_kill_feed_pulse = true;
            }
        }
        projection
            .encoder
            .project(projection.snapshot, View::Observer)
            .unwrap_or_else(|error| {
                panic!(
                    "corpse projection at death + {}: {error}",
                    tick - death_frame
                )
            });
    }
    assert!(
        saw_kill_feed_pulse,
        "killed stock bot must activate 0x0C18 state 8 kill-feed pulser and killer #392"
    );

    now += Duration::from_secs(4);
    scene.step_bots(tick + 240, &patrol).unwrap();
    let replacements = {
        let (simulation, queries) = scene.bot_simulation();
        simulation.finish_tick(&queries, tick + 240, now).unwrap()
    };
    assert_eq!(replacements.len(), 1);
    let fresh_entity = replacements[0].created.entity;
    assert_ne!(fresh_entity, target);

    let fresh_projected = scene
        .enemy_projections()
        .unwrap()
        .find(|projection| projection.snapshot.entity == fresh_entity)
        .map(|projection| {
            projection
                .encoder
                .project(projection.snapshot, View::Observer)
                .unwrap()
        })
        .expect("respawned bot script projection");
    assert!(fresh_projected.has_graph(0x0c18));
    assert!(fresh_projected.has_graph(0x0d24));
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared external 104319 Practice Range runtime"]
fn prepared_practice_railings_block_player_mover() {
    use crate::{
        collision_cache::read_movement_cache, commands::Command, game_clock::TICK_PERIOD,
        game_heroes::SOLDIER,
    };

    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let scene = assets.prepare(GameMap::practice_range()).unwrap();

    let cache = read_movement_cache(BufReader::new(
        File::open(runtime.join("collision/0688.col")).unwrap(),
    ))
    .unwrap();
    let contacts = scene.contacts.as_ref().expect("Practice Range contacts");
    let breakable_shapes: Vec<_> = contacts
        .shapes()
        .iter()
        .enumerate()
        .filter_map(|(idx, shape)| {
            shape.breakable_placement()?;
            let placement = shape.placement()?;
            let p = cache.placements[placement];
            let bounds = shape.fat_bounds()?;
            Some((
                idx,
                placement,
                p.model,
                shape.geometry().mask(),
                p.translation,
                bounds,
            ))
        })
        .collect();
    assert!(
        breakable_shapes.len() >= 148,
        "expected Practice Range breakable railings in ContactWorld"
    );

    let soldier_body = scene.heroes.get(SOLDIER).unwrap().body;
    let settings = *scene.movers.require_for_body(soldier_body).unwrap();
    let category = mover_category(scene.map(), 0);
    let dt = TICK_PERIOD.as_secs_f64();

    // Walking straight into intact axis-aligned railing placement 10 must stop at the railing.
    let (_, _, _, _, tr, bounds) = breakable_shapes
        .iter()
        .find(|(_, placement, _, _, _, _)| *placement == 10)
        .copied()
        .expect("placement 10 railing");
    let cx = f64::from(bounds.low[0] + bounds.high[0]) * 0.5;
    let cz = f64::from(bounds.low[2] + bounds.high[2]) * 0.5;
    let floor_y = f64::from(tr[1]);
    let mut mover = Mover::new(
        settings,
        Arc::clone(contacts),
        [cx + 1.5, floor_y, cz],
        -16384,
        category,
    )
    .unwrap();
    mover.set_breakables(Arc::clone(&scene.breakables));
    for frame in 1..=60u32 {
        mover
            .step(
                scene.movement_index(),
                Command {
                    frame,
                    yaw: -16384,
                    pitch: 0,
                    forward: 127,
                    right: 0,
                    buttons: 0,
                    ..Command::default()
                },
                dt,
                |_, _| {},
            )
            .unwrap();
    }
    assert!(
        mover.pose().position[0] > cx + 0.35,
        "player mover walked through intact railing placement 10: pos={:?} cx={cx:.2}",
        mover.pose().position
    );

    // Every model 0 and model 2 railing placement must block a team-0 player capsule sweep.
    let mut swept_hits = 0usize;
    let mut swept_misses = 0usize;
    for &(_, placement, model, _, str_pos, sbounds) in &breakable_shapes {
        if model != 0 && model != 2 {
            continue;
        }
        let p = cache.placements[placement];
        let q = p.rotation;
        let lx = [
            1.0 - 2.0 * (q[1] * q[1] + q[2] * q[2]),
            2.0 * (q[0] * q[1] + q[2] * q[3]),
            2.0 * (q[0] * q[2] - q[1] * q[3]),
        ];
        let lz = [
            2.0 * (q[0] * q[2] + q[1] * q[3]),
            2.0 * (q[1] * q[2] - q[0] * q[3]),
            1.0 - 2.0 * (q[0] * q[0] + q[1] * q[1]),
        ];
        let center = [
            (sbounds.low[0] + sbounds.high[0]) * 0.5,
            str_pos[1],
            (sbounds.low[2] + sbounds.high[2]) * 0.5,
        ];
        let hit_axis = |axis: [f32; 3]| {
            contacts
                .scene_sweep_with_breakables(
                    crate::contact_gjk::sweep::MeshProbe {
                        points: &[[0.0, 0.5, 0.0], [0.0, 1.5, 0.0]],
                        radius: 0.5,
                        start: [
                            center[0] - axis[0] * 1.5,
                            center[1],
                            center[2] - axis[2] * 1.5,
                        ],
                        end: [
                            center[0] + axis[0] * 1.5,
                            center[1],
                            center[2] + axis[2] * 1.5,
                        ],
                        category,
                    },
                    Some(&scene.breakables),
                )
                .unwrap()
                .is_some()
        };
        if hit_axis(lx) || hit_axis(lz) {
            swept_hits += 1;
        } else {
            swept_misses += 1;
        }
    }
    assert!(
        matches!(swept_hits, 144 | 148),
        "unexpected model 0/2 railing count: {swept_hits}"
    );
    assert_eq!(
        swept_misses, 0,
        "all model 0/2 railings must block capsule sweep"
    );
}
