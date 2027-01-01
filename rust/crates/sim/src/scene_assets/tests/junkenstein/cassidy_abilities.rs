use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein collision and graph data"]
fn normal_cassidy_flashbang_input_produces_authored_gravity_and_range_blast() {
    use crate::{
        game_combat::PosedShot,
        game_content::{JUNKENSTEIN_MAP, MapCatalog},
        game_replication::BodyStep,
        projectile_flight::{ProjectileFlight, lifted_direction},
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
    let scene = assets.prepare_junkenstein(map, card, 0).unwrap();
    let hero = scene.heroes().find_hero("Cassidy").unwrap();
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
    let mut launches = Vec::new();
    for step in 1..=800 {
        owner
            .advance(
                crate::commands::Command {
                    frame: FIRST_TICK + step,
                    buttons: if matches!(step, 1 | 50 | 700) { 16 } else { 0 },
                    ..Default::default()
                },
                &mover,
                BodyStep::Posed,
            )
            .unwrap();
        for shot in owner.take_shots(
            Some(crate::commands::Command {
                frame: FIRST_TICK + step,
                ..Default::default()
            }),
            &mover,
        ) {
            let PosedShot::Projectile(projectile) = shot else {
                panic!("Flashbang must be a projectile")
            };
            launches.push(*projectile);
        }
    }
    assert_eq!(
        launches.len(),
        2,
        "early cooldown input must be rejected; later input must recover"
    );
    assert!(launches[0].shot.frame < FIRST_TICK + 50);
    assert!(
        launches[1].shot.frame >= FIRST_TICK + 700,
        "launch frames {:?}, first tick {FIRST_TICK}",
        launches
            .iter()
            .map(|launch| launch.shot.frame)
            .collect::<Vec<_>>()
    );
    let launch = launches.remove(0);
    assert_eq!((launch.shot.graph, launch.shot.ordinal), (0x01e9, 0));
    assert_eq!(launch.stun, crate::game_combat::Stun::from_seconds(0.8));
    assert_eq!(launch.stun.unwrap().ticks, 50);
    assert_eq!(launch.gravity, Some(20.0));
    assert!(launch.ballistics.blast.as_ref().unwrap().detonate_on_expiry);
    assert_eq!(launch.ballistics.speed, 30.0);
    assert_eq!(launch.ballistics.max_distance, Some(7.0));
    assert_eq!(launch.ballistics.definition, Some(0x0400_0000_0000_037d));
    let blast = launch.ballistics.blast.as_ref().unwrap();
    assert_eq!(blast.hit.amount, 25.0);
    assert_eq!(blast.rings, [(3.0, 1.0)]);
    assert_eq!(
        launch.direction,
        lifted_direction([0.0, 0.0, 1.0], 0.05).unwrap()
    );
    let mut flight =
        ProjectileFlight::new(launch.ballistics, launch.origin, launch.direction, Some(0))
            .unwrap()
            .with_gravity(launch.gravity.unwrap());
    let target = crate::game_hitscan::TargetPose {
        feet: [
            launch.origin[0] + 2.0,
            launch.origin[1] - 1.55,
            launch.origin[2] + 7.0,
        ],
        height: 1.8,
        radius: 0.35,
        eye: 1.55,
    };
    let end = (1..=30)
        .find_map(|tick| {
            flight
                .advance(tick, &[(42, target)], |_, _, _| Ok(None))
                .unwrap()
        })
        .expect("Flashbang range expiry");
    assert!(end.expired);
    assert_eq!(
        end.impacts
            .iter()
            .map(|hit| (hit.entity, hit.damage))
            .collect::<Vec<_>>(),
        [(42, 25.0)]
    );
    let snapshot = owner.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    let encoder = owner.encoder();
    let projected = encoder
        .project(snapshot, crate::script_snapshot_wire::View::Owner)
        .unwrap();
    encoder.full(&projected).unwrap();
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein collision and graph data"]
fn normal_cassidy_roll_moves_without_stopping_the_owner_vm() {
    use crate::{
        commands::Command,
        game_content::{JUNKENSTEIN_MAP, MapCatalog},
        game_replication::BodyStep,
        script_snapshot_wire::View,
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
    let scene = assets.prepare_junkenstein(map, card, 0).unwrap();
    use crate::{
        collision_cache::{Mesh, Triangle},
        collision_index::SceneTriangle,
        contact_mesh::ContactMesh,
        contact_world::{StaticGeometry, StaticShape},
    };
    let vertices = [
        [-50.0, 0.0, -50.0],
        [-50.0, 0.0, 50.0],
        [50.0, 0.0, 50.0],
        [50.0, 0.0, -50.0],
    ];
    let corners = [[0, 1, 2], [0, 2, 3]];
    let floor = TriangleIndex::new(corners.map(|indices| SceneTriangle {
        vertices: indices.map(|i| vertices[i]),
        mask: 0x18,
        surface: 0,
    }))
    .unwrap();
    let mesh = Mesh {
        vertices: vertices.map(|v| v.map(|x| x as f32)).to_vec(),
        triangles: corners
            .map(|indices| Triangle {
                corners: indices.map(|i| i as i32),
                wings: [-1; 3],
                mask: 0x18,
                surface: 0,
            })
            .to_vec(),
    };
    let contacts = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(
                StaticGeometry::Mesh(Arc::new(ContactMesh::new(mesh, [1.0; 3], 0x18).unwrap())),
                None,
            )
            .unwrap(),
        ])
        .unwrap(),
    );
    let cassidy = scene.heroes().find_hero("Cassidy").unwrap();
    for (case, yaw, forward, right, expected) in [
        (0, 0, 0, 0, [0.0, 15.0]),
        (1, 0, 0, 0, [0.0, 15.0]),
        (2, 0, 0, 127, [-15.0, 0.0]),
        (3, 0, -127, 0, [0.0, -15.0]),
        (4, 16384, 127, 0, [15.0, 0.0]),
        (
            5,
            0,
            127,
            127,
            [-15.0 / 2.0_f64.sqrt(), 15.0 / 2.0_f64.sqrt()],
        ),
    ] {
        let mut mover = if case == 0 {
            scene.player_spawn_mover(cassidy.body, 0).unwrap()
        } else {
            Mover::new(
                *scene.movers.require_for_body(cassidy.body).unwrap(),
                Arc::clone(&contacts),
                [0.0; 3],
                yaw,
                0x18,
            )
            .unwrap()
        };
        let mut owner = scene
            .owner_body_runtime(
                cassidy,
                OwnerBodySpawn {
                    slot: 0,
                    controller: 0xa000_0100,
                    entity: 0xa000_0101,
                    body_filter: team_bit(0).unwrap(),
                    frame: FIRST_TICK,
                    pose: mover.pose(),
                    eye_position: script_eye_position(cassidy.guid, &mover),
                    skin: 0,
                    quanta: RETAIL_QUANTA,
                },
            )
            .unwrap()
            .unwrap();

        let start = mover.pose().position;
        let rays = if case == 0 {
            scene.movement_index()
        } else {
            &floor
        };
        let mut fastest: f64 = 0.0;
        for step in 1..=130 {
            let command = Command {
                frame: FIRST_TICK + step,
                yaw,
                buttons: if step == 5 || step == 125 {
                    1
                } else if step == 50 {
                    8
                } else {
                    0
                },
                forward: if step >= 50 { forward } else { 0 },
                right: if step >= 50 { right } else { 0 },
                ..Default::default()
            };
            mover
                .step(rays, command, 0.016, |mover, command| {
                    owner.advance(command, mover, BodyStep::Posed).unwrap();
                    let snapshot = owner.snapshot().unwrap();
                    assert!(
                        snapshot.initialization_complete(),
                        "case {case} step {step}: {:?}",
                        snapshot.diagnostics
                    );
                    owner.encoder().project(snapshot, View::Owner).unwrap();
                    for (frame, change, server_only) in owner.take_velocity_changes() {
                        mover.queue_script_velocity_change(frame, change, server_only);
                    }
                    mover.track_modifiers(command.frame, owner.movement_modifiers().unwrap());
                })
                .unwrap();
            let weapon = owner
                .snapshot()
                .unwrap()
                .instances
                .values()
                .find(|i| i.graph == 0x01d2)
                .unwrap();
            if step == 45 {
                assert_eq!(weapon.variables[&53], Value::Integer(5));
            }
            if step == 90 {
                assert_eq!(weapon.variables[&53], Value::Integer(6));
            }
            if step == 130 {
                assert_eq!(weapon.variables[&53], Value::Integer(5));
            }
            let [x, _, z] = mover.pose().velocity;
            fastest = fastest.max(x.hypot(z));
            if case != 0 && step == 51 {
                assert!(
                    (x - expected[0]).abs() < 0.02 && (z - expected[1]).abs() < 0.02,
                    "case {case}: {x}, {z}"
                );
            }
            if case == 1 && step == 50 {
                assert_eq!(mover.pose().position, start);
            }
            if case == 1 && step == 90 {
                let distance = mover.pose().position[2] - start[2];
                assert!((5.8..6.5).contains(&distance), "Roll distance {distance}");
                assert!(x.hypot(z) <= 5.5);
            }
        }
        assert!(fastest > 10.0, "Roll never accelerated: {fastest}");
        if case == 0 {
            let end = mover.pose().position;
            let distance = (end[0] - start[0]).hypot(end[2] - start[2]);
            assert!(
                (1.0..2.0).contains(&distance),
                "Spawn collision displacement: {distance}"
            );
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the separately prepared 104319 Junkenstein collision and graph data"]
fn normal_cassidy_charges_locks_and_fires_the_authored_deadeye() {
    use crate::{
        commands::Command,
        game_combat::{PosedShot, ShotContext},
        game_content::{JUNKENSTEIN_MAP, MapCatalog},
        game_hitscan::aim_direction,
        game_replication::BodyStep,
        script_snapshot_wire::View,
        script_stream::{BodyStream, ChangeKey, DeltaKind},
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
    let cassidy = scene.heroes().find_hero("Cassidy").unwrap();
    let mover = scene.player_spawn_mover(cassidy.body, 0).unwrap();
    let mut owner = scene
        .owner_body_runtime(
            cassidy,
            OwnerBodySpawn {
                slot: 0,
                controller: 0xa000_0100,
                entity: 0xa000_0101,
                body_filter: team_bit(0).unwrap(),
                frame: FIRST_TICK,
                pose: mover.pose(),
                eye_position: script_eye_position(cassidy.guid, &mover),
                skin: 0,
                quanta: RETAIL_QUANTA,
            },
        )
        .unwrap()
        .unwrap();
    let initial = owner.snapshot().unwrap();
    let (&defender_id, defender) = initial
        .instances
        .iter()
        .find(|(_, instance)| instance.graph == 0x0ca5)
        .unwrap();
    assert!(
        defender.states[&59].active,
        "full defender startup must mount the body-field stack"
    );
    assert_eq!(
        initial.resolved_bindings.get(&(defender_id, 17630)),
        Some(&Value::Entity(0))
    );
    let charge = |owner: &dyn crate::game_replication::OwnerBodyRuntime| {
        crate::script_expr::to_float(
            owner
                .snapshot()
                .unwrap()
                .variables
                .get(&342)
                .unwrap_or(&Value::Null),
        )
    };
    let cost = crate::script_expr::to_float(&owner.snapshot().unwrap().variables[&338]);
    assert!(cost > 0.0);
    assert_eq!(charge(&*owner), 0.0);
    let fill_steps = (cost / 5.0).ceil() as u32 * 1000 / 16 + 1;
    for step in 1..=fill_steps {
        owner
            .advance(
                Command {
                    frame: FIRST_TICK + step,
                    ..Default::default()
                },
                &mover,
                BodyStep::Posed,
            )
            .unwrap();
        if step == 1 {
            assert_eq!(charge(&*owner), 0.0);
        }
        if step == 62 {
            assert_eq!(charge(&*owner), 0.0);
        }
        if step == 63 {
            assert_eq!(charge(&*owner), 5.0);
        }
    }
    assert_eq!(charge(&*owner), cost);
    let snapshot = owner.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    let encoder = owner.encoder();
    let idle = encoder.project(snapshot, View::Owner).unwrap();
    let mut stream = BodyStream::new(snapshot.entity);
    stream.create_arrived();
    let baseline = encoder.queue_full(&mut stream, &idle).unwrap();
    stream.arrived(baseline.last);
    let initial = encoder
        .queue_delta(
            &mut stream,
            &idle,
            DeltaKind::InitialOwner(FIRST_TICK + fill_steps),
            16,
        )
        .unwrap()
        .unwrap();
    stream.sent(initial.last);
    stream.arrived(initial.last);
    let pose = mover.pose();
    let forward = aim_direction(&Command {
        yaw: pose.yaw,
        pitch: pose.pitch,
        ..Command::default()
    });
    let position = |distance: f64| -> [f64; 3] {
        std::array::from_fn(|axis| pose.position[axis] + distance * forward[axis])
    };
    let [front_x, front_y, front_z] = position(2.0);
    let off_axis = [
        front_x + 0.8 * forward[2],
        front_y,
        front_z - 0.8 * forward[0],
    ];
    let [left_x, left_y, left_z] = position(2.2);
    let left_of_aim = [left_x - 0.9 * forward[2], left_y, left_z + 0.9 * forward[0]];
    let [x, y, z] = pose.position;
    let eye = [
        x,
        y + crate::game_combat::eye_height(cassidy.guid, false),
        z,
    ];
    let wall = scene
        .ground
        .cast_ray(eye, forward, 190.0, MOVER_CATEGORY)
        .unwrap()
        .expect("the Normal Cassidy spawn faces castle geometry");
    let bot_catalog = BotCatalog::from_json(
        &serde_json::json!({
            "heroes": {"0x01": {"name": "Fixture body", "body": format!("0x{:016X}", cassidy.body), "health": 1000}},
            "maps": {"0x03": {"hints": {}, "spawners": [
                {"hero": "0x01", "team": 1, "position": off_axis,
                 "rotation": [0, 0, 0, 1], "graphs": []},
                {"hero": "0x01", "team": 0, "position": position(3.0),
                 "rotation": [0, 0, 0, 1], "graphs": []},
                {"hero": "0x01", "team": 1, "position": position(-3.0),
                 "rotation": [0, 0, 0, 1], "graphs": []},
                {"hero": "0x01", "team": 1, "position": position(220.0),
                 "rotation": [0, 0, 0, 1], "graphs": []},
                {"hero": "0x01", "team": 1, "position": position(wall.distance + 4.0),
                 "rotation": [0, 0, 0, 1], "graphs": []},
                {"hero": "0x01", "team": 1, "position": left_of_aim,
                 "rotation": [0, 0, 0, 1], "graphs": []}
            ]}}
        })
        .to_string(),
    )
    .unwrap();
    let bots = bot_catalog.make(3, |_| BotWalk::default());
    let target = bots[0].entity;
    let occluded = bots[4].entity;
    let second = bots[5].entity;
    scene.simulation = RoomSimulation::new(bots).unwrap();
    owner.set_deadeye_scene(&scene, 0).unwrap();
    owner
        .advance(
            Command {
                frame: FIRST_TICK + (fill_steps + 1),
                buttons: 0x20,
                ..Command::default()
            },
            &mover,
            BodyStep::Posed,
        )
        .unwrap();
    assert_eq!(charge(&*owner), 0.0);
    for step in (fill_steps + 2)..=(fill_steps + 41) {
        owner
            .advance(
                Command {
                    frame: FIRST_TICK + step,
                    ..Command::default()
                },
                &mover,
                BodyStep::Posed,
            )
            .unwrap();
    }
    let snapshot = owner.snapshot().unwrap();
    assert_eq!(
        snapshot.variables.get(&2551),
        Some(&Value::Array(vec![
            Value::Entity(target),
            Value::Entity(second),
            Value::Entity(occluded)
        ])),
        "{:?}",
        snapshot.diagnostics
    );
    assert!(!snapshot.diagnostics.iter().any(|diagnostic| {
        diagnostic.site.graph == 0x022f && matches!(diagnostic.site.node, Some(26 | 86))
    }));
    assert_eq!(
        snapshot.variables.get(&5874),
        Some(&Value::Array(vec![
            Value::Entity(target),
            Value::Entity(second)
        ]))
    );
    let effects = snapshot
        .instances
        .iter()
        .filter(|(_, instance)| instance.graph == 0x01ee)
        .map(|(&id, instance)| (id, instance.variables[&536].clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        effects
            .iter()
            .map(|(_, target)| target.clone())
            .collect::<Vec<_>>(),
        [
            Value::Entity(target),
            Value::Entity(second),
            Value::Entity(occluded)
        ]
    );
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    let encoder = owner.encoder();
    let lock_snapshot = encoder.project_next(snapshot, &idle).unwrap();
    encoder.full(&lock_snapshot).unwrap();
    let lock = encoder
        .queue_delta(
            &mut stream,
            &lock_snapshot,
            DeltaKind::Correction(FIRST_TICK + (fill_steps + 41)),
            16,
        )
        .unwrap()
        .unwrap();
    let sent = stream.sent(lock.last).unwrap();
    for &(instance, _) in &effects {
        assert!(sent.changes.contains(&ChangeKey::Instance(instance)));
    }
    stream.arrived(lock.last);
    let roster = std::mem::replace(
        &mut scene.simulation,
        RoomSimulation::new(Vec::new()).unwrap(),
    );
    owner.set_deadeye_scene(&scene, 0).unwrap();
    owner
        .advance(
            Command {
                frame: FIRST_TICK + (fill_steps + 42),
                ..Command::default()
            },
            &mover,
            BodyStep::Posed,
        )
        .unwrap();
    for variable in [2551, 5874] {
        assert_eq!(
            owner.snapshot().unwrap().variables.get(&variable),
            Some(&Value::Array(Vec::new()))
        );
    }
    assert!(
        !owner
            .snapshot()
            .unwrap()
            .instances
            .values()
            .any(|instance| instance.graph == 0x01ee)
    );
    scene.simulation = roster;
    let mut hit_entities = Vec::new();
    let mut last_damage = None;
    for step in (fill_steps + 43)..=(fill_steps + 400) {
        owner.set_deadeye_scene(&scene, 0).unwrap();
        let command = Command {
            frame: FIRST_TICK + step,
            buttons: if step == (fill_steps + 343) { 0x20 } else { 0 },
            yaw: pose.yaw,
            pitch: pose.pitch,
            ..Command::default()
        };
        owner.advance(command, &mover, BodyStep::Posed).unwrap();
        let snapshot = owner.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "{step}: {:?}",
            snapshot.diagnostics
        );
        owner
            .encoder()
            .project_next(snapshot, &idle)
            .unwrap_or_else(|error| panic!("{step}: {error}"));
        for shot in owner.take_shots(Some(command), &mover) {
            let PosedShot::Hitscan(shot) = shot else {
                panic!("Deadeye must fire the authored hitscan");
            };
            let (simulation, queries) = scene.bot_simulation();
            let context = ShotContext {
                team: 0,
                quanta: RETAIL_QUANTA,
                tick: command.frame,
                now: std::time::Duration::ZERO,
            };
            if let Some(impact) = simulation
                .hitscan(&queries, *shot, context, |_| true)
                .unwrap()
            {
                last_damage = Some(impact.damage.clone());
                hit_entities.push(impact.damage.target_facts.target);
                owner.receive_applied_damage(impact.damage).unwrap();
                assert_eq!(charge(&*owner), 0.0, "Deadeye must not recharge itself");
            }
        }
    }
    hit_entities.sort_unstable();
    assert_eq!(hit_entities, [target, second]);
    assert!(!scene.simulation.encounter_body_alive(target));
    assert!(!scene.simulation.encounter_body_alive(second));
    assert!(scene.simulation.encounter_body_alive(occluded));
    let snapshot = owner.snapshot().unwrap();
    assert!(
        !snapshot
            .instances
            .values()
            .any(|instance| instance.graph == 0x01ee)
    );
    let encoder = owner.encoder();
    let release_snapshot = encoder.project_next(snapshot, &idle).unwrap();
    encoder.full(&release_snapshot).unwrap();
    let release = encoder
        .queue_delta(
            &mut stream,
            &release_snapshot,
            DeltaKind::Correction(FIRST_TICK + (fill_steps + 400)),
            16,
        )
        .unwrap()
        .unwrap();
    let sent = stream.sent(release.last).unwrap();
    for (instance, _) in effects {
        assert!(sent.changes.contains(&ChangeKey::Instance(instance)));
    }
    let charge_at_end = charge(&*owner);
    owner.set_encounter_active(false).unwrap();
    owner.receive_applied_damage(last_damage.unwrap()).unwrap();
    for step in fill_steps + 401..=fill_steps + 501 {
        owner
            .advance(
                Command {
                    frame: FIRST_TICK + step,
                    ..Command::default()
                },
                &mover,
                BodyStep::Posed,
            )
            .unwrap();
    }
    assert_eq!(
        charge(&*owner),
        charge_at_end,
        "round end must cancel passive and damage charging"
    );
    assert_eq!(
        owner.snapshot().unwrap().variables.get(&2426),
        Some(&Value::Bool(false))
    );
}
