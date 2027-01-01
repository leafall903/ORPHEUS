use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_content::MapCatalog,
    pvp_mode::{MatchPhase, PvpObjectiveRuntime, START_IMMEDIATELY},
    script_player::OwnerBodySpawn,
    script_wire::Value as ScriptValue,
    world::GAME_MODE_ENTITY,
};

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-body-phase-v1.json"
    ))
    .unwrap()
}

fn guid(value: &serde_json::Value) -> u64 {
    orpheus_core::parse_guid(value.as_str().unwrap()).unwrap()
}

fn runtime() -> (MapCatalog, SceneAssets) {
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    (
        MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap(),
        SceneAssets::load(&dir).unwrap(),
    )
}

fn tick_at(now: Duration) -> u32 {
    FIRST_TICK + (now.as_millis() / u128::from(FRAME_MS)) as u32
}

fn step(scene: &mut PreparedScene, now: Duration) {
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, tick_at(now), now).unwrap();
}

pub(super) fn body_root<'a>(
    scene: &'a PreparedScene,
    id: BodyId,
    graph: u32,
    visibility: &serde_json::Value,
) -> &'a crate::script_init::Instance {
    use crate::script_snapshot_wire::View;

    let body = scene
        .simulation()
        .player_body(id)
        .unwrap()
        .runtime
        .as_ref()
        .unwrap();
    let snapshot = body.snapshot().unwrap();
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    let mut roots = snapshot
        .instances
        .iter()
        .filter(|(_, root)| root.graph == graph);
    let (&instance, root) = roots.next().expect("private authored body root");
    assert!(root.is_server_only() && roots.next().is_none());
    for (name, view) in [("owner", View::Owner), ("observer", View::Observer)] {
        let frame = body.encoder().project(snapshot, view).unwrap();
        assert_eq!(
            frame.has_instance(instance),
            visibility[name].as_bool().unwrap(),
            "{id:?} {name} instance {instance}"
        );
    }
    root
}

fn viewer(scene: &PreparedScene, team: u8, now: Duration) -> WorldDelivery {
    let controller = crate::world::player_entity(usize::from(team));
    let mut world = WorldDelivery::new(controller);
    world
        .start(
            scene,
            &PlayerAppearance {
                entity: controller,
                slot: team as i8,
                team,
                card: &PlayerCard::default(),
            },
            tick_at(now),
        )
        .unwrap();
    world
}

fn mode_record(
    world: &mut WorldDelivery,
    scene: &PreparedScene,
    team: u8,
    now: Duration,
) -> Arc<Record> {
    for offset in 0..32 {
        let frame = tick_at(now) + offset;
        world.present(scene, frame).unwrap();
        world
            .queue_custom_mode_presentation(scene, frame, team, now)
            .unwrap();
        if world.ready().iter().any(|entry| {
            entry.record.update.entity == GAME_MODE_ENTITY && entry.record.update.chunk.is_some()
        }) {
            return send(world, GAME_MODE_ENTITY);
        }
        flush(world);
    }
    panic!("timed mode frame did not become ready");
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 timed modes and native body graphs"]
fn prepared_timed_body_phase_follows_authored_publication() {
    let contract = fixture();
    let topic = guid(&contract["topic"]);
    let body_graph = guid(&contract["body_graph"]) as u32;
    let receiver = contract["receiver_state"].as_u64().unwrap() as u16;
    let children: Vec<u16> =
        serde_json::from_value(contract["provider_present_states"].clone()).unwrap();
    let slot = contract["parameter_slot"].as_u64().unwrap() as u32;
    let parameter = ScriptValue::Bool(contract["parameter_value"].as_bool().unwrap());
    let result = &contract["match_result"];
    let result_topic = guid(&result["topic"]);
    let result_state = result["state"].as_u64().unwrap() as u16;
    let result_slot = result["parameter_slot"].as_u64().unwrap() as u32;
    let result_receiver = result["receiver_state"].as_u64().unwrap() as u16;
    let result_provider = result["provider_variable"].as_u64().unwrap() as u32;
    let result_flag = result["result_flag"].as_u64().unwrap() as u32;
    let result_input = result["instance_input"].as_u64().unwrap() as u32;
    assert!(result["parameter_default"].is_null());
    let state_for = |phase: &str| {
        contract["expected"][phase]
            .as_str()
            .map(|key| contract["wire"][key]["state"].as_u64().unwrap() as u16)
    };
    let check_wire = |world: &WorldDelivery, phase| {
        let view = world.payload_mode_view.as_ref().unwrap();
        let states = view.instance_states(1).unwrap();
        assert_eq!(states.contains(&result_state), phase == "complete");
        assert_eq!(
            view.instance_variables(1).unwrap().get(&result_input),
            None,
            "the default result parameter has no instance value on the wire"
        );
        for wire in contract["wire"].as_object().unwrap().values() {
            let state = wire["state"].as_u64().unwrap() as u16;
            assert_eq!(
                states.contains(&state),
                state_for(phase) == Some(state),
                "{phase}"
            );
        }
    };
    let (catalog, assets) = runtime();
    let hero = assets.heroes().get(SOLDIER).unwrap();
    for case in contract["rooms"].as_array().unwrap() {
        let mode_guid = guid(&case["mode"]);
        let map = catalog
            .game_map(guid(&case["map"]), mode_guid, "", false, &[6, 6])
            .unwrap();
        let mode_scripts = assets.graphs().mode_scripts(mode_guid).unwrap();
        let graph = assets.graphs().graph(mode_scripts.graph.unwrap()).unwrap();
        for wire in contract["wire"].as_object().unwrap().values() {
            let node = graph
                .remote_node(wire["remote"].as_u64().unwrap() as usize)
                .unwrap();
            assert_eq!(node.state, Some(wire["state"].as_u64().unwrap() as u16));
            assert_eq!(node.literal_game_message_id(), Some(topic));
        }
        let result_node = graph
            .remote_node(result["remote"].as_u64().unwrap() as usize)
            .unwrap();
        assert_eq!(result_node.state, Some(result_state));
        assert_eq!(result_node.literal_game_message_id(), Some(result_topic));
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let spawn = |scene: &mut PreparedScene, slot, team, now| {
            assert_eq!(mode_scripts.teams[&team].body, Some(body_graph));
            let controller = crate::world::player_entity(usize::from(slot));
            let id = BodyId {
                entity: controller | 1,
                generation: 1,
            };
            let mover = scene.player_spawn_mover(hero.body, team).unwrap();
            let frame = tick_at(now);
            let body = scene
                .owner_body_runtime(
                    hero,
                    OwnerBodySpawn {
                        controller,
                        entity: id.entity,
                        body_filter: crate::match_scene::HERO_BIT | team_bit(team).unwrap(),
                        slot,
                        frame,
                        pose: mover.pose(),
                        eye_position: None,
                        quanta: RETAIL_QUANTA,
                        skin: 0,
                    },
                )
                .unwrap();
            scene
                .simulation_mut()
                .spawn_player_body(PlayerBodyState::new(
                    id, controller, slot, team, SOLDIER, mover, body, frame, None,
                ))
                .unwrap();
            id
        };
        let check_room = |scene: &PreparedScene, ids: &[BodyId], phase| {
            let room = scene.simulation();
            let state = state_for(phase);
            let completed = phase == "complete";
            assert_eq!(
                room.timed_objectives().unwrap().body_phase,
                state,
                "{phase}"
            );
            let publications = room.timed_body_phase_publications().unwrap();
            assert_eq!(
                publications.len(),
                usize::from(state.is_some() || completed),
                "{phase}"
            );
            if let Some(state) = state.or(completed.then_some(result_state)) {
                let publication = &publications[0];
                assert_eq!(publication.source.entity, GAME_MODE_ENTITY);
                assert_eq!(
                    publication.source.node,
                    Some(graph.state(state as usize).unwrap().pos)
                );
                assert_eq!(publication.recipients, None);
                assert_eq!(publication.message.parameters.len(), 1);
                if completed {
                    assert_eq!(publication.message.id, result_topic);
                    assert_eq!(
                        publication.message.parameters[&result_slot],
                        ScriptValue::Null
                    );
                } else {
                    assert_eq!(publication.message.id, topic);
                    assert_eq!(publication.message.parameters[&slot], parameter);
                }
            }
            for &id in ids {
                let root = body_root(scene, id, body_graph, &contract["body_root_visible"]);
                let active = |state| root.states.get(&state).is_some_and(|row| row.active);
                assert!(active(receiver) && active(result_receiver));
                assert_eq!(
                    root.variables.get(&result_flag) == Some(&ScriptValue::Bool(true)),
                    completed
                );
                assert_eq!(
                    root.variables.get(&result_provider)
                        == Some(&ScriptValue::Entity(GAME_MODE_ENTITY)),
                    completed,
                );
                for &child in &children {
                    assert_eq!(active(child), state.is_some(), "{phase} {id:?} {child}");
                }
            }
        };
        let zero = Duration::ZERO;
        let mut bodies = vec![spawn(&mut scene, 0, 0, zero), spawn(&mut scene, 1, 1, zero)];
        check_room(&scene, &bodies, "waiting");
        let mut peer = viewer(&scene, 0, zero);
        let first = mode_record(&mut peer, &scene, 0, zero);
        assert_eq!(
            BitReader::new(first.update.chunk.as_ref().unwrap().as_bytes())
                .w_u32()
                .unwrap(),
            0
        );
        check_wire(&peer, "waiting");
        peer.acknowledge(outcome(first, true), zero);

        for (now, phase) in [
            (zero, "assemble"),
            (Duration::from_secs(30), "setup"),
            (Duration::from_secs(75), "active"),
        ] {
            step(&mut scene, now);
            check_room(&scene, &bodies, phase);
            let record = mode_record(&mut peer, &scene, 0, now);
            assert_ne!(
                BitReader::new(record.update.chunk.as_ref().unwrap().as_bytes())
                    .w_u32()
                    .unwrap(),
                0
            );
            check_wire(&peer, phase);
            let record = if phase == "setup" {
                peer.acknowledge(outcome(Arc::clone(&record), false), now);
                let retry = send(&mut peer, GAME_MODE_ENTITY);
                assert!(Arc::ptr_eq(&record, &retry));
                retry
            } else {
                record
            };
            peer.acknowledge(outcome(record, true), now);
        }
        let battle = Duration::from_secs(75);
        bodies.push(spawn(&mut scene, 2, 1, battle));
        check_room(&scene, &bodies, "active");
        let mut late = viewer(&scene, 1, battle);
        let first = mode_record(&mut late, &scene, 1, battle);
        assert_eq!(
            BitReader::new(first.update.chunk.as_ref().unwrap().as_bytes())
                .w_u32()
                .unwrap(),
            0
        );
        check_wire(&late, "active");
        late.acknowledge(outcome(first, true), battle);

        let finish = Duration::from_secs(result["timeout_seconds"].as_u64().unwrap());
        step(&mut scene, finish);
        assert_eq!(
            scene.simulation().pvp_objective().unwrap().phase(),
            MatchPhase::Complete
        );
        check_room(&scene, &bodies, "complete");
        for (world, team) in [(&mut peer, 0), (&mut late, 1)] {
            let record = mode_record(world, &scene, team, finish);
            assert_ne!(
                BitReader::new(record.update.chunk.as_ref().unwrap().as_bytes())
                    .w_u32()
                    .unwrap(),
                0,
            );
            check_wire(world, "complete");
            world.acknowledge(outcome(Arc::clone(&record), false), finish);
            let retry = send(world, GAME_MODE_ENTITY);
            assert!(Arc::ptr_eq(&record, &retry));
            world.acknowledge(outcome(retry, true), finish);
        }
        bodies.push(spawn(&mut scene, 3, 0, finish));
        check_room(&scene, &bodies, "complete");
        let mut result_viewer = viewer(&scene, 0, finish);
        let first = mode_record(&mut result_viewer, &scene, 0, finish);
        assert_eq!(
            BitReader::new(first.update.chunk.as_ref().unwrap().as_bytes())
                .w_u32()
                .unwrap(),
            0,
        );
        check_wire(&result_viewer, "complete");
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 Assault and authored objective graphs"]
fn prepared_timed_body_phase_runs_the_authored_setup_guard() {
    let contract = fixture();
    let case = &contract["rooms"][0];
    let (catalog, assets) = runtime();
    let map = catalog
        .game_map(guid(&case["map"]), guid(&case["mode"]), "", false, &[6, 6])
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    step(&mut scene, Duration::ZERO);
    step(&mut scene, Duration::from_secs(30));
    assert_eq!(
        scene.simulation().timed_objectives().unwrap().body_phase,
        Some(contract["wire"]["setup"]["state"].as_u64().unwrap() as u16)
    );
    // Keep the room in preparation and replace the section fact supplied to
    // the mode to exercise the other outcome of the authored guard.
    let Some(PvpObjectiveRuntime::Assault(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("missing Assault round");
    };
    round.stage = 1;
    step(&mut scene, Duration::from_secs(31));
    let room = scene.simulation();
    assert_eq!(room.pvp_objective().unwrap().phase(), MatchPhase::Setup);
    assert!(contract["expected"]["setup_later_section"].is_null());
    assert_eq!(room.timed_objectives().unwrap().body_phase, None);
    assert!(room.timed_body_phase_publications().unwrap().is_empty());
}
