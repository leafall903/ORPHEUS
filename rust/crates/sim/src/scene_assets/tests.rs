use super::*;

mod fixed_scene_collision;

mod actor_startup;
mod junkenstein;
mod loading_sample;
mod map_fracture;
mod mode_presentation;
mod payload_rider;
mod placed_voice;
#[cfg(feature = "inspector")]
mod script_coverage;
mod spawn_room_placements;
mod tagged_placement_targets;
mod tagged_scene_pose;

fn check_practice_firing_lane(
    mut scene: PreparedScene,
    shooter: u32,
    front: u32,
    rear_position: [f64; 3],
    live_cover: bool,
) {
    use crate::{
        game_clock::{FIRST_TICK, TICK_PERIOD},
        game_combat::{ObservedProjectileEvent, PlayerBodyState},
        game_combat_messages::CombatNotice,
        game_replication::BodyId,
        script_player::fixture_body_factory,
        static_ray::norm,
    };

    let (room, queries) = scene.bot_simulation();
    let (factory, mut spawn) = fixture_body_factory();
    spawn.frame = FIRST_TICK;
    spawn.pose.position = rear_position;
    let mover = Mover::new(
        crate::mover_settings::MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        rear_position,
        0,
        MOVER_CATEGORY,
    )
    .unwrap();
    let rear = BodyId {
        entity: spawn.entity,
        generation: 1,
    };
    let state = PlayerBodyState::new(
        rear,
        spawn.controller,
        spawn.slot,
        0,
        crate::game_heroes::SOLDIER,
        mover,
        Some(Box::new(factory.start(spawn).unwrap())),
        FIRST_TICK,
        None,
    );
    let rear_health = state.vitals().unwrap().total();
    room.spawn_player_body(state).unwrap();
    room.enable_received_damage_feedback();
    let front_health = room.body_healths().unwrap()[&front];
    let mut lane_flights = BTreeSet::new();
    let mut cover_down = false;
    for tick in FIRST_TICK + 1..=FIRST_TICK + 800 {
        let elapsed = TICK_PERIOD * (tick - FIRST_TICK);
        room.finish_tick(&queries, tick, elapsed).unwrap();
        let mut completed = false;
        for event in room.take_projectile_reports() {
            match event {
                ObservedProjectileEvent::Launched {
                    id, presentation, ..
                } if presentation.volley.event.entity == shooter => {
                    lane_flights.insert(id);
                    if !live_cover && !cover_down {
                        room.kill_bot_for_test(front, tick, elapsed);
                        cover_down = true;
                    }
                }
                ObservedProjectileEvent::Completed { id, .. } if lane_flights.remove(&id) => {
                    completed = true;
                }
                _ => {}
            }
        }
        let cues: Vec<_> = room
            .take_player_cues()
            .into_iter()
            .filter(|cue| matches!(cue.notice, CombatNotice::DamageReceived { .. }))
            .collect();
        let player_hp = room.player_body(rear).unwrap().vitals().unwrap().total();
        if live_cover {
            assert_eq!(player_hp, rear_health);
            assert!(cues.is_empty());
            let health = room.body_healths().unwrap()[&front];
            if health < front_health {
                assert!(health > 0.0 && completed);
                return;
            }
        } else if player_hp < rear_health {
            assert!(cover_down && room.is_bot_dead(front) && completed);
            let [cue] = cues.as_slice() else {
                panic!("expected one received-damage cue after the lethal cover was removed");
            };
            assert_eq!(cue.listener, rear);
            let CombatNotice::DamageReceived {
                source,
                victim,
                dealt,
                origin: Some(origin),
                normal: Some(normal),
                ..
            } = cue.notice
            else {
                panic!("expected a damage cue with the settled NPC hit geometry");
            };
            assert_eq!(source, shooter);
            assert_eq!(victim, rear.entity);
            assert!((f64::from(dealt) - (rear_health - player_hp)).abs() < 1e-6);
            assert!((norm(normal) - 1.0).abs() < 1e-8);
            let dot: f64 = normal
                .into_iter()
                .zip(origin.into_iter().zip(rear_position))
                .map(|(axis, (source, victim))| axis * (source - victim))
                .sum();
            assert!(dot > 0.0);
            return;
        }
    }
    panic!("the authored lane did not settle the expected impact with live_cover={live_cover}");
}

use crate::game_bots::BOT_ENTITY;

fn unique_script_instance(
    snapshot: &crate::script_init::Snapshot,
    graph: u32,
    parent: Option<(u16, u16)>,
) -> u16 {
    let matches: Vec<_> = snapshot
        .instances
        .iter()
        .filter_map(|(&id, instance)| {
            (instance.graph == graph && instance.parent == parent).then_some(id)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "graph {graph:04x}, parent {parent:?}: {matches:?}"
    );
    matches[0]
}

mod combat_and_firing;
mod map_loading;
mod navigation_and_spawns;
