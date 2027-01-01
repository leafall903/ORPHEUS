//! Publish the rail sample through the cart's authored progress stack.

mod activation;
mod arrivals;
mod automatic_hold;
mod drive;
mod dwell;
mod finish_warning;
pub(super) mod push_block;
mod tracking;
mod unlock;
mod waypoints;

use std::{collections::BTreeSet, io, sync::Arc, time::Duration};

use bevy_ecs::{entity::Entity, resource::Resource, world::World as EcsWorld};

use self::activation::{ACTIVE, COMPLETION_CREDIT, CartActivation, SETTLEMENT};
pub(super) use self::activation::{CART_REFERENCE, CartPublications, CartPublisher};
pub(super) use self::automatic_hold::{HELD_OPEN, ROUTE_ARRIVALS};
use self::drive::{CartDrive, ForwardMotion, ForwardMotionView};
use self::dwell::CartDwell;
pub(super) use self::dwell::WAYPOINT_HOLD;
use self::finish_warning::FinishWarning;
use self::push_block::{PushBlock, PushBlockView};
use self::tracking::{CartTargets, CartTracking};
pub(super) use self::unlock::FIRST_ATTACHMENT_INSTANCE;
use self::unlock::{CartUnlock, CartUnlockView};
pub(super) use self::waypoints::CART_GATE_TARGETS;
use self::waypoints::CartWaypoints;
use super::{
    CartDriveWindow, CartStep, EscortRound, FIRST_ATTACKING_TEAM, SETTING_PAYLOAD_SPEED,
    objective_registration::{ATTACKING_TEAM, ObjectiveStack, active_stack},
    presentation,
};
use crate::{
    game_combat::RoomSimulation,
    game_content::GameMap,
    room_primitives::{MAP_ENTITY_BIT, RailCommand, RailCommands, RailRetreat},
    room_script_world::{
        RoomScriptWorld,
        components::{
            RailDriveSource, RoomPlacementScriptVariables, RoomPublicationModeInputs,
            RoomPublicationRules, RoomPublicationSample, RoomPublicationSubject, RoomRailDrive,
            ScriptRequestsOutboxComponent,
        },
    },
    script_expr::{self, EmptyContext, Scope, Variable},
    script_graph::GraphStore,
    script_init::{Component, FrameAction, MAX_INIT_WORK, RoomPublication, Root, Site, Snapshot},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

const ROOT_INSTANCE: u16 = 1;
pub(crate) const PLAYER_ADVANCE: u64 = 0x0240_0000_0000_0118;
pub(crate) const PLAYER_RETREAT: u64 = 0x0240_0000_0000_012a;
const DISTANCE: u32 = 479;
pub(super) const TRACK_LENGTH: u32 = 7583;
pub(super) const GOAL: u32 = 7879;
const PEAK_FRACTION: u32 = 7926;
pub(super) const RAIL_SAMPLE: Variable = Variable {
    scope: Scope::Instance,
    id: 0x01f3,
};
pub(super) const PROGRESS: Variable = Variable {
    scope: Scope::Entity,
    id: 0x009a,
};
pub(super) const DIRECTION: Variable = Variable {
    scope: Scope::Entity,
    id: 0x01b3,
};

#[derive(Resource)]
struct CartProgress {
    subject: Entity,
    vm: Component,
    input: f64,
    peak_distance: f64,
    activation: CartActivation,
    player_drive_state: u16,
    automatic_drive_state: u16,
    presentation_states: PresentationStates,
    dwell: Option<CartDwell>,
    push_block: PushBlock,
    tracking: CartTracking,
    waypoints: CartWaypoints,
    view: CartProgressView,
}

#[derive(Clone, Copy)]
struct PresentationStates {
    forward: [ForwardMotion; 2],
    automatic_hold: u16,
    unlock: CartUnlock,
    finish_warning: FinishWarning,
}

pub(crate) struct CartProgressView {
    pub(super) graph: u32,
    pub(super) progress: Value,
    pub(super) sample: Value,
    pub(super) attacking_team: Value,
    pub(super) stack: ObjectiveStack,
    pub(super) activation: Option<ObjectiveStack>,
    pub(super) push_block: PushBlockView,
    pub(super) dwell: Option<(ObjectiveStack, Value)>,
    pub(super) forward: [Option<ForwardMotionView>; 2],
    pub(super) direction: Option<Value>,
    pub(super) automatic_hold: Option<automatic_hold::AutomaticHoldView>,
    pub(super) unlock_hold: Option<ObjectiveStack>,
    pub(super) unlock: CartUnlockView,
    pub(super) finish_warning: Option<u16>,
    pub(super) goal: Value,
    pub(super) overtime_held_open: bool,
    pub(super) target_inputs: Variables,
    pub(super) frame_actions: Vec<FrameAction>,
}

pub(crate) struct WaypointArrival {
    pub(super) section: Option<i64>,
    pub(super) resume_at: f64,
    pub(super) overtime_held_open: bool,
}

fn rail_sample(round: &EscortRound) -> f64 {
    round.mover.distance / round.mover.track.total_length.max(f64::EPSILON)
}

impl RoomSimulation {
    pub(crate) fn cart_progress(&self) -> Option<&CartProgressView> {
        Some(&self.world.get_resource::<CartProgress>()?.view)
    }

    pub(crate) fn cart_script_snapshot(&self) -> Option<&Snapshot> {
        self.world.get_resource::<CartProgress>()?.vm.snapshot()
    }

    pub(crate) fn sample_cart_targets(
        &mut self,
        tick: u32,
        now: Duration,
        round: &EscortRound,
    ) -> io::Result<Option<(CartTargets, CartStep)>> {
        if !self.world.contains_resource::<CartProgress>() {
            return Ok(None);
        }
        let publications = super::objective_registration::cart_publications(
            &mut self.world,
            round.phase,
            round.winner,
        )?;
        self.reconcile_cart_activation(
            tick,
            now,
            round.pose().position,
            &publications,
            round.cart_drive_window(now.as_secs_f64()),
            true,
        )
        .map(Some)
    }

    pub(super) fn reconcile_cart_activation(
        &mut self,
        tick: u32,
        now: Duration,
        position: [f64; 3],
        publications: &CartPublications,
        drive_window: CartDriveWindow,
        requires_spatial_sample: bool,
    ) -> io::Result<(CartTargets, CartStep)> {
        let spatial = self.spatial_frame().filter(|frame| {
            frame.script_sample_time_ms() == u64::from(tick) * crate::script_runtime::FRAME_MS
        });
        if requires_spatial_sample && spatial.is_none() {
            return Err(io::Error::other("missing current payload spatial frame"));
        }
        let time_ms = u64::try_from(now.as_millis()).map_err(io::Error::other)?;
        let (targets, step, source, requests) = self.world.resource_scope(
            |ecs, mut cart: bevy_ecs::change_detection::Mut<'_, CartProgress>| {
                let cart = &mut *cart;
                let mut subject = ecs.entity_mut(cart.subject);
                // The second pass handles handoff, checkpoint and completion.
                // Both passes use the same frozen pose and actor sample.
                let sampled = subject
                    .get::<RoomPublicationSample>()
                    .is_some_and(|sample| {
                        sample.time_ms == time_ms
                            && sample.spatial.script_sample_time_ms()
                                == u64::from(tick) * crate::script_runtime::FRAME_MS
                    });
                if let Some(spatial) = spatial.filter(|_| !sampled) {
                    if let Some(mut subject) = subject.get_mut::<RoomPublicationSubject>() {
                        subject.position = Some(position);
                    }
                    subject.insert(RoomPublicationSample { time_ms, spatial });
                }
                let source = subject
                    .get::<RoomPublicationSubject>()
                    .ok_or_else(|| io::Error::other("missing payload script subject"))?
                    .wire;
                let mut host = RoomScriptWorld::new(ecs, cart.subject);
                let release = cart.push_block.pending_release(&cart.vm);
                if !sampled {
                    cart.vm
                        .advance_clock(time_ms, &mut host)
                        .map_err(io::Error::other)?;
                }
                for dispatch in &publications.settlement {
                    if dispatch.source.entity != GAME_MODE_ENTITY || dispatch.target != Some(source)
                    {
                        return Err(io::Error::other(
                            "cart settlement sent to the wrong placement",
                        ));
                    }
                    if !matches!(dispatch.message.id, SETTLEMENT | COMPLETION_CREDIT) {
                        return Err(io::Error::other("unexpected cart settlement message"));
                    }
                    let queued = cart
                        .vm
                        .queue_entity_message_from(
                            dispatch.source.entity,
                            dispatch.message.id,
                            dispatch.message.parameters.clone(),
                        )
                        .map_err(io::Error::other)?;
                    if queued != 1 {
                        return Err(io::Error::other("cart settlement receiver was not queued"));
                    }
                }
                if !publications.settlement.is_empty() {
                    cart.vm.run_now(&mut host).map_err(io::Error::other)?;
                }
                cart.vm
                    .reconcile_room_publications(&publications.active, &mut host)
                    .map_err(io::Error::other)?;
                let active =
                    cart.vm.resolved_variable(ROOT_INSTANCE, ACTIVE) == Some(Value::Bool(true));
                for (state, window) in [
                    (cart.player_drive_state, CartDriveWindow::Player),
                    (cart.automatic_drive_state, CartDriveWindow::Automatic),
                ] {
                    cart.vm
                        .set_host_state_active(
                            ROOT_INSTANCE,
                            state,
                            active && drive_window == window,
                            &mut host,
                        )
                        .map_err(io::Error::other)?;
                }
                cart.vm.run_now(&mut host).map_err(io::Error::other)?;
                let start = cart.push_block.push_start(&cart.vm, release);
                cart.waypoints
                    .sample(ecs, cart.subject, &mut cart.vm, time_ms)?;
                let drive = ecs
                    .get::<RoomRailDrive>(cart.subject)
                    .ok_or_else(|| io::Error::other("missing payload rail command sources"))?;
                let commands =
                    RailCommands {
                        automatic_speed: drive.automatic.command.map(|(_, speed)| speed),
                        // A Wait can expire at this sample. Retreat integrates only after its deadline.
                        retreat: RailRetreat::Authored(
                            drive.retreat.command.or(drive.hold.command).map(
                                |(since_ms, speed)| RailCommand {
                                    speed,
                                    start: Duration::from_millis(since_ms).as_secs_f64(),
                                },
                            ),
                        ),
                        player: drive.player.command.map(|(since_ms, speed)| RailCommand {
                            speed,
                            // Spatial changes use the room's sampled-step convention.
                            // A command started by a timer between samples clips elapsed time.
                            start: if since_ms < time_ms {
                                start.max(Duration::from_millis(since_ms).as_secs_f64())
                            } else {
                                start
                            },
                        }),
                    };
                cart.view = view(
                    &cart.vm,
                    cart.view.stack.state,
                    &cart.activation,
                    &cart.push_block,
                    &cart.tracking,
                    cart.dwell.as_ref(),
                    cart.presentation_states,
                )?;
                let list = |variable| cart.tracking.active_list(&cart.vm, variable);
                let requests = ecs
                    .get_mut::<ScriptRequestsOutboxComponent>(cart.subject)
                    .ok_or_else(|| io::Error::other("missing payload script outbox"))?
                    .script_requests
                    .take();
                Ok::<_, io::Error>((
                    CartTargets {
                        attackers: list(cart.tracking.attackers)?,
                        defenders: list(cart.tracking.defenders)?,
                    },
                    CartStep {
                        commands,
                        overtime_held_open: cart.view.overtime_held_open,
                    },
                    source,
                    requests,
                ))
            },
        )?;
        self.settle_placement_requests(source, requests, tick, now)
            .map_err(io::Error::other)?;
        Ok((targets, step))
    }

    pub(super) fn cart_gate_publications(&mut self) -> io::Result<Vec<RoomPublication>> {
        self.world.resource_scope(
            |ecs, mut cart: bevy_ecs::change_detection::Mut<'_, CartProgress>| {
                let subject = cart.subject;
                let mut publications = cart
                    .vm
                    .room_publications(&mut RoomScriptWorld::new(ecs, subject))
                    .map_err(io::Error::other)?;
                publications.retain(|publication| publication.message.id == CART_GATE_TARGETS);
                Ok(publications)
            },
        )
    }

    pub(super) fn sync_cart_progress(&mut self) -> io::Result<Option<u32>> {
        let Some(round) = self.pvp_objective().and_then(|pvp| pvp.escort_round()) else {
            return Ok(None);
        };
        let entity = round
            .payload_placeable
            .map(|placeable| MAP_ENTITY_BIT | placeable);
        let input = rail_sample(round);
        let distance = round.mover.distance;
        let length = round.mover.track.total_length;
        if self
            .world
            .get_resource::<CartProgress>()
            .is_none_or(|cart| cart.input == input)
        {
            return Ok(None);
        }
        self.world.resource_scope(
            |ecs, mut cart: bevy_ecs::change_detection::Mut<'_, CartProgress>| {
                let cart = &mut *cart;
                let mut host = RoomScriptWorld::new(ecs, cart.subject);
                cart.vm
                    .set_instance_variable(
                        ROOT_INSTANCE,
                        RAIL_SAMPLE.id,
                        Value::Float(input),
                        &mut host,
                    )
                    .and_then(|()| cart.vm.run_now(&mut host))
                    .map_err(io::Error::other)?;
                cart.input = input;
                cart.peak_distance = cart.peak_distance.max(distance);
                cart.view = view(
                    &cart.vm,
                    cart.view.stack.state,
                    &cart.activation,
                    &cart.push_block,
                    &cart.tracking,
                    cart.dwell.as_ref(),
                    cart.presentation_states,
                )?;
                if let Some(entity) = entity {
                    publish_progress(
                        ecs,
                        entity,
                        &cart.view.progress,
                        distance,
                        length,
                        cart.peak_distance,
                    );
                }
                Ok(entity)
            },
        )
    }
}

pub(super) fn mount(
    ecs: &mut EcsWorld,
    graphs: &Arc<GraphStore>,
    map: &GameMap,
    round: &EscortRound,
) -> io::Result<()> {
    let placeable = round
        .payload_placeable
        .ok_or_else(|| io::Error::other("missing payload placement"))?;
    let placement = map
        .objectives
        .iter()
        .find(|row| row.kind == "payload" && row.placeable == Some(placeable))
        .ok_or_else(|| io::Error::other("payload placement has no objective record"))?;
    let entity = MAP_ENTITY_BIT | placeable;
    let (graph, binding) = presentation::cart_graph(graphs, &placement.script_bindings)?;
    let (attachments, receives_unlock_effect) =
        unlock::attachment_roots(graphs, &placement.script_bindings, graph.index)?;
    let goal = initial_goal(graph)?;
    let variable = |field| script_expr::dynamic(field).ok().flatten();
    let mut stacks = graph.nodes.iter().filter(|node| {
        node.runs_on_server()
            && node.is_networked()
            && node.class == "STUStatescriptStateStack"
            && node.field("m_out_Var").and_then(variable) == Some(PROGRESS)
            && node.field("m_value").and_then(variable) == Some(RAIL_SAMPLE)
    });
    let stack = stacks
        .next()
        .filter(|_| stacks.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique authored cart progress stack"))?;
    let state = stack
        .state
        .ok_or_else(|| io::Error::other("missing cart progress state number"))?;
    let push_block = PushBlock::bind(graph)?;
    let tracking = CartTracking::bind(graph, push_block.defenders, push_block.nodes[0])?;
    let activation = CartActivation::bind(graph, tracking.nodes[0])?;
    let drive = CartDrive::bind(graph, &tracking, &push_block)?;
    let route = map
        .payload_route
        .as_ref()
        .ok_or_else(|| io::Error::other("missing track for player rail drive"))?;
    for node in tracking.nodes.into_iter().filter_map(|pos| graph.node(pos)) {
        if node
            .radius_sight_profile()
            .is_some_and(|profile| graphs.static_sight_mask(profile).is_none())
        {
            return Err(io::Error::other(
                "missing authored payload tracking sight profile",
            ));
        }
    }
    let mut nodes = BTreeSet::from(push_block.nodes);
    nodes.insert(stack.pos);
    nodes.extend(tracking.nodes);
    nodes.extend(activation.nodes);
    nodes.extend(activation::completion_credit_nodes(graph)?);
    nodes.extend(drive.nodes);
    nodes.insert(drive.automatic_command);
    let (player, _) = ForwardMotion::bind(graph, drive.command, &mut nodes)?;
    let (automatic, automatic_mapping) =
        ForwardMotion::bind(graph, drive.automatic_command, &mut nodes)?;
    let mut initial = drive.initial.clone();
    let presentation_states = PresentationStates {
        forward: [player, automatic],
        automatic_hold: automatic_hold::bind(graph, automatic_mapping, &mut nodes, &mut initial)?,
        unlock: CartUnlock::bind(
            graph,
            activation.parent,
            round
                .unlock
                .as_ref()
                .map(|unlock| [unlock.delay, unlock.duration]),
            receives_unlock_effect,
            &mut nodes,
            &mut initial,
        )?,
        finish_warning: FinishWarning::bind(graph, &mut nodes, &mut initial)?,
    };
    let dwell = if route.waypoints.is_empty() {
        None
    } else {
        nodes.extend(waypoints::publisher_nodes(graph)?);
        nodes.extend(waypoints::cart_gate_nodes(graph)?);
        nodes.extend(drive::player_arrival_nodes(graph, drive.command)?);
        nodes.insert(drive::automatic_arrival_node(
            graph,
            drive.automatic_command,
        )?);
        Some(CartDwell::bind(graph, &mut nodes, &mut initial)?)
    };
    let mut root = Root::scoped(ROOT_INSTANCE, graph.index, Arc::new(nodes));
    let input = rail_sample(round);
    let attacking_team = Value::Integer(i64::from(FIRST_ATTACKING_TEAM));
    root.variables.extend(push_block.initial.clone());
    root.variables.extend(tracking.initial.clone());
    root.variables.extend(initial);
    for (&id, operand) in &binding.variables {
        let value = script_expr::evaluate(operand, &mut EmptyContext).map_err(io::Error::other)?;
        root.variables.insert(id, value);
    }
    root.variables.insert(RAIL_SAMPLE.id, Value::Float(input));
    root.variables
        .insert(ATTACKING_TEAM, attacking_team.clone());
    let mut roots = vec![root];
    roots.extend(attachments);
    let rail_source = |node| RailDriveSource {
        source: Site {
            entity,
            instance: ROOT_INSTANCE,
            graph: graph.index,
            node: Some(node),
        },
        command: None,
    };
    let subject = ecs
        .spawn((
            RoomPublicationSubject {
                wire: entity,
                position: Some(round.pose().position),
            },
            ScriptRequestsOutboxComponent::default(),
            RoomPublicationModeInputs(Variables::from([(ATTACKING_TEAM, attacking_team)])),
            RoomPublicationRules(Variables::from([(
                SETTING_PAYLOAD_SPEED,
                Value::Float(route.speed_scale),
            )])),
            RoomRailDrive {
                player: rail_source(drive.command),
                automatic: rail_source(drive.automatic_command),
                hold: rail_source(drive.hold),
                retreat: rail_source(drive.retreat),
            },
        ))
        .id();
    let result = (|| {
        let mut host = RoomScriptWorld::new(ecs, subject);
        let mut vm = Component::start_with_public_schema(
            Arc::clone(graphs),
            entity,
            Variables::from([
                (ACTIVE.id, Value::Bool(false)),
                (TRACK_LENGTH, Value::Float(round.mover.track.total_length)),
                (GOAL, goal.clone()),
            ]),
            roots,
            0,
            &mut host,
            MAX_INIT_WORK,
        )
        .map_err(io::Error::other)?;
        // The room samples the track and supplies the effective ruleset inputs.
        vm.set_host_state_active(ROOT_INSTANCE, state, true, &mut host)
            .and_then(|()| {
                vm.set_host_state_active(ROOT_INSTANCE, activation.receiver, true, &mut host)
            })
            .and_then(|()| vm.set_host_state_active(ROOT_INSTANCE, drive.scale, true, &mut host))
            .and_then(|()| {
                vm.set_host_state_active(
                    ROOT_INSTANCE,
                    presentation_states.unlock.switch,
                    true,
                    &mut host,
                )
            })
            .and_then(|()| vm.run_now(&mut host))
            .map_err(io::Error::other)?;
        let mut waypoints = CartWaypoints::mount(ecs, graphs, route)?;
        waypoints.sample(ecs, subject, &mut vm, 0)?;
        Ok(CartProgress {
            subject,
            input,
            peak_distance: round.mover.distance,
            view: view(
                &vm,
                state,
                &activation,
                &push_block,
                &tracking,
                dwell.as_ref(),
                presentation_states,
            )?,
            vm,
            activation,
            player_drive_state: drive.entry,
            automatic_drive_state: drive.automatic,
            presentation_states,
            dwell,
            push_block,
            tracking,
            waypoints,
        })
    })();
    match result {
        Ok(cart) => {
            publish_progress(
                ecs,
                entity,
                &cart.view.progress,
                round.mover.distance,
                round.mover.track.total_length,
                cart.peak_distance,
            );
            ecs.resource_mut::<RoomPlacementScriptVariables>()
                .0
                .entry(entity)
                .or_default()
                .insert(GOAL, goal);
            ecs.insert_resource(cart);
            Ok(())
        }
        Err(error) => {
            ecs.despawn(subject);
            Err(error)
        }
    }
}

fn initial_goal(graph: &crate::script_graph::Graph) -> io::Result<Value> {
    let mut assignments = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|node| node.runs_on_server() && node.class == "STUStatescriptEntry")
        .flat_map(|node| node.links("m_outPlug"))
        .filter(|&(_, port)| port == "m_inPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter_map(|mut node| {
            let mut seen = BTreeSet::new();
            while node.class == "STUStatescriptActionSetVar" && seen.insert(node.pos) {
                let output = script_expr::dynamic(node.field("m_out_Var")?)
                    .ok()
                    .flatten();
                if output
                    == Some(Variable {
                        scope: Scope::Entity,
                        id: GOAL,
                    })
                {
                    return node.field("m_value");
                }
                node = push_block::linked(graph, node, "m_outPlug", "m_inPlug")?;
            }
            None
        });
    let assignment = assignments
        .next()
        .filter(|_| assignments.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique cart startup goal assignment"))?;
    match script_expr::evaluate(assignment, &mut EmptyContext).map_err(io::Error::other)? {
        Value::Integer(ratio) => Ok(Value::Float(ratio as f64)),
        Value::Float(ratio) if ratio.is_finite() => Ok(Value::Float(ratio)),
        _ => Err(io::Error::other("invalid authored cart startup goal")),
    }
}

pub(super) fn peak_distance(ecs: &EcsWorld) -> f64 {
    ecs.get_resource::<CartProgress>()
        .map_or(0.0, |cart| cart.peak_distance)
}

fn publish_progress(
    ecs: &mut EcsWorld,
    entity: u32,
    progress: &Value,
    distance: f64,
    length: f64,
    peak: f64,
) {
    ecs.resource_mut::<RoomPlacementScriptVariables>()
        .0
        .entry(entity)
        .or_default()
        .extend([
            (PROGRESS.id, progress.clone()),
            (DISTANCE, Value::Float(distance)),
            (TRACK_LENGTH, Value::Float(length)),
            (PEAK_FRACTION, Value::Float(peak / length.max(f64::EPSILON))),
        ]);
}

pub(super) fn unmount(ecs: &mut EcsWorld) {
    if let Some(cart) = ecs.remove_resource::<CartProgress>() {
        ecs.despawn(cart.subject);
    }
}

fn view(
    vm: &Component,
    state: u16,
    activation: &CartActivation,
    push_block: &PushBlock,
    tracking: &CartTracking,
    dwell: Option<&CartDwell>,
    presentation: PresentationStates,
) -> io::Result<CartProgressView> {
    let snapshot = vm
        .snapshot()
        .ok_or_else(|| io::Error::other("missing cart progress snapshot"))?;
    if !snapshot.diagnostics.is_empty() {
        return Err(io::Error::other(format!(
            "cart progress graph diagnostics: {:?}",
            snapshot.diagnostics
        )));
    }
    let instance = snapshot
        .instances
        .get(&ROOT_INSTANCE)
        .ok_or_else(|| io::Error::other("missing cart progress root"))?;
    let read = |variable| {
        vm.resolved_variable(ROOT_INSTANCE, variable)
            .filter(|value| matches!(value, Value::Float(ratio) if ratio.is_finite()))
            .ok_or_else(|| {
                io::Error::other(format!("missing numeric cart progress value {variable:?}"))
            })
    };
    let target_inputs = [
        tracking.attackers,
        tracking.defenders,
        tracking.eligible_attackers,
        tracking.eligible_defenders,
    ]
    .into_iter()
    .map(|variable| {
        let values = tracking.active_list(vm, variable)?;
        Ok((
            variable.id,
            Value::Array(values.into_iter().map(Value::Entity).collect()),
        ))
    })
    .collect::<io::Result<_>>()?;
    let [player, automatic] = presentation.forward;
    let forward = [player.view(instance)?, automatic.view(instance)?];
    let direction = forward
        .iter()
        .any(Option::is_some)
        .then(|| {
            vm.resolved_variable(ROOT_INSTANCE, DIRECTION)
                .ok_or_else(|| io::Error::other("missing active cart direction"))
        })
        .transpose()?;
    Ok(CartProgressView {
        graph: instance.graph,
        progress: read(PROGRESS)?,
        sample: read(RAIL_SAMPLE)?,
        attacking_team: instance
            .variables
            .get(&ATTACKING_TEAM)
            .filter(|value| matches!(value, Value::Integer(_)))
            .cloned()
            .ok_or_else(|| io::Error::other("missing cart attacking team"))?,
        stack: active_stack(instance, state)?,
        activation: activation.stack(vm, instance)?,
        push_block: push_block.view(vm, instance)?,
        dwell: match dwell {
            Some(dwell) => dwell.view(vm, instance)?,
            None => None,
        },
        forward,
        direction,
        automatic_hold: automatic_hold::view(vm, instance, presentation.automatic_hold)?,
        unlock_hold: automatic_hold::unlock_view(instance, presentation.unlock.holds)?,
        unlock: presentation.unlock.view(vm, instance)?,
        finish_warning: presentation.finish_warning.active_state(instance),
        goal: read(Variable {
            scope: Scope::Entity,
            id: GOAL,
        })?,
        overtime_held_open: automatic_hold::held_open(vm),
        target_inputs,
        frame_actions: snapshot.frame_actions.iter().cloned().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pvp_mode::START_IMMEDIATELY;

    #[test]
    #[ignore = "tier:t3a-runtime: requires a freshly derived 104319 runtime with payload placement bindings"]
    fn prepared_payload_tracks_only_while_its_authored_activation_is_present() {
        let _runtime = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
        let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/payload-cart-progress-v1.json"
        ))
        .unwrap();
        let case = &contract["activation"];
        let guid = |key: &str| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
        let steps = case["steps_ms"].as_array().unwrap();
        for expected in ["stock_active", "out_of_range_active"] {
            let mut map = catalog
                .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
                .unwrap();
            if expected == "out_of_range_active" {
                let placement = map
                    .objectives
                    .iter_mut()
                    .find(|row| row.kind == "payload")
                    .unwrap();
                let (_, attachment) =
                    presentation::cart_graph(assets.graphs(), &placement.script_bindings).unwrap();
                let graph = attachment.graph;
                let binding = placement
                    .script_bindings
                    .iter_mut()
                    .find(|binding| binding.graph == graph)
                    .unwrap();
                binding
                    .variables
                    .insert(12454, case["overridden_minimum_section"].clone());
            }
            let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
            for (index, (step, active)) in steps
                .iter()
                .zip(case[expected].as_array().unwrap())
                .enumerate()
            {
                let now = Duration::from_millis(step.as_u64().unwrap());
                if index + 1 == steps.len() {
                    let Some(crate::pvp_mode::PvpObjectiveRuntime::Escort(round)) =
                        scene.simulation_mut().pvp_objective_mut()
                    else {
                        panic!("missing prepared Escort round")
                    };
                    round.deadline = now.as_secs_f64();
                }
                scene.advance_custom_mode(now, [1, 1]).unwrap();
                let (room, queries) = scene.bot_simulation();
                room.finish_tick(&queries, crate::game_clock::FIRST_TICK + index as u32, now)
                    .unwrap();
                let cart = scene.simulation().world.resource::<CartProgress>();
                let active = active.as_bool().unwrap();
                assert_eq!(
                    cart.view.activation.as_ref().map(|stack| stack.state),
                    active.then(|| case["activation_stack"].as_u64().unwrap() as u16)
                );
                let root = &cart.vm.snapshot().unwrap().instances[&ROOT_INSTANCE];
                assert_eq!(
                    root.states
                        .get(&cart.tracking.state)
                        .is_some_and(|state| state.active),
                    active
                );
                for (id, value) in [
                    (10354, Value::Integer(case["clock_rate"].as_i64().unwrap())),
                    (
                        13158,
                        Value::Bool(case["first_section_is_short"].as_bool().unwrap()),
                    ),
                    (
                        30818,
                        Value::Bool(case["first_section_is_final"].as_bool().unwrap()),
                    ),
                ] {
                    let variable = Variable {
                        scope: Scope::Instance,
                        id,
                    };
                    assert_eq!(
                        cart.vm.resolved_variable(ROOT_INSTANCE, variable),
                        Some(if active { value } else { Value::Null })
                    );
                }
                if !active {
                    assert!(
                        cart.view
                            .target_inputs
                            .values()
                            .all(|value| *value == Value::Array(Vec::new()))
                    );
                    assert!(cart.view.push_block.stack.is_none());
                }
            }
        }
    }

    #[test]
    #[ignore = "tier:t3a-runtime: requires a freshly derived 104319 runtime with payload placement bindings"]
    fn prepared_payload_mounts_the_script_and_overrides_from_its_placement() {
        let _runtime = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
        let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/payload-cart-progress-v1.json"
        ))
        .unwrap();
        for case in contract["placement_bindings"].as_array().unwrap() {
            let guid = |key: &str| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
            let mut map = catalog
                .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
                .unwrap();
            let placeable = case["placeable"].as_u64().unwrap() as u32;
            let graph = case["graph"].as_u64().unwrap() as u32;
            let scene = assets
                .prepare_custom(map.clone(), 0, START_IMMEDIATELY)
                .unwrap();
            let cart = scene.simulation().world.resource::<CartProgress>();
            let root = &cart.vm.snapshot().unwrap().instances[&ROOT_INSTANCE];
            assert_eq!(root.graph, graph);
            assert_eq!(root.graph, cart.view.graph);
            for (id, expression) in case["overrides"].as_object().unwrap() {
                let expected = script_expr::evaluate(expression, &mut EmptyContext).unwrap();
                assert_eq!(
                    root.variables.get(&id.parse::<u32>().unwrap()),
                    Some(&expected)
                );
            }

            let placement = map
                .objectives
                .iter_mut()
                .find(|row| row.placeable == Some(placeable))
                .unwrap();
            placement
                .script_bindings
                .retain(|binding| binding.graph != graph);
            let error = assets
                .prepare_custom(map, 0, START_IMMEDIATELY)
                .err()
                .expect("a cart graph in the runtime must also be attached to its placement");
            assert_eq!(
                error.to_string(),
                "payload placement has no unique attached cart graph"
            );
        }
    }
}
