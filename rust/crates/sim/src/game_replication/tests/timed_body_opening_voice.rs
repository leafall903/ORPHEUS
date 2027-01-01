use super::*;
use crate::{
    game_combat_messages::CombatNotice,
    pvp_mode::{MatchPhase, START_IMMEDIATELY},
};

fn step_room(scene: &mut PreparedScene, frame: u32, now: Duration) {
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, frame, now).unwrap();
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 timed modes and the stock actor voice catalog"]
fn prepared_battle_opening_reaches_present_bodies_and_plays_after_the_authored_wait() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-body-opening-voice-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    assert_eq!(
        assets
            .graphs()
            .entity_body(crate::match_scene::PLAYER_DEFINITION)
            .unwrap()
            .component92_present,
        expected["controller_component_92_present"].as_bool(),
    );
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let map = catalog
        .game_map(
            guid(&input["map"]),
            guid(&input["mode"]),
            "",
            false,
            &[6, 6],
        )
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let setup = Duration::from_secs(input["setup_seconds"].as_u64().unwrap());
    let battle = Duration::from_secs(input["battle_seconds"].as_u64().unwrap());
    let period = Duration::from_millis(FRAME_MS);
    let before = battle - period;
    let tick = |now: Duration| FIRST_TICK + (now.as_millis() / period.as_millis()) as u32;
    step_room(&mut scene, FIRST_TICK, Duration::ZERO);
    step_room(&mut scene, tick(setup), setup);
    step_room(&mut scene, tick(before), before);
    assert_eq!(
        scene.simulation().pvp_objective().unwrap().phase(),
        MatchPhase::Setup
    );

    let card = PlayerCard::default();
    let viewer = |slot: u8, team| PlayerAppearance {
        entity: crate::world::player_entity(usize::from(slot)),
        slot: slot as i8,
        team,
        card: &card,
    };
    let viewers = [viewer(0, 0), viewer(1, 1), viewer(2, 0)];
    let hero = assets.heroes().get(SOLDIER).unwrap();
    let spawn = |scene: &mut PreparedScene, viewer: &PlayerAppearance<'_>, frame| {
        let mut world = WorldDelivery::new(viewer.entity);
        world.start(scene, viewer, frame).unwrap();
        world
            .switch(
                scene,
                viewer,
                frame,
                RETAIL_QUANTA,
                viewer.entity | 1,
                (hero, SkinTheme::default()),
            )
            .unwrap();
        world
    };
    let mut peers = [
        spawn(&mut scene, &viewers[0], tick(before)),
        spawn(&mut scene, &viewers[1], tick(before)),
    ];
    let bodies = peers
        .each_ref()
        .map(|world| world.active_body_id().unwrap());
    let voice_graph = guid(&expected["body_graph"]) as u32;
    let wait = expected["wait_state"].as_u64().unwrap() as u16;
    let wait_started = |scene: &PreparedScene, id| {
        scene
            .simulation()
            .player_body(id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap()
            .instances
            .values()
            .find(|instance| instance.graph == voice_graph)
            .expect("stock actor voice graph is mounted")
            .states
            .get(&wait)
            .filter(|state| state.active)
            .map(|state| state.start_ms)
    };
    assert_eq!(bodies.map(|body| wait_started(&scene, body)), [None; 2]);
    step_room(&mut scene, tick(battle), battle);
    assert_eq!(
        scene.simulation().pvp_objective().unwrap().phase(),
        MatchPhase::Active
    );
    let mut late = spawn(&mut scene, &viewers[2], tick(battle));
    let late_id = late.active_body_id().unwrap();
    let stimulus = guid(&expected["stimulus"]);
    let minimum = expected["wait_min_ms"].as_u64().unwrap();
    let maximum = expected["wait_max_ms"].as_u64().unwrap();
    let mut first_wait_frame = [None; 2];
    let mut heard = std::collections::BTreeMap::new();
    for offset in 1..=(maximum / FRAME_MS + 8) as u32 {
        let frame = tick(battle) + offset;
        scene
            .simulation_mut()
            .prepare_movement_frame(frame)
            .unwrap();
        scene.simulation_mut().prepare_spatial_frame(frame).unwrap();
        for (peer, viewer) in peers
            .iter_mut()
            .chain(std::iter::once(&mut late))
            .zip(&viewers)
        {
            peer.queue_commands(
                frame,
                &[Command {
                    frame,
                    ..Command::default()
                }],
            );
            peer.advance_input(&mut scene, viewer, RETAIL_QUANTA, 16)
                .unwrap();
        }
        step_room(&mut scene, frame, battle + period * offset);
        for (index, id) in bodies.into_iter().enumerate() {
            if let Some(start_ms) = wait_started(&scene, id) {
                assert!(start_ms >= u64::from(tick(battle) + 1) * FRAME_MS);
                first_wait_frame[index].get_or_insert(frame);
            }
        }
        assert!(wait_started(&scene, late_id).is_none());
        for cue in scene.simulation_mut().take_player_cues() {
            let CombatNotice::Voice {
                speaker,
                listener,
                stimulus: actual,
                line,
                ..
            } = cue.notice
            else {
                continue;
            };
            if actual != stimulus {
                continue;
            }
            let index = bodies
                .iter()
                .position(|body| body.entity == speaker)
                .unwrap();
            assert_ne!(line, 0);
            assert_eq!(cue.listener.entity, listener);
            assert!(listener == speaker || (index == 0 && listener == late_id.entity));
            let delta = u64::from(frame - first_wait_frame[index].unwrap()) * FRAME_MS;
            assert!(delta <= maximum && delta + FRAME_MS > minimum, "{delta} ms");
            if listener == speaker {
                assert!(heard.insert(speaker, frame).is_none());
            }
        }
    }
    assert_eq!(heard.len() as u64, expected["speakers"].as_u64().unwrap());
    assert_eq!(
        heard.contains_key(&late_id.entity),
        expected["late_body_speaks"].as_bool().unwrap()
    );
    assert_eq!(bodies.map(|body| wait_started(&scene, body)), [None; 2]);
}
