use super::*;

#[test]
fn junkenstein_participant_queries_use_live_room_bodies_and_reject_unknown_filters() {
    use serde_json::json;
    let catalog = BotCatalog::from_json(
        &json!({
            "heroes":{"0x01":{"name":"fixture","body":"0x02","health":100}},
            "maps":{"0x03":{"hints":{},"spawners":[
                {"hero":"0x01","team":1,"position":[0,0,0],"rotation":[0,0,0,1],"graphs":[]},
                {"hero":"0x01","team":1,"position":[0,0,0],"rotation":[0,0,0,1],"graphs":[]},
                {"hero":"0x01","team":0,"position":[0,0,0],"rotation":[0,0,0,1],"graphs":[]},
                {"hero":"0x01","team":1,"position":[0,0,0],"rotation":[0,0,0,1],"graphs":[]}
            ]}}
        })
        .to_string(),
    )
    .unwrap();
    let mut bodies = RoomSimulation::new(catalog.make(3, |_| BotWalk::default())).unwrap();
    bodies
        .for_each_body_mut(|bot| bot.dead = bot.entity == BOT_ENTITY + 1)
        .unwrap();
    let gate = JunkensteinGate {
        entity: 0x8000_0032,
        position: [0.0; 3],
        graph: 0x0ca7,
    };
    let graphs = Arc::new(
        GraphStore::from_json(br#"{"version":1,"graphs":[],"bodies":{},"missing":[]}"#).unwrap(),
    );
    let anchors = Arc::new(SpawnAnchors::default());
    let gate_variables = Variables::new();
    let mut result_action = None;
    let mut screens_complete = false;
    let site = Site {
        entity: GAME_MODE_ENTITY,
        instance: 1,
        graph: 0x0cba,
        node: Some(56),
    };
    let filter =
        json!({"$":"STUConfigVarFilter","m_84065FD1":1,"m_1E14CCA8":0x1000000,"m_4EA686DB":0x10});
    bodies.with_encounter_script_world(
        graphs,
        crate::game_content::JUNKENSTEIN_REVENGE,
        gate,
        anchors,
        gate_variables,
        0,
        0,
        None,
        &mut result_action,
        &mut screens_complete,
        |world| {
            assert_eq!(
                world.participant_targets(site, &filter),
                Some(vec![BOT_ENTITY, BOT_ENTITY + 3])
            );
            let mut unsupported = filter.clone();
            unsupported["m_condition"] = json!(true);
            assert_eq!(world.participant_targets(site, &unsupported), None);
            let mut unsupported = filter.clone();
            unsupported["m_1E14CCA8"] = json!(0x800000);
            assert_eq!(world.participant_targets(site, &unsupported), None);
            assert_eq!(
                world.participant_targets(Site { entity: 0, ..site }, &filter),
                None
            );
            let mut unsupported = filter.clone();
            unsupported["m_B486603E"] = json!(0);
            assert_eq!(world.participant_targets(site, &unsupported), None);
        },
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the separately prepared 104319 Junkenstein collision and graph data"]
fn junkenstein_prepares_all_card_difficulties_and_challenges() {
    use crate::game_content::JUNKENSTEIN_MAP;
    const JUNKENSTEIN_CARDS: &[u32] = &[
        0x3c, 0x3d, 0x4a, 0x3e, 0x43, 0x44, 0x49, 0x45, 0x16b, 0x16c, 0x16d, 0x16e, 0x16f, 0x170,
    ];

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    for &index in JUNKENSTEIN_CARDS {
        let card = JunkensteinCard::from_index(index).unwrap();
        let map = maps
            .game_map(
                JUNKENSTEIN_MAP,
                card.mode,
                "Junkenstein's Revenge",
                false,
                &[card.players, 0],
            )
            .unwrap();
        assert!(map.placeables.contains(&50));
        let scene = assets
            .prepare_junkenstein(map, card, 0)
            .unwrap_or_else(|error| panic!("{index:03X}: {error}"));
        assert!(scene.movement_ready());
        let bytes = scene.mode_ui().as_bytes();
        let mut wire = crate::bits::BitReader::new(bytes);
        assert_eq!(wire.bits(2).unwrap(), 0); // observer full frame
        let snapshot = scene.encounter_snapshot().unwrap();
        let mut id = 0;
        let mut descriptors = Vec::new();
        loop {
            let delta = wire.w_u16().unwrap();
            if delta == 0 {
                break;
            }
            id += delta;
            let graph = wire.bits(16).unwrap() as u32;
            assert_eq!(wire.bits(2).unwrap(), 0); // descriptor local to this entity
            let parent = if wire.bit().unwrap() {
                Some((
                    wire.w_var().unwrap().try_into().unwrap(),
                    wire.w_var().unwrap().try_into().unwrap(),
                ))
            } else {
                None
            };
            if id == 1 {
                // The client common UI root differs from the server common graph.
                assert_eq!((graph, parent), (0x0cb6, None));
            } else {
                assert_eq!(snapshot.instances[&id].graph, graph);
                assert_eq!(snapshot.instances[&id].parent, parent);
            }
            assert!(!wire.bit().unwrap()); // no descriptor references
            descriptors.push((id, graph, parent));
            assert!(descriptors.len() <= snapshot.instances.len());
        }
        let hud = descriptors
            .iter()
            .find(|(_, graph, parent)| *graph == 0x0cbb && *parent == Some((2, 6)))
            .expect("common HUD descriptor")
            .0;
        for (graph, parent) in [
            (0x0cb6, None),
            (0x0c8c, None),
            (0x0cbb, Some((2, 6))),
            (0x03f2, Some((hud, 44))),
            (0x180a, Some((hud, 45))),
            (0x1188, Some((2, 68))),
        ] {
            assert!(
                descriptors
                    .iter()
                    .any(|(_, actual, actual_parent)| *actual == graph && *actual_parent == parent),
                "card {index:03X} missing HUD descriptor {graph:04X} with parent {parent:?}"
            );
        }
        let gate = scene.junkenstein_gate().unwrap();
        assert_eq!(gate.entity, 0x8000_0032);
        assert_eq!(gate.graph, 0x0ca7);
        assert_eq!(
            gate.position,
            [89.34700012207031, 12.671699523925781, -62.7287712097168]
        );
        let snapshot = scene.encounter_snapshot().unwrap();
        assert!(
            !snapshot
                .diagnostics
                .iter()
                .any(|diagnostic| matches!(&diagnostic.issue,
            script_init::Issue::Expression(crate::script_expr::EvalError::UnsupportedConfig(class))
                if class=="STU_A753DC79")),
            "card {index:03X}: {:?}",
            snapshot.diagnostics
        );
        assert_eq!(
            snapshot.variables.get(&6751),
            Some(&Value::Asset(card.difficulty))
        );
        for flag in [0x7d53, 0x7d54, 0x7d60, 0x7d61, 0x7d62, 0x7d63] {
            assert_eq!(
                snapshot.variables.get(&flag) == Some(&Value::Bool(true)),
                card.challenge == Some(flag)
            );
        }
        assert_eq!(
            snapshot.variables.get(&0x7e0f),
            (index == 0x16f).then_some(&Value::Float(1.0))
        );
        assert_eq!(
            snapshot.variables.get(&8439),
            Some(&Value::Array(vec![Value::Entity(gate.entity)]))
        );
        assert!(
            !snapshot
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.site.graph == 0x0c8c
                    && matches!(diagnostic.site.node, Some(6 | 15 | 263))),
            "{:?}",
            snapshot.diagnostics
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein runtime"]
fn normal_cassidy_receives_victory_view_and_result() {
    use crate::game_content::{JUNKENSTEIN_MAP, MapCatalog};
    use crate::{
        npc_catalog::{NpcCatalog, encounter_definition},
        script_enemy::EnemySpawn,
        script_init::{CreationKind, EntityCreation},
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
    let boss = crate::pve_encounter::navigation::ROADHOG;
    let catalog = NpcCatalog::load(runtime.join("data/junkenstein/junkenstein-npcs.json")).unwrap();
    let definition =
        encounter_definition(Some(&catalog), &assets.graphs, scene.heroes(), boss).unwrap();
    let request = EntityCreation {
        position: [82.63870239257813, 12.682595252990723, -83.56700115966802],
        kind: CreationKind::Hero {
            hero: boss,
            team: 1,
            yaw: 180.0,
            flags: [Value::Bool(false), Value::Bool(false)],
            controller: Some(assets.graphs.enemy_pair(boss).unwrap().controller),
            skin: None,
        },
    };
    let subject = scene
        .bot_simulation()
        .0
        .create_enemy(EnemySpawn {
            graphs: Arc::clone(&assets.graphs),
            codecs: Arc::clone(assets.codecs.as_ref().unwrap()),
            definition: &definition,
            request: &request,
            mode: card.mode,
            mode_variables: Arc::new(Variables::from([
                (6751, Value::Asset(card.difficulty)),
                (9948, Value::Integer(0)),
            ])),
            tick: FIRST_TICK,
            walk: BotWalk::default(),
            gate: None,
        })
        .unwrap();
    assert_eq!(
        scene.simulation.boss_view_subjects().unwrap()[&subject]
            .tags
            .presence(0x0d60_0000_0000_011e),
        Some(true)
    );
    let hero = scene.heroes().find_hero("Cassidy").unwrap();
    let mover = scene.player_spawn_mover(hero.body, 0).unwrap();
    let entity = 0xa000_0101;
    let mut owner = scene
        .owner_body_runtime(
            hero,
            OwnerBodySpawn {
                slot: 0,
                controller: entity - 1,
                entity,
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
    for (message, params) in [
        (
            crate::pve_encounter::messages::VICTORY_VIEW,
            Variables::from([(0x390, Value::Bool(true)), (8, Value::Entity(entity))]),
        ),
        (
            crate::pve_encounter::messages::VICTORY_VIEW,
            Variables::from([(0x390, Value::Bool(false))]),
        ),
        (
            crate::pve_encounter::messages::VICTORY_VIEW,
            Variables::from([(0x390, Value::Bool(true)), (8, Value::Entity(subject))]),
        ),
        (
            crate::pve_encounter::messages::VICTORY_VIEW,
            Variables::from([(0x390, Value::Bool(false))]),
        ),
        (
            crate::pve_encounter::messages::ENCOUNTER_RESULT,
            Variables::from([
                (0x3ae, Value::Bool(true)),
                (0x3ad, Value::Entity(subject)),
                (0x3b4, Value::Bool(true)),
                (0x3b5, Value::Integer(3)),
            ]),
        ),
    ] {
        owner.set_deadeye_scene(&scene, 0).unwrap();
        assert!(
            owner
                .receive_defender_message(DefenderMessage {
                    target: None,
                    source: GAME_MODE_ENTITY,
                    message,
                    parameters: params,
                })
                .unwrap()
                > 0
        );
        let snapshot = owner.snapshot().unwrap();
        assert!(
            snapshot.initialization_complete(),
            "message {message:X}: {:?}",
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
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires separately prepared 104319 Junkenstein runtime"]
fn configured_normal_validation_changes_gate_capacity_and_scopes_immunity() {
    use crate::game_content::JUNKENSTEIN_MAP;
    use crate::pve_encounter::validation::JunkensteinValidation;

    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let mut assets = SceneAssets::load(&runtime).unwrap();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let prepare = |assets: &SceneAssets, index| {
        let card = JunkensteinCard::from_index(index).unwrap();
        let map = maps
            .game_map(
                JUNKENSTEIN_MAP,
                card.mode,
                "Junkenstein's Revenge",
                false,
                &[4, 0],
            )
            .unwrap();
        assets.prepare_junkenstein(map, card, 0).unwrap()
    };
    let capacity = |scene: &PreparedScene| {
        scene.gate_resolved_variable(
            0,
            crate::script_expr::Variable {
                scope: crate::script_expr::Scope::Entity,
                id: 7786,
            },
        )
    };
    let default = prepare(&assets, 0x3c);
    let harder = prepare(&assets, 0x3d);
    assert!(!default.protects_cassidy(Some(CASSIDY)));
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        file.path(),
        br#"{"protected_hero":"0x02E0000000000042","gate_capacity":1000000000}"#,
    )
    .unwrap();
    assets.set_junkenstein_validation(JunkensteinValidation::load(file.path()).unwrap());
    let configured = prepare(&assets, 0x3c);
    assert!(configured.protects_cassidy(Some(CASSIDY)));
    assert!(!configured.protects_cassidy(Some(crate::game_heroes::SOLDIER)));
    assert_eq!(capacity(&configured), Some(Value::Float(1_000_000_000.0)));
    assert_ne!(capacity(&default), capacity(&configured));
    let untouched = prepare(&assets, 0x3d);
    assert!(!untouched.protects_cassidy(Some(CASSIDY)));
    assert_eq!(capacity(&untouched), capacity(&harder));
    assert_eq!(untouched.mode_ui().as_bytes(), harder.mode_ui().as_bytes());
}
