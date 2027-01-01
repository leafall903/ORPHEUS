use super::*;
use crate::script_init::{WorldEntities as _, WorldMovement as _, WorldSpatial as _};
use crate::{
    game_content::TaggedPlacementPosition,
    pvp_mode::START_IMMEDIATELY,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPublicationSubject, RoomTaggedPlacements, ScriptEnvResource},
    },
    script_graph::asset_guid,
    script_init::{Component, MAX_INIT_WORK, Root, World as ScriptWorld},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};
use bevy_ecs::{entity::Entity, world::World as EcsWorld};
use serde_json::Value as Json;
use std::collections::BTreeSet;

#[test]
fn static_anchors_require_a_valid_rotation_for_facing() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-tagged-scene-pose-v1.json"
    ))
    .unwrap();
    let rows: Vec<TaggedPlacementPosition> =
        serde_json::from_value(contract["input"]["placements"].clone()).unwrap();
    let mut world = bevy_ecs::world::World::new();
    let graphs =
        GraphStore::from_json(br#"{"version":1,"graphs":[],"bodies":{},"missing":[]}"#).unwrap();
    world.insert_resource(ScriptEnvResource::new(Arc::new(graphs), 0));
    world.insert_resource(RoomTaggedPlacements::new(&rows));
    let subject = world
        .spawn(RoomPublicationSubject {
            wire: GAME_MODE_ENTITY,
            position: None,
        })
        .id();
    let mut host = RoomScriptWorld::new(&mut world, subject);
    let entity = MAP_ENTITY_BIT | rows[0].placeable;
    let expected = &contract["expected"];
    let vector = |key: &str| serde_json::from_value::<[f64; 3]>(expected[key].clone()).unwrap();
    assert_eq!(host.position(entity), Some(vector("position")));
    for (a, b) in host
        .forward(entity)
        .unwrap()
        .into_iter()
        .zip(vector("forward"))
    {
        assert!((a - b).abs() < 1e-6);
    }
    for id in expected["unavailable"].as_array().unwrap() {
        assert_eq!(
            host.forward(MAP_ENTITY_BIT | id.as_u64().unwrap() as u32),
            None
        );
    }
}

fn for_each_arena(
    mut verify: impl FnMut(
        &SceneAssets,
        &crate::script_graph::Graph,
        &crate::script_graph::Node,
        crate::script_expr::Variable,
        &[TaggedPlacementPosition],
        &Json,
        &mut EcsWorld,
        Entity,
    ),
) {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/tagged-placement-pose-v1.json"
    ))
    .unwrap();
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    for case in contract["prepared_cases"].as_array().unwrap() {
        let mode = asset_guid(&case["mode"]).unwrap();
        let tag = asset_guid(&case["tag"]).unwrap();
        let graph = assets
            .graphs
            .graph(assets.graphs.mode_scripts(mode).unwrap().graph.unwrap())
            .unwrap();
        let collect = graph
            .nodes
            .iter()
            .find(|node| {
                node.class == "STU_42578342"
                    && node
                        .field("m_9C7BD8B8")
                        .and_then(crate::script_expr::target_tag_config)
                        == Some(tag)
            })
            .unwrap();
        let output = crate::script_expr::dynamic(collect.field("m_4AEEE6A1").unwrap())
            .unwrap()
            .unwrap();
        let map = maps
            .game_map(
                asset_guid(&case["map"]).unwrap(),
                mode,
                "Arena",
                false,
                &[3, 3],
            )
            .unwrap();
        let anchors: Vec<_> = map
            .tagged_placement_positions
            .iter()
            .filter(|row| row.target_tags.contains(&tag))
            .cloned()
            .collect();
        assert_eq!(anchors.len(), case["count"].as_u64().unwrap() as usize);
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let world = &mut scene.simulation_mut().world;
        let subject = world
            .spawn(RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            })
            .id();
        verify(
            &assets, graph, collect, output, &anchors, case, world, subject,
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 area mode graphs, rules and arena placements"]
fn prepared_area_entry_retires_preplaced_body_and_collects_anchors() {
    use crate::{
        pvp_rules::{CustomModeRules, SettingRow},
        room_script_world::components::AreaModeRules,
        script_expr::{Scope, dynamic, target_tag_config},
        script_graph::Node,
        script_init::Site,
    };

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-area-entry-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let mode = asset_guid(&input["mode"]).unwrap();
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let graph = assets
        .graphs
        .graph(assets.graphs.mode_scripts(mode).unwrap().graph.unwrap())
        .unwrap();

    // Discover the unique path from an ordinary startup entry. Its rid is a
    // regression observation only, never the selector for the execution scope.
    let next = |node: &Node, class: &str| {
        let mut matches = node
            .links("m_outPlug")
            .filter(|&(_, plug)| plug == "m_inPlug")
            .filter_map(|(pos, _)| graph.node(pos?))
            .filter(|linked| linked.class == class && linked.runs_on_server());
        let first = matches.next();
        assert!(matches.next().is_none());
        first
    };
    let mut paths = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|node| node.class == "STUStatescriptEntry" && node.runs_on_server())
        .filter_map(|entry| {
            let setup = next(entry, "STU_12F5D52D")?;
            let retire = next(setup, "STU_523EE38D")?;
            let collect = next(retire, "STU_42578342")?;
            Some([entry, setup, retire, collect])
        });
    let path = paths.next().unwrap();
    assert!(paths.next().is_none());
    let [entry, setup, retire, collect] = path;
    assert_eq!(
        u64::from(entry.rid),
        expected["entry_rid"].as_u64().unwrap()
    );
    let scope = Arc::new(BTreeSet::from(path.map(|node| node.pos)));
    let outside = path
        .iter()
        .flat_map(|node| node.links("m_outPlug"))
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| !scope.contains(&node.pos))
        .map(|node| node.state.unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        outside.len() as u64,
        expected["outside_states"].as_u64().unwrap()
    );

    let live_tag = asset_guid(&expected["live_tag"]).unwrap();
    let anchor_tag = target_tag_config(&collect.fields["m_9C7BD8B8"]).unwrap();
    assert_eq!(Some(anchor_tag), asset_guid(&expected["anchor_tag"]));
    let previous = dynamic(&retire.fields["m_entity"]).unwrap().unwrap();
    let anchors = dynamic(&collect.fields["m_4AEEE6A1"]).unwrap().unwrap();
    let assignments = setup.fields["m_143D4C5B"].as_array().unwrap();
    let variable = |key: &str| {
        let id = u32::try_from(expected[key].as_u64().unwrap()).unwrap();
        assignments
            .iter()
            .filter_map(|item| dynamic(&item["m_out_Var"]).unwrap())
            .find(|var| var.scope == Scope::Instance && var.id == id)
            .unwrap()
    };
    let lookup = assignments
        .iter()
        .find(|item| dynamic(&item["m_out_Var"]).unwrap() == Some(previous))
        .unwrap();
    assert_eq!(
        target_tag_config(&lookup["m_value"]["m_9C7BD8B8"]),
        Some(live_tag)
    );
    let definition = asset_guid(&expected["definition"]).unwrap();
    let site = Site {
        entity: GAME_MODE_ENTITY,
        instance: 1,
        graph: graph.index,
        node: Some(setup.pos),
    };
    let rows = |values: &Json| {
        serde_json::from_value::<Vec<[u32; 2]>>(values.clone())
            .unwrap()
            .into_iter()
            .map(|[id, raw]| SettingRow {
                id,
                raw,
                value_type: 1,
            })
            .collect::<Vec<_>>()
    };
    for arena in input["arenas"].as_array().unwrap() {
        let preplaced = arena["preplaced"]
            .as_u64()
            .map(|id| MAP_ENTITY_BIT | u32::try_from(id).unwrap());
        for case in input["rules"].as_array().unwrap() {
            let rules = CustomModeRules {
                map_overrides: rows(&case["map"]),
                mode_overrides: rows(&case["mode"]),
            };
            let map = maps
                .game_map(
                    asset_guid(&arena["map"]).unwrap(),
                    mode,
                    "Arena",
                    false,
                    &[3, 3],
                )
                .unwrap();
            let ordered: Vec<_> = map
                .tagged_placement_positions
                .iter()
                .filter(|row| row.target_tags.contains(&anchor_tag))
                .map(|row| Value::Entity(MAP_ENTITY_BIT | row.placeable))
                .collect();
            assert_eq!(ordered.len() as u64, arena["anchors"].as_u64().unwrap());
            assert_eq!(
                ordered[0],
                Value::Entity(
                    MAP_ENTITY_BIT | u32::try_from(arena["first"].as_u64().unwrap()).unwrap()
                )
            );
            let mut scene = assets.prepare_custom_room(map, 0, &rules).unwrap();
            let world = &mut scene.simulation_mut().world;
            let seed = world.resource::<AreaModeRules>().0.clone();
            let subject = world
                .spawn(RoomPublicationSubject {
                    wire: GAME_MODE_ENTITY,
                    position: None,
                })
                .id();
            let mut host = RoomScriptWorld::new(world, subject);
            assert_eq!(host.ruleset_present(2548), Some(false));
            assert_eq!(
                host.live_tag_targets(site, live_tag),
                Some(preplaced.into_iter().collect())
            );
            if let Some(wire) = preplaced {
                assert_eq!(host.entity_definition(site, wire), Some(definition));
                assert_eq!(host.entity_exists(wire), Some(true));
            }
            let vm = Component::start(
                Arc::clone(&assets.graphs),
                GAME_MODE_ENTITY,
                seed.clone(),
                vec![Root::scoped(1, graph.index, Arc::clone(&scope))],
                0,
                &mut host,
                MAX_INIT_WORK,
            )
            .unwrap();
            let snapshot = vm.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
            assert!(snapshot.tolerated_unknowns.is_empty());
            assert_eq!(snapshot.variables, seed);
            assert_eq!(snapshot.instances.len(), 1);
            assert!(
                outside
                    .iter()
                    .all(|id| !snapshot.instances[&1].states.contains_key(id))
            );
            assert!(snapshot.pending_timers.is_empty() && snapshot.bindings.is_empty());
            for (id, key, output) in [
                (11024, "seconds", "duration_variable"),
                (29232, "lead", "lead_variable"),
            ] {
                let expected_value = Value::Integer(case[key].as_i64().unwrap());
                assert_eq!(seed.get(&id), Some(&expected_value));
                assert_eq!(
                    vm.resolved_variable(1, variable(output)),
                    Some(expected_value)
                );
            }
            assert_eq!(
                vm.resolved_variable(1, previous),
                Some(Value::Entity(preplaced.unwrap_or(0)))
            );
            assert_eq!(
                vm.resolved_variable(1, variable("definition_variable")),
                Some(Value::Asset(definition))
            );
            assert_eq!(
                vm.resolved_variable(1, anchors),
                Some(Value::Array(ordered))
            );
            assert_eq!(host.live_tag_targets(site, live_tag), Some(Vec::new()));
            if let Some(wire) = preplaced {
                assert_eq!(host.entity_exists(wire), Some(false));
                assert_eq!(host.entity_definition(site, wire), None);
            }
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 arena mode graphs, rules and rigid placements"]
fn prepared_area_entries_create_once_after_wait_and_recheck_the_live_count() {
    use crate::{
        room_script_world::components::AreaModeRules,
        script_expr::{dynamic, target_tag_config, to_float, to_int},
        script_graph::Node,
        script_init::{Site, StateKind},
        script_runtime::FRAME_MS,
    };
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-area-first-create-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let mut maps = BTreeSet::new();
    for_each_arena(
        |assets, graph, collect, output, anchors, case, world, subject| {
            assert!(maps.insert(asset_guid(&case["map"]).unwrap()));
            let switch = "STUStatescriptStateBooleanSwitch";
            let stack = "STUStatescriptStateStack";
            let linked = |node: &Node, plug: &str, class: &str| {
                let mut matching = node
                    .links(plug)
                    .filter_map(|(pos, _)| graph.node(pos?))
                    .filter(|target| target.class == class && target.runs_on_server());
                let first = matching.next().unwrap();
                assert!(matching.next().is_none());
                first
            };
            let parent = |target: &Node, class: &str| {
                let mut sources = graph.nodes.iter().filter(|node| {
                    node.class == class
                        && node.runs_on_server()
                        && node
                            .links("m_outPlug")
                            .any(|(pos, _)| pos == Some(target.pos))
                });
                let source = sources.next().unwrap();
                assert!(sources.next().is_none());
                source
            };
            let retire = parent(collect, "STU_523EE38D");
            let setup = parent(retire, "STU_12F5D52D");
            let entry = parent(setup, "STUStatescriptEntry");
            let mut starts = graph
                .entries
                .iter()
                .flatten()
                .filter_map(|&pos| graph.node(pos))
                .filter(|node| node.class == "STUStatescriptEntry" && node.runs_on_server())
                .filter(|node| {
                    [switch, stack].iter().all(|class| {
                        node.links("m_outPlug")
                            .filter_map(|(pos, _)| graph.node(pos?))
                            .any(|child| child.class == *class)
                    })
                });
            let start = starts.next().unwrap();
            assert!(starts.next().is_none());
            assert_eq!(
                [entry.rid, start.rid],
                serde_json::from_value::<[u16; 2]>(expected["startup_rids"].clone()).unwrap()
            );

            let enabled = linked(start, "m_outPlug", switch);
            let weighted = linked(start, "m_outPlug", stack);
            let regular = linked(weighted, "m_subgraphPlug", stack);
            let wait = linked(enabled, "m_trueSubgraphPlug", "STUStatescriptStateWait");
            let ready = linked(wait, "m_onFinishedPlug", switch);
            let cooldown = linked(ready, "m_falseSubgraphPlug", "STUStatescriptStateChaseVar");
            let shortage = linked(ready, "m_trueSubgraphPlug", switch);
            let latch = linked(shortage, "m_onTruePlug", "STUStatescriptActionSetVar");
            let select = linked(latch, "m_outPlug", "STU_12F5D52D");
            let create = linked(select, "m_outPlug", "STUStatescriptActionCreateEntity");
            let scope = BTreeSet::from(
                [
                    entry, setup, retire, collect, start, enabled, weighted, regular, wait, ready,
                    cooldown, shortage, latch, select, create,
                ]
                .map(|node| node.pos),
            );
            let excluded = linked(shortage, "m_falseSubgraphPlug", switch);
            assert!(!scope.contains(&excluded.pos));
            let var = |config: &Json| dynamic(config).unwrap().unwrap();
            let created = var(&create.fields["m_E95B313B"]);
            assert_eq!(created, var(&retire.fields["m_entity"]));
            let selected = var(&select.fields["m_143D4C5B"][0]["m_out_Var"]);
            let operands = &shortage.fields["m_condition"]["m_expression"]["m_dynamicVars"];
            let quota = var(&operands[1]);
            let ordinary = var(&regular.fields["m_out_Var"]);
            assert_eq!(ordinary, var(&operands[0]));
            let bonus = var(&weighted.fields["m_out_Var"]);
            let tag = |node: &Node| {
                target_tag_config(&node.fields["m_value"]["m_configVars"][0]["m_9C7BD8B8"]).unwrap()
            };
            let all_tag = tag(regular);
            let weighted_tag = tag(weighted);
            assert_eq!(Some(all_tag), asset_guid(&expected["all_tag"]));
            assert_eq!(Some(weighted_tag), asset_guid(&expected["weighted_tag"]));
            let site = Site {
                entity: GAME_MODE_ENTITY,
                graph: graph.index,
                instance: 1,
                node: Some(create.pos),
            };
            let seed = world.resource::<AreaModeRules>().0.clone();
            let mut host = RoomScriptWorld::new(world, subject);
            let mut vm = Component::start(
                Arc::clone(&assets.graphs),
                GAME_MODE_ENTITY,
                seed,
                vec![Root::scoped(1, graph.index, Arc::new(scope))],
                0,
                &mut host,
                MAX_INIT_WORK,
            )
            .unwrap();
            let clean = |vm: &Component| {
                let snap = vm.snapshot().unwrap();
                assert!(snap.diagnostics.is_empty(), "{:?}", snap.diagnostics);
                assert!(snap.tolerated_unknowns.is_empty());
                assert_eq!(snap.instances.len(), 1);
                assert!(
                    !snap.instances[&1]
                        .states
                        .contains_key(&excluded.state.unwrap())
                );
            };
            let number = |vm: &Component, variable| {
                let value = vm.resolved_variable(1, variable).unwrap();
                assert!(
                    matches!(value, Value::Integer(_) | Value::Float(_)),
                    "{value:?}"
                );
                to_float(&value)
            };
            clean(&vm);
            let due = expected["wait_ms"].as_u64().unwrap();
            let timers = &vm.snapshot().unwrap().pending_timers[&1];
            assert_eq!(timers.len(), 1);
            assert_eq!(
                (timers[0].raw_state, timers[0].due_ms),
                (wait.state.unwrap(), due)
            );
            assert_eq!(
                number(&vm, quota),
                expected["regular_count"].as_f64().unwrap()
            );
            assert_eq!(
                vm.resolved_variable(1, output),
                Some(Value::Array(
                    anchors
                        .iter()
                        .map(|anchor| Value::Entity(MAP_ENTITY_BIT | anchor.placeable))
                        .collect()
                ))
            );
            for now in [0, due - 1] {
                vm.advance_clock(now, &mut host).unwrap();
                clean(&vm);
                assert_eq!(host.live_tag_targets(site, all_tag), Some(Vec::new()));
                assert_eq!(host.live_tag_targets(site, weighted_tag), Some(Vec::new()));
                assert_eq!(number(&vm, ordinary), 0.0);
                assert_eq!(number(&vm, bonus), 0.0);
                assert!(vm.snapshot().unwrap().instances[&1].states[&wait.state.unwrap()].active);
            }

            vm.advance_clock(due, &mut host).unwrap();
            clean(&vm);
            let Some(Value::Entity(wire)) = vm.resolved_variable(1, created) else {
                panic!("the wait ended without an ordinary creation")
            };
            assert_eq!(host.live_tag_targets(site, all_tag), Some(vec![wire]));
            assert_eq!(
                host.entity_definition(site, wire),
                asset_guid(&expected["definition"])
            );
            let index =
                usize::try_from(to_int(&vm.resolved_variable(1, selected).unwrap(), -1)).unwrap();
            assert_eq!(host.position(wire), Some(anchors[index].position));
            // Let the authored ChaseVar release the latch. A second evaluation of
            // the shortage switch must observe the live body, not the initial zero.
            let until = due + input["cooldown_observation_ms"].as_u64().unwrap();
            for now in
                std::iter::once(due).chain((due + FRAME_MS..=until).step_by(FRAME_MS as usize))
            {
                vm.advance_clock(now, &mut host).unwrap();
                clean(&vm);
                assert_eq!(
                    host.live_tag_targets(site, all_tag),
                    Some(vec![wire]),
                    "at {now}"
                );
                assert_eq!(vm.resolved_variable(1, created), Some(Value::Entity(wire)));
                assert_eq!(
                    number(&vm, bonus),
                    expected["weighted_count"].as_f64().unwrap()
                );
                assert_eq!(number(&vm, ordinary), number(&vm, quota), "at {now}");
            }
            let states = &vm.snapshot().unwrap().instances[&1].states;
            let gate = &states[&shortage.state.unwrap()];
            assert!(gate.active && gate.activation >= 2);
            assert_eq!(gate.kind, StateKind::BooleanSwitch(false));
            assert!(!states[&cooldown.state.unwrap()].active);
        },
    );
    assert_eq!(
        maps,
        input["maps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| asset_guid(id).unwrap())
            .collect::<BTreeSet<_>>()
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 mode graphs and tagged anchors"]
fn prepared_mode_collects_static_anchors_with_authored_facing() {
    for_each_arena(
        |assets, graph, collect, output, anchors, case, world, subject| {
            let mut host = RoomScriptWorld::new(world, subject);
            let mut vm = Component::start(
                Arc::clone(&assets.graphs),
                GAME_MODE_ENTITY,
                Variables::new(),
                vec![Root::scoped(
                    1,
                    graph.index,
                    Arc::new(BTreeSet::from([collect.pos])),
                )],
                0,
                &mut host,
                MAX_INIT_WORK,
            )
            .unwrap();
            assert!(vm.run_host_action(1, collect.pos, &mut host).unwrap());
            let snapshot = vm.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
            let expected = anchors
                .iter()
                .map(|row| Value::Entity(MAP_ENTITY_BIT | row.placeable))
                .collect();
            assert_eq!(
                vm.resolved_variable(1, output),
                Some(Value::Array(expected))
            );
            let [_, y, _, w]: [f64; 4] = serde_json::from_value(case["rotation"].clone()).unwrap();
            for row in anchors {
                let entity = MAP_ENTITY_BIT | row.placeable;
                assert_eq!(host.position(entity), Some(row.position));
                let [x, up, z] = host.forward(entity).unwrap();
                assert!(up.abs() < 1e-6 && (x.atan2(z) - 2.0 * y.atan2(w)).abs() < 1e-6);
            }
        },
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 arena mode defaults and placements"]
fn prepared_area_rules_drive_the_authored_opening_assignments() {
    use crate::room_script_world::components::{AreaModeRules, RoomPublicationRules};
    for_each_arena(|assets, graph, _, _, _, case, world, subject| {
        let seed = &world.resource::<AreaModeRules>().0;
        assert_eq!(seed.len(), 12);
        assert!(!seed.contains_key(&crate::pvp_mode::SETTING_START_MODE));
        let setup = graph.by_rid(287).unwrap();
        let other = world
            .spawn(RoomPublicationSubject {
                wire: MAP_ENTITY_BIT | 9,
                position: None,
            })
            .id();
        assert_eq!(
            RoomScriptWorld::new(world, other).ruleset_present(2548),
            None
        );
        let mut host = RoomScriptWorld::new(world, subject);
        assert_eq!(host.ruleset_present(2548), Some(false));
        assert_eq!(host.ruleset_present(11024), Some(true));
        assert_eq!(host.ruleset(11024), Some(Value::Integer(240)));
        let mut vm = Component::start(
            Arc::clone(&assets.graphs),
            GAME_MODE_ENTITY,
            world.resource::<AreaModeRules>().0.clone(),
            vec![Root::scoped(
                1,
                graph.index,
                Arc::new(BTreeSet::from([setup.pos])),
            )],
            0,
            &mut RoomScriptWorld::new(world, subject),
            MAX_INIT_WORK,
        )
        .unwrap();
        assert!(
            vm.run_host_action(1, setup.pos, &mut RoomScriptWorld::new(world, subject))
                .unwrap()
        );
        let snapshot = vm.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        for (index, id, expected) in [(0, 9265, 240), (1, 11301, 5)] {
            let output =
                crate::script_expr::dynamic(&setup.fields["m_143D4C5B"][index]["m_out_Var"])
                    .unwrap()
                    .unwrap();
            assert_eq!(output.id, id);
            assert_eq!(
                vm.resolved_variable(1, output),
                Some(Value::Integer(expected))
            );
        }
        world
            .entity_mut(subject)
            .insert(RoomPublicationRules(Variables::from([(
                2548,
                Value::Integer(0),
            )])));
        assert_eq!(
            RoomScriptWorld::new(world, subject).ruleset_present(2548),
            Some(true)
        );
        use crate::pvp_rules::{CustomModeRules, SettingRow};
        let rules = CustomModeRules {
            map_overrides: vec![SettingRow {
                id: 11024,
                value_type: 1,
                raw: 180,
            }],
            mode_overrides: vec![
                SettingRow {
                    id: 11024,
                    value_type: 1,
                    raw: 120,
                },
                SettingRow {
                    id: 29232,
                    value_type: 0,
                    raw: 0,
                },
            ],
        };
        world.remove_resource::<AreaModeRules>();
        crate::room_script_world::components::mount_area_rules(
            world,
            &assets.graphs,
            asset_guid(&case["mode"]).unwrap(),
            0,
            Some(&rules),
        );
        let mut host = RoomScriptWorld::new(world, subject);
        assert_eq!(host.ruleset(11024), Some(Value::Integer(180)));
        assert_eq!(
            host.entity_ruleset(GAME_MODE_ENTITY, 11024),
            Some(Value::Integer(180))
        );
        assert_eq!(host.ruleset(29232), Some(Value::Integer(5)));
        world.remove_resource::<AreaModeRules>();
        assert_eq!(
            RoomScriptWorld::new(world, subject).ruleset_present(11024),
            None
        );
    });
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 arena placements and rigid definitions"]
fn prepared_mode_selects_creates_and_retires_at_a_collected_anchor() {
    use crate::{
        script_expr::{dynamic, target_tag_config, to_int},
        script_init::Site,
    };
    use std::collections::BTreeMap;

    let creation: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-anchor-creation-v1.json"
    ))
    .unwrap();
    for_each_arena(
        |assets, graph, collect, output, anchors, case, world, subject| {
            let mut host = RoomScriptWorld::new(world, subject);
            let entry = |key| {
                let rid = creation["input"][key].as_u64().unwrap();
                graph.by_rid(u16::try_from(rid).unwrap()).unwrap()
            };
            let next_action = |node: &crate::script_graph::Node| {
                let (next, _) = node
                    .links("m_outPlug")
                    .find(|(_, plug)| *plug == "m_inPlug")
                    .unwrap();
                graph.node(next.unwrap()).unwrap()
            };
            let setup = next_action(entry("setup_entry"));
            assert_eq!(setup.class, "STU_12F5D52D");
            let retire = next_action(setup);
            let retire_all = next_action(entry("reset_entry"));
            assert_eq!(retire.class, "STU_523EE38D");
            assert_eq!(retire_all.class, "STU_523EE38D");
            assert_eq!(next_action(retire).pos, collect.pos);
            let created = dynamic(retire.field("m_entity").unwrap()).unwrap().unwrap();
            let tag = asset_guid(&creation["input"]["live_tag"]).unwrap();
            let all_config = retire_all.field("m_entity").unwrap();
            assert_eq!(all_config["$"], "STU_EB216A0B");
            assert_eq!(target_tag_config(&all_config["m_9C7BD8B8"]), Some(tag));

            let mut scope = BTreeSet::from([collect.pos, retire.pos, retire_all.pos]);
            let mut branches = BTreeMap::new();
            for select in graph.nodes.iter().filter(|n| n.class == "STU_12F5D52D") {
                let Some(items) = select.field("m_143D4C5B").and_then(Json::as_array) else {
                    continue;
                };
                let [index, position] = items.as_slice() else {
                    continue;
                };
                if index["m_out_Var"]["m_identifier"] != 7976
                    || position["m_out_Var"]["m_identifier"] != 625
                {
                    continue;
                }
                let create = next_action(select);
                assert_eq!(create.class, "STUStatescriptActionCreateEntity");
                assert_eq!(
                    dynamic(create.field("m_E95B313B").unwrap()).unwrap(),
                    Some(created)
                );
                let input = dynamic(create.field("m_entityDef").unwrap()).unwrap();
                let branch = if input.is_some() {
                    "ordinary"
                } else {
                    "weighted"
                };
                scope.extend([select.pos, create.pos]);
                assert!(
                    branches
                        .insert(branch, (select, input, index, position))
                        .is_none()
                );
            }
            let ordinary_input = branches["ordinary"].1.unwrap();
            let assignments = setup.field("m_143D4C5B").unwrap().as_array().unwrap();
            let assigned = |output| {
                assignments
                    .iter()
                    .find(|item| dynamic(&item["m_out_Var"]).unwrap() == Some(output))
                    .unwrap()
                    .get("m_value")
                    .unwrap()
            };
            let query = assigned(created);
            assert_eq!(query["$"], "STU_B3E67A36");
            assert_eq!(target_tag_config(&query["m_9C7BD8B8"]), Some(tag));
            let definition = assigned(ordinary_input);
            let lookup = definition["m_configVars"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["$"] == "STU_1A3FA5B0")
                .unwrap();
            assert_eq!(dynamic(&lookup["m_entity"]).unwrap(), Some(created));

            let mut vm = Component::start(
                Arc::clone(&assets.graphs),
                GAME_MODE_ENTITY,
                Variables::new(),
                vec![Root::scoped(1, graph.index, Arc::new(scope))],
                0,
                &mut host,
                MAX_INIT_WORK,
            )
            .unwrap();
            let site = Site {
                entity: GAME_MODE_ENTITY,
                instance: 1,
                graph: graph.index,
                node: Some(setup.pos),
            };
            // This case isolates selection from the full opening assignment test.
            // Evaluate the two authored expressions in the instance and carry their
            // results into the linked actions without inventing rule values.
            let state = entry("selection_state").state.unwrap();
            let preplaced = creation["expected"]["preplaced"]
                .get(case["map"].as_str().unwrap())
                .unwrap();
            let preplaced_wire = preplaced["placeable"]
                .as_u64()
                .map(|placeable| MAP_ENTITY_BIT | u32::try_from(placeable).unwrap());
            assert_eq!(
                host.live_tag_targets(site, tag),
                Some(preplaced_wire.into_iter().collect())
            );
            let existing = vm
                .evaluate_state_config(1, state, query, &mut host)
                .unwrap();
            assert_eq!(existing, Value::Entity(preplaced_wire.unwrap_or(0)));
            vm.set_instance_variable(1, created.id, existing, &mut host)
                .unwrap();
            if let Some(wire) = preplaced_wire {
                let expected = asset_guid(&preplaced["definition"]).unwrap();
                assert_eq!(host.entity_exists(wire), Some(true));
                assert_eq!(host.entity_definition(site, wire), Some(expected));
                assert_eq!(
                    vm.evaluate_state_config(1, state, lookup, &mut host)
                        .unwrap(),
                    Value::Asset(expected)
                );
            }
            let chosen = vm
                .evaluate_state_config(1, state, definition, &mut host)
                .unwrap();
            assert_eq!(
                chosen,
                Value::Asset(asset_guid(&creation["expected"]["ordinary"]).unwrap())
            );
            vm.set_instance_variable(1, ordinary_input.id, chosen, &mut host)
                .unwrap();
            assert!(vm.run_host_action(1, retire.pos, &mut host).unwrap());
            assert_eq!(host.live_tag_targets(site, tag), Some(Vec::new()));
            if let Some(wire) = preplaced_wire {
                assert_eq!(host.entity_exists(wire), Some(false));
                assert_eq!(host.entity_definition(site, wire), None);
            }
            let Some(Value::Array(collected)) = vm.resolved_variable(1, output) else {
                panic!("retirement did not continue to authored anchor collection")
            };
            assert_eq!(
                collected,
                anchors
                    .iter()
                    .map(|row| Value::Entity(MAP_ENTITY_BIT | row.placeable))
                    .collect::<Vec<_>>()
            );

            assert_eq!(branches.len(), 2);
            for (branch, (select, _, index, position)) in branches {
                let ran = vm.run_host_action(1, select.pos, &mut host).unwrap();
                let snap = vm.snapshot().unwrap();
                assert!(
                    ran && snap.diagnostics.is_empty(),
                    "{branch}: {:?}",
                    snap.diagnostics
                );
                let Some(Value::Array(ids)) = vm.resolved_variable(1, output) else {
                    panic!("missing anchors")
                };
                let read = |field: &Json| {
                    vm.resolved_variable(1, dynamic(&field["m_out_Var"]).unwrap().unwrap())
                        .unwrap()
                };
                let selected = usize::try_from(to_int(&read(index), -1)).unwrap();
                let anchor = &anchors[selected];
                assert_eq!(
                    ids[selected],
                    Value::Entity(MAP_ENTITY_BIT | anchor.placeable)
                );
                let Value::Vector(target) = read(position) else {
                    panic!("missing target")
                };
                assert_eq!(target, anchor.position);
                let Some(Value::Entity(wire)) = vm.resolved_variable(1, created) else {
                    panic!("missing created entity")
                };
                assert_ne!(Some(wire), preplaced_wire);
                assert_eq!(
                    host.entity_definition(site, wire),
                    asset_guid(&creation["expected"][branch])
                );
                assert_eq!(host.entity_exists(wire), Some(true));
                assert_eq!(host.position(wire), Some(target));
                assert_eq!(host.live_tag_targets(site, tag), Some(vec![wire]));
                // The weighted body differs from the fallback. Reading it back through
                // the setup expression distinguishes a real lookup from a constant.
                assert_eq!(
                    vm.evaluate_state_config(1, state, definition, &mut host)
                        .unwrap(),
                    Value::Asset(asset_guid(&creation["expected"][branch]).unwrap())
                );
                assert_eq!(
                    vm.evaluate_state_config(1, state, all_config, &mut host)
                        .unwrap(),
                    Value::Array(vec![Value::Entity(wire)])
                );
                assert!(vm.run_host_action(1, retire_all.pos, &mut host).unwrap());
                assert!(vm.run_host_action(1, retire_all.pos, &mut host).unwrap());
                assert!(vm.snapshot().unwrap().diagnostics.is_empty());
                assert_eq!(host.entity_exists(wire), Some(false));
                assert_eq!(host.entity_definition(site, wire), None);
                assert_eq!(host.live_tag_targets(site, tag), Some(Vec::new()));
                assert!(vm.run_host_action(1, select.pos, &mut host).unwrap());
                let Some(Value::Entity(recreated)) = vm.resolved_variable(1, created) else {
                    panic!("missing replacement");
                };
                assert_ne!(wire, recreated);
                assert_eq!(host.live_tag_targets(site, tag), Some(vec![recreated]));
                assert!(vm.run_host_action(1, retire.pos, &mut host).unwrap());
                assert!(vm.snapshot().unwrap().diagnostics.is_empty());
                assert_eq!(host.entity_exists(recreated), Some(false));
                assert_eq!(host.live_tag_targets(site, tag), Some(Vec::new()));
            }
        },
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 arena placements and definition message graphs"]
fn prepared_weighted_creation_delivers_only_to_its_live_definition() {
    use crate::{
        game_combat::definition_messages,
        script_expr::{Scope, dynamic},
        script_init::Site,
        script_runtime::FRAME_MS,
    };

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-directed-definition-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let topic = asset_guid(&input["topic"]).unwrap();
    let parameter = asset_guid(&input["parameter"]).unwrap();
    let tag = asset_guid(&expected["tag"]).unwrap();
    let weight_id = expected["weight_variable"].as_u64().unwrap() as u32;
    let enabled_id = expected["enabled_variable"].as_u64().unwrap() as u32;
    let weight = expected["weight"].as_f64().unwrap();
    let ordinary_definition = asset_guid(&expected["ordinary_definition"]).unwrap();
    let weighted_definition = asset_guid(&expected["weighted_definition"]).unwrap();
    let mut maps = BTreeSet::new();

    for_each_arena(|assets, graph, collect, _, _, case, world, subject| {
        assert!(maps.insert(case["map"].as_str().unwrap().to_owned()));
        let mode = asset_guid(&case["mode"]).unwrap();
        let reply = asset_guid(&input["return_topic"]).unwrap();
        assert_eq!(
            assets.graphs.mode_message_graph(mode, reply),
            Some(graph.index)
        );
        assert_eq!(assets.graphs.mode_message_graph(mode, topic), None);
        let node = |field| graph.by_rid(input[field].as_u64().unwrap() as u16).unwrap();
        let ordinary = node("ordinary_create");
        let weighted = node("weighted_create");
        let retire = node("retire");
        assert_eq!(ordinary.class, "STUStatescriptActionCreateEntity");
        assert_eq!(weighted.class, ordinary.class);
        assert_eq!(retire.class, "STU_523EE38D");
        let outgoing = |source: &crate::script_graph::Node| {
            source
                .links("m_outPlug")
                .filter(|&(_, plug)| plug == "m_inPlug")
                .map(|(pos, _)| pos.unwrap())
                .collect::<BTreeSet<_>>()
        };
        let sender = outgoing(weighted)
            .into_iter()
            .map(|pos| graph.node(pos).unwrap())
            .find(|node| node.literal_game_message_id() == Some(topic))
            .unwrap();
        assert_eq!(sender.class, "STUStatescriptActionSendGameMessage");
        assert!(sender.runs_on_server());
        assert!(!outgoing(ordinary).contains(&sender.pos));
        let select = |position| {
            graph
                .nodes
                .iter()
                .find(|node| node.class == "STU_12F5D52D" && outgoing(node).contains(&position))
                .unwrap()
        };
        let ordinary_select = select(ordinary.pos);
        let weighted_select = select(weighted.pos);
        let result = dynamic(weighted.field("m_E95B313B").unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(result.scope, Scope::Instance);
        assert_eq!(
            dynamic(sender.field("m_targets").unwrap()).unwrap(),
            Some(result)
        );
        assert_eq!(
            dynamic(retire.field("m_entity").unwrap()).unwrap(),
            Some(result)
        );
        assert_eq!(
            dynamic(ordinary.field("m_E95B313B").unwrap()).unwrap(),
            Some(result)
        );
        let [sent] = sender
            .field("m_params")
            .unwrap()
            .as_array()
            .unwrap()
            .as_slice()
        else {
            panic!("expected one authored message parameter");
        };
        assert_eq!(asset_guid(&sent["m_B5051BCE"]), Some(parameter));
        let source = dynamic(&sent["m_value"]).unwrap().unwrap();
        assert_eq!(source.scope, Scope::Entity);
        let mode = asset_guid(&case["mode"]).unwrap();
        let preset = asset_guid(&input["preset"]).unwrap();
        let rule = assets.graphs.preset_mode_variables(mode, preset).unwrap()[&source.id];
        let preset_weight = Value::from(rule);
        assert_eq!(crate::script_expr::to_float(&preset_weight), weight);

        for definition in [ordinary_definition, weighted_definition] {
            let body = assets.graphs.entity_body(definition).unwrap();
            let receiver = body
                .graphs
                .iter()
                .filter_map(|binding| binding.graph)
                .filter_map(|index| assets.graphs.graph(index))
                .flat_map(|graph| &graph.nodes)
                .find(|node| {
                    node.runs_on_server()
                        && node.class == "STUStatescriptEntryGameMessage"
                        && node.literal_game_message_id() == Some(topic)
                })
                .unwrap();
            let [received] = receiver
                .field("m_params")
                .unwrap()
                .as_array()
                .unwrap()
                .as_slice()
            else {
                panic!("expected one authored receiver parameter");
            };
            assert_eq!(asset_guid(&received["m_B5051BCE"]), Some(parameter));
            let slot = dynamic(&received["m_out_Var"]).unwrap().unwrap();
            assert_eq!((slot.scope, slot.id), (Scope::Instance, weight_id));
        }

        let ordinary_input = dynamic(ordinary.field("m_entityDef").unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(ordinary_input.scope, Scope::Instance);
        let mut root = Root::scoped(
            1,
            graph.index,
            Arc::new(BTreeSet::from([
                collect.pos,
                ordinary_select.pos,
                ordinary.pos,
                weighted_select.pos,
                weighted.pos,
                sender.pos,
                retire.pos,
            ])),
        );
        root.variables
            .insert(ordinary_input.id, Value::Asset(ordinary_definition));
        let site = Site {
            entity: GAME_MODE_ENTITY,
            graph: graph.index,
            node: Some(sender.pos),
            instance: 1,
        };
        let mut vm = Component::start(
            Arc::clone(&assets.graphs),
            GAME_MODE_ENTITY,
            Variables::from([(source.id, preset_weight)]),
            vec![root],
            0,
            &mut RoomScriptWorld::new(world, subject),
            MAX_INIT_WORK,
        )
        .unwrap();
        let run = |vm: &mut Component, world: &mut EcsWorld, action| {
            assert!(
                vm.run_host_action(1, action, &mut RoomScriptWorld::new(world, subject))
                    .unwrap()
            );
            let snapshot = vm.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{action}: {:?}",
                snapshot.diagnostics
            );
        };
        let create = |vm: &mut Component, world: &mut EcsWorld, select, definition| {
            run(vm, world, select);
            let Some(Value::Entity(wire)) = vm.resolved_variable(1, result) else {
                panic!("missing VM-created definition entity");
            };
            let host = RoomScriptWorld::new(world, subject);
            assert_eq!(host.entity_exists(wire), Some(true));
            assert_eq!(host.entity_definition(site, wire), Some(definition));
            wire
        };
        let variables = |world: &EcsWorld, wire| {
            (
                definition_messages::variable(world, wire, weight_id),
                definition_messages::variable(world, wire, enabled_id),
            )
        };
        let tagged = |world: &mut EcsWorld, wire| {
            RoomScriptWorld::new(world, subject).has_target_tag(site, wire, tag)
        };

        run(&mut vm, world, collect.pos);
        let other = create(&mut vm, world, ordinary_select.pos, ordinary_definition);
        assert_eq!(tagged(world, other), Some(false));
        let target = create(&mut vm, world, weighted_select.pos, weighted_definition);
        assert_ne!(target, other);
        assert_eq!(tagged(world, target), Some(false));
        let pending = variables(world, target);
        assert_ne!(
            pending.0.as_ref().map(crate::script_expr::to_float),
            Some(weight)
        );
        assert_ne!(pending.1, Some(Value::Bool(true)));

        definition_messages::advance(world, 0).unwrap();
        let received = variables(world, target);
        assert_eq!(
            received.0.as_ref().map(crate::script_expr::to_float),
            Some(weight)
        );
        assert_eq!(received.1, Some(Value::Bool(true)));
        assert_eq!(tagged(world, target), Some(true));
        let other_before = variables(world, other);
        assert_ne!(
            other_before.0.as_ref().map(crate::script_expr::to_float),
            Some(weight)
        );
        assert_ne!(other_before.1, Some(Value::Bool(true)));
        assert_eq!(tagged(world, other), Some(false));

        // The tag action is idempotent. Removing its result makes any replay
        // observable when the room samples the same time and then a later time.
        assert_eq!(
            RoomScriptWorld::new(world, subject).remove_target_tag(site, target, tag),
            Some(true)
        );
        for now in [0, FRAME_MS] {
            definition_messages::advance(world, now).unwrap();
            assert_eq!(tagged(world, target), Some(false));
            assert_eq!(variables(world, target), received);
        }

        let retired = create(&mut vm, world, weighted_select.pos, weighted_definition);
        assert!(![target, other].contains(&retired));
        assert_eq!(tagged(world, retired), Some(false));
        run(&mut vm, world, retire.pos);
        assert_eq!(
            RoomScriptWorld::new(world, subject).entity_exists(retired),
            Some(false)
        );
        let replacement = create(&mut vm, world, ordinary_select.pos, ordinary_definition);
        assert!(![target, other, retired].contains(&replacement));
        definition_messages::advance(world, 2 * FRAME_MS).unwrap();
        let host = RoomScriptWorld::new(world, subject);
        assert_eq!(host.entity_exists(retired), Some(false));
        assert_eq!(host.entity_definition(site, retired), None);
        assert_eq!(host.entity_exists(replacement), Some(true));
        assert_eq!(host.has_target_tag(site, replacement, tag), Some(false));
        assert_eq!(host.live_tag_targets(site, tag), Some(Vec::new()));
        assert_eq!(variables(world, retired), (None, None));
        assert_eq!(variables(world, replacement), other_before);
        assert_eq!(variables(world, other), other_before);
        assert_eq!(variables(world, target), received);
    });
    assert_eq!(
        maps,
        expected["maps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|map| map.as_str().unwrap().to_owned())
            .collect::<BTreeSet<_>>()
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 arena graphs and remix rules"]
fn prepared_supply_message_spends_one_credit_after_ordinary_quota() {
    use crate::{
        game_combat::definition_messages,
        room_script_world::components::{AreaModeRules, mount_area_rules},
        script_expr::{dynamic, to_float},
        script_init::Site,
        script_runtime::FRAME_MS,
    };
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-directed-definition-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let ordinary = asset_guid(&expected["ordinary_definition"]).unwrap();
    let weighted = asset_guid(&expected["weighted_definition"]).unwrap();
    let all = asset_guid(&expected["all_tag"]).unwrap();
    let tag = asset_guid(&expected["tag"]).unwrap();
    let topic = asset_guid(&input["supply_topic"]).unwrap();
    let due = input["supply_at_ms"].as_u64().unwrap();
    let until = input["observe_until_ms"].as_u64().unwrap();
    let mut maps = BTreeSet::new();
    for_each_arena(|assets, graph, _, _, _, case, world, subject| {
        assert!(maps.insert(asset_guid(&case["map"]).unwrap()));
        let mode = asset_guid(&case["mode"]).unwrap();
        let preset = asset_guid(&input["preset"]).unwrap();
        world.remove_resource::<AreaModeRules>();
        mount_area_rules(world, &assets.graphs, mode, preset, None);
        let seed = world.resource::<AreaModeRules>().0.clone();
        let rids: Vec<u16> =
            serde_json::from_value(input["startup_and_supply_rids"].clone()).unwrap();
        let node = |rid| graph.by_rid(rid).unwrap();
        let scope = BTreeSet::from_iter(rids.iter().map(|&rid| node(rid).pos));
        assert_eq!(scope.len(), rids.len());
        assert_eq!(node(305).literal_game_message_id(), Some(topic));
        let operands = &node(312).fields["m_condition"]["m_expression"]["m_dynamicVars"];
        let credit = dynamic(&operands[0]).unwrap().unwrap();
        let maximum = dynamic(&operands[1]).unwrap().unwrap();
        let count = |rid| dynamic(&node(rid).fields["m_out_Var"]).unwrap().unwrap();
        let site = Site {
            entity: GAME_MODE_ENTITY,
            graph: graph.index,
            node: Some(node(308).pos),
            instance: 1,
        };
        let mut vm = Component::start(
            Arc::clone(&assets.graphs),
            GAME_MODE_ENTITY,
            seed,
            vec![Root::scoped(1, graph.index, Arc::new(scope))],
            0,
            &mut RoomScriptWorld::new(world, subject),
            MAX_INIT_WORK,
        )
        .unwrap();
        let clean = |vm: &Component| {
            let snap = vm.snapshot().unwrap();
            assert!(snap.diagnostics.is_empty(), "{:?}", snap.diagnostics);
            assert!(snap.tolerated_unknowns.is_empty());
        };
        let number = |vm: &Component, var| to_float(&vm.resolved_variable(1, var).unwrap());
        assert_eq!(
            number(&vm, maximum),
            expected["weighted_quota"].as_f64().unwrap()
        );
        let tick = |vm: &mut Component, world: &mut EcsWorld, now| {
            vm.advance_clock(now, &mut RoomScriptWorld::new(world, subject))
                .unwrap();
            clean(vm);
            definition_messages::advance(world, now).unwrap();
        };
        for now in (0..=due).step_by(FRAME_MS as usize) {
            tick(&mut vm, world, now);
            assert_eq!(
                RoomScriptWorld::new(world, subject).live_tag_targets(site, tag),
                Some(vec![])
            );
        }
        let regular = RoomScriptWorld::new(world, subject)
            .live_tag_targets(site, all)
            .unwrap();
        assert_eq!(
            regular.len() as u64,
            expected["ordinary_quota"].as_u64().unwrap()
        );
        for &wire in &regular {
            assert_eq!(
                RoomScriptWorld::new(world, subject).entity_definition(site, wire),
                Some(ordinary)
            );
        }
        assert_eq!(
            vm.queue_entity_message_from(GAME_MODE_ENTITY, topic, Variables::new())
                .unwrap(),
            1
        );
        vm.run_now(&mut RoomScriptWorld::new(world, subject))
            .unwrap();
        clean(&vm);
        let mut bonus = None;
        for now in (due..=until).step_by(FRAME_MS as usize) {
            tick(&mut vm, world, now);
            let tagged = RoomScriptWorld::new(world, subject)
                .live_tag_targets(site, tag)
                .unwrap();
            if tagged.is_empty() && bonus.is_none() {
                continue;
            }
            assert_eq!(tagged.len(), 1);
            let wire = tagged[0];
            assert_eq!(*bonus.get_or_insert(wire), wire);
            assert!(!regular.contains(&wire));
            assert_eq!(
                RoomScriptWorld::new(world, subject).entity_definition(site, wire),
                Some(weighted)
            );
            let weight = definition_messages::variable(
                world,
                wire,
                expected["weight_variable"].as_u64().unwrap() as u32,
            )
            .unwrap();
            assert_eq!(to_float(&weight), expected["weight"].as_f64().unwrap());
        }
        let mut live = regular;
        live.push(bonus.expect("no weighted creation after the supply message"));
        live.sort_unstable();
        assert_eq!(
            RoomScriptWorld::new(world, subject).live_tag_targets(site, all),
            Some(live)
        );
        assert_eq!(number(&vm, credit), 0.0);
        assert_eq!(
            number(&vm, count(321)),
            expected["ordinary_quota"].as_f64().unwrap()
        );
        assert_eq!(number(&vm, count(322)), 1.0);
    });
    assert_eq!(
        maps,
        expected["maps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| asset_guid(v).unwrap())
            .collect()
    );
}
