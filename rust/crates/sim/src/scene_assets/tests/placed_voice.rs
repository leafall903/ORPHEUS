use super::*;
use crate::{
    game_content::MapCatalog,
    match_scene::PlayerCard,
    pvp_mode::{MODE_ASSAULT, START_IMMEDIATELY},
    room_primitives::MAP_ENTITY_BIT,
    world::Operation,
};
use serde_json::Value as Json;

#[test]
fn placed_voice_bindings_are_selected_for_the_requested_mode() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/placed-voice-binding-v1.json"
    ))
    .unwrap();
    let catalog = MapCatalog::from_json(&contract["input"]["maps"].to_string()).unwrap();
    let map = parse_guid(contract["input"]["map"].as_str().unwrap()).unwrap();
    for (mode, expected) in contract["expected"].as_object().unwrap() {
        let rows = catalog.voice_placements(map, parse_guid(mode).unwrap());
        let actual: Vec<_> = rows
            .iter()
            .map(|row| {
                let binding = &row.script_bindings[0];
                serde_json::json!({
                    "placeable": row.placeable,
                    "position": row.position,
                    "voice_set": row.voice_set,
                    "graph": binding.graph,
                    "variables": binding.variables,
                })
            })
            .collect();
        assert_eq!(Json::Array(actual), *expected);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 runtime with placed voice bindings"]
fn prepared_paris_creates_the_authored_voice_placement() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let map = catalog
        .game_map(0x0800_0000_0000_0891, MODE_ASSAULT, "Paris", false, &[6, 6])
        .unwrap();
    let voice = catalog
        .voice_placements(map.map_guid, map.mode_guid)
        .iter()
        .find(|row| row.placeable == 569)
        .expect("authored Paris voice placement");
    for (actual, expected) in voice
        .position
        .iter()
        .zip([27.405363, 12.003187, -80.611595])
    {
        assert!((actual - expected).abs() < 0.00001);
    }
    assert_eq!(voice.voice_set, 0x07A0_0000_0000_01D7);
    assert_eq!(voice.script_bindings.len(), 1);
    assert_eq!(voice.script_bindings[0].graph, 0x1BEE);
    assert!(voice.script_bindings[0].variables.is_empty());

    let scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let card = PlayerCard::default();
    let updates = scene
        .initial_world(&PlayerAppearance {
            entity: OWNER_PROBE_CONTROLLER,
            slot: 0,
            team: 1,
            card: &card,
        })
        .unwrap();
    let mut speaker = updates
        .iter()
        .filter(|update| update.entity == MAP_ENTITY_BIT | voice.placeable);
    assert!(matches!(
        speaker.next().and_then(|update| update.operation.as_ref()),
        Some(Operation::Placeable(placeable)) if *placeable == voice.placeable
    ));
    assert!(speaker.next().is_none());
}
