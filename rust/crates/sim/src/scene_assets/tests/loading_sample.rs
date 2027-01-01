use crate::script_init::WorldEntities as _;
use crate::{
    game_content::MapCatalog,
    pvp_mode::START_MANUALLY,
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    world::GAME_MODE_ENTITY,
};
use std::time::Duration;

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 arena"]
fn prepared_mode_reads_current_loaded_seats_without_counting_bodies() {
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let map = maps
        .game_map(
            0x0800_0000_0000_06b3,
            0x0230_0000_0000_0020,
            "Arena",
            false,
            &[3, 3],
        )
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_MANUALLY).unwrap();
    let world = &mut scene.simulation_mut().world;
    let [mode, other] = [GAME_MODE_ENTITY, 9].map(|wire| {
        world
            .spawn(RoomPublicationSubject {
                wire,
                position: None,
            })
            .id()
    });
    let host = RoomScriptWorld::new(world, mode);
    assert_eq!(host.has_loaded_players(), None);
    assert_eq!(host.team_slots(0), None);
    use crate::{
        script_init::{Component, MAX_INIT_WORK, Root},
        script_wire::Value,
    };
    let graph = assets
        .graphs
        .graph(
            assets
                .graphs
                .mode_scripts(0x0230_0000_0000_0020)
                .unwrap()
                .graph
                .unwrap(),
        )
        .unwrap();
    let state = graph.by_rid(43).unwrap().state.unwrap();
    let vm = Component::start(
        std::sync::Arc::clone(&assets.graphs),
        GAME_MODE_ENTITY,
        Default::default(),
        vec![Root::listener(1, graph.index, None)],
        0,
        &mut RoomScriptWorld::new(world, mode),
        MAX_INIT_WORK,
    )
    .unwrap();
    for (tick, loaded) in [[0, 0], [0, 1], [3, 2], [3, 3], [1, 0], [0, 0]]
        .into_iter()
        .enumerate()
    {
        scene
            .advance_custom_mode(Duration::from_millis(tick as u64 * 16), loaded)
            .unwrap();
        let world = &mut scene.simulation_mut().world;
        let host = RoomScriptWorld::new(world, mode);
        assert_eq!(host.has_loaded_players(), Some(loaded != [0, 0]));
        assert_eq!(host.team_slots(0), Some((loaded[0], 3)));
        assert_eq!(host.team_slots(1), Some((loaded[1], 3)));
        assert_eq!(host.team_slots(4), None);
        let mut host = host;
        for (rid, expected) in [(172, loaded != [0, 0]), (10, loaded == [3, 3])] {
            let expression = &graph.by_rid(rid).unwrap().fields["m_condition"];
            assert_eq!(
                vm.evaluate_state_config(1, state, expression, &mut host),
                Ok(Value::Bool(expected))
            );
        }
        let unrelated = RoomScriptWorld::new(world, other);
        assert_eq!(unrelated.has_loaded_players(), None);
        assert_eq!(unrelated.team_slots(1), None);
    }
}
