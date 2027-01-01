//! Room-owned execution of the authored Control HUD and current point bindings.

mod clock;
mod ownership;
mod phase;
mod selection;
mod stage;
#[cfg(test)]
pub(super) mod tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
    time::Duration,
};

use bevy_ecs::{entity::Entity, resource::Resource, world::World as EcsWorld};

pub(crate) use self::ownership::OWNER;
use self::ownership::{OwnerPublisher, OwnerView, POINT_INSTANCE, PointOwner};
pub(super) use self::phase::{MODE_PHASE, ROUND_END_SCALE};
use self::phase::{PhaseHud, PhaseHudView};
use self::selection::StageSelection;
pub(super) use self::stage::{HUD_STAGE_LABEL, HUD_STAGE_LOCK, STAGE_NAME, STAGE_NAMES};
use self::stage::{StageHud, StageHudView};
use super::{
    ControlRound, MatchPhase, PvpObjectiveRuntime,
    objective_registration::{
        MODE_ROOT_INSTANCE, ObjectiveStack, active_stack, objective_stack, receiver_nodes,
        start_placement_vm,
    },
};
use crate::{
    game_combat::RoomSimulation,
    game_content::GameMap,
    pvp_rules::CustomModeRules,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{
            PlacementAreas, RoomPublicationRules, RoomPublicationSubject, RoomStartupScripts,
            ScriptEnvResource,
        },
    },
    script_expr::{self, Scope, Variable},
    script_graph::{Graph, GraphStore, Node, asset_guid, graph_asset_index},
    script_init::{
        Component, Issue, MAX_INIT_WORK, RoomMessage, RoomPublication, Root, UnknownsPolicy,
    },
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

const POINT_REGISTRATION: u64 = 0x0240_0000_0000_07cb;
// The overlay provider belongs to mode startup, independently of phase changes.
// Keep the placement viewer filter until the authored overrides reach the room.
const ROOM_APPEARANCE: u64 = 0x0240_0000_0000_072f;
const SUBMAP_NAME: u32 = 0x0370;
pub(super) const PROGRESS: u32 = 0x349c;
pub(super) const GOAL: u32 = 0x34f3;
const PROGRESS_IDENTIFIER: u64 = 0x0d80_0000_0000_349c;
const GOAL_IDENTIFIER: u64 = 0x0d80_0000_0000_34f3;
const SCORES: [u32; 2] = [0x1330, 0x1331];
const WINS: [u32; 2] = [0x13e4, 0x13e5];
pub(super) const WINS_BY_TEAM: Variable = Variable {
    scope: Scope::Entity,
    id: 0x09c3,
};
pub(super) const SCORES_BY_TEAM: Variable = Variable {
    scope: Scope::Entity,
    id: 0x4c73,
};
pub(super) const VIEWER_WINS: [Variable; 2] = [
    Variable {
        scope: Scope::Entity,
        id: 0x1846,
    },
    Variable {
        scope: Scope::Entity,
        id: 0x1847,
    },
];
pub(super) const CURRENT_POINT: Variable = Variable {
    scope: Scope::Entity,
    id: 0x26ad,
};
pub(super) const ROUND_NUMBER: Variable = Variable {
    scope: Scope::Entity,
    id: 0x1edd,
};
const ROUND_NUMBER_INPUT: Variable = Variable {
    scope: Scope::Instance,
    id: ROUND_NUMBER.id,
};
pub(super) const POINTS: u32 = 0x27b4;
pub(super) const STAGE: u32 = 0x27a2;
pub(super) const SPAWN_CANDIDATES: Variable = Variable {
    scope: Scope::Entity,
    id: 0x8006,
};

#[derive(Clone, Copy, PartialEq)]
struct Inputs {
    scores: [f64; 2],
    wins: [u32; 2],
    owner: i8,
    stage: usize,
    phase: MatchPhase,
    winner: Option<u8>,
    assembly_seconds: u32,
}

impl From<&ControlRound> for Inputs {
    fn from(round: &ControlRound) -> Self {
        Self {
            scores: round.scores,
            wins: round.round_wins,
            owner: round.owner,
            stage: round.stage(),
            phase: round.phase,
            winner: round.winner,
            assembly_seconds: 0,
        }
    }
}

impl Inputs {
    fn publication_inputs(self) -> (MatchPhase, usize, i8, Option<u8>, u32) {
        (
            self.phase,
            self.stage,
            self.owner,
            self.winner,
            self.assembly_seconds,
        )
    }

    fn score_variables(self) -> [(u32, Value); 4] {
        [
            (SCORES[0], Value::Float(self.scores[0])),
            (SCORES[1], Value::Float(self.scores[1])),
            (WINS[0], Value::Integer(i64::from(self.wins[0]))),
            (WINS[1], Value::Integer(i64::from(self.wins[1]))),
        ]
    }
}

#[derive(Resource)]
struct ControlHud {
    subject: Entity,
    mode: Component,
    progress_stack: u16,
    point_stack: u16,
    score_publishers: ScorePublishers,
    round_number: RoundNumberPublisher,
    owner: OwnerPublisher,
    overtime_gates: [u16; 2],
    phase: PhaseHud,
    body_phase_publication: Option<RoomPublication>,
    stage: StageHud,
    assembly_seconds: u32,
    points: BTreeMap<u32, PointOwner>,
    clock: clock::ModeClock,
    input: Inputs,
    view: ControlHudView,
}

struct ScorePublishers {
    fixed: [u16; 2],
    relative: [ViewerScore; 2],
}

struct ViewerScore {
    state: u16,
    value: serde_json::Value,
}

struct RoundNumberPublisher {
    stack: u16,
    setup_wait: u16,
    wait: u16,
}

pub(crate) struct ControlHudView {
    pub(super) progress: Value,
    pub(super) goal: Value,
    pub(super) progress_stack: ObjectiveStack,
    pub(super) current_point: Value,
    pub(super) points: Value,
    pub(super) stage: Value,
    pub(super) point_stack: ObjectiveStack,
    pub(super) wins_by_team: Value,
    pub(super) scores_by_team: Value,
    pub(super) score_inputs: Variables,
    pub(super) score_stacks: [ObjectiveStack; 4],
    pub(super) viewer_wins: [[Value; 2]; 3],
    pub(super) round_number: Value,
    pub(super) round_number_input: Value,
    pub(super) round_number_stack: ObjectiveStack,
    pub(crate) owner: OwnerView,
    pub(super) phase: PhaseHudView,
    pub(super) stage_hud: StageHudView,
    pub(crate) spawn_candidates: [Vec<u32>; 2],
}

impl RoomSimulation {
    pub(super) fn select_registered_placement(
        &mut self,
        sender: u32,
        controller: u32,
        team: usize,
    ) -> io::Result<Option<u32>> {
        if !self.world.contains_resource::<ControlHud>() {
            return Ok(None);
        }
        self.world.resource_scope(
            |ecs, hud: bevy_ecs::change_detection::Mut<'_, ControlHud>| {
                let hud = hud.into_inner();
                let Some(candidates) = hud
                    .view
                    .spawn_candidates
                    .get(team)
                    .filter(|list| !list.is_empty() && hud.input.phase == MatchPhase::Active)
                else {
                    return Ok(None);
                };
                // sync_control_hud advances this instance on the room clock, including
                // the current stage's tag writers and the selector's history window.
                super::objective_registration::request_placement(
                    &mut hud.mode,
                    ecs,
                    hud.subject,
                    candidates,
                    sender,
                    controller,
                )
            },
        )
    }

    #[cfg(test)]
    pub(crate) fn control_mode_snapshot(&self) -> Option<&crate::script_init::Snapshot> {
        self.world.get_resource::<ControlHud>()?.mode.snapshot()
    }

    pub(crate) fn control_hud(&self) -> Option<&ControlHudView> {
        Some(&self.world.get_resource::<ControlHud>()?.view)
    }

    pub(crate) fn control_body_phase_publications(&self) -> &[RoomPublication] {
        self.world
            .get_resource::<ControlHud>()
            .map_or(&[], |hud| hud.body_phase_publication.as_slice())
    }

    pub(crate) fn set_control_assembly_seconds(&mut self, seconds: u32) {
        if let Some(mut hud) = self.world.get_resource_mut::<ControlHud>() {
            hud.assembly_seconds = seconds;
        }
    }

    pub(crate) fn sync_control_hud(&mut self, now: Duration) -> io::Result<()> {
        let Some(PvpObjectiveRuntime::Control(round)) = self.pvp_objective() else {
            return Ok(());
        };
        let ended = round.continuing_round_ended_at;
        if !self.world.contains_resource::<ControlHud>() {
            return Ok(());
        }
        let deadlines = self.world.resource_scope(
            |ecs, mut hud: bevy_ecs::change_detection::Mut<'_, ControlHud>| {
                let mut world = RoomScriptWorld::new(ecs, hud.subject).with_viewer_team(-1);
                hud.advance_mode_clock(now, ended, &mut world)
            },
        )?;
        let Some(PvpObjectiveRuntime::Control(round)) = self.pvp_objective_mut() else {
            return Ok(());
        };
        if let Some((summary, setup)) = deadlines {
            round.apply_intermission(summary, setup, now.as_secs_f64());
        }
        let mut input = Inputs::from(&*round);
        let pending = round.handoff.is_some();
        self.world.resource_scope(
            |ecs, mut hud: bevy_ecs::change_detection::Mut<'_, ControlHud>| {
                let hud = &mut *hud;
                input.assembly_seconds = hud.assembly_seconds;
                let mut world = RoomScriptWorld::new(ecs, hud.subject).with_viewer_team(-1);
                if hud.input == input
                    && hud.view.phase.slowing == hud.slow_active()
                    && hud.mode.resolved_variable(MODE_ROOT_INSTANCE, ROUND_NUMBER)
                        == Some(hud.view.round_number.clone())
                {
                    return Ok(());
                }
                let mut next_body_phase = hud.body_phase_publication.clone();
                if hud.input != input {
                    for (id, value) in input.score_variables() {
                        hud.mode
                            .set_instance_variable(MODE_ROOT_INSTANCE, id, value, &mut world)
                            .map_err(io::Error::other)?;
                    }
                    if input.stage != hud.input.stage {
                        hud.mode
                            .set_instance_variable(
                                MODE_ROOT_INSTANCE,
                                STAGE,
                                Value::Integer(input.stage as i64),
                                &mut world,
                            )
                            .map_err(io::Error::other)?;
                    }
                    hud.mode.run_now(&mut world).map_err(io::Error::other)?;
                    if hud.input.publication_inputs() != input.publication_inputs() {
                        let mut publications = hud.owner.sample(
                            ecs,
                            hud.subject,
                            &mut hud.mode,
                            &mut hud.points,
                            input.owner,
                            input.phase,
                        )?;
                        let world = RoomScriptWorld::new(ecs, hud.subject).with_viewer_team(-1);
                        let phase = hud.phase.sample(&mut hud.mode, world, input)?;
                        next_body_phase = phase.body;
                        publications.extend(phase.hud);
                        hud.mode
                            .reconcile_room_publications(
                                &publications,
                                &mut RoomScriptWorld::new(ecs, hud.subject).with_viewer_team(-1),
                            )
                            .map_err(io::Error::other)?;
                    }
                }
                let mut world = RoomScriptWorld::new(ecs, hud.subject).with_viewer_team(-1);
                let phase_view = hud.phase.view(&hud.mode)?;
                let next_view = view(
                    &mut hud.mode,
                    [hud.progress_stack, hud.point_stack],
                    &hud.score_publishers,
                    &hud.round_number,
                    &hud.owner,
                    (phase_view, &hud.stage),
                    &mut world,
                )?;
                if next_body_phase != hud.body_phase_publication {
                    let mut players = ecs.query::<&mut crate::game_combat::PlayerBodyState>();
                    for mut player in players.iter_mut(ecs) {
                        if let Some(body) = player.runtime.as_mut() {
                            body.reconcile_mode_publications(next_body_phase.as_slice())
                                .map_err(io::Error::other)?;
                        }
                    }
                }
                hud.body_phase_publication = next_body_phase;
                hud.view = next_view;
                hud.input = input;
                Ok::<_, io::Error>(())
            },
        )?;
        let phase = &self.world.resource::<ControlHud>().view.phase;
        let scale = if phase.slowing {
            crate::script_expr::to_float(&phase.round_end_scale)
        } else {
            1.0
        };
        if let Some(PvpObjectiveRuntime::Control(round)) = self.pvp_objective_mut() {
            round.movement_scale = scale;
        }
        if pending {
            let hud = self.world.resource::<ControlHud>();
            let root = hud
                .mode
                .snapshot()
                .and_then(|snapshot| snapshot.instances.get(&MODE_ROOT_INSTANCE))
                .ok_or_else(|| io::Error::other("missing Control mode root"))?;
            let mut retain = false;
            for gate in hud.overtime_gates {
                let state = root
                    .states
                    .get(&gate)
                    .filter(|state| state.active)
                    .ok_or_else(|| io::Error::other("inactive Control overtime gate"))?;
                let crate::script_init::StateKind::BooleanSwitch(eligible) = state.kind else {
                    return Err(io::Error::other("invalid Control overtime gate"));
                };
                retain |= eligible;
            }
            if let Some(PvpObjectiveRuntime::Control(round)) = self.pvp_objective_mut() {
                if let Some(fuse) = round.handoff.take().filter(|_| retain) {
                    round.fuse = fuse;
                    round.overtime = true;
                }
            }
        }
        Ok(())
    }
}

// Admit the two owner/score watches without running the unmounted timer actions.
// Read their current branches, never the delayed reset of the old owner's flag.
fn overtime_gates(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<[u16; 2]> {
    use super::cart_progress::push_block::linked;
    let mut pairs = graph.entries.iter().flatten().filter_map(|&pos| {
        let entry = graph.node(pos)?;
        if entry.class != "STUStatescriptEntry" || !entry.runs_on_server() {
            return None;
        }
        let watch = |id| {
            let mut matches = entry_children(graph, entry).filter(|node| {
                if node.class != "STUStatescriptStateBooleanSwitch" {
                    return false;
                }
                let Some(write) = linked(graph, node, "m_trueSubgraphPlug", "m_inPlug") else {
                    return false;
                };
                write.class == "STUStatescriptActionSetVar"
                    && write
                        .field("m_out_Var")
                        .and_then(|field| script_expr::dynamic(field).ok().flatten())
                        == Some(Variable {
                            scope: Scope::Instance,
                            id,
                        })
            });
            matches.next().filter(|_| matches.next().is_none())
        };
        Some((entry, watch(0x1b3e)?, watch(0x1b3f)?))
    });
    let (entry, first, second) = pairs
        .next()
        .filter(|_| pairs.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique Control overtime gates"))?;
    nodes.extend([entry.pos, first.pos, second.pos]);
    let state = |node: &Node| {
        node.state
            .ok_or_else(|| io::Error::other("missing overtime switch state"))
    };
    Ok([state(first)?, state(second)?])
}

pub(crate) fn mount(
    ecs: &mut EcsWorld,
    graphs: &Arc<GraphStore>,
    map: &GameMap,
    round: &mut ControlRound,
    custom_rules: Option<&CustomModeRules>,
) -> io::Result<()> {
    let graph = graphs
        .mode_scripts(map.mode_guid)
        .and_then(|scripts| scripts.graph)
        .and_then(|graph| graphs.graph(graph))
        .ok_or_else(|| io::Error::other("missing Control mode graph"))?;
    let (progress_stack, mut nodes) =
        binding(graph).ok_or_else(|| io::Error::other("missing authored Control HUD bindings"))?;
    let point = objective_stack(graph, CURRENT_POINT)?;
    let point_stack = point
        .state
        .ok_or_else(|| io::Error::other("missing Control current point state number"))?;
    nodes.insert(point.pos);
    let score_publishers = ScorePublishers::bind(graph, &mut nodes)?;
    let round_number = RoundNumberPublisher::bind(graph, &mut nodes)?;
    let mut defaults = Variables::new();
    let owner = OwnerPublisher::bind(graph, &mut nodes, &mut defaults)?;
    let overtime_gates = overtime_gates(graph, &mut nodes)?;
    let (mut phase, phase_receiver) = PhaseHud::bind(graph, graphs, &mut nodes)?;
    // Both waits must start on the same continuing-round branch.
    let mut branches = graph.nodes.iter().filter(|parent| {
        parent.runs_on_server()
            && parent.class == "STUStatescriptState"
            && [phase.slow_wait, round_number.setup_wait]
                .into_iter()
                .all(|raw| {
                    phase::linked_states(graph, parent, "m_subgraphPlug")
                        .any(|node| node.state == Some(raw))
                })
    });
    if branches.next().is_none() || branches.next().is_some() {
        return Err(io::Error::other(
            "missing unique Control intermission branch",
        ));
    }
    let stage = StageHud::bind(graph, &mut nodes)?;
    let selection = StageSelection::bind(graph, &mut nodes)?;
    nodes.extend(spawn_candidate_nodes(graph, graphs)?);
    let mut receivers = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptEntryGameMessage"
                && node.literal_game_message_id() == Some(POINT_REGISTRATION)
        });
    let receiver = receivers
        .next()
        .filter(|_| receivers.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique Control point registration entry"))?;
    nodes.extend(receiver_nodes(graph, receiver));
    let mut input = Inputs::from(&*round);
    let mut root = Root::scoped(MODE_ROOT_INSTANCE, graph.index, Arc::new(nodes));
    root.variables.extend(input.score_variables());
    root.variables.extend(defaults);
    root.variables.insert(ROUND_NUMBER.id, Value::Integer(0));
    if !ecs.contains_resource::<ScriptEnvResource>() {
        ecs.insert_resource(ScriptEnvResource::new(Arc::clone(graphs), map.mode_guid));
    }
    ecs.init_resource::<RoomStartupScripts>();
    let registrations = point_registrations(ecs, graphs, map, &owner);
    ecs.remove_resource::<RoomStartupScripts>();
    let (registrations, points) = registrations?;
    let mut rules = Variables::from([(
        super::SETTING_CAPTURE_SPEED,
        Value::Float(round.capture_scale),
    )]);
    rules.extend(selection.input(
        graphs.mode_ruleset_value(map.mode_guid, 0, selection.rule()),
        custom_rules,
    ));
    let subject = ecs
        .spawn((
            RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            },
            RoomPublicationRules(rules),
        ))
        .id();
    let result = (|| {
        let mut world = RoomScriptWorld::new(ecs, subject).with_viewer_team(-1);
        let mut mode = Component::start_with_public_schema(
            Arc::clone(graphs),
            GAME_MODE_ENTITY,
            Variables::new(),
            vec![root, phase_receiver],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .map_err(io::Error::other)?;
        let selected = selection.initial_stage(&mode, round.stages.len())?;
        if custom_rules.is_some() || selected.is_some() {
            round.fixed_stage = selected;
        }
        input.stage = round.stage();
        if selected.is_none() {
            // The default branch still takes its stage from the compatibility round.
            mode.set_instance_variable(
                MODE_ROOT_INSTANCE,
                STAGE,
                Value::Integer(input.stage as i64),
                &mut world,
            )
            .map_err(io::Error::other)?;
        }
        for (source, message) in registrations {
            if mode
                .queue_placement_message_from(source, message)
                .map_err(io::Error::other)?
                != 1
            {
                return Err(io::Error::other(
                    "Control point registration was not queued",
                ));
            }
        }
        mode.advance_frame(1, &mut world)
            .map_err(io::Error::other)?;
        let registered = mode.resolved_variable(
            MODE_ROOT_INSTANCE,
            Variable {
                scope: Scope::Instance,
                id: POINTS,
            },
        );
        if !matches!(
            registered,
            Some(Value::Array(ref points))
                if points.len() == round.stages.len()
                    && points.iter().zip(&round.stages).all(|(point, stage)|
                        *point == Value::Entity(MAP_ENTITY_BIT | stage.point.placeable))
        ) {
            return Err(io::Error::other(
                "mode registered an invalid Control point table",
            ));
        }
        // Start the placement and scoring publishers after registration.
        for state in [point_stack, round_number.stack]
            .into_iter()
            .chain(score_publishers.states())
        {
            mode.set_host_state_active(MODE_ROOT_INSTANCE, state, true, &mut world)
                .map_err(io::Error::other)?;
        }
        stage.start(&mut mode, &mut world)?;
        owner.start(&mut mode, &mut world)?;
        mode.run_now(&mut world).map_err(io::Error::other)?;
        let publications = phase.sample(&mut mode, world, input)?;
        let mut world = RoomScriptWorld::new(ecs, subject).with_viewer_team(-1);
        mode.reconcile_room_publications(&publications.hud, &mut world)
            .map_err(io::Error::other)?;
        let phase_view = phase.view(&mode)?;
        let view = view(
            &mut mode,
            [progress_stack, point_stack],
            &score_publishers,
            &round_number,
            &owner,
            (phase_view, &stage),
            &mut world,
        )?;
        Ok(ControlHud {
            subject,
            mode,
            progress_stack,
            point_stack,
            score_publishers,
            round_number,
            owner,
            overtime_gates,
            phase,
            body_phase_publication: publications.body,
            stage,
            assembly_seconds: 0,
            points,
            clock: clock::ModeClock::default(),
            input,
            view,
        })
    })();
    match result {
        Ok(hud) => {
            ecs.insert_resource(hud);
            Ok(())
        }
        Err(error) => {
            ecs.despawn(subject);
            Err(error)
        }
    }
}

type PointRegistrations = (Vec<(u32, RoomMessage)>, BTreeMap<u32, PointOwner>);

fn point_registrations(
    ecs: &mut EcsWorld,
    graphs: &Arc<GraphStore>,
    map: &GameMap,
    owner: &OwnerPublisher,
) -> io::Result<PointRegistrations> {
    let mut sources = BTreeSet::new();
    let mut points = BTreeMap::new();
    for objective in map
        .objectives
        .iter()
        .filter(|row| row.kind == "control point")
    {
        let (Some(placeable), Some(binding)) = (
            objective.placeable,
            objective.initialization_script.as_ref(),
        ) else {
            return Err(io::Error::other(
                "Control point is missing its placement or startup binding",
            ));
        };
        let entity = MAP_ENTITY_BIT | placeable;
        if !sources.insert(entity) {
            return Err(io::Error::other("duplicate Control point placement"));
        }
        ecs.resource_mut::<PlacementAreas>()
            .add_tags(entity, &objective.target_tags);
        let graph = graphs
            .graph(binding.graph)
            .ok_or_else(|| io::Error::other("missing Control point graph"))?;
        let mut nodes = startup_message_nodes(graph, POINT_REGISTRATION)
            .ok_or_else(|| io::Error::other("missing unique Control point startup message path"))?;
        let receiver = PointOwner::bind(graph, owner, &mut nodes)?;
        // The VM's normal policy allows the unresolved radius expression to
        // yield null. Its output is independent of the registration parameter.
        let mut vm = start_placement_vm(
            ecs,
            graphs,
            objective,
            entity,
            Variables::new(),
            Root::scoped(POINT_INSTANCE, graph.index, Arc::new(nodes)),
            false,
        )?;
        let snapshot = vm
            .snapshot()
            .ok_or_else(|| io::Error::other("missing Control point startup snapshot"))?;
        if !snapshot.diagnostics.is_empty()
            || snapshot.tolerated_unknowns.iter().any(|diagnostic| {
                !matches!(
                    &diagnostic.issue,
                    Issue::Expression(script_expr::EvalError::UnsupportedConfig(class))
                        if class == crate::schema::classes::CONTROL_HUD_BRANCH_STATE
                )
            })
        {
            return Err(io::Error::other(format!(
                "Control point startup {entity:#010x}: {:?}, tolerated: {:?}",
                snapshot.diagnostics, snapshot.tolerated_unknowns
            )));
        }
        vm.set_unknowns_policy(UnknownsPolicy::Refuse);
        points.insert(
            entity,
            PointOwner {
                vm,
                position: objective.position,
                receiver,
            },
        );
    }
    let inbox = std::mem::take(&mut ecs.resource_mut::<RoomStartupScripts>().mode_inbox);
    if inbox.len() != sources.len()
        || inbox.iter().any(|(source, message)| {
            !sources.remove(source)
                || message.id != POINT_REGISTRATION
                || !matches!(message.parameters.get(&SUBMAP_NAME), Some(Value::Asset(name)) if *name != 0)
        })
    {
        return Err(io::Error::other("incomplete Control point placement registrations"));
    }
    Ok((inbox, points))
}

fn startup_message_nodes(graph: &Graph, topic: u64) -> Option<BTreeSet<u16>> {
    let mut paths = graph.entries.iter().flatten().filter_map(|&pos| {
        let mut node = graph.node(pos)?;
        if node.class != "STUStatescriptEntry" {
            return None;
        }
        let mut path = BTreeSet::new();
        while node.runs_on_server() && path.insert(node.pos) {
            if node.class == "STUStatescriptActionSendGameMessage"
                && node.literal_game_message_id() == Some(topic)
            {
                return Some(path);
            }
            let mut links = node.links("m_outPlug");
            let (next, "m_inPlug") = links.next()? else {
                return None;
            };
            if links.next().is_some() {
                return None;
            }
            node = graph.node(next?)?;
        }
        None
    });
    paths.next().filter(|_| paths.next().is_none())
}

fn binding(graph: &Graph) -> Option<(u16, BTreeSet<u16>)> {
    let mut entries = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|node| node.runs_on_server() && node.class == "STUStatescriptEntry");
    let (publisher_entry, progress, goal) = entries.clone().find_map(|entry| {
        let publisher = |id| {
            entry_children(graph, entry).find(|node| {
                node.class == crate::schema::classes::OBJECTIVE_GOAL_BINDING
                    && node.field("m_values[0].m_identifier").and_then(asset_guid) == Some(id)
            })
        };
        Some((
            entry,
            publisher(PROGRESS_IDENTIFIER)?,
            publisher(GOAL_IDENTIFIER)?,
        ))
    })?;
    let output = script_expr::dynamic(progress.field("m_values[0].m_value")?)
        .ok()
        .flatten()
        .filter(|variable| variable.scope == Scope::Instance)?;
    let (stack_entry, stack) = entries.find_map(|entry| {
        let stack = entry_children(graph, entry).find(|node| {
            node.class == "STUStatescriptStateStack"
                && node.is_networked()
                && node
                    .field("m_out_Var")
                    .and_then(|field| script_expr::dynamic(field).ok().flatten())
                    == Some(output)
        })?;
        Some((entry, stack))
    })?;
    let mut nodes = BTreeSet::from([
        stack_entry.pos,
        stack.pos,
        publisher_entry.pos,
        progress.pos,
        goal.pos,
    ]);
    if let Some((entry, publisher)) = appearance_provider(graph) {
        nodes.extend([entry, publisher]);
    }
    Some((stack.state?, nodes))
}

fn appearance_provider(graph: &Graph) -> Option<(u16, u16)> {
    let mut paths = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|node| node.runs_on_server() && node.class == "STUStatescriptEntry")
        .flat_map(|entry| {
            entry_children(graph, entry)
                .filter(|node| {
                    node.class == crate::schema::classes::PRESENTER_BINDING_STATE
                        && node.is_networked()
                        && node.remote >= 0
                        && node.literal_game_message_id() == Some(ROOM_APPEARANCE)
                        && node
                            .field("m_target")
                            .and_then(|target| target.get("$"))
                            .and_then(serde_json::Value::as_str)
                            == Some(crate::schema::classes::OBJECTIVE_BODY_PHASE)
                })
                .map(move |node| (entry.pos, node.pos))
        });
    paths.next().filter(|_| paths.next().is_none())
}

fn entry_children<'a>(graph: &'a Graph, entry: &'a Node) -> impl Iterator<Item = &'a Node> {
    entry
        .links("m_outPlug")
        .filter(|&(_, input)| input == "m_beginPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| node.runs_on_server())
}

fn spawn_candidate_nodes(graph: &Graph, graphs: &GraphStore) -> io::Result<BTreeSet<u16>> {
    let stage = Variable {
        scope: Scope::Instance,
        id: STAGE,
    };
    let mut branches = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|entry| entry.runs_on_server() && entry.class == "STUStatescriptEntry")
        .flat_map(|entry| entry_children(graph, entry).map(move |node| (entry, node)))
        .filter(|(_, node)| {
            node.class == crate::schema::classes::SOUND_EFFECT_CALLOUT
                && node
                    .field(crate::schema::fields::ASSEMBLY_EFFECT_ASSET)
                    .and_then(|value| script_expr::dynamic(value).ok().flatten())
                    == Some(stage)
        })
        .flat_map(|(entry, stage_switch)| {
            stage_switch
                .links("m_subgraphPlug")
                .filter(|&(_, input)| input == "m_beginPlug")
                .filter_map(|(pos, _)| graph.node(pos?))
                .map(move |node| (entry, stage_switch, node))
        })
        .filter(|(_, _, node)| {
            node.runs_on_server()
                && node
                    .subscript_graph_asset()
                    .and_then(graph_asset_index)
                    .and_then(|index| graphs.graph(index))
                    .is_some_and(|child| objective_stack(child, SPAWN_CANDIDATES).is_ok())
        });
    let (entry, stage_switch, attachment) =
        branches
            .next()
            .filter(|_| branches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique Control respawn candidate branch"))?;
    let mut nodes = BTreeSet::from([entry.pos, stage_switch.pos, attachment.pos]);
    // Include each authored case writer. The attachment's respawn rule
    // publication is outside this candidate-list slice.
    for path in stage_switch.plugs().keys().filter(|path| {
        path.starts_with(crate::schema::fields::OBJECTIVE_HEADING_ASSET)
            && path[crate::schema::fields::OBJECTIVE_HEADING_ASSET.len()..].starts_with('[')
    }) {
        for node in stage_switch
            .links(path)
            .filter_map(|(pos, _)| graph.node(pos?))
        {
            nodes.extend(receiver_nodes(graph, node));
        }
    }
    Ok(nodes)
}

fn spawn_candidates(mode: &Component) -> io::Result<[Vec<u32>; 2]> {
    let Some(Value::Array(teams)) = mode.resolved_variable(MODE_ROOT_INSTANCE, SPAWN_CANDIDATES)
    else {
        return Err(io::Error::other(
            "Control respawn selector did not publish its candidates",
        ));
    };
    let [Value::Array(first), Value::Array(second)] = teams.as_slice() else {
        return Err(io::Error::other(
            "Control respawn selector did not publish two teams",
        ));
    };
    let placements = |team: &[Value]| {
        if team.is_empty() {
            return Err(io::Error::other(
                "Control respawn selector published an empty team",
            ));
        }
        team.iter()
            .map(|value| match value {
                Value::Entity(entity) if entity & MAP_ENTITY_BIT != 0 => Ok(*entity),
                _ => Err(io::Error::other(
                    "Control respawn candidate is not a map placement",
                )),
            })
            .collect()
    };
    Ok([placements(first)?, placements(second)?])
}

impl ScorePublishers {
    fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Self> {
        let (wins, wins_state) = synced_stack_binding(graph, WINS_BY_TEAM, &WINS)?;
        let (scores, scores_state) = synced_stack_binding(graph, SCORES_BY_TEAM, &SCORES)?;
        nodes.extend([wins.pos, scores.pos]);
        let mut viewer = |output| {
            let (node, state) = synced_stack_binding(graph, output, &WINS)?;
            let value = node
                .field("m_value")
                .cloned()
                .ok_or_else(|| io::Error::other("missing authored viewer score expression"))?;
            nodes.insert(node.pos);
            Ok::<_, io::Error>(ViewerScore { state, value })
        };
        Ok(Self {
            fixed: [wins_state, scores_state],
            relative: [viewer(VIEWER_WINS[0])?, viewer(VIEWER_WINS[1])?],
        })
    }

    fn states(&self) -> impl Iterator<Item = u16> + '_ {
        self.fixed
            .into_iter()
            .chain(self.relative.iter().map(|score| score.state))
    }

    fn for_team(
        &self,
        mode: &Component,
        world: &mut RoomScriptWorld<'_>,
        team: i8,
    ) -> io::Result<[Value; 2]> {
        let mut viewer = RoomScriptWorld::new(world.world, world.subject).with_viewer_team(team);
        let mut evaluate = |score: &ViewerScore| {
            let value = mode
                .evaluate_state_config(MODE_ROOT_INSTANCE, score.state, &score.value, &mut viewer)
                .map_err(io::Error::other)?;
            if matches!(value, Value::Integer(_) | Value::Float(_)) {
                return Ok(value);
            }
            Err(io::Error::other("Control viewer score is not numeric"))
        };
        Ok([evaluate(&self.relative[0])?, evaluate(&self.relative[1])?])
    }
}

impl RoundNumberPublisher {
    fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Self> {
        let (publisher, stack) = synced_stack_binding(graph, ROUND_NUMBER, &[ROUND_NUMBER.id])?;
        let mut writers = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptActionSetVar"
                && node
                    .field("m_out_Var")
                    .and_then(|field| script_expr::dynamic(field).ok().flatten())
                    == Some(ROUND_NUMBER_INPUT)
        });
        let writer = writers
            .next()
            .filter(|_| writers.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique Control round number writer"))?;
        let mut waits = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptStateWait"
                && node
                    .links("m_onFinishedPlug")
                    .any(|(target, _)| target == Some(writer.pos))
        });
        let wait = waits
            .next()
            .filter(|_| waits.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique Control round number wait"))?;
        let state = wait
            .state
            .ok_or_else(|| io::Error::other("missing Control round number wait state"))?;
        let mut parents = graph.nodes.iter().filter(|parent| {
            parent.class == "STUStatescriptStateWait"
                && parent.runs_on_server()
                && phase::linked_states(graph, parent, "m_subgraphPlug")
                    .any(|child| child.pos == wait.pos)
        });
        let parent = parents
            .next()
            .filter(|_| parents.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique Control intermission wait"))?;
        let setup_wait = parent
            .state
            .ok_or_else(|| io::Error::other("missing Control intermission state"))?;
        nodes.extend([publisher.pos, parent.pos, wait.pos, writer.pos]);
        Ok(Self {
            stack,
            wait: state,
            setup_wait,
        })
    }
}

fn synced_stack_binding<'graph>(
    graph: &'graph Graph,
    output: Variable,
    inputs: &[u32],
) -> io::Result<(&'graph Node, u16)> {
    let node = objective_stack(graph, output)?;
    let synchronized = |id, scope| {
        graph
            .sync_vars
            .iter()
            .any(|slot| slot.0 == Some(id) && slot.1 == scope)
    };
    node.state
        .filter(|_| synchronized(output.id, 1) && inputs.iter().all(|&id| synchronized(id, 0)))
        .map(|state| (node, state))
        .ok_or_else(|| io::Error::other(format!("invalid Control stack binding {output:?}")))
}

fn view(
    mode: &mut Component,
    [progress_stack, point_stack]: [u16; 2],
    score: &ScorePublishers,
    round_number: &RoundNumberPublisher,
    owner: &OwnerPublisher,
    (phase, stage): (PhaseHudView, &StageHud),
    world: &mut RoomScriptWorld<'_>,
) -> io::Result<ControlHudView> {
    let mut publication = |id| {
        let (registered, value) = mode
            .code_value(id, Value::Null, world)
            .map_err(io::Error::other)?;
        if registered && matches!(value, Value::Integer(_) | Value::Float(_)) {
            return Ok(value);
        }
        Err(io::Error::other(format!(
            "missing Control HUD value {id:#x}"
        )))
    };
    let progress = publication(PROGRESS_IDENTIFIER)?;
    let goal = publication(GOAL_IDENTIFIER)?;
    let snapshot = mode
        .snapshot()
        .ok_or_else(|| io::Error::other("missing Control HUD snapshot"))?;
    if !snapshot.diagnostics.is_empty() {
        return Err(io::Error::other(format!(
            "Control HUD graph diagnostics: {:?}",
            snapshot.diagnostics,
        )));
    }
    let root = snapshot
        .instances
        .get(&MODE_ROOT_INSTANCE)
        .ok_or_else(|| io::Error::other("missing Control HUD mode instance"))?;
    let current_point = mode
        .resolved_variable(MODE_ROOT_INSTANCE, CURRENT_POINT)
        .filter(|value| matches!(value, Value::Entity(_)))
        .ok_or_else(|| io::Error::other("Control current point stack did not select an entity"))?;
    let input = |id| {
        mode.resolved_variable(
            MODE_ROOT_INSTANCE,
            Variable {
                scope: Scope::Instance,
                id,
            },
        )
        .ok_or_else(|| io::Error::other(format!("missing Control HUD input {id:#x}")))
    };
    let score_array = |variable| {
        mode.resolved_variable(MODE_ROOT_INSTANCE, variable)
            .filter(|value| matches!(value, Value::Array(values) if values.len() == 2))
            .ok_or_else(|| io::Error::other(format!("missing Control HUD array {variable:?}")))
    };
    let observer_wins = |variable| {
        mode.resolved_variable(MODE_ROOT_INSTANCE, variable)
            .filter(|value| matches!(value, Value::Integer(_) | Value::Float(_)))
            .ok_or_else(|| io::Error::other(format!("missing Control viewer score {variable:?}")))
    };
    Ok(ControlHudView {
        progress,
        goal,
        progress_stack: active_stack(root, progress_stack)?,
        current_point,
        points: input(POINTS)?,
        stage: input(STAGE)?,
        point_stack: active_stack(root, point_stack)?,
        wins_by_team: score_array(WINS_BY_TEAM)?,
        scores_by_team: score_array(SCORES_BY_TEAM)?,
        score_inputs: WINS
            .into_iter()
            .chain(SCORES)
            .map(|id| input(id).map(|value| (id, value)))
            .collect::<io::Result<_>>()?,
        score_stacks: [
            active_stack(root, score.fixed[0])?,
            active_stack(root, score.fixed[1])?,
            active_stack(root, score.relative[0].state)?,
            active_stack(root, score.relative[1].state)?,
        ],
        viewer_wins: [
            score.for_team(mode, world, 0)?,
            score.for_team(mode, world, 1)?,
            [
                observer_wins(VIEWER_WINS[0])?,
                observer_wins(VIEWER_WINS[1])?,
            ],
        ],
        round_number: mode
            .resolved_variable(MODE_ROOT_INSTANCE, ROUND_NUMBER)
            .filter(|value| matches!(value, Value::Integer(_) | Value::Float(_)))
            .ok_or_else(|| io::Error::other("missing Control round number"))?,
        round_number_input: input(ROUND_NUMBER.id)?,
        round_number_stack: active_stack(root, round_number.stack)?,
        owner: owner.view(mode, root)?,
        phase,
        stage_hud: stage.view(mode, root, world)?,
        spawn_candidates: spawn_candidates(mode)?,
    })
}
