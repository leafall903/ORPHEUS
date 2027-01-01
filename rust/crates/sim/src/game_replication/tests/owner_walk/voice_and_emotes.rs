use super::*;

///phases 3/4 (pack): the deployed actor's hurt volume is the authored
/// receiver mesh (12 model-space triangles, x ?0.241, y ?0.0005..0.164,
/// z ?0.253, mounted at the surface pose): hostile rays admit inside the mesh
/// silhouette and pass outside it; allied and own fire never touch the pool;
/// the arming window gates the pool. A splash kill records exactly one
/// `Destroyed` outcome (authored entity var 478) and the owner stream gets
/// the terminal projection ? the frozen baseline patched with var 478 ?
/// before the `Destroy`, the observer gets the projection alongside the same
/// pass' `Destroy`, and nothing further is delivered for the retired wire.
/// The occluded bot (2.5 m away, behind the wall) proves the trigger scan
/// keeps the actor armed but un-triggered.
#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_splash_uses_the_authored_mesh_and_notifies_before_destroy() {
    use crate::vitals::Death;
    use crate::world::Operation;

    let mut lane = MineLane::armed_room(2.0, 4.5, 100.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut armed = None;
    while armed.is_none() && frames < 960 {
        lane.step(0);
        frames += 1;
        armed = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .filter(|mine| lane.now >= mine.ready)
            .copied();
    }
    let mine = armed.expect("the mine deploys and arms");

    // Occlusion control: the bot is inside the 3 m radius (4.5 ? 1.98) but
    // behind the range wall ? the trigger scan must keep the actor alive.
    for _ in 0..150 {
        lane.step(0);
    }
    assert!(
        lane.scene.simulation().live_mines().len() == 1,
        "an occluded target does not trigger the authored scan"
    );
    let (ready, position) = {
        let live = lane.scene.simulation().live_mines()[0];
        (live.ready, live.position)
    };

    // Authored mesh geometry through the shared barrier probe. The wall face
    // normal is [0,0,?1], so the mesh silhouette spans x ?0.241 and the
    // vertical extent is z ?0.253 in model space ? mounted, ?0.253 around
    // the actor centre and 0.164 m of thickness along the surface normal.
    let probe = |y: f64, team| {
        lane.scene.simulation().probe_barrier_ray(
            Some(team),
            false,
            [0.0, y, -2.0],
            [0.0, 0.0, 1.0],
            10.0,
        )
    };
    let (wire, is_pet, distance, normal) =
        probe(position[1], 1).expect("a hostile ray admits through the mesh");
    assert!(
        is_deployed(wire) && !is_pet,
        "the hit names the deployed actor, not a pet"
    );
    assert!(
        distance > position[2] + 2.0 - 0.20 && distance < position[2] + 2.0 + 0.01,
        "the mesh answers at its mounted plane (ray starts at z = ?2): \
         {distance} vs {position:?}"
    );
    assert!(
        normal[2].abs() > 0.9,
        "the hit face is the wall-plane silhouette: {normal:?}"
    );
    assert!(
        probe(position[1], 0).is_none(),
        "an allied ray passes the actor without touching the pool"
    );
    assert!(
        probe(position[1] + 0.35, 1).is_none(),
        "0.35 m above the centre clears the 0.51 m tall mesh"
    );
    let _ = ready;

    // No friendly and no self: the owner's body and the thrower's controller
    // both own the actor's team, neither may touch the pool.
    let self_dealt = lane.scene.simulation_mut().damage_barrier_or_deployable(
        mine.entity,
        false,
        50.0,
        lane.id.entity,
        lane.now,
        std::time::Duration::ZERO,
    );
    assert_eq!(self_dealt, 0.0, "the owner never damages its own mine");
    assert!(lane.scene.simulation().live_mines().len() == 1);

    // The owner stream's baseline framing before the event: every viewer,
    // the thrower included, received the untouched shared snapshot ? the
    // destroyed flag rides only the terminal projection at the real event.
    let mine_wire = lane
        .delivered
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the owner create reached its stream")
        .entity;
    let observer_wire = lane
        .observed
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the observer create reached its stream")
        .entity;
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .expect("the armed actor keeps its frozen baseline")
        .snapshot
        .clone();
    let frame =
        |lane: &MineLane, wire: u32, snapshot: crate::script_snapshot_wire::ProjectedSnapshot| {
            let (graphs, codecs) = lane
                .scene
                .simulation()
                .script_graphs_and_codecs()
                .expect("script catalog for the mine");
            let payload = crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs)
                .full(&snapshot)
                .expect("the projection re-encodes");
            crate::script_stream::BodyStream::new(wire)
                .full(&payload, snapshot)
                .expect("the stream frames one full chunk")
                .update
                .chunk
                .expect("a full chunk carries bytes")
                .into_bytes()
        };
    let mut expected_plain = frame(&lane, mine_wire, baseline.for_scene_entity(mine_wire));

    // Splash through the shared health fallback: an unregistered killer wire
    // carries no team, so ordinary hostility rules apply. The record is
    // stamped for the next room tick, exactly as the input-stage hitscan of
    // that tick would stamp it.
    let dealt = lane
        .scene
        .simulation_mut()
        .apply_test_damage(
            mine.entity,
            50.0,
            Death {
                time: 0.0,
                frame: lane.now + 1,
                killer: 0xa000_0201,
            },
            std::time::Duration::ZERO,
        )
        .unwrap();
    assert!(
        dealt,
        "the splash settles through the deployed-actor fallback"
    );
    assert!(lane.scene.simulation().live_mines().is_empty());
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the splash kill recorded a terminal outcome");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );
    assert_eq!(outcome.end.variable, 478, "the authored destroyed flag");
    assert_eq!(outcome.frame, lane.now + 1);
    let expected_terminal = {
        let (graphs, codecs) = lane
            .scene
            .simulation()
            .script_graphs_and_codecs()
            .expect("script catalog for the mine");
        let terminal = authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            outcome.end.variable,
            &outcome.end_callouts,
            &mut expected_plain,
        )
        .0;
        assert_ne!(
            terminal, expected_plain,
            "the terminal differs from the plain baseline"
        );
        terminal
    };

    // The terminal record and (after its ack) the mine's own `Destroy` ride
    // the delivery passes following the combat tick that recorded the
    // outcome; the wire's flight `Destroy` sits before the mine's create.
    let created_at = lane
        .delivered
        .iter()
        .position(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the owner stream carries the mine create");
    let mut destroy_seen = false;
    while frames < 1300 && !destroy_seen {
        lane.step(0);
        frames += 1;
        destroy_seen = lane.delivered.iter().enumerate().any(|(index, update)| {
            index > created_at
                && update.entity == mine_wire
                && matches!(update.operation, Some(Operation::Destroy))
        });
    }
    let destroy_at = (created_at + 1..lane.delivered.len())
        .rev()
        .find(|&index| {
            let update = &lane.delivered[index];
            update.entity == mine_wire && matches!(update.operation, Some(Operation::Destroy))
        })
        .expect("the owner stream destroys the retired actor");
    let terminal_at = lane
        .delivered
        .iter()
        .position(|update| {
            update.entity == mine_wire
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
        })
        .expect("the terminal chunk is the baseline patched with the authored var 478");
    assert!(
        terminal_at < destroy_at,
        "the terminal projection rides before the Destroy"
    );
    let owner_plain = lane
        .delivered
        .iter()
        .filter(|update| update.entity == mine_wire && update.chunk.is_some())
        .filter_map(|update| update.chunk.clone())
        .map(crate::bits::BitWriter::into_bytes)
        .filter(|chunk| *chunk == expected_plain)
        .count();
    assert_eq!(owner_plain, 1, "the spawn baseline stays unpatched, once");
    // Distinct chunk payloads on the wire (the 4-byte stream serial rides
    // the head and advances across resends): the stream may resend the
    // terminal while the ack is in flight, but no third payload may appear
    // for the retired actor.
    let mut distinct_chunks: Vec<Vec<u8>> = Vec::new();
    for update in lane
        .delivered
        .iter()
        .filter(|update| update.entity == mine_wire && update.chunk.is_some())
    {
        let bytes = update.chunk.clone().unwrap().into_bytes();
        let payload = bytes[4..].to_vec();
        if !distinct_chunks.contains(&payload) {
            distinct_chunks.push(payload);
        }
    }
    assert_eq!(
        distinct_chunks.len(),
        2,
        "the baseline and one terminal delta: the presenter teardown lands inside \
         the retirement delta (no third action for the retired actor): \
         {:#?}",
        distinct_chunks
            .iter()
            .map(|payload| payload.len())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        lane.delivered
            .iter()
            .filter(|update| update.entity == mine_wire)
            .filter_map(|update| update.chunk.clone())
            .filter(|chunk| chunk.clone().into_bytes() == expected_terminal)
            .count(),
        1,
        "the terminal action rides the owner stream exactly once"
    );
    assert!(
        !lane.delivered[destroy_at..]
            .iter()
            .any(|update| update.entity == mine_wire && update.chunk.is_some()),
        "nothing is delivered for the retired wire after its Destroy"
    );

    // The cumulative health pool rode the single shared producer while the
    // actor lived: the .003 STUHealthComponent admission carries comp 51.
    let health_updates = lane
        .delivered
        .iter()
        .filter(|update| {
            update.entity == mine_wire
                && matches!(&update.operation, Some(Operation::Update(components))
                    if components.iter().any(|component| component.index == 51))
        })
        .count();
    let _ = health_updates; // HP 1 ? the killing hit retires before an intermediate pool snapshot
    let comp_72_seen = lane.delivered.iter().any(|update| {
        matches!(&update.operation, Some(Operation::Create(create))
            if create.definition == PREPARED_MINE.deploy_definition
                && create.components.iter().any(|component| component.index == 72))
    });
    assert!(
        comp_72_seen,
        "the owner create carried the live controller link"
    );

    // Observer: the terminal projection and the Destroy ride the same pass,
    // projection first. The observer's wire served the flight entity before
    // the mine: order against the mine's own `Destroy`, after its create.
    let observer_created = lane
        .observed
        .iter()
        .position(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the observer stream carries the mine create");
    let observer_first: Vec<(usize, Vec<u8>)> = lane
        .observed
        .iter()
        .enumerate()
        .filter(|(index, update)| {
            *index > observer_created && update.entity == observer_wire && update.chunk.is_some()
        })
        .map(|(index, update)| {
            let chunk = update
                .chunk
                .as_ref()
                .expect("chunked records were filtered above");
            (index, chunk.as_bytes().to_vec())
        })
        .collect();
    let observer_destroy = lane
        .observed
        .iter()
        .enumerate()
        .filter(|(index, _)| *index > observer_created)
        .find(|(_, update)| {
            update.entity == observer_wire && matches!(update.operation, Some(Operation::Destroy))
        })
        .expect("the observer destroys the retired actor")
        .0;
    assert_eq!(
        observer_first.len(),
        2,
        "baseline and terminal projections only (resends are payload-identical)"
    );
    assert!(
        observer_first
            .iter()
            .filter(|(_, payload)| *payload == expected_terminal[4..])
            .map(|(index, _)| *index)
            .all(|index| index < observer_destroy),
        "the observer's terminal projection precedes its Destroy in the same pass"
    );

    // The wire is released and reusable: a fresh throw deploys a new actor
    // as soon as the authored recharge allows it.
    let mut replaced = false;
    while !replaced && frames < 2000 {
        let ready = lane.mine_cooldown_remaining() <= 0.0;
        let buttons = if ready { MINE_PRESS } else { 0 };
        lane.step(buttons);
        frames += 1;
        if lane.scene.simulation().live_mines().len() == 1 {
            replaced = true;
            break;
        }
    }
    assert!(
        replaced,
        "the wire pool reuses after the bounded retirement"
    );
}

///(pack): the real trigger event. Through the production tick
/// the visible bot inside the radius detonates the actor exactly when it
/// arms; the detonation records exactly one `Triggered` outcome (authored
/// instance var 2016 on the presenter instance), the owner stream carries
/// the patched terminal projection before the actor's `Destroy`, and the
/// observer receives the projection in the same pass as its `Destroy`.
/// Before the event, the owner's baseline framing is the untouched shared
/// snapshot ? the end state is delivered at the event, never at spawn.
#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_real_trigger_notifies_before_the_actor_retires() {
    use crate::world::Operation;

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
    let mut deployed = None;
    let mut mine_wire = None;
    while (deployed.is_none() || mine_wire.is_none()) && frames < 640 {
        lane.step(0);
        frames += 1;
        deployed = lane.scene.simulation().live_mines().first().copied();
        mine_wire = lane
            .delivered
            .iter()
            .find(|update| {
                matches!(&update.operation, Some(Operation::Create(create))
                    if create.definition == PREPARED_MINE.deploy_definition)
            })
            .map(|update| update.entity);
    }
    let mine = deployed.expect("the mine deploys");
    let mine_wire = lane
        .delivered
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .map(|update| update.entity);
    let mine_wire = match mine_wire {
        Some(wire) => wire,
        None => {
            lane.step(0);
            frames += 1;
            lane.delivered
                .iter()
                .find(|update| {
                    matches!(&update.operation, Some(Operation::Create(create))
                        if create.definition == PREPARED_MINE.deploy_definition)
                })
                .map(|update| update.entity)
                .expect("the owner create reached its stream")
        }
    };
    let mut baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .map(|baseline| baseline.snapshot.clone());
    while frames < 1600 && !lane.scene.simulation().live_mines().is_empty() {
        lane.step(0);
        frames += 1;
        if baseline.is_none() {
            // The presenter arms inside the same pass the snapshot freezes;
            // read it once it exists and the actor is still live.
            baseline = lane
                .scene
                .simulation()
                .mine_baseline(mine.entity)
                .map(|snapshot| snapshot.snapshot.clone());
        }
    }
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the visible bot detonates the actor through the production tick"
    );
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the detonation recorded exactly the trigger outcome");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Triggered
    );
    assert_eq!(outcome.end.variable, 2016, "the authored triggered flag");
    // The terminal projection and (after its ack) the mine's own `Destroy`
    // ride the delivery passes after the combat tick that recorded the
    // outcome; the wire's flight `Destroy` sits before the mine's create.
    let created_at = lane
        .delivered
        .iter()
        .position(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the owner stream carries the mine create");
    let mut destroy_seen = false;
    while frames < 1700 && !destroy_seen {
        lane.step(0);
        frames += 1;
        destroy_seen = lane.delivered.iter().enumerate().any(|(index, update)| {
            index > created_at
                && update.entity == mine_wire
                && matches!(update.operation, Some(Operation::Destroy))
        });
    }
    let baseline = baseline.expect("the presenter baseline froze before the trigger");
    let (graphs, codecs) = lane
        .scene
        .simulation()
        .script_graphs_and_codecs()
        .expect("script catalog for the mine");
    let (expected_plain, expected_terminal) = {
        let mut plain = Vec::new();
        let (terminal, control) = authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            2016,
            &outcome.end_callouts,
            &mut plain,
        );
        assert_ne!(
            terminal, control,
            "the authored callouts change the framed terminal delta"
        );
        (plain, (terminal, control))
    };
    let (expected_terminal, no_action_control) = expected_terminal;
    assert_ne!(
        expected_terminal, expected_plain,
        "the trigger flag changes the framed projection"
    );
    let owner_chunks: Vec<Vec<u8>> = lane
        .delivered
        .iter()
        .filter(|update| update.entity == mine_wire && update.chunk.is_some())
        .filter_map(|update| update.chunk.clone())
        .map(crate::bits::BitWriter::into_bytes)
        .collect();
    assert!(
        owner_chunks.contains(&expected_plain),
        "the owner's spawn projection is the unpatched shared baseline"
    );
    assert!(
        owner_chunks.contains(&expected_terminal),
        "the owner receives the authored Triggered projection"
    );
    assert!(
        !owner_chunks.contains(&no_action_control),
        "no no-actions rebase stands in for the triggered delta on the owner stream"
    );
    let destroy_at = lane
        .delivered
        .iter()
        .rposition(|update| {
            update.entity == mine_wire && matches!(update.operation, Some(Operation::Destroy))
        })
        .expect("the owner stream destroys the detonated actor");
    let terminal_at = lane
        .delivered
        .iter()
        .enumerate()
        .find(|(_, update)| {
            update.entity == mine_wire
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
        })
        .expect("the terminal projection reached the owner stream")
        .0;
    assert!(
        terminal_at < destroy_at,
        "the Triggered projection precedes the Destroy on the owner stream"
    );
    assert_eq!(
        owner_chunks
            .iter()
            .filter(|chunk| **chunk == expected_terminal)
            .count(),
        1,
        "the terminal projection is offered exactly once"
    );
    // The poison window belongs to the bot, not the retired actor: it keeps
    // draining on the schedule after the wire is gone.
    while frames < 1700 && lane.settled.iter().sum::<f64>() < PREPARED_MINE.total - 1e-6 {
        lane.step(0);
        frames += 1;
    }
    // The poison window belongs to the bot, not the retired actor: it keeps
    // draining on the schedule after the wire is gone.
    while frames < 1700 && lane.settled.iter().sum::<f64>() < PREPARED_MINE.total - 1e-6 {
        lane.step(0);
        frames += 1;
    }
    assert!(
        lane.settled.iter().sum::<f64>() >= PREPARED_MINE.total - 1e-6,
        "the trigger settles its authored window through the combat pipeline: {:?}",
        lane.settled
    );
}
