use super::*;

/// The terminal event a presenter-produced callout must survive: merge the
/// authored callouts into the viewer-keyed projection (the same operation
/// delivery performs when the `Destroy` goes out), re-encode, and check the
/// callout actually joins the transmitted callout log.
#[test]
fn mine_terminal_projection_carries_the_authored_end_callout() {
    use crate::script_init::FrameCallout;

    let graphs =
        GraphStore::from_json(br#"{"version":1,"bodies":{},"missing":[],"graphs":[]}"#).unwrap();
    let codecs = CodecTable::from_json(r#"{"classes":{}}"#).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let source = 0xc018_0002;
    let observer = 0x0a00_c002;
    let baseline = pack_baseline(&encoder, source, 2);
    let callouts = [FrameCallout {
        serial: 3,
        instance: 1,
        position: 15,
    }];

    let mut merged = baseline.snapshot.for_scene_entity(observer);
    for callout in &callouts {
        merged = merged.with_callout(*callout);
    }
    assert_eq!(
        merged.callouts.len(),
        baseline.snapshot.callouts.len() + callouts.len(),
        "the end callout joins the projection's callout log"
    );
    let payload = encoder.full(&merged).unwrap();
    assert!(
        !payload.as_bytes().is_empty(),
        "the merged terminal projection encodes"
    );
}

#[test]
fn mine_baseline_transmits_the_viewer_rekeyed_snapshot() {
    use crate::script_snapshot_wire::StaticSceneBaseline;
    use crate::script_wire::{Value as ScriptValue, Variables};

    let graphs =
        GraphStore::from_json(br#"{"version":1,"bodies":{},"missing":[],"graphs":[]}"#).unwrap();
    let codecs = CodecTable::from_json(r#"{"classes":{}}"#).unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let source = 0xc018_0001;
    let snapshot =
        ProjectedSnapshot::scene(source, Variables::from([(41, ScriptValue::Entity(source))]));
    let baseline = StaticSceneBaseline {
        payload: encoder.full(&snapshot).unwrap(),
        snapshot,
    };
    for viewer in [0xa000_0303, 0xb000_0404] {
        let expected_snapshot = baseline.snapshot.for_scene_entity(viewer);
        let expected_payload = encoder.full(&expected_snapshot).unwrap();
        assert_ne!(baseline.payload.as_bytes(), expected_payload.as_bytes());
        let expected = BodyStream::new(viewer)
            .full(&expected_payload, expected_snapshot)
            .unwrap();
        let mut delivery = WorldDelivery::new(OWNER);
        delivery.started = Some(FIRST_TICK);
        delivery.created.insert(viewer);
        let view = MineView {
            actor: source,
            generation: bevy_ecs::entity::Entity::from_raw(1),
            wire: viewer,
            create_sent: true,
            records_in_flight: 0,
            owner_view: false,
            terminal_pending: false,
            terminal_acked: false,
            terminal_submitted_at: None,
            terminal_noack_at: 0,
            notice_position_bits: [0; 3],
            notice_team: 0,
            notice_definition: 0,
        };
        delivery.mine_seen.insert(source, view);
        delivery
            .present_mine_baseline(view, &baseline, &encoder)
            .unwrap();
        assert_eq!(delivery.queued.len(), 1);
        let sent = Arc::clone(&delivery.queued[0]);
        assert_eq!(sent.update, expected.update);
        delivery.sent(&[0]);
        delivery.acknowledge(outcome(Arc::clone(&sent), false), Duration::ZERO);
        assert_eq!(delivery.queued.len(), 1);
        assert_eq!(delivery.queued[0].update, expected.update);
        assert!(Arc::ptr_eq(&sent, &delivery.queued[0]));
    }
}

#[test]
fn retired_mine_create_ack_must_not_acknowledge_a_reused_wire() {
    let server = 0xc018_0001;
    let viewer = 0xa000_0303;
    let mut delivery = WorldDelivery::new(OWNER);
    delivery.started = Some(FIRST_TICK);
    let old = MineView {
        actor: server,
        generation: bevy_ecs::entity::Entity::from_raw(1),
        wire: viewer,
        create_sent: true,
        records_in_flight: 0,
        owner_view: false,
        terminal_pending: false,
        terminal_acked: false,
        terminal_submitted_at: None,
        terminal_noack_at: 0,
        notice_position_bits: [0; 3],
        notice_team: 0,
        notice_definition: 0,
    };
    let new = MineView {
        generation: bevy_ecs::entity::Entity::from_raw(2),
        ..old
    };
    delivery.mine_seen.insert(server, old);
    let old_create = Arc::new(Record {
        update: EntityUpdate {
            entity: viewer,
            operation: Some(Operation::Create(Box::new(Create::new(1, vec![])))),
            ..Default::default()
        },
        delivery: Delivery::MineActor {
            view: old,
            destroy: false,
        },
    });
    delivery.mine_seen.remove(&server);
    delivery.created.remove(&viewer);
    delivery.mine_seen.insert(server, new);
    delivery.acknowledge(outcome(old_create, true), Duration::ZERO);
    assert!(
        !delivery.created.contains(&viewer),
        "an old create ACK cannot make a replacement generation ready"
    );
}

#[test]
fn mine_delivery_waits_for_retired_wire_destroy_and_retries_it() {
    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    let mut delivery = WorldDelivery::new(OWNER);
    delivery.started = Some(FIRST_TICK);
    delivery.created.insert(OWNER);
    delivery.set_controller_data(100);
    let viewer = 0xb000_0404;
    simulation.fixture_deploy_mine(id, [0.0; 3], 100);
    let first = simulation.live_mines()[0].entity;
    delivery.mine_observer_handoffs.insert(first, (1, viewer));
    delivery.sync_mines(&mut simulation).unwrap();
    let create = delivery.ready()[0].tracked();
    assert!(matches!(
        create.update.operation,
        Some(Operation::Create(_))
    ));
    delivery.sent(&[0]);

    simulation.fixture_deploy_mine(id, [1.0, 0.0, 0.0], 101);
    let second = simulation.live_mines()[0].entity;
    delivery.mine_observer_handoffs.insert(second, (2, viewer));
    delivery.sync_mines(&mut simulation).unwrap();
    assert!(!delivery.mine_seen.contains_key(&second));
    assert!(
        delivery.ready().is_empty(),
        "destroy waits for the submitted create's delivery result: {:?}",
        delivery
            .ready()
            .iter()
            .map(|item| {
                let record = item.tracked();
                let comps = match &record.update.operation {
                    Some(Operation::Update(components)) => components
                        .iter()
                        .map(|component| component.index)
                        .collect::<Vec<_>>(),
                    Some(Operation::Create(create)) => create
                        .components
                        .iter()
                        .map(|component| component.index)
                        .collect(),
                    _ => Vec::new(),
                };
                let ops = match &record.update.operation {
                    Some(Operation::Update(_)) => "update",
                    Some(Operation::Create(_)) => "create",
                    Some(Operation::Destroy) => "destroy",
                    Some(_) => "other",
                    None => "none",
                };
                (
                    record.update.entity,
                    ops,
                    comps,
                    record.update.chunk.is_some(),
                )
            })
            .collect::<Vec<_>>()
    );
    delivery.acknowledge(outcome(Arc::clone(&create), true), Duration::ZERO);
    assert!(!delivery.created.contains(&viewer));
    let destroy = delivery.ready()[0].tracked();
    assert!(matches!(destroy.update.operation, Some(Operation::Destroy)));
    delivery.sent(&[0]);
    delivery.sync_mines(&mut simulation).unwrap();
    assert!(!delivery.mine_seen.contains_key(&second));
    delivery.acknowledge(outcome(Arc::clone(&destroy), false), Duration::ZERO);
    let retry = delivery.ready()[0].tracked();
    assert!(Arc::ptr_eq(&destroy, &retry));
    delivery.sent(&[0]);
    delivery.acknowledge(outcome(retry, true), Duration::ZERO);
    delivery.sync_mines(&mut simulation).unwrap();
    let replacement = delivery.ready()[0].tracked();
    assert!(matches!(
        replacement.update.operation,
        Some(Operation::Create(_))
    ));
    assert_eq!(replacement.update.entity, viewer);
    delivery.sent(&[0]);
    delivery.acknowledge(outcome(replacement, true), Duration::ZERO);
    assert!(delivery.created.contains(&viewer));
    delivery.acknowledge(outcome(destroy, true), Duration::ZERO);
    assert!(delivery.created.contains(&viewer));
}

#[test]
fn unsent_mine_retirement_does_not_require_destroy() {
    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    let mut delivery = WorldDelivery::new(OWNER);
    delivery.started = Some(FIRST_TICK);
    delivery.created.insert(OWNER);
    delivery.set_controller_data(100);
    simulation.fixture_deploy_mine(id, [0.0; 3], 100);
    delivery.sync_mines(&mut simulation).unwrap();
    simulation.fixture_deploy_mine(id, [1.0, 0.0, 0.0], 101);
    delivery.sync_mines(&mut simulation).unwrap();
    assert!(delivery.mine_retiring.is_empty());
    assert_eq!(
        delivery
            .ready()
            .iter()
            .filter(|item| matches!(item.record.update.operation, Some(Operation::Create(_))))
            .count(),
        1
    );
    assert!(
        !delivery
            .ready()
            .iter()
            .any(|item| matches!(item.record.update.operation, Some(Operation::Destroy)))
    );
}

/// The behaviour contract for terminal-event delivery
/// (`fixtures/behavior/deployable-terminal-v1.json`), driven case by case
/// through the same delivery primitives the room uses. Synthetic (no pack
/// required): a baseline-bearing actor, one terminal record, and the fixture
/// selects view kind, loss pattern, and the expected record order.
#[test]
fn deployable_terminal_contract_fixture_drives_the_delivery_matrix() {
    use serde_json::Value;

    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/deployable-terminal-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["version"].as_u64(), Some(6));
    assert_eq!(
        fixture["visual_states"]["deployment_latch"]["variable"].as_u64(),
        Some(1859),
        "the contract names the deployment latch the terminal copy clears"
    );
    assert_eq!(fixture["end_variables"]["destroyed"].as_u64(), Some(478));
    assert_eq!(fixture["end_variables"]["triggered"].as_u64(), Some(2016));
    let display_ms = fixture["terminal_display_ms"].as_u64().unwrap();
    let noack_ms = fixture["terminal_noack_ms"].as_u64().unwrap();
    let frame_ms = fixture["frame_ms"].as_u64().unwrap();
    assert_eq!(
        frame_ms * 94,
        display_ms + 4,
        "the display hold ends one grid tick after 1500 ms"
    );
    assert!(
        noack_ms > display_ms,
        "the no-acknowledgement bound must outlast the display hold"
    );

    for case in fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let owner_view = case["owner_view"].as_bool().unwrap();
        let lost = case["ack"].as_str() == Some("lost");
        let end_variable = fixture["end_variables"]["destroyed"].as_u64().unwrap() as u32;
        let event = case["event"].as_str().unwrap_or("terminal");
        let mut pair = TerminalPair::open(owner_view);
        match event {
            "replacement" => {
                pair.replace();
                assert_eq!(
                    pair.chunks().len(),
                    pair.initial_chunks,
                    "{name}: a silent replacement delivers no projection"
                );
                assert!(
                    pair.destroyed_without_chunk(),
                    "{name}: the superseded wire is destroyed bare"
                );
            }
            "spawn" => {
                assert_eq!(pair.chunks().len(), 1, "{name}: one baseline chunk");
                assert!(
                    pair.baseline_unpatched(),
                    "{name}: the spawn projection carries no end flag"
                );
            }
            _ => {
                pair.kill();
                let span = pair.settle(lost, display_ms, noack_ms, end_variable);
                let expect = &case["expect"];
                if let Some(want) = expect.get("parked_owner_projection") {
                    assert_eq!(
                        pair.parked_callouts,
                        want["callouts"].as_u64().unwrap() as usize,
                        "{name}: the projected callout log matches the contract"
                    );
                    assert_eq!(
                        pair.parked_destroyed_flag,
                        want["end_flag"].as_bool().unwrap(),
                        "{name}: the end flag rides the parked projection only when the
                         graph declares it in sync_vars (synthetic: gated away)"
                    );
                    assert_eq!(
                        pair.parked_latch_cleared,
                        want["latch_cleared"].as_bool().unwrap(),
                        "{name}: clearing a latch the baseline never set is a documented
                         no-op (declared-latch clear: pack lanes)"
                    );
                }
                if let Some(want) = expect.get("terminal_to_destroy_ms").and_then(Value::as_u64) {
                    assert_eq!(
                        span,
                        Some(want),
                        "{name}: the measured terminal-to-destroy span matches the contract"
                    );
                }
                if expect
                    .get("withheld_below_display")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    assert!(
                        pair.withheld_passes > 0,
                        "{name}: the terminal is held at least one room frame below the display bound"
                    );
                }
                if expect.get("withheld_below_noack").and_then(Value::as_bool) == Some(true) {
                    assert!(
                        pair.withheld_passes > 0,
                        "{name}: an unacknowledged terminal withholds the Destroy below the no-ack bound"
                    );
                }
                if expect
                    .get("terminal_chunk_before_destroy")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    assert!(
                        pair.two_chunks_before_destroy(),
                        "{name}: baseline and terminal projections precede the Destroy"
                    );
                }
                if expect
                    .get("destroy_after_terminal")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    assert!(pair.destroyed(), "{name}: the Destroy follows the ack");
                }
                // The `lost` lane withholds the `Destroy` for the full bounded
                // window and releases it exactly at the deadline; the arrived
                // lane releases it right after the acknowledgement instead.
                assert!(
                    pair.destroyed(),
                    "{name}: the terminal event always retires the view"
                );
                let _ = display_ms;
                if expect
                    .get("terminal_chunk_and_destroy_same_pass")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    assert!(
                        pair.two_chunks_before_destroy() && pair.destroyed(),
                        "{name}: the observer gets the projection and the Destroy in one pass"
                    );
                }
            }
        }
    }
}

/// The notice host is resolved from unique catalog evidence: with exactly
/// one model-free, root-free scriptable pet declared, the acknowledged
/// owner terminal releases the model at once and moves the passive HUD
/// state to a distinct, owner-only helper that cleans up within the
/// window. With no candidate, or with an ambiguous pair of candidates,
/// the held presentation keeps its display window and no helper exists.
/// The no-acknowledgement bound is never shortened, observers never see
/// a helper, and a replacement spawns none.
#[test]
fn notice_host_resolution_takes_the_passive_state_without_weakening_retirement() {
    use crate::world::{ComponentValue, Operation};
    const HOST: u64 = 0x0400_0000_0000_03E2;
    const OTHER_HOST: u64 = 0x0400_0000_0000_04E2;

    let mut owner = TerminalPair::open_with_hosts(true, &[HOST]);
    owner.expect_release_ms = Some(16);
    owner.kill();
    let span = owner
        .settle(false, 1500, 3000, 478)
        .expect("owner lane measures the acknowledged span");
    assert_eq!(
        span, 16,
        "a uniquely resolved notice host retires the model on the first pass after \
         the acknowledgement, not after the display window"
    );
    let helpers: Vec<&EntityUpdate> = owner
        .records
        .iter()
        .filter(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == HOST)
        })
        .collect();
    assert_eq!(
        helpers.len(),
        1,
        "exactly one helper create rides the owner stream"
    );
    let helper = helpers[0].entity;
    assert_ne!(helper, owner.wire, "the helper is a distinct identity");
    if let Some(Operation::Create(create)) = &helpers[0].operation {
        assert_eq!(
            create.position, [0.0; 3],
            "the helper rides the deployed position"
        );
        assert!(
            create.movement.is_some(),
            "the helper is anchored like the actor"
        );
        assert!(
            create.skin.guid == 0 && !create.skin.golden,
            "a model-free helper gets no skin theme"
        );
        assert!(
            create.components.iter().any(|component| {
                component.index == 72
                    && matches!(component.fields.as_slice(),
                        [Some(ComponentValue::Entity(entity))] if *entity == OWNER)
            }),
            "the helper carries the controller link, owner view only"
        );
    }
    let helper_chunks = owner
        .records
        .iter()
        .filter(|update| update.entity == helper && update.chunk.is_some())
        .count();
    assert_eq!(
        helper_chunks, 1,
        "the passive terminal state is one full projection, never an action replay"
    );
    let chunk_index = owner
        .records
        .iter()
        .position(|update| update.entity == helper && update.chunk.is_some())
        .expect("the helper chunk rode the stream");
    owner.replace();
    assert!(
        owner
            .records
            .iter()
            .skip(chunk_index + 1)
            .all(|update| update.entity != helper),
        "the replacement has no terminal to acknowledge and adds no helper record"
    );
    owner.advance(16 + 1504, true);
    assert_eq!(
        owner
            .records
            .iter()
            .filter(|update| {
                update.entity == helper && matches!(update.operation, Some(Operation::Destroy))
            })
            .count(),
        1,
        "the helper retires once, after its chunk, within the bounded window"
    );
    assert!(
        owner.records.iter().position(|update| {
            update.entity == helper && matches!(update.operation, Some(Operation::Destroy))
        }) > Some(chunk_index),
        "the helper Destroy follows its projection"
    );
    assert!(
        owner.delivery.mine_notices.is_empty(),
        "the reserved wire releases on the acknowledged cleanup"
    );

    let mut observer = TerminalPair::open_with_hosts(false, &[HOST]);
    observer.kill();
    observer.settle(false, 0, 3000, 478);
    assert!(
        observer.destroyed(),
        "the observer retired in the submission pass exactly as before; the \
         settle helper asserts its projection preceded the Destroy"
    );
    assert!(
        !observer
            .records
            .iter()
            .any(|update| matches!(&update.operation,
                Some(Operation::Create(create)) if create.definition == HOST)),
        "the helper is owner-only"
    );

    let mut lost = TerminalPair::open_with_hosts(true, &[HOST]);
    lost.kill();
    let span = lost
        .settle(true, 1500, 3000, 478)
        .expect("owner lane measures the no-acknowledgement span");
    assert_eq!(
        span, 3008,
        "the diagnostic never shortens the no-acknowledgement bound"
    );
    assert!(
        lost.records.iter().any(|update| matches!(&update.operation,
                Some(Operation::Create(create)) if create.definition == HOST)),
        "the expired terminal still owes the passive state to the helper"
    );
    lost.advance(3008 + 16 + 1504, true);
    assert!(
        lost.delivery.mine_notices.is_empty(),
        "the lost variant also cleans up"
    );

    let mut missing = TerminalPair::open(true);
    missing.kill();
    let span = missing
        .settle(false, 1500, 3000, 478)
        .expect("owner lane with no candidate measures its span");
    assert_eq!(
        span, 1504,
        "without a catalog candidate the held presentation keeps its display window"
    );
    assert!(
        !missing
            .records
            .iter()
            .any(|update| matches!(&update.operation,
                Some(Operation::Create(create)) if create.definition == HOST)),
        "no helper without a unique catalog candidate"
    );

    let mut ambiguous = TerminalPair::open_with_hosts(true, &[HOST, OTHER_HOST]);
    ambiguous.kill();
    let span = ambiguous
        .settle(false, 1500, 3000, 478)
        .expect("owner lane with an ambiguous catalog measures its span");
    assert_eq!(
        span, 1504,
        "two candidate definitions fall back to the held presentation"
    );
    assert!(
        !ambiguous
            .records
            .iter()
            .any(|update| matches!(&update.operation,
                Some(Operation::Create(create))
                    if create.definition == HOST || create.definition == OTHER_HOST)),
        "an ambiguous catalog spawns no helper"
    );
}

/// Overlapping retired actors cannot overwrite or orphan a live helper:
/// each concurrent notice owns its wire until its own acknowledged cleanup,
/// a stale retry for an already cleared helper changes nothing, a lost
/// `Destroy` is forced out by that notice's own timeout without touching
/// the others, and when every slot is taken the retirement falls back to
/// the held display window. Selection itself is independent of which
/// definition was deployed.
#[test]
fn overlapping_mine_notices_are_bounded_and_independent() {
    use crate::game_replication::delivery::MINE_NOTICE_MAX_CONCURRENT;
    use crate::world::Operation;
    const HOST: u64 = 0x0400_0000_0000_03E2;

    let mut pair = TerminalPair::open_with_hosts(true, &[HOST]);
    // Selection does not depend on the deployed definition identity.
    let graphs = pair
        .simulation
        .script_graphs_and_codecs()
        .expect("catalog")
        .0
        .clone();
    assert_eq!(graphs.notice_host_definition(0), Some(HOST));
    assert_eq!(
        graphs.notice_host_definition(HOST),
        None,
        "the deployed definition itself is never its own notice host"
    );

    let first = pair.actor;
    pair.kill();
    pair.delivery.sync_mines(&mut pair.simulation).unwrap();
    pair.collect(true); // first terminal acknowledged
    pair.base_ms = pair
        .delivery
        .mine_retiring
        .get(&pair.wire)
        .and_then(|view| view.terminal_submitted_at)
        .expect("the terminal rode the submission pass");
    pair.advance(16, true); // release: model Destroy + first helper
    assert_eq!(pair.delivery.mine_notices.len(), 1);
    let helper_one = pair.delivery.mine_notices[0].wire;

    let second = pair.deploy_second(0xa000_0404);
    pair.kill_mine(second);
    pair.delivery.sync_mines(&mut pair.simulation).unwrap();
    pair.collect(true);
    pair.base_ms = pair
        .delivery
        .mine_retiring
        .get(&0xa000_0404)
        .and_then(|view| view.terminal_submitted_at)
        .expect("the second terminal rode the submission pass");
    pair.advance(16, true); // second release while the first is live
    assert_eq!(
        pair.delivery.mine_notices.len(),
        2,
        "the second notice cannot overwrite the live first helper"
    );
    let helper_two = pair.delivery.mine_notices[1].wire;
    assert_eq!(pair.delivery.mine_notices[0].wire, helper_one);
    assert_ne!(helper_two, helper_one);

    // Both release windows expire: the two Destroys queue on their own
    // clocks and nothing clears while no acknowledgement arrives.
    pair.advance(1504 + 16 + 16, false);
    assert_eq!(pair.delivery.mine_notices.len(), 2);
    assert!(
        pair.destroyed_seen_for(helper_one) && pair.destroyed_seen_for(helper_two),
        "both helpers had their Destroy queued"
    );

    // An acknowledged Destroy clears exactly that helper; the live other
    // notice is untouched.
    pair.delivery.clear_mine_notice(helper_one);
    assert_eq!(pair.delivery.mine_notices.len(), 1);
    assert_eq!(
        pair.delivery.mine_notices[0].wire, helper_two,
        "clearing one notice leaves the other intact"
    );

    // The second helper's Destroy is never acknowledged: its own cap must
    // clear it; a stale ack afterwards matches nothing.
    pair.advance(4512 + 3008 + 64, false);
    assert!(
        pair.delivery
            .mine_notices
            .iter()
            .all(|n| n.wire != helper_two),
        "the capped notice clears on its own timeout"
    );
    pair.delivery.clear_mine_notice(helper_two); // stale retry: no-op
    assert!(pair.delivery.mine_notices.is_empty());

    // Over-cap fallback: fill the concurrent budget with notices that never
    // expire, and verify the next retirement keeps its held presentation
    // instead of overwriting or orphaning a live helper.
    let slots = MINE_NOTICE_MAX_CONCURRENT - pair.delivery.mine_notices.len();
    for index in 0..slots {
        let offset = u32::try_from(index).unwrap_or(0);
        pair.delivery
            .mine_notices
            .push(crate::game_replication::MineNotice {
                wire: 0xd100_0f00 + offset,
                create_sent: true,
                records_in_flight: 1,
                release_at: u64::MAX,
                destroy_pushed: false,
                destroy_sent: false,
            });
    }
    let creates_before = pair
        .records
        .iter()
        .filter(|update| matches!(&update.operation, Some(Operation::Create(_))))
        .count();
    let third = pair.deploy_second(0xa000_0505);
    pair.kill_mine(third);
    pair.delivery.sync_mines(&mut pair.simulation).unwrap();
    pair.collect(true); // terminal acknowledged
    pair.advance(16, true);
    assert!(
        !pair.destroyed_seen_for(0xa000_0505),
        "a full notice budget does not early-release the actor"
    );
    pair.base_ms = pair
        .delivery
        .mine_retiring
        .get(&0xa000_0505)
        .and_then(|view| view.terminal_submitted_at)
        .expect("the third terminal rode the submission pass");
    pair.advance(1504 + 32, true);
    assert!(
        pair.destroyed_seen_for(0xa000_0505),
        "the held presentation keeps the display window and still retires"
    );
    let creates_after = pair
        .records
        .iter()
        .filter(|update| matches!(&update.operation, Some(Operation::Create(_))))
        .count();
    assert_eq!(
        creates_after, creates_before,
        "the fallback presents no helper"
    );
    assert_eq!(pair.delivery.mine_notices.len(), MINE_NOTICE_MAX_CONCURRENT);

    // Validation happens before enqueue: a publish with no encoder and a
    // full budget changes nothing.
    let queued_before = pair.records.len();
    let bogus = crate::script_snapshot_wire::ProjectedSnapshot::scene(
        first.entity,
        crate::script_wire::Variables::from([(41, crate::script_wire::Value::Entity(1))]),
    );
    assert!(
        !pair
            .delivery
            .publish_mine_notice(HOST, [0.0; 3], 0, &bogus, None, 0)
            .unwrap(),
        "a refused publish reports itself"
    );
    assert_eq!(
        pair.records.len(),
        queued_before,
        "a refused publish enqueues nothing"
    );
}

/// A seen-and-shown actor destroyed by hostile damage: exactly one terminal
/// record, and on the owner stream the terminal projection goes out **before**
/// the `Destroy`, resends on loss, and the `Destroy` follows its
/// acknowledgement.
#[test]
fn hostile_damage_destroys_the_mine_once_and_terminal_awaits_ack() {
    use crate::script_snapshot_wire::StaticSceneBaseline;
    use crate::script_wire::{Value as ScriptValue, Variables};

    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    simulation.fixture_deploy_mine(id, [0.0; 3], 100);
    let actor = simulation.live_mines()[0];
    let graphs =
        GraphStore::from_json(br#"{"version":1,"bodies":{},"missing":[],"graphs":[]}"#).unwrap();
    let codecs = CodecTable::from_json(r#"{"classes":{}}"#).unwrap();
    simulation.config_mut().script_graphs = Some((std::sync::Arc::new(graphs), 0));
    simulation.set_script_codecs(std::sync::Arc::new(codecs));
    let (graphs, codecs) = simulation.script_graphs_and_codecs_owned().unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let wire = 0xa000_0303;
    let snapshot = ProjectedSnapshot::scene(
        actor.entity,
        Variables::from([(41, ScriptValue::Entity(1))]),
    );
    let baseline = StaticSceneBaseline {
        payload: encoder.full(&snapshot).unwrap(),
        snapshot,
    };
    let mut delivery = WorldDelivery::new(OWNER);
    delivery.started = Some(FIRST_TICK);
    delivery.created.insert(OWNER);
    delivery.set_controller_data(100);
    delivery.created.insert(wire);
    let view = MineView {
        actor: actor.entity,
        generation: actor.generation,
        wire,
        create_sent: true,
        records_in_flight: 0,
        owner_view: true,
        terminal_pending: false,
        terminal_acked: false,
        terminal_submitted_at: None,
        terminal_noack_at: 0,
        notice_position_bits: [0; 3],
        notice_team: 0,
        notice_definition: 0,
    };
    delivery.mine_seen.insert(actor.entity, view);
    show_fixture_mine(&mut simulation, actor.entity, baseline.clone());
    delivery
        .present_mine_baseline(view, &baseline, &encoder)
        .unwrap();
    let shown = delivery.ready()[0].tracked();
    delivery.sent(&[0]);
    delivery.acknowledge(outcome(shown, true), Duration::ZERO);

    // Hostile direct fire through the shared damage channel destroys the
    // fixture actor (authored pool 1): one record, kind Destroyed.
    let dealt = simulation.damage_barrier_or_deployable(
        actor.entity,
        false,
        50.0,
        0xa000_0201,
        120,
        Duration::ZERO,
    );
    assert_eq!(dealt, 1.0, "the authored pool caps the applied damage at 1");
    assert!(simulation.live_mines().is_empty(), "the actor retired");
    // Production stage order: the hitscan (input) stage of tick 120 records
    // the outcome and the mine step of that same tick follows it ? the step
    // must keep the current tick's record for this tick's delivery pass.
    use crate::{mover_settings::MoverCatalog, scene_assets::BotQueries};
    let ground = fixture_ground();
    let movers = MoverCatalog::default();
    let queries = BotQueries::new(false, &movers, &ground, None);
    simulation
        .step_mines(120, Duration::ZERO, &queries)
        .unwrap();
    let terminal_outcome = simulation
        .mine_outcome(actor.entity, actor.generation)
        .expect("the retirement recorded one terminal outcome");
    assert_eq!(
        terminal_outcome.end.variable, 478,
        "the destroyed end is the authored presenter variable"
    );
    assert_eq!(
        terminal_outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );
    assert_eq!(terminal_outcome.actor, actor.entity);
    assert_eq!(terminal_outcome.generation, actor.generation);

    delivery.sync_mines(&mut simulation).unwrap();
    let mut records: Vec<_> = delivery
        .ready()
        .into_iter()
        .map(|item| item.tracked())
        .collect();
    let chunk_at = records
        .iter()
        .position(|record| record.update.chunk.is_some())
        .expect("the terminal projection goes out on the owner stream");
    assert_eq!(
        records.len(),
        1,
        "the terminal projection is the only record a retired actor ships: the '
         phase-23 retraction dropped the zeroed vitals copy, the destroyed flag '
         rides the projection and the authored callouts ride its delta"
    );
    let terminal = records.swap_remove(chunk_at);
    assert!(
        !delivery
            .ready()
            .iter()
            .any(|item| matches!(item.record.update.operation, Some(Operation::Destroy))),
        "the Destroy waits for the terminal projection's acknowledgement"
    );
    delivery.sent(&[0]);
    // Loss first: the chunk must be resendable while the actor retires.
    delivery.acknowledge(outcome(Arc::clone(&terminal), false), Duration::ZERO);
    delivery.sync_mines(&mut simulation).unwrap();
    let retry = delivery
        .ready()
        .into_iter()
        .map(|item| item.tracked())
        .find(|record| Arc::ptr_eq(record, &terminal))
        .expect("the lost terminal chunk resends while retiring");
    delivery.sent(&[0]);
    delivery.acknowledge(outcome(retry, true), Duration::ZERO);
    // The acknowledged projection still holds the `Destroy` for the contract
    // display window: one room frame below the bound the release pass must
    // not have run. The room clock is 120?16 ms (the step above).
    crate::game_combat::mine_room::fixture_clock(&mut simulation.world, 120 * 16 + 1488);
    delivery.sync_mines(&mut simulation).unwrap();
    assert!(
        !delivery
            .ready()
            .iter()
            .any(|item| matches!(item.record.update.operation, Some(Operation::Destroy))),
        "the Destroy is withheld inside the display window"
    );
    // On the first room-frame tick at or past 1500 ms the release pass runs.
    crate::game_combat::mine_room::fixture_clock(&mut simulation.world, 120 * 16 + 1504);
    delivery.sync_mines(&mut simulation).unwrap();
    let destroy = delivery
        .ready()
        .into_iter()
        .map(|item| item.tracked())
        .find(|record| matches!(record.update.operation, Some(Operation::Destroy)))
        .expect("the acknowledged terminal releases the Destroy at the display bound");
    assert_eq!(destroy.update.entity, wire);
    delivery.sent(&[0]);
    delivery.acknowledge(outcome(destroy, true), Duration::ZERO);
    assert!(
        delivery.mine_retiring.is_empty(),
        "the acknowledged Destroy releases the retiring view"
    );
}

/// Friendly and own sources never touch the pool: allied direct fire is
/// neither admitted by the probe nor by the damage gate, the owner never
/// damages its own mine even under FFA, and an enemy admits under FFA.
#[test]
fn allied_and_own_sources_never_touch_the_mine_pool() {
    use crate::game_combat::mine_room;

    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    simulation.fixture_deploy_mine(id, [0.0; 3], 100);
    let actor = simulation.live_mines()[0];
    let world = &simulation.world;
    let armed = 120;
    // Body wire `id.entity` is the owner (team 0); the ally is team 0.
    assert!(
        !mine_room::hostile_admission(world, actor.entity, id.entity, Some(0), false, armed),
        "the owner is never hostile to its own mine"
    );
    assert!(
        !mine_room::hostile_admission(world, actor.entity, 0xa000_0303, Some(0), false, armed),
        "an allied source is not admitted"
    );
    assert!(
        !mine_room::hostile_admission(world, actor.entity, id.entity, Some(1), true, armed),
        "FFA still excludes the owner itself"
    );
    assert!(
        mine_room::hostile_admission(world, actor.entity, 0xa000_0303, Some(0), true, armed),
        "FFA admits every other team"
    );
    assert!(
        mine_room::hostile_admission(world, actor.entity, 0xa000_0303, Some(1), false, armed),
        "ordinary enemies are admitted"
    );
    assert!(
        !mine_room::hostile_admission(world, actor.entity, 0xa000_0303, Some(1), false, 50),
        "the authored arming window gates the pool"
    );
    let before = simulation.live_mines().len();
    let ally = avatar(2, 2);
    simulation
        .spawn_player_body(PlayerBodyState::new(
            ally,
            OWNER + 7,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    for (source, note) in [
        (id.entity, "the owner"),
        (ally.entity, "a same-team ally"),
        (id.entity, "the owner under FFA"),
    ] {
        let ffa = note.contains("FFA");
        simulation.config_mut().free_for_all = ffa;
        assert_eq!(
            simulation.damage_barrier_or_deployable(
                actor.entity,
                false,
                50.0,
                source,
                armed,
                Duration::ZERO
            ),
            0.0,
            "{note}: friendly and own fire deals no damage (ffa {ffa})"
        );
    }
    simulation.config_mut().free_for_all = false;
    assert_eq!(simulation.live_mines().len(), before);
    assert!(
        simulation
            .mine_outcome(actor.entity, actor.generation)
            .is_none(),
        "rejected damage records no terminal outcome"
    );
}

/// Records older than the running tick are bounded out: a mine destroyed in
/// one tick that no delivery pass could consume (the viewer never saw it,
/// say) leaves no outcome for a later tick to deliver, and a reused wire
/// cannot inherit it.
#[test]
fn stale_mine_outcomes_are_bounded_by_their_tick() {
    let id = avatar(1, 1);
    let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
    simulation
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            1,
            empty_mover(),
            None,
            100,
            None,
        ))
        .unwrap();
    simulation.fixture_deploy_mine(id, [0.0; 3], 100);
    let actor = simulation.live_mines()[0];
    simulation.damage_barrier_or_deployable(
        actor.entity,
        false,
        50.0,
        0xa000_0201,
        120,
        Duration::ZERO,
    );
    assert!(
        simulation
            .mine_outcome(actor.entity, actor.generation)
            .is_some(),
        "the record is visible in the tick that produced it"
    );
    use crate::{mover_settings::MoverCatalog, scene_assets::BotQueries};
    let ground = fixture_ground();
    let movers = MoverCatalog::default();
    let queries = BotQueries::new(false, &movers, &ground, None);
    simulation
        .step_mines(121, Duration::ZERO, &queries)
        .unwrap();
    assert!(
        simulation
            .mine_outcome(actor.entity, actor.generation)
            .is_none(),
        "the next mine step bounds the queue"
    );
}
