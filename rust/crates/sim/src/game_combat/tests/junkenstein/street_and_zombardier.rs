use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein scene and NPC graphs"]
fn normal_street_wave_keeps_the_zomnic_body_running_after_setup() {
    use crate::{
        game_content::{JUNKENSTEIN_MAP, JunkensteinCard, MapCatalog},
        game_instance::RETAIL_QUANTA,
        game_replication::BodyStep,
        match_scene::team_bit,
        scene_assets::SceneAssets,
        script_init::StateKind,
        script_player::OwnerBodySpawn,
        script_snapshot_wire::{SnapshotEncoder, View},
    };

    const DEFENDERS: [u32; 2] = [0xa000_0101, 0xa000_0102];
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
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
    let cassidy = scene.heroes().find_hero("Cassidy").unwrap();
    let mover = scene.player_spawn_mover(cassidy.body, 0).unwrap();
    let mut owner = scene
        .owner_body_runtime(
            cassidy,
            OwnerBodySpawn {
                slot: 0,
                controller: 0xa000_0100,
                entity: DEFENDERS[0],
                body_filter: team_bit(0).unwrap(),
                frame: 2700,
                pose: mover.pose(),
                eye_position: crate::game_combat::script_eye_position(cassidy.guid, &mover),
                skin: 0,
                quanta: RETAIL_QUANTA,
            },
        )
        .unwrap()
        .unwrap();
    let cassidy = cassidy.guid;
    let full_health = owner.vitals().unwrap().total();
    owner.take_health_update();
    let gate_position = scene.junkenstein_gate().unwrap().position;
    let gate_damage_before = scene.gate_snapshot().unwrap().variables.get(&8569).cloned();
    scene.bot_simulation().0.activate_combat();
    let mut first_active = None;
    let mut first_body = None;
    let mut checked_setup = false;
    let mut checked_contacts = false;
    let mut saw_dead = false;
    let mut moved_from_spawn = false;
    let mut spawn_position = None;
    let mut victims = Vec::new();
    let mut checked_hurt_state = false;
    let mut saw_authored_speed = false;
    for tick in 2700..=5800 {
        scene.step_encounter(tick, Some(cassidy));
        let (room, queries) = scene.bot_simulation();
        let position = first_body.and_then(|entity| state(room, entity).map(|s| s.bot.position));
        room.set_external_targets(position.map_or_else(Vec::new, |position| {
            DEFENDERS
                .into_iter()
                .map(|entity| crate::script_enemy::EnemyTarget {
                    hero: None,
                    filter_flags: None,
                    tags: Default::default(),
                    health: None,
                    velocity: None,
                    script_state: Default::default(),
                    entity,
                    team: 0,
                    pose: TargetPose {
                        feet: position,
                        height: 1.8,
                        radius: 0.35,
                        eye: 1.55,
                    },
                    alive: true,
                })
                .collect()
        }));
        // Movement consumes the pre-command modifier; script advancement below
        // refreshes the following frame's value (including authored randomness).
        let applied_scale = first_body
            .and_then(|entity| state(room, entity))
            .and_then(|state| state.enemy.as_ref())
            .map(|enemy| enemy.scripts.movement_speed_scale(tick));
        room.finish_tick(&queries, tick, Duration::from_millis(u64::from(tick) * 16))
            .unwrap();
        for hit in room.take_external_enemy_damage() {
            if Some(hit.source) == first_body {
                assert!(hit.amount > 0.0);
                if hit.target == DEFENDERS[0] {
                    assert!(
                        !owner
                            .receive_damage(
                                hit.amount,
                                Death {
                                    time: f64::from(tick) * 0.016,
                                    frame: tick,
                                    killer: hit.source,
                                },
                                &crate::script_init::HitTags::EMPTY
                            )
                            .killed
                    );
                }
                victims.push(hit.target);
            }
        }
        if victims.contains(&DEFENDERS[0]) {
            owner
                .advance(
                    Command {
                        frame: tick,
                        ..Default::default()
                    },
                    &mover,
                    BodyStep::UnposedTimer,
                )
                .unwrap_or_else(|err| panic!("Cassidy after taking damage at frame {tick}: {err}"));
            if !checked_hurt_state {
                let snapshot = owner.snapshot().unwrap();
                let encoder = owner.encoder();
                let projected = encoder.project(snapshot, View::Owner).unwrap();
                encoder.full(&projected).unwrap();
                checked_hurt_state = snapshot.instances.values().any(|instance| {
                    instance.graph == 0x0033
                        && instance.states.get(&22).is_some_and(|state| state.active)
                });
            }
        }
        let retired = room.take_retired_enemies();
        if first_body.is_some_and(|entity| retired.contains(&entity)) {
            assert!(checked_setup);
            assert!(checked_contacts);
            assert!(saw_dead);
            assert!(moved_from_spawn);
            assert!(saw_authored_speed);
            assert!(checked_hurt_state);
            assert_eq!(victims, DEFENDERS);
            assert!(owner.vitals().unwrap().total() < full_health);
            assert!(owner.take_health_update().is_some());
            assert_ne!(
                scene.gate_snapshot().unwrap().variables.get(&8569),
                gate_damage_before.as_ref(),
            );
            return;
        }
        let first = first_body.or_else(|| {
            room.states()
                .map(Result::unwrap)
                .find_map(|state| state.enemy.as_ref().map(|enemy| enemy.binding.body))
        });
        let Some(entity) = first else {
            continue;
        };
        first_body = Some(entity);
        let state = state(room, entity).expect("first wave body retires through the room");
        let initial_position = *spawn_position.get_or_insert(state.bot.position);
        moved_from_spawn |= norm(std::array::from_fn(|i| {
            state.bot.position[i] - initial_position[i]
        })) > 10.0;
        let enemy = state.enemy.as_ref().unwrap();
        assert!(enemy.fault.is_none(), "frame {tick}: {:?}", enemy.fault);
        let horizontal_speed = state.bot.velocity[0].hypot(state.bot.velocity[2]);
        if let Some(scale) = applied_scale {
            assert!(
                horizontal_speed <= 3.0 * scale + 0.02,
                "Zomnic speed {horizontal_speed}, applied scale {scale}"
            );
            saw_authored_speed |= horizontal_speed > 2.0;
        }

        if state.bot.dead {
            assert!(
                norm(std::array::from_fn(
                    |i| state.bot.position[i] - gate_position[i]
                )) < 3.0
            );
            saw_dead = true;
            assert!(state.respawn_at.is_none());
        }
        let body = enemy.scripts.body.snapshot().unwrap();
        if !checked_contacts {
            if let Some((&id, explosion)) = body.instances.iter().find(|(_, instance)| {
                instance.graph == 0x0c89
                    && instance.states.get(&17).is_some_and(|state| state.active)
            }) {
                let crate::script_wire::Value::Array(contacts) = &explosion.variables[&375] else {
                    panic!("expected the authored contact array")
                };
                assert!(contacts.starts_with(&DEFENDERS.map(crate::script_wire::Value::Entity)));
                let encoder = SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
                let projected = encoder.project(body, View::Observer).unwrap();
                assert!(projected.instance_states(id).unwrap().contains(&17));
                assert_eq!(
                    projected.instance_variables(id).unwrap().get(&375),
                    explosion.variables.get(&375)
                );
                encoder.full(&projected).unwrap();
                checked_contacts = true;
            }
        }
        if checked_setup {
            continue;
        }
        let Some(sender) = body.instances.values().find_map(|instance| {
            (instance.graph == 0x0cbc)
                .then(|| instance.states.get(&49))
                .flatten()
        }) else {
            continue;
        };
        assert!(sender.active);
        assert_eq!(sender.activation, 1);
        assert_eq!(
            sender.kind,
            StateKind::PersistentSend(0x0240_0000_0000_0744)
        );
        let initial_frame = *first_active.get_or_insert(tick);
        if tick - initial_frame == 250 {
            let controller = enemy.scripts.controller.snapshot().unwrap();
            let patrol = controller
                .instances
                .values()
                .find(|instance| instance.graph == 0x0c88)
                .expect("authored Zomnic behavior graph");
            assert_eq!(
                patrol.variables.get(&6947),
                Some(&crate::script_wire::Value::Array(vec![
                    crate::script_wire::Value::Asset(0x0d80_0000_0000_20b5)
                ]))
            );
            let candidate = &patrol.states[&0];
            assert!(candidate.active);
            assert_eq!(candidate.kind, StateKind::AiCandidate { selected: false });
            let encoder = SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
            encoder
                .full(&encoder.project(body, View::Observer).unwrap())
                .unwrap();
            checked_setup = true;
        }
    }
    panic!("the first street wave body did not complete its lifecycle");
}

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein NPC, graph and collision pack"]
fn authored_shock_tire_damages_the_gate_and_retires() {
    use crate::{
        game_content::{JUNKENSTEIN_MAP, JunkensteinCard, MapCatalog},
        npc_catalog::NpcCatalog,
        pve_encounter::navigation::SHOCK_TIRE,
        script_enemy::{EnemyGate, EnemySpawn},
        script_expr::to_float,
        script_init::{CreationKind, EntityCreation, PlayScript, Site},
        script_wire::Value,
        world::GAME_MODE_ENTITY,
    };
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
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
    scene.step_encounter(4200, None);
    let gate = scene.junkenstein_gate().unwrap();
    let gate = EnemyGate {
        entity: gate.entity,
        position: gate.position,
    };
    let mut position = gate.position;
    position[0] += 1.0;
    let previous = to_float(&scene.gate_snapshot().unwrap().variables[&8569]);
    let mode_variables = Arc::new(scene.encounter_snapshot().unwrap().variables.clone());
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let catalog = NpcCatalog::load(runtime.join("data/junkenstein/junkenstein-npcs.json")).unwrap();
    let request = EntityCreation {
        position,
        kind: CreationKind::Hero {
            hero: SHOCK_TIRE,
            team: 1,
            yaw: 0.0,
            flags: [Value::Bool(false), Value::Bool(false)],
            controller: Some(graphs.enemy_pair(SHOCK_TIRE).unwrap().controller),
            skin: None,
        },
    };
    let (room, _) = scene.bot_simulation();
    let body = room
        .create_enemy(EnemySpawn {
            graphs,
            codecs,
            definition: catalog.get(SHOCK_TIRE).unwrap(),
            request: &request,
            mode: card.mode,
            mode_variables,
            tick: 4200,
            walk: crate::game_bots::BotWalk::default(),
            gate: Some(gate),
        })
        .unwrap();
    assert!(room.queue_encounter_wave(
        Site {
            entity: GAME_MODE_ENTITY,
            instance: 1,
            graph: 0x0cba,
            node: Some(9)
        },
        body + 1,
        PlayScript {
            policy: 0,
            overrides: Vec::new(),
            graph: 0x0c95,
            source: GAME_MODE_ENTITY,
            parameters: vec![(
                0x0a40_0000_0000_03a1,
                Value::Array(vec![Value::Vector(position)])
            )],
            auto_retire: true,
        },
    ));
    let state = room.state_mut(body).unwrap().unwrap();
    let enemy = state.enemy.as_mut().unwrap();
    enemy
        .scripts
        .advance(&enemy.graphs, &enemy.binding, &mut state.vitals, 4201)
        .unwrap();
    let mut retired_at = None;
    for tick in 4202..=4600 {
        scene.step_encounter(tick, None);
        let (room, queries) = scene.bot_simulation();
        room.set_external_targets(Vec::new());
        room.finish_tick(&queries, tick, Duration::from_millis(u64::from(tick) * 16))
            .unwrap();
        if let Some(state) = room.state_mut(body).unwrap() {
            assert!(
                state.enemy.as_ref().unwrap().fault.is_none(),
                "tick {tick}: {:?}",
                state.enemy.as_ref().unwrap().fault
            );
        } else {
            retired_at = Some(tick);
            break;
        }
    }
    // The queued gate damage reaches its script on the next scene tick.
    scene.step_encounter(retired_at.expect("the tire retires after impact") + 1, None);
    assert!(
        scene
            .bot_simulation()
            .0
            .take_retired_enemies()
            .contains(&body)
    );
    assert!(to_float(&scene.gate_snapshot().unwrap().variables[&8569]) > previous);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein scene and NPC graphs"]
fn normal_zombardier_wave_fires_at_a_live_defender() {
    use crate::{
        game_content::{JUNKENSTEIN_MAP, JunkensteinCard, MapCatalog},
        scene_assets::SceneAssets,
        script_enemy::EnemyTarget,
        script_snapshot_wire::{SnapshotEncoder, View},
    };

    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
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
    let mut scene = SceneAssets::load(runtime)
        .unwrap()
        .prepare_junkenstein(map, card, 0)
        .unwrap();
    let defender = 0xa000_0101;
    let mut spawned = None;
    let mut in_flight = false;
    let mut saw_weapon_input = false;
    let mut checked_projection = false;
    let mut source_retired = false;
    scene.bot_simulation().0.set_external_targets(Vec::new());
    for tick in 2700..=7900 {
        scene.step_encounter(tick, Some(crate::game_heroes::CASSIDY));
        let (room, queries) = scene.bot_simulation();
        if spawned.is_none() {
            let bot = room
                .bodies()
                .unwrap()
                .find(|bot| bot.spawn.hero == ZOMBARDIER)
                .map(|bot| (bot.entity, bot.position));
            if let Some((body, position)) = bot {
                let [x, y, z] = position;
                spawned = Some((body, position));
                room.set_external_targets(vec![EnemyTarget {
                    hero: None,
                    filter_flags: None,
                    tags: Default::default(),
                    health: None,
                    velocity: None,
                    script_state: Default::default(),
                    entity: defender,
                    team: 0,
                    pose: TargetPose {
                        feet: [x, y, z + 10.0],
                        height: 1.8,
                        radius: 0.35,
                        eye: 1.55,
                    },
                    alive: true,
                }]);
            }
        }
        room.finish_tick(
            &queries,
            tick,
            Duration::from_millis(u64::from(tick - 2700) * 16),
        )
        .unwrap();
        let damage = room.take_external_enemy_damage();
        let Some((body, _)) = spawned else { continue };
        in_flight |= room
            .enemy_projectile_entities_ordered()
            .into_iter()
            .any(|handle| {
                room.world
                    .get::<crate::script_enemy::EnemyProjectile>(handle)
                    .is_some_and(|projectile| projectile.source == body)
            });
        source_retired |= room.take_retired_enemies().contains(&body);
        let enemy = state(room, body).and_then(|state| state.enemy.as_ref());
        if let Some(enemy) = enemy {
            assert!(enemy.fault.is_none(), "tick {tick}: {:?}", enemy.fault);
            saw_weapon_input |=
                enemy.scripts.body.command_buttons() & crate::commands::SECONDARY != 0;
            if in_flight && !checked_projection {
                let snapshot = enemy.scripts.body.snapshot().unwrap();
                let encoder = SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
                encoder
                    .full(&encoder.project(snapshot, View::Observer).unwrap())
                    .unwrap();
                checked_projection = true;
            }
        } else {
            assert!(
                source_retired,
                "source vanished without normal pair retirement"
            );
        }
        if let Some(hit) = damage
            .iter()
            .find(|hit| hit.source == body && hit.target == defender)
        {
            assert!(in_flight);
            assert!(saw_weapon_input);
            assert!(checked_projection);
            assert_eq!(hit.amount, 30.0);
            room.set_external_targets(Vec::new());
            room.finish_tick(
                &queries,
                tick + 1,
                Duration::from_millis(u64::from(tick + 1 - 2700) * 16),
            )
            .unwrap();
            // A launched grenade can outlive the source's eight-second
            // corpse grace. Input cleanup is observable only while bound.
            if let Some(enemy) = state(room, body).and_then(|state| state.enemy.as_ref()) {
                assert!(enemy.fault.is_none(), "{:?}", enemy.fault);
                assert_eq!(
                    enemy.scripts.body.command_buttons() & crate::commands::SECONDARY,
                    0
                );
            } else {
                assert!(source_retired);
            }
            return;
        }
    }
    panic!(
        "Zombardier did not hit the defender: spawned={spawned:?}, projectile launched={in_flight}"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein Boss graphs and codecs"]
fn authored_junkrat_fires_a_grenade_at_the_defender() {
    use crate::{
        game_content::{JUNKENSTEIN_MAP, JUNKENSTEIN_REVENGE, JunkensteinCard, MapCatalog},
        game_heroes::HeroCatalog,
        npc_catalog::encounter_definition,
        script_enemy::{EnemySpawn, EnemyTarget},
        script_init::{CreationKind, EntityCreation, PlayScript, Site},
        script_snapshot_wire::{SnapshotEncoder, View},
        script_wire::{Value, Variables},
    };
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let heroes = HeroCatalog::load(runtime.join("data/game_heroes_174.json")).unwrap();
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
    let mut scene = crate::scene_assets::SceneAssets::load(runtime)
        .unwrap()
        .prepare_junkenstein(map, card, 0)
        .unwrap();
    let definition = encounter_definition(None, &graphs, &heroes, JUNKRAT).unwrap();
    let request = EntityCreation {
        position: [74.0, 12.6, -99.0],
        kind: CreationKind::Hero {
            hero: JUNKRAT,
            team: 1,
            yaw: 180.0,
            flags: [Value::Bool(false), Value::Bool(false)],
            controller: Some(graphs.enemy_pair(JUNKRAT).unwrap().controller),
            skin: None,
        },
    };
    let (room, queries) = scene.bot_simulation();
    let body = room
        .create_enemy(EnemySpawn {
            graphs: Arc::clone(&graphs),
            codecs: Arc::clone(&codecs),
            definition: &definition,
            request: &request,
            mode: JUNKENSTEIN_REVENGE,
            mode_variables: Arc::new(Variables::from([
                (6751, Value::Asset(card.difficulty)),
                (8522, Value::Bool(true)),
                (8566, Value::Bool(true)),
                (9948, Value::Integer(0)),
            ])),
            tick: 4200,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap();
    let caller = Site {
        entity: crate::world::GAME_MODE_ENTITY,
        instance: 1,
        graph: 0x0cba,
        node: Some(9),
    };
    assert!(room.queue_encounter_wave(
        caller,
        body + 1,
        PlayScript {
            policy: 0,
            overrides: Vec::new(),
            graph: 0x0c95,
            source: caller.entity,
            parameters: vec![(
                0x0a40_0000_0000_03a1,
                Value::Array(vec![Value::Vector(request.position)])
            )],
            auto_retire: true,
        }
    ));
    let defender = 0xa000_0101;
    room.set_external_targets(vec![EnemyTarget {
        hero: None,
        filter_flags: None,
        tags: Default::default(),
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
    }]);
    let mut in_flight = false;
    for frame in 4201..=4650 {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
        assert!(room.take_boss_intro_starts().is_empty());
        in_flight |= !room.enemy_projectile_entities_ordered().is_empty();
        let enemy = state(room, body).unwrap().enemy.as_ref().unwrap();
        assert!(enemy.fault.is_none(), "frame {frame}: {:?}", enemy.fault);
        let hits = room.take_external_enemy_damage();
        if hits
            .iter()
            .any(|hit| hit.source == body && hit.target == defender)
        {
            assert!(in_flight);
            assert_eq!(
                hits.iter().map(|hit| hit.amount).collect::<Vec<_>>(),
                [10.0, 15.0]
            );
            let enemy = state(room, body).unwrap().enemy.as_ref().unwrap();
            let snapshot = enemy.scripts.body.snapshot().unwrap();
            let encoder = SnapshotEncoder::new(&graphs, &codecs);
            encoder
                .full(&encoder.project(snapshot, View::Observer).unwrap())
                .unwrap();
            return;
        }
    }
    panic!("Junkrat never hit the defender, projectile launched={in_flight}");
}
