use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein runtime"]
fn admitted_flashbang_hits_deliver_effects_to_all_boss_pairs() {
    use crate::{
        game_content::{JUNKENSTEIN_MAP, JunkensteinCard},
        game_heroes::HeroCatalog,
        npc_catalog::{NpcCatalog, encounter_definition},
        script_enemy::{EnemyGate, EnemySpawn},
        script_graph::GraphStore,
        script_init::{CreationKind, EntityCreation, Site},
        script_snapshot_wire::{SnapshotEncoder, View},
        script_wire::{Value, Variables},
    };
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let heroes = HeroCatalog::load(runtime.join("data/game_heroes_174.json")).unwrap();
    let npcs = NpcCatalog::load(runtime.join("data/junkenstein/junkenstein-npcs.json")).unwrap();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let card = JunkensteinCard::from_index(0x3c).unwrap();
    for (hero, exclusion) in [
        (REAPER, None),
        (ROADHOG, None),
        (SUMMONER, None),
        (JUNKRAT, None),
        (WITCH, None),
        (REAPER, Some(0x0d60_0000_0000_02cbu64)),
        (REAPER, Some(0x0d60_0000_0000_003au64)),
        (REAPER, Some(0x0d60_0000_0000_093du64)),
    ] {
        let graphs = if let Some(tag) = exclusion {
            // Declared immunity input, not a claim about an ordinary Boss's
            // native category/tag inventory. Keep all other loaded data.
            let mut declared: serde_json::Value =
                serde_json::from_reader(flate2::read::GzDecoder::new(
                    std::fs::File::open(runtime.join("data/game_graphs_174.json.gz")).unwrap(),
                ))
                .unwrap();
            let body = format!("0x{:016X}", graphs.enemy_pair(hero).unwrap().body);
            declared["junkenstein"]["entities"][&body]["target_tags"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!(format!("0x{tag:016X}")));
            Arc::new(GraphStore::from_json(&serde_json::to_vec(&declared).unwrap()).unwrap())
        } else {
            Arc::clone(&graphs)
        };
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
        let gate = scene.junkenstein_gate().map(|gate| EnemyGate {
            entity: gate.entity,
            position: gate.position,
        });
        let definition = encounter_definition(Some(&npcs), &graphs, &heroes, hero).unwrap();
        let request = EntityCreation {
            position: [74.0, 12.6, -99.0],
            kind: CreationKind::Hero {
                hero,
                team: 1,
                yaw: 180.0,
                flags: [Value::Bool(false), Value::Bool(false)],
                controller: Some(graphs.enemy_pair(hero).unwrap().controller),
                skin: None,
            },
        };
        let (room, queries) = scene.bot_simulation();
        let target = room
            .create_enemy(EnemySpawn {
                graphs: Arc::clone(&graphs),
                codecs: Arc::clone(&codecs),
                definition: &definition,
                request: &request,
                mode: card.mode,
                mode_variables: Arc::new(Variables::from([(6751, Value::Asset(card.difficulty))])),
                tick: 1000,
                walk: Default::default(),
                gate,
            })
            .unwrap_or_else(|error| panic!("Boss {hero:X}: {error}"));
        let before = state(room, target).unwrap().vitals.total();
        let owner = BodyId {
            entity: 0xa000_0101,
            generation: 1,
        };
        let caller = Site {
            entity: owner.entity,
            instance: 1,
            graph: 0x01e9,
            node: Some(7),
        };
        // Synthetic admitted physical hit, real collision and complete paired
        // NPC adapters. Separate E-input replay verifies the authored launch.
        let mut launch = flight_fixture(owner, 30.0);
        launch.stun = Stun::from_seconds(0.8);
        launch.hit_effect = Some(caller);
        launch.flight = ProjectileFlight::new(
            ProjectileBallistics {
                speed: 30.0,
                lifetime: 1.0,
                max_distance: None,
                sticks_on_impact: false,
                terrain_rebound: None,
                terrain_radius: 0.0,
                radius: 0.0,
                definition: Some(0x0400_0000_0000_037d),
                direct: Some(HitDefinition {
                    amount: 25.0,
                    tags: crate::game_hitscan::DamageTags::EMPTY,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                }),
                blast: None,
            },
            [74.0, 13.6, -100.0],
            [0.0, 0.0, 1.0],
            None,
        )
        .unwrap();
        let mut impacts = 0;
        for tick in 1000..=1120 {
            let (_, hits) = room
                .advance_projectiles(
                    &queries,
                    7,
                    owner,
                    if tick == 1000 {
                        vec![std::mem::replace(&mut launch, flight_fixture(owner, 30.0))]
                    } else {
                        vec![]
                    },
                    ShotContext {
                        team: 0,
                        quanta: 0,
                        tick,
                        now: Duration::from_millis(u64::from(tick) * 16),
                    },
                    |_| true,
                )
                .unwrap();
            if !hits.is_empty() {
                assert_eq!(
                    state(room, target).unwrap().bot.is_stunned(tick),
                    exclusion.is_none(),
                    "Boss {hero:X}, exclusion {exclusion:?}: damage must not bypass control immunity"
                );
            }
            impacts += hits.len();
            room.finish_tick(&queries, tick, Duration::from_millis(u64::from(tick) * 16))
                .unwrap();
            let actor = state(room, target).unwrap();
            let enemy = actor.enemy.as_ref().unwrap();
            assert!(
                enemy.fault.is_none(),
                "Boss {hero:X} at {tick}: {:?}",
                enemy.fault
            );
            if impacts != 0 {
                let snapshot = enemy.scripts.body.snapshot().unwrap();
                assert!(
                    snapshot.initialization_complete(),
                    "{:?}",
                    snapshot.diagnostics
                );
                assert!(
                    snapshot
                        .instances
                        .values()
                        .any(|instance| instance.graph == 0x224e),
                    "Boss {hero:X} missing hit effect at {tick}"
                );
                let encoder = SnapshotEncoder::new(&graphs, &codecs);
                encoder
                    .full(&encoder.project(snapshot, View::Observer).unwrap())
                    .unwrap();
            }
        }
        assert_eq!(
            impacts, 1,
            "Boss {hero:X}: admitted hit must resolve exactly once"
        );
        assert_eq!(state(room, target).unwrap().vitals.total(), before - 25.0);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein enemy graphs and codecs"]
fn authored_encounter_enemies_publish_their_observer_baselines() {
    use crate::{
        game_content::{JUNKENSTEIN_MAP, JUNKENSTEIN_REVENGE, JunkensteinCard, MapCatalog},
        game_heroes::HeroCatalog,
        npc_catalog::{NpcCatalog, encounter_definition},
        pve_encounter::navigation::SHOCK_TIRE,
        script_enemy::EnemySpawn,
        script_init::{CreationKind, EntityCreation, StateKind},
        script_snapshot_wire::{SnapshotEncoder, View},
        script_wire::{Value, Variables},
    };

    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let heroes = HeroCatalog::load(runtime.join("data/game_heroes_174.json")).unwrap();
    let npcs = NpcCatalog::load(runtime.join("data/junkenstein/junkenstein-npcs.json")).unwrap();
    let card = JunkensteinCard::from_index(0x3c).unwrap();
    let map = MapCatalog::load(runtime.join("data/game_maps_174.json"))
        .unwrap()
        .game_map(
            JUNKENSTEIN_MAP,
            card.mode,
            "Junkenstein's Revenge",
            false,
            &[4, 0],
        )
        .unwrap();
    let mut scene = SceneAssets::load(&runtime)
        .unwrap()
        .prepare_junkenstein(map, card, 0)
        .unwrap();
    let (room, _) = scene.bot_simulation();
    let mut witch_targets = [0; 2];
    let mut summoner = None;
    for hero in [
        0x02e0_0000_0000_0177,
        0x02e0_0000_0000_0065,
        SHOCK_TIRE,
        0x02e0_0000_0000_0004,
        0x02e0_0000_0000_0016,
    ] {
        let definition = encounter_definition(Some(&npcs), &graphs, &heroes, hero).unwrap();
        let request = EntityCreation {
            position: [74.0, 12.6, -99.0],
            kind: CreationKind::Hero {
                hero,
                team: 1,
                yaw: 180.0,
                flags: [Value::Bool(false), Value::Bool(false)],
                controller: Some(graphs.enemy_pair(hero).unwrap().controller),
                skin: None,
            },
        };
        let entity = room
            .create_enemy(EnemySpawn {
                graphs: graphs.clone(),
                codecs: codecs.clone(),
                definition: &definition,
                request: &request,
                mode: JUNKENSTEIN_REVENGE,
                mode_variables: Arc::new(Variables::from([(6751, Value::Asset(card.difficulty))])),
                tick: 4200,
                walk: crate::game_bots::BotWalk::default(),
                gate: None,
            })
            .unwrap_or_else(|error| panic!("hero {hero:#x}: {error}"));
        match hero {
            WITCH => witch_targets[0] = entity,
            JUNKRAT => witch_targets[1] = entity,
            _ => (),
        }
        assert_eq!(room.take_created().len(), 1);
        assert_eq!(room.encounter_possessor(entity), Some(entity + 1));
        let state = room.state_mut(entity).unwrap().unwrap();
        let enemy = state.enemy.as_mut().unwrap();
        let body = enemy.scripts.body.snapshot().unwrap();
        let controller = enemy.scripts.controller.snapshot().unwrap();
        let (snapshot, graph, raw, expected) = match hero {
            0x02e0_0000_0000_0177 => (controller, 0x0c87, 19, true),
            0x02e0_0000_0000_0065 => (body, 0x0232, 22, false),
            SHOCK_TIRE => {
                assert_eq!(enemy.scripts.ai_control_setting(), Some((20.0, true)));
                (body, 0x0234, 35, false)
            }
            0x02e0_0000_0000_0004 => (body, 0x0071, 10, false),
            0x02e0_0000_0000_0016 => (body, 0x1571, 47, false),
            _ => unreachable!(),
        };
        let instance = snapshot
            .instances
            .values()
            .find(|i| i.graph == graph)
            .unwrap();
        assert_eq!(
            instance.states[&raw].kind,
            StateKind::BooleanSwitch(expected)
        );

        let encoder = SnapshotEncoder::new(&graphs, &codecs);
        encoder
            .full(&encoder.project(body, View::Observer).unwrap())
            .unwrap();
        if matches!(hero, 0x02e0_0000_0000_0004 | 0x02e0_0000_0000_0016) {
            for tick in 4201..=4320 {
                enemy
                    .scripts
                    .advance(&enemy.graphs, &enemy.binding, &mut state.vitals, tick)
                    .unwrap_or_else(|error| panic!("hero {hero:#x} at tick {tick}: {error}"));
            }
        }
        if hero == SHOCK_TIRE {
            enemy
                .scripts
                .teardown(&enemy.graphs, &enemy.binding, &mut state.vitals)
                .unwrap();
            assert_eq!(enemy.scripts.ai_control_setting(), Some((5.0, false)));
        }
        if !matches!(hero, WITCH | JUNKRAT) {
            let handle = room
                .actors_index_mut()
                .by_wire
                .shift_remove(&entity)
                .unwrap();
            if hero == SUMMONER {
                summoner = Some((entity, handle));
            } else {
                assert!(room.world.despawn(handle));
            }
        }
    }
    let [witch, wounded] = witch_targets;
    let (room, queries) = scene.bot_simulation();
    let defender = 0xa000_0101;
    let hostile = crate::script_enemy::EnemyTarget {
        hero: None,
        filter_flags: None,
        tags: Default::default(),
        health: None,
        velocity: None,
        script_state: Default::default(),
        entity: defender,
        team: 0,
        pose: TargetPose {
            feet: [74.0, 12.6, -103.0],
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
        alive: true,
    };
    room.set_external_targets(vec![hostile.clone()]);
    room.state_mut(wounded).unwrap().unwrap().bot.position = [74.0, 12.6, -97.0];
    RoomSimulation::damage_bot(
        room.state_mut(wounded).unwrap().unwrap(),
        120.0,
        Death {
            time: 69.12,
            frame: 4320,
            killer: defender,
        },
        Duration::from_millis(69_120),
    )
    .unwrap();
    let damaged = state(room, wounded).unwrap().vitals.total();
    assert!(damaged > 0.0, "wounded fixture died from test damage");
    for frame in 4321..=4370 {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
        let recipient = state(room, wounded).unwrap();
        assert!(
            recipient.enemy.as_ref().unwrap().fault.is_none(),
            "recipient fault at {frame}, health {} from {damaged}: {:?}",
            recipient.vitals.total(),
            recipient.enemy.as_ref().unwrap().fault
        );
    }
    let check_targets = |room: &RoomSimulation, enemy, ally, slot| {
        let witch = state(room, witch).unwrap().enemy.as_ref().unwrap();
        assert!(witch.fault.is_none(), "{:?}", witch.fault);
        let controller = witch.scripts.controller.snapshot().unwrap();
        let control = controller
            .instances
            .values()
            .find(|instance| instance.graph == 0x0cd2)
            .unwrap();
        assert_eq!(control.variables.get(&2299), Some(&Value::Entity(enemy)));
        assert_eq!(control.variables.get(&7126), Some(&Value::Entity(ally)));
        if let Some(slot) = slot {
            let body = witch.scripts.body.snapshot().unwrap();
            assert_eq!(body.variables.get(&30), Some(&Value::Integer(slot)));
        }
    };
    let recipient = state(room, wounded).unwrap();
    assert!(
        recipient.enemy.as_ref().unwrap().fault.is_none(),
        "{:?}",
        recipient.enemy.as_ref().unwrap().fault
    );
    check_targets(room, defender, wounded, Some(1));
    let healed = recipient.vitals.total();
    assert!(healed > damaged, "staff healed {healed} from {damaged}");
    let (target, effect) = room
        .world
        .query::<&WitchStaffLinkComponent>()
        .iter(&room.world)
        .find(|link| link.source_wire == witch)
        .map(|link| (link.target_wire, link.instance))
        .expect("staff link");
    assert_eq!(target, wounded);
    let recipient = state(room, wounded).unwrap();
    let recipient_scripts = &recipient.enemy.as_ref().unwrap().scripts;
    let snapshot = recipient_scripts.body.snapshot().unwrap();
    assert_eq!(snapshot.instances[&effect].graph, 0x0079);
    assert_eq!(
        snapshot.instances[&effect].variables.get(&27),
        Some(&Value::Entity(witch))
    );
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    encoder
        .full(&encoder.project(snapshot, View::Observer).unwrap())
        .unwrap();
    assert!(
        room.take_scripted_health()
            .iter()
            .any(|update| update.entity == wounded)
    );
    room.state_mut(wounded).unwrap().unwrap().bot.position = [58.0, 12.6, -91.0];
    for frame in 4371..=4400 {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
    }
    let recipient = state(room, wounded).unwrap();
    assert!(
        recipient.enemy.as_ref().unwrap().fault.is_none(),
        "{:?}",
        recipient.enemy.as_ref().unwrap().fault
    );
    assert!(
        recipient.vitals.total() - healed <= 1.0,
        "staff kept healing outside range"
    );
    assert!(
        !recipient
            .enemy
            .as_ref()
            .unwrap()
            .scripts
            .body
            .snapshot()
            .unwrap()
            .instances
            .contains_key(&effect)
    );
    assert!(
        !room
            .take_external_enemy_damage()
            .iter()
            .any(|hit| hit.source == witch)
    );
    room.set_external_targets(Vec::new());
    let staff_start = state(room, witch).unwrap().bot.position;
    let ally_position = [74.0, 12.6, -80.0];
    assert!(
        norm(std::array::from_fn(
            |axis| ally_position[axis] - staff_start[axis]
        )) > 12.0
    );
    let ally = room.state_mut(wounded).unwrap().unwrap();
    ally.bot.position = ally_position;
    let before_pursuit_heal = ally.vitals.total();
    let staff_tick = (4401..=4700)
        .find(|&frame| {
            room.finish_tick(
                &queries,
                frame,
                Duration::from_millis(u64::from(frame) * 16),
            )
            .unwrap();
            state(room, wounded).unwrap().vitals.total() > before_pursuit_heal
        })
        .unwrap_or_else(|| {
            panic!(
                "Witch did not reach staff range from {staff_start:?}, stopped at {:?}",
                state(room, witch).unwrap().bot.position
            )
        });
    let caster = state(room, witch).unwrap();
    assert!(
        norm(std::array::from_fn(
            |axis| caster.bot.position[axis] - staff_start[axis]
        )) > 2.0
    );
    assert_eq!(caster.bot.movement(staff_tick).throttles, [0; 2]);
    room.state_mut(wounded).unwrap().unwrap().vitals.heal(120.0);
    room.state_mut(witch).unwrap().unwrap().bot.position = [74.0, 12.6, -99.0];
    room.set_external_targets(vec![hostile.clone()]);
    let pistol_tick = staff_tick + 80;
    for frame in staff_tick + 1..=pistol_tick {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
    }
    check_targets(room, defender, 0, Some(2));
    let pistol_damage = room
        .take_external_enemy_damage()
        .into_iter()
        .filter(|hit| hit.source == witch && hit.target == defender)
        .map(|hit| hit.amount)
        .collect::<Vec<_>>();
    assert!(!pistol_damage.is_empty(), "Witch did not hit the defender");
    assert!(
        pistol_damage.iter().all(|&amount| amount == 5.0),
        "{pistol_damage:?}"
    );
    let handle = room
        .actors_index_mut()
        .by_wire
        .shift_remove(&wounded)
        .unwrap();
    assert!(room.world.despawn(handle));
    let mut covered = hostile.clone();
    covered.pose.feet = [58.0, 12.6, -91.0];
    let [x, y, z] = state(room, witch).unwrap().bot.position;
    let origin = [x, y + eye_height(WITCH, false), z];
    assert!(
        crate::static_ray::norm(std::array::from_fn(|i| covered.pose.feet[i] - origin[i])) < 20.0
    );
    assert!(queries.visible_aim(origin, covered.pose).is_none());
    room.set_external_targets(vec![covered]);
    let cover_tick = pistol_tick + 60;
    for frame in pistol_tick + 1..=cover_tick {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
    }
    check_targets(room, defender, 0, Some(2));
    let caster = state(room, witch).unwrap().enemy.as_ref().unwrap();
    assert_eq!(
        caster.scripts.body.command_buttons() & crate::commands::FIRE,
        0
    );
    assert!(
        !room
            .take_external_enemy_damage()
            .iter()
            .any(|hit| hit.source == witch)
    );
    let pursuit_start = state(room, witch).unwrap().bot.position;
    let mut distant = hostile;
    distant.pose.feet = [74.0, 12.6, -74.0];
    assert!(
        norm(std::array::from_fn(
            |axis| distant.pose.feet[axis] - pursuit_start[axis]
        )) > 20.0
    );
    room.set_external_targets(vec![distant]);
    let mut hit_at = None;
    for frame in cover_tick + 1..=cover_tick + 360 {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
        if room
            .take_external_enemy_damage()
            .iter()
            .any(|hit| hit.source == witch && hit.target == defender)
        {
            hit_at = Some(frame);
            break;
        }
    }
    let caster = state(room, witch).unwrap();
    let hit_at = hit_at.unwrap_or_else(|| {
        panic!(
            "Witch did not reach pistol range from {pursuit_start:?}, stopped at {:?}: {:?}",
            caster.bot.position,
            caster.enemy.as_ref().unwrap().fault
        )
    });
    assert!(
        norm(std::array::from_fn(
            |axis| caster.bot.position[axis] - pursuit_start[axis]
        )) > 2.0
    );
    assert_eq!(caster.bot.movement(hit_at).throttles, [0; 2]);
    room.set_external_targets(Vec::new());
    room.finish_tick(
        &queries,
        hit_at + 1,
        Duration::from_millis(u64::from(hit_at + 1) * 16),
    )
    .unwrap();
    check_targets(room, 0, 0, None);

    let handle = room
        .actors_index_mut()
        .by_wire
        .shift_remove(&witch)
        .unwrap();
    assert!(room.world.despawn(handle));
    let (summoner, handle) = summoner.unwrap();
    room.actors_index_mut().by_wire.insert(summoner, handle);
    // This synthetic defender explicitly has a team filter and no catalog tags.
    let mut target = crate::script_enemy::EnemyTarget {
        hero: None,
        filter_flags: Some(0x0080_0001),
        tags: crate::script_init::TargetTagEffects::default()
            .snapshot(Some(&std::collections::BTreeSet::new())),
        health: None,
        velocity: None,
        script_state: Default::default(),
        entity: defender,
        team: 0,
        pose: TargetPose {
            feet: [74.0, 12.6, -89.0],
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
        alive: true,
    };
    room.set_external_targets(vec![target.clone()]);
    let mut orb_hit = None;
    for frame in hit_at + 2..=hit_at + 180 {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
        let enemy = state(room, summoner).unwrap().enemy.as_ref().unwrap();
        assert!(
            enemy.fault.is_none(),
            "Summoner orb at {frame}: {:?}",
            enemy.fault
        );
        if room
            .take_external_enemy_damage()
            .iter()
            .any(|hit| hit.source == summoner && hit.target == defender && hit.amount > 0.0)
        {
            orb_hit = Some(frame);
            break;
        }
    }
    let orb_hit = orb_hit.expect("Summoner orb hit");
    let check_summoner_targets =
        |room: &RoomSimulation, primary: Option<Value>, secondary: Option<Value>| {
            let scripts = &state(room, summoner)
                .unwrap()
                .enemy
                .as_ref()
                .unwrap()
                .scripts;
            let controller = scripts.controller.snapshot().unwrap();
            let control = controller
                .instances
                .values()
                .find(|instance| instance.graph == 0x185d)
                .unwrap();
            assert_eq!(control.variables.get(&8066), primary.as_ref());
            assert_eq!(control.variables.get(&11652), secondary.as_ref());
        };
    check_summoner_targets(room, None, Some(Value::Entity(defender)));
    target.pose.feet = [74.0, 12.6, -96.0];
    room.set_external_targets(vec![target.clone()]);
    let mut beam_ticks = 0;
    for frame in orb_hit + 1..=orb_hit + 80 {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
        let enemy = state(room, summoner).unwrap().enemy.as_ref().unwrap();
        assert!(
            enemy.fault.is_none(),
            "Summoner beam at {frame}: {:?}",
            enemy.fault
        );
        for hit in room
            .take_external_enemy_damage()
            .into_iter()
            .filter(|hit| hit.source == summoner && hit.target == defender)
        {
            beam_ticks += usize::from((hit.amount - 0.0512).abs() < 1e-6);
        }
    }
    assert!(
        beam_ticks > 20,
        "only {beam_ticks} normal beam damage ticks"
    );
    check_summoner_targets(
        room,
        Some(Value::Entity(defender)),
        Some(Value::Entity(defender)),
    );
    let scripts = &state(room, summoner)
        .unwrap()
        .enemy
        .as_ref()
        .unwrap()
        .scripts;
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    encoder
        .full(
            &encoder
                .project(scripts.body.snapshot().unwrap(), View::Observer)
                .unwrap(),
        )
        .unwrap();

    target.pose.feet = [58.0, 12.6, -91.0];
    room.set_external_targets(vec![target]);
    for frame in orb_hit + 81..=orb_hit + 100 {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
        let enemy = state(room, summoner).unwrap().enemy.as_ref().unwrap();
        assert!(
            enemy.fault.is_none(),
            "Summoner behind cover at {frame}: {:?}",
            enemy.fault
        );
        assert_eq!(
            enemy.scripts.body.command_buttons()
                & (crate::commands::FIRE | crate::commands::SECONDARY),
            0
        );
        assert!(
            room.take_external_enemy_damage()
                .iter()
                .all(|hit| hit.source != summoner)
        );
    }
    room.set_external_targets(Vec::new());
    room.finish_tick(
        &queries,
        orb_hit + 101,
        Duration::from_millis(u64::from(orb_hit + 101) * 16),
    )
    .unwrap();
    check_summoner_targets(room, Some(Value::Entity(0)), Some(Value::Entity(0)));
}
