use super::*;

#[test]
fn owner_move_to_gap_exit_cancels_before_next_pose_and_retires_drive_velocity() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/native-owner-move-to-v1.json"
    ))
    .unwrap();
    let case = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "scope-exit-before-pose-retires-drive-velocity")
        .unwrap();
    let mut h = Harness::new(7, false, None);
    h.step(SECONDARY);
    h.step(SECONDARY);
    let before = h.player().mover.pose();
    let state = h.state(1).unwrap();
    let old = (state.activation, state.start_ms);
    // A large gap has an unposed release boundary before the next pose.
    h.step_at(h.frame + 70, 0);
    let after = h.player().mover.pose();
    assert!(!h.active(1));
    assert!(!h.active(2));
    assert!(h.active(3));
    assert!(!h.player().mover.scripted_motion_at(h.frame));
    assert!(h.player().mover.owner_move_result(h.frame).is_none());
    assert!(
        before.velocity[0] > 0.0,
        "the earlier pose must have produced drive velocity"
    );
    assert_eq!(
        after.velocity[0],
        case["after_drive_velocity_x"].as_f64().unwrap(),
        "an unposed scope release must retire the drive before free movement"
    );
    assert!(after.position[0] < before.position[0] + 0.16);
    h.step(SECONDARY);
    let new = h.state(1).unwrap();
    assert_ne!((new.activation, new.start_ms), old);
    assert!(new.move_request().is_some());
}

#[test]
fn owner_move_to_rejects_real_completion_after_scope_release() {
    let mut h = Harness::new(5, false, None);
    h.step(SECONDARY);
    for _ in 0..24 {
        h.step(SECONDARY);
    }
    assert!(h.state(1).unwrap().move_request().is_some());
    // Physics still owns this pose; the subsequent release invalidates the
    // result before the VM delivers it at the end of the frame.
    h.step(0);
    assert_eq!(
        h.player()
            .mover
            .owner_move_result(h.frame)
            .map(|(_, result)| result),
        Some(MoveOutcome::Arrived)
    );
    assert!(!h.active(1));
    assert!(!h.active(2));
    assert_eq!(h.state(3).unwrap().activation, 1);
    h.step(SECONDARY);
    assert!(h.state(1).unwrap().move_request().is_some());
    assert!(!h.active(2));
    h.step(SECONDARY);
    assert!(!h.active(1));
    assert!(h.active(2));
    assert_eq!(h.state(2).unwrap().activation, 1);
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_direct_lip_routes_the_movement_to_the_validated_edge() {
    // Exported destination selector, byte-decoded: I1221 ? I1220 : I431.
    // The wall branch reads m_5ED803CF, so a promoted rope must publish its
    // validated transition there for the pull to stand on the lip; the raw
    // sample stays internal to the trace.
    let mut lane = HookLane::full_kit_rim();
    let mut destination = None;
    let mut first_move = None;
    let mut max_flight_y = f64::MIN;
    for _ in 0..320 {
        lane.step_aim(0x040 | 0x008, 0, LIP_AIM_PITCH);
        let (variables, move_to) = kit_hook_view(&lane);
        drop(variables);
        destination = destination.or(move_to);
        let states = lane.states();
        if let Some(state) = states
            .into_iter()
            .find(|state| state.move_to && state.active)
        {
            match first_move {
                Some(activation) => assert_eq!(
                    activation, state.activation,
                    "a promoted walk is one activation (reference stop latch)"
                ),
                None => first_move = Some(state.activation),
            }
            // While the pull owns the pose the feet may not exceed the
            // standing spot's own height ? the lift is the lip, never a
            // hop above it (bug 2 is a lift-on-wall defect; a hop above
            // the destination would be a second one).
            max_flight_y = max_flight_y.max(lane.position()[1]);
        }
    }
    assert!(
        max_flight_y <= 6.05,
        "the walk never climbs above its own standing spot: {max_flight_y}"
    );
    let (variables, _) = kit_hook_view(&lane);
    assert_close(
        pinned_vector(&variables, 1220),
        [0.0, 6.0, 14.0],
        1e-2,
        "the authored final attach output carries the lip",
    );
    assert_close(
        pinned_vector(&variables, 431),
        [0.0, 6.0, 15.0],
        1e-2,
        "the movement output publishes the standing point, not the lip line",
    );
    assert_close(
        pinned_vector(&variables, 434),
        [0.0, 0.0, -1.0],
        1e-2,
        "the attach normal is the wall face",
    );
    let destination = destination.expect("the promoted walk begins a movement");
    //grapple.py `request_finish` : the rope sticks on the lip and
    // the BODY walks to the standing point ? a full footprint (2r = 0.7 m
    // on this capsule) behind the face, so the arriving capsule is fully
    // supported on the shelf instead of half-buried in the wall.
    assert_close(
        destination,
        [0.0, 6.0, 15.0],
        1e-2,
        "the static branch walks onto the cap one radius behind the lip (2r inset, r=0.5)",
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack ORPHEUS_RUNTIME_DIR"]
fn full_kit_aim_just_above_the_lip_attaches_to_the_same_edge() {
    let mut lane = HookLane::full_kit_rim();
    let pitch = -3400;
    let elevation = aim_elevation(pitch);
    let scene = crate::collision_scene::CollisionScene::movement_probe(
        &rim_cache(&[]),
        &Default::default(),
    )
    .unwrap();
    assert!(
        scene
            .checked_cast_ray(
                [0.0, 1.55, 0.0],
                [0.0, elevation.sin(), elevation.cos()],
                20.0,
                0x18
            )
            .unwrap()
            .is_none(),
        "the centre ray must sail over the same lip"
    );
    for frame in 0..90 {
        lane.step_aim(if frame < 3 { 0x008 } else { 0 }, 0, pitch);
        let (vars, movement) = kit_hook_view(&lane);
        if let Some(destination) = movement {
            assert_close(
                pinned_vector(&vars, 1220),
                [0.0, 6.0, 14.0],
                1e-2,
                "assisted anchor",
            );
            assert_close(
                destination,
                [0.0, 6.0, 15.0],
                1e-2,
                "without a centre hit, the walk still goes to the standing point on the cap",
            );
            lane.complete();
            return;
        }
    }
    panic!("the just-above aim did not start a pull");
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack ORPHEUS_RUNTIME_DIR"]
fn full_kit_pulls_a_mid_wall_hit_to_the_raw_anchor_without_a_lift() {
    let mut lane = HookLane::full_kit_rim();
    let want = direct_target(MID_WALL_AIM_PITCH, 14.0, 1.55);
    let mut destination = None;
    let mut max_flight_y: Option<f64> = None;
    let mut arrived = false;
    for _ in 0..150 {
        lane.step_aim(0x040 | 0x008, 0, MID_WALL_AIM_PITCH);
        let (variables, move_to) = kit_hook_view(&lane);
        drop(variables);
        destination = destination.or(move_to);
        let in_flight = lane
            .states()
            .into_iter()
            .any(|state| state.move_to && state.active);
        if in_flight {
            let y = lane.position()[1];
            max_flight_y = Some(max_flight_y.map_or(y, |previous| previous.max(y)));
        } else if max_flight_y.is_some() {
            arrived = true;
        }
    }
    let destination = destination.expect("a raw hit still begins the movement");
    assert_close(destination, want, 2e-2, "the direct pull target");
    let max_flight_y = max_flight_y.expect("the raw pull owns at least one movement frame");
    assert!(
        arrived,
        "the activation must complete inside the walk window"
    );
    assert!(
        max_flight_y <= want[1] + 0.1,
        "a raw wall pull may not exceed its own line: rose to {max_flight_y}, line ends at {}",
        want[1]
    );
    assert!(
        max_flight_y < 5.9,
        "a belly hit below the window never stands on the lip: {max_flight_y}"
    );
    let (variables, _) = kit_hook_view(&lane);
    assert_close(
        pinned_vector(&variables, 431),
        want,
        2e-2,
        "the rope stays on the raw face hit",
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_keeps_the_direct_pull_behind_an_unrelated_occluder() {
    // The reference fin case: an unrelated slab stands on the eye-to-anchor
    // line below the lip. The sight test rejects the candidate ? proximity
    // excuses nothing ? and the pull lands on the fin's own face, never a
    // jump through the blocker.
    let mut lane = HookLane::full_kit_rim_fin();
    let want = direct_target(LIP_AIM_PITCH, 11.2, 1.55);
    let mut destination = None;
    for _ in 0..150 {
        lane.step_aim(0x040 | 0x008, 0, LIP_AIM_PITCH);
        let (variables, move_to) = kit_hook_view(&lane);
        drop(variables);
        destination = destination.or(move_to);
    }
    let destination = destination.expect("the fin face hit begins the movement");
    assert_close(destination, want, 2e-2, "the pull stops at the fin face");
    let (variables, _) = kit_hook_view(&lane);
    assert_close(
        pinned_vector(&variables, 431),
        want,
        2e-2,
        "the rope anchors on the fin, not the lip",
    );
    lane.complete();
}

#[test]
fn rim_cache_answers_the_lip_aim_where_the_fixture_pins_it() {
    use crate::collision_scene::CollisionScene;
    let scene = CollisionScene::movement_probe(&rim_cache(&[]), &Default::default()).unwrap();
    let el = aim_elevation(LIP_AIM_PITCH);
    let direction = [0.0, el.sin(), el.cos()];
    let hit = scene
        .checked_cast_ray([0.0, 1.55, 0.0], direction, 40.0, 0x18)
        .expect("both ray endpoints are inside the grid");
    let Some(hit) = hit else {
        panic!("the centre ray must meet the wall face");
    };
    assert_close(hit.point, [0.0, 5.69, 14.0], 0.01, "the fixture hit");
    assert_close(hit.normal, [0.0, 0.0, -1.0], 1e-3, "the wall face normal");
    let down = scene
        .checked_cast_ray([0.0, 7.0, 15.0], [0.0, -1.0, 0.0], 2.0, 0x18)
        .expect("inside the grid")
        .expect("the cap answers the standing probe");
    assert_close(down.point, [0.0, 6.0, 15.0], 1e-3, "the walkable top");
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_direct_floor_hit_keeps_the_raw_attachment() {
    let mut lane = HookLane::full_kit_rim();
    // Downward aim: the floor is hit before the rim and beyond the
    // minimum range. The final attachment must stay on that floor.
    for frame in 0..90 {
        lane.step_aim(if frame < 3 { 0x008 } else { 0 }, 0, 4096);
        if lane.projection_var(435) == Some(Value::Bool(true)) {
            let (vars, _) = kit_hook_view(&lane);
            let hit = pinned_vector(&vars, 431);
            assert_close(
                hit,
                [0.0, 0.0, 1.55 / aim_elevation(-4096).tan()],
                1e-2,
                "the centre ray hits the floor before the lip",
            );
            assert_eq!(pinned_vector(&vars, 1220), hit);
            lane.complete();
            return;
        }
    }
    panic!("the prepared kit did not record the floor hit");
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_translated_oblique_hit_publishes_static_attach() {
    use crate::script_snapshot_wire::View;
    use crate::{collision_cache::read_movement_cache, collision_scene::CollisionScene};

    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let cache =
        read_movement_cache(std::fs::File::open(root.join("collision/0688.col")).unwrap()).unwrap();
    let ids = Default::default();
    let spatial = Arc::new(CollisionScene::movement_probe(&cache, &ids).unwrap());
    let physical = Arc::new(ContactWorld::from_movement_cache(cache, &ids).unwrap());
    let (x, z) = (40.25, 34.5);
    let floor = spatial.triangles().ground(x, z, 20.0, -8.0, 0x18).unwrap();
    let mut lane = HookLane::full_kit(4.0);
    let room = lane.scene.simulation_mut();
    room.enable_spatial_queries(
        false,
        Arc::clone(&spatial),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    room.player_body_mut(lane.id).unwrap().mover = Mover::new(
        MoverSettings {
            eye_height_override: Some(1.55),
            ..MoverSettings::default()
        },
        physical,
        [x, floor.y, z],
        0,
        0x18,
    )
    .unwrap();
    let (yaw, pitch) = (27500, -4100);
    for _ in 0..20 {
        lane.step_aim(0, yaw, pitch);
    }
    let mut expected = None;
    let mut pull_frames = 0;
    for frame in 0..90 {
        lane.step_aim(if frame < 3 { 0x008 } else { 0 }, yaw, pitch);
        let runtime = lane
            .scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        let snapshot = runtime.snapshot().unwrap();
        let instance_id = lane.states_with_instance().unwrap();
        let instance = &snapshot.instances[&instance_id];
        if let Some(trace) = instance.states.get(&0).filter(|state| state.active) {
            if let StateKind::StaticTrace {
                origin,
                direction,
                length,
                category,
                ..
            } = trace.kind
            {
                expected = Some(
                    spatial
                        .checked_cast_ray(origin, direction, length, category)
                        .unwrap()
                        .expect("prepared scene has a direct hit")
                        .point,
                );
            }
        }
        if instance.states.get(&1).is_some_and(|state| state.active) {
            let point = expected.expect("the flight was observed before the pull");
            for view in [View::Owner, View::Observer] {
                let projected = runtime.encoder().project(snapshot, view).unwrap();
                let vars = &projected.instances[&instance_id].variables.values;
                for slot in [431, 1220] {
                    assert_close(
                        pinned_vector(vars, slot),
                        point,
                        1e-4,
                        "projected static hit",
                    );
                }
            }
            pull_frames += 1;
        }
    }
    assert!(
        pull_frames >= 2,
        "the attach must remain available during the pull"
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_promoted_flight_tip_interpolates_to_the_lip() {
    // The presentation rope tip must run from the launch origin toward the
    // same validated edge the pull will terminate on, not along the raw ray
    // with a snap at arrival. Both promoted aims share the edge [0, 6, 14].
    let origin = [0.0f64, 1.55, 0.0];
    let edge = [0.0f64, 6.0, 14.0];
    for pitch in [LIP_AIM_PITCH, -3400] {
        let mut lane = HookLane::full_kit_rim();
        let mut samples = 0;
        let mut previous = None;
        for frame in 0..120 {
            lane.step_aim(if frame < 3 { 0x040 | 0x008 } else { 0 }, 0, pitch);
            let (variables, movement) = kit_hook_view(&lane);
            if movement.is_some() {
                break;
            }
            if let Some(Value::Vector(tip)) = variables.get(&432) {
                let tip = *tip;
                if frame >= 3 {
                    let off = off_segment(origin, edge, tip);
                    let along = along_segment(origin, edge, tip);
                    assert!(
                        off <= 1e-3 && (0.0..=1.0).contains(&along),
                        "aim {pitch} frame {frame}: tip {tip:?} is {off:.4} off the launch line to the edge (along {along:.4})"
                    );
                    if let Some(before) = previous {
                        assert!(
                            along >= before - 1e-6,
                            "aim {pitch} frame {frame}: the tip fell back"
                        );
                    }
                    previous = Some(along);
                    samples += 1;
                }
            }
        }
        assert!(
            samples >= 5,
            "aim {pitch}: too few in-flight tip samples ({samples})"
        );
        lane.complete();
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_unpromoted_flight_tip_stays_on_the_raw_ray() {
    // A mid-wall direct hit and an out-of-range miss keep the historical
    // ray trajectory: the tip's distance to the raw ray line stays at zero
    // while the sample moves away from the origin toward the ray endpoint.
    for (pitch, _hit) in [(
        MID_WALL_AIM_PITCH,
        direct_target(MID_WALL_AIM_PITCH, 14.0, 1.55),
    )] {
        let elevation = aim_elevation(pitch);
        // A point one rope length along the raw centre ray.
        let reference = [
            0.0f64,
            1.55 + 20.0 * elevation.sin(),
            20.0 * elevation.cos(),
        ];
        let origin = [0.0f64, 1.55, 0.0];
        let mut lane = HookLane::full_kit_rim();
        let mut samples = 0;
        let mut previous = 0.0f64;
        for frame in 0..60 {
            lane.step_aim(if frame < 3 { 0x040 | 0x008 } else { 0 }, 0, pitch);
            let (variables, movement) = kit_hook_view(&lane);
            if movement.is_some() {
                break;
            }
            if let Some(Value::Vector(tip)) = variables.get(&432) {
                let tip = *tip;
                if frame >= 3 {
                    // The ray line runs origin -> (hit, or the eye-forward
                    // endpoint for the miss); the tip must be on it.
                    let along = along_segment(origin, reference, tip);
                    let off = off_segment(origin, reference, tip);
                    assert!(
                        off <= 1e-3 && (0.0..=1.0 + 1e-6).contains(&along),
                        "aim {pitch} frame {frame}: unpromoted tip {tip:?} left the ray (along {along:.4})"
                    );
                    assert!(along >= previous - 1e-6, "aim {pitch}: the tip fell back");
                    previous = along;
                    samples += 1;
                }
            }
        }
        assert!(
            samples >= 5,
            "aim {pitch}: too few in-flight samples ({samples})"
        );
        lane.complete();
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_press_launches_the_authored_contract() {
    let mut lane = MineLane::full_kit(2.0);
    // The throw re-arms the recharge (the authored 15 s starts on the throw),
    // and nothing in the mine's lifecycle ? deploy, trigger, detonation or
    // the poison window ? moves the stamp again. There are no graph-side
    // cooldown records: the HUD bar rides the standard ability recharge.
    let before = lane.mine_cooldown();
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    // One more tick so the delivery pass that saw the deployed actor has
    // already queued its reconcile records.
    lane.step(0);
    frames += 1;
    // The throw itself re-arms the recharge on the volley report (the
    // authored 15 s starts on the throw); the payload's rate never moves.
    let mut thrown = lane.mine_cooldown();
    while thrown.last_ms == before.last_ms && frames < 240 {
        lane.step(0);
        frames += 1;
        thrown = lane.mine_cooldown();
    }
    assert!(
        thrown.last_ms != before.last_ms && thrown.rate == before.rate,
        "the throw re-arms the recharge: {before:?} -> {thrown:?}"
    );
    assert_eq!(
        lane.taken.len(),
        1,
        "one commanded press launches exactly one mine"
    );
    // Everything the handoff carries was discovered from the prepared graphs:
    // definition and script from the volley, contract from the actor graph
    // one PlayScript hop deep.
    let spawn = lane.taken[0];
    assert_eq!(spawn.definition, PREPARED_MINE.deploy_definition);
    assert_eq!(spawn.script, PREPARED_MINE.deploy_script);
    let contract = spawn.contract;
    assert_eq!(contract.health, PREPARED_MINE.health);
    assert_eq!(contract.arm, PREPARED_MINE.arm);
    assert_eq!(contract.trigger_radius, PREPARED_MINE.trigger_radius);
    assert_eq!(contract.poison_radius, PREPARED_MINE.poison_radius);
    assert_eq!(
        contract.total, PREPARED_MINE.total,
        "the amount expression evaluates through the shared evaluator"
    );
    assert_eq!(contract.duration, PREPARED_MINE.duration);
    assert_eq!(contract.loadout, PREPARED_MINE.loadout);
    assert_eq!(
        contract.tags.as_slice(),
        &[
            0x0D80_0000_0000_022E,
            0x0D80_0000_0000_03BE,
            0x0D80_0000_0000_1628,
            0x0D80_0000_0000_2D4B,
            0x0D80_0000_0000_4910,
            0x0D80_0000_0000_4D29,
        ][..],
        "the authored damage tags ride every pulse"
    );
    // The mine flies, deploys on the panel, arms, detonates at the bot and
    // the poison window drains. Through all of it the projected recharge
    // payload keeps counting from its authored stamp: no graph event re-arms
    // it on shot, deploy, detonation or expiry (unlike the hook's var[61]).
    let mut settled = false;
    while !settled && frames < 3200 {
        lane.step(0);
        frames += 1;
        settled = lane.settled.iter().sum::<f64>() >= PREPARED_MINE.total - 1e-6;
    }
    assert!(
        settled,
        "the authored window settles 75 in whole points over 5 s: {:?} (live mines: {}, taken: {})",
        (lane.settled.len(), lane.settled.iter().sum::<f64>()),
        lane.scene.simulation().live_mines().len(),
        lane.taken.len()
    );
    // Through deploy, trigger, detonation and the full poison window the
    // projected payload keeps counting from the throw's stamp: nothing in
    // the mine's lifecycle re-arms it (no partial reset on death).
    let after = lane.mine_cooldown();
    assert_eq!(
        (after.last_ms, after.rate),
        (thrown.last_ms, thrown.rate),
        "no mine lifecycle event re-arms the recharge"
    );
    assert!(
        after.current >= thrown.current
            && after.current - thrown.current <= f64::from(frames) * 0.02 * after.rate + 0.01,
        "the charge only counts the wall clock back at its authored rate: {thrown:?} -> {after:?}"
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack carrying the deployed-definition entity record at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_deploy_projects_frozen_idle_baseline_and_arrow_message() {
    use crate::script_init::Snapshot;
    use crate::script_wire::Value;

    let mut lane = MineLane::full_kit(2.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 640 {
        lane.step(0);
        frames += 1;
    }
    let actor = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .map(|mine| mine.entity)
        .expect("the mine deploys an actor");
    let known_wires: Vec<u32> = lane
        .deployed_creates()
        .iter()
        .map(|&(wire, _)| wire)
        .chain(std::iter::once(actor))
        .collect();
    let mentions_actor = move |snapshot: &Snapshot| {
        let hit = |value: &Value| matches!(value, Value::Entity(id) if known_wires.contains(id));
        snapshot.variables.values().any(hit)
            || snapshot
                .instances
                .values()
                .any(|instance| instance.graph == 0x0056 && instance.variables.values().any(hit))
            || snapshot
                .resolved_bindings
                .values()
                .any(|value| matches!(value, Value::Entity(id) if known_wires.contains(id)))
    };
    let mentions_room_actor = |snapshot: &Snapshot| {
        snapshot.instances.values().any(|instance| {
            instance.graph == 0x0056
                && instance
                    .variables
                    .values()
                    .any(|value| matches!(value, Value::Entity(id) if *id == actor))
        })
    };
    assert!(
        !mentions_room_actor(
            lane.scene
                .simulation()
                .player_body(lane.id)
                .unwrap()
                .runtime
                .as_ref()
                .unwrap()
                .snapshot()
                .unwrap()
        ),
        "the creator body cannot name an actor that has not announced itself yet"
    );
    // The presentation arms on the first settle pass after the deploy tick
    // (the handoff itself runs mid-tick, where no spatial frame is published).
    lane.step(0);
    // (1) The definition's entity record in this pack yields the frozen idle
    // baseline, built over the record's presentation root plus the volley
    // on-spawn script root (the authored two-root shape `0057` + `25B4`).
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(actor)
        .expect("the pack's entity record yields the deployed idle baseline");
    assert!(
        baseline.snapshot.has_graph(0x0057) && baseline.snapshot.has_graph(0x25B4),
        "the host runs both authored roots"
    );
    // (2) The arrow message arrives at the thrower's body VM: the `0056`
    // listener stores the sender, so the actor's room identity appears in the
    // owner snapshot. (The per-viewer re-key of exactly this reference is
    // pinned by the synthetic contract.)
    let mut seen_in_owner_vm = false;
    for _ in 0..8 {
        lane.step(0);
        let runtime = lane
            .scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        if mentions_actor(runtime.snapshot().unwrap()) {
            seen_in_owner_vm = true;
            break;
        }
    }
    assert!(
        seen_in_owner_vm,
        "the authored producer message reaches the thrower's body VM"
    );
    // (3) The owner's acknowledged create is followed by exactly one script
    // section carrying the baseline.
    let owner_wire = lane
        .deployed_creates()
        .first()
        .map(|(entity, _)| *entity)
        .expect("the owner saw the actor create");
    let sections: Vec<_> = lane
        .delivered
        .iter()
        .filter(|record| record.entity == owner_wire && record.chunk.is_some())
        .collect();
    assert_eq!(
        sections.len(),
        1,
        "one idle section for the acknowledged actor"
    );
    // (4) A viewer that joins after the deploy still receives create-then-
    // section on its own acknowledged wire (late join through the same pass).
    let mut late = WorldDelivery::new(OWNER + 7);
    late.started = Some(lane.now);
    late.input.processed = Some(lane.now);
    late.created.insert(OWNER + 7);
    late.set_controller_data(lane.now);
    late.remote_players
        .insert(lane.id.entity, (lane.id, BotLifetime::Live));
    late.created.insert(lane.id.entity);
    let mut late_updates = Vec::new();
    for _ in 0..2 {
        lane.scene
            .simulation_mut()
            .prepare_spatial_frame(lane.now + 1)
            .unwrap();
        lane.step(0);
        late.sync_mines(lane.scene.simulation_mut()).unwrap();
        MineLane::deliver(&mut late, &mut late_updates, lane.now);
    }
    let late_actor = late
        .mine_seen
        .get(&actor)
        .map(|view| view.wire)
        .expect("the late viewer reconciles the live actor");
    assert!(
        late_updates.iter().any(|record| record.entity == late_actor
            && matches!(
                &record.operation,
                Some(crate::world::Operation::Create(create))
                    if create.definition == PREPARED_MINE.deploy_definition
            )),
        "the late join receives the actor create on its own wire"
    );
    let late_sections: Vec<_> = late_updates
        .iter()
        .filter(|record| record.entity == late_actor && record.chunk.is_some())
        .collect();
    assert_eq!(
        late_sections.len(),
        1,
        "the baseline follows once on the acknowledged late-join wire"
    );
    // (5) The host is presentation-only: the baseline is a single frozen
    // snapshot and further room work neither re-projects it nor re-sends it.
    for _ in 0..8 {
        lane.step(0);
        late.sync_mines(lane.scene.simulation_mut()).unwrap();
        MineLane::deliver(&mut late, &mut late_updates, lane.now);
    }
    assert!(
        Arc::ptr_eq(
            &baseline,
            &lane
                .scene
                .simulation()
                .mine_baseline(actor)
                .expect("the baseline survives")
        ),
        "the room keeps one frozen baseline"
    );
    assert_eq!(
        late_updates
            .iter()
            .filter(|record| record.entity == late_actor && record.chunk.is_some())
            .count(),
        1,
        "the frozen host emits no further sections"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_floor_create_keeps_identity() {
    let mut lane = MineLane::open_room();
    let mut cache = panel_cache(0.0);
    cache.meshes[0].vertices = vec![
        [-60.0, -1.0, -60.0],
        [-60.0, -1.0, 60.0],
        [60.0, -1.0, -60.0],
        [60.0, -1.0, 60.0],
    ];
    let floor = Arc::new(
        crate::collision_scene::CollisionScene::movement_probe(&cache, &Default::default())
            .unwrap(),
    );
    lane.scene.fixture_set_movement_probe(Arc::clone(&floor));
    lane.scene.fixture_set_combat_rays(floor);
    for _ in 0..12 {
        lane.step(MINE_PRESS);
    }
    for _ in 0..240 {
        lane.step(0);
        if !lane.scene.simulation().live_mines().is_empty() {
            break;
        }
    }
    let mine = lane.scene.simulation().live_mines()[0];
    assert_eq!(mine.normal, [0.0, 1.0, 0.0]);
    assert!((mine.position[1] + 0.98).abs() < 1e-6);
    // The observer still has to retire the AF flight before reusing its ID.
    for _ in 0..80 {
        lane.step(0);
    }
    for updates in [&lane.delivered, &lane.observed] {
        assert_deployed_mine_payload(updates, "floor");
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_deploys_past_the_bot_and_detonates_through_the_production_tick() {
    let mut lane = MineLane::full_kit(2.0);
    let thrown_definition = 0x0400_0000_0000_00AF;
    let runtime = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .unwrap()
        .runtime
        .as_ref()
        .unwrap();
    assert!(
        runtime
            .projectile_leases()
            .unwrap()
            .blocks()
            .iter()
            .all(|block| block.definition != thrown_definition),
        "the authored non-predicting volley must not advertise a prediction lease"
    );
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    // Flight ignores the bot at z = 1: no actor exists before the wall.
    assert!(lane.scene.simulation().live_mines().is_empty());
    let mut position = None;
    while position.is_none() && frames < 600 {
        lane.step(0);
        frames += 1;
        position = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map(|mine| mine.position);
    }
    let landing = position.expect("world contact deploys");
    assert!(landing[2] > 1.5);
    let mut late = WorldDelivery::new(OWNER + 2);
    late.started = Some(lane.now);
    late.created.insert(OWNER + 2);
    late.set_controller_data(lane.now);
    late.sync_mines(lane.scene.simulation_mut()).unwrap();
    let mut late_updates = Vec::new();
    MineLane::deliver(&mut late, &mut late_updates, lane.now);
    let late_wire = late_updates.iter().find_map(|update| {
        matches!(&update.operation, Some(Operation::Create(create)) if create.definition == lane.taken[0].definition)
            .then_some(update.entity)
    }).expect("late viewer receives a standalone mine without flight history");
    assert_eq!(late_wire >> 29, 6, "not in any predicted lease namespace");
    assert_eq!(
        lane.scene.simulation().live_mines()[0].normal,
        [0.0, 0.0, -1.0],
        "the throw skims past the bot and sticks to the range wall, whose \
         normal the accepted lane had always silently discarded"
    );
    // The authored second arms the scan; the bot sits inside it, so the mine
    // detonates (retiring the actor) and the window settles 75 damage in
    // whole pulses through the same combat pipeline.
    let mut window = 0.0;
    while frames < 1600 && window < PREPARED_MINE.total {
        lane.step(0);
        frames += 1;
        window = lane.settled.iter().sum();
    }
    assert!(
        (window - PREPARED_MINE.total).abs() <= 1e-6,
        "the full authored window settles through the combat pipeline: {:?}",
        lane.settled
    );
    assert_eq!(
        lane.settled.len(),
        PREPARED_MINE.total as usize,
        "the accumulator settles one whole point per pulse"
    );
    assert!(
        lane.settled.iter().all(|pulse| (pulse - 1.0).abs() < 1e-6),
        "every pulse is one whole point at the authored 15/s rate (the last
         carries the float remainder of the drain): {:?}",
        lane.settled.last()
    );
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the actor retires at detonation"
    );
    for (viewer, updates) in [("owner", &lane.delivered), ("observer", &lane.observed)] {
        let projectile = updates
            .iter()
            .position(|record| {
                matches!(&record.operation,
                    Some(Operation::Create(create)) if create.definition == thrown_definition
                )
            })
            .unwrap_or_else(|| panic!("{viewer}: missing ordinary projectile confirmation"));
        let wire = updates[projectile].entity;
        assert_eq!(
            updates
                .iter()
                .filter(|update| update.entity == lane.id.entity && update.ch2.is_some())
                .count(),
            1,
            "{viewer}: exactly one explicit volley launch"
        );
        let lifecycle: Vec<_> = updates
            .iter()
            .filter(|record| record.entity == wire)
            .filter_map(|record| record.operation.as_ref())
            .collect();
        assert!(
            matches!(lifecycle.as_slice(), [Operation::Create(_), Operation::Destroy,
            Operation::Create(actor), Operation::Update(_), Operation::Destroy]
            if actor.definition == PREPARED_MINE.deploy_definition && actor.movement.is_some()),
            "the flight is destroyed before the actor reuses its identity: {lifecycle:?}"
        );
    }
    for updates in [&lane.delivered, &lane.observed] {
        assert_deployed_mine_payload(updates, "wall");
    }
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_expires_with_a_silent_flight() {
    let mut lane = MineLane::open_room();
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(lane.taken.len(), 1, "the press launched its mine");
    while frames < 600 {
        lane.step(0);
        frames += 1;
        assert!(
            lane.scene.simulation().live_mines().is_empty(),
            "the open-room flight must not deploy an actor"
        );
    }
    assert!(lane.deployed_creates().is_empty());
    assert!(lane.settled.is_empty(), "an expired flight hits nothing");
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_tracks_a_second_player_body_entering_its_radius() {
    let (bytes, _) = prepared_bundle(false);
    let _root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let hero = prepared_widowmaker_hero();
    let factory = PlayerBodyFactory::from_body(
        Arc::new(GraphStore::from_json(&bytes).unwrap()),
        crate::test_support::runtime::shared_runtime_104319().codecs(),
        0,
        &hero,
        None,
        false,
    )
    .unwrap();
    let mover_at = |position| {
        Mover::new(
            MoverSettings {
                gravity_scale: 0.0,
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            position,
            0,
            0x18,
        )
        .unwrap()
    };
    for team in [0, 1] {
        // Use a second authored player VM, not a stock Practice Range bot.
        let mut lane = MineLane::spawn_with(Some(2.0), 20.0, 100.0, &[]);
        let target = avatar(2, 1);
        let mover = mover_at([8.0, 0.0, 1.0]);
        let runtime = factory
            .start(OwnerBodySpawn {
                controller: OWNER + 2,
                entity: target.entity,
                body_filter: crate::match_scene::team_bit(team).unwrap(),
                slot: 1,
                frame: lane.now,
                pose: mover.pose(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            })
            .unwrap();
        lane.scene
            .simulation_mut()
            .spawn_player_body(
                PlayerBodyState::new(
                    target,
                    OWNER + 2,
                    1,
                    team,
                    hero.guid,
                    mover,
                    Some(Box::new(runtime)),
                    lane.now,
                    None,
                )
                .with_body_template(hero.body),
            )
            .unwrap();
        let healths = |lane: &MineLane| {
            [target, lane.id].map(|id| {
                lane.scene
                    .simulation()
                    .player_body(id)
                    .unwrap()
                    .vitals()
                    .unwrap()
                    .total()
            })
        };
        let before = healths(&lane);
        assert!(before[0] > PREPARED_MINE.total);
        for _ in 0..12 {
            lane.step(MINE_PRESS);
        }
        for _ in 0..240 {
            if !lane.scene.simulation().live_mines().is_empty() {
                break;
            }
            lane.step(0);
        }
        assert_eq!(lane.scene.simulation().live_mines().len(), 1);
        for _ in 0..80 {
            lane.step(0);
        }
        assert_eq!(lane.scene.simulation().live_mines().len(), 1);
        assert_eq!(healths(&lane), before, "out-of-range body stays unharmed");
        // Move the body across the scan boundary without involving input transport.
        lane.scene
            .simulation_mut()
            .player_body_mut(target)
            .unwrap()
            .mover = mover_at([0.0, 0.0, 1.0]);
        for _ in 0..24 {
            lane.step(0);
        }
        let mid = before[0] - healths(&lane)[0];
        if team == 1 {
            assert!(
                mid > 0.0 && mid < PREPARED_MINE.total,
                "partial poison drain: {mid}"
            );
            assert!(lane.scene.simulation().live_mines().is_empty());
        } else {
            assert_eq!(mid, 0.0, "friendly entry does not trigger");
            assert_eq!(lane.scene.simulation().live_mines().len(), 1);
        }
        for _ in 0..350 {
            lane.step(0);
        }
        let after = healths(&lane);
        let expected = if team == 1 { PREPARED_MINE.total } else { 0.0 };
        assert!((before[0] - after[0] - expected).abs() < 1e-9);
        assert_eq!(before[1], after[1]);
        eprintln!(
            "team={team} early_damage={mid:.3} total_damage={:.3} owner_hp={:.3}",
            before[0] - after[0],
            after[1]
        );
        lane.complete();
    }
}
