//! Run the placed objective registrations and the mode's objective HUD states.

mod body_phase;
mod capture_credit;
mod capture_reset;
mod capture_setup;
mod final_music;
mod handoff_feedback;
mod objective_goal;
mod objective_hud;
mod opening_guidance;
mod respawn_candidates;
mod route_gates;

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
    time::Duration,
};

use bevy_ecs::{resource::Resource, world::World as EcsWorld};

use self::{
    body_phase::{BodyPhase, RoundEndedView},
    capture_credit::{CaptureCompletion, CaptureCredit},
    capture_reset::CaptureReset,
    capture_setup::CaptureSetup,
    final_music::{FinalMusic, FinalMusicView},
    handoff_feedback::HandoffFeedback,
    objective_hud::{ObjectiveHud, POINT_PROGRESS},
    opening_guidance::{OpeningGuidance, OpeningGuidanceView},
    respawn_candidates::RespawnCandidates,
};
pub(super) use self::{
    objective_goal::HUD_GOAL,
    objective_hud::{HUD_PROGRESS, ObjectiveHudView},
    respawn_candidates::request_placement,
};
use super::{
    MatchPhase, PvpObjectiveRuntime,
    cart_progress::{CartPublications, CartPublisher},
};
use crate::{
    game_combat::{RoomScriptRequest, RoomSimulation},
    game_content::{GameMap, MapObjective},
    room_membership::ModeFacts,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{
            RoomPlacementScriptVariables, RoomPublicationSubject, RoomStartupScripts,
            ScriptEnvResource,
        },
    },
    script_expr::{self, EmptyContext, Scope, Variable},
    script_graph::{Graph, GraphStore, Node, asset_guid},
    script_init::{
        Component, FrameAction, Instance, MAX_INIT_WORK, RoomPublication, Root, StateKind,
    },
    script_runtime::FRAME_MS,
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

const REGISTRATION: u64 = 0x0240_0000_0000_0813;
const REGISTERED_OBJECTIVES: u32 = 0x3058;
const CURRENT_OBJECTIVE: Variable = Variable {
    scope: Scope::Instance,
    id: 0x2937,
};
const ACTIVE_CART: Variable = Variable {
    scope: Scope::Instance,
    id: 0x4f21,
};
const HUD_CART: u64 = 0x0d80_0000_0000_3267;
const KIND: u32 = 0x2931;
const SECTION: u32 = 0x2934;
pub(super) const ATTACKING_TEAM: u32 = 0x2a2b;
const SECONDS: u32 = 0x2938;
const CART: u32 = 0x088e;
pub(super) const LIVE_SCORE: Variable = Variable {
    scope: Scope::Entity,
    id: 0x09c3,
};
const LIVE_SCORE_INPUT: Variable = Variable {
    scope: Scope::Instance,
    id: LIVE_SCORE.id,
};
pub(super) const MODE_ROOT_INSTANCE: u16 = 1;

#[derive(Resource)]
struct ObjectiveRegistration {
    mode: Component,
    input: ObjectiveInput,
    states: ObjectiveStates,
    view: TimedObjectives,
    checkpoints: BTreeMap<u32, Variables>,
    capture_point_graphs: BTreeMap<u32, u32>,
    capture_outline_graphs: BTreeMap<u32, u32>,
    capture_setup: Option<CaptureSetup>,
    body_phase_publication: Option<RoomPublication>,
}

#[derive(Clone, Copy, PartialEq)]
struct ObjectiveInput {
    section: usize,
    phase: MatchPhase,
    winner: Option<u8>,
    attacking_team: u8,
    completed: usize,
    point: Option<(u32, f64)>,
    battle_clock: Option<f64>,
}

impl ObjectiveInput {
    fn score(self) -> Value {
        Value::Array(
            (0..2)
                .map(|team| {
                    Value::Integer(if team == self.attacking_team {
                        self.completed as i64
                    } else {
                        0
                    })
                })
                .collect(),
        )
    }
}

pub(crate) struct TimedObjectives {
    pub(crate) goals: Vec<Value>,
    pub(crate) current: Value,
    pub(crate) section: Value,
    pub(crate) cart: Value,
    pub(crate) stacks: [ObjectiveStack; 2],
    pub(crate) publisher: u16,
    pub(crate) frame_actions: Vec<FrameAction>,
    pub(crate) hud: ObjectiveHudView,
    pub(crate) score: Value,
    pub(crate) score_stack: Option<ObjectiveStack>,
    pub(crate) final_music: Option<FinalMusicView>,
    pub(crate) opening_guidance: Option<OpeningGuidanceView>,
    pub(crate) body_phase: Option<u16>,
    pub(crate) spawn_candidates: Option<[Vec<u32>; 2]>,
    pub(super) round_ended: Option<RoundEndedView>,
}

pub(crate) struct ObjectiveStack {
    pub(crate) state: u16,
    pub(crate) top: bool,
    pub(crate) under: bool,
}

impl TimedObjectives {
    pub(crate) fn respawn_placements(&self) -> impl Iterator<Item = u32> + '_ {
        self.spawn_candidates.iter().flatten().flatten().copied()
    }
}

struct ObjectiveStates {
    spawn_candidates: Option<RespawnCandidates>,
    body_phase: Option<BodyPhase>,
    selector: u16,
    cart: u16,
    publisher: u16,
    refresh_action: u16,
    hud: ObjectiveHud,
    score_stack: Option<u16>,
    cart_publisher: Option<CartPublisher>,
    final_music: Option<FinalMusic>,
    opening_guidance: Option<OpeningGuidance>,
    handoff_feedback: Option<HandoffFeedback>,
    capture_credit: Option<CaptureCredit>,
}

impl RoomSimulation {
    pub(crate) fn timed_objectives(&self) -> Option<&TimedObjectives> {
        Some(&self.world.get_resource::<ObjectiveRegistration>()?.view)
    }

    pub(crate) fn timed_body_phase_publications(&self) -> Option<&[RoomPublication]> {
        Some(
            self.world
                .get_resource::<ObjectiveRegistration>()?
                .body_phase_publication
                .as_slice(),
        )
    }

    pub(crate) fn sync_timed_objective(&mut self, frame: u32, now: Duration) -> io::Result<()> {
        let changed_cart = self.sync_cart_progress()?;
        let Some(goal_count) = self.timed_objectives().map(|view| view.goals.len()) else {
            return Ok(());
        };
        if let Some((round, input)) = self
            .pvp_objective()
            .and_then(|round| objective_input(round, goal_count, now).map(|input| (round, input)))
        {
            let completion = self
                .world
                .get_resource::<ObjectiveRegistration>()
                .filter(|registration| registration.states.capture_credit.is_some())
                .and_then(|registration| {
                    CaptureCompletion::sample(
                        round,
                        registration.input,
                        self.spatial_frame(),
                        frame,
                    )
                });
            let requests =
                update_objective(&mut self.world, input, frame, changed_cart, completion)?;
            self.settle_placement_requests(GAME_MODE_ENTITY, requests, frame, now)
                .map_err(io::Error::other)?;
        }
        if let Some((phase, winner, position, drive_window)) = self
            .cart_progress()
            .and_then(|_| self.pvp_objective()?.escort_round())
            .map(|round| {
                (
                    round.phase,
                    round.winner,
                    round.pose().position,
                    round.cart_drive_window(now.as_secs_f64()),
                )
            })
        {
            let publications = cart_publications(&mut self.world, phase, winner)?;
            self.reconcile_cart_activation(
                frame,
                now,
                position,
                &publications,
                drive_window,
                false,
            )?;
            let gates = self.cart_gate_publications()?;
            let sample_placements = self
                .world
                .contains_resource::<super::route_gate_effects::RouteGateEffects>()
                || self
                    .world
                    .contains_resource::<super::route_gate_doors::RouteGateDoors>();
            let placements =
                self.world.resource_scope(
                    |ecs,
                     mut registration: bevy_ecs::change_detection::Mut<
                        '_,
                        ObjectiveRegistration,
                    >| {
                        route_gates::reconcile(
                            ecs,
                            &mut registration.mode,
                            &gates,
                            sample_placements,
                        )
                    },
                )?;
            self.step_route_gate_doors(now, &placements)?;
            self.step_route_gate_effects(frame, now, &placements)?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::pvp_mode) fn mode_gate_publications(
        &mut self,
    ) -> io::Result<Vec<crate::script_init::RoomPublication>> {
        self.world.resource_scope(
            |ecs, mut registration: bevy_ecs::change_detection::Mut<'_, ObjectiveRegistration>| {
                let subject = ecs
                    .spawn(RoomPublicationSubject {
                        wire: GAME_MODE_ENTITY,
                        position: None,
                    })
                    .id();
                let result = registration
                    .mode
                    .room_publications(&mut RoomScriptWorld::new(ecs, subject));
                ecs.despawn(subject);
                result.map_err(io::Error::other)
            },
        )
    }

    pub(crate) fn checkpoint_initial_variables(&self, entity: u32) -> Option<&Variables> {
        self.world
            .get_resource::<ObjectiveRegistration>()?
            .checkpoints
            .get(&entity)
    }

    pub(crate) fn capture_point_graph(&self, entity: u32) -> Option<u32> {
        self.world
            .get_resource::<ObjectiveRegistration>()?
            .capture_point_graphs
            .get(&entity)
            .copied()
    }

    pub(crate) fn capture_outline_graph(&self, entity: u32) -> Option<u32> {
        self.world
            .get_resource::<ObjectiveRegistration>()?
            .capture_outline_graphs
            .get(&entity)
            .copied()
    }

    pub(crate) fn prepared_outline_lock(&self, entity: u32, point: u32) -> Option<bool> {
        self.world
            .get_resource::<ObjectiveRegistration>()?
            .capture_setup
            .as_ref()?
            .outline_lock(entity, point)
    }
}

pub(super) fn cart_publications(
    ecs: &mut EcsWorld,
    phase: MatchPhase,
    winner: Option<u8>,
) -> io::Result<CartPublications> {
    let peak_distance = super::cart_progress::peak_distance(ecs);
    ecs.resource_scope(
        |ecs, mut registration: bevy_ecs::change_detection::Mut<'_, ObjectiveRegistration>| {
            let registration = &mut *registration;
            let Some(publisher) = &registration.states.cart_publisher else {
                return Ok(CartPublications::default());
            };
            let active =
                phase == MatchPhase::Active && matches!(registration.view.cart, Value::Entity(_));
            let subject = ecs
                .spawn(RoomPublicationSubject {
                    wire: GAME_MODE_ENTITY,
                    position: None,
                })
                .id();
            let mut settlement = Vec::new();
            let result = publisher.sample(
                &mut registration.mode,
                MODE_ROOT_INSTANCE,
                active,
                (phase, winner),
                peak_distance,
                &mut RoomScriptWorld::new(ecs, subject).with_placement_dispatches(&mut settlement),
            );
            ecs.despawn(subject);
            Ok(CartPublications {
                active: result?,
                settlement,
            })
        },
    )
}

pub(crate) fn mount(
    ecs: &mut EcsWorld,
    graphs: &Arc<GraphStore>,
    map: &GameMap,
    round: Option<&PvpObjectiveRuntime>,
) -> io::Result<()> {
    // A map can carry objectives that were not selected for this room.
    if map.payload_route.is_none() && map.capture_course.is_none() {
        return Ok(());
    }
    let Some(round) = round else {
        return Ok(());
    };
    let capture = match round {
        PvpObjectiveRuntime::Assault(capture) => Some(capture),
        PvpObjectiveRuntime::Hybrid(hybrid) => Some(&hybrid.capture),
        PvpObjectiveRuntime::Escort(_) => None,
        PvpObjectiveRuntime::Control(_)
        | PvpObjectiveRuntime::Deathmatch(_)
        | PvpObjectiveRuntime::Elimination(_)
        | PvpObjectiveRuntime::Ctf(_) => return Ok(()),
    };
    let route = round.escort_round().filter(|_| map.payload_route.is_some());
    let cart = route
        .and_then(|route| route.payload_placeable)
        .map(|cart| MAP_ENTITY_BIT | cart);
    let checkpoints: BTreeSet<_> = route
        .into_iter()
        .flat_map(|route| route.checkpoints.iter().map(|&(_, placeable)| placeable))
        .collect();
    let goals: BTreeSet<_> = capture
        .into_iter()
        .flat_map(|capture| capture.points.iter().map(|point| point.spec.placeable))
        .chain(checkpoints.iter().copied())
        .collect();

    let active_points = map
        .objectives
        .iter()
        .filter(|row| row.kind == "point")
        .filter_map(|row| {
            row.placeable
                .filter(|id| goals.contains(id))
                .map(|id| (MAP_ENTITY_BIT | id, row))
        });
    let capture_point_graphs = active_points
        .clone()
        .map(|(entity, row)| {
            super::presentation::capture_point_graph(graphs, &row.script_bindings)
                .map(|graph| (entity, graph.index))
                .ok_or_else(|| {
                    io::Error::other(format!(
                        "capture point {entity:#010x} has no unique attached presenter"
                    ))
                })
        })
        .collect::<io::Result<_>>()?;
    let capture_outline_graphs = active_points
        .clone()
        .filter_map(|(_, row)| row.outline.map(|outline| (MAP_ENTITY_BIT | outline, row)))
        .map(|(entity, row)| {
            super::presentation::capture_outline_graph(graphs, &row.outline_script_bindings)
                .map(|graph| (entity, graph.index))
                .ok_or_else(|| {
                    io::Error::other(format!(
                        "capture outline {entity:#010x} has no unique attached presenter"
                    ))
                })
        })
        .collect::<io::Result<_>>()?;

    let graph = graphs
        .mode_scripts(map.mode_guid)
        .and_then(|scripts| scripts.graph)
        .and_then(|graph| graphs.graph(graph))
        .ok_or_else(|| io::Error::other("missing objective registration mode graph"))?;
    let mut receivers = graph.nodes.iter().filter(|node| {
        !node.client_only
            && node.class == "STUStatescriptEntryGameMessage"
            && node.literal_game_message_id() == Some(REGISTRATION)
    });
    let receiver = receivers
        .next()
        .filter(|_| receivers.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique objective registration entry"))?;
    let selector = objective_stack(graph, CURRENT_OBJECTIVE)?;
    let cart_stack = objective_stack(graph, ACTIVE_CART)?;
    let publisher = hud_publisher(graph, cart_stack)?;
    let (presence, refresh) = hud_refresh(graph, cart_stack)?;
    let mut nodes = receiver_nodes(graph, receiver);
    let mut initial = Variables::new();
    let reset_points: Vec<_> = active_points
        .filter(|(_, row)| !row.capture_boxes.is_empty())
        .collect();
    let capture_reset = (!reset_points.is_empty())
        .then(|| CaptureReset::bind(graph, &mut nodes))
        .transpose()?;
    let mut capture_setup = reset_points
        .iter()
        .any(|(_, point)| point.outline.is_some())
        .then(|| CaptureSetup::bind(graph, &mut nodes))
        .transpose()?;
    if route.is_some() {
        route_gates::bind(graph, &mut nodes)?;
    }
    let body_phase = BodyPhase::bind(graph, &mut nodes)?;
    let opening_guidance = OpeningGuidance::bind(
        graphs,
        graph,
        &mut nodes,
        capture.is_some(),
        body_phase.as_ref().map(BodyPhase::active_root),
    )?;
    let states = ObjectiveStates {
        spawn_candidates: RespawnCandidates::bind(graph, graphs, &mut nodes)?,
        body_phase,
        selector: state_number(selector)?,
        cart: state_number(cart_stack)?,
        publisher: state_number(publisher)?,
        refresh_action: refresh.pos,
        hud: ObjectiveHud::bind(graph, &mut nodes, &mut initial)?,
        score_stack: bind_score_stack(graph, &mut nodes)?,
        final_music: FinalMusic::bind(graph, &mut nodes)?,
        opening_guidance,
        handoff_feedback: (capture.is_some() && route.is_some())
            .then(|| HandoffFeedback::bind(graph, &mut nodes))
            .transpose()?,
        capture_credit: capture
            .map(|_| CaptureCredit::bind(graph, &mut nodes))
            .transpose()?
            .flatten(),
        cart_publisher: route
            .map(|_| CartPublisher::bind(graph, &mut nodes, &mut initial))
            .transpose()?,
    };
    nodes.extend([
        selector.pos,
        cart_stack.pos,
        publisher.pos,
        presence.pos,
        refresh.pos,
    ]);
    let mut root = Root::scoped(MODE_ROOT_INSTANCE, graph.index, Arc::new(nodes));
    root.variables = initial;
    if !ecs.contains_resource::<ScriptEnvResource>() {
        ecs.insert_resource(ScriptEnvResource::new(Arc::clone(graphs), map.mode_guid));
    }
    ecs.init_resource::<RoomStartupScripts>();
    ecs.init_resource::<RoomPlacementScriptVariables>();
    let result = register(
        ecs,
        graphs,
        map,
        root,
        RegistrationTargets {
            expected: &goals,
            checkpoints: &checkpoints,
            cart,
        },
        states.opening_guidance.as_ref(),
    );
    ecs.remove_resource::<RoomStartupScripts>();
    let result = result.and_then(|(mut mode, goals, checkpoints)| {
        let input = objective_input(round, goals.len(), Duration::ZERO)
            .ok_or_else(|| io::Error::other("missing active section for registered objectives"))?;
        if let Some(route) = route {
            super::cart_progress::mount(ecs, graphs, map, route)?;
        }
        // Waypoint subscriptions start from the placement's authored variables.
        // The current mode presenter still uses the room's checkpoint-to-cart association.
        if let Some(cart) = cart {
            let mut placements = ecs.resource_mut::<RoomPlacementScriptVariables>();
            for (entity, variables) in &mut placements.0 {
                if checkpoints.contains_key(entity) {
                    variables.insert(CART, Value::Entity(cart));
                }
            }
        }
        if let Some(reset) = capture_reset {
            let mut initialized = reset.initialize(
                ecs,
                graphs,
                &mut mode,
                states.selector,
                input,
                &reset_points,
            )?;
            if let Some(setup) = &mut capture_setup {
                for (entity, point) in reset_points {
                    if let Some(variables) = initialized.remove(&entity) {
                        setup.mount(ecs, graphs, entity, point, variables)?;
                    }
                }
            }
        }
        let hud = select(ecs, &mut mode, &states, input, None, None, None)?;
        let mut body_phase_publication = None;
        if let Some(body_phase) = &states.body_phase {
            body_phase.refresh(ecs, &mut mode, input, None, &mut body_phase_publication)?;
        }
        if let Some(setup) = &mut capture_setup {
            setup.sync(ecs, &mut mode, input.phase, None)?;
        }
        let view = states.view(&mode, goals, hud, input)?;
        Ok(ObjectiveRegistration {
            mode,
            input,
            states,
            view,
            checkpoints,
            capture_point_graphs,
            capture_outline_graphs,
            capture_setup,
            body_phase_publication,
        })
    });
    match result {
        Ok(registration) => {
            ecs.insert_resource(registration);
            Ok(())
        }
        Err(error) => {
            super::cart_progress::unmount(ecs);
            ecs.remove_resource::<RoomPlacementScriptVariables>();
            Err(error)
        }
    }
}

fn objective_input(
    round: &PvpObjectiveRuntime,
    goal_count: usize,
    now: Duration,
) -> Option<ObjectiveInput> {
    let ModeFacts::Objective(section, attacking_team, _) = round.membership_objective() else {
        return None;
    };
    // At course completion the compatibility clock advances past the last goal.
    let section = section.min(goal_count.checked_sub(1)?);
    let point = match round {
        PvpObjectiveRuntime::Assault(round) => Some(round.current()),
        PvpObjectiveRuntime::Hybrid(round) if !round.escort.unlocked_objective() => {
            Some(round.capture.current())
        }
        _ => None,
    };
    let (completed, deadline) = match round {
        PvpObjectiveRuntime::Assault(round) => (round.captured, round.deadline),
        PvpObjectiveRuntime::Hybrid(round) => (
            round.capture.captured.max(round.room_stage()),
            round.escort.deadline,
        ),
        PvpObjectiveRuntime::Escort(round) => (round.room_stage(), round.deadline),
        PvpObjectiveRuntime::Control(_)
        | PvpObjectiveRuntime::Deathmatch(_)
        | PvpObjectiveRuntime::Elimination(_)
        | PvpObjectiveRuntime::Ctf(_) => return None,
    };
    let phase = round.phase();
    Some(ObjectiveInput {
        section,
        phase,
        winner: round.winner(),
        attacking_team,
        completed,
        point: point.map(|point| (MAP_ENTITY_BIT | point.spec.placeable, point.progress)),
        battle_clock: (phase == MatchPhase::Active)
            .then(|| (deadline - now.as_secs_f64()).max(0.0)),
    })
}

fn update_objective(
    ecs: &mut EcsWorld,
    input: ObjectiveInput,
    frame: u32,
    changed_cart: Option<u32>,
    completion: Option<CaptureCompletion>,
) -> io::Result<Vec<RoomScriptRequest>> {
    if ecs
        .get_resource::<ObjectiveRegistration>()
        .is_none_or(|registration| {
            registration.input == input
                && changed_cart.is_none()
                && !registration.mode.snapshot().is_some_and(|snapshot| {
                    snapshot.now_ms < u64::from(frame) * FRAME_MS
                        && (registration
                            .states
                            .handoff_feedback
                            .as_ref()
                            .is_some_and(|feedback| feedback.waiting(snapshot))
                            || registration
                                .states
                                .opening_guidance
                                .as_ref()
                                .is_some_and(|guidance| guidance.waiting(snapshot)))
                })
        })
    {
        return Ok(Vec::new());
    }
    ecs.resource_scope(
        |ecs, mut registration: bevy_ecs::change_detection::Mut<'_, ObjectiveRegistration>| {
            let registration = &mut *registration;
            let hud = select(
                ecs,
                &mut registration.mode,
                &registration.states,
                input,
                Some(frame),
                changed_cart,
                Some(registration.input),
            )?;
            if let Some(body_phase) = &registration.states.body_phase {
                body_phase.refresh(
                    ecs,
                    &mut registration.mode,
                    input,
                    Some(registration.input),
                    &mut registration.body_phase_publication,
                )?;
            }
            if let Some(setup) = &mut registration.capture_setup {
                setup.sync(
                    ecs,
                    &mut registration.mode,
                    input.phase,
                    Some(registration.input.phase),
                )?;
            }
            let requests = match (&registration.states.capture_credit, completion) {
                (Some(credit), Some(completion)) => {
                    credit.dispatch(ecs, &mut registration.mode, completion)?
                }
                _ => Vec::new(),
            };
            registration.view = registration.states.view(
                &registration.mode,
                registration.view.goals.clone(),
                hud,
                input,
            )?;
            registration.input = input;
            Ok(requests)
        },
    )
}

fn select(
    ecs: &mut EcsWorld,
    mode: &mut Component,
    states: &ObjectiveStates,
    input: ObjectiveInput,
    frame: Option<u32>,
    changed_cart: Option<u32>,
    previous: Option<ObjectiveInput>,
) -> io::Result<ObjectiveHudView> {
    let select_goal = input.phase == MatchPhase::Active
        && previous.is_none_or(|old| old.phase != input.phase || old.section != input.section);
    let handoff = previous.is_some_and(|old| {
        old.point.is_some() && input.point.is_none() && input.completed > old.completed
    });
    let section = i64::try_from(input.section).map_err(io::Error::other)?;
    // The compatibility point advances capture until the placement VM owns it.
    // Expose its sample as the selected placement's shared input to the mode.
    let changed_point = if let Some((entity, progress)) = input.point {
        let mut placements = ecs.resource_mut::<RoomPlacementScriptVariables>();
        let variables = placements
            .0
            .get_mut(&entity)
            .ok_or_else(|| io::Error::other("missing registered point progress source"))?;
        let value = Value::Float(progress);
        let old = variables.get(&POINT_PROGRESS);
        if old == Some(&value) || (frame.is_none() && old.is_some()) {
            None
        } else {
            variables.insert(POINT_PROGRESS, value);
            Some(entity)
        }
    } else {
        None
    };
    let subject = ecs
        .spawn(RoomPublicationSubject {
            wire: GAME_MODE_ENTITY,
            position: None,
        })
        .id();
    let result = (|| {
        let mut world = RoomScriptWorld::new(ecs, subject);
        if states.score_stack.is_some() {
            let score = input.score();
            if mode.resolved_variable(MODE_ROOT_INSTANCE, LIVE_SCORE_INPUT) != Some(score.clone()) {
                mode.set_instance_variable(
                    MODE_ROOT_INSTANCE,
                    LIVE_SCORE_INPUT.id,
                    score,
                    &mut world,
                )
                .map_err(io::Error::other)?;
            }
        }
        mode.set_entity_variable(SECTION, Value::Integer(section), &mut world)
            .map_err(io::Error::other)?;
        mode.set_entity_variable(
            ATTACKING_TEAM,
            Value::Integer(i64::from(input.attacking_team)),
            &mut world,
        )
        .map_err(io::Error::other)?;
        if let Some(music) = &states.final_music {
            music.sample(mode, input.battle_clock, &mut world)?;
        }
        if let Some(feedback) = &states.handoff_feedback {
            feedback.sample_phase(mode, input.phase, &mut world)?;
        }
        if let Some(frame) = frame {
            let changes = [
                (changed_cart, super::cart_progress::PROGRESS.id),
                (changed_point, POINT_PROGRESS),
            ];
            for (entity, variable) in changes {
                if let Some(entity) = entity {
                    mode.queue_foreign_variable_change(frame, entity, variable)
                        .map_err(io::Error::other)?;
                }
            }
            mode.advance_frame(frame, &mut world)
                .map_err(io::Error::other)?;
            if let Some(feedback) = states.handoff_feedback.as_ref().filter(|_| handoff) {
                // Capture is still supplied by the room. The mode graph
                // schedules and gates the client feedback from here.
                feedback.start(mode, &mut world)?;
            }
        } else {
            // The room mounts the two published stacks while the enclosing
            // phase and team lifecycle is still hosted by the compatibility mode.
            for state in [states.selector, states.cart] {
                mode.set_host_state_active(MODE_ROOT_INSTANCE, state, true, &mut world)
                    .map_err(io::Error::other)?;
            }
            mode.run_now(&mut world).map_err(io::Error::other)?;
        }
        let hud = states.hud.sync(mode, select_goal, &mut world)?;
        if let Some((entity, _)) = input.point {
            if mode.resolved_variable(MODE_ROOT_INSTANCE, CURRENT_OBJECTIVE)
                != Some(Value::Entity(entity))
            {
                return Err(io::Error::other(
                    "point progress source does not match the selected objective",
                ));
            }
        }
        if let Some(guidance) = states.opening_guidance.as_ref().filter(|_| select_goal) {
            guidance.select(mode, &mut world)?;
        }
        Ok(hud)
    })();
    ecs.despawn(subject);
    result
}

impl ObjectiveStates {
    fn view(
        &self,
        mode: &Component,
        goals: Vec<Value>,
        hud: ObjectiveHudView,
        input: ObjectiveInput,
    ) -> io::Result<TimedObjectives> {
        let current = mode
            .resolved_variable(MODE_ROOT_INSTANCE, CURRENT_OBJECTIVE)
            .filter(|value| goals.contains(value))
            .ok_or_else(|| io::Error::other("mode did not select a registered objective"))?;
        let cart = mode
            .resolved_variable(MODE_ROOT_INSTANCE, ACTIVE_CART)
            .ok_or_else(|| io::Error::other("mode did not resolve the current cart"))?;
        let snapshot = mode
            .snapshot()
            .filter(|snapshot| snapshot.diagnostics.is_empty())
            .ok_or_else(|| io::Error::other("objective VM did not produce a clean snapshot"))?;
        let section = snapshot
            .variables
            .get(&SECTION)
            .cloned()
            .ok_or_else(|| io::Error::other("missing objective section"))?;
        let instance = snapshot
            .instances
            .get(&MODE_ROOT_INSTANCE)
            .ok_or_else(|| io::Error::other("missing objective VM instance"))?;
        if !instance
            .states
            .get(&self.publisher)
            .is_some_and(|state| state.active && state.kind == StateKind::ForCode)
        {
            return Err(io::Error::other("objective HUD publisher did not start"));
        }
        let (score, score_stack) = if let Some(state) = self.score_stack {
            let score = mode
                .resolved_variable(MODE_ROOT_INSTANCE, LIVE_SCORE)
                .filter(|value| matches!(value, Value::Array(scores) if matches!(scores.as_slice(), [Value::Integer(_), Value::Integer(_)])))
                .ok_or_else(|| io::Error::other("missing authored live score"))?;
            (score, Some(active_stack(instance, state)?))
        } else {
            (input.score(), None)
        };
        Ok(TimedObjectives {
            spawn_candidates: self
                .spawn_candidates
                .as_ref()
                .map(|selector| selector.view(mode))
                .transpose()?,
            goals,
            current,
            section,
            cart,
            stacks: [
                active_stack(instance, self.selector)?,
                active_stack(instance, self.cart)?,
            ],
            publisher: self.publisher,
            hud,
            score,
            score_stack,
            body_phase: self
                .body_phase
                .as_ref()
                .and_then(|phase| phase.active_state(instance)),
            round_ended: self
                .body_phase
                .as_ref()
                .and_then(|phase| phase.round_ended(mode, instance)),
            final_music: self
                .final_music
                .as_ref()
                .map(|music| music.view(mode, instance))
                .transpose()?
                .flatten(),
            opening_guidance: self
                .opening_guidance
                .as_ref()
                .map(|guidance| guidance.view(snapshot))
                .transpose()?,
            frame_actions: snapshot
                .frame_actions
                .iter()
                .filter(|action| {
                    action.callout.instance == MODE_ROOT_INSTANCE
                        && (action.callout.position == self.refresh_action
                            || self.handoff_feedback.as_ref().is_some_and(|feedback| {
                                feedback.owns_action(action.callout.position)
                            }))
                })
                .cloned()
                .collect(),
        })
    }
}

fn bind_score_stack(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Option<u16>> {
    let synchronized = |scope| {
        graph
            .sync_vars
            .iter()
            .any(|slot| slot.0 == Some(LIVE_SCORE.id) && slot.1 == scope)
    };
    // Alternate mode graphs may synchronize only their private score.
    if !synchronized(1) {
        return Ok(None);
    }
    let stack = objective_stack(graph, LIVE_SCORE)?;
    let input = stack
        .field("m_value")
        .and_then(|field| script_expr::dynamic(field).ok().flatten());
    if input != Some(LIVE_SCORE_INPUT) || !synchronized(0) {
        return Err(io::Error::other("invalid authored live score input"));
    }
    let mut entries = graph.entries.iter().flatten().filter_map(|&pos| {
        let entry = graph.node(pos)?;
        (entry.class == "STUStatescriptEntry"
            && entry.runs_on_server()
            && entry
                .links("m_outPlug")
                .any(|link| link == (Some(stack.pos), "m_beginPlug")))
        .then_some(entry)
    });
    let entry = entries
        .next()
        .filter(|_| entries.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique live score entry"))?;
    nodes.extend([entry.pos, stack.pos]);
    Ok(Some(state_number(stack)?))
}

pub(super) fn active_stack(instance: &Instance, state: u16) -> io::Result<ObjectiveStack> {
    if let Some(snapshot) = instance.states.get(&state).filter(|state| state.active) {
        if let StateKind::Stack { top, under } = snapshot.kind {
            return Ok(ObjectiveStack { state, top, under });
        }
    }
    Err(io::Error::other("objective stack did not start"))
}

fn state_number(node: &Node) -> io::Result<u16> {
    node.state
        .ok_or_else(|| io::Error::other("missing objective state number"))
}

pub(super) fn objective_stack(graph: &Graph, output: Variable) -> io::Result<&Node> {
    let mut stacks = graph.nodes.iter().filter(|node| {
        !node.client_only
            && node.is_networked()
            && node.class == "STUStatescriptStateStack"
            && node
                .field("m_out_Var")
                .and_then(|field| script_expr::dynamic(field).ok().flatten())
                == Some(output)
    });
    stacks
        .next()
        .filter(|_| stacks.next().is_none())
        .ok_or_else(|| io::Error::other(format!("missing unique objective stack for {output:?}")))
}

fn stack_children<'a>(graph: &'a Graph, stack: &'a Node) -> impl Iterator<Item = &'a Node> {
    stack
        .links("m_subgraphPlug")
        .filter(|&(_, input)| input == "m_beginPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
}

fn hud_publisher<'a>(graph: &'a Graph, cart: &'a Node) -> io::Result<&'a Node> {
    let mut publishers = stack_children(graph, cart).filter(|node| {
        !node.client_only
            && node.is_networked()
            && node.class == crate::schema::classes::CONTROL_APPEARANCE_PROVIDER
            && node
                .field("m_values")
                .and_then(|value| value.as_array())
                .is_some_and(|rows| {
                    rows.iter().any(|row| {
                        row.get("m_identifier").and_then(asset_guid) == Some(HUD_CART)
                            && row
                                .get("m_value")
                                .and_then(|value| script_expr::dynamic(value).ok().flatten())
                                == Some(ACTIVE_CART)
                    })
                })
    });
    publishers
        .next()
        .filter(|_| publishers.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique objective HUD publisher"))
}

fn hud_refresh<'a>(graph: &'a Graph, cart: &'a Node) -> io::Result<(&'a Node, &'a Node)> {
    let mut switches = stack_children(graph, cart).filter(|node| {
        node.runs_on_server()
            && node.class == "STUStatescriptStateBooleanSwitch"
            && node
                .field("m_condition")
                .and_then(|condition| condition.get("$"))
                .and_then(serde_json::Value::as_str)
                == Some(crate::schema::classes::NATIVE_EQUIPPED_COSMETIC)
            && node
                .field("m_condition.m_entity")
                .and_then(|entity| script_expr::dynamic(entity).ok().flatten())
                == Some(ACTIVE_CART)
    });
    let switch = switches
        .next()
        .filter(|_| switches.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique objective HUD presence switch"))?;
    let mut actions = switch
        .links("m_onTruePlug")
        .filter(|&(_, input)| input == "m_inPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| {
            node.class == crate::schema::classes::PRESENTATION_SUMMARY_STATE
                && node.is_action()
                && node.is_networked()
                && usize::try_from(node.remote)
                    .ok()
                    .and_then(|remote| graph.remote_node(remote))
                    .is_some_and(|mapped| mapped.pos == node.pos)
        });
    let action = actions
        .next()
        .filter(|_| actions.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique objective HUD refresh action"))?;
    Ok((switch, action))
}

struct RegistrationTargets<'a> {
    expected: &'a BTreeSet<u32>,
    checkpoints: &'a BTreeSet<u32>,
    cart: Option<u32>,
}

fn register(
    ecs: &mut EcsWorld,
    graphs: &Arc<GraphStore>,
    map: &GameMap,
    mode_root: Root,
    RegistrationTargets {
        expected,
        checkpoints,
        cart,
    }: RegistrationTargets<'_>,
    opening_guidance: Option<&OpeningGuidance>,
) -> io::Result<(Component, Vec<Value>, BTreeMap<u32, Variables>)> {
    let mut baselines = BTreeMap::new();
    for (placeable, objective) in map.objectives.iter().filter_map(|row| {
        row.placeable
            .filter(|id| expected.contains(id))
            .map(|id| (id, row))
    }) {
        let entity = MAP_ENTITY_BIT | placeable;
        let variables = start_placement(ecs, graphs, objective, entity)?;
        if let Some(cart) = cart.filter(|_| checkpoints.contains(&placeable)) {
            baselines.insert(entity, checkpoint_baseline(entity, &variables, cart)?);
        }
        let mut placements = ecs.resource_mut::<RoomPlacementScriptVariables>();
        if placements.0.insert(entity, variables).is_some() {
            return Err(io::Error::other("duplicate objective placement"));
        }
    }
    let inbox = std::mem::take(&mut ecs.resource_mut::<RoomStartupScripts>().mode_inbox);
    let sources: BTreeSet<_> = inbox
        .iter()
        .map(|(source, _)| source & !MAP_ENTITY_BIT)
        .collect();
    if sources != *expected || inbox.len() != expected.len() {
        return Err(io::Error::other(
            "incomplete objective registration messages",
        ));
    }
    let subject = ecs
        .spawn(RoomPublicationSubject {
            wire: GAME_MODE_ENTITY,
            position: None,
        })
        .id();
    let result = (|| {
        let mut host = RoomScriptWorld::new(ecs, subject)
            .with_nested_graph_scopes(opening_guidance.map(OpeningGuidance::scopes));
        let mut vm = Component::start_with_public_schema(
            Arc::clone(graphs),
            GAME_MODE_ENTITY,
            Variables::new(),
            vec![mode_root],
            0,
            &mut host,
            MAX_INIT_WORK,
        )
        .map_err(io::Error::other)?;
        for (source, message) in inbox {
            if message.id != REGISTRATION
                || vm
                    .queue_placement_message_from(source, message)
                    .map_err(io::Error::other)?
                    != 1
            {
                return Err(io::Error::other("objective registration was not queued"));
            }
        }
        vm.advance_frame(1, &mut host).map_err(io::Error::other)?;
        let variables = startup_variables(&vm, GAME_MODE_ENTITY)?;
        let Some(Value::Array(goals)) = variables.get(&REGISTERED_OBJECTIVES) else {
            return Err(io::Error::other("mode did not register its objectives"));
        };
        let registered: BTreeSet<_> = goals
            .iter()
            .filter_map(|value| match value {
                Value::Entity(entity) if entity & MAP_ENTITY_BIT != 0 => {
                    Some(entity & !MAP_ENTITY_BIT)
                }
                _ => None,
            })
            .collect();
        if registered != *expected || goals.len() != expected.len() {
            return Err(io::Error::other(
                "mode registered an invalid objective list",
            ));
        }
        Ok((vm, goals.clone(), baselines))
    })();
    ecs.despawn(subject);
    result
}

fn start_placement(
    ecs: &mut EcsWorld,
    graphs: &Arc<GraphStore>,
    objective: &MapObjective,
    entity: u32,
) -> io::Result<Variables> {
    let binding = objective.initialization_script.as_ref().ok_or_else(|| {
        io::Error::other(format!(
            "objective {entity:#010x} has no initialization script"
        ))
    })?;
    let vm = start_placement_vm(
        ecs,
        graphs,
        objective,
        entity,
        Variables::new(),
        Root::server_only(binding.graph),
        true,
    )?;
    startup_variables(&vm, entity)
}

pub(super) fn start_placement_vm(
    ecs: &mut EcsWorld,
    graphs: &Arc<GraphStore>,
    objective: &MapObjective,
    entity: u32,
    variables: Variables,
    mut root: Root,
    strict: bool,
) -> io::Result<Component> {
    let binding = objective
        .initialization_script
        .as_ref()
        .filter(|binding| binding.graph == root.graph)
        .ok_or_else(|| io::Error::other("missing placement script binding for startup root"))?;
    for (&id, expression) in &binding.variables {
        let value =
            script_expr::evaluate(expression, &mut EmptyContext).map_err(io::Error::other)?;
        root.variables.insert(id, value);
    }
    let subject = ecs
        .spawn(RoomPublicationSubject {
            wire: entity,
            position: Some(objective.position),
        })
        .id();
    let vm = Component::start_with_public_schema_policy(
        Arc::clone(graphs),
        entity,
        variables,
        vec![root],
        0,
        &mut RoomScriptWorld::new(ecs, subject),
        (MAX_INIT_WORK, strict),
    );
    ecs.despawn(subject);
    vm.map_err(io::Error::other)
}

fn startup_variables(vm: &Component, entity: u32) -> io::Result<Variables> {
    let snapshot = vm
        .snapshot()
        .ok_or_else(|| io::Error::other(format!("missing startup snapshot for {entity:#010x}")))?;
    if !snapshot.diagnostics.is_empty() {
        return Err(io::Error::other(format!(
            "startup diagnostics for {entity:#010x}: {:?}",
            snapshot.diagnostics
        )));
    }
    Ok(snapshot.variables.clone())
}

fn checkpoint_baseline(entity: u32, variables: &Variables, cart: u32) -> io::Result<Variables> {
    if let (
        Some(kind @ Value::Asset(asset)),
        Some(section @ Value::Integer(_)),
        Some(seconds @ Value::Float(time)),
    ) = (
        variables.get(&KIND),
        variables.get(&SECTION),
        variables.get(&SECONDS),
    ) {
        if *asset != 0 && time.is_finite() && *time > 0.0 {
            return Ok(Variables::from([
                (KIND, kind.clone()),
                (SECTION, section.clone()),
                (SECONDS, seconds.clone()),
                (CART, Value::Entity(cart)),
            ]));
        }
    }
    Err(io::Error::other(format!(
        "checkpoint {entity:#010x} did not initialize its shared fields: {variables:?}"
    )))
}

pub(super) fn receiver_nodes(graph: &Graph, entry: &Node) -> BTreeSet<u16> {
    let mut seen = BTreeSet::from([entry.pos]);
    let mut pending = vec![entry];
    while let Some(node) = pending.pop() {
        for path in node.plugs().keys() {
            for child in node.links(path).filter_map(|(pos, _)| graph.node(pos?)) {
                if !child.client_only && seen.insert(child.pos) {
                    pending.push(child);
                }
            }
        }
    }
    seen
}

#[cfg(test)]
mod tests;
