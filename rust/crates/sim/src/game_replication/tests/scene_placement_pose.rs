use super::*;

fn send_for(world: &mut WorldDelivery, entity: u32) -> Option<Arc<Record>> {
    let ready = world.ready();
    let record = ready
        .iter()
        .find(|item| item.record.update.entity == entity)?;
    let tracked = record.tracked();
    world.sent(&[record.index]);
    Some(tracked)
}

#[test]
#[ignore = "tier:t3a-runtime: requires a 104319 runtime with derived scene placement poses"]
fn authored_scene_pose_follows_creation_and_retries_for_each_viewer() {
    use crate::{
        pvp_mode::{MODE_ASSAULT, MODE_ESCORT, MODE_HYBRID},
        room_primitives::MAP_ENTITY_BIT,
    };

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let card = PlayerCard::default();
    let cases = [
        (0x0800_0000_0000_00D4, MODE_HYBRID, 556, 410),
        (0x0800_0000_0000_0165, MODE_ASSAULT, 616, 245),
        (0x0800_0000_0000_0756, MODE_ESCORT, 1332, 1569),
    ];
    for (map_guid, mode, placeable, scripted_door) in cases {
        let map = maps
            .game_map(map_guid, mode, "test", false, &[6, 6])
            .unwrap();
        let pose = *map
            .scene_placement_poses
            .iter()
            .find(|pose| pose.placeable == placeable)
            .expect("authored pose should be in the mode catalog");
        assert!(
            !map.scene_placement_poses
                .iter()
                .any(|pose| pose.placeable == scripted_door)
        );
        let scene = assets.prepare(map).unwrap();
        let entity = MAP_ENTITY_BIT | placeable;
        for (owner, tick) in [(OWNER, FIRST_TICK), (OWNER + 1, FIRST_TICK + 120)] {
            let viewer = PlayerAppearance {
                entity: owner,
                slot: 0,
                team: 0,
                card: &card,
            };
            let mut world = WorldDelivery::new(owner);
            world.start(&scene, &viewer, tick).unwrap();

            let create = send_for(&mut world, entity).unwrap();
            assert_eq!(
                create.update.operation,
                Some(Operation::Placeable(placeable))
            );
            assert!(send_for(&mut world, entity).is_none());
            world.acknowledge(outcome(Arc::clone(&create), false), Duration::ZERO);
            assert!(Arc::ptr_eq(&create, &send_for(&mut world, entity).unwrap()));
            world.acknowledge(outcome(create, true), Duration::ZERO);

            let movement = send_for(&mut world, entity).unwrap();
            assert!(movement.update.operation.is_none());
            assert_eq!(movement.update.movement.unwrap().position, pose.position);
            world.acknowledge(outcome(Arc::clone(&movement), false), Duration::ZERO);
            assert!(Arc::ptr_eq(
                &movement,
                &send_for(&mut world, entity).unwrap()
            ));
            world.acknowledge(outcome(movement, true), Duration::ZERO);
            assert!(send_for(&mut world, entity).is_none());
        }
    }
}

#[test]
fn authored_placement_facing_uses_the_movement_block_angles() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/scene-placement-pose-v1.json"
    ))
    .unwrap();
    let pose: crate::game_content::ScenePlacementPose =
        serde_json::from_value(fixture["input"]["pose"].clone()).unwrap();
    let movement = crate::room_primitives::placement_movement(pose.position, pose.rotation);
    let expected = &fixture["expected"];
    assert_eq!(serde_json::json!(movement.position), expected["position"]);
    assert_eq!(serde_json::json!(movement.yaw), expected["yaw"]);
    assert_eq!(
        serde_json::json!(movement.body_pitch),
        expected["body_pitch"]
    );
}
