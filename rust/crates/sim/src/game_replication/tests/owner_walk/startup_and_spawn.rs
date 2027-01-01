use super::*;

#[test]
fn owner_static_trace_drives_the_authored_hit_gate() {
    // (instance, wall face z, wall center x, expectation) against the authored
    // 0x005a forms: a hit at or beyond the graph gate drives the MoveTo, a
    // nearer hit and a miss both roll back without one.
    for (instance, [face, center], expect_move) in [
        (2u16, [4.0, 0.0], true),
        (8, [1.0, 0.0], false),
        (8, [4.0, 10.0], false),
        (3, [4.0, 0.0], true),
    ] {
        let mut h = Harness::spawn(
            PreparedScene::fixture_for_bots(vec![]),
            1,
            instance,
            false,
            None,
            Some([face, center]),
        );
        h.step(SECONDARY);
        assert!(h.active(4));
        assert!(!h.active(1));
        assert_eq!(h.player().mover.pose().position, [0.0; 3]);
        let mut moved = false;
        for _ in 0..60 {
            h.step(SECONDARY);
            moved |= h.player().mover.pose().position[2] > 0.0;
        }
        assert!(!h.active(4));
        assert_eq!(moved, expect_move);
        assert_eq!(h.active(2), expect_move);
        assert!(!h.active(3));
    }
}

#[test]
fn owner_static_trace_releases_on_scope_exit_and_recasts() {
    let mut h = Harness::spawn(
        PreparedScene::fixture_for_bots(vec![]),
        1,
        6,
        false,
        None,
        Some([4.0, 0.0]),
    );
    h.step(SECONDARY);
    assert!(h.active(4));
    // Releasing the button while the ray is in flight cancels the trace scope
    // before the next driven step; nothing was handed to physics yet.
    h.step(0);
    assert!(!h.active(4));
    assert_eq!(h.player().mover.pose().position, [0.0; 3]);
    assert!(h.player().mover.owner_move_result(h.frame).is_none());
    // A fresh press re-arms the state machine and the trace runs again.
    h.step(SECONDARY);
    assert!(h.active(4));
    assert!(h.state(4).unwrap().activation > 1);
    let activation = h.state(4).unwrap().activation;
    for _ in 0..60 {
        h.step(SECONDARY);
    }
    assert!(!h.active(4));
    assert_eq!(h.state(4).unwrap().activation, activation);
    assert!(h.active(2));
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_shipped_default_spawns_without_the_support_class_rejection() {
    // Live-shape regression: the shipped factory default (no policy opt-in
    // anywhere) must take her full kit ? including the support graph 0x001B
    // whose unmodeled active-state classes rejected a body startup in the
    // field once. The rejection path (`body startup rejected`) fires before
    // the body exists, so an initialized, report-free script here is proof
    // the spawn reaches lifecycle: default policy + the plain-base fallback
    // + the writerless-projection omission all have to hold at once.
    let mut lane = HookLane::full_kit(30.0);
    lane.step(0);
    let player = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .expect("the shipped default spawns the body");
    let runtime = player
        .runtime
        .as_ref()
        .expect("the shipped default policy keeps the body script alive");
    let snapshot = runtime.snapshot().expect("projected baseline");
    assert!(
        snapshot.initialization_complete(),
        "unmodeled support classes may not gate the baseline under the default policy"
    );
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.site.graph == 0x001B),
        "graph 0x001B reported under the shipped default: {:?}",
        snapshot.diagnostics
    );
    assert!(
        !snapshot.diagnostics.iter().any(|diagnostic| matches!(
            diagnostic.issue,
            crate::script_init::Issue::UnsupportedState(_)
        )),
        "an UnsupportedState report means a stale binary predating the policy fallback"
    );
    // The scene is still the lane's control path: one movement step in, the
    // owner exists with a finite mover pose.
    let position = lane.position();
    assert!(position.iter().all(|axis| axis.is_finite()));
    // The field rejection happened at the owner-view baseline validation,
    // not at init: exercise that exact production leg. A writerless
    // unmodeled active state must be omitted from both baselines under the
    // default policy (reference observer parity), never rejected, so the
    // spawn proceeds (`body startup rejected` is the delivery.rs gate this
    // call guards).
    crate::game_replication::validate_body_baselines(&**runtime, lane.id.entity)
        .expect("body baselines validate under the shipped default policy");
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_under_the_normal_policy_runs_the_pull_to_the_terminal_and_latches_the_press() {
    // The unspliced prepared kit under the reference production policy,
    // walked on the authored clock (one commanded frame per step, like the
    // isolated lane). Measured facts pinned here:
    // * every admission predicate of the hook Ability (slot 36) passes on
    //   authored data: the start button is logical 35 ? command bit 0x008
    //   in the dispatch table (no hero constant) ? the cooldown variable 61
    //   reads 0.0, the start/continue conditions (the INSTANCE-scoped stack
    //   variable 9570 ? the reference dynamic-ref scope bit m_60DB8F99 = 0
    //   is instance, 1 is entity, expr.py:41) resolve true because the
    //   graph's own init-armed Stack (slot 44, position 99) binds it, fed
    //   by the init-armed chain SetVar(33) -> BooleanSwitch(80) ->
    //   Stack(99); the stack gate m_3C0EB4A6 is absent. The press is then
    //   consumed, the ability pushes to the entity ability stack (variable
    //   33, priority key 0x0C40000000000001) and starts.
    // * the init-armed 150 ms gate Wait (slot 27) then begins the trace
    //   (slot 0), the hit on the 4 m panel takes the hit case, and the
    //   MoveTo (slot 1) travels to the panel: the pose reaches z = 4.0 and
    //   the activation completes. (After the terminal the residual glide
    //   carries the pose past the panel under this lane's gravity-off,
    //   frictionless mover settings ? mover physics, not script.)
    // * the launch subgraph re-arms the listener (slot 3, activation 2)
    //   during the pull, and the movement terminal retires it again with
    //   its member list ? the authored teardown.
    // * the press stays latched while the button is held (no authored hold
    //   button m_A368407D, no early-press window m_246438AD): every frame
    //   sees the same single movement activation ? a held button does not
    //   re-start the pull. The release-then-fresh-press cycle (with and
    //   without an authored cooldown) is the renumbered pair contract
    //   `cooldown_var_admission_pair` in `script_init::tests::
    //   abilities_and_weapons`, which keeps the clock out of this kit.
    let mut lane = HookLane::full_kit(4.0);
    lane.step(0x040 | 0x008);
    let first_listener = lane
        .states()
        .into_iter()
        .find(|state| state.raw == 3)
        .map(|state| state.activation)
        .expect("the authored listener materializes with the press");
    let mut first_move = None;
    let mut saw_travel = false;
    let mut at_panel = false;
    for _ in 0..89 {
        lane.step(0x040 | 0x008);
        for state in lane.states().iter().filter(|state| state.move_to) {
            match first_move {
                Some(activation) => assert_eq!(
                    activation, state.activation,
                    "a held button must not re-start the pull (reference stop latch)"
                ),
                None => first_move = Some(state.activation),
            }
        }
        let z = lane.position()[2];
        saw_travel |= z > 0.5;
        at_panel |= (z - 4.0).abs() < 0.35;
    }
    assert!(saw_travel, "the owner must travel on the authored clock");
    assert!(at_panel, "the pull must reach the authored panel");
    assert!(first_move.is_some(), "the hit case must begin the movement");
    let states = lane.states();
    assert!(
        !states.iter().any(|state| state.move_to && state.active),
        "the activation must complete: {states:?}"
    );
    let listener = states
        .iter()
        .find(|state| state.raw == 3)
        .expect("the listener");
    assert!(
        listener.activation > first_listener && !listener.active,
        "the launch re-armed the listener and the terminal retired it again: {states:?}"
    );
    // Next press on the authored clock must not re-launch: measured in the
    // relaunch-gates scenario below, the cause is the running ability
    // itself (stop button zero; the armed 12 s reaches the raw variable but
    // the timer interception leaves the effective cooldown at zero for
    // every authored ability in this pack), so a fresh press never reaches
    // the start gate. Either way the witness stays the same: no second
    // movement activation.
    for _ in 0..30 {
        lane.step(0);
    }
    let before = lane.states();
    for _ in 0..9 {
        lane.step(0x040 | 0x008);
    }
    let after = lane.states();
    assert_eq!(
        after
            .iter()
            .filter(|state| state.move_to)
            .map(|state| state.activation)
            .collect::<Vec<_>>(),
        before
            .iter()
            .filter(|state| state.move_to)
            .map(|state| state.activation)
            .collect::<Vec<_>>(),
        "a fresh press inside the authored cooldown must not re-launch the pull"
    );
    let snapshot = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .unwrap()
        .runtime
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap();
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.site.graph == 0x005A),
        "the hook graph stays report-free: {:?}",
        snapshot.diagnostics
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_under_the_normal_policy_records_the_out_of_range_miss() {
    // The same kit walk with the panel beyond the authored 20 m trace
    // length: the hit flag stays false, no movement activation ever
    // appears, and the owner stays in place (the listener still retires
    // with the trace's subgraph at the terminal).
    let mut lane = HookLane::full_kit(30.0);
    for _ in 0..90 {
        lane.step(0x040 | 0x008);
        assert!(
            !lane
                .states()
                .iter()
                .any(|state| state.move_to && state.active),
            "a miss must never begin the movement"
        );
    }
    let position = lane.position();
    assert!(
        position[2].abs() < 0.01,
        "a miss must leave the owner in place, got {position:?}"
    );
    // Bug 3: when the server has no bone transform table, the reel ChaseVar
    // holds the flight endpoint [0, 1.55, 20.0]; with retail 104319 bone
    // transforms loaded, it retracts cleanly to Widowmaker's hand bone (~y=1.14)
    // and never collapses to the world origin [0, 0, 0].
    let (variables, _) = kit_hook_view(&lane);
    let reel_end = pinned_vector(&variables, 432);
    let held_flight = (reel_end[0] - 0.0).abs() <= 1e-3
        && (reel_end[1] - 1.55).abs() <= 1e-3
        && (reel_end[2] - 20.0).abs() <= 1e-3;
    let retracted_to_hand = reel_end[0] > 0.2 && reel_end[1] > 1.0 && reel_end[2].abs() < 0.5;
    assert!(
        held_flight || retracted_to_hand,
        "the reel must hold the flight endpoint or retract to the hand bone (never origin): got {reel_end:?}"
    );
    assert!(
        !lane
            .states()
            .iter()
            .any(|s| matches!(s.raw, 2 | 7) && s.active)
    );
    let first_cast = lane.trace_activation().expect("the first miss cast");
    lane.step(0);
    for _ in 0..35 {
        lane.step(0x008);
    }
    assert!(
        lane.trace_activation()
            .is_some_and(|cast| cast > first_cast)
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_ground_jump_and_a_fresh_press_pin_the_relaunch_gates() {
    use crate::script_snapshot_wire::View;

    let mut lane = HookLane::full_kit(4.0);
    let inspect = |lane: &HookLane, attachment_live| {
        let runtime = lane
            .scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        let snapshot = runtime.snapshot().unwrap();
        let instance = lane.states_with_instance().unwrap();
        for view in [View::Owner, View::Observer] {
            let projected = runtime.encoder().project(snapshot, view).unwrap();
            assert_eq!(
                projected.instances[&instance]
                    .states
                    .get(&7)
                    .is_some_and(|s| s.active),
                attachment_live,
                "line attachment in {view:?}"
            );
        }
        snapshot.instances[&instance].states[&36].kind
    };
    for frame in 0..90 {
        lane.step(if frame < 3 { 0x008 } else { 0 });
        if lane.states().iter().any(|s| s.raw == 30 && s.active) {
            break;
        }
    }
    assert_eq!(lane.projection_var(59), Some(Value::Integer(2)));
    assert!(!lane.states().iter().any(|s| s.move_to && s.active));
    inspect(&lane, true);
    for _ in 0..14 {
        lane.step(0);
    }
    assert!(
        !lane.states().iter().any(|s| s.raw == 30 && s.active),
        "phase-2 timer did not finish"
    );
    assert_eq!(inspect(&lane, false), StateKind::Ability { flags: 0 });

    let hook = lane.states_with_instance().unwrap();
    let armed = lane.hook_cooldown(hook);
    let trace = lane.trace_activation().unwrap();
    assert_eq!(armed.current, 12.0);
    assert_eq!(armed.rate, 1.0);
    // Put the already-released body on a real ground contact before jumping.
    lane.seat_on_test_floor();
    let y = lane.position()[1];
    lane.step(0x040);
    assert!(lane.position()[1] > y, "the ground jump must move the feet");
    lane.step(0);
    lane.step(0x008);
    for _ in 0..12 {
        lane.step(0);
    }
    assert_eq!(lane.trace_activation(), Some(trace));
    let after = lane.hook_cooldown(hook);
    assert_eq!(
        (after.current, after.last_ms),
        (armed.current, armed.last_ms)
    );
    for _ in 0..760 {
        lane.step(0);
    }
    assert_eq!(lane.trace_activation(), Some(trace));
    lane.step(0x008);
    for _ in 0..16 {
        lane.step(0);
    }
    assert_ne!(lane.trace_activation(), Some(trace));
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_authored_relaunch_edges_pin_the_ability_start_path() {
    // Data-level truth of the relaunch path on the unspliced prepared pack:
    // the state-group boxes carry no plug API at all (editor grouping plus
    // the member list the reference `exit_subgraph` teardown consumes), so
    // the relaunch chain's begin edges live on the ability's start plug ?
    // both edges present ? while the listener, the gate wait, and the
    // launch trace have no plain begin edges: the re-begin entry is the
    // ability's press path (its press ring consumes a press only after the
    // cooldown and the start condition on stack variable 9570 pass), which
    // is exactly what the kit infrastructure starves under the production
    // policy (measured by the kit-gate scenario above) and what the
    // reference answers with its own component driver begin (`grapple.py`)
    // ? the same entry the lifecycle begin exposes.
    let (bytes, _group) = prepared_bundle(false);
    let bundle: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let graph = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["index"].as_u64() == Some(90))
        .unwrap();
    let ability = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["class"] == "STUStatescriptStateAbility")
        .expect("the hook kit's ability state");
    let links = ability["fields"]["m_B969AFC9"]["links"]
        .as_array()
        .expect("the authored start plug");
    assert_eq!(
        links.len(),
        2,
        "the ability start plug must carry its two begin edges"
    );
    for pos in [5u64, 45, 1] {
        let node = graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["pos"].as_u64() == Some(pos))
            .unwrap();
        assert!(
            node["fields"]["m_beginPlug"]["links"]
                .as_array()
                .is_none_or(|list| list.is_empty()),
            "state at {pos} has no plain begin edge: the re-begin entry is the ability press path"
        );
    }
    let boxes = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["index"].as_u64() == Some(90))
        .and_then(|g| g.get("containers"))
        .expect("graph 90 declares its state-group containers");
    for item in ["79", "94"] {
        let entry = &boxes[item];
        let tag_only = entry.is_string()
            || (entry.get("class").and_then(serde_json::Value::as_str)
                == Some("STUStatescriptSubGraph")
                && entry
                    .get("links")
                    .and_then(serde_json::Value::as_array)
                    .is_none_or(Vec::is_empty));
        assert!(
            tag_only,
            "container {item} is the bare class tag: no plug API is serialized \
             for state-group boxes in this build, so no begin edge was ever \
             dropped from them"
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn owner_hook_runs_the_prepared_widowmaker_graph() {
    // Production chain over prepared data: the real Widowmaker body graphs and
    // the real codec table. The trace ray category needs no bundle table: the
    // reference resolves it from the owner's mover proxy category, which the
    // movement pipeline carries into the VM.
    use crate::script_snapshot_wire::View;
    use std::fs;

    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let packed = fs::read(root.join("data/game_graphs_174.json.gz")).unwrap();
    let bundle: serde_json::Value =
        serde_json::from_reader(flate2::read::GzDecoder::new(packed.as_slice())).unwrap();
    let trace_node = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|graph| graph["index"].as_u64() == Some(90))
        .and_then(|graph| {
            graph["nodes"]
                .as_array()?
                .iter()
                .find(|node| node["class"] == "STU_4BBC5D09")
        })
        .expect("prepared Widowmaker hook graph");
    // The authored node must carry the shapes this lane accepts.
    assert_eq!(trace_node["client_only"].as_u64(), Some(0));
    assert_eq!(trace_node["server_only"].as_u64(), Some(0));
    assert_eq!(trace_node["remote"].as_i64(), Some(0));
    let store = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    // The extraction invariant now covers state-group references too: on the
    // full prepared pack every `{"item":N}` names a declared container and
    // every plug link resolves to a node or a declared box.
    assert_eq!(
        store.dangling_links().count(),
        0,
        "prepared pack referential integrity"
    );
    let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
    let hero = prepared_widowmaker_hero();
    let factory =
        PlayerBodyFactory::from_body(Arc::new(store), Arc::new(codecs), 0, &hero, None, false)
            .unwrap()
            .with_strict(true);
    // The report enumeration pins the strict reconstruction view: the
    // production (normal) policy is measured separately by the full-kit
    // lanes; here every remaining production class of her support graphs
    // must be named with its site, and the hook graph must stay clean.
    // Her hook listens on logical button 11 (authored config, not an engine
    // constant): read it from the same prepared bundle the VM runs.
    let listener = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|graph| graph["index"].as_u64() == Some(90))
        .and_then(|graph| {
            graph["nodes"]
                .as_array()?
                .iter()
                .find(|node| node["class"] == "STUStatescriptStateLogicalButton")
        })
        .expect("prepared hook button listener");
    let hook = trace_button(listener);
    assert_eq!(hook, 11, "prepared hook listener drifted");

    let id = avatar(1, 1);
    let frame = 100;
    let mover = Mover::new(
        MoverSettings {
            gravity_scale: 0.0,
            eye_height_override: Some(1.55),
            ..MoverSettings::default()
        },
        Arc::new(ContactWorld::new(vec![]).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let runtime = factory
        .start(OwnerBodySpawn {
            controller: OWNER,
            entity: id.entity,
            body_filter: crate::match_scene::team_bit(0).unwrap(),
            slot: 0,
            frame,
            pose: mover.pose(),
            eye_position: None,
            quanta: RETAIL_QUANTA,
            skin: 0,
        })
        .unwrap();
    let mut scene = PreparedScene::fixture_for_bots(vec![]);
    let room = scene.simulation_mut();
    room.spawn_player_body(PlayerBodyState::new(
        id,
        OWNER,
        0,
        0,
        hero.guid,
        mover,
        Some(Box::new(runtime)),
        frame,
        None,
    ))
    .unwrap();

    let player = scene.simulation().player_body(id).unwrap();
    let runtime = player.runtime.as_ref().unwrap();
    let snapshot = runtime.snapshot().unwrap();
    assert!(
        snapshot.instances.values().any(|script| script.graph == 90),
        "the prepared hook graph must reach an instance"
    );
    let hook_states: Vec<_> = snapshot
        .instances
        .values()
        .filter(|script| script.graph == 90)
        .flat_map(|script| script.states.iter())
        .map(|(&raw, state)| (raw, state.active, &state.kind))
        .collect();
    assert!(
        hook_states.iter().any(|(_, active, _)| *active),
        "the hook state machine must be armed at init: {hook_states:?}"
    );
    assert!(
        !hook_states
            .iter()
            .any(|(_, active, kind)| *active && matches!(**kind, StateKind::StaticTrace { .. })),
        "the trace state must stay dormant before any press: {hook_states:?}"
    );

    // The prepared kit boots to a deterministic initialization report. None of
    // the diagnostics touches the hook graph: the trace chain, its listener,
    // the VERIFIED start codec, and the composed profile table are complete.
    // The entries are the remaining production diagnostics in the support
    // graphs of her full kit; each is an authored demand with its site.
    let error = runtime
        .encoder()
        .project(snapshot, View::Owner)
        .expect_err("prepared kit reports its initialization gaps");
    let error_text = error.to_string();
    assert!(
        error_text.starts_with("body A0000101 has 6 initialization diagnostics: "),
        "{error_text}"
    );
    for site in [
        "01CF:27:Expression(UnsupportedConfig(\"STU_A77AC2AC\"))",
        "0B8B:89:Expression(UnsupportedConfig(\"STU_A3DEF368\"))",
        "01CA:122:Expression(UnsupportedConfig(\"STU_A77AC2AC\"))",
        "01CB:227:Expression(UnsupportedConfig(\"STU_A3DEF368\"))",
        "05AC:85:Expression(UnsupportedConfig(\"STU_A3DEF368\"))",
        "0B8B:63:Expression(UnsupportedConfig(\"STU_A3DEF368\"))",
    ] {
        assert!(error_text.contains(site), "missing {site} in {error_text}");
    }
    assert_eq!(
        error_text.matches(":Expression(UnsupportedConfig(").count()
            + error_text.matches(":UnsupportedState(").count(),
        6,
        "{error_text}"
    );
    assert!(
        !error_text.contains(":005A:") && !error_text.contains(":90:"),
        "the hook graph itself must stay diagnostic-free: {error_text}"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_diagnostics_gate_the_hook_under_the_strict_policy() {
    // Strict policy (the reference strict component): the initialization
    // report is relevant, so the very first commanded step stops the body
    // script and the authored hook never sees its press. The gate is the
    // reported set plus the one live entry the first commanded step adds at
    // graph 01CF; the hook graph carries none of them.
    let (bytes, trace_group) = prepared_bundle(false);
    assert_tag_only_state_group(&bytes, trace_group);
    let (scene, delivery, id) = drive_full_kit(true, 0x800, 1, None);

    let fault = delivery
        .owner_script_fault
        .as_ref()
        .expect("the strict policy stops the body on the report");
    let text = fault.error.to_string();
    assert!(
        text.starts_with("body A0000101 has 7 initialization diagnostics: "),
        "{text}"
    );
    assert_eq!(text.matches("STU_").count(), 7, "{text}");
    for site in PREPARED_SITES.split(", ") {
        assert!(text.contains(site), "missing {site} in {text}");
    }
    // The first commanded pose materializes one further support-graph entry;
    // it is reported with the same inventory shape.
    assert!(
        text.contains("01CF:141:Expression(UnsupportedConfig(\"STU_A77AC2AC\"))"),
        "{text}"
    );
    assert!(
        !text.contains(":005A:"),
        "the hook graph must stay diagnostic-free: {text}"
    );
    // The press never reached the hook and the gate tore the owner script
    // down: no body VM remains, and the pose stayed where it was.
    let player = scene.simulation().player_body(id).unwrap();
    assert_eq!(player.mover.pose().position, [0.0; 3]);
    assert!(
        player.runtime.is_none(),
        "the strict policy cancels the whole body script once the report gates it"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_under_the_normal_policy_reaches_the_authored_hook_chain() {
    // The reference normal policy (runtime.py: non-strict natives answer
    // typed null, unmodeled classes take the plain base lifecycle): the
    // press window must not fault, the hook must receive its press, and
    // the authored wait/trace chain must run to completion ? including the
    // arrival query against a room with no spatial frame, which the
    // reference answers as a miss through the same typed-null path. Only
    // the always-loud data-loss reports (missing nodes, broken refs) could
    // remain, and the hook graph carries none.
    let (scene, delivery, id) = drive_full_kit(false, 0x040 | 0x008, 60, None);
    assert!(
        delivery.owner_script_fault.is_none(),
        "the normal policy must not gate the owner stream: {:?}",
        delivery
            .owner_script_fault
            .as_ref()
            .map(|fault| fault.error.to_string())
    );
    let player = scene.simulation().player_body(id).unwrap();
    assert!(
        player.runtime.is_some(),
        "the owner script survives the press window"
    );
    assert_eq!(player.mover.pose().position, [0.0; 3]);
    let runtime = player.runtime.as_deref().unwrap();
    let snapshot = runtime.snapshot().expect("the owner stream projects");
    assert!(
        snapshot.initialization_complete(),
        "the normal policy leaves no relevant report: {:?}",
        snapshot.diagnostics
    );
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.site.graph == 0x005A),
        "no report may come from the hook graph: {:?}",
        snapshot.diagnostics
    );
}
#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_far_hit_runs_the_trace_to_the_terminal() {
    // A wall at 4 m sits inside the authored [2.5, 20] gate: the hit flag
    // is true, the hit branch begins the movement, the production mover
    // walks toward the hit point, and the activation reaches its authored
    // terminal (no active movement remains) without any report.
    let mut lane = HookLane::new(4.0);
    lane.step(HOOK_PRESS);
    let mut saw_trace = false;
    let mut saw_move = false;
    let mut terminal = false;
    for _ in 0..180 {
        lane.step(HOOK_PRESS);
        let states = lane.states();
        saw_trace |= states.iter().any(|state| state.trace);
        saw_move |= states.iter().any(|state| state.move_to);
        terminal |= saw_move && !states.iter().any(|state| state.move_to && state.active);
    }
    assert!(
        saw_trace,
        "the finished wait must begin the authored trace through the room's collision scene"
    );
    assert!(
        saw_move,
        "the hit branch must request the authored movement on the owner"
    );
    let position = lane.position();
    assert!(
        position[2] > 0.0 && position.iter().all(|axis| axis.is_finite()),
        "the production mover must walk toward the authored hit point, got {position:?}"
    );
    assert!(
        terminal,
        "the movement activation must reach its authored terminal"
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_near_hit_trips_the_authored_physics_explosion() {
    // A wall at 1.5 m is closer than the graph's own 2.0 m watcher: the
    // gate Wait's end plug begins the movement and the BooleanSwitch (pos
    // 90) together, and the switch's authored case `distance(point, owner)
    // < 2.0` runs the explosion chain. The authored chain records the hit
    // and requests the pull (the class's 2.5 m parameter has no recoverable
    // consumer in the current inputs, so nothing here vetoes the launch);
    // the production result is that the explosion impulse puts the owner
    // airborne before the pull can cover the gap.
    let mut lane = HookLane::new(1.5);
    lane.step(HOOK_PRESS);
    let mut saw_trace = false;
    let mut saw_move = false;
    let mut airborne = false;
    for _ in 0..180 {
        lane.step(HOOK_PRESS);
        let states = lane.states();
        saw_trace |= states.iter().any(|state| state.trace);
        saw_move |= states.iter().any(|state| state.move_to);
        airborne |= lane.position()[1] > 0.5;
    }
    assert!(saw_trace, "the trace must still run and record the hit");
    assert!(
        saw_move,
        "the authored near-hit chain does request the movement; the class \
         parameter alone does not veto the launch"
    );
    let position = lane.position();
    assert!(
        airborne,
        "the authored near-hit branch must launch the owner via the physics \
         explosion, got {position:?}"
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_hit_beyond_the_authored_range_is_a_miss() {
    // A wall at 30 m is beyond the authored 20 m trace length: the ray
    // never reaches it, the hit flag stays false, and the miss branch
    // leaves the owner in place.
    let mut lane = HookLane::new(30.0);
    lane.step(HOOK_PRESS);
    let mut saw_trace = false;
    for _ in 0..120 {
        lane.step(HOOK_PRESS);
        saw_trace |= lane.states().iter().any(|state| state.trace);
        assert!(
            !lane.states().iter().any(|state| state.move_to),
            "a hit beyond the authored trace length must not request movement"
        );
    }
    assert!(saw_trace, "the trace must still run and record the miss");
    assert_eq!(
        lane.position(),
        [0.0; 3],
        "the out-of-range miss branch must leave the owner in place"
    );
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_falling_hook_then_resolved_miss_has_no_second_drive() {
    let mut lane = HookLane::flavors_from(false, rim_cache(&[]), 1.0, [0.0, 4.0, 0.0]);
    let pose = |lane: &HookLane| {
        lane.scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .mover
            .pose()
    };
    lane.step(0);
    assert!(pose(&lane).velocity[1] < 0.0);
    let mut first_drive = None;
    for frame in 0..100 {
        let before = pose(&lane);
        lane.step_aim(if frame < 3 { HOOK_PRESS } else { 0 }, 0, 0);
        let mover = &lane.scene.simulation().player_body(lane.id).unwrap().mover;
        if first_drive.is_none() && mover.scripted_motion_at(lane.now) {
            let after = mover.pose();
            assert!(before.velocity[1] < 0.0, "{before:?}");
            assert!(after.position[2] > before.position[2], "{after:?}");
            first_drive = lane
                .states()
                .into_iter()
                .find(|s| s.move_to)
                .map(|s| s.activation);
        }
    }
    let first_drive = first_drive.expect("the descending body must pull toward the wall");
    assert!(!lane.states().iter().any(|s| s.move_to && s.active));
    // Start the authored trace at its lifecycle boundary. This isolates the
    // recast from input/cooldown admission, which the other kit tests cover.
    lane.step_aim(0, 32_768, 0);
    let instance = lane.states_with_instance().unwrap();
    lane.begin_listener(instance, 0);
    for _ in 0..60 {
        lane.step_aim(0, 32_768, 0);
        assert!(
            lane.states()
                .iter()
                .filter(|s| s.move_to)
                .all(|s| !s.active && s.activation == first_drive)
        );
    }
    assert_eq!(lane.projection_var(435), Some(Value::Bool(false)));
    lane.complete();
}

#[test]
#[ignore = "tier:t3a-runtime: requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_terminal_arms_the_listener_for_the_next_pull() {
    // The listener button (raw slot 3) is a member of the MoveTo's own
    // subgraph (m_subgraphPlug.m_FF3DAF1E lists it), so the authored design
    // retires the whole listener together with the pull when the movement
    // terminal tears the subgraph down. Consecutive inputs observe exactly
    // that: the release retires the in-flight trace while the pull lives;
    // after the terminal the button is gone and fresh press cycles change
    // nothing (no churn, no fault); the production lifecycle begin ? the
    // entry the authored box begin edge will take in the room feed ?
    // restarts the listener as a fresh activation, while the trace
    // relaunch stays pinned against the exact missing edges. Note the
    // first pull itself rode the init-armed gate Wait (its begin edge is
    // likewise box-internal): the authored press chain's only extracted
    // effect is the SetVar and the presentation trace at the chain head.
    let mut lane = HookLane::new(4.0);
    lane.step(HOOK_PRESS);
    let first_activation = loop {
        lane.step(HOOK_PRESS);
        let activations = lane
            .states()
            .into_iter()
            .filter(|state| state.trace)
            .map(|state| state.activation)
            .collect::<Vec<_>>();
        if !activations.is_empty() {
            break activations[0];
        }
    };
    for _ in 0..8 {
        lane.step(0);
    }
    let first_movement = lane
        .states()
        .into_iter()
        .filter(|state| state.move_to)
        .map(|state| state.activation)
        .collect::<Vec<_>>();
    assert!(
        !first_movement.is_empty(),
        "the authored chain must have requested the movement"
    );
    assert!(
        !lane
            .states()
            .iter()
            .any(|state| state.trace && state.active),
        "the release must retire the in-flight trace"
    );
    // The movement runs to its authored terminal (no active movement left).
    for _ in 0..180 {
        lane.step(0);
        let states = lane.states();
        if states.iter().any(|state| state.move_to)
            && !states.iter().any(|state| state.move_to && state.active)
        {
            break;
        }
    }
    let states = lane.states();
    assert!(
        states.iter().any(|state| state.move_to),
        "the movement must have existed"
    );
    assert!(
        !states.iter().any(|state| state.raw == 3 && state.active),
        "the terminal must retire the listener with the pull's subgraph"
    );
    // Natural re-arm first: with the listener retired, a full fresh press
    // cycle (down, hold, release) restarts nothing on its own. The state-
    // group boxes (the `STUStatescriptSubGraph` at `{item: 79/94}`) carry
    // only the editor grouping fields in this build's export ? the member
    // list used by the reference `exit_subgraph` teardown and no plug API
    // at all ? so no re-begin edge ever lived in them: the authored
    // re-begin entry is the ability's start check (the graph's
    // `m_680A2CB2` dispatch calls `button()` on the ability slot too),
    // whose press ring consumes a press only after the cooldown and the
    // start condition on stack variable 9570 pass, and whose start plug
    // carries the relaunch chain's begin edges (pinned data-level in the
    // full-kit scenario `full_kit_under_the_normal_policy_second_press_
    // waits_on_the_authored_gates`). The stack variable is fed by her
    // support graphs; in this isolated lane they are absent and under the
    // production policy the reference returns its typed null there too, so
    // the reference production answer is its own component driver
    // (`grapple.py` begins the launch node per press) ? the entry the
    // lifecycle begin exposes below. Neither data flow her kit touches
    // (0x0480000000000083 at nodes 27/456/5348, 0x04800000000000C0 at
    // node 48) waits on this path either: their only users are
    // DataFlowMapping providers, strict-only in the reference.
    for _ in 0..8 {
        lane.step(0);
    }
    for _ in 0..16 {
        lane.step(HOOK_PRESS);
    }
    for _ in 0..8 {
        lane.step(0);
    }
    let states = lane.states();
    assert!(
        !states.iter().any(|state| state.raw == 3 && state.active),
        "the press cycle must not re-begin the listener while the ability gate starves: {states:?}"
    );
    assert_eq!(
        states
            .iter()
            .filter(|state| state.move_to)
            .map(|state| state.activation)
            .collect::<Vec<_>>(),
        first_movement,
        "no natural relaunch while the authored start condition is unsatisfied"
    );
    // The production lifecycle begin ? the entry the reference component
    // driver takes for exactly this question ? re-arms the listener; it is
    // entry evidence, not a substitute recast: the movement activations
    // stay untouched through it.
    let instance = lane
        .states_with_instance()
        .expect("the hook graph instance");
    for _ in 0..8 {
        lane.step(0);
    }
    lane.begin_listener(instance, 3);
    lane.step(0);
    for _ in 0..120 {
        lane.step(HOOK_PRESS);
    }
    let states = lane.states();
    assert!(
        states
            .iter()
            .any(|state| state.raw == 3 && state.activation != first_activation),
        "the re-armed listener must answer the fresh press as a new activation: {states:?}"
    );
    assert_eq!(
        states
            .iter()
            .filter(|state| state.move_to)
            .map(|state| state.activation)
            .collect::<Vec<_>>(),
        first_movement,
        "the direct lifecycle begin is re-arm entry evidence, not a substitute \
         recast: the movement relaunch still waits on the missing box begin edges"
    );
    assert!(
        lane.position().iter().all(|axis| axis.is_finite()),
        "the owner stays simulated through the re-arm window"
    );
    lane.complete();
}

#[test]
fn owner_move_to_retired_body_cannot_drive_replacement_generation() {
    let mut old = Harness::new(5, false, None);
    old.step(SECONDARY);
    old.step(SECONDARY);
    assert!(old.active(1));
    let mut replacement = Harness::spawn(old.scene, 2, 5, false, None, None);
    assert!(replacement.scene.simulation().player_body(old.id).is_none());

    // The same wire and graph slots now belong to a different body. A
    // command still bound to the retired delivery must not reach that body.
    old.delivery.queue_commands(
        103,
        &[Command {
            frame: 103,
            buttons: SECONDARY,
            ..Command::default()
        }],
    );
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };
    old.delivery
        .advance_input(&mut replacement.scene, &viewer, RETAIL_QUANTA, 128)
        .unwrap();
    assert_eq!(replacement.player().mover.pose().position, [0.0; 3]);
    assert!(!replacement.active(1));
    assert!(!replacement.active(2));
    assert!(!replacement.active(3));

    replacement.step(SECONDARY);
    for _ in 0..25 {
        replacement.step(SECONDARY);
    }
    assert!(replacement.active(2));
    assert!(!replacement.active(3));
}

#[test]
fn natural_arrival_with_fresh_jump_retires_drive_velocity() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/owner-jump-cancel-v1.json"
    ))
    .unwrap();
    let case = &fixture["arrival_frame"];
    for jump in [false, true] {
        let mut h = Harness::new(1, false, None);
        for _ in 0..case["steps_before_arrival"].as_u64().unwrap() {
            h.step(SECONDARY);
        }
        assert!(h.active(1));
        assert!(h.player().mover.is_airborne());
        assert!(
            h.player().mover.pose().velocity[0] > case["minimum_drive_velocity"].as_f64().unwrap()
        );
        h.step(SECONDARY | if jump { crate::commands::JUMP } else { 0 });
        assert_eq!(
            h.player().mover.owner_move_result(h.frame).unwrap().1,
            MoveOutcome::Arrived
        );
        assert!(h.active(2));
        assert!(!h.active(1));
        let pose = h.player().mover.pose();
        assert!(
            pose.velocity[0].abs() < case["retired_velocity_tolerance"].as_f64().unwrap(),
            "natural arrival must retire the drive, jump={jump}, pose={pose:?}"
        );
    }
}

#[test]
fn scope_exit_before_queued_arrival_keeps_jump_release() {
    let mut h = Harness::new(1, false, None);
    for _ in 0..25 {
        h.step(SECONDARY);
    }
    h.step(crate::commands::JUMP);
    assert_eq!(
        h.player().mover.owner_move_result(h.frame).unwrap().1,
        MoveOutcome::Arrived
    );
    assert!(h.active(3), "scope exit must precede the queued arrival");
    assert!(!h.active(2), "stale arrival must not finish the state");
    assert!(h.player().mover.pose().velocity[0] > 9.0);
}

#[test]
fn owner_move_to_arrival_and_obstructions_use_the_production_pose() {
    for (instance, wall, peer_team, expected) in [
        (1, false, None, MoveOutcome::Arrived),
        (4, false, Some(1), MoveOutcome::Blocked),
        (6, false, Some(0), MoveOutcome::Arrived),
        (7, true, None, MoveOutcome::Blocked),
    ] {
        let mut h = Harness::new(instance, wall, peer_team);
        h.step(SECONDARY);
        assert_eq!(
            h.state(1).unwrap().move_request(),
            Some(([4.0, 0.0, 0.0], 10.0))
        );
        h.step(SECONDARY);
        let pose = h.player().mover.pose();
        assert!((pose.position[0] - 0.16).abs() < 0.001, "{pose:?}");
        assert!((pose.velocity[0] - 10.0).abs() < 0.001, "{pose:?}");
        // The drive must terminate on the pose grid: a press against the
        // solid obstacle ends Blocked (the plate-only variant of this
        // fixture slowly tunnels ? zero-thickness geometry has no fixed
        // point under a sustained drive; the box seats at face minus
        // capsule radius minus solver skin and reports Blocked).
        let mut press_poses = 0usize;
        for poses in 1..=120usize {
            press_poses = poses;
            if !h.active(1) {
                break;
            }
            h.step(SECONDARY);
        }
        assert!(
            press_poses < 120,
            "the drive must terminal within the window, pose {:?}",
            h.player().mover.pose().position
        );
        assert!(!h.active(1));
        assert_eq!(
            h.active(2),
            expected == MoveOutcome::Arrived,
            "instance={instance} pose={:?}",
            h.player().mover.pose()
        );
        assert_eq!(h.active(3), expected == MoveOutcome::Blocked);
        let next = if expected == MoveOutcome::Arrived {
            2
        } else {
            3
        };
        assert_eq!(h.state(next).unwrap().activation, 1);
        assert_eq!(
            h.player().mover.owner_move_result(h.frame).unwrap().1,
            expected
        );
        let pose = h.player().mover.pose();
        if expected == MoveOutcome::Arrived {
            assert!((pose.position[0] - 4.0).abs() < 0.001);
        } else {
            assert!((0.2..2.0).contains(&pose.position[0]), "{pose:?}");
        }
        h.step(SECONDARY);
        assert!(h.player().mover.owner_move_result(h.frame).is_none());
        assert_eq!(h.state(next).unwrap().activation, 1);
    }
}
