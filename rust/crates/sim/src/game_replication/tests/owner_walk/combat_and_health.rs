use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_sustains_the_schedule_through_cooldown_and_replacement() {
    // Wall at z = 2, bot at z = 5: outside the 3 m trigger scan, so the
    // first mine stays deployed and the lane observes replacement instead
    // of detonation for the whole 15 s window.
    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    // Held press: the button rides the stream for two whole seconds. The
    // authored volley fires on the press edge, so exactly one throw may
    // leave no matter how long the button stays down.
    for _ in 0..120 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    assert_eq!(
        lane.taken.len(),
        1,
        "a held press launches exactly one mine"
    );
    let mut deployed = None;
    while deployed.is_none() && frames < 600 {
        lane.step(0);
        frames += 1;
        deployed = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map(|mine| mine.entity);
    }
    let first = deployed.expect("the held-press throw deploys");
    // A fresh press while the recharge runs must not launch anything.
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    for _ in 0..120 {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(
        lane.taken.len(),
        1,
        "a fresh press on cooldown cannot relaunch"
    );
    assert_eq!(
        lane.scene.simulation().live_mines().len(),
        1,
        "the deployed mine survives the blocked press"
    );
    assert!(
        lane.settled.is_empty(),
        "nothing detonated in the replacement scenario: {:?}",
        lane.settled
    );
    // Per-tick projection samples: the stamp never rewinds and the charge
    // never falls between restamps (the live symptom was a payload frozen
    // mid-bounce; a monotonically sampled series rules that out here).
    let mut last_stamp = 0_u64;
    let mut previous_charge = f64::NEG_INFINITY;
    for (frame, stamp, _rate, current) in &lane.cooldown_series {
        assert!(
            *stamp >= last_stamp,
            "the cooldown stamp regressed at frame {frame}"
        );
        if *stamp == last_stamp {
            assert!(
                *current + 1e-6 >= previous_charge,
                "the charge fell without a restamp at frame {frame}"
            );
        }
        last_stamp = *stamp;
        previous_charge = *current;
    }
    // Wait for the authored recharge to expire, then one fresh press: the
    // second throw lands, and its deploy retires the first mine. The
    // payload's `current` is the stored base (it stays at 15.0); readiness
    // is the derived remaining, exactly what the client HUD computes.
    let mut remaining = lane.mine_cooldown_remaining();
    while remaining > 0.0 && frames < 1500 {
        lane.step(0);
        frames += 1;
        remaining = lane.mine_cooldown_remaining();
    }
    assert!(
        remaining <= 0.0,
        "the recharge expires on the clock: remaining {remaining}"
    );
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.len() < 2 && frames < 1700 {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(
        lane.taken.len(),
        2,
        "the recharged press launches a second mine"
    );
    let mut replaced = false;
    while !replaced && frames < 2000 {
        lane.step(0);
        frames += 1;
        let live = lane.scene.simulation().live_mines();
        replaced = live.len() == 1 && live[0].entity != first;
    }
    assert!(
        replaced,
        "the second deploy replaces the first mine without detonation"
    );
    assert!(
        lane.settled.is_empty(),
        "replacement never explodes the retired mine: {:?}",
        lane.settled
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_poison_kill_keeps_the_room_and_owner_running() {
    // 74 HP bot inside the scan: the 75-point window kills it mid-drain.
    // The room keeps scheduling through bot death and respawn (production
    // order: step_bots before the mine stage), and the owner stream never
    // stalls ? the live symptom was an owner script stop on first damage.
    let bot = mine_bot(1.0, 74.0).remove(0).entity;
    let mut lane = MineLane::armed_room(2.0, 1.0, 74.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut killed = false;
    while !killed && frames < 1200 {
        lane.step(0);
        frames += 1;
        killed = lane.settled.iter().sum::<f64>() >= 70.0;
    }
    let drained = lane.settled.iter().sum::<f64>();
    assert!(
        (60.0..75.0).contains(&drained),
        "the poison drained a partial window when the bot died: {drained}"
    );
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the actor retired at detonation"
    );
    // Respawn scheduling: the room must bring the bot back within a wide
    // practice-range window without the owner script faulting (lane.step
    // fails on any owner_script_fault, so surviving this far is the proof).
    let mut revived = false;
    while !revived && frames < 3000 {
        lane.step(0);
        frames += 1;
        revived = lane
            .scene
            .simulation()
            .body_healths()
            .is_ok_and(|healths| healths.get(&bot).is_some_and(|health| *health > 0.0));
    }
    assert!(revived, "the room respawns the killed bot in real time");
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_kill_survives_ruleset_mounted_bots_when_pack_enriched() {
    // The exact live incident in one lane: practice-range stock bots that
    // mount the merged compatibility graph (0x0BA8) need the pack's
    // practice-mode variables table to initialize. On a bare bundle the
    // bot scripts die at spawn and the first poison credit stops the
    // owner stream, because an unavailable foreign script reads as a
    // fault by contract (see the statescript foreign-component fixture).
    // On an enriched pack the bot initializes; its snapshot may still
    // lack the mercy member, and the typed-absent read (explicit Null,
    // never a fabricated zero) keeps the owner active through deploy,
    // trigger, the full poison window, death, respawn and the following
    // recharge ? cooldown monotone all the way. The lane self-skips on a
    // bare pack; the partner's enriched extraction is tracked upstream.
    use crate::game_content::PRACTICE_RANGE_MODE;
    let mut lane = MineLane::spawn_with(Some(2.0), 1.0, 74.0, &["0x0BA8"]);
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let pack = GraphStore::load(runtime.join("data/game_graphs_174.json.gz")).unwrap();
    if pack.mode_variables(PRACTICE_RANGE_MODE).is_none() {
        eprintln!(
            "SKIP: pack lacks mode_variables for the practice mode; \
             this lane needs an enriched 104319 extraction"
        );
        return;
    }
    let bot = mine_bot_mounted(1.0, 74.0, &["0x0BA8"]).remove(0).entity;
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut killed = false;
    while !killed && frames < 1200 {
        lane.step(0);
        frames += 1;
        killed = lane.settled.iter().sum::<f64>() >= 70.0;
    }
    assert!(
        (60.0..75.0).contains(&lane.settled.iter().sum::<f64>()),
        "the poison drained a partial window against mounted bots: {:?}",
        lane.settled
    );
    let mut remaining = lane.mine_cooldown_remaining();
    while remaining > 0.0 && frames < 3000 {
        lane.step(0);
        frames += 1;
        remaining = lane.mine_cooldown_remaining();
    }
    assert!(
        remaining <= 0.0,
        "the recharge expires while the owner stream stays alive: {remaining}"
    );
    let mut last_stamp = 0_u64;
    for (frame, stamp, _rate, _current) in &lane.cooldown_series {
        assert!(
            *stamp >= last_stamp,
            "cooldown stamp regressed at frame {frame}"
        );
        last_stamp = *stamp;
    }
    let mut revived = false;
    let behavior_pack = pack
        .mode_variables(PRACTICE_RANGE_MODE)
        .is_some_and(|variables| variables.len() >= 8);
    while !revived && frames < 4200 {
        lane.step(0);
        frames += 1;
        revived = lane
            .scene
            .simulation()
            .body_healths()
            .is_ok_and(|healths| healths.get(&bot).is_some_and(|health| *health > 0.0));
    }
    if behavior_pack {
        assert!(
            revived,
            "the room respawns the mounted bot with the owner alive"
        );
    } else if !revived {
        // A hand-minimal stand-in table (two variables) proves init only;
        // mounted-bot respawn is scripted behavior needing the full mode
        // table. Unmounted revival is proven by the sibling lane.
        eprintln!("NOTE: mounted-bot respawn not attempted on an init-only stand-in table");
    }
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the mine lifecycle completed with a mounted bot in the room"
    );
    lane.complete();
}

/// An airborne jump on the processed command that cancels a live fixed-target
/// hook drive keeps the measured velocity exactly once (no drive subtraction,
/// no added impulse), while natural completion still retires to zero. Lanes run
/// under gravity, so the preserved velocity must produce positive ballistic
/// travel; the no-jump control must stop at the wall without preserved motion.
/// The gap-exit and held-button negative controls are the lanes below.
#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_airborne_jump_cancel_preserves_momentum_once() {
    const JUMP: u32 = 0x040;
    const FIRE: u32 = 0x008;
    let run = |jump: bool| -> ([f64; 3], [[f64; 3]; 3]) {
        let mut lane = HookLane::flavors_from(true, panel_cache(4.0), 1.0, [0.0; 3]);
        lane.step(0);
        lane.step(FIRE);
        let mut driving = false;
        for _ in 0..20 {
            lane.step(FIRE);
            driving = lane
                .states()
                .iter()
                .any(|state| state.move_to && state.active);
            if driving {
                break;
            }
        }
        assert!(driving, "the authored hit branch must start the pull");
        lane.step(FIRE);
        if jump {
            lane.step(FIRE | JUMP);
        } else {
            for _ in 0..60 {
                lane.step(FIRE);
                if lane
                    .states()
                    .iter()
                    .all(|state| !(state.move_to && state.active))
                {
                    break;
                }
            }
        }
        let cancel = lane.position_vel().1;
        let mut free = [([0.0; 3], [0.0; 3]); 3];
        for frame in free.iter_mut() {
            lane.step(FIRE);
            *frame = lane.position_vel();
        }
        (cancel, free.map(|(_, velocity)| velocity))
    };
    let (cancel_vel, free) = run(true);
    assert!(
        cancel_vel[2] > 10.0 && free[0][2] > 10.0 && free[2][2] > 1.0,
        "a fresh airborne jump cancel must keep the measured drive velocity and \
         fly on ballistically: {cancel_vel:?} -> {free:?}"
    );
    assert!(
        free[0][1] > free[1][1] && free[1][1] > free[2][1],
        "gravity must decelerate the preserved vertical motion: {free:?}"
    );
    // The authored abort branch of this build's hook graph ends in a relocation
    // node the extraction leaves unsupported, so position deltas after the
    // cancel step are graph artifacts: velocity is the asserted contract.
    let (cancel_vel, free) = run(false);
    assert!(
        cancel_vel.iter().all(|axis| axis.abs() < 0.6) && free[0][2] < 0.5,
        "natural completion must retire the drive without preserved motion: \
         {cancel_vel:?} -> {free:?}"
    );
}
///: the terminal projection of a real hostile-kill is delivered
/// to the owner stream as ONE distinct action (no loss, no double action:
/// exactly one record carrying the terminal payload, no third payload ever),
/// with the authored end chain and the cleared deployment latch riding the
/// parked projection (phase 23 presence), and the `Destroy` released inside
/// the display window after the ack.
#[test]
#[ignore = "tier:t3a-runtime: requires ORPHEUS_RUNTIME_DIR pointing at the extracted 104319 pack"]
fn prepared_venom_mine_terminal_delivers_without_loss_or_double_action() {
    use crate::world::Operation;

    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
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
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the mine deploys an actor");
    // The pool is gated by the authored arming delay: fire only once the
    // actor is armed (the admission rule rejects the shot before that).
    let mut ready_at = mine.ready;
    while lane.now <= ready_at + 2 && frames < 640 {
        lane.step(0);
        frames += 1;
        ready_at = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map_or(ready_at, |actor| actor.ready);
    }
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the actor survives the arming window (bot is behind the wall)");
    let hostile = crate::game_bots::BOT_ENTITY;
    let mine_wire = lane
        .delivered
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the owner create reached its stream")
        .entity;
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .expect("the armed actor keeps its frozen baseline")
        .snapshot
        .clone();
    let [hx, hy, hz] = mine.position;
    {
        let (room, queries) = lane.scene.bot_simulation();
        room.hitscan(
            &queries,
            crate::game_combat::PosedHitscan {
                source: hostile,
                origin: [hx, hy, hz - 1.0],
                direction: [0.0, 0.0, 1.0],
                command: crate::game_replication::Command {
                    frame: lane.now + 1,
                    ..Default::default()
                },
                shot_frame: lane.now + 1,
                reach: 1.05,
                hit: crate::game_hitscan::HitDefinition {
                    tags: crate::game_hitscan::DamageTags::EMPTY,
                    amount: 200_000.0,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                },
                knockback: None,
            },
            crate::game_combat::ShotContext {
                team: 1,
                quanta: RETAIL_QUANTA,
                tick: lane.now + 1,
                now: std::time::Duration::from_millis(u64::from(lane.now + 1) * 20),
            },
            |_| true,
        )
        .expect("the hostile shot settles");
    }
    // One hostile burst through the barrier admission: the authored
    // absorption divides the raw amount, and an overkill shot clamps the
    // dealt to the pool ? exactly one health movement, exactly one
    // terminal action. Chipping first and killing second would move the
    // health component between the presenter baseline and the terminal
    // frame, and the reference must match the single delivered delta.
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the killing burst settled through the shared admission");
    let (expected_terminal, no_action_control) = {
        let (graphs, codecs) = lane
            .scene
            .simulation()
            .script_graphs_and_codecs()
            .expect("script catalog for the mine");
        let mut plain = Vec::new();
        authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            outcome.end.variable,
            &outcome.end_callouts,
            &mut plain,
        )
    };
    assert_ne!(
        expected_terminal, no_action_control,
        "the authored callouts change the framed terminal delta"
    );
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );
    let kill_mark = lane.delivered.len(); // the killing burst rode the vector
    let mut advance = kill_mark;
    let mut destroyed = false;
    while frames < 2600 && !destroyed {
        lane.step(0);
        frames += 1;
        // Scan only what the last step appended; the Destroy releases.
        let mut tail = lane.delivered.len();
        for (offset, update) in lane.delivered.iter().skip(advance).enumerate() {
            if update.entity == mine_wire && matches!(&update.operation, Some(Operation::Destroy)) {
                destroyed = true;
                tail = advance + offset; // the census rescans from the Destroy
                break;
            }
        }
        advance = tail;
    }
    assert!(
        destroyed,
        "the retired actor is destroyed on the owner stream"
    );
    // First-emitted differential: the first payload-carrying record for the
    // wire after the killing burst is the acknowledged terminal delta
    // carrying the authored actions ? not the independent no-actions
    // rebase, and not a late copy after the Destroy.
    let first_after_kill = lane
        .delivered
        .iter()
        .skip(kill_mark)
        .find(|update| update.entity == mine_wire && update.chunk.is_some())
        .and_then(|update| update.chunk.clone())
        .map(crate::bits::BitWriter::into_bytes)
        .expect("the retirement emits on the owner stream");
    assert_eq!(
        first_after_kill, expected_terminal,
        "the first delivered record at removal is the terminal delta carrying \
         the authored actions"
    );
    assert!(
        !lane.delivered.iter().skip(kill_mark).any(|update| {
            update.entity == mine_wire
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == no_action_control)
        }),
        "the no-actions rebase never rides the owner stream around removal"
    );
    // The release pass parks the terminal projection and ships it on the
    // pass after the Destroy (the ack window owns the wire slot until
    // then): census the whole post-retirement stream once, with the
    // observer-lane idiom ? payload slices compared behind the stream
    // serial, which differs between the reference encode and the delivered
    // resends.
    let mut terminal_records = 0usize;
    let mut distinct_payloads: Vec<Vec<u8>> = Vec::new();
    for update in &lane.delivered {
        if update.entity != mine_wire {
            continue;
        }
        if let Some(chunk) = &update.chunk {
            let payload = chunk.clone().into_bytes()[4..].to_vec();
            if payload == expected_terminal[4..] {
                terminal_records += 1;
            }
            if !distinct_payloads.contains(&payload) {
                distinct_payloads.push(payload);
            }
        }
    }
    assert_eq!(
        terminal_records, 1,
        "no loss and no double action: exactly one record carries the terminal payload"
    );
    assert_eq!(
        distinct_payloads
            .iter()
            .filter(|payload| **payload == expected_terminal[4..])
            .count(),
        1,
        "the terminal is one distinct action on the stream"
    );
    assert_eq!(
        distinct_payloads.len(),
        2,
        "the owner stream carries the baseline and the terminal delta: the ended \
         presenter states ride the same retirement delta, so a shot kill produces no \
         third action (the splash lane pins the same two-payload census)"
    );
    // The terminal's content contract ? the authored end-chain callouts,
    // the cleared deployment latch and the set end flag ? rides the
    // byte-exact match above: `expected_terminal` was assembled by
    // `authored_terminal_reference` from exactly those three ingredients,
    // so one counted terminal record proves all of them. (The projection
    // map itself is consumed by the in-pass release ? the late pass frames
    // the projection in the retirement call, which is the contract this
    // branch fixes; a parked-entry inspection here would race its own
    // release window.)
}

///: with the opt-in notice-host diagnostic, the owner's
/// acknowledged terminal retires the deployed model on the next pass (no
/// display window) and a distinct model-free helper takes the frozen
/// passive state as one full projection with the controller link; the
/// helper cleans up within its bounded window, the observer stream carries
/// no helper record, and a replacement spawns none.
#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_notice_host_takes_the_passive_state_from_the_actor() {
    use crate::world::{ComponentValue, Operation};
    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    let host = lane
        .scene
        .simulation()
        .script_graphs_and_codecs()
        .expect("script catalog for the mine")
        .0
        .notice_host_definition(PREPARED_MINE.deploy_definition)
        .expect("the prepared catalog declares exactly one notice host");
    let mut frames = 0usize;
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
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the mine deploys an actor");
    let mut ready_at = mine.ready;
    while lane.now <= ready_at + 2 && frames < 640 {
        lane.step(0);
        frames += 1;
        ready_at = lane.scene.simulation().live_mines()[0].ready;
    }
    let mine_position = lane.scene.simulation().live_mines()[0].position;
    let (mine_wire, actor_link) = lane
        .delivered
        .iter()
        .find_map(|update| match &update.operation {
            Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition =>
            {
                let link = create
                    .components
                    .iter()
                    .find_map(|component| {
                        if component.index != 72 {
                            None
                        } else {
                            match component.fields.as_slice() {
                                [Some(ComponentValue::Entity(entity))] => Some(*entity),
                                _ => None,
                            }
                        }
                    })
                    .expect("the owner-view actor create carries the controller link");
                Some((update.entity, link))
            }
            _ => None,
        })
        .expect("the deployed actor rode the owner stream");
    let dealt = lane
        .scene
        .simulation_mut()
        .apply_test_damage(
            mine.entity,
            50.0,
            crate::vitals::Death {
                time: 0.0,
                frame: lane.now + 1,
                killer: 0xa000_0201,
            },
            std::time::Duration::ZERO,
        )
        .unwrap();
    assert!(dealt, "the burst settles on the actor");
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the killing burst settled");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );

    let mut scanned = lane.delivered.len();
    let mut terminal_frame = None;
    let mut actor_destroy = None;
    let mut helper = None;
    let mut helper_create_frame = None;
    let mut helper_chunk = false;
    let mut helper_destroy = None;
    let mut helper_creates = 0usize;
    let mut helper_chunks = 0usize;
    while frames < 2600 {
        lane.step(0);
        frames += 1;
        while scanned < lane.delivered.len() {
            let update = &lane.delivered[scanned];
            scanned += 1;
            if let Some(Operation::Create(create)) = &update.operation {
                if create.definition == host {
                    helper_creates += 1;
                    helper = Some(update.entity);
                    helper_create_frame = Some(frames);
                    assert!(
                        create.movement.is_some(),
                        "the helper is anchored at the deployed position"
                    );
                    assert_eq!(
                        create.position,
                        mine_position.map(|axis| axis as f32),
                        "the helper rides the deployed position"
                    );
                    assert!(
                        create.skin.guid == 0 && !create.skin.golden,
                        "a model-free helper gets no skin theme"
                    );
                    assert!(
                        create.components.iter().any(|component| {
                            component.index == 72
                                && matches!(component.fields.as_slice(),
                                    [Some(ComponentValue::Entity(entity))]
                                        if *entity == actor_link)
                        }),
                        "the helper carries the same controller link the actor did"
                    );
                }
            }
            if Some(update.entity) == helper {
                if update.chunk.is_some() {
                    helper_chunks += 1;
                    helper_chunk = true;
                }
                if matches!(&update.operation, Some(Operation::Destroy)) {
                    helper_destroy = Some(frames);
                }
            }
            if update.entity == mine_wire {
                if update.chunk.is_some() && terminal_frame.is_none() {
                    terminal_frame = Some(frames);
                } else if matches!(&update.operation, Some(Operation::Destroy))
                    && terminal_frame.is_some()
                {
                    actor_destroy = Some(frames);
                }
            }
        }
        if helper_destroy.is_some() {
            break;
        }
    }
    let terminal_frame = terminal_frame.expect("the terminal delta rode the owner stream");
    let actor_destroy = actor_destroy
        .expect("the acknowledged terminal retires the actor without the display window");
    assert!(
        actor_destroy - terminal_frame <= 3,
        "the model leaves within a few frames of its acknowledged terminal \
         (terminal at frame {terminal_frame}, Destroy at {actor_destroy})"
    );
    assert_eq!(helper_creates, 1, "exactly one helper create");
    assert!(
        helper_chunk,
        "the helper received its passive full projection"
    );
    assert_eq!(helper_chunks, 1, "the passive state is never replayed");
    let helper_create_frame = helper_create_frame.expect("helper create measured");
    assert!(
        helper_create_frame.saturating_sub(actor_destroy) <= 3,
        "the helper appears with the actor release, not later"
    );
    let helper_destroy = helper_destroy.expect("the helper retires within its window");
    assert!(
        helper_destroy.saturating_sub(helper_create_frame) >= 70,
        "the helper holds the passive state for its bounded ~1500 ms window \
         (created at frame {helper_create_frame}, destroyed at {helper_destroy})"
    );
    assert!(
        lane.observed.iter().all(
            |update| !matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == host)
        ),
        "the observer stream never sees the helper"
    );

    // Replacement: no terminal to acknowledge, therefore no second helper.
    let mut replaced = false;
    while !replaced && frames < 4000 {
        let ready = lane.mine_cooldown_remaining() <= 0.0;
        let buttons = if ready { MINE_PRESS } else { 0 };
        lane.step(buttons);
        frames += 1;
        if lane.scene.simulation().live_mines().len() == 1 {
            replaced = true;
        }
    }
    assert!(replaced, "the replacement deploys");
    assert_eq!(
        helper_creates, 1,
        "a replacement never spawns a notice host"
    );
}

///: the same lifecycle for the TRIGGERED outcome through
/// the production tick (the tracked bot detonates the armed actor): the
/// passive state still moves to a helper, the model retires on the ack,
/// and the owner terminal delta still precedes the `Destroy`.
#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_notice_host_also_takes_the_triggered_outcome() {
    use crate::world::Operation;
    let mut lane = MineLane::full_kit(2.0);
    let host = lane
        .scene
        .simulation()
        .script_graphs_and_codecs()
        .expect("script catalog for the mine")
        .0
        .notice_host_definition(PREPARED_MINE.deploy_definition)
        .expect("the prepared catalog declares exactly one notice host");
    let mut frames = 0usize;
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
    let mine_wire = mine_wire.expect("the deployed actor rode the owner stream");
    let mut scanned = lane.delivered.len();
    // The visible bot detonates the actor exactly when it arms (full-kit
    // lane), through the production tick ? no synthetic damage call. The
    // outcome is captured the moment the actor leaves the live list: the
    // delivery passes consume and prune it.
    while frames < 1600 && !lane.scene.simulation().live_mines().is_empty() {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(
        lane.scene
            .simulation()
            .mine_outcome(mine.entity, mine.generation)
            .expect("the trigger settled through the production tick")
            .end
            .kind,
        crate::game_combat::mine_room::MineEndKind::Triggered,
        "the outcome is the bot's authored detonation"
    );
    let mut terminal_before_destroy = false;
    let mut actor_destroy = None;
    let mut helper = None;
    let mut helper_create = None;
    let mut helper_chunks = 0usize;
    while frames < 2600 {
        lane.step(0);
        frames += 1;
        while scanned < lane.delivered.len() {
            let update = &lane.delivered[scanned];
            scanned += 1;
            if let Some(Operation::Create(create)) = &update.operation {
                if create.definition == host {
                    helper = Some(update.entity);
                    helper_create = Some(frames);
                }
            }
            if Some(update.entity) == helper {
                helper_chunks += usize::from(update.chunk.is_some());
                assert!(
                    helper_create.is_some_and(|frame| frame >= frames - 1),
                    "the helper chunk can only follow its own create"
                );
            }
            if update.entity == mine_wire {
                if update.chunk.is_some() {
                    if actor_destroy.is_none() {
                        terminal_before_destroy = true;
                    }
                } else if matches!(&update.operation, Some(Operation::Destroy))
                    && terminal_before_destroy
                {
                    actor_destroy = Some(frames);
                }
            }
        }
        if actor_destroy.is_some() && helper_create.is_some() {
            break;
        }
    }
    assert!(
        terminal_before_destroy,
        "the trigger notice rides the stream before the actor retires"
    );
    let actor_destroy = actor_destroy.expect("the acknowledged trigger retires the model at once");
    assert!(
        helper_create.is_some_and(|frame| frame.saturating_sub(actor_destroy) <= 3),
        "the triggered outcome also moves the passive state to the helper"
    );
    assert_eq!(helper_chunks, 1, "one passive projection, never a replay");
}

///: the real-pack observer lane shows the other half of the
/// contract ? the terminal projection and the `Destroy` ride the observer's
/// stream in ONE delivery pass (no display withholding for viewers whose
/// stream did not carry the presentation).
#[test]
#[ignore = "tier:t3a-runtime: requires ORPHEUS_RUNTIME_DIR pointing at the extracted 104319 pack"]
fn prepared_venom_mine_observer_gets_terminal_and_destroy_in_one_pass() {
    use crate::world::Operation;

    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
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
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the mine deploys an actor");
    // The pool is gated by the authored arming delay: fire only once the
    // actor is armed (the admission rule rejects the shot before that).
    let mut ready_at = mine.ready;
    while lane.now <= ready_at + 2 && frames < 640 {
        lane.step(0);
        frames += 1;
        ready_at = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map_or(ready_at, |actor| actor.ready);
    }
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the actor survives the arming window");
    let observer_wire = lane
        .observed
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the observer create reached its stream")
        .entity;
    lane.scene.simulation_mut().damage_barrier_or_deployable(
        mine.entity,
        false,
        50.0,
        0xa000_0201,
        120,
        std::time::Duration::ZERO,
    );
    let mut scanned = 0usize;
    let mut same_pass = None;
    while frames < 2600 && same_pass.is_none() {
        lane.step(0);
        frames += 1;
        let mut chunk_here = false;
        let mut destroy_here = false;
        while scanned < lane.observed.len() {
            let update = &lane.observed[scanned];
            scanned += 1;
            if update.entity != observer_wire {
                continue;
            }
            chunk_here |= update.chunk.is_some();
            destroy_here |= matches!(&update.operation, Some(Operation::Destroy));
        }
        if destroy_here {
            same_pass = Some(chunk_here);
        }
    }
    assert_eq!(
        same_pass,
        Some(true),
        "the observer gets the terminal projection and the Destroy in one pass"
    );
}

///Phase-4 diagnostic : the deployed mine's create now carries the
/// pet-owner component 72 with the thrower's ACTUAL controller wire ? and
/// only in the thrower's own stream. The observer stream keeps the
/// component-less create, and a replacement deployment re-issues a fresh
/// live link after the old actor is destroyed.
#[test]
#[ignore = "tier:t3a-runtime: requires ORPHEUS_RUNTIME_DIR pointing at the extracted 104319 pack"]
fn prepared_venom_mine_owner_view_receives_the_live_controller_link() {
    use crate::world::{ComponentValue, Operation};

    let component_72 = |record: &crate::world::EntityUpdate| -> Option<u32> {
        match &record.operation {
            Some(Operation::Create(create)) if create.definition == 0x0400_0000_0000_00AE => {
                create.components.iter().find_map(|component| {
                    (component.index == 72).then(|| match component.fields.as_slice() {
                        [Some(ComponentValue::Entity(owner))] => *owner,
                        _ => panic!("component 72 must hold exactly one entity field"),
                    })
                })
            }
            _ => None,
        }
    };
    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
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
    lane.step(0);
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the mine deploys an actor");
    assert_eq!(
        mine.owner, lane.id.entity,
        "the room record keeps the thrower's body server-side"
    );
    let owner_links: Vec<u32> = lane.delivered.iter().filter_map(component_72).collect();
    assert_eq!(
        owner_links,
        vec![OWNER],
        "the owner stream carries exactly one component 72 naming the live \
         controller (not the body wire)"
    );
    let observer_links: Vec<u32> = lane.observed.iter().filter_map(component_72).collect();
    assert!(
        observer_links.is_empty(),
        "the observer stream must keep the component-less create, \
         measured: {observer_links:?}"
    );
    //HOLE-OW-1 : the recorded team-update assertion was captured
    // truncated (closure body and assert header lost); removed to keep the
    // file parseable. See H.md.
    let wire = mine.entity;
    let count_chunks = |records: &[crate::world::EntityUpdate], entity: u32| -> usize {
        records
            .iter()
            .filter(|update| update.entity == entity && update.chunk.is_some())
            .count()
    };
    let before = count_chunks(&lane.delivered, wire);
    let after = count_chunks(&lane.delivered, wire);
    println!(
        "[armed-2s] delivered scene chunks on the deployed wire {wire:#010X}: \
         before window {before}, after window {after} (delta {})",
        after - before
    );
    let weapon_chunks = count_chunks(&lane.delivered, OWNER);
    println!(
        "[armed-2s] chunks on the controller wire {OWNER:#010X} at window end: \
         {weapon_chunks} (the baseline rode the deployed wire only; no other \
         presentation source for the mine exists in the delivery pass)"
    );
    let graphs = lane
        .scene
        .simulation()
        .script_graphs()
        .expect("the pack catalog is present");
    for id in [0x0057_u32, 0x25B4] {
        let Some(graph) = graphs.graph(id) else {
            println!("[fixture] graph {id:04X} absent");
            continue;
        };
        println!(
            "[fixture] graph {id:04X}: sync_vars {:?}, nodes {}..{}",
            graph.sync_vars,
            graph.nodes.len(),
            graph.states.len()
        );
        for node in &graph.nodes {
            let interesting = matches!(
                node.class.as_str(),
                "STUStatescriptUXPresenter" | "STU_9D7BF987"
            );
            if interesting {
                let mut fields = node.fields.to_string();
                if fields.len() > 600 {
                    fields.truncate(600);
                    fields.push('?');
                }
                println!(
                    "[fixture] {id:04X}:{} class {} state {:?} client_only {} \
                     fields {fields}",
                    node.pos, node.class, node.state, node.client_only
                );
            }
        }
        let entity_fields: Vec<_> = graph
            .nodes
            .iter()
            .filter(|node| {
                node.fields.to_string().contains("0x04000000000000AE")
                    || node.fields.to_string().contains("00AE")
            })
            .map(|node| (node.pos, node.class.clone()))
            .collect();
        println!("[fixture] {id:04X}: nodes naming the 00AE definition: {entity_fields:?}");
    }
}
