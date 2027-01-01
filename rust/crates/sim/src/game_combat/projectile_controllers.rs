//! Moving projectile actors addressed by a second activation of the firing ability.

use std::sync::Arc;

use bevy_ecs::entity::Entity;

use crate::{
    game_clock::TICK_PERIOD,
    game_projectiles::ProjectileToken,
    game_replication::BodyId,
    script_graph::{GraphStore, asset_guid, graph_asset_index},
    static_ray::Vec3,
};

use super::{AdmittedFlight, RoomSimulation};

/// Native projectile termination notification. The receiving graph supplies
/// health/status effects, targets and its own post-impact cleanup.
pub const PROJECTILE_TERMINATED: u64 = 0x0240_0000_0000_059d;

pub fn has_termination_script(graphs: &GraphStore, definition: u64) -> bool {
    graphs
        .persistent_projectile(definition)
        .is_some_and(|body| {
            body.graphs
                .iter()
                .filter_map(|binding| graphs.graph(binding.graph?))
                .any(|graph| {
                    graph.nodes.iter().any(|node| {
                        node.class == "STUStatescriptEntryGameMessage"
                            && node
                                .field("m_gameMessage.m_gameMessage")
                                .and_then(asset_guid)
                                == Some(PROJECTILE_TERMINATED)
                    })
                })
        })
}

/// Positive GameMessage ID identifying remote-activatable persistent projectiles
/// (verified 100% exact across build 104319: Concussion Mine, Translocator, Halt!).
const REMOTE_ACTIVATE_MESSAGE: u64 = 0x0240_0000_0000_003F;

fn has_remote_activation_script(graphs: &GraphStore, definition: u64) -> bool {
    graphs
        .persistent_projectile(definition)
        .is_some_and(|body| {
            body.graphs
                .iter()
                .filter_map(|binding| graphs.graph(binding.graph?))
                .any(|graph| {
                    graph.nodes.iter().any(|node| {
                        node.class == "STUStatescriptEntryGameMessage"
                            && node
                                .field("m_gameMessage.m_gameMessage")
                                .and_then(asset_guid)
                                == Some(REMOTE_ACTIVATE_MESSAGE)
                    })
                })
        })
}

pub struct FlightPull {
    pub activate: u64,
    pub radius: f64,
    pub speed: f64,
    pub delay: u32,
    pub move_timeout: u32,
    pub requested: bool,
    pub since: Option<u32>,
    pub targets: Vec<u32>,
}

impl FlightPull {
    pub fn from_definition(graphs: &GraphStore, definition: u64) -> Option<Self> {
        let binding = graphs.persistent_projectile(definition)?;
        binding
            .graphs
            .iter()
            .filter_map(|b| graphs.graph(b.graph?))
            .find_map(|graph| {
                let (entry, tracker) = graph.nodes.iter().find_map(|entry| {
                    if entry.class != "STUStatescriptEntryGameMessage" {
                        return None;
                    }
                    entry
                        .links("m_outPlug")
                        .filter(|(_, plug)| {
                            *plug == crate::schema::fields::PROJECTILE_CONTROLLER_LINK
                        })
                        .filter_map(|(pos, _)| graph.node(pos?))
                        .find(|n| n.class == "STUStatescriptStateTrackTargets")
                        .map(|n| (entry, n))
                })?;
                let (play, speed, timeout) = graph.nodes.iter().find_map(|n| {
                    if n.class != "STUStatescriptActionPlayScript" {
                        return None;
                    }
                    let recipient = graphs.graph(graph_asset_index(asset_guid(
                        n.field("m_script.m_graph")?,
                    )?)?)?;
                    let movement = recipient
                        .nodes
                        .iter()
                        .find(|m| m.class == "STUStatescriptStateMoveTo")?;
                    let lifetime = recipient.nodes.iter().find(|node| {
                        node.class == "STUStatescriptStateWait"
                            && node
                                .links("m_subgraphPlug")
                                .any(|(pos, _)| pos == Some(movement.pos))
                    })?;
                    Some((
                        n,
                        movement.field("m_speed.m_value")?.as_f64()?,
                        lifetime.field("m_timeout.m_value")?.as_f64()?,
                    ))
                })?;
                let wait = play
                    .links("m_outPlug")
                    .filter_map(|(pos, _)| graph.node(pos?))
                    .find(|n| n.class == "STUStatescriptStateWait")?;
                let seconds = wait.field("m_timeout.m_value")?.as_f64()?;
                let radius = tracker.field("m_radius.m_value")?.as_f64()?;
                if [seconds, timeout, radius, speed]
                    .iter()
                    .any(|value| !value.is_finite() || *value < 0.0)
                    || radius == 0.0
                    || speed == 0.0
                {
                    return None;
                }
                Some(Self {
                    activate: asset_guid(entry.field("m_gameMessage.m_gameMessage")?)?,
                    radius,
                    speed,
                    delay: (seconds / TICK_PERIOD.as_secs_f64()).ceil() as u32,
                    move_timeout: (timeout / TICK_PERIOD.as_secs_f64()).ceil() as u32,
                    requested: false,
                    since: None,
                    targets: Vec::new(),
                })
            })
    }

    #[cfg(test)]
    pub(super) fn receive(&mut self, message: u64) {
        if message == self.activate {
            self.requested = true;
        }
    }
}

impl RoomSimulation {
    pub(super) fn advance_projectile_pulls(
        &mut self,
        queries: &crate::scene_assets::BotQueries<'_>,
        tick: u32,
    ) -> Result<(), super::CombatError> {
        let Some(frame) = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, frame)| Arc::clone(frame))
        else {
            return Ok(());
        };
        let wires: Vec<_> = self
            .iter_deployables()
            .filter_map(|(wire, dep)| {
                dep.pull
                    .as_ref()
                    .filter(|pull| pull.requested)
                    .map(|_| wire)
            })
            .collect();
        let mut moves = Vec::new();
        let mut retired = Vec::new();
        for wire in wires {
            let Some(mut dep) = self.deployable_mut(wire) else {
                continue;
            };
            let position = dep.position;
            let owner = dep.owner;
            let team = dep.team;
            let Some(pull) = dep.pull.as_mut() else {
                continue;
            };
            let since = *pull.since.get_or_insert(tick);
            if tick == since {
                for candidate in frame.candidates() {
                    if candidate.entity == owner
                        || (!queries.free_for_all() && candidate.team == Some(team))
                    {
                        continue;
                    }
                    let Some((feet, _)) = frame.actor_pose(candidate.entity) else {
                        continue;
                    };
                    let pose = frame.actor_target_pose(candidate.entity, feet);
                    let centre = [feet[0], feet[1] + pose.height * 0.5, feet[2]];
                    if pose.surface_distance(position, None) <= pull.radius
                        && frame.line_clear(position, centre) == Some(true)
                    {
                        pull.targets.push(candidate.entity);
                    }
                }
            }
            let age = tick.saturating_sub(since);
            if age < pull.delay {
                continue;
            }
            if age > pull.delay.saturating_add(pull.move_timeout) {
                retired.push(wire);
                continue;
            }
            let before = moves.len();
            let step = pull.speed * TICK_PERIOD.as_secs_f64();
            for &target in &pull.targets {
                let Some((feet, _)) = frame.actor_pose(target) else {
                    continue;
                };
                let pose = frame.actor_target_pose(target, feet);
                let delta = [
                    position[0] - feet[0],
                    position[1] - (feet[1] + pose.height * 0.5),
                    position[2] - feet[2],
                ];
                let distance = crate::static_ray::norm(delta);
                if distance > 0.05 {
                    moves.push((
                        target,
                        std::array::from_fn(|i| feet[i] + delta[i] * step.min(distance) / distance),
                    ));
                }
            }
            if moves.len() == before {
                retired.push(wire);
            }
        }
        for (target, point) in moves {
            if !self.actor_is_cc_immune(target, tick) {
                self.sweep_actor_to(queries, target, point, tick)?;
            }
        }
        for wire in retired {
            self.retire_projectile_controller(wire);
        }
        Ok(())
    }
    /// Bind an emitted projectile entity ID into the shooter's authored output variable.
    pub fn bind_player_projectile_output(
        &mut self,
        source: u32,
        instance: u16,
        variable: crate::script_expr::Variable,
        wire: u32,
    ) -> bool {
        let Some(&entity) = self.actors_index().players_by_wire.get(&source) else {
            return false;
        };
        let Some(mut state) = self.world.get_mut::<super::PlayerBodyState>(entity) else {
            return false;
        };
        state
            .runtime
            .as_mut()
            .is_some_and(|runtime| runtime.bind_projectile_output(instance, variable, wire))
    }

    pub(super) fn start_projectile_controller(
        &mut self,
        owner: BodyId,
        team: u8,
        tick: u32,
        launch: &mut AdmittedFlight,
    ) {
        let Some((shot, definition)) = launch.flight.source_volley.zip(launch.flight.definition())
        else {
            return;
        };
        // Leave the flight on the normal launch/retirement path. Its
        // landing script must start at contact, not on the moving actor.
        if let (Some(spawn), Some((graphs, _))) =
            (launch.impact_spawn, &self.config().script_graphs)
        {
            if spawn.arms_on_impact(graphs, definition) {
                return;
            }
        }
        let Some(state) = self.player_body(owner) else {
            return;
        };
        let yaw = state.mover.pose().yaw;
        let output = state
            .runtime
            .as_ref()
            .and_then(|runtime| runtime.projectile_output(&shot));
        let has_termination = self
            .config()
            .script_graphs
            .as_ref()
            .is_some_and(|(graphs, _)| has_termination_script(graphs, definition));
        let pull = if has_termination {
            None
        } else {
            self.config()
                .script_graphs
                .as_ref()
                .and_then(|(graphs, _)| FlightPull::from_definition(graphs, definition))
        };
        let has_root_graphs = self.config().script_graphs.as_ref().is_some_and(|(g, _)| {
            g.persistent_projectile(definition)
                .is_some_and(|p| !p.graphs.is_empty())
        });
        if !has_termination && !has_root_graphs && output.is_none() && pull.is_none() {
            return;
        }
        let Some(wire) = self.spawn_scripted_projectile_actor(
            owner.entity,
            team,
            definition,
            launch.flight.position(),
            launch.flight.velocity(),
            yaw,
            tick,
            launch.token,
            pull,
        ) else {
            return;
        };
        let bound = output.is_none_or(|variable| {
            self.bind_player_projectile_output(owner.entity, shot.instance, variable, wire)
        });
        if !bound {
            self.retire_projectile_controller(wire);
            return;
        }
        launch.flight.landing_fuse =
            self.config()
                .script_graphs
                .as_ref()
                .is_some_and(|(graphs, _)| {
                    graphs
                        .persistent_projectile(definition)
                        .and_then(|body| super::deployables::fuse::script(graphs, body))
                        .is_some()
                });
        launch.flight.script_entity = Some(wire);
        if let Some(presentation) = launch.presentation.as_mut() {
            Arc::make_mut(presentation).script_actor = Some(wire);
        }
        if launch
            .impact_spawn
            .is_some_and(|spawn| spawn.definition == definition)
        {
            // Keep the persistent entity identity instead of creating a second landed copy.
            launch.impact_spawn = None;
        }
    }

    pub(super) fn position_projectile_controller(&mut self, flight: Entity, _tick: u32) {
        let Some((wire, point, velocity, parked, rebounded)) =
            self.world.get::<AdmittedFlight>(flight).and_then(|active| {
                Some((
                    active.flight.script_entity?,
                    active.flight.position(),
                    active.flight.velocity(),
                    active.flight.is_parked(),
                    active.flight.has_rebounded(),
                ))
            })
        else {
            return;
        };
        let ecs_entity = self.deployable_mut(wire).map(|mut dep| {
            dep.position = point;
            dep.projectile_velocity = velocity;
            dep.projectile_controller_stopped |= parked;
            dep.script_motion.rebounded |= rebounded;
            dep.ecs_entity
        });
        if let Some(ecs) = ecs_entity {
            if let Some(mut pose) =
                self.world
                    .get_mut::<crate::room_script_world::components::ScriptPoseComponent>(ecs)
            {
                pose.position = point;
            }
        }
    }

    /// The authored landing entry arms a device. The termination entry
    /// alone may instead dismantle it. Never restart the fuse on later bounces.
    pub(super) fn notify_projectile_landing(&mut self, flight: Entity, tick: u32) {
        let Some(wire) = self
            .world
            .get::<AdmittedFlight>(flight)
            .and_then(|a| a.flight.script_entity)
        else {
            return;
        };
        let Some(mut dep) = self.deployable_mut(wire) else {
            return;
        };
        let owner = dep.owner;
        if let Some(component) = dep.component.as_mut() {
            if let Err(err) = component.queue_frame_message_from(
                tick.saturating_add(1),
                owner,
                super::deployables::fuse::LANDED,
                Default::default(),
            ) {
                self.record_diagnostic(format!("projectile landing for {wire:#x}: {err}"));
            }
        }
    }

    pub(super) fn finish_projectile_controller(
        &mut self,
        flight: Entity,
        point: Vec3,
        impact: bool,
        expired: bool,
        tick: u32,
    ) -> bool {
        let Some((wire, velocity, is_remote_sticky)) =
            self.world.get::<AdmittedFlight>(flight).and_then(|active| {
                Some((
                    active.flight.script_entity?,
                    active.flight.velocity(),
                    active.flight.sticks_on_impact(),
                ))
            })
        else {
            return false;
        };
        if !impact && !expired {
            self.retire_projectile_controller(wire);
            return false;
        }
        if impact
            && !expired
            && self
                .world
                .get::<AdmittedFlight>(flight)
                .is_some_and(|a| !a.flight.touched_terrain)
        {
            self.notify_projectile_landing(flight, tick);
        }
        let mut queued = false;
        let mut termination_queued = false;
        let mut pull_diag: Option<String> = None;
        let mut pull_retained = false;
        let has_termination = self.deployable(wire).is_some_and(|dep| {
            self.config()
                .script_graphs
                .as_ref()
                .is_some_and(|(graphs, _)| has_termination_script(graphs, dep.definition))
        });
        let has_remote_activation = self.deployable(wire).is_some_and(|dep| {
            self.config()
                .script_graphs
                .as_ref()
                .is_some_and(|(graphs, _)| has_remote_activation_script(graphs, dep.definition))
        });
        let mut ecs_to_sync = None;
        let mut retain_sticky = false;
        if let Some(mut dep) = self.deployable_mut(wire) {
            if dep.projectile_controller_stopped {
                return true;
            }
            dep.position = point;
            dep.projectile_velocity = if impact { [0.0; 3] } else { velocity };
            dep.projectile_controller_stopped = true;
            ecs_to_sync = Some(dep.ecs_entity);
            if impact
                && !expired
                && is_remote_sticky
                && has_remote_activation
                && !has_termination
                && dep.pull.is_none()
            {
                dep.retain_while_remote_active = true;
                retain_sticky = true;
            } else if has_termination {
                let owner = dep.owner;
                if let Some(component) = dep.component.as_mut() {
                    termination_queued = component
                        .queue_frame_message_from(
                            tick.saturating_add(1),
                            owner,
                            PROJECTILE_TERMINATED,
                            Default::default(),
                        )
                        .is_ok_and(|receivers| receivers > 0);
                    queued = termination_queued;
                }
            }
            if let Some(pull) = dep.pull.as_mut() {
                pull.requested = true;
                pull_retained = true;
                let activate = pull.activate;
                let owner = dep.owner;
                if let Some(component) = dep.component.as_mut() {
                    if let Err(err) = component.queue_room_message_from(
                        owner,
                        crate::script_init::RoomMessage {
                            id: activate,
                            parameters: Default::default(),
                        },
                    ) {
                        pull_diag = Some(format!("deployable pull activate: {err}"));
                    }
                    queued = true;
                }
            }
        }
        if let Some(msg) = pull_diag {
            self.record_diagnostic(msg);
        }
        if let Some(ecs) = ecs_to_sync {
            if let Some(mut pose) =
                self.world
                    .get_mut::<crate::room_script_world::components::ScriptPoseComponent>(ecs)
            {
                pose.position = point;
            }
        }
        if retain_sticky {
            // Persistent remote-detonated sticky mines (e.g. Concussion Mine):
            // freeze controller in place without firing 0x59D so flight stays
            // retained and emits settled motion until remote detonation retires it.
            return false;
        }
        if !queued && !pull_retained {
            self.retire_projectile_controller(wire);
        }
        termination_queued
    }

    pub fn retire_projectile_controller(&mut self, wire: u32) {
        if self.remove_deployable_entity(wire).is_some() {
            Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(wire);
            self.events_mut().retired_enemies.push(wire);
        }
    }

    pub fn scripted_projectile_positions(
        &self,
    ) -> impl Iterator<Item = (u32, u32, ProjectileToken, Vec3)> + '_ {
        self.iter_deployables().filter_map(|(wire, dep)| {
            Some((wire, dep.owner, dep.native_projectile_token?, dep.position))
        })
    }

    /// Supply corrections after a rebound as well as the final resting pose.
    /// Until first contact, the native client predicts the original trajectory.
    pub fn settled_scripted_projectile_positions(
        &self,
    ) -> impl Iterator<Item = (u32, u32, ProjectileToken, Vec3, Vec3)> + '_ {
        self.iter_deployables().filter_map(|(wire, dep)| {
            if !(dep.projectile_controller_stopped || dep.script_motion.rebounded)
                || dep.retain_while_remote_active
            {
                return None;
            }
            Some((
                wire,
                dep.owner,
                dep.native_projectile_token?,
                dep.position,
                dep.projectile_velocity,
            ))
        })
    }

    pub fn projectile_script_binding(&self, entity: u32) -> Option<(u32, ProjectileToken, Vec3)> {
        let dep = self.deployable(entity)?;
        Some((dep.owner, dep.native_projectile_token?, dep.position))
    }

    /// Scripted companions (pets) present their authored visual roots to every
    /// peer, independent of the persistent-projectile catalog: a summoned
    /// character's create record registers it as a tracked scene entity, and
    /// this projection feeds its StateScript stream to the delivery loop the
    /// same way tracked bots are presented. A pet whose script has not finished
    /// initializing still presents its deliverable branches: any top-level
    /// branch whose ancestor chain carries no blocking diagnostic.
    pub fn summoned_character_projections(
        &self,
    ) -> impl Iterator<
        Item = (
            crate::script_snapshot_wire::SceneProjection<'_>,
            Option<Vec<u16>>,
        ),
    > + '_ {
        let graphs = self
            .config()
            .script_graphs
            .as_ref()
            .map(|(g, _)| g.as_ref());
        let codecs = self.config().script_codecs.as_deref();
        self.iter_pets().filter_map(move |(_, pet)| {
            let (graphs, codecs) = graphs.zip(codecs)?;
            // The mover, model controls and weapon are independent scripts on
            // the same actor. Keep complete branches when a utility root
            // lacks a server observation.
            let snapshot = pet.component.as_ref()?.snapshot()?;
            let selected = if snapshot.initialization_complete() {
                None
            } else {
                let mut ids = Vec::new();
                for &id in snapshot.instances.keys() {
                    let mut ancestor = Some(id);
                    while let Some(current) = ancestor {
                        let branch = snapshot.instances.get(&current)?;
                        if branch.is_server_only()
                            || graphs.graph(branch.graph).is_none_or(|graph| {
                                snapshot.diagnostics.iter().any(|d| {
                                    d.site.instance == current
                                        && crate::script_snapshot_wire::SnapshotEncoder::
                                            scene_diagnostic_blocks(graph, d)
                                })
                            })
                        {
                            break;
                        }
                        ancestor = branch.parent.map(|parent| parent.0);
                    }
                    if ancestor.is_none() {
                        ids.push(id);
                    }
                }
                if ids.is_empty() {
                    return None;
                }
                Some(ids)
            };
            Some((
                crate::script_snapshot_wire::SceneProjection {
                    snapshot,
                    encoder: crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs),
                },
                selected,
            ))
        })
    }

    pub fn projectile_actor_projections(
        &self,
    ) -> impl Iterator<
        Item = (
            crate::script_snapshot_wire::SceneProjection<'_>,
            Option<u16>,
        ),
    > {
        let graphs = self
            .config()
            .script_graphs
            .as_ref()
            .map(|(g, _)| g.as_ref());
        let codecs = self.config().script_codecs.as_deref();
        self.iter_deployables().filter_map(move |(_, deployable)| {
            let (graphs, codecs) = graphs.zip(codecs)?;
            let Some(definition) = graphs.persistent_projectile(deployable.definition) else {
                let body = graphs.entity_body(deployable.definition)?;
                if !body.components.contains("STUStatescriptComponent") {
                    return None;
                }
                let snapshot = deployable.component.as_ref()?.snapshot()?;
                if snapshot.instances.is_empty() || !snapshot.diagnostics.is_empty() {
                    return None;
                }
                let has_remote_state = snapshot.instances.values().any(|inst| {
                    graphs.graph(inst.graph).is_some_and(|g| {
                        inst.states.iter().any(|(&raw, st)| {
                            st.active && g.state(usize::from(raw)).is_some_and(|n| n.remote >= 0)
                        })
                    })
                });
                if !has_remote_state {
                    return None;
                }
                return Some((
                    crate::script_snapshot_wire::SceneProjection {
                        snapshot,
                        encoder: crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs),
                    },
                    None,
                ));
            };
            let scripted = definition.components.contains("STUStatescriptComponent");
            if !scripted
                && deployable.native_projectile_token.is_none()
                && deployable.pull.is_none()
            {
                return None;
            }
            let snapshot = deployable.component.as_ref()?.snapshot()?;
            if snapshot.instances.is_empty() {
                return None;
            }
            let root = if deployable.native_projectile_token.is_none()
                && snapshot.initialization_complete()
            {
                None
            } else {
                let primary = definition.graphs.first().and_then(|binding| binding.graph);
                let (&id, _) = snapshot.instances.iter().find(|(id, inst)| {
                    primary.is_none_or(|primary| inst.graph == primary)
                        && inst.parent.is_none()
                        && !snapshot.diagnostics.iter().any(|d| {
                            d.site.instance == **id
                                && d.issue != crate::script_init::Issue::ObservationUnavailable
                        })
                })?;
                Some(id)
            };
            Some((
                crate::script_snapshot_wire::SceneProjection {
                    snapshot,
                    encoder: crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs),
                },
                root,
            ))
        })
    }

    /// Replicate live StateScript snapshots for `RoomPet` entities whose retail
    /// definition declares `STUStatescriptComponent` and that have at least one
    /// active remote-synchronized instance (e.g. Mei Cryo Block `0x090B` running
    /// `0x0623` `[1571:18]` with `slot 23 = 0` and synced var `0x28`).
    pub fn pet_script_projections(
        &self,
    ) -> impl Iterator<
        Item = (
            crate::script_snapshot_wire::SceneProjection<'_>,
            Option<Vec<u16>>,
        ),
    > {
        let graphs = self
            .config()
            .script_graphs
            .as_ref()
            .map(|(g, _)| g.as_ref());
        let codecs = self.config().script_codecs.as_deref();
        self.iter_pets().filter_map(move |(_, pet)| {
            if pet.hidden_by_script
                || pet.control_mover.is_some()
                || pet.vitals.as_ref().is_some_and(|v| v.death().is_some())
            {
                return None;
            }
            let (graphs, codecs) = graphs.zip(codecs)?;
            let body = graphs.entity_body(pet.definition)?;
            if !body.components.contains("STUStatescriptComponent") {
                return None;
            }
            let snapshot = pet.component.as_ref()?.snapshot()?;
            if snapshot.instances.is_empty() {
                return None;
            }
            let selected = if snapshot.diagnostics.is_empty() {
                None
            } else {
                let mut ids = Vec::new();
                for &id in snapshot.instances.keys() {
                    let mut ancestor = Some(id);
                    while let Some(current) = ancestor {
                        let branch = snapshot.instances.get(&current)?;
                        if branch.is_server_only()
                            || graphs.graph(branch.graph).is_none_or(|graph| {
                                snapshot.diagnostics.iter().any(|d| {
                                    d.site.instance == current
                                        && crate::script_snapshot_wire::SnapshotEncoder::
                                            scene_diagnostic_blocks(graph, d)
                                })
                            })
                        {
                            break;
                        }
                        ancestor = branch.parent.map(|parent| parent.0);
                    }
                    if ancestor.is_none() {
                        ids.push(id);
                    }
                }
                if ids.is_empty() {
                    return None;
                }
                Some(ids)
            };
            let has_remote_state = match selected.as_deref() {
                Some(ids) => ids.iter().any(|id| {
                    snapshot.instances.get(id).is_some_and(|inst| {
                        graphs.graph(inst.graph).is_some_and(|g| {
                            inst.states.iter().any(|(&raw, st)| {
                                st.active
                                    && g.state(usize::from(raw)).is_some_and(|n| n.remote >= 0)
                            })
                        })
                    })
                }),
                None => snapshot.instances.values().any(|inst| {
                    graphs.graph(inst.graph).is_some_and(|g| {
                        inst.states.iter().any(|(&raw, st)| {
                            st.active && g.state(usize::from(raw)).is_some_and(|n| n.remote >= 0)
                        })
                    })
                }),
            };
            if !has_remote_state {
                return None;
            }
            Some((
                crate::script_snapshot_wire::SceneProjection {
                    snapshot,
                    encoder: crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs),
                },
                selected,
            ))
        })
    }

    /// When a solid unattached pet spawns with an active remote-synced state
    /// that suppresses collision with its owner (`STU_96DB5529` or
    /// `STU_316CFEF2` row `m_A9561CA0 == 23`), stage its `OP_CREATE` pose
    /// below the floor until the client acknowledges that `SceneScript`,
    /// avoiding a 1-RTT capsule pushout while keeping server coordinates intact.
    pub(super) fn stage_pet_create_for_collision_script(&mut self, pet_id: u32) {
        let Some(&ecs) = self.actors_index().pet_entities.get(&pet_id) else {
            return;
        };
        let should_stage = {
            let Some(graphs) = self
                .config()
                .script_graphs
                .as_ref()
                .map(|(g, _)| g.as_ref())
            else {
                return;
            };
            let Some(pet) = self.world.get::<super::deployables::RoomPet>(ecs) else {
                return;
            };
            if pet.attach.is_some() {
                return;
            }
            let Some(body) = graphs.entity_body(pet.definition) else {
                return;
            };
            if !body.components.contains("STUContactSetComponent")
                || !body.components.contains("STUStatescriptComponent")
            {
                return;
            }
            let Some(snapshot) = pet.component.as_ref().and_then(|c| c.snapshot()) else {
                return;
            };
            snapshot.instances.values().any(|inst| {
                graphs.graph(inst.graph).is_some_and(|g| {
                    inst.states.iter().any(|(&raw, st)| {
                        if !st.active {
                            return false;
                        }
                        let Some(node) = g.state(usize::from(raw)) else {
                            return false;
                        };
                        if node.remote < 0 {
                            return false;
                        }
                        if node.class == crate::schema::classes::PROJECTILE_CTRL_MODIFIER_STATE {
                            return true;
                        }
                        node.class == crate::schema::classes::MOVEMENT_MODIFIER_STATE
                            && node
                                .fields
                                .get(crate::schema::fields::DEPLOYABLE_STEP_PARAM_B)
                                .and_then(serde_json::Value::as_array)
                                .is_some_and(|rows| {
                                    rows.iter().any(|row| {
                                        row.get(crate::schema::fields::DEPLOYABLE_STEP_PARAM_A)
                                            .and_then(serde_json::Value::as_u64)
                                            == Some(23)
                                    })
                                })
                    })
                })
            })
        };
        if !should_stage {
            return;
        }
        let owner_reveal_frame = self
            .world
            .get::<super::deployables::RoomPet>(ecs)
            .map(|pet| pet.owner)
            .and_then(|owner| self.actors_index().players_by_wire.get(&owner).copied())
            .and_then(|ent| self.world.get::<super::PlayerBodyState>(ent))
            .and_then(|body| body.mover.pose().frame)
            .map_or(0, |frame| frame.saturating_add(1));
        if let Some(mut pet) = self.world.get_mut::<super::deployables::RoomPet>(ecs) {
            pet.stage_pose_reveal_frame = Some(owner_reveal_frame);
            pet.published_movement = true;
        }
        for update in &mut self.events_mut().created {
            if update.entity == pet_id {
                stage_pet_create_pose(update);
                break;
            }
        }
    }

    /// Reveal frame for a `RoomPet` whose `OP_CREATE` pose was staged out of
    /// capsule overlap until its initial `SceneScript` is acknowledged and the
    /// world clock reaches `owner_frame + 1`.
    pub fn pet_staged_reveal_frame(&self, entity: u32) -> Option<u32> {
        self.actors_index()
            .pet_entities
            .get(&entity)
            .and_then(|&ecs| self.world.get::<super::deployables::RoomPet>(ecs))
            .and_then(|pet| pet.stage_pose_reveal_frame)
    }
}

pub(super) const STAGED_SCRIPT_POSE_DROP_Y: f64 = 4.0;

pub(super) fn stage_pet_create_pose(update: &mut crate::world::EntityUpdate) {
    if let Some(crate::world::Operation::Create(create)) = &mut update.operation {
        create.position[1] -= STAGED_SCRIPT_POSE_DROP_Y as f32;
        if let Some(mv) = create.movement.as_mut() {
            mv.position[1] -= STAGED_SCRIPT_POSE_DROP_Y;
        }
    }
}

#[cfg(test)]
mod tests;
