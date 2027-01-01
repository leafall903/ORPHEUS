use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the separately prepared 104319 Junkenstein runtime"]
fn junkenstein_notifications_and_countdown_share_reliable_delivery() {
    use crate::game_content::{JUNKENSTEIN_MAP, JunkensteinCard};
    let _root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let card = JunkensteinCard::from_index(0x3c).unwrap();
    let map = maps
        .game_map(
            JUNKENSTEIN_MAP,
            card.mode,
            "Junkenstein's Revenge",
            false,
            &[4, 0],
        )
        .unwrap();
    let mut scene = assets.prepare_junkenstein(map, card, 0).unwrap();
    let hero = scene.heroes().find_hero("Cassidy").unwrap().guid;
    let mut world = WorldDelivery::new(OWNER);
    world.started = Some(FIRST_TICK);
    let bootstrap = world.mode.full(&crate::bits::BitWriter::new()).unwrap();
    assert!(world.mode.arrived(bootstrap.last));
    let mut countdowns = 0;
    let mut notifications = 0;
    let mut phases = 0;
    for tick in 2700..2724 {
        scene.step_encounter(tick, Some(hero));
        let before = world.countdown.clone();
        let phases_before = world.encounter_phases.clone();
        world.queue_encounter_presentation(&scene).unwrap();
        assert_eq!(world.ready().len(), 1);
        if phases_before != world.encounter_phases {
            phases += 1;
        } else if before != world.countdown {
            countdowns += 1;
        } else {
            notifications += 1;
            assert!(world.encounter_notifications.is_some());
        }
        let record = world.ready()[0].tracked();
        world.sent(&eligible(&world));
        world.queue_encounter_presentation(&scene).unwrap();
        assert!(world.ready().is_empty(), "wait for the in-flight chunk");
        if tick == 2700 {
            world.acknowledge(outcome(Arc::clone(&record), false), Duration::ZERO);
            assert!(Arc::ptr_eq(&record, &world.ready()[0].tracked()));
            world.sent(&eligible(&world));
        }
        world.acknowledge(outcome(record, true), Duration::ZERO);
        assert!(!world.mode.data_in_flight());
    }
    assert!(countdowns >= 9, "countdown must not starve: {countdowns}");
    assert!(
        notifications >= 9,
        "notifications must not starve: {notifications}"
    );
    // The first loop only covers hero readiness and its countdown. Advance
    // through the authored opening rather than injecting a HUD message.
    let mut battle_clock = None;
    for tick in 2724..=8000 {
        scene.step_encounter(tick, Some(hero));
        let before = world.encounter_phases.clone();
        world.queue_encounter_presentation(&scene).unwrap();
        if before != world.encounter_phases {
            phases += 1;
            assert!(
                scene
                    .encounter_phase_wire(&world.encounter_phases)
                    .unwrap()
                    .is_none()
            );
        }
        if tick == 7000 {
            battle_clock = world.countdown.as_ref().map(|frame| frame.value.clone());
        }
        assert!(world.ready().len() <= 1);
        if let Some(record) = world.ready().first().map(|record| record.tracked()) {
            world.sent(&eligible(&world));
            if before != world.encounter_phases {
                world.acknowledge(outcome(Arc::clone(&record), false), Duration::ZERO);
                assert!(Arc::ptr_eq(&record, &world.ready()[0].tracked()));
                world.sent(&eligible(&world));
            }
            world.acknowledge(outcome(record, true), Duration::ZERO);
        }
    }
    assert!(phases > 0, "authored HUD startup must reach the client");
    let clock = world.countdown.as_ref().unwrap();
    assert_ne!(
        battle_clock.as_ref(),
        Some(&clock.value),
        "battle clock updates must continue after the authored HUD announcement"
    );
    assert!(
        clock.states[2].is_some(),
        "battle clock chase must reach the client"
    );
    assert!(clock.states[..2].iter().all(Option::is_none));
    assert!(!world.encounter_phases.is_empty() && phases >= world.encounter_phases.len());
    // The final boss objective uses the second client-only announcement.
    // Keep projecting through that transition, not just the opening HUD.
    for tick in 8001..=43000 {
        scene.step_encounter(tick, Some(hero));
        world.queue_encounter_presentation(&scene).unwrap();
        if let Some(record) = world.ready().first().map(|record| record.tracked()) {
            world.sent(&eligible(&world));
            world.acknowledge(outcome(record, true), Duration::ZERO);
        }
    }
    world.clear();
    assert!(world.encounter_notifications.is_none());
    assert!(world.encounter_notification_turn);
    assert!(world.encounter_phases.is_empty());
}

#[test]
fn shared_first_command_anchor_respects_body_and_existing_input_history() {
    #[derive(serde::Deserialize)]
    struct Contract {
        room_frame: u32,
        cases: Vec<Case>,
    }
    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        body_frame: Option<u32>,
        prior: Option<u32>,
        offered: Vec<u32>,
        fresh: Vec<u32>,
    }
    let contract: Contract = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-first-command-anchor-v1.json"
    ))
    .unwrap();
    for case in contract.cases {
        let mut world = WorldDelivery::new(OWNER);
        world.started = Some(contract.room_frame);
        if let Some(frame) = case.prior {
            world.queue_commands(contract.room_frame, &[forward(frame)]);
            world.input.work.pop_front().unwrap();
            world.input.processed = Some(frame);
        }
        if let Some(frame) = case.body_frame {
            let id = avatar(1, 1);
            let body = body(id);
            let runtime = synthetic_owner(id.entity, frame, Arc::new(AtomicBool::new(false)));
            world.body = Some(body);
            world.body_script =
                Some(BodyScript::new(body, frame, world.input.processed, &runtime).unwrap());
        }
        for frame in case.offered {
            world.queue_commands(contract.room_frame, &[forward(frame)]);
        }
        let fresh: Vec<_> = world
            .input
            .work
            .iter()
            .map(|work| match work {
                InputWork::Command { command, .. } => command.frame,
                _ => panic!("unexpected input boundary for {}", case.name),
            })
            .collect();
        assert_eq!(fresh, case.fresh, "{}", case.name);
        assert_eq!(world.input.processed, case.prior);
        assert_eq!(world.input.admitted, fresh.last().copied().or(case.prior));
        if fresh.is_empty() && case.prior.is_none() {
            assert_eq!(world.command_ack(contract.room_frame), contract.room_frame);
        }
    }
}

#[test]
fn native_command_window_keeps_duplicates_and_future_input_unacknowledged() {
    let (fresh, boundary) = command_prefix(
        Some(1000),
        1000,
        &[
            forward(1000),
            forward(1001),
            forward(1096),
            forward(1097),
            forward(20_000),
        ],
    );
    assert_eq!(fresh, [forward(1001), forward(1096)]);
    assert_eq!(boundary, None);

    let (fresh, boundary) = command_prefix(None, 1000, &[forward(MAX_LEASE_FRAME + 1)]);
    assert!(fresh.is_empty());
    assert_eq!(boundary, Some(MAX_LEASE_FRAME + 1));
    let (fresh, boundary) = command_prefix(
        None,
        MAX_LEASE_FRAME - 2,
        &[forward(MAX_LEASE_FRAME - 1), forward(MAX_LEASE_FRAME + 1)],
    );
    assert_eq!(fresh, [forward(MAX_LEASE_FRAME - 1)]);
    assert_eq!(boundary, Some(MAX_LEASE_FRAME + 1));
}

#[test]
fn overlapping_bursts_enqueue_each_frame_once_and_do_not_ack_pending_work() {
    let mut world = WorldDelivery::new(0xa000_0100);
    world.started = Some(1000);
    let first: Vec<_> = (980..1012).map(forward).collect();
    let next: Vec<_> = (1000..1032).map(forward).collect();
    world.queue_commands(1000, &first);
    world.queue_commands(1000, &next);
    world.queue_commands(1000, &first);
    let frames: Vec<_> = world
        .input
        .work
        .iter()
        .map(|work| {
            let InputWork::Command {
                command,
                pending: None,
            } = work
            else {
                panic!("fresh command");
            };
            command.frame
        })
        .collect();
    assert_eq!(frames, (980..1032).collect::<Vec<_>>());
    assert_eq!(world.command_ack(1000), 979);
    world.clear();
    assert!(!world.has_input_work());
    assert_eq!(world.command_ack(1001), 979);
}

#[test]
fn pending_queue_closes_after_the_prefix_at_a_boundary_or_capacity() {
    let mut input = InputQueue::default();
    input.commands(
        MAX_LEASE_FRAME - 2,
        &[forward(MAX_LEASE_FRAME - 1), forward(MAX_LEASE_FRAME + 1)],
        None,
    );
    assert!(input.closing);
    assert_eq!(input.admitted, Some(MAX_LEASE_FRAME - 1));
    assert!(matches!(
        input.work.pop_front(),
        Some(InputWork::Command { .. })
    ));
    assert!(matches!(input.work.pop_front(), Some(InputWork::Leave)));

    let mut input = InputQueue::default();
    for frame in 1..=MAX_PENDING_INPUT as u32 + 2 {
        input.commands(frame, &[forward(frame)], None);
    }
    assert_eq!(input.work.len(), MAX_PENDING_INPUT + 1);
    assert_eq!(input.admitted, Some(MAX_PENDING_INPUT as u32));
    assert!(matches!(input.work.back(), Some(InputWork::Leave)));
    assert_eq!(input.processed, None);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack without bot VM graphs"]
fn queued_player_requests_ignore_invalid_input_but_propagate_replacement_failure() {
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    // Script support is independently optional in this developer preview.
    scene.owner_body_factory = None;
    let owner = 0xa000_0100;
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: owner,
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut world = WorldDelivery::new(owner);
    world.start(&scene, &viewer, FIRST_TICK).unwrap();
    world.created.insert(owner);
    world.present(&scene, FIRST_TICK).unwrap();
    for message in [
        Message {
            id: 0,
            fields: Fields::new(),
        },
        pick_hero(owner + 1, SOLDIER),
        pick_hero(owner, 0),
    ] {
        world.queue_game_message(FIRST_TICK, Duration::ZERO, message);
    }
    world.queue_skin(SOLDIER, FIRST_TICK, Duration::ZERO);
    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (4, false)
    );
    assert!(world.body.is_none());

    world.generation = u64::MAX;
    world.queue_game_message(FIRST_TICK, Duration::ZERO, pick_hero(owner, SOLDIER));
    let error = world
        .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
        .unwrap_err();
    assert_eq!(error.to_string(), "player body lifetime exhausted");
    assert!(world.body.is_none());
    world.generation = 0;
    world.queue_game_message(FIRST_TICK, Duration::ZERO, pick_hero(owner, SOLDIER));
    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (1, false)
    );
    let body = world.body.unwrap();
    assert!(world.body_script.is_none());

    let mut card = PlayerCard::default();
    card.skins.insert(
        SOLDIER,
        SkinTheme {
            guid: 1,
            ..SkinTheme::default()
        },
    );
    let viewer = PlayerAppearance {
        card: &card,
        ..viewer
    };
    world.queue_skin(0, FIRST_TICK, Duration::ZERO);
    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (1, false)
    );
    world.generation = u64::MAX;
    world.queue_skin(SOLDIER, FIRST_TICK, Duration::ZERO);
    let error = world
        .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
        .unwrap_err();
    assert_eq!(error.to_string(), "player body lifetime exhausted");
    assert_eq!(world.body.unwrap().id, body.id);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack without bot VM graphs"]
fn native_world_resumes_a_gap_before_switching_the_body_and_acknowledging_input() {
    use crate::game_instance::TeamMemberCounts;

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    let owner = 0xa000_0100;
    let viewer = PlayerAppearance {
        entity: owner,
        slot: 0,
        team: 0,
        card: &PlayerCard::default(),
    };
    let roster = TeamMemberCounts::from_teams(scene.map().free_for_all, [viewer.team]);
    scene.simulation_mut().set_team_member_counts(roster);
    scene
        .simulation_mut()
        .prepare_spatial_frame(FIRST_TICK)
        .unwrap();
    let mut world = WorldDelivery::new(owner);
    let first = FIRST_TICK + 1;
    world.queue_commands(FIRST_TICK, &[forward(first)]);
    assert!(!world.has_input_work());
    assert_eq!(world.command_ack(FIRST_TICK), FIRST_TICK);
    world.start(&scene, &viewer, FIRST_TICK).unwrap();
    world.queue_commands(FIRST_TICK, &[forward(first)]);
    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (1, false)
    );
    assert_eq!(world.command_ack(FIRST_TICK + 2), first);
    world.created.insert(owner);
    world.present(&scene, FIRST_TICK).unwrap();
    let hero = scene.heroes().get(SOLDIER).unwrap().clone();
    world
        .switch(
            &mut scene,
            &viewer,
            FIRST_TICK,
            RETAIL_QUANTA,
            owner | 1,
            (&hero, SkinTheme::default()),
        )
        .unwrap();
    assert!(world.body_script.is_some());
    let initial = scene
        .simulation()
        .player_body_by_owner(owner)
        .unwrap()
        .mover
        .pose();
    let actual = Command {
        yaw: initial.yaw,
        ..forward(first + 1)
    };
    let gap = Command {
        frame: actual.frame + 64,
        ..actual
    };
    let later = Command {
        frame: gap.frame + 1,
        ..actual
    };
    world.queue_commands(FIRST_TICK + 2, &[actual]);
    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (1, false)
    );
    world.queue_commands(FIRST_TICK + 2, &[actual, gap]);

    let next_hero = scene.heroes().find_hero("Zarya").unwrap().clone();
    let switch = pick_hero(owner, next_hero.guid);
    scene
        .simulation_mut()
        .prepare_spatial_frame(FIRST_TICK + 3)
        .unwrap();
    world.queue_game_message(FIRST_TICK + 3, Duration::ZERO, switch);
    world.queue_commands(FIRST_TICK + 3, &[gap, later]);

    for turn in 1..=4 {
        assert_eq!(
            world
                .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
                .unwrap(),
            (16, false)
        );
        assert_eq!(world.body.unwrap().id.entity, owner | 1);
        assert_eq!(
            scene
                .simulation()
                .player_body_by_owner(owner)
                .unwrap()
                .mover
                .pose()
                .frame,
            Some(actual.frame + turn * 16)
        );
        assert_eq!(
            world.command_ack(FIRST_TICK + 90),
            if turn == 4 { gap.frame } else { actual.frame }
        );
    }
    let mut synchronous = scene.player_spawn_mover(hero.body, viewer.team).unwrap();
    for command in [actual, gap] {
        synchronous
            .step(scene.movement_index(), command, 0.016, |_, _| {})
            .unwrap();
    }
    assert_eq!(
        scene
            .simulation()
            .player_body_by_owner(owner)
            .unwrap()
            .mover
            .pose(),
        synchronous.pose()
    );
    assert_ne!(synchronous.pose().position, initial.position);

    assert_eq!(
        world
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (2, false)
    );
    let replacement = world.body.unwrap();
    assert_eq!(replacement.id.entity, owner | 2);
    assert_eq!(replacement.hero, next_hero.guid);
    assert_eq!(world.body_script.as_ref().unwrap().id, replacement.id);
    assert!(
        scene
            .simulation()
            .player_body(replacement.id)
            .unwrap()
            .runtime
            .is_some()
    );
    assert_eq!(world.command_ack(FIRST_TICK + 90), later.frame);
    let mut synchronous = scene
        .player_spawn_mover(next_hero.body, viewer.team)
        .unwrap();
    synchronous
        .step(scene.movement_index(), later, 0.016, |_, _| {})
        .unwrap();
    assert_eq!(
        scene
            .simulation()
            .player_body_by_owner(owner)
            .unwrap()
            .mover
            .pose(),
        synchronous.pose()
    );

    world.queue_commands(FIRST_TICK + 3, &[forward(later.frame + 1)]);
    world.clear();
    assert!(!world.has_input_work());
    assert_eq!(world.command_ack(FIRST_TICK + 90), later.frame);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared, tagged 104319 Practice Range runtime"]
fn prepared_practice_catalog_exercises_transactional_owner_admission() {
    use crate::{game_combat::PlayerBodyEvent, game_instance::TeamMemberCounts};

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &PlayerCard::default(),
    };
    let roster = TeamMemberCounts::from_teams(scene.map().free_for_all, [viewer.team]);
    scene.simulation_mut().set_team_member_counts(roster);
    let mut world = WorldDelivery::new(OWNER);
    world.start(&scene, &viewer, FIRST_TICK).unwrap();
    world.created.insert(OWNER);
    world.present(&scene, FIRST_TICK).unwrap();
    let _ = world.controller.arrived(world.controller.latest_data());

    let mut heroes: Vec<_> = scene.heroes().heroes().cloned().collect();
    heroes.sort_unstable_by_key(|hero| (hero.guid != SOLDIER, hero.guid));
    let mut admitted = 0;
    for (index, hero) in heroes.iter().enumerate() {
        let tick = FIRST_TICK + 1 + u32::try_from(index).unwrap();
        scene.simulation_mut().prepare_spatial_frame(tick).unwrap();
        let prior = world.body.map(|body| body.id);
        let generation = world.generation;
        let controller = (
            world.controller.latest_data(),
            world.controller.command_frame(),
        );
        let queued = world.queued.len();
        world.queue_game_message(tick, Duration::ZERO, pick_hero(OWNER, hero.guid));
        assert_eq!(
            world
                .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
                .unwrap(),
            (1, false)
        );
        let current = world.body.map(|body| body.id);
        assert_eq!(
            scene
                .simulation()
                .player_body_by_owner(OWNER)
                .map(|state| state.id),
            current
        );
        assert_eq!(world.body_script.as_ref().map(|script| script.id), current);
        let events = scene.simulation_mut().take_player_events();
        if current == prior {
            assert_eq!(world.generation, generation);
            assert_eq!(
                (
                    world.controller.latest_data(),
                    world.controller.command_frame()
                ),
                controller
            );
            assert_eq!(world.queued.len(), queued);
            assert!(events.is_empty());
        } else {
            admitted += 1;
            let id = current.unwrap();
            assert_eq!(world.generation, generation + 1);
            assert_eq!(world.controller.latest_data(), controller.0 + 1);
            let actor = scene.simulation().player_body(id).unwrap();
            assert_eq!(actor.hero, hero.guid);
            assert!(
                actor
                    .runtime
                    .as_ref()
                    .unwrap()
                    .snapshot()
                    .unwrap()
                    .initialization_complete()
            );
            assert!(
                matches!(events.last(), Some(PlayerBodyEvent::Created { id: created, .. }) if *created == id)
            );
            if let Some(prior) = prior {
                assert!(
                    matches!(events.first(), Some(PlayerBodyEvent::Retired { id: retired, .. }) if *retired == prior)
                );
                assert!(scene.simulation().player_body(prior).is_none());
            }
            let _ = world.controller.arrived(world.controller.latest_data());
        }
    }
    eprintln!(
        "prepared Practice Range room admission: {admitted}/{}",
        heroes.len()
    );
    assert!(
        admitted > 1,
        "expected at least two catalog bodies to attach"
    );
}

#[test]
fn authored_facing_refreshes_after_each_pose_and_releases_after_failure() {
    let id = BodyId {
        entity: 71,
        generation: 1,
    };
    let failed = Arc::new(AtomicBool::new(false));
    let mut runtime = synthetic_owner(id.entity, 100, Arc::clone(&failed));
    let facing = Arc::clone(&runtime.authored_facing);
    *facing.lock().unwrap() = Some([16_384, 0]);
    let mut script = BodyScript::new(body(id), 100, None, &runtime).unwrap();
    let mut mover = empty_mover();
    mover.set_authored_facing(runtime.authored_facing());
    let rays = TriangleIndex::new(Vec::new()).unwrap();
    let mut frame = 100;
    let mut fields = Vec::new();
    let mut launches = Vec::new();
    let mut hitscan = Vec::new();
    let mut run = |frame_number| {
        let mut buffers = StepBuffers {
            frame: &mut frame,
            fields: &mut fields,
            launches: &mut launches,
            hitscan: &mut hitscan,
        };
        let mut result = Ok(());
        mover
            .step(
                &rays,
                Command {
                    frame: frame_number,
                    yaw: 1234,
                    pitch: -5678,
                    ..Command::default()
                },
                0.016,
                |mover, command| {
                    result = script.advance_step(
                        &mut runtime,
                        mover,
                        &mut buffers,
                        command,
                        BodyStep::Posed,
                        16_000,
                        None,
                        &[],
                    );
                },
            )
            .unwrap();
        ([mover.pose().yaw, mover.pose().pitch], result)
    };
    let (pose, result) = run(101);
    result.unwrap();
    assert_eq!(pose, [16_384, 0]);
    *facing.lock().unwrap() = Some([0, -16_384]);
    let (pose, result) = run(102);
    result.unwrap();
    assert_eq!(pose, [16_384, 0]);
    let (pose, result) = run(103);
    result.unwrap();
    assert_eq!(pose, [0, -16_384]);
    *facing.lock().unwrap() = None;
    let (pose, result) = run(104);
    result.unwrap();
    assert_eq!(pose, [0, -16_384]);
    let (pose, result) = run(105);
    result.unwrap();
    assert_eq!(pose, [1234, -5678]);
    *facing.lock().unwrap() = Some([-16_384, 0]);
    let (_, result) = run(106);
    result.unwrap();
    failed.store(true, Ordering::Relaxed);
    let (pose, result) = run(107);
    assert_eq!(pose, [-16_384, 0]);
    assert!(result.is_err());
    let (pose, result) = run(108);
    assert!(result.is_err());
    assert_eq!(pose, [1234, -5678]);
}

#[test]
fn queued_hitscan_settles_before_a_hero_or_skin_replacement() {
    use crate::{
        game_combat::ShotContext,
        game_heroes::HeroCatalog,
        game_hitscan::{DamageTags, HitDefinition},
    };

    #[derive(serde::Deserialize)]
    struct Contract {
        schema_version: u32,
        input: Input,
        expected: Expected,
    }
    #[derive(serde::Deserialize)]
    struct Input {
        heroes: [u64; 2],
        skin: u64,
        target_position: [f64; 3],
        target_health: f64,
        damage: f64,
        input_budgets: [usize; 2],
    }
    #[derive(serde::Deserialize)]
    struct Expected {
        target_health_after_shot: f64,
        generation_after_switch: u64,
    }

    let Contract {
        schema_version,
        input,
        expected,
    } = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-hitscan-before-switch-v1.json"
    ))
    .unwrap();
    assert_eq!(schema_version, 1);
    let [first, second] = input.heroes;
    let heroes = serde_json::json!({
        format!("0x{first:016X}"): {
            "name": "Fixture shooter", "class": "Damage", "body": "0x0400000000000001",
        },
        format!("0x{second:016X}"): {
            "name": "Fixture replacement", "class": "Damage", "body": "0x0400000000000001",
        },
    })
    .to_string();
    let skin = SkinTheme {
        guid: input.skin,
        ..SkinTheme::default()
    };
    let mut card = PlayerCard::default();
    card.skins.insert(first, skin);
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };
    let target_owner = OWNER + 0x100;
    let target = BodyId {
        entity: target_owner | 1,
        generation: 1,
    };
    let frame = FIRST_TICK + 1;

    for budget in input.input_budgets {
        for change_skin in [false, true] {
            let mut scene = PreparedScene::fixture_for_owner_admission(
                HeroCatalog::from_json(&heroes).unwrap(),
            );
            let damage = input.damage;
            scene.owner_body_factory = Some(Arc::new(move |_, spawn, _| {
                let mut runtime = synthetic_owner(spawn.entity, spawn.frame, Arc::default());
                runtime.queued_hitscan = Some(PosedHitscan {
                    source: spawn.entity,
                    origin: [0.0, 1.0, 0.0],
                    direction: [1.0, 0.0, 0.0],
                    command: Command::default(),
                    shot_frame: 0,
                    reach: 20.0,
                    hit: HitDefinition {
                        tags: DamageTags::EMPTY,
                        amount: damage,
                        loadout: None,
                        critical: 1.0,
                        falloff: None,
                    },
                    knockback: None,
                });
                Ok(Some(Box::new(runtime)))
            }));
            scene
                .simulation_mut()
                .spawn_player_body(fixture_player_state(
                    target,
                    target_owner,
                    1,
                    1,
                    input.target_position,
                    input.target_health,
                    false,
                ))
                .unwrap();

            let mut world = WorldDelivery::new(OWNER);
            world.started = Some(FIRST_TICK);
            world.created.insert(OWNER);
            world.input.processed = Some(FIRST_TICK);
            world
                .controller
                .full_owner(FIRST_TICK, |_| Ok(crate::bits::BitWriter::new()))
                .unwrap();
            let hero = scene.heroes().get(first).unwrap().clone();
            world
                .switch(
                    &mut scene,
                    &viewer,
                    FIRST_TICK,
                    RETAIL_QUANTA,
                    OWNER | 1,
                    (&hero, SkinTheme::default()),
                )
                .unwrap();
            let shot_body = world.active_body_id().unwrap();

            world.queue_commands(
                frame,
                &[Command {
                    frame,
                    buttons: crate::commands::FIRE,
                    ..Command::default()
                }],
            );
            if change_skin {
                world.queue_skin(first, frame, Duration::ZERO);
            } else {
                world.queue_game_message(frame, Duration::ZERO, pick_hero(OWNER, second));
            }
            assert_eq!(
                world
                    .advance_input(&mut scene, &viewer, RETAIL_QUANTA, budget)
                    .unwrap(),
                (1, false)
            );
            assert_eq!(world.command_ack(frame), frame);
            assert_eq!(world.active_body_id(), Some(shot_body));
            let shots = world.take_hitscan(scene.simulation_mut());
            let [(shot, _)] = shots.as_slice() else {
                panic!("expected exactly one pending shot from the old player body");
            };
            assert_eq!((shot.source, shot.shot_frame), (shot_body.entity, frame));
            let (simulation, queries) = scene.bot_simulation();
            let hit = simulation
                .hitscan(
                    &queries,
                    shot.clone(),
                    ShotContext {
                        team: viewer.team,
                        quanta: RETAIL_QUANTA,
                        tick: frame,
                        now: Duration::ZERO,
                    },
                    |entity| entity == target.entity,
                )
                .unwrap()
                .unwrap();
            assert_eq!(hit.damage.target_facts.target, target.entity);

            assert_eq!(
                world
                    .advance_input(&mut scene, &viewer, RETAIL_QUANTA, budget)
                    .unwrap(),
                (1, false)
            );
            assert!(!world.has_input_work());
            let replacement = world.body.unwrap();
            let (expected_hero, expected_skin) = if change_skin {
                (first, skin)
            } else {
                (second, SkinTheme::default())
            };
            assert_eq!(
                (replacement.hero, replacement.skin),
                (expected_hero, expected_skin)
            );
            assert_eq!(replacement.id.generation, expected.generation_after_switch);
            assert!(scene.simulation().player_body(shot_body).is_none());
            assert!(world.take_hitscan(scene.simulation_mut()).is_empty());
            assert_eq!(
                scene
                    .simulation()
                    .player_body(target)
                    .unwrap()
                    .runtime
                    .as_ref()
                    .unwrap()
                    .vitals()
                    .unwrap()
                    .total(),
                expected.target_health_after_shot
            );
        }
    }
}

#[test]
fn successful_hitscan_survives_owner_vm_fault_before_body_replacement() {
    use crate::{
        game_combat::ShotContext,
        game_heroes::HeroCatalog,
        game_hitscan::{DamageTags, HitDefinition},
    };

    #[derive(serde::Deserialize)]
    struct Contract {
        schema_version: u32,
        input: Input,
        expected: Expected,
    }
    #[derive(serde::Deserialize)]
    struct Input {
        heroes: [u64; 2],
        target_position: [f64; 3],
        target_health: f64,
        shot_damage: f64,
        input_budgets: [usize; 2],
    }
    #[derive(serde::Deserialize)]
    struct Expected {
        hits: usize,
        target_health_after_shot: f64,
        replacement_generation: u64,
    }

    let Contract {
        schema_version,
        input,
        expected,
    } = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-script-fault-hitscan-v1.json"
    ))
    .unwrap();
    assert_eq!(schema_version, 1);
    let [first, next] = input.heroes;
    let heroes = serde_json::json!({
        format!("0x{first:016X}"): {
            "name": "Fixture shooter", "class": "Damage", "body": "0x0400000000000001",
        },
        format!("0x{next:016X}"): {
            "name": "Fixture replacement", "class": "Damage", "body": "0x0400000000000001",
        },
    })
    .to_string();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &PlayerCard::default(),
    };
    let target_owner = OWNER + 0x100;
    let target = BodyId {
        entity: target_owner | 1,
        generation: 1,
    };
    let shot_frame = FIRST_TICK + 1;
    let fault_frame = shot_frame + 1;
    let context = ShotContext {
        team: viewer.team,
        quanta: RETAIL_QUANTA,
        tick: fault_frame,
        now: Duration::ZERO,
    };

    for budget in input.input_budgets {
        let mut scene =
            PreparedScene::fixture_for_owner_admission(HeroCatalog::from_json(&heroes).unwrap());
        let amount = input.shot_damage;
        scene.owner_body_factory = Some(Arc::new(move |hero, spawn, _| {
            let mut runtime = synthetic_owner(spawn.entity, spawn.frame, Arc::default());
            if hero.guid == first {
                let shot = PosedHitscan {
                    source: spawn.entity,
                    origin: [0.0, 1.0, 0.0],
                    direction: [1.0, 0.0, 0.0],
                    command: Command::default(),
                    shot_frame: 0,
                    reach: 20.0,
                    hit: HitDefinition {
                        tags: DamageTags::EMPTY,
                        amount,
                        loadout: None,
                        critical: 1.0,
                        falloff: None,
                    },
                    knockback: None,
                };
                runtime.queued_hitscan = Some(shot.clone());
                runtime.hitscan_fault = Some((fault_frame, shot));
            }
            Ok(Some(Box::new(runtime)))
        }));
        scene
            .simulation_mut()
            .spawn_player_body(fixture_player_state(
                target,
                target_owner,
                1,
                1,
                input.target_position,
                input.target_health,
                false,
            ))
            .unwrap();

        let mut world = WorldDelivery::new(OWNER);
        world.started = Some(FIRST_TICK);
        world.created.insert(OWNER);
        world.input.processed = Some(FIRST_TICK);
        world
            .controller
            .full_owner(FIRST_TICK, |_| Ok(crate::bits::BitWriter::new()))
            .unwrap();
        let hero = scene.heroes().get(first).unwrap().clone();
        world
            .switch(
                &mut scene,
                &viewer,
                FIRST_TICK,
                RETAIL_QUANTA,
                OWNER | 1,
                (&hero, SkinTheme::default()),
            )
            .unwrap();
        let shooter = world.active_body_id().unwrap();

        world.queue_commands(
            fault_frame,
            &[shot_frame, fault_frame].map(|frame| Command {
                frame,
                buttons: crate::commands::FIRE,
                ..Command::default()
            }),
        );
        world.queue_game_message(fault_frame, Duration::ZERO, pick_hero(OWNER, next));

        let mut settled = 0;
        for _ in 0..3 {
            if !world.has_input_work() {
                break;
            }
            let (used, leave) = world
                .advance_input(&mut scene, &viewer, RETAIL_QUANTA, budget)
                .unwrap();
            assert!((1..=budget).contains(&used));
            assert!(!leave);
            for (shot, _) in world.take_hitscan(scene.simulation_mut()) {
                assert_eq!(world.active_body_id(), Some(shooter));
                assert_eq!((shot.source, shot.shot_frame), (shooter.entity, shot_frame));
                let (simulation, queries) = scene.bot_simulation();
                let hit = simulation
                    .hitscan(&queries, shot, context, |entity| entity == target.entity)
                    .unwrap()
                    .unwrap();
                assert_eq!(hit.damage.target_facts.target, target.entity);
                settled += 1;
            }
        }
        assert_eq!(settled, expected.hits, "budget {budget}");
        assert_eq!(world.command_ack(fault_frame), fault_frame);
        let fault = world.owner_script_fault.as_ref().unwrap();
        assert_eq!((fault.id, fault.frame), (shooter, fault_frame));
        assert_eq!(fault.step, Some(BodyStep::Posed));
        assert!(!world.has_input_work());
        let replacement = world.body.unwrap();
        assert_eq!(replacement.hero, next);
        assert_eq!(replacement.id.generation, expected.replacement_generation);
        assert!(scene.simulation().player_body(shooter).is_none());
        assert!(world.take_hitscan(scene.simulation_mut()).is_empty());
        assert_eq!(
            scene
                .simulation()
                .player_body(target)
                .unwrap()
                .vitals()
                .unwrap()
                .total(),
            expected.target_health_after_shot
        );
    }
}
