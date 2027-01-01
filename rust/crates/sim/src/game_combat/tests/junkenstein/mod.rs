use super::*;
use crate::pve_encounter::navigation::{JUNKRAT, REAPER, ROADHOG, SUMMONER, WITCH, ZOMBARDIER};

pub(super) fn normal_common_enemy_death_updates_authored_team_score() {
    use crate::{
        game_clock::FIRST_TICK,
        game_content::{JUNKENSTEIN_MAP, JunkensteinCard, MapCatalog},
        game_heroes::CASSIDY,
        script_enemy::EnemyTarget,
        world::GAME_MODE_ENTITY,
    };
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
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
    let mut scene = assets.prepare_junkenstein(map, card, 0).unwrap();
    let defender = EnemyTarget {
        hero: Some(CASSIDY),
        filter_flags: None,
        tags: Default::default(),
        health: None,
        velocity: None,
        script_state: Default::default(),
        entity: 0xa000_0101,
        team: 0,
        pose: TargetPose {
            feet: [87.013671875, 12.65625, -64.34765625],
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
        alive: true,
    };
    scene.set_junkenstein_defenders(Arc::from([defender.entity]));
    let (initial_projection, _) = scene.encounter_notification_delta(None).unwrap().unwrap();
    let mut score_messages = Vec::new();
    let mut live_score_verified = false;
    let mut killed_at = None;
    let mut first_seen = None;
    let mut before = 0.0;
    for tick in FIRST_TICK..FIRST_TICK + 16000 {
        scene.step_encounter(tick, Some(CASSIDY));
        let snapshot = scene.encounter_snapshot().unwrap();
        let score = snapshot
            .resolved_bindings
            .get(&(0, 2499))
            .or_else(|| snapshot.variables.get(&2499))
            .map(crate::script_expr::to_float)
            .unwrap_or(0.0);
        if let Some(killed_at) = killed_at {
            if tick > killed_at + 200 {
                assert_eq!(
                    score_messages,
                    [crate::script_wire::Variables::from([(
                        0x39e,
                        crate::script_wire::Value::Float(10.0)
                    )])]
                );
                assert_eq!(before, 0.0);
                assert_eq!(
                    score, 12.0,
                    "authored 10-point Zomnic and Normal 1.2 multiplier"
                );
                if !live_score_verified {
                    let (projected, payload) = scene
                        .encounter_notification_delta(Some(&initial_projection))
                        .unwrap()
                        .unwrap();
                    assert_eq!(
                        projected.entity_variables().get(&2499),
                        Some(&crate::script_wire::Value::Float(12.0))
                    );
                    assert_eq!(projected.entity(), GAME_MODE_ENTITY);
                    assert!(payload.bit_len() > 0);
                    live_score_verified = true;
                }
                if let Some(result) = scene.encounter_match_result() {
                    if scene.encounter_post_match_wire().unwrap().is_some() {
                        assert_eq!(result.fields[7], Some(crate::world::ComponentValue::I32(1)));
                        assert_eq!(
                            snapshot
                                .variables
                                .get(&8525)
                                .map(crate::script_expr::to_float),
                            Some(0.0)
                        );
                        assert!(scene.encounter_result_wire().unwrap().is_some());
                        let (projected, _) =
                            scene.encounter_notification_delta(None).unwrap().unwrap();
                        assert_eq!(
                            projected.entity_variables().get(&2499),
                            Some(&crate::script_wire::Value::Float(12.0))
                        );
                        return;
                    }
                }
            }
        } else {
            before = score;
        }
        let (room, queries) = scene.bot_simulation();
        room.activate_combat();
        room.set_external_targets(vec![defender.clone()]);
        if killed_at.is_none() {
            let common = room
                .states()
                .map(Result::unwrap)
                .find(|state| !state.bot.dead && state.bot.spawn.hero == 0x02e0_0000_0000_0175)
                .map(|state| state.bot.entity);
            if let Some(entity) = common {
                if tick > *first_seen.get_or_insert(tick) + 20 {
                    let now = Duration::from_millis(u64::from(tick - FIRST_TICK) * 16);
                    RoomSimulation::damage_bot(
                        room.state_mut(entity).unwrap().unwrap(),
                        10000.0,
                        Death {
                            time: now.as_secs_f64(),
                            frame: tick,
                            killer: defender.entity,
                        },
                        now,
                    );
                    killed_at = Some(tick);
                }
            }
        }
        room.finish_tick(
            &queries,
            tick,
            Duration::from_millis(u64::from(tick - FIRST_TICK) * 16),
        )
        .unwrap();
        // Keep the declared defender invulnerable while real enemy attacks destroy the gate.
        room.take_external_enemy_damage();
        for message in &room.events().scene_messages {
            if message.message == 0x0240_0000_0000_06a4 {
                assert_eq!(message.target, GAME_MODE_ENTITY);
                score_messages.push(message.parameters.clone());
            }
        }
        for state in room.states().map(Result::unwrap) {
            if let Some(enemy) = &state.enemy {
                assert!(
                    enemy.fault.is_none(),
                    "enemy score input fault: {:?}",
                    enemy.fault
                );
            }
        }
    }
    panic!("score fixture did not retain its earned score through enemy victory");
}

pub(super) fn normal_encounter_first_reaper_finishes_intro_and_pursues_live_defender() {
    use crate::{
        game_clock::FIRST_TICK,
        game_content::{JUNKENSTEIN_MAP, JunkensteinCard, MapCatalog},
        game_heroes::CASSIDY,
        game_projectiles::{OwnerProjectiles, ProjectileLeases},
        game_replication::BodyStep,
        script_enemy::EnemyTarget,
        script_player::OwnerBodySpawn,
    };
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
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
    let mut scene = assets.prepare_junkenstein(map, card, 0).unwrap();
    let cassidy = scene.heroes().get(CASSIDY).unwrap().clone();
    let mut mover = scene.player_spawn_mover(cassidy.body, 0).unwrap();
    let mut owner = scene
        .owner_body_runtime(
            &cassidy,
            OwnerBodySpawn {
                slot: 0,
                controller: 0xa000_0100,
                entity: 0xa000_0101,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                frame: FIRST_TICK,
                pose: mover.pose(),
                eye_position: crate::game_combat::script_eye_position(cassidy.guid, &mover),
                skin: 0,
                quanta: RETAIL_QUANTA,
            },
        )
        .unwrap()
        .unwrap();
    let mut projectile_owner = OwnerProjectiles::new(
        0xa000_0101,
        ProjectileLeases::new(0, FIRST_TICK, [0x0400_0000_0000_037d]).unwrap(),
    );
    let owner_id = BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    let mut defender = EnemyTarget {
        hero: None,
        filter_flags: None,
        tags: Default::default(),
        health: None,
        velocity: None,
        script_state: Default::default(),
        entity: 0xa000_0101,
        team: 0,
        pose: TargetPose {
            feet: mover.pose().position,
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
        alive: true,
    };
    scene.set_junkenstein_defenders(Arc::from([defender.entity]));
    let mut reaper = None;
    let mut first_pose = None;
    let mut moved = false;
    let mut inflicted = 0.0;
    let mut controlled: Option<(u32, [f64; 3])> = None;
    let mut press_at = None;
    let mut last_reaper_pose = None;
    let mut impacts = 0;
    let mut launches = 0;
    let mut e_target_health = None;
    let mut sidestep_ticks: u32 = 0;

    for tick in FIRST_TICK..FIRST_TICK + 12500 {
        let delta = last_reaper_pose
            .map(|position: [f64; 3]| {
                [
                    position[0] - defender.pose.feet[0],
                    position[1] + 1.0 - defender.pose.feet[1] - 1.55,
                    position[2] - defender.pose.feet[2],
                ]
            })
            .unwrap_or([0.0, 0.0, 1.0]);
        let command = crate::commands::Command {
            frame: tick,
            yaw: (delta[0].atan2(delta[2]) / std::f64::consts::TAU * 65536.0).round() as i32,
            pitch: ((-delta[1]).atan2(delta[0].hypot(delta[2])) / std::f64::consts::TAU * 65536.0)
                .round() as i32,
            buttons: if press_at == Some(tick) { 16 } else { 0 },
            forward: if inflicted > 0.0 && press_at.is_none() {
                127
            } else {
                0
            },
            right: if inflicted > 0.0 && press_at.is_none() && sidestep_ticks > 0 {
                127
            } else {
                0
            },
            ..Default::default()
        };
        if tick > FIRST_TICK {
            mover
                .step(scene.movement_index(), command, 0.016, |mover, command| {
                    owner.advance(command, mover, BodyStep::Posed).unwrap();
                    for (frame, change, server_only) in owner.take_velocity_changes() {
                        mover.queue_script_velocity_change(frame, change, server_only);
                    }
                    mover.track_modifiers(command.frame, owner.movement_modifiers().unwrap());
                })
                .unwrap();
            let prev_feet = defender.pose.feet;
            defender.pose.feet = mover.pose().position;
            if inflicted > 0.0 && press_at.is_none() {
                let step_dist = (defender.pose.feet[0] - prev_feet[0])
                    .hypot(defender.pose.feet[2] - prev_feet[2]);
                if sidestep_ticks > 0 {
                    sidestep_ticks -= 1;
                } else if step_dist < 0.02 {
                    sidestep_ticks = 30;
                }
            }
        }
        // Use actual owner lease admission and the authored flight fields.
        // Transport/create acknowledgments are outside this restricted replay.
        let mut admitted = Vec::new();
        for shot in owner.take_shots(Some(command), &mover) {
            let PosedShot::Projectile(projectile) = shot else {
                panic!("E must launch a projectile")
            };
            assert_eq!(projectile.shot.graph, 0x01e9);
            assert_eq!(projectile.stun, Stun::from_seconds(0.8));
            let bound = (projectile.ballistics.lifetime
                / crate::game_clock::TICK_PERIOD.as_secs_f64())
            .ceil() as u32;
            let token = projectile_owner
                .admit(
                    projectile.shot,
                    projectile.ballistics.definition.unwrap(),
                    bound,
                )
                .unwrap();
            let flight = ProjectileFlight::new(
                projectile.ballistics,
                projectile.origin,
                projectile.direction,
                None,
            )
            .unwrap();
            let flight = if let Some(gravity) = projectile.gravity {
                flight.with_gravity(gravity)
            } else {
                flight
            };
            admitted.push(AdmittedFlight {
                expiry_volley: None,
                token,
                launch_frame: projectile.shot.frame,
                flight,
                stun: projectile.stun,
                hit_effect: Some(crate::script_init::Site {
                    entity: projectile.shot.entity,
                    instance: projectile.shot.instance,
                    graph: projectile.shot.graph,
                    node: Some(7),
                }),
                impact_spawn: None,
                mine: None,
                presentation: None,
            });
            launches += 1;
        }
        scene.step_encounter(tick, Some(CASSIDY));
        let (room, queries) = scene.bot_simulation();
        room.activate_combat();
        // Isolate the boss handoff: retire common attackers through normal
        // damage/death, so the unprotected gate cannot end this fixture early.
        let common: Vec<_> = room
            .states()
            .map(Result::unwrap)
            .filter(|s| {
                !s.bot.dead
                    && !s
                        .enemy
                        .as_ref()
                        .is_some_and(|enemy| enemy.scripts.is_boss())
            })
            .map(|s| s.bot.entity)
            .collect();
        for entity in common {
            let now = Duration::from_millis(u64::from(tick - FIRST_TICK) * 16);
            RoomSimulation::damage_bot(
                room.state_mut(entity).unwrap().unwrap(),
                10000.0,
                Death {
                    time: now.as_secs_f64(),
                    frame: tick,
                    killer: defender.entity,
                },
                now,
            );
        }
        room.set_external_targets(vec![defender.clone()]);
        let (_, hits) = room
            .advance_projectiles(
                &queries,
                7,
                owner_id,
                admitted,
                ShotContext {
                    team: 0,
                    quanta: RETAIL_QUANTA,
                    tick,
                    now: Duration::from_millis(u64::from(tick - FIRST_TICK) * 16),
                },
                |_| true,
            )
            .unwrap();
        for hit in hits {
            assert_eq!(
                Some(hit.damage.target_facts.target),
                reaper,
                "E hit another enemy"
            );
            assert_eq!(hit.damage.amount, 25.0);
            assert_eq!(
                state(room, reaper.unwrap()).unwrap().vitals.total(),
                e_target_health.unwrap() - 25.0,
                "actual NPC health after E"
            );
            owner.receive_applied_damage(hit.damage).unwrap();
            impacts += 1;
            assert!(controlled.is_none(), "one E must not stun repeatedly");
            let bot = &state(room, reaper.unwrap()).unwrap().bot;
            assert!(bot.is_stunned(tick));
            controlled = Some((tick, bot.position));
            eprintln!("actual E impact tick={tick}, position={:?}", bot.position);
        }
        room.finish_tick(
            &queries,
            tick,
            Duration::from_millis(u64::from(tick - FIRST_TICK) * 16),
        )
        .unwrap();
        for state in room.states().map(Result::unwrap) {
            let Some(enemy) = state.enemy.as_ref() else {
                continue;
            };
            assert!(
                enemy.fault.is_none(),
                "tick {tick} hero {:x}: {:?}",
                enemy.binding.hero,
                enemy.fault
            );
            if state.bot.spawn.hero == REAPER {
                last_reaper_pose = Some(state.bot.position);
                if reaper.is_none() {
                    reaper = Some(state.bot.entity);
                    first_pose = Some(state.bot.position);
                    eprintln!(
                        "first Reaper spawned tick {tick} at {:?}",
                        state.bot.position
                    );
                }
                if Some(state.bot.entity) == reaper {
                    moved |= norm(std::array::from_fn(|i| {
                        state.bot.position[i] - first_pose.unwrap()[i]
                    })) > 3.0;
                    if tick % 1000 == 0 {
                        eprintln!(
                            "Reaper tick {tick}: {:?}, handoff {}, exit {}, pause {}, aim {:?}, facing {:?}",
                            state.bot.position,
                            enemy.boss_handoff_complete,
                            enemy.reaper_exit.is_some(),
                            enemy.scripts.boss_pause_active(),
                            enemy.scripts.cinematic_aim(),
                            enemy.scripts.facing_direction()
                        );
                    }
                }
            }
        }
        let damage = room
            .take_external_enemy_damage()
            .into_iter()
            .filter(|hit| Some(hit.source) == reaper && hit.target == defender.entity)
            .map(|hit| hit.amount)
            .sum::<f64>();
        inflicted += damage;
        if let Some((start, position)) = controlled {
            let state = state(room, reaper.unwrap()).unwrap();
            let enemy = state.enemy.as_ref().unwrap();
            let snapshot = enemy.scripts.body.snapshot().unwrap();
            assert!(
                snapshot.initialization_complete(),
                "{:?}",
                snapshot.diagnostics
            );
            if tick == start {
                assert_eq!(
                    snapshot
                        .instances
                        .values()
                        .filter(|i| i.graph == 0x224e)
                        .count(),
                    1
                );
            }
            let encoder =
                crate::script_snapshot_wire::SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
            encoder
                .full(
                    &encoder
                        .project(snapshot, crate::script_snapshot_wire::View::Observer)
                        .unwrap(),
                )
                .unwrap();
            if tick < start + 50 {
                assert_eq!(
                    state.bot.position, position,
                    "controlled Reaper moved at {tick}"
                );
                assert_eq!(damage, 0.0, "controlled Reaper fired at {tick}");
            } else if damage > 0.0 {
                assert_eq!((launches, impacts), (1, 1));
                assert!(!state.bot.is_stunned(tick));
                let snapshot = owner.snapshot().unwrap();
                assert!(
                    snapshot.initialization_complete(),
                    "{:?}",
                    snapshot.diagnostics
                );
                let encoder = owner.encoder();
                encoder
                    .full(
                        &encoder
                            .project(snapshot, crate::script_snapshot_wire::View::Owner)
                            .unwrap(),
                    )
                    .unwrap();
                eprintln!("Reaper resumed combat at {tick} after actual E impact at {start}");
                return;
            }
        } else if moved && inflicted > 0.0 && press_at.is_none() {
            let position = last_reaper_pose.unwrap();
            if (position[0] - defender.pose.feet[0]).hypot(position[2] - defender.pose.feet[2])
                < 6.0
            {
                press_at = Some(tick + 1);
                e_target_health = Some(state(room, reaper.unwrap()).unwrap().vitals.total());
                eprintln!(
                    "actual E press scheduled: tick={}, Cassidy={:?}, Reaper={position:?}",
                    tick + 1,
                    defender.pose.feet
                );
            }
        }
        assert!(
            scene.encounter_snapshot().is_some(),
            "encounter stopped at tick {tick}"
        );
    }
    assert!(
        reaper.is_some(),
        "normal authored encounter did not spawn Reaper"
    );
    assert!(
        moved,
        "Reaper never left his authored introduction position"
    );
    assert!(inflicted > 0.0, "Reaper never attacked the living defender");
    panic!("Reaper did not resume combat after its control window");
}

mod boss_baselines_and_flashbang;
mod boss_waves;
mod street_and_zombardier;
