//! Build native objective presenters from room facts and a 104319 binding profile.

use std::{collections::BTreeMap, io, sync::OnceLock};

use serde::Deserialize;

use super::{
    AssaultRound, ControlRound, EscortRound, FIRST_ATTACKING_TEAM, FIRST_DEFENDING_TEAM,
    MatchPhase, OvertimeFuse, cart_progress::FIRST_ATTACHMENT_INSTANCE, hud_clock_seconds,
};
use crate::{
    game_combat::RoomSimulation,
    game_content::PlacementScriptBinding,
    room_primitives::{BarrierEntry, BarrierKind, DoorPose, DoorState, MAP_ENTITY_BIT},
    script_codecs::StatePayload,
    script_graph::{Graph, GraphStore, asset_guid, graph_asset_index},
    script_snapshot_wire::{ProjectedSnapshot, SnapshotEncoder},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

#[path = "presentation_control.rs"]
pub(crate) mod control;

const OBJECTIVE_KIND: u32 = 0x2931;
const OBJECTIVE_STAGE: u32 = 0x2934;
const CHECKPOINT_FRACTIONS: u32 = 0x1d9e;
const PAYLOAD_OBJECTIVE: Value = Value::Asset(0x0d80_0000_0000_2933);
const CAPTURE_OBJECTIVE: Value = Value::Asset(0x0d80_0000_0000_2932);
const ROUND_CONTEXT: u32 = 0x59dc;
const OVERTIME_ACTIVE: u32 = 0x0d40;
const OVERTIME_REMAINING: u32 = 0x1b3b;
const OVERTIME_CAPACITY: u32 = 0x1e25;
const OVERTIME_FRACTION: u32 = 0x59da;
const TEXT_ASSET: u64 = 0x0de0_0000_0000_0000;
pub(crate) const CHECKPOINT_SOUND_INSTANCE: u16 = 0x100;
pub(crate) const POINT_GUIDANCE_INSTANCE: u16 = 6;

pub(crate) struct ObjectiveClock {
    pub now: f64,
    pub remaining: f64,
}

#[derive(Deserialize)]
struct Bindings {
    mode: ModeBindings,
    cart: CartBindings,
    capture: CaptureBindings,
    door: DoorBindings,
    checkpoint_sound: SoundBindings,
    room_visuals: RoomVisualBindings,
    gate_impact: AnimationBinding,
    gate_debris: AnimationBinding,
}

#[derive(Deserialize)]
struct AnimationBinding {
    clip: u16,
    alias: Option<u16>,
    #[serde(default)]
    duration: f64,
}

#[derive(Deserialize)]
struct CaptureBindings {
    point_presenter: u16,
    local_ui: u16,
    outline_appearance: u16,
    waypoint_enum: u64,
    active_headings: [u64; 2],
    scoreboard: u16,
    progress_bindings: Vec<u16>,
}

#[derive(Deserialize)]
struct RoomVisualBindings {
    show: u16,
    show_sign: u16,
}

#[derive(Deserialize)]
struct SoundBindings {
    action: u16,
    effects: [String; 2],
}

#[derive(Deserialize)]
struct ModeBindings {
    receiver_attachment: u16,
    hud_values_attachment: u16,
    hud_values: Vec<u16>,
    common: Vec<u16>,
    receiver_common: Vec<u16>,
    phases: BTreeMap<String, PhaseBindings>,
    waiting_hud_attachment: u16,
    waiting_hud_states: Vec<u16>,
    overtime: Vec<u16>,
    overtime_countdown: u16,
    progress_bindings: Vec<u16>,
    cart_changed_action: u16,
}

#[derive(Deserialize)]
struct PhaseBindings {
    mode: Vec<u16>,
    receiver: Vec<u16>,
    heading: u64,
    defend_heading: Option<u64>,
}

#[derive(Deserialize)]
struct CartBindings {
    reverse: u16,
    waypoint: u16,
}

#[derive(Deserialize)]
struct DoorBindings {
    open_clip: u16,
    close_clip: u16,
    open_alias: u16,
    close_alias: u16,
}

fn bindings() -> &'static Bindings {
    static PROFILE: OnceLock<Bindings> = OnceLock::new();
    PROFILE.get_or_init(|| {
        serde_json::from_str(include_str!("payload_presentation.json"))
            .expect("valid bundled payload bindings")
    })
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn graph_ref(graphs: &GraphStore, guid: u64) -> io::Result<&Graph> {
    graph_asset_index(guid)
        .and_then(|index| graphs.graph(index))
        .ok_or_else(|| invalid(format!("missing objective presentation graph {guid:016x}")))
}

fn child<'a>(graphs: &'a GraphStore, parent: &Graph, attachment: u16) -> io::Result<&'a Graph> {
    let guid = parent
        .state(usize::from(attachment))
        .and_then(|node| node.field("m_36F7B64C.m_36F7B64C.m_C974E369.m_graph"))
        .and_then(asset_guid)
        .ok_or_else(|| invalid("missing objective presentation attachment"))?;
    graph_ref(graphs, guid)
}

fn mode_root(graphs: &GraphStore, mode: u64) -> io::Result<&Graph> {
    let index = graphs
        .mode_scripts(mode)
        .and_then(|mode| mode.graph)
        .ok_or_else(|| invalid("selected mode has no authored presentation graph"))?;
    graphs
        .graph(index)
        .ok_or_else(|| invalid("missing selected mode graph"))
}

fn has_sync(graph: &Graph, id: u32) -> bool {
    graph.sync_vars.iter().any(|var| var.0 == Some(id))
}

fn resolve_graph<'a>(
    graphs: &'a GraphStore,
    label: &str,
    predicate: impl Fn(&Graph) -> bool,
) -> io::Result<&'a Graph> {
    graphs
        .find_graph(predicate)
        .ok_or_else(|| invalid(format!("missing objective presentation graph ({label})")))
}

pub(super) fn cart_graph<'a, 'b>(
    graphs: &'a GraphStore,
    bindings: &'b [PlacementScriptBinding],
) -> io::Result<(&'a Graph, &'b PlacementScriptBinding)> {
    let mut matches = bindings
        .iter()
        .filter_map(|binding| graphs.graph(binding.graph).map(|graph| (graph, binding)))
        .filter(|(graph, _)| {
            has_sync(graph, CHECKPOINT_FRACTIONS)
                && has_sync(graph, 0x1a9f)
                && has_sync(graph, 0x1aa0)
        });
    matches
        .next()
        .filter(|_| matches.next().is_none())
        .ok_or_else(|| invalid("payload placement has no unique attached cart graph"))
}

pub(super) fn capture_point_graph<'a>(
    graphs: &'a GraphStore,
    bindings: &[PlacementScriptBinding],
) -> Option<&'a Graph> {
    let mut matches = bindings
        .iter()
        .filter_map(|binding| graphs.graph(binding.graph))
        .filter(|graph| is_capture_point_graph(graph));
    matches.next().filter(|_| matches.next().is_none())
}

fn is_capture_point_graph(graph: &Graph) -> bool {
    has_sync(graph, 0x268b) && has_sync(graph, 0x2f61) && has_sync(graph, 0x3f75)
}

pub(super) fn capture_outline_graph<'a>(
    graphs: &'a GraphStore,
    bindings: &[PlacementScriptBinding],
) -> Option<&'a Graph> {
    let mut matches = bindings
        .iter()
        .filter_map(|binding| graphs.graph(binding.graph))
        .filter(|graph| {
            is_capture_outline_graph(graph)
                && graph.nodes.iter().any(|node| {
                    node.runs_on_server()
                        && node.class == "STUStatescriptStateGameMessageEntry"
                        && node.literal_game_message_id() == Some(0x0240_0000_0000_079f)
                })
        });
    matches.next().filter(|_| matches.next().is_none())
}

fn is_capture_outline_graph(graph: &Graph) -> bool {
    has_sync(graph, 0x2ec4) && has_sync(graph, 0x27ac) && has_sync(graph, 34560)
}

fn checkpoint_sound_graph(graphs: &GraphStore, action: u16) -> io::Result<&Graph> {
    resolve_graph(graphs, "checkpoint sound", |g| {
        g.node(action).is_some_and(|node| {
            node.class == "STUStatescriptActionEffect"
                && node
                    .field("m_effect.m_identifier")
                    .and_then(serde_json::Value::as_u64)
                    == Some(0x6ede)
        }) || g.nodes.iter().any(|node| {
            node.class == "STUStatescriptActionEffect"
                && node
                    .field("m_effect.m_identifier")
                    .and_then(serde_json::Value::as_u64)
                    == Some(0x6ede)
        })
    })
}

fn room_barrier_graph(graphs: &GraphStore) -> io::Result<&Graph> {
    resolve_graph(graphs, "room barrier", |g| {
        has_sync(g, 0x06f1) && g.nodes.iter().any(|node| node.class == "STU_33A46033")
    })
}

fn is_room_overlay_graph(g: &Graph) -> bool {
    has_sync(g, 0x0878) && has_sync(g, 12961) && has_sync(g, 12962)
}

fn is_room_sign_graph(g: &Graph) -> bool {
    has_sync(g, 0x0877) && has_sync(g, 0x0878) && !has_sync(g, 12961) && g.states.len() == 5
}

fn room_overlay_graph(graphs: &GraphStore) -> io::Result<&Graph> {
    resolve_graph(graphs, "room overlay", is_room_overlay_graph)
}

fn room_sign_graph(graphs: &GraphStore) -> io::Result<&Graph> {
    resolve_graph(graphs, "room restricted sign", is_room_sign_graph)
}

fn gate_impact_graph(graphs: &GraphStore) -> io::Result<&Graph> {
    resolve_graph(graphs, "gate impact", |g| {
        g.nodes.len() == 3
            && g.states.len() == 1
            && g.state(0)
                .is_some_and(|node| node.class == "STUStatescriptStateAnim")
            && g.sync_vars.iter().all(|var| var.0.is_none())
    })
}

fn gate_debris_graph(graphs: &GraphStore) -> io::Result<&Graph> {
    resolve_graph(graphs, "gate debris", |g| {
        has_sync(g, 609) && !has_sync(g, 0x22a5) && g.states.len() == 7
    })
}

fn spawn_door_graph(graphs: &GraphStore) -> io::Result<&Graph> {
    resolve_graph(graphs, "spawn door", |g| {
        has_sync(g, 0x22a5) && has_sync(g, 0x22a6) && has_sync(g, 6343)
    })
}

fn result_intro_graph(graphs: &GraphStore) -> io::Result<&Graph> {
    resolve_graph(graphs, "result intro", |g| {
        has_sync(g, 0x0918) && has_sync(g, 0x35d8)
    })
}

fn waiting_hud_graph<'a>(
    graphs: &'a GraphStore,
    root: &Graph,
    attachment: u16,
) -> io::Result<&'a Graph> {
    if let Ok(attached) = child(graphs, root, attachment) {
        if has_sync(attached, 0x0783) && has_sync(attached, 0x4c49) {
            return Ok(attached);
        }
    }
    resolve_graph(graphs, "waiting HUD", |g| {
        has_sync(g, 0x0783) && has_sync(g, 0x4c49)
    })
}

fn practice_console_graph(graphs: &GraphStore) -> io::Result<&Graph> {
    resolve_graph(graphs, "practice target console", |g| {
        has_sync(g, 25456) && has_sync(g, 29635)
    })
}

fn practice_pedestal_graph(graphs: &GraphStore) -> io::Result<&Graph> {
    resolve_graph(graphs, "practice target pedestal", |g| {
        has_sync(g, 29450) && has_sync(g, 29635) && !has_sync(g, 25456)
    })
}

fn plain(state: u16) -> (u16, StatePayload) {
    (state, StatePayload::new())
}

fn animation(state: u16, counter: i64, time: f64) -> (u16, StatePayload) {
    (
        state,
        StatePayload::from([
            ("counter".into(), Value::Integer(counter)),
            (
                "time".into(),
                Value::Integer((time * 1000.0).round_ties_even() as i64),
            ),
        ]),
    )
}

fn entities(ids: impl IntoIterator<Item = u32>) -> Value {
    Value::Array(ids.into_iter().map(Value::Entity).collect())
}

fn project_overtime(
    fuse: &OvertimeFuse,
    now: f64,
    entity: &mut Variables,
    instance: &mut Variables,
    states: &mut Vec<(u16, StatePayload)>,
    active_states: &[u16],
    countdown_state: u16,
) {
    let active = fuse.started.is_some();
    let capacity = fuse.capacity(now);
    let remaining = if active { fuse.remaining(now) } else { 0.0 };
    entity.insert(OVERTIME_ACTIVE, Value::Bool(active));
    entity.insert(OVERTIME_REMAINING, Value::Float(remaining));
    instance.insert(OVERTIME_CAPACITY, Value::Float(capacity));
    let context = entity
        .entry(ROUND_CONTEXT)
        .or_insert_with(|| Value::Map(Default::default()));
    if let Value::Map(fields) = context {
        fields.push((
            Value::Integer(i64::from(OVERTIME_FRACTION)),
            Value::Float(if capacity > 0.0 {
                (remaining / capacity).clamp(0.0, 1.0)
            } else {
                0.0
            }),
        ));
    }
    if active {
        states.extend(active_states.iter().copied().map(plain));
        if !fuse.touching {
            states.push((
                countdown_state,
                StatePayload::from([
                    ("cur".into(), Value::Float(remaining)),
                    (
                        "remaining".into(),
                        Value::Integer((remaining * 1000.0).round() as i64),
                    ),
                ]),
            ));
        }
    }
}

fn append_objective_states(
    states: &mut Vec<(u16, StatePayload)>,
    entity: &mut Variables,
    objectives: &super::objective_registration::TimedObjectives,
) {
    states.extend(objectives.stacks.iter().map(objective_stack_state));
    states.push(plain(objectives.publisher));
    states.extend(objectives.body_phase.map(plain));
    states.extend(
        objectives
            .round_ended
            .as_ref()
            .map(|view| plain(view.state)),
    );
    states.push(objective_stack_state(&objectives.hud.stack));
    states.extend(objectives.score_stack.iter().map(objective_stack_state));
    if let Some(candidates) = &objectives.spawn_candidates {
        entity.insert(
            super::control_hud::SPAWN_CANDIDATES.id,
            Value::Array(
                candidates
                    .iter()
                    .map(|team| entities(team.iter().copied()))
                    .collect(),
            ),
        );
    }
    if let Some(music) = &objectives.final_music {
        states.push(objective_stack_state(&music.stack));
        states.extend(music.publisher.map(plain));
        entity.insert(music.rounded.0, music.rounded.1.clone());
    }
}

fn append_objective_goal(
    instance: &mut Variables,
    hud: &super::objective_registration::ObjectiveHudView,
) {
    if let Some(goal) = &hud.goal {
        instance.insert(super::objective_registration::HUD_GOAL, goal.clone());
    }
}

fn append_round_ended_input(
    instance: &mut Variables,
    objectives: &super::objective_registration::TimedObjectives,
) {
    if let Some((id, value)) = objectives
        .round_ended
        .as_ref()
        .and_then(|view| view.parameter.as_ref())
    {
        instance.insert(*id, value.clone());
    }
}

fn objective_stack_state(
    stack: &super::objective_registration::ObjectiveStack,
) -> (u16, StatePayload) {
    (
        stack.state,
        StatePayload::from([
            ("top".into(), Value::Bool(stack.top)),
            ("under".into(), Value::Bool(stack.under)),
        ]),
    )
}

pub(crate) fn mode(
    graphs: &GraphStore,
    map: &crate::game_content::GameMap,
    round: &EscortRound,
    phase: MatchPhase,
    clock: ObjectiveClock,
    viewer_team: u8,
    objectives: &super::objective_registration::TimedObjectives,
) -> io::Result<ProjectedSnapshot> {
    let config = &bindings().mode;
    let phase_bindings = config
        .phases
        .get(phase.name())
        .ok_or_else(|| invalid("unsupported payload phase"))?;
    let root = mode_root(graphs, map.mode_guid)?;
    let hud = &objectives.hud;
    let stage = round.stage_progress().0;
    let cart = MAP_ENTITY_BIT
        | round
            .payload_placeable
            .ok_or_else(|| invalid("missing payload placement"))?;
    let current_goal = objectives.current.clone();
    let ObjectiveClock {
        now,
        remaining: seconds,
    } = clock;
    let heading = if viewer_team == FIRST_DEFENDING_TEAM {
        phase_bindings
            .defend_heading
            .unwrap_or(phase_bindings.heading)
    } else {
        phase_bindings.heading
    };
    let goals = Value::Array(objectives.goals.clone());
    let stage = Value::Integer(stage as i64);
    let phase_number = Value::Integer(phase as i64);
    let attack = Value::Integer(i64::from(FIRST_ATTACKING_TEAM));
    let defend = Value::Integer(i64::from(FIRST_DEFENDING_TEAM));
    let scores = objectives.score.clone();
    let mut entity = Variables::from([
        (59, phase_number.clone()),
        (0x0517, Value::Float(seconds)),
        (
            0x0783,
            if heading == 0 {
                Value::Null
            } else {
                Value::Asset(TEXT_ASSET | heading)
            },
        ),
        (0x088e, Value::Entity(cart)),
        (0x09c3, scores.clone()),
        (0x1edd, Value::Integer(0)),
        (0x2548, Value::Bool(false)),
        (OBJECTIVE_KIND, PAYLOAD_OBJECTIVE),
        (OBJECTIVE_STAGE, objectives.section.clone()),
        (0x2a2b, attack.clone()),
        (0x2a2c, defend),
        (0x2f51, Value::Bool(phase == MatchPhase::Setup)),
        (0x3058, goals.clone()),
        (
            super::objective_registration::HUD_PROGRESS,
            hud.progress.clone(),
        ),
        (0x4c46, Value::Bool(phase == MatchPhase::Complete)),
        (0x4c47, Value::Bool(phase == MatchPhase::Active)),
        (0x4c48, Value::Bool(phase == MatchPhase::Assemble)),
        (0x4c49, Value::Bool(phase == MatchPhase::Waiting)),
        (
            ROUND_CONTEXT,
            Value::Map(
                [
                    (0x2a2b, attack),
                    (0x0517, Value::Float(seconds)),
                    (OBJECTIVE_STAGE, stage),
                    (0x1edd, Value::Integer(0)),
                    (0x2259, Value::Bool(true)),
                ]
                .into_iter()
                .map(|(id, value)| (Value::Integer(i64::from(id)), value))
                .collect(),
            ),
        ),
    ]);
    if round.stage_offset != 0 {
        entity.insert(0x3101, scores.clone());
    }
    let mut states: Vec<_> = config
        .common
        .iter()
        .chain(&phase_bindings.mode)
        .copied()
        .filter(|&state| state != hud.stack.state)
        .map(plain)
        .collect();
    append_objective_states(&mut states, &mut entity, objectives);
    if phase == MatchPhase::Active && round.stage_offset != 0 {
        states.push(plain(bindings().capture.scoreboard));
    }
    let mut instance = Variables::from([
        (59, phase_number),
        (0x088e, Value::Entity(cart)),
        (0x09c3, scores),
        (0x1edd, Value::Integer(0)),
        (
            0x1d65,
            round
                .winner
                .map_or(Value::Null, |team| Value::Integer(i64::from(team))),
        ),
        (
            0x26ad,
            if round.stage_offset == 0 {
                current_goal.clone()
            } else {
                Value::Null
            },
        ),
        (OBJECTIVE_KIND, PAYLOAD_OBJECTIVE),
        (0x2937, current_goal),
        (0x4f21, objectives.cart.clone()),
    ]);
    append_objective_goal(&mut instance, hud);
    append_round_ended_input(&mut instance, objectives);
    if round.stage_offset != 0 {
        instance.extend([
            (0x0517, Value::Float(seconds)),
            (0x2a36, Value::Integer(round.stage_progress().0 as i64)),
            (0x3058, goals),
        ]);
    }
    project_overtime(
        &round.fuse,
        now,
        &mut entity,
        &mut instance,
        &mut states,
        &config.overtime,
        config.overtime_countdown,
    );
    let mut out = ProjectedSnapshot::scene(GAME_MODE_ENTITY, entity);
    out.mount(
        super::objective_registration::MODE_ROOT_INSTANCE,
        root,
        None,
        instance,
        states,
    )
    .map_err(invalid)?;
    out.callouts.clone_from(&objectives.frame_actions);
    mount_phase_receivers(graphs, root, &mut out, phase)?;
    mount_opening_guidance(graphs, &mut out, objectives)?;
    Ok(out)
}

fn mount_opening_guidance(
    graphs: &GraphStore,
    out: &mut ProjectedSnapshot,
    objectives: &super::objective_registration::TimedObjectives,
) -> io::Result<()> {
    let Some(guidance) = &objectives.opening_guidance else {
        return Ok(());
    };
    let [common, announcer] = guidance.attachments;
    if common != bindings().mode.receiver_attachment {
        return Err(invalid(
            "objective announcer does not belong to the mounted mode receiver",
        ));
    }
    let graph = graphs
        .graph(guidance.graph)
        .ok_or_else(|| invalid("missing objective announcer graph"))?;
    out.mount(
        POINT_GUIDANCE_INSTANCE,
        graph,
        Some((2, announcer)),
        Variables::new(),
        guidance.pulses.iter().cloned(),
    )
    .map_err(invalid)
}

fn mount_phase_receivers(
    graphs: &GraphStore,
    root: &Graph,
    out: &mut ProjectedSnapshot,
    phase: MatchPhase,
) -> io::Result<()> {
    let config = &bindings().mode;
    let phase_bindings = &config.phases[phase.name()];
    mount_receivers(
        graphs,
        root,
        out,
        config.receiver_attachment,
        Variables::new(),
        phase_bindings.receiver.iter().copied().map(plain),
        phase == MatchPhase::Waiting,
    )
}

fn mount_receivers(
    graphs: &GraphStore,
    root: &Graph,
    out: &mut ProjectedSnapshot,
    receiver_attachment: u16,
    receiver_variables: Variables,
    phase_states: impl IntoIterator<Item = (u16, StatePayload)>,
    waiting: bool,
) -> io::Result<()> {
    let config = &bindings().mode;
    let receiver = child(graphs, root, receiver_attachment)?;
    let values_graph = child(graphs, receiver, config.hud_values_attachment)?;
    let receivers = config
        .receiver_common
        .iter()
        .map(|&state| {
            let mut payload = StatePayload::new();
            if receiver
                .state(usize::from(state))
                .is_some_and(|node| node.class == "STUStatescriptStateGameMessageEntry")
            {
                payload.insert("stacked".into(), Value::Bool(true));
            }
            (state, payload)
        })
        .chain(phase_states);
    out.mount(
        2,
        receiver,
        Some((1, receiver_attachment)),
        receiver_variables,
        receivers,
    )
    .map_err(invalid)?;
    if waiting {
        let hud = waiting_hud_graph(graphs, root, config.waiting_hud_attachment)?;
        out.mount(
            3,
            hud,
            None,
            Variables::from([
                (0x0783, Value::Asset(TEXT_ASSET | 0x0105)),
                (0x4c49, Value::Bool(true)),
            ]),
            config.waiting_hud_states.iter().copied().map(plain),
        )
        .map_err(invalid)?;
    }
    out.mount(
        5,
        values_graph,
        Some((2, config.hud_values_attachment)),
        Variables::new(),
        config.hud_values.iter().copied().map(plain),
    )
    .map_err(invalid)?;
    Ok(())
}

pub(crate) fn progress_binding(
    graphs: &GraphStore,
    mode: u64,
    capture: bool,
    frame: u32,
    stamp: u32,
) -> io::Result<crate::bits::BitWriter> {
    let config = &bindings().mode;
    let positions = if capture {
        &bindings().capture.progress_bindings
    } else {
        &config.progress_bindings
    };
    crate::script_snapshot_wire::binding_delta(
        mode_root(graphs, mode)?,
        1,
        positions,
        (!capture).then_some(config.cart_changed_action),
        frame,
        stamp,
    )
    .map_err(invalid)
}

pub(crate) fn capture_descriptor(round: &AssaultRound, index: usize) -> ProjectedSnapshot {
    let point = &round.points[index].spec;
    ProjectedSnapshot::scene(
        MAP_ENTITY_BIT | point.placeable,
        Variables::from([
            (OBJECTIVE_KIND, CAPTURE_OBJECTIVE),
            (OBJECTIVE_STAGE, Value::Integer(index as i64)),
            (0x2938, Value::Float(point.round_seconds)),
        ]),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CapturePresentation {
    pub(crate) completed: bool,
    pub(crate) active: bool,
    pub(crate) waypoint: bool,
}

impl CapturePresentation {
    pub(crate) fn of(round: &AssaultRound, index: usize, phase: MatchPhase) -> Self {
        Self {
            completed: index < round.captured,
            active: index == round.stage && index >= round.captured && phase == MatchPhase::Active,
            waypoint: round.waypoint(index, phase),
        }
    }
}

pub(crate) fn capture_point(
    graph: &Graph,
    round: &AssaultRound,
    index: usize,
    phase: MatchPhase,
) -> io::Result<ProjectedSnapshot> {
    let config = &bindings().capture;
    let point = &round.points[index];
    let CapturePresentation {
        completed,
        active,
        waypoint,
    } = CapturePresentation::of(round, index, phase);
    let (attackers, defenders) = if active {
        (&round.occupancy.team1[..], &round.occupancy.team0[..])
    } else {
        (&[][..], &[][..])
    };
    let attack = Value::Integer(i64::from(FIRST_ATTACKING_TEAM));
    let defend = Value::Integer(i64::from(FIRST_DEFENDING_TEAM));
    let mut out = ProjectedSnapshot::scene(
        MAP_ENTITY_BIT | point.spec.placeable,
        Variables::from([
            (0x0062, attack.clone()),
            (0x0063, if completed { attack } else { defend.clone() }),
            (0x266c, entities(defenders.iter().copied())),
            (0x266d, entities(attackers.iter().copied())),
            (0x2688, Value::Integer(attackers.len() as i64)),
            (0x2689, Value::Integer(defenders.len() as i64)),
            (0x268a, Value::Float(point.progress)),
            (0x2690, Value::Bool(active && point.contested)),
            (
                0x2694,
                Value::Bool(!attackers.is_empty() && !point.contested),
            ),
            (0x26ac, Value::Float(point.peak)),
            (
                0x28a0,
                entities(
                    point
                        .capturing_bodies
                        .iter()
                        .copied()
                        .filter(|_| index == 0 && completed),
                ),
            ),
            (0x2da4, Value::Bool(true)),
            (OBJECTIVE_KIND, CAPTURE_OBJECTIVE),
            (OBJECTIVE_STAGE, Value::Integer(index as i64)),
            (0x2938, Value::Float(point.spec.round_seconds)),
        ]),
    );
    let states = [
        Some(plain(config.point_presenter)),
        waypoint.then(|| plain(config.local_ui)),
    ];
    out.mount(
        1,
        graph,
        None,
        Variables::from([
            (
                0x06d9,
                Value::String(
                    char::from_u32(u32::from('A') + index as u32)
                        .unwrap_or('?')
                        .into(),
                ),
            ),
            (0x1be2, Value::Vector(point.spec.position)),
            (0x2677, Value::Bool(false)),
            (0x268b, Value::Bool(completed)),
            (0x2696, defend),
            (0x27ac, Value::Bool(!active)),
            (0x2f61, Value::Integer(point.spec.segments as i64)),
            (0x2fac, Value::Bool(false)),
            (
                0x3060,
                Value::Float(1.0 / point.spec.segments.max(1) as f64),
            ),
            (0x3067, Value::Float(0.0)),
            (
                0x3f75,
                if waypoint {
                    Value::Asset(config.waypoint_enum)
                } else {
                    Value::Null
                },
            ),
        ]),
        states.into_iter().flatten(),
    )
    .map_err(invalid)?;
    Ok(out)
}

pub(crate) fn capture_outline(
    graph: &Graph,
    entity: u32,
    locked: bool,
) -> io::Result<ProjectedSnapshot> {
    outline_snapshot(graph, entity, locked, i64::from(FIRST_DEFENDING_TEAM))
}

pub(crate) fn outline(
    graphs: &GraphStore,
    entity: u32,
    locked: bool,
    owner: i64,
) -> io::Result<ProjectedSnapshot> {
    let graph = resolve_graph(graphs, "capture outline", is_capture_outline_graph)?;
    outline_snapshot(graph, entity, locked, owner)
}

fn outline_snapshot(
    graph: &Graph,
    entity: u32,
    locked: bool,
    owner: i64,
) -> io::Result<ProjectedSnapshot> {
    let config = &bindings().capture;
    let mut out = ProjectedSnapshot::scene(entity, Variables::new());
    out.mount(
        1,
        graph,
        None,
        Variables::from([
            (0x2ec4, Value::Integer(owner)),
            (0x27ac, Value::Bool(locked)),
        ]),
        [plain(config.outline_appearance)],
    )
    .map_err(invalid)?;
    Ok(out)
}

pub(crate) fn capture_mode(
    graphs: &GraphStore,
    map: &crate::game_content::GameMap,
    round: &AssaultRound,
    phase: MatchPhase,
    clock: ObjectiveClock,
    team: u8,
    objectives: &super::objective_registration::TimedObjectives,
) -> io::Result<ProjectedSnapshot> {
    let ObjectiveClock {
        now,
        remaining: seconds,
    } = clock;
    let config = &bindings().mode;
    let capture = &bindings().capture;
    let phase_bindings = &config.phases[phase.name()];
    let root = mode_root(graphs, map.mode_guid)?;
    let heading = if phase == MatchPhase::Active {
        capture.active_headings[usize::from(team == FIRST_ATTACKING_TEAM)] + round.stage as u64
    } else if team == FIRST_ATTACKING_TEAM {
        phase_bindings.heading
    } else {
        phase_bindings
            .defend_heading
            .unwrap_or(phase_bindings.heading)
    };
    let stage = Value::Integer(round.stage as i64);
    let phase_number = Value::Integer(phase as i64);
    let attack = Value::Integer(i64::from(FIRST_ATTACKING_TEAM));
    let current = objectives.current.clone();
    let goals = Value::Array(objectives.goals.clone());
    let scores = objectives.score.clone();
    let winner = round
        .winner
        .map_or(Value::Null, |winner| Value::Integer(i64::from(winner)));
    let mut instance = Variables::from([
        (59, phase_number),
        (0x0517, Value::Float(seconds)),
        (0x09c3, scores.clone()),
        (0x1d65, winner),
        (0x1edd, Value::Integer(0)),
        (0x26ad, current.clone()),
        (OBJECTIVE_KIND, CAPTURE_OBJECTIVE),
        (OBJECTIVE_STAGE, stage.clone()),
        (0x2937, current),
        (0x2a2b, attack.clone()),
        (0x2a36, stage.clone()),
        (0x3058, goals),
        (0x4f21, objectives.cart.clone()),
    ]);
    let mut entity = instance.clone();
    append_objective_goal(&mut instance, &objectives.hud);
    append_round_ended_input(&mut instance, objectives);
    entity.shift_remove(&0x2a36);
    entity.shift_remove(&0x4f21);
    entity.extend([
        (OBJECTIVE_STAGE, objectives.section.clone()),
        (
            super::objective_registration::HUD_PROGRESS,
            objectives.hud.progress.clone(),
        ),
        (
            0x0783,
            if heading == 0 {
                Value::Null
            } else {
                Value::Asset(TEXT_ASSET | heading)
            },
        ),
        (0x2548, Value::Bool(false)),
        (0x2a2c, Value::Integer(i64::from(FIRST_DEFENDING_TEAM))),
        (0x2f51, Value::Bool(phase == MatchPhase::Setup)),
        (0x3101, scores),
        (0x4c46, Value::Bool(phase == MatchPhase::Complete)),
        (0x4c47, Value::Bool(phase == MatchPhase::Active)),
        (0x4c48, Value::Bool(phase == MatchPhase::Assemble)),
        (0x4c49, Value::Bool(phase == MatchPhase::Waiting)),
        (
            ROUND_CONTEXT,
            Value::Map(
                [
                    (0x2a2b, attack),
                    (0x0517, Value::Float(seconds)),
                    (OBJECTIVE_STAGE, stage),
                    (0x1edd, Value::Integer(0)),
                    (0x2259, Value::Bool(false)),
                ]
                .into_iter()
                .map(|(id, value)| (Value::Integer(i64::from(id)), value))
                .collect(),
            ),
        ),
    ]);
    let mut states: Vec<_> = config
        .common
        .iter()
        .chain(&phase_bindings.mode)
        .copied()
        .filter(|&state| state != objectives.hud.stack.state)
        .map(plain)
        .collect();
    append_objective_states(&mut states, &mut entity, objectives);
    if matches!(
        phase,
        MatchPhase::Assemble | MatchPhase::Setup | MatchPhase::Active
    ) {
        states.push(plain(capture.scoreboard));
    }
    if phase == MatchPhase::Waiting {
        entity.shift_remove(&0x0517);
    }
    project_overtime(
        &round.fuse,
        now,
        &mut entity,
        &mut instance,
        &mut states,
        &config.overtime,
        config.overtime_countdown,
    );
    let mut out = ProjectedSnapshot::scene(GAME_MODE_ENTITY, entity);
    out.mount(
        super::objective_registration::MODE_ROOT_INSTANCE,
        root,
        None,
        instance,
        states,
    )
    .map_err(invalid)?;
    out.callouts.clone_from(&objectives.frame_actions);
    mount_phase_receivers(graphs, root, &mut out, phase)?;
    mount_opening_guidance(graphs, &mut out, objectives)?;
    Ok(out)
}

pub(crate) fn checkpoint_sound(
    graphs: &GraphStore,
    snapshot: &mut ProjectedSnapshot,
    team: u8,
) -> io::Result<(u16, u16)> {
    let config = &bindings().checkpoint_sound;
    let effect =
        orpheus_core::parse_guid(&config.effects[usize::from(team == FIRST_ATTACKING_TEAM)])
            .ok_or_else(|| invalid("invalid checkpoint effect"))?;
    mount_sound_effect(graphs, snapshot, effect)
}

pub(crate) fn mount_sound_effect(
    graphs: &GraphStore,
    snapshot: &mut ProjectedSnapshot,
    effect: u64,
) -> io::Result<(u16, u16)> {
    let config = &bindings().checkpoint_sound;
    let graph = checkpoint_sound_graph(graphs, config.action)?;
    snapshot
        .mount(
            CHECKPOINT_SOUND_INSTANCE,
            graph,
            None,
            Variables::from([(0x6ede, Value::Asset(effect))]),
            [],
        )
        .map_err(invalid)?;
    Ok((CHECKPOINT_SOUND_INSTANCE, config.action))
}

pub(crate) fn cart_with_attachments(
    encoder: &SnapshotEncoder<'_>,
    round: &EscortRound,
    simulation: &RoomSimulation,
    refresh: bool,
    now: f64,
    previous: Option<&ProjectedSnapshot>,
) -> io::Result<ProjectedSnapshot> {
    let progress = simulation
        .cart_progress()
        .ok_or_else(|| invalid("missing cart progress VM view"))?;
    let scripts = simulation
        .cart_script_snapshot()
        .ok_or_else(|| invalid("missing cart VM snapshot"))?;
    let mut out = cart(encoder.graphs, round, progress, refresh, now, previous)?;
    for &id in scripts
        .instances
        .keys()
        .filter(|&&id| id >= FIRST_ATTACHMENT_INSTANCE)
    {
        let attachment = encoder
            .project_observer_instance(scripts, id)
            .map_err(invalid)?;
        out.instances.extend(attachment.instances);
    }
    Ok(out)
}

pub(crate) fn cart(
    graphs: &GraphStore,
    round: &EscortRound,
    progress: &super::cart_progress::CartProgressView,
    refresh: bool,
    now: f64,
    previous: Option<&ProjectedSnapshot>,
) -> io::Result<ProjectedSnapshot> {
    let config = &bindings().cart;
    let graph = graphs
        .graph(progress.graph)
        .ok_or_else(|| invalid("missing mounted payload cart graph"))?;
    let cart = MAP_ENTITY_BIT
        | round
            .payload_placeable
            .ok_or_else(|| invalid("missing payload placement"))?;
    let moved = round.mover.effective_direction();
    let (stage, _) = round.stage_progress();
    let stage = Value::Integer(stage as i64);
    let active = progress.activation.is_some();
    let complete = round.phase == MatchPhase::Complete;
    let mut out = ProjectedSnapshot::scene(
        cart,
        Variables::from([
            (super::cart_progress::PROGRESS.id, progress.progress.clone()),
            (
                super::cart_progress::DIRECTION.id,
                progress
                    .direction
                    .clone()
                    .unwrap_or(Value::Integer(i64::from(moved.min(0)))),
            ),
            (0x01df, Value::Float(round.mover.distance)),
            (0x02bb, Value::Bool(active)),
            (
                super::cart_progress::TRACK_LENGTH,
                Value::Float(round.mover.track.total_length),
            ),
            (super::cart_progress::GOAL, progress.goal.clone()),
            (OBJECTIVE_STAGE, stage.clone()),
            (
                super::cart_progress::HELD_OPEN.id,
                Value::Bool(progress.overtime_held_open),
            ),
        ]),
    );
    let mut states = vec![objective_stack_state(&progress.stack)];
    if let Some(block) = &progress.push_block.stack {
        states.push(objective_stack_state(block));
    }
    if let Some((stack, _)) = &progress.dwell {
        states.push(objective_stack_state(stack));
    }
    if let Some(hold) = &progress.automatic_hold {
        states.push(objective_stack_state(&hold.stack));
    }
    if let Some(hold) = &progress.unlock_hold {
        states.push(objective_stack_state(hold));
    }
    for forward in progress.forward.iter().flatten() {
        states.push(objective_stack_state(&forward.direction));
        states.push((
            forward.animation,
            StatePayload::from([("counter".into(), Value::Integer(forward.counter))]),
        ));
        states.push(plain(forward.mapping));
    }
    if let Some(activation) = &progress.activation {
        states.push(objective_stack_state(activation));
        states.push(plain(config.waypoint));
    }
    if let Some(state) = progress.finish_warning {
        states.push(plain(state));
    }
    if let Some((state, counter)) = progress.unlock.locked {
        states.push(animation(state, counter, 0.0));
    }
    for (state, counter, start_ms) in [progress.unlock.unlocking, progress.unlock.settlement]
        .into_iter()
        .flatten()
    {
        let payload = previous
            .and_then(|old| old.state_payload(1, state))
            .filter(|payload| payload.get("counter") == Some(&Value::Integer(counter)));
        states.push(payload.map_or_else(
            || {
                let elapsed = now - std::time::Duration::from_millis(start_ms).as_secs_f64();
                animation(state, counter, elapsed.max(0.0))
            },
            |payload| (state, payload.clone()),
        ));
    }
    if !complete
        && moved < 0
        && progress.direction.is_none()
        && progress.unlock.locked.is_none()
        && progress.unlock.unlocking.is_none()
    {
        states.push(animation(config.reverse, 1, 0.0));
    }
    let fractions = if refresh {
        Vec::new()
    } else {
        round
            .checkpoint_fractions()
            .into_iter()
            .map(Value::Float)
            .collect()
    };
    let mut variables = Variables::from([
        (
            super::cart_progress::RAIL_SAMPLE.id,
            progress.sample.clone(),
        ),
        (
            progress.push_block.variable,
            Value::Bool(progress.push_block.stack.is_some()),
        ),
        progress.unlock.settled.clone(),
        (CHECKPOINT_FRACTIONS, Value::Array(fractions)),
        (OBJECTIVE_STAGE, stage),
        (
            super::objective_registration::ATTACKING_TEAM,
            progress.attacking_team.clone(),
        ),
        (0x30a6, Value::Integer(round.stage_offset as i64)),
    ]);
    if let Some((_, hold)) = &progress.dwell {
        variables.insert(super::cart_progress::WAYPOINT_HOLD.id, hold.clone());
    }
    if let Some(hold) = &progress.automatic_hold {
        variables.insert(
            super::cart_progress::ROUTE_ARRIVALS.id,
            hold.arrivals.clone(),
        );
    }
    variables.extend(progress.target_inputs.clone());
    variables.extend([progress.unlock.duration.clone()]);
    if round.unlock.is_some() {
        variables.insert(0x30a7, Value::Integer(round.checkpoints.len() as i64));
    }
    out.mount(1, graph, None, variables, states)
        .map_err(invalid)?;
    out.callouts.clone_from(&progress.frame_actions);
    let impact = &bindings().gate_impact;
    if let Some(start) = round
        .gate_impact_started
        .filter(|start| !complete && now < start + impact.duration)
    {
        let clip = previous
            .and_then(|old| old.state_payload(2, impact.clip))
            .map_or_else(
                || animation(impact.clip, 1, now - start),
                |payload| (impact.clip, payload.clone()),
            );
        out.mount(
            2,
            gate_impact_graph(graphs)?,
            None,
            Variables::new(),
            [clip],
        )
        .map_err(invalid)?;
    }
    Ok(out)
}

pub(crate) fn door(
    graphs: &GraphStore,
    entry: &BarrierEntry,
    state: &DoorState,
    now: f64,
) -> io::Result<ProjectedSnapshot> {
    if entry.kind == BarrierKind::GateDebris {
        let config = &bindings().gate_debris;
        let mut out = ProjectedSnapshot::scene(entry.entity, Variables::new());
        let states = (state.pose != DoorPose::Closed)
            .then(|| {
                animation(
                    config.clip,
                    if state.pose == DoorPose::Open { 2 } else { 1 },
                    (now.min(state.ends_at) - state.starts_at).max(0.0),
                )
            })
            .into_iter()
            .chain(
                config
                    .alias
                    .filter(|_| state.pose != DoorPose::Closed)
                    .map(plain),
            );
        out.mount(
            1,
            gate_debris_graph(graphs)?,
            None,
            Variables::new(),
            states,
        )
        .map_err(invalid)?;
        return Ok(out);
    }
    let config = &bindings().door;
    let graph = spawn_door_graph(graphs)?;
    let opened = matches!(state.pose, DoorPose::Opening | DoorPose::Open);
    let moving = matches!(state.pose, DoorPose::Opening | DoorPose::Closing);
    let settled_open = state.pose == DoorPose::Open;
    let mut out = ProjectedSnapshot::scene(
        entry.entity,
        Variables::from([
            (0x0804, Value::Bool(true)),
            (0x22a5, Value::Bool(opened)),
            (0x475b, Value::Bool(settled_open)),
        ]),
    );
    let mut states = Vec::new();
    if state.timed || opened || !state.states.is_empty() {
        let clip = if opened {
            config.open_clip
        } else {
            config.close_clip
        };
        let (counter, time) = if moving {
            (1, (now - state.starts_at).max(0.0))
        } else {
            let duration = if opened {
                entry.open_seconds
            } else {
                entry.close_seconds
            };
            (2, duration)
        };
        states.push(animation(clip, counter, time));
    }
    if !moving {
        states.push(plain(if opened {
            config.open_alias
        } else {
            config.close_alias
        }));
    }
    out.mount(
        1,
        graph,
        None,
        Variables::from([
            (0x07f0, Value::Float(entry.open_seconds)),
            (0x07f3, Value::Float(entry.close_seconds)),
            (0x09cb, Value::Float(entry.open_delay)),
            (0x09cc, Value::Float(entry.close_delay)),
            (0x1b7f, Value::Integer(1)),
            (0x22a4, Value::Bool(opened)),
            (0x22a5, Value::Bool(opened)),
            (0x02bb, Value::Bool(moving)),
            (0x3df1, Value::Bool(settled_open)),
            (0x3df2, Value::Bool(!moving && !settled_open)),
            (0x475b, Value::Bool(settled_open)),
        ]),
        states,
    )
    .map_err(invalid)?;
    Ok(out)
}

pub fn spawn_room_visual(
    graphs: &GraphStore,
    visual: &crate::map_environment::SpawnRoomVisual,
) -> io::Result<ProjectedSnapshot> {
    let config = &bindings().room_visuals;
    let graph = graphs
        .graph(visual.graph)
        .ok_or_else(|| invalid("missing spawn room visibility graph"))?;
    let (state, entity) = match (is_room_sign_graph(graph), is_room_overlay_graph(graph)) {
        (true, false) => (
            config.show_sign,
            Variables::from([(0x0786, Value::Bool(false))]),
        ),
        (false, true) => (config.show, Variables::new()),
        (true, true) => return Err(invalid("ambiguous spawn room visibility graph")),
        (false, false) => return Err(invalid("unsupported spawn room visibility graph")),
    };
    let mut out = ProjectedSnapshot::scene(MAP_ENTITY_BIT | visual.placeable, entity);
    let values = Variables::from([
        (0x0877, Value::Bool(visual.hidden[0])),
        (0x0878, Value::Bool(visual.hidden[1])),
    ]);
    out.mount(1, graph, None, values, [plain(state)])
        .map_err(invalid)?;
    Ok(out)
}

pub(crate) fn room_visual(
    graphs: &GraphStore,
    entry: &BarrierEntry,
    team: u8,
) -> io::Result<ProjectedSnapshot> {
    let config = &bindings().room_visuals;
    let visible = || Variables::from([(0x0877, Value::Bool(false)), (0x0878, Value::Bool(false))]);
    let (graph, state, values) = match entry.kind {
        BarrierKind::TeamBarrier => (
            room_barrier_graph(graphs)?,
            config.show,
            Variables::from([(0x06f1, Value::Integer(i64::from(team)))]),
        ),
        BarrierKind::Overlay => (room_overlay_graph(graphs)?, config.show, visible()),
        BarrierKind::RestrictedSign => (room_sign_graph(graphs)?, config.show_sign, visible()),
        _ => return Err(invalid("placement is not a room visual")),
    };
    // 00F6's 0071 branch suppresses the sign. This connection has already
    // passed the room and team filter, so select the enabled sign branch.
    let entity = if entry.kind == BarrierKind::RestrictedSign {
        Variables::from([(0x0786, Value::Bool(false))])
    } else {
        Variables::new()
    };
    let mut out = ProjectedSnapshot::scene(entry.entity, entity);
    out.mount(1, graph, None, values, [plain(state)])
        .map_err(invalid)?;
    Ok(out)
}

pub(crate) fn practice_target_console(
    graphs: &GraphStore,
    placeable: u32,
    target_hero: Option<u64>,
    picker_body: u32,
    near_console: bool,
) -> io::Result<ProjectedSnapshot> {
    let graph = practice_console_graph(graphs)?;
    let mut out = ProjectedSnapshot::scene(MAP_ENTITY_BIT | placeable, Variables::new());
    let vars = Variables::from([
        (25456, Value::Entity(picker_body)),
        (940, Value::Asset(target_hero.unwrap_or(0))),
    ]);
    let mut states = vec![plain(1), plain(22)];
    if picker_body != 0 {
        states.extend([plain(30), plain(31), plain(33)]);
    } else if near_console {
        states.extend([plain(31), plain(32)]);
    }
    out.mount(1, graph, None, vars, states).map_err(invalid)?;
    Ok(out)
}

pub(crate) fn practice_target_pedestal(
    graphs: &GraphStore,
    placeable: u32,
) -> io::Result<ProjectedSnapshot> {
    let graph = practice_pedestal_graph(graphs)?;
    let mut out = ProjectedSnapshot::scene(MAP_ENTITY_BIT | placeable, Variables::new());
    out.mount(1, graph, None, Variables::new(), [plain(0)])
        .map_err(invalid)?;
    Ok(out)
}

#[cfg(test)]
#[test]
fn held_overtime_projects_the_decaying_capacity_without_rounding() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/behavior/objective-overtime-v1.json"
    ))
    .unwrap();
    let deadline = contract["input"]["deadline"].as_f64().unwrap();
    let mut fuse = OvertimeFuse::default();
    for (time, capacity) in contract["input"]["decay_samples"]
        .as_array()
        .unwrap()
        .iter()
        .zip(
            contract["expected"]["delay_then_held_fuse"]
                .as_array()
                .unwrap(),
        )
    {
        let now = time.as_f64().unwrap();
        fuse.advance(now, true, Some((deadline, deadline)));
        let mut entity = Variables::new();
        let mut instance = Variables::new();
        let mut states = Vec::new();
        project_overtime(&fuse, now, &mut entity, &mut instance, &mut states, &[], 0);
        let Value::Float(value) = instance[&OVERTIME_CAPACITY] else {
            panic!("missing capacity")
        };
        assert!((value - capacity.as_f64().unwrap()).abs() < 1e-6);
        let Value::Float(seconds) = entity[&OVERTIME_REMAINING] else {
            panic!("missing held fuse")
        };
        assert!((seconds - value).abs() < 1e-6);
        assert!(states.is_empty());
    }
}
