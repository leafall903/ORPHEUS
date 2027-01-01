use super::*;

#[test]
fn requested_projectile_pull_timeout_retires_after_inclusive_boundary() {
    use crate::{
        contact_world::ContactWorld,
        mover_settings::{MoverCatalog, MoverSettings},
    };

    let (mut room, flight, wire) = finish_controller_fixture(false, true);
    let hostile = 0xa000_0103;
    let contacts = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::clone(&contacts),
        [2.0, 0.0, 0.0],
        0,
        0x08,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        BodyId {
            entity: hostile,
            generation: 1,
        },
        hostile + 100,
        0,
        1,
        1,
        mover,
        None,
        FIXTURE_CONTEXT.tick,
        None,
    ))
    .unwrap();
    let ground = Arc::new(fixture_ground());
    let movers = Arc::new(MoverCatalog::with_entries([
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
    ]));
    room.enable_spatial_queries(false, Arc::clone(&ground), RoomSpatialNeeds::Queries);
    room.enable_movement_contacts(false, Arc::clone(&movers));
    let queries = BotQueries::new(false, &movers, &ground, Some(&contacts));
    room.finish_projectile_controller(flight, [0.0, 1.0, 0.0], true, false, 1000);
    for tick in 1000..=1003 {
        room.prepare_spatial_frame(tick).unwrap();
        room.advance_projectile_pulls(&queries, tick).unwrap();
        assert_eq!(room.deployable(wire).is_some(), tick <= 1002, "tick {tick}");
    }
}

#[test]
fn requested_projectile_pull_respects_temporary_cc_immunity() {
    use crate::{
        contact_world::ContactWorld,
        mover_settings::{MoverCatalog, MoverSettings},
    };

    let (mut room, flight, wire) = finish_controller_fixture(false, true);
    let hostile = 0xa000_0103;
    let body = BodyId {
        entity: hostile,
        generation: 1,
    };
    let contacts = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::clone(&contacts),
        [2.0, 0.0, 0.0],
        0,
        0x08,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        body,
        hostile + 100,
        0,
        1,
        1,
        mover,
        None,
        FIXTURE_CONTEXT.tick,
        None,
    ))
    .unwrap();
    let ground = Arc::new(fixture_ground());
    let movers = Arc::new(MoverCatalog::with_entries([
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
    ]));
    room.enable_spatial_queries(false, Arc::clone(&ground), RoomSpatialNeeds::Queries);
    room.enable_movement_contacts(false, Arc::clone(&movers));
    let queries = BotQueries::new(false, &movers, &ground, Some(&contacts));
    room.actor_status_mut(hostile).unwrap().cc_immune_until = Some(1002);
    room.finish_projectile_controller(flight, [0.0, 1.0, 0.0], true, false, 1000);
    room.prepare_spatial_frame(1000).unwrap();
    room.advance_projectile_pulls(&queries, 1000).unwrap();
    assert!(
        room.deployable(wire)
            .unwrap()
            .pull
            .as_ref()
            .unwrap()
            .targets
            .contains(&hostile)
    );
    room.prepare_spatial_frame(1001).unwrap();
    room.advance_projectile_pulls(&queries, 1001).unwrap();
    let step = |room: &mut RoomSimulation| {
        let player = room.player_body_mut(body).unwrap();
        let frame = player.mover.pose().frame.unwrap_or(player.frame) + 1;
        player
            .mover
            .step(
                ground.triangles(),
                Command {
                    frame,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        player.mover.pose().position
    };
    let immune = step(&mut room);
    assert_eq!(immune[0], 2.0);
    room.prepare_spatial_frame(1002).unwrap();
    room.advance_projectile_pulls(&queries, 1002).unwrap();
    let moved = step(&mut room);
    assert!(moved[0] < immune[0], "{immune:?} -> {moved:?}");
}

#[test]
fn pull_activation_routes_only_from_owner() {
    check_pull_activation_routes_only_from_owner(false);
}

#[test]
fn authored_pull_activation_routes_only_from_owner() {
    check_pull_activation_routes_only_from_owner(true);
}

#[test]
fn retained_scripted_projectile_applies_terminal_hit_once() {
    use crate::{
        contact_world::ContactWorld,
        mover_settings::{MoverCatalog, MoverSettings},
        script_graph::GraphStore,
    };
    use serde_json::{Value as Json, json};

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/scripted-projectile-impact-once-v1.json"
    ))
    .unwrap();
    let definition = 0x0400_0000_0000_072c_u64;
    let termination = crate::game_combat::projectile_controllers::PROJECTILE_TERMINATED;
    let graph = json!({
        "index": 30, "items": 1,
        "nodes": [{
            "pos": 0, "uid": 0, "rid": 0, "remote": -1, "state": null,
            "class": "STUStatescriptEntryGameMessage",
            "fields": {"m_2BBEEAB8": false, "m_ADEB6E05": false,
                "m_gameMessage": {"m_gameMessage": format!("0x{termination:016X}")}},
            "server_only": false, "client_only": false
        }],
        "states": [], "entries": [0], "remote": [], "sync_vars": [],
        "unknown_nodes": [], "fields": {}, "containers": {},
        "header": {"m_nodesBitCount": 4, "m_statesBitCount": 4,
            "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4}
    });
    let bundle = json!({
        "version": 1, "bodies": {}, "graphs": [graph], "missing": [],
        "persistent_projectiles": {(format!("0x{definition:016X}")): {
            "components": ["STUStatescriptComponent"],
            "graphs": [{"graph": 30, "m_75408640": 0}]
        }}
    });
    let graphs = Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap());
    let bots = fixture_bots();
    let target = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.set_script_graphs(graphs, 1);
    let owner = BodyId {
        entity: 0xa000_0101,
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
        owner,
        owner.entity + 100,
        0,
        0,
        1,
        mover,
        None,
        FIXTURE_CONTEXT.tick,
        None,
    ))
    .unwrap();
    let mut launch = flight_fixture(owner, 100.0);
    launch.flight = ProjectileFlight::new(
        ProjectileBallistics {
            speed: 100.0,
            lifetime: 1.0,
            max_distance: None,
            sticks_on_impact: false,
            terrain_rebound: None,
            terrain_radius: 0.0,
            radius: 0.0,
            definition: Some(definition),
            direct: Some(HitDefinition {
                tags: crate::game_hitscan::DamageTags::EMPTY,
                amount: fixture["input"]["direct_damage"].as_f64().unwrap(),
                loadout: None,
                critical: 1.0,
                falloff: None,
            }),
            blast: None,
        },
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        Some(FIXTURE_CONTEXT.tick),
    )
    .unwrap();
    launch.flight.source_volley = Some(ShotEvent {
        entity: owner.entity,
        instance: 1,
        graph: 42,
        raw_state: 0,
        frame: FIXTURE_CONTEXT.tick,
        time_ms: 0,
        activation: 1,
        activation_ms: 0,
        ordinal: 0,
    });
    let ground = fixture_ground();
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
    let (_, mut hits) = room
        .advance_projectiles(&queries, 7, owner, vec![launch], FIXTURE_CONTEXT, |_| true)
        .unwrap();
    for offset in 1..=4 {
        let context = ShotContext {
            tick: FIXTURE_CONTEXT.tick + offset,
            ..FIXTURE_CONTEXT
        };
        let (_, next_hits) = room
            .advance_projectiles(&queries, 7, owner, Vec::new(), context, |_| true)
            .unwrap();
        hits.extend(next_hits);
    }
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].damage.target_facts.target, target);
    let expected = fixture["expected"]["target_health_after_hit"]
        .as_f64()
        .unwrap();
    assert_eq!(state(&room, target).unwrap().vitals.total(), expected);
    assert_eq!(room.settled_scripted_projectile_positions().count(), 1);
    let next = ShotContext {
        tick: FIXTURE_CONTEXT.tick + 5,
        ..FIXTURE_CONTEXT
    };
    let (_, hits) = room
        .advance_projectiles(&queries, 7, owner, Vec::new(), next, |_| true)
        .unwrap();
    assert!(hits.is_empty());
    assert_eq!(state(&room, target).unwrap().vitals.total(), expected);
}

#[test]
fn projectile_stun_applies_only_to_surviving_hits_and_expires_exclusively() {
    use crate::{
        collision_cache::{CollisionCache, Mesh, Triangle},
        collision_scene::CollisionScene,
        mover_settings::MoverCatalog,
    };
    let cache = CollisionCache {
        header: serde_json::from_str(
            r#"{"meshes":[[3,1]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
        )
        .unwrap(),
        meshes: vec![Mesh {
            vertices: vec![[-1.0, 0.0, 0.0], [-1.0, 2.0, 0.0], [-1.0, 0.0, 1.0]],
            triangles: vec![Triangle {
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
    assert_eq!(Stun::from_seconds(f64::from(0.8f32)).unwrap().ticks, 50);
    assert_eq!(Stun::from_seconds(f64::from(1.7f32)).unwrap().ticks, 107);
    for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(Stun::from_seconds(value).is_none());
    }
    for (amount, visible) in [(25.0, true), (1000.0, true), (25.0, false)] {
        let bots = fixture_bots();
        let victim = bots[0].entity;
        let unhit = bots[1].entity;
        let mut room = RoomSimulation::new(bots).unwrap();
        let owner = BodyId {
            entity: 0xa000_0101,
            generation: 1,
        };
        let mut launch = flight_fixture(owner, 100.0);
        launch.stun = Stun::from_seconds(0.8);
        launch.flight = ProjectileFlight::new(
            ProjectileBallistics {
                speed: 100.0,
                lifetime: 1.0,
                max_distance: None,
                sticks_on_impact: false,
                terrain_rebound: None,
                terrain_radius: 0.0,
                radius: 0.0,
                definition: None,
                direct: Some(HitDefinition {
                    tags: crate::game_hitscan::DamageTags::EMPTY,
                    amount,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                }),
                blast: None,
            },
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            None,
        )
        .unwrap();
        let (_, hits) = room
            .advance_projectiles(&queries, 7, owner, vec![launch], FIXTURE_CONTEXT, |wire| {
                wire != victim || visible
            })
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].damage.target_facts.target,
            if visible { victim } else { unhit }
        );
        let bot = &state(&room, victim).unwrap().bot;
        assert_eq!(bot.is_stunned(1049), visible && amount == 25.0);
        assert!(!bot.is_stunned(1050));
        assert_eq!(state(&room, unhit).unwrap().bot.is_stunned(1001), !visible);
    }
}

#[test]
fn a_thrown_mine_deploys_on_world_contact_and_expires_silently() {
    use crate::game_combat::impact_mine::{ActorSpawn, tests::RELOCATED};
    use crate::mover_settings::MoverCatalog;

    let bots = fixture_bots();
    let mut room = RoomSimulation::new(bots).unwrap();
    let ground = fixture_ground();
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
    let owner = BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    let spawn = || ActorSpawn {
        definition: RELOCATED.deploy_definition,
        script: RELOCATED.deploy_script,
        contract: RELOCATED,
    };
    // One admitted step covers one tick of travel; at retail mine speed that
    // clears the plane at x = -1 with margin.
    let contract_ballistics = || ProjectileBallistics {
        speed: 100.0,
        lifetime: 1.0,
        max_distance: None,
        sticks_on_impact: false,
        terrain_rebound: None,
        terrain_radius: 0.0,
        radius: 0.0,
        definition: None,
        direct: None,
        blast: None,
    };

    // Into the plane at x = -1: the world hit deploys the actor and the
    // shot ends without an impact outcome.
    let mut landing = flight_fixture(owner, 100.0);
    landing.impact_spawn = Some(crate::game_projectiles::ImpactSpawn {
        definition: RELOCATED.deploy_definition,
        on_spawn_graph: Some(0x0580_0000_0000_0102),
    });
    landing.mine = Some(spawn());
    landing.flight = ProjectileFlight::new(
        contract_ballistics(),
        [0.0, 1.0, 0.25],
        [-1.0, 0.0, 0.0],
        None,
    )
    .unwrap();
    let (outcomes, hits) = room
        .advance_projectiles(&queries, 7, owner, vec![landing], FIXTURE_CONTEXT, |_| true)
        .unwrap();
    assert!(
        hits.is_empty(),
        "the thrown mine never detonates on contact"
    );
    assert!(
        matches!(
            outcomes.as_slice(),
            [
                FlightOutcome::Handoff(..),
                FlightOutcome::Ended { impact: true, .. }
            ]
        ),
        "the flight reports a world impact for retirement, without contact damage"
    );
    let mines = room.live_mines();
    assert_eq!(mines.len(), 1, "the world contact deploys the actor");
    assert_eq!(mines[0].definition, RELOCATED.deploy_definition);
    assert_eq!(mines[0].script, RELOCATED.deploy_script);
    assert_eq!(mines[0].owner, owner.entity);
    assert_eq!(mines[0].team, FIXTURE_CONTEXT.team);
    assert_eq!(mines[0].position[1], 1.0);
    assert_eq!(mines[0].position[2], 0.25);
    assert!(
        (mines[0].position[0] + 1.0).abs() <= 0.021,
        "the landing position rides the surface offset: {:?}",
        mines[0].position
    );

    // Away from geometry: the same contract lands "gone" on lifetime expiry,
    // with no actor deployed and no impact outcome.
    let mut expiry = flight_fixture(owner, 100.0);
    expiry.impact_spawn = Some(crate::game_projectiles::ImpactSpawn {
        definition: RELOCATED.deploy_definition,
        on_spawn_graph: Some(0x0580_0000_0000_0102),
    });
    expiry.mine = Some(spawn());
    let fuse = ProjectileBallistics {
        lifetime: 0.016,
        ..contract_ballistics()
    };
    expiry.flight = ProjectileFlight::new(fuse, [0.0, 1.0, 0.25], [1.0, 0.0, 0.0], None).unwrap();
    let (outcomes, hits) = room
        .advance_projectiles(&queries, 8, owner, vec![expiry], FIXTURE_CONTEXT, |_| true)
        .unwrap();
    assert!(hits.is_empty());
    assert!(
        matches!(
            outcomes.as_slice(),
            [FlightOutcome::Ended { impact: false, .. }]
        ),
        "expiry lands silently like the accepted reference lane"
    );
    assert_eq!(room.live_mines().len(), 1, "expiry deploys nothing");
}

#[test]
fn npc_weapons_share_calibrated_body_contact_and_target_admission() {
    use crate::{
        game_hitscan::{DamageTags, HurtVolumeCatalog},
        mover_settings::MoverCatalog,
        script_enemy::EnemyProjectile,
    };
    #[derive(serde::Deserialize)]
    struct Case {
        height: f64,
        free_for_all: bool,
        expected_damage: Option<f64>,
        expected_hitscan_damage: Option<f64>,
    }
    #[derive(serde::Deserialize)]
    struct Contract {
        volumes: serde_json::Value,
        cases: Vec<Case>,
    }
    let contract: Contract = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/npc-projectile-targeting-v1.json",
    ))
    .unwrap();
    let volumes = HurtVolumeCatalog::from_json(&contract.volumes.to_string()).unwrap();
    let ground = fixture_ground();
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
    for case in contract.cases {
        let bots = fixture_bots();
        let source = bots[0].entity;
        let target = bots[1].entity;
        let queries =
            BotQueries::new(case.free_for_all, &movers, &ground, None).with_hurt_volumes(&volumes);
        let mut room = RoomSimulation::new(bots).unwrap();
        let definition = HitDefinition {
            tags: DamageTags::EMPTY,
            amount: 10.0,
            loadout: None,
            critical: 2.0,
            falloff: None,
        };
        let origin = [0.0, case.height, 0.0];
        let direction = [1.0, 0.0, 0.0];
        let hitscan = HitscanShot::with_direction(origin, direction, 8.0, definition);
        let selected = room.npc_weapon_targets(&queries, 0).unwrap();
        let contacts = selected
            .iter()
            .filter_map(|candidate| candidate.hostile_to(source, 1, case.free_for_all));
        let impact = hitscan
            .resolve_combat(contacts, |o, d, r| queries.hitscan_wall(o, d, r))
            .unwrap();
        assert_eq!(
            impact.map(|impact| (impact.entity, impact.damage)),
            case.expected_hitscan_damage.map(|amount| (target, amount))
        );
        let flight = ProjectileFlight::new(
            ProjectileBallistics {
                speed: 200.0,
                lifetime: 1.0,
                max_distance: None,
                radius: 0.0,
                terrain_radius: 0.0,
                sticks_on_impact: false,
                terrain_rebound: None,
                definition: None,
                direct: Some(definition),
                blast: None,
            },
            origin,
            direction,
            None,
        )
        .unwrap();
        let order = room.alloc_ecs_order();
        let _handle = room
            .world
            .spawn((
                EnemyProjectile {
                    source,
                    team: 1,
                    flight,
                    damage_tags: Arc::from([]),
                    split: None,
                },
                EnemyFlightOrderComponent(order),
            ))
            .id();
        let mut damage = Vec::new();
        room.advance_enemy_projectiles(&queries, FIXTURE_CONTEXT.tick, &mut damage)
            .unwrap();
        assert_eq!(
            damage
                .iter()
                .map(|hit| (hit.source, hit.target, hit.amount))
                .collect::<Vec<_>>(),
            case.expected_damage
                .map(|amount| (source, target, amount))
                .into_iter()
                .collect::<Vec<_>>(),
        );
    }
}

#[test]
fn projectile_flights_keep_peer_generation_and_report_terminal_outcomes() {
    use crate::mover_settings::MoverCatalog;

    let ground = fixture_ground();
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
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    let mut context = FIXTURE_CONTEXT;
    let owner = BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    let other = BodyId {
        entity: 0xa100_0101,
        generation: 1,
    };
    let first = flight_fixture(owner, 1.0);
    let second = flight_fixture(other, 1.0);
    let token = first.token;
    assert_eq!(token, second.token);
    for (connection, owner, flight) in [(7, owner, first), (8, other, second)] {
        let (outcomes, hits) = simulation
            .advance_projectiles(&queries, connection, owner, vec![flight], context, |_| true)
            .unwrap();
        assert!(outcomes.is_empty() && hits.is_empty());
    }
    let old_handle = simulation
        .player_flight_entities_by_connection(7)
        .unwrap()
        .1[0];
    let other_handle = simulation
        .player_flight_entities_by_connection(8)
        .unwrap()
        .1[0];

    context.tick += 3;
    let owner = BodyId {
        generation: 2,
        ..owner
    };
    let (outcomes, hits) = simulation
        .advance_projectiles(&queries, 7, owner, Vec::new(), context, |_| true)
        .unwrap();
    assert!(outcomes.is_empty() && hits.is_empty());
    assert!(simulation.world.get::<AdmittedFlight>(old_handle).is_none());
    assert!(
        simulation
            .world
            .get::<AdmittedFlight>(other_handle)
            .is_some()
    );

    let (outcomes, hits) = simulation
        .advance_projectiles(&queries, 8, other, Vec::new(), context, |_| true)
        .unwrap();
    assert!(hits.is_empty());
    assert!(matches!(
        outcomes.as_slice(),
        [FlightOutcome::Ended {
            token: observed,
            travelled,
            impact: false,
            point: None,
            authoritative_explosion: false,
            impact_count: 1,
        }]
            if *observed == token && (*travelled - 0.04).abs() < 1e-12
    ));
    assert!(
        simulation
            .world
            .get::<AdmittedFlight>(other_handle)
            .is_none()
    );

    let too_far = flight_fixture(owner, 10_000_000.0);
    let (outcomes, hits) = simulation
        .advance_projectiles(&queries, 7, owner, vec![too_far], context, |_| true)
        .unwrap();
    assert!(hits.is_empty());
    assert!(matches!(outcomes.as_slice(), [FlightOutcome::Failed(observed)] if *observed == token));
    assert!(simulation.player_flight_entities_by_connection(7).is_none());
    assert!(simulation.world.entities().is_empty());
}

#[test]
fn broken_bot_indexes_are_errors_and_do_not_partially_respawn_a_batch() {
    use crate::mover_settings::MoverCatalog;

    let context = FIXTURE_CONTEXT;
    let ground = fixture_ground();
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
    let mut simulation = RoomSimulation::new(fixture_bots()).unwrap();
    let first = BOT_ENTITY;
    let second = first + 1;
    let first_handle = simulation.actors_index().by_wire[&first];
    let broken_handle = simulation.actors_index().by_wire[&second];
    simulation
        .apply_bot_impact(7, context.tick, context, &fixture_impact(first, 100.0))
        .unwrap();
    simulation
        .world
        .entity_mut(broken_handle)
        .remove::<BotState>();
    let missing = |error: CombatError| {
        assert!(matches!(error, CombatError::MissingBot { wire, entity }
            if wire == second && entity == broken_handle));
    };
    missing(simulation.bodies().err().unwrap());
    missing(simulation.body_healths().unwrap_err());
    missing(simulation.debug_actors().err().unwrap());
    missing(simulation.for_each_body_mut(|_| {}).unwrap_err());
    missing(simulation.record_poses(&queries, context.tick).unwrap_err());
    missing(
        simulation
            .apply_bot_impact(7, context.tick, context, &fixture_impact(second, 1.0))
            .err()
            .unwrap(),
    );
    let next_bot = simulation.actors_index().next_bot;
    missing(
        simulation
            .respawn_due(context.tick + 1, context.now + BOT_RESPAWN_TIME)
            .err()
            .unwrap(),
    );
    assert_eq!(simulation.actors_index().next_bot, next_bot);
    assert_eq!(simulation.actors_index().by_wire[&first], first_handle);
    assert!(state(&simulation, first).unwrap().bot.dead);

    // A present component with a different wire identity is also invalid,
    // rather than an empty body list or a different target to damage.
    let mut simulation = RoomSimulation::new(fixture_bots()).unwrap();
    simulation.body_mut(first).unwrap().entity = second;
    assert!(
        matches!(simulation.bodies(), Err(CombatError::BotIdentity { wire, actual })
        if wire == first && actual == second)
    );
}

#[test]
fn missing_flight_component_is_explicit_and_retirement_is_idempotent() {
    use crate::mover_settings::MoverCatalog;

    let ground = fixture_ground();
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
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    let owner = BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    simulation
        .advance_projectiles(
            &queries,
            7,
            owner,
            vec![flight_fixture(owner, 1.0)],
            FIXTURE_CONTEXT,
            |_| true,
        )
        .unwrap();
    let entity = simulation
        .player_flight_entities_by_connection(7)
        .unwrap()
        .1[0];
    simulation
        .world
        .entity_mut(entity)
        .remove::<AdmittedFlight>();
    assert!(matches!(
        simulation.advance_projectiles(&queries, 7, owner, Vec::new(), FIXTURE_CONTEXT, |_| true),
        Err(CombatError::MissingFlight { connection: 7, entity: missing }) if missing == entity
    ));
    simulation.retire_projectiles(7);
    simulation.retire_projectiles(7);
    simulation.clear_projectiles();
    simulation.clear_projectiles();
    assert!(simulation.world.entities().is_empty());
    assert!(simulation.player_flight_entities_by_connection(7).is_none());
}

#[test]
fn stale_generation_does_not_retire_or_advance_the_replacement_flight() {
    use crate::mover_settings::MoverCatalog;

    let ground = fixture_ground();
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
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    let owner = BodyId {
        entity: 0xa000_0102,
        generation: 2,
    };
    let old = BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    simulation
        .advance_projectiles(
            &queries,
            7,
            owner,
            vec![flight_fixture(owner, 1.0)],
            FIXTURE_CONTEXT,
            |_| true,
        )
        .unwrap();
    let handle = simulation
        .player_flight_entities_by_connection(7)
        .unwrap()
        .1[0];
    let later = ShotContext {
        tick: FIXTURE_CONTEXT.tick + 3,
        ..FIXTURE_CONTEXT
    };
    let (outcomes, hits) = simulation
        .advance_projectiles(
            &queries,
            7,
            old,
            vec![flight_fixture(old, 1.0)],
            later,
            |_| true,
        )
        .unwrap();
    assert!(outcomes.is_empty() && hits.is_empty());
    assert_eq!(
        simulation
            .player_flight_entities_by_connection(7)
            .unwrap()
            .1,
        [handle]
    );
    assert_eq!(simulation.world.entities().len(), 1);
    assert!(matches!(
        simulation.advance_projectiles(
            &queries,
            7,
            BodyId {
                entity: old.entity,
                ..owner
            },
            Vec::new(),
            later,
            |_| true
        ),
        Err(CombatError::FlightOwnerIdentity { .. })
    ));
    let (outcomes, hits) = simulation
        .advance_projectiles(&queries, 7, owner, Vec::new(), later, |_| true)
        .unwrap();
    assert!(hits.is_empty());
    assert!(
        matches!(outcomes.as_slice(), [FlightOutcome::Ended { travelled, .. }]
        if (*travelled - 0.04).abs() < 1e-12)
    );
    assert!(simulation.world.entities().is_empty());
}

#[test]
fn duplicate_or_exhausted_bot_identities_are_rejected_at_admission() {
    let mut bots = fixture_bots();
    bots[1].entity = bots[0].entity;
    assert!(matches!(
        RoomSimulation::new(bots),
        Err(CombatError::BotIdInUse(BOT_ENTITY))
    ));
    let mut bots = fixture_bots();
    bots[1].entity = u32::MAX;
    assert!(matches!(
        RoomSimulation::new(bots),
        Err(CombatError::BotIdsExhausted)
    ));
}
