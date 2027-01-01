//! State-scoped control of an owned character while its original body stays alive.

use std::io;

use super::*;
use crate::{
    collision_index::TriangleIndex,
    commands::Command,
    game_replication::{BodyId, TemporaryControl},
    mover::Mover,
    room_script_world::{
        RoomScriptWorld,
        components::{ScriptEnvResource, ScriptPoseComponent},
    },
    script_snapshot_wire::{SceneProjection, SnapshotEncoder},
};

impl RoomSimulation {
    pub(crate) fn temporary_control_request(&mut self, source: BodyId) -> Option<TemporaryControl> {
        let state = self.player_body_mut(source)?;
        if !state.alive() {
            return None;
        }
        state.runtime.as_mut()?.temporary_control()
    }

    pub(crate) fn controllable_pet(
        &self,
        source: BodyId,
        target: u32,
    ) -> Option<(u64, Vec3, i32, u8)> {
        self.player_body(source).filter(|s| s.alive())?;
        let &ecs_entity = self.actors_index().pet_entities.get(&target)?;
        let pet = self.world.get::<RoomPet>(ecs_entity)?;
        (pet.owner == source.entity
            && pet.attach.is_none()
            && pet.vitals.as_ref().is_none_or(|v| v.death().is_none())
            && pet.component.is_some())
        .then_some((pet.definition, pet.position, pet.yaw, pet.team))
    }

    pub(crate) fn temporary_control_camera_orbit(
        &self,
        target: u32,
    ) -> Option<crate::script_init::CameraOrbitSettings> {
        let &ecs_entity = self.actors_index().pet_entities.get(&target)?;
        self.world
            .get::<RoomPet>(ecs_entity)?
            .component
            .as_ref()?
            .active_camera_orbit()
    }

    pub(crate) fn temporary_control_spawn_position(
        &self,
        target: u32,
        mut position: Vec3,
        rays: Option<&TriangleIndex>,
    ) -> Vec3 {
        let probe = self
            .pet(target)
            .and_then(|pet| pet.control_mover.as_ref())
            .map(|mover| {
                let (height, _) = mover.capsule();
                [position[0], position[1] + height * 0.5, position[2]]
            })
            .or_else(|| {
                self.spatial()
                    .spatial_frame
                    .as_ref()
                    .map(|(_, frame)| frame.actor_target_pose(target, position).center())
            })
            .unwrap_or([
                position[0],
                position[1] + crate::mover_settings::MoverSettings::default().stand_height * 0.5,
                position[2],
            ]);
        let site = crate::script_init::Site {
            entity: target,
            instance: 0,
            graph: 0,
            node: None,
        };
        let hit_distance = self
            .spatial()
            .spatial_frame
            .as_ref()
            .and_then(|(_, frame)| {
                frame
                    .ray_cast(site, 0, probe, [0.0, -1.0, 0.0], 3.0)
                    .flatten()
                    .map(|hit| hit.distance)
            })
            .or_else(|| {
                rays.and_then(|index| {
                    index
                        .cast_ray(probe, [0.0, -1.0, 0.0], 3.0, 256)
                        .ok()
                        .flatten()
                        .map(|hit| hit.distance)
                })
            });
        if let Some(distance) = hit_distance {
            let clearance = self
                .temporary_control_camera_orbit(target)
                .filter(|orbit| orbit.ground_collision_lift && orbit.vertical_clearance.is_finite())
                .map_or(0.0, |orbit| orbit.vertical_clearance.max(0.0));
            let floor_y = probe[1] - distance + clearance;
            if position[1] < floor_y {
                position[1] = floor_y;
            }
        }
        position
    }

    /// Remove the summoned entity its owner boards. The swap replaces the body
    /// VM, so a despawn queued by that VM would be lost with it.
    pub(crate) fn retire_boarded_pet(&mut self, owner: u32, definition: u64) {
        let boarded: Vec<u32> = self
            .iter_pets()
            .filter(|(_, pet)| pet.owner == owner && pet.definition == definition)
            .map(|(wire, _)| wire)
            .collect();
        for wire in boarded {
            self.despawn_room_pet(wire);
        }
    }

    pub(crate) fn temporary_control_movement(&self, target: u32) -> Option<Movement> {
        let &ecs_entity = self.actors_index().pet_entities.get(&target)?;
        let pet = self.world.get::<RoomPet>(ecs_entity)?;
        if pet.hidden_by_script {
            return None;
        }
        pet.control_mover.as_ref().map(Mover::pose)
    }

    pub(crate) fn start_temporary_control(
        &mut self,
        source: BodyId,
        target: u32,
        mover: Mover,
    ) -> bool {
        if self.controllable_pet(source, target).is_none() {
            return false;
        }
        let Some(&ecs_entity) = self.actors_index().pet_entities.get(&target) else {
            return false;
        };
        let pose = mover.pose();
        {
            let Some(mut pet) = self.world.get_mut::<RoomPet>(ecs_entity) else {
                return false;
            };
            pet.position = pose.position;
            pet.published_movement = true;
            pet.relative_model_pose = None;
            pet.control_frame_offset = None;
            pet.control_mover = Some(mover);
        }
        if let Some(mut p) = self.world.get_mut::<ScriptPoseComponent>(ecs_entity) {
            p.position = pose.position;
            p.velocity = pose.velocity;
            p.movement = pose;
            p.forward = crate::game_hitscan::direction_for_angles(pose.yaw, pose.pitch);
        }
        if self
            .world
            .get::<crate::room_script_world::components::ScriptMotionOutboxComponent>(ecs_entity)
            .is_none()
        {
            self.world.entity_mut(ecs_entity).insert(
                crate::room_script_world::components::ScriptMotionOutboxComponent::default(),
            );
        }
        true
    }

    pub(crate) fn stop_temporary_control(&mut self, source: BodyId, target: u32) {
        let Some(&ecs_entity) = self.actors_index().pet_entities.get(&target) else {
            return;
        };
        if let Some(mut pet) = self
            .world
            .get_mut::<RoomPet>(ecs_entity)
            .filter(|p| p.owner == source.entity)
        {
            pet.control_mover = None;
            pet.control_frame_offset = None;
            pet.velocity = [0.0; 3];
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn advance_temporary_control(
        &mut self,
        source: BodyId,
        target: u32,
        command: Command,
        rays: &TriangleIndex,
        dt: f64,
        budget: usize,
        blockers: &[crate::contact_cache::CapsulePose],
    ) -> io::Result<bool> {
        if self.controllable_pet(source, target).is_none() {
            return Ok(false);
        }
        let Some(&ecs_entity) = self.actors_index().pet_entities.get(&target) else {
            return Ok(false);
        };
        let frame = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, f)| Arc::clone(f));
        let (mut mover, mut component, mut frame_offset, pet_vitals) = {
            let Some(mut pet) = self.world.get_mut::<RoomPet>(ecs_entity) else {
                return Ok(false);
            };
            let Some(mover) = pet.control_mover.take() else {
                return Ok(false);
            };
            let Some(component) = pet.component.take() else {
                pet.control_mover = Some(mover);
                return Ok(false);
            };
            (
                mover,
                component,
                pet.control_frame_offset,
                pet.vitals.clone(),
            )
        };
        if let Some(mut env) = self.world.get_resource_mut::<ScriptEnvResource>() {
            env.spatial_frame = frame;
        }
        if let Some(ref v) = pet_vitals {
            if v.maximum() > 0.0 {
                if let Some(mut sv) = self
                    .world
                    .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(
                    ecs_entity,
                ) {
                    sv.vitals = v.clone();
                }
                let mut host = RoomScriptWorld::new(&mut self.world, ecs_entity);
                let mut diags: Vec<String> = Vec::new();
                for (var, val) in [
                    (crate::script_init::OWNER_HEALTH, v.total()),
                    (crate::script_init::HUD_HEALTH, v.total()),
                    (crate::script_init::HUD_MAX_HEALTH, v.maximum()),
                ] {
                    if let Err(err) = component.set_entity_variable(
                        var,
                        crate::script_wire::Value::Float(val),
                        &mut host,
                    ) {
                        diags.push(format!("remote control var {var}: {err}"));
                    }
                }
                for msg in diags {
                    self.record_diagnostic(msg);
                }
            }
        }
        if let Some(modifiers) = component.published_movement_modifiers() {
            mover.track_modifiers(command.frame, modifiers);
        }
        let mut fault = None;
        let mut poses = mover.pending_poses(command);
        let step_result = mover.step_pending(
            rays,
            &mut poses,
            dt,
            budget,
            || blockers,
            |mover, command| {
                let pose = mover.pose();
                if let Some(mut p) = self.world.get_mut::<ScriptPoseComponent>(ecs_entity) {
                    p.position = pose.position;
                    p.velocity = pose.velocity;
                    p.movement = pose;
                    p.forward = crate::game_hitscan::direction_for_angles(pose.yaw, pose.pitch);
                    p.throttles = [command.right, command.forward];
                    p.collision_category = mover.collision_category();
                }
                if fault.is_none() {
                    let min_frame =
                        u32::try_from(component.now_ms().div_ceil(crate::script_runtime::FRAME_MS))
                            .unwrap_or(u32::MAX);
                    let offset = *frame_offset.get_or_insert_with(|| {
                        if command.frame <= min_frame {
                            i64::from(min_frame.saturating_add(1)) - i64::from(command.frame)
                        } else {
                            0
                        }
                    });
                    let vm_frame = i64::from(command.frame)
                        .saturating_add(offset)
                        .clamp(i64::from(min_frame), i64::from(u32::MAX))
                        as u32;
                    let vm_command = Command {
                        frame: vm_frame,
                        ..command
                    };
                    if let Some(mut env) = self.world.get_resource_mut::<ScriptEnvResource>() {
                        env.frame = vm_frame;
                    }
                    let mut world = RoomScriptWorld::new(&mut self.world, ecs_entity);
                    fault = component.advance_command(vm_command, &mut world).err();
                    if fault.is_none() {
                        if let Some(shots) = component.take_reported_shots() {
                            if !shots.is_empty() {
                                super::queue_deployable_volley_hits(
                                    &component,
                                    &mut world,
                                    &shots,
                                    vm_frame,
                                );
                            }
                        }
                    }
                    if let Some(mut outbox) = self
                        .world
                        .get_mut::<crate::room_script_world::components::ScriptMotionOutboxComponent>(
                        ecs_entity,
                    ) {
                        for (_, change, _) in outbox.velocity_changes.drain(..) {
                            mover.queue_velocity_change(command.frame.saturating_add(1), change);
                        }
                    }
                }
            },
        );
        let hidden_now = self.deployable_graphs().and_then(|(graphs, _)| {
            let mut host = RoomScriptWorld::new(&mut self.world, ecs_entity);
            super::pet_model_attachment::evaluate_pet_script_controls(
                &component, &graphs, &mut host,
            )
            .map(|(hidden, ..)| hidden)
        });
        let pose = mover.pose();
        if let Some(mut pet) = self.world.get_mut::<RoomPet>(ecs_entity) {
            pet.position = pose.position;
            pet.yaw = pose.yaw;
            pet.velocity = pose.velocity;
            pet.control_frame_offset = frame_offset;
            if let Some(hidden) = hidden_now {
                pet.observe_script_hidden(hidden);
            }
            pet.control_mover = Some(mover);
            pet.component = Some(component);
        }
        step_result.map_err(io::Error::other)?;
        if let Some(error) = fault {
            orpheus_core::log_warn!(
                "remote_control",
                "temporary control VM fault on {:08X}: {error}",
                target
            );
            return Ok(false);
        }
        Ok(true)
    }

    pub(crate) fn temporary_control_command_frame(&self, target: u32) -> Option<u32> {
        let &ecs_entity = self.actors_index().pet_entities.get(&target)?;
        self.world
            .get::<RoomPet>(ecs_entity)?
            .control_mover
            .as_ref()?
            .pose()
            .frame
    }

    pub(crate) fn temporary_control_projection(&self, target: u32) -> Option<SceneProjection<'_>> {
        let &ecs_entity = self.actors_index().pet_entities.get(&target)?;
        let pet = self.world.get::<RoomPet>(ecs_entity)?;
        let snapshot = pet.component.as_ref()?.snapshot()?;
        let (graphs, _) = self.config().script_graphs.as_ref()?;
        let codecs = self
            .config()
            .script_codecs
            .as_deref()
            .or_else(|| self.config().stock_bots.as_ref().map(|c| c.codecs.as_ref()))?;
        Some(SceneProjection {
            snapshot,
            encoder: SnapshotEncoder::new(graphs, codecs),
        })
    }
}
