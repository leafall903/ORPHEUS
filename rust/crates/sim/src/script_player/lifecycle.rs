use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

use super::unsupported;
use crate::{
    commands::Command,
    game_combat::{PosedShot, script_eye_position},
    game_instance::TeamMemberCounts,
    game_parameters::{ClientWheelAction, ClientWheelUse},
    game_projectiles::ProjectileLeases,
    game_replication::{BodyStep, OwnerBodyRuntime, OwnerRoomActivity},
    mover::Mover,
    mover_modifiers::{Modifier, ModifierKey},
    pve_encounter::messages::{DefenderMessage, DefenderSighting, SIGHTING},
    script_codecs::CodecTable,
    script_init::{
        Component, HostEvent, HostHealthContext, InitFault, MoveToKey, RoomMessage,
        RoomPublication, ScriptedMotion, Snapshot,
    },
    script_runtime::FRAME_MS,
    script_snapshot_wire::SnapshotEncoder,
    script_wire::Value,
    vitals::{Damage, Death, Vitals},
    world::Component as EntityComponent,
};

#[cfg(test)]
mod body_publications_tests;

pub struct PlayerBodyRuntime {
    pub(super) component: Component,
    pub(super) room_membership: Option<crate::room_membership::BodyMembership>,
    pub(super) ecs: bevy_ecs::world::World,
    pub(super) subject: bevy_ecs::entity::Entity,
    pub(super) codecs: Arc<CodecTable>,
    pub(super) modifiers: Option<BTreeMap<ModifierKey, Modifier>>,
    pub(super) leases: ProjectileLeases,
    pub(super) frame: u32,
    pub(super) wheel_delivery_frame: u32,
    pub(super) charge_binding: Option<super::charge::ChargeBinding>,
    /// Cached frame-based reconciliation eligibility, recomputed from the VM's
    /// active state indices on every completed posed step (never a kit-wide
    /// static veto).
    pub(super) continuous_corrections: bool,
    /// Mounted `(graph, raw)` mobility blocker sites: the only states whose
    /// active window blanks `continuous_corrections`.
    pub(super) movement_blockers: Arc<BTreeSet<(u32, u16)>>,
    /// Set by the processed step that retired an active owner drive through a
    /// fresh raw command jump (player cancellation), stamped with that command
    /// frame; consumed once, and always cleared, by `take_owner_motion_release`.
    pub(super) drive_jump_cancelled: Option<u32>,
    pub(super) ult_charge_scale: f64,
    pub(super) ult_charge_inhibited: bool,
    pub(super) diagnostics: Vec<String>,
    pub(super) foreign_var_cache: BTreeMap<(u32, u32), crate::script_wire::Value>,
}

/// One-shot cancellation classification for the owner movement drive:
/// the drive was live when the step began and survived the arrival report,
/// the VM alone retired it (`pre -> None`, not a replacement), and the jump
/// bit is pressed by this command only (raw `commands::JUMP`, not held).
pub(super) fn is_jump_cancellation(
    drive_before_step: bool,
    drive_before_vm: bool,
    drive_after_vm: bool,
    jump_held: bool,
    jump_pressed: bool,
) -> bool {
    drive_before_step && drive_before_vm && !drive_after_vm && !jump_held && jump_pressed
}

impl PlayerBodyRuntime {
    /// Detach the live StateScript `Component` when transferring an alternate
    /// possessable entity out of player control into an unpossessed room entity.
    pub fn into_component(self) -> Component {
        self.component
    }

    pub(super) fn env(&self) -> &crate::room_script_world::components::ScriptEnvResource {
        self.ecs
            .resource::<crate::room_script_world::components::ScriptEnvResource>()
    }

    pub(super) fn env_mut(
        &mut self,
    ) -> &mut crate::room_script_world::components::ScriptEnvResource {
        self.ecs
            .resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
            .into_inner()
    }

    /// Recompute the cached reconciliation eligibility from the VM's active
    /// state indices, once: skipped entirely for kits without mounted
    /// blocker sites. Runs at spawn and on completed posed steps.
    pub(super) fn refresh_movement_eligibility(&mut self) {
        if self.movement_blockers.is_empty() {
            return;
        }
        let Some(snapshot) = self.snapshot() else {
            return;
        };
        let blockers = &self.movement_blockers;
        let conflicting = snapshot.instances.iter().any(|(_, instance)| {
            instance
                .states
                .iter()
                .any(|(raw, state)| state.active && blockers.contains(&(instance.graph, *raw)))
        });
        self.continuous_corrections = !conflicting;
    }

    pub(super) fn subject_comp(
        &self,
    ) -> &crate::room_script_world::components::ScriptSubjectComponent {
        self.ecs
            .get::<crate::room_script_world::components::ScriptSubjectComponent>(self.subject)
            .expect("player body subject")
    }

    pub(super) fn subject_comp_mut(
        &mut self,
    ) -> &mut crate::room_script_world::components::ScriptSubjectComponent {
        self.ecs
            .get_mut::<crate::room_script_world::components::ScriptSubjectComponent>(self.subject)
            .expect("player body subject")
            .into_inner()
    }

    pub(super) fn pose(&self) -> &crate::room_script_world::components::ScriptPoseComponent {
        self.ecs
            .get::<crate::room_script_world::components::ScriptPoseComponent>(self.subject)
            .expect("player body pose")
    }

    pub(super) fn pose_mut(
        &mut self,
    ) -> &mut crate::room_script_world::components::ScriptPoseComponent {
        self.ecs
            .get_mut::<crate::room_script_world::components::ScriptPoseComponent>(self.subject)
            .expect("player body pose")
            .into_inner()
    }

    pub fn clear_recall_history(&mut self) {
        let pose = self.pose_mut();
        pose.recall_history.clear();
        pose.recall_rewind = None;
        pose.blink_sweep = None;
    }

    pub(super) fn vitals_comp(
        &self,
    ) -> &crate::room_script_world::components::ScriptVitalsComponent {
        self.ecs
            .get::<crate::room_script_world::components::ScriptVitalsComponent>(self.subject)
            .expect("player body vitals")
    }

    pub(super) fn vitals_comp_mut(
        &mut self,
    ) -> &mut crate::room_script_world::components::ScriptVitalsComponent {
        self.ecs
            .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(self.subject)
            .expect("player body vitals")
            .into_inner()
    }

    pub(super) fn tags_mods(
        &self,
    ) -> &crate::room_script_world::components::ScriptTagsAndModsComponent {
        self.ecs
            .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(self.subject)
            .expect("player body tags/mods")
    }

    pub(super) fn tags_mods_mut(
        &mut self,
    ) -> &mut crate::room_script_world::components::ScriptTagsAndModsComponent {
        self.ecs
            .get_mut::<crate::room_script_world::components::ScriptTagsAndModsComponent>(
                self.subject,
            )
            .expect("player body tags/mods")
            .into_inner()
    }

    pub(super) fn motion_outbox(
        &self,
    ) -> &crate::room_script_world::components::ScriptMotionOutboxComponent {
        self.ecs
            .get::<crate::room_script_world::components::ScriptMotionOutboxComponent>(self.subject)
            .expect("player body motion outbox")
    }

    pub(super) fn motion_outbox_mut(
        &mut self,
    ) -> &mut crate::room_script_world::components::ScriptMotionOutboxComponent {
        self.ecs
            .get_mut::<crate::room_script_world::components::ScriptMotionOutboxComponent>(
                self.subject,
            )
            .expect("player body motion outbox")
            .into_inner()
    }

    pub(super) fn owner_input(
        &self,
    ) -> &crate::room_script_world::components::ScriptOwnerInputComponent {
        self.ecs
            .get::<crate::room_script_world::components::ScriptOwnerInputComponent>(self.subject)
            .expect("player body owner input")
    }

    pub(super) fn owner_input_mut(
        &mut self,
    ) -> &mut crate::room_script_world::components::ScriptOwnerInputComponent {
        self.ecs
            .get_mut::<crate::room_script_world::components::ScriptOwnerInputComponent>(
                self.subject,
            )
            .expect("player body owner input")
            .into_inner()
    }

    pub(super) fn requests_outbox_mut(
        &mut self,
    ) -> &mut crate::room_script_world::components::ScriptRequestsOutboxComponent {
        self.ecs
            .get_mut::<crate::room_script_world::components::ScriptRequestsOutboxComponent>(
                self.subject,
            )
            .expect("player body requests outbox")
            .into_inner()
    }

    pub(super) fn own_filter_flags(&self) -> u64 {
        let mut flags = self.subject_comp().body_filter;
        if self
            .env()
            .graphs
            .mode_scripts(self.env().mode)
            .is_some_and(|s| s.is_pve_encounter())
        {
            flags |= 1;
            if self.vitals_comp().vitals.death().is_some() {
                flags |= 0x10;
            }
        }
        flags
    }

    pub(super) fn record_command_view(&mut self, frame: u32) {
        const HISTORY_FRAMES: usize = 64;
        let pose = self.pose_mut();
        if let Some(eye) = pose.eye_position {
            if pose.command_views.len() == HISTORY_FRAMES {
                pose.command_views.pop_front();
            }
            let direction =
                crate::game_hitscan::direction_for_angles(pose.movement.yaw, pose.movement.pitch);
            pose.command_views
                .push_back(crate::room_script_world::components::ScriptCommandView {
                    frame,
                    eye,
                    direction,
                });
        }
    }

    fn sync_body_health_logged(&mut self) {
        if self.component.snapshot().is_some() {
            if let Err(error) = self.component.sync_body_health(
                &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject),
            ) {
                self.diagnostics
                    .push(format!("Owner health synchronization failed: {error}"));
            }
        }
    }
    fn sync_foreign_watched_variables(
        &mut self,
        frame: u32,
    ) -> Result<(), crate::script_init::InitFault> {
        let watched = self.component.foreign_watched_keys();
        if watched.is_empty() {
            if !self.foreign_var_cache.is_empty() {
                self.foreign_var_cache.clear();
            }
            return Ok(());
        }
        let watched_set: BTreeSet<(u32, u32)> = watched.iter().copied().collect();
        self.foreign_var_cache
            .retain(|k, _| watched_set.contains(k));
        let mut changed = Vec::new();
        {
            let mut world =
                crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject);
            for (entity, id) in watched {
                let current = crate::script_init::World::entity_variable(&mut world, entity, id)
                    .unwrap_or(crate::script_wire::Value::Null);
                let prev = self.foreign_var_cache.insert((entity, id), current.clone());
                if prev.is_some_and(|old| old != current) {
                    changed.push((entity, id));
                }
            }
        }
        for (entity, id) in changed {
            self.component
                .queue_foreign_variable_change(frame, entity, id)?;
        }
        Ok(())
    }
}

impl OwnerBodyRuntime for PlayerBodyRuntime {
    fn into_component(self: Box<Self>) -> Option<Component> {
        Some(self.component)
    }
    fn pet_owner(&self) -> Option<u32> {
        let subject = self.subject_comp();
        let graphs = &self.env().graphs;
        let body = graphs
            .entity_body(subject.body_definition)
            .or_else(|| graphs.bodies().get(&subject.body_definition))?;
        if body.components.iter().any(|c| c == "STUPetComponent") {
            let owner = if subject.controller != 0 {
                subject.controller
            } else {
                subject.owner
            };
            (owner != 0).then_some(owner)
        } else {
            None
        }
    }
    fn projectile_create_components(&self, definition: u64) -> (bool, bool) {
        let graphs = &self.env().graphs;
        let has_26 = graphs
            .entity_mirror_components(definition)
            .unwrap_or((false, false))
            .0;
        let has_72 = graphs.entity_create_components(definition).has_pet;
        (has_26, has_72)
    }
    fn clear_recall_history(&mut self) {
        Self::clear_recall_history(self);
    }
    fn temporary_control(&mut self) -> Option<crate::game_replication::TemporaryControl> {
        if self.vitals().is_some_and(|v| v.death().is_some()) {
            return None;
        }
        let mut candidates = Vec::new();
        for (&instance, branch) in &self.component.snapshot()?.instances {
            for (&raw, state) in branch.states.iter().filter(|(_, state)| state.active) {
                let Some(node) = self
                    .env()
                    .graphs
                    .graph(branch.graph)
                    .and_then(|graph| graph.state(usize::from(raw)))
                else {
                    continue;
                };
                if node.class == crate::schema::classes::PLAYER_ABILITY_TRIGGER_STATE {
                    candidates.push((
                        crate::script_init::MoveToKey {
                            instance,
                            raw,
                            activation: state.activation,
                            start_ms: state.start_ms,
                        },
                        node.field(crate::schema::fields::PLAYER_LIFECYCLE_PARAM)
                            .cloned()
                            .unwrap_or(serde_json::Value::Null),
                    ));
                }
            }
        }
        let mut requests = Vec::new();
        for (key, config) in candidates {
            let evaluated = {
                let mut world =
                    crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject);
                self.component
                    .evaluate_state_config(key.instance, key.raw, &config, &mut world)
            };
            if let Ok(crate::script_wire::Value::Entity(target)) = evaluated {
                let is_controllable_pet = self
                    .ecs
                    .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(
                        self.subject,
                    )
                    .is_some_and(|tags| {
                        !tags.spawned_possessables.contains_key(&target)
                            && tags.pet_positions.contains_key(&target)
                    });
                if is_controllable_pet {
                    requests.push(crate::game_replication::TemporaryControl { key, target });
                }
            }
        }
        (requests.len() == 1).then(|| requests.pop()).flatten()
    }
    fn projectile_output(
        &self,
        shot: &crate::script_init::ShotEvent,
    ) -> Option<crate::script_expr::Variable> {
        let node = self.component.shot_node(shot)?;
        crate::script_expr::lvalue(node.field(crate::schema::fields::PLAYER_LIFECYCLE_OUT_VAR)?)
            .ok()
            .flatten()
    }
    fn bind_projectile_output(
        &mut self,
        instance: u16,
        var: crate::script_expr::Variable,
        entity: u32,
    ) -> bool {
        if crate::script_expr::valid_entity(entity) {
            self.tags_mods_mut().bound_projectiles.insert(entity);
        }
        let value = crate::script_wire::Value::Entity(entity);
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject);
        match var.scope {
            crate::script_expr::Scope::Instance => self
                .component
                .set_instance_variable(instance, var.id, value, &mut world),
            crate::script_expr::Scope::Entity => self
                .component
                .set_entity_variable(var.id, value, &mut world),
        }
        .is_ok()
    }
    fn set_room_activity(&mut self, activity: OwnerRoomActivity) {
        self.env_mut().room_activity = Some(activity);
    }

    fn set_encounter_active(&mut self, active: bool) -> io::Result<()> {
        if self
            .charge_binding
            .is_some_and(|binding| binding.allows_regular_room())
            && self.env().room_activity == Some(OwnerRoomActivity::Regular)
        {
            // Regular rooms report no encounter and still admit configured/common charge.
            return self.sync_charge_admission(true);
        }
        // The room normally supplies this phase before synchronizing charge.
        // Keep direct calls usable by supplying it here when necessary.
        if self.charge_binding.is_some()
            && self
                .env()
                .room_activity
                .map(OwnerRoomActivity::encounter_active)
                != Some(active)
        {
            self.env_mut().room_activity = Some(OwnerRoomActivity::Encounter { active });
        }
        self.sync_charge_admission(active)
    }

    fn receive_applied_damage(
        &mut self,
        damage: crate::game_combat::AppliedDamage,
    ) -> io::Result<()> {
        self.credit_applied_damage(damage)
    }

    fn receive_applied_heal(&mut self, source: u32, target: u32, amount: f64) -> io::Result<()> {
        self.credit_applied_heal(source, target, amount)
    }

    fn target_tags(&self) -> crate::script_init::TargetTagSnapshot {
        self.tags_mods()
            .target_tag_effects
            .snapshot(self.tags_mods().base_target_tags.as_ref())
    }

    fn target_filter_flags(&self) -> Option<u64> {
        Some(self.own_filter_flags())
    }

    fn has_deadeye(&self) -> bool {
        self.owner_input().has_deadeye
    }

    fn set_deadeye_targets(&mut self, scene: crate::script_player::DeadeyeScene) {
        self.owner_input_mut().deadeye_scene = scene;
    }

    fn take_script_requests(&mut self) -> Vec<crate::game_combat::RoomScriptRequest> {
        self.requests_outbox_mut().script_requests.take()
    }

    fn receive_respawn(&mut self) -> Result<usize, InitFault> {
        // The body reset message carries the respawn flag in native parameter C6.
        // Subscribed graphs own the mode gates, delay, stimulus and audience.
        self.component.queue_entity_message(
            0x0240_0000_0000_0013,
            [(0xc6, Value::Bool(true))].into_iter().collect(),
        )
    }

    fn reconcile_room_membership(
        &mut self,
        publications: &[crate::script_init::RoomPublication],
        frame: u32,
        healing_allowed: bool,
    ) -> Result<(), InitFault> {
        self.advance_room_membership(publications, frame, healing_allowed)
    }

    fn reconcile_mode_publications(
        &mut self,
        publications: &[RoomPublication],
    ) -> Result<(), InitFault> {
        self.component.reconcile_room_topics(
            &crate::pvp_mode::BODY_PUBLICATION_TOPICS,
            publications,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject),
        )
    }

    fn has_room_membership(&self) -> bool {
        self.room_membership
            .as_ref()
            .is_some_and(|membership| membership.qualified())
    }

    fn spawn_room_prompt(&self) -> Option<(u32, u16)> {
        self.room_membership
            .as_ref()
            .and_then(|membership| membership.spawn_room_prompt())
    }

    fn receive_room_message(
        &mut self,
        sender: u32,
        message: RoomMessage,
    ) -> Result<usize, InitFault> {
        self.component.queue_room_message_from(sender, message)
    }

    fn receive_authored_entity_message(
        &mut self,
        sender: u32,
        message: RoomMessage,
    ) -> Result<usize, InitFault> {
        self.component
            .queue_authored_entity_message_from(sender, message)
    }

    fn receive_deployment_message(
        &mut self,
        sender: u32,
        message: RoomMessage,
    ) -> Result<usize, InitFault> {
        self.component
            .queue_entity_message_from(sender, message.id, message.parameters)
    }

    fn receive_authored_room_message(
        &mut self,
        sender: u32,
        message: RoomMessage,
        emitted_ms: Option<u64>,
    ) -> Result<usize, InitFault> {
        self.component
            .queue_authored_room_message_from(sender, message, emitted_ms)
    }

    fn set_entity_variable(&mut self, variable: u32, value: Value) -> Result<(), InitFault> {
        self.component.set_entity_variable(
            variable,
            value,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject),
        )
    }

    fn weapon_clip(&self) -> Option<[i64; 2]> {
        self.clip()
    }

    fn set_weapon_clip(&mut self, ammo: i64) -> Result<(), InitFault> {
        self.set_clip_rounds(ammo)
    }

    fn set_weapon_clip_size(&mut self, size: i64) -> Result<(), InitFault> {
        self.set_clip_size(size)
    }

    fn set_wheel_cosmetics(&mut self, cosmetics: crate::match_scene::WheelCosmetics) {
        self.owner_input_mut().wheel_cosmetics = cosmetics;
    }

    fn wheel_actions_available(&self) -> bool {
        self.env().graphs.has_asset_category_data() && self.component.snapshot().is_some()
    }

    fn queue_wheel_selection(
        &mut self,
        action: ClientWheelAction,
        command_frame: Option<u32>,
    ) -> Result<usize, InitFault> {
        if !self.env().graphs.has_asset_category_entry(action.asset()) {
            return Ok(0);
        }
        let view_frame = command_frame.filter(|_| action.confirmed());
        let earliest = self
            .wheel_delivery_frame
            .max(view_frame.unwrap_or(self.frame));
        let queued = self.component.queue_command_message(
            action.into_local_message(),
            view_frame,
            earliest,
        )?;
        if queued != 0 {
            self.wheel_delivery_frame = earliest;
            // A reliable selection can arrive on its own. Dispatch it at the
            // current VM time once its command frame has been simulated.
            if earliest <= self.frame {
                self.component
                    .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                        &mut self.ecs,
                        self.subject,
                    ))?;
            }
        }
        Ok(queued)
    }

    fn queue_wheel_use(
        &mut self,
        report: ClientWheelUse,
        sent_instance_start: Option<u64>,
    ) -> Result<usize, InitFault> {
        use crate::script_init::StateKind;
        if report.entity != self.subject_comp().entity {
            return Ok(0);
        }
        let Some(instance) = self
            .component
            .snapshot()
            .and_then(|snapshot| snapshot.instances.get(&report.instance))
        else {
            return Ok(0);
        };
        let states = || instance.states.values().filter(|state| state.active);
        let current = states().any(|state| matches!(state.kind, StateKind::SprayPlacement(Some((unlock, _))) if unlock == report.unlock))
            && states().any(|state| matches!(state.kind, StateKind::ClientPulse { .. }));
        if !current && sent_instance_start != Some(instance.started_at_ms()) {
            return Ok(0);
        }
        let queued = self
            .component
            .queue_local_instance_message(report.instance, report.into_local_message())?;
        if queued != 0 {
            self.component
                .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                    &mut self.ecs,
                    self.subject,
                ))?;
        }
        Ok(queued)
    }

    fn set_spatial_frame(&mut self, frame: Arc<crate::game_combat::RoomSpatialFrame>) {
        self.tags_mods_mut()
            .pet_positions
            .retain(|&pet_id, _| !frame.is_retired(pet_id));
        self.env_mut().spatial_frame = Some(frame);
    }

    fn set_team_member_counts(&mut self, counts: TeamMemberCounts) {
        self.env_mut().team_member_counts = Some(counts);
    }

    fn set_defenders(&mut self, defenders: Arc<[u32]>) {
        self.owner_input_mut().defenders = defenders;
    }

    fn take_sightings(&mut self) -> Vec<DefenderSighting> {
        std::mem::take(&mut self.owner_input_mut().sightings)
    }

    fn receive_sighting(&mut self, message: DefenderSighting) -> io::Result<()> {
        if !self
            .env()
            .graphs
            .mode_scripts(self.env().mode)
            .is_some_and(|s| s.is_pve_encounter())
            || message.target != self.subject_comp().entity
            || self.vitals_comp().vitals.death().is_some()
        {
            return Ok(());
        }
        self.component
            .queue_entity_message_from(message.source.entity, SIGHTING, message.parameters)
            .map_err(unsupported)?;
        self.owner_input_mut().sighting_source = Some(message.source);
        let result = self
            .component
            .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                &mut self.ecs,
                self.subject,
            ))
            .map_err(unsupported);
        self.owner_input_mut().sighting_source = None;
        result
    }

    fn receive_defender_message(&mut self, message: DefenderMessage) -> io::Result<usize> {
        if !self
            .env()
            .graphs
            .mode_scripts(self.env().mode)
            .is_some_and(|s| s.is_pve_encounter())
            || !message.accepts_body(self.subject_comp().entity)
        {
            return Ok(0);
        }
        let queued = self
            .component
            .queue_entity_message_from(message.source, message.message, message.parameters)
            .map_err(unsupported)?;
        self.component
            .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                &mut self.ecs,
                self.subject,
            ))
            .map_err(unsupported)?;
        Ok(queued)
    }

    fn cinematic_aim(&self) -> Option<[i32; 2]> {
        self.motion_outbox()
            .cinematic_aim
            .last()
            .map(|(_, aim)| *aim)
    }

    fn yaw_steer(&self) -> Option<crate::script_init::YawSteerConfig> {
        self.component.yaw_steer()
    }

    fn pitch_lock(&self) -> Option<i32> {
        if self.vitals_comp().vitals.death().is_some() {
            return None;
        }
        self.motion_outbox()
            .pitch_lock
            .last()
            .map(|(_, &pitch)| pitch)
    }

    fn surface_target_mode(&self) -> Option<crate::script_init::SurfaceTargetMode> {
        if self.vitals_comp().vitals.death().is_some() {
            return None;
        }
        self.motion_outbox()
            .surface_target_mode
            .last()
            .map(|(_, &mode)| mode)
    }

    fn authored_facing(&self) -> Option<[i32; 2]> {
        if self.vitals_comp().vitals.death().is_some() {
            return None;
        }
        let (_, record) = crate::facing::winner(self.motion_outbox().facing_claims.iter())?;
        crate::facing::angles(record.direction)
    }

    fn active_tether(&self) -> Option<crate::script_init::TetherConstraint> {
        self.component.active_tether()
    }

    fn is_ball_roll_active(&self) -> bool {
        if self.vitals_comp().vitals.death().is_some() {
            return false;
        }
        self.component.is_ball_roll_active()
    }

    fn mover_override(&self) -> Option<crate::mover_settings::MoverSettings> {
        if self.vitals_comp().vitals.death().is_some() {
            return None;
        }
        self.component
            .active_mover_override()
            .map(crate::mover_settings::MoverSettings::from)
    }

    fn direction_modifiers(
        &self,
    ) -> Option<
        &BTreeMap<crate::mover_modifiers::ModifierKey, crate::mover_modifiers::DirectionModifier>,
    > {
        if self.vitals_comp().vitals.death().is_some() {
            return None;
        }
        self.component.direction_modifiers()
    }

    fn take_body_swap(&mut self) -> Option<u64> {
        self.tags_mods_mut().pending_body_swap.take()
    }

    fn deflect_state(&self) -> Option<crate::script_init::DeflectState> {
        if self.vitals_comp().vitals.death().is_some() {
            return None;
        }
        self.tags_mods().deflect.values().last().copied()
    }

    fn combat_modifiers(&self) -> (f64, f64, f64, f64, bool) {
        crate::room_script_world::components::aggregate_combat_modifiers(
            self.tags_mods().combat_mods.values(),
        )
    }

    fn is_recalling(&self) -> bool {
        self.pose().recall_rewind.is_some()
    }

    fn is_model_suppressed(&self) -> bool {
        self.tags_mods().model_suppressed
    }

    fn is_hacked(&self) -> bool {
        self.component.snapshot().is_some_and(|s| {
            let has_hack_binding = s
                .bindings
                .get(&(0, 888))
                .is_some_and(|list| !list.is_empty())
                || s.bindings
                    .get(&(0, 7605))
                    .is_some_and(|list| list.iter().any(|b| b.priority.level >= 20));
            if has_hack_binding {
                return true;
            }
            s.effective_entity_variables().get(&888).is_some_and(|v| {
                matches!(
                    v,
                    crate::script_wire::Value::Bool(true) | crate::script_wire::Value::Integer(1..)
                )
            })
        })
    }

    fn set_control_blocked(&mut self, blocked: bool) {
        let mut world = crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject);
        if let Err(err) = self.component.set_control_blocked(blocked, &mut world) {
            self.diagnostics
                .push(format!("set_control_blocked failed: {err}"));
        }
    }

    fn active_critical_profile(&self) -> Option<u64> {
        self.tags_mods()
            .combat_mods
            .values()
            .rev()
            .find_map(|entry| entry.critical_profile)
    }

    fn set_ult_charge_scale(&mut self, scale: f64) {
        if scale.is_finite() && scale >= 0.0 {
            self.ult_charge_scale = scale.clamp(0.0, 10.0);
        }
    }

    fn set_ult_charge_inhibited(&mut self, inhibited: bool) {
        self.ult_charge_inhibited = inhibited;
    }

    fn is_ult_active(&self) -> bool {
        let Some((graph, state)) = self.charge_binding.and_then(|b| b.inhibited_by) else {
            return false;
        };
        self.component.snapshot().is_some_and(|snapshot| {
            snapshot.instances.values().any(|instance| {
                instance.graph == graph
                    && instance
                        .states
                        .get(&state)
                        .is_some_and(crate::script_init::State::ability_running)
            })
        })
    }

    fn set_cooldown_scale(&mut self, scale: f64) {
        self.component.set_cooldown_scale(scale);
    }

    fn ult_charge_percent(&self) -> f64 {
        PlayerBodyRuntime::ult_charge_percent(self)
    }

    fn add_ult_charge_points(&mut self, points: f64) -> io::Result<()> {
        PlayerBodyRuntime::add_ult_charge_points(self, points)
    }

    fn set_ult_charge_percent(&mut self, percent: f64) -> io::Result<()> {
        PlayerBodyRuntime::set_ult_charge_percent(self, percent)
    }

    fn refill_ultimate(&mut self) -> io::Result<bool> {
        let Some((points, cap)) = self.ult_charge_meter() else {
            return Ok(false);
        };
        if points < cap {
            self.set_ult_charge_percent(100.0)?;
        }
        Ok(true)
    }

    fn reset_all_cooldowns(&mut self) -> io::Result<usize> {
        self.component
            .reset_all_cooldowns(&mut crate::room_script_world::RoomScriptWorld::new(
                &mut self.ecs,
                self.subject,
            ))
            .map_err(unsupported)
    }

    fn set_ability_cooldown(&mut self, button_mask: u32, seconds: f64) -> io::Result<usize> {
        self.component
            .set_ability_cooldown(
                button_mask,
                seconds,
                &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject),
            )
            .map_err(unsupported)
    }

    fn is_emoting(&self) -> bool {
        self.component.snapshot().is_some_and(|snapshot| {
            snapshot.instances.values().any(|inst| {
                self.env().graphs.graph(inst.graph).is_some_and(|g| {
                    g.nodes
                        .iter()
                        .any(|n| n.class == crate::schema::classes::PLAYER_LIFECYCLE_STATE_MARKER)
                })
            })
        })
    }

    fn set_on_fire(&mut self, active: bool) {
        self.subject_comp_mut().controller_on_fire = active;
        // Enable Practice Range On-Fire HUD bar (`0x0D80000000006868` in `0x01CF:74` & `0x20E4:12`).
        if self.env().mode == crate::game_content::PRACTICE_RANGE_MODE
            && self
                .component
                .snapshot()
                .is_some_and(|s| s.variables.get(&34841) != Some(&Value::Bool(true)))
        {
            if let Err(err) = self.component.set_entity_variable(
                34841,
                Value::Bool(true),
                &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject),
            ) {
                self.diagnostics
                    .push(format!("on-fire var 34841 failed: {err}"));
            }
        }
    }

    fn sync_death_hud(&mut self, remaining_secs: f64, total_secs: f64) -> bool {
        super::death_hud::sync_death_hud(self, remaining_secs, total_secs)
    }

    fn vitals(&self) -> Option<&Vitals> {
        Some(&self.vitals_comp().vitals)
    }

    fn take_vitals(&mut self) -> Option<Vitals> {
        Some(std::mem::replace(
            &mut self.vitals_comp_mut().vitals,
            Vitals::empty(),
        ))
    }

    fn receive_host_event(
        &mut self,
        event: HostEvent,
        context: HostHealthContext,
    ) -> Result<usize, InitFault> {
        self.component.queue_host_event_with_context(event, context)
    }

    fn receive_authored_hit_feedback(
        &mut self,
        event: HostEvent,
        context: &HostHealthContext,
        variant: f32,
    ) -> Result<usize, InitFault> {
        let result = self
            .component
            .queue_authored_hit_feedback(event, context, variant);
        #[cfg(feature = "inspector")]
        if crate::owner_trace::playtest_enabled() && !matches!(result, Ok(0)) {
            let HostEvent::HealthApplied { target, .. } = event;
            crate::owner_trace::playtest(format_args!(
                "combat hit presentation body={:08X} target={target:08X} game_frame={:?} vm_frame={} critical={:?} queued={result:?}",
                self.subject_comp().entity,
                context.damage_frame,
                self.frame,
                context.critical_hit
            ));
        }
        result
    }

    fn receive_authored_elimination_feedback(
        &mut self,
        target: Arc<crate::script_init::HealthTargetFacts>,
    ) -> Result<usize, InitFault> {
        #[cfg(feature = "inspector")]
        let victim = target.target;
        let result = self
            .component
            .queue_authored_elimination_feedback(target, true);
        let result = match result {
            Ok(queued) if queued > 0 => {
                self.component
                    .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                        &mut self.ecs,
                        self.subject,
                    ))?;
                Ok(queued)
            }
            other => other,
        };
        #[cfg(feature = "inspector")]
        if crate::owner_trace::playtest_enabled() {
            crate::owner_trace::playtest(format_args!(
                "combat elimination presentation body={:08X} target={victim:08X} vm_frame={} queued={result:?}",
                self.subject_comp().entity,
                self.frame
            ));
        }
        result
    }

    fn heal(&mut self, amount: f64) -> f64 {
        let healed = self.vitals_comp_mut().vitals.heal(amount);
        if healed > 0.0 {
            Self::sync_body_health_logged(self);
        }
        healed
    }

    fn receive_damage(
        &mut self,
        amount: f64,
        source: Death,
        tags: &crate::script_init::HitTags,
    ) -> Damage {
        self.receive_damage_with_options(
            amount,
            source,
            tags,
            crate::vitals::DamageOptions::default(),
        )
    }

    fn receive_damage_with_options(
        &mut self,
        amount: f64,
        source: Death,
        tags: &crate::script_init::HitTags,
        options: crate::vitals::DamageOptions,
    ) -> Damage {
        let result = self
            .vitals_comp_mut()
            .vitals
            .damage_with_options(amount, source, tags, options);
        if result.killed {
            self.motion_outbox_mut().scripted_motion.clear();
            self.motion_outbox_mut().velocity_changes.clear();
            self.component.set_owner_dead(true);
            if let Err(error) = self.sync_charge_admission(false) {
                self.diagnostics
                    .push(format!("Owner death charge cleanup failed: {error}"));
            }
        } else if result.dealt > 0.0
            && self.env().spatial_frame.is_some()
            && crate::script_expr::valid_entity(source.killer)
        {
            use crate::game_combat_messages::{DAMAGE_TAKEN_MESSAGE, damage_taken_parameters};
            let hit_dir = self
                .env()
                .spatial_frame
                .as_deref()
                .and_then(|frame| frame.actor_eye_position(source.killer))
                .map(|origin| {
                    let dx = self.pose().position[0] - origin[0];
                    let dz = self.pose().position[2] - origin[2];
                    let len = (dx * dx + dz * dz).sqrt();
                    if len > 1e-4 {
                        [dx / len, 0.0, dz / len]
                    } else {
                        [0.0, 0.0, -1.0]
                    }
                })
                .unwrap_or([0.0, 0.0, -1.0]);
            let params = damage_taken_parameters(result.dealt, hit_dir, source.killer, tags);
            if self
                .component
                .queue_entity_message_from(source.killer, DAMAGE_TAKEN_MESSAGE, params)
                .is_ok_and(|queued| queued > 0)
            {
                if let Err(err) =
                    self.component
                        .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                            &mut self.ecs,
                            self.subject,
                        ))
                {
                    self.diagnostics
                        .push(format!("damage taken run_now failed: {err}"));
                }
            }
        }
        Self::sync_body_health_logged(self);
        result
    }

    fn publish_death(
        &mut self,
        killer: u32,
        impact: Option<&crate::game_hitscan::Impact>,
        source: Option<crate::game_combat::DeathSourceFacts>,
    ) -> Result<(), InitFault> {
        // A dead owner may stop sending commands. Execute the event at the
        // current VM clock so the observer projection can publish it immediately.
        if crate::game_hitscan::queue_script_death(&mut self.component, killer, impact, None)? == 0
        {
            return Ok(());
        }
        self.vitals_comp_mut().death_source = source;
        let result = self
            .component
            .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                &mut self.ecs,
                self.subject,
            ));
        self.vitals_comp_mut().death_source = None;
        result
    }

    fn status_script(
        &mut self,
        op: crate::game_combat::status_scripts::StatusScriptOp<'_>,
    ) -> Result<Option<u16>, String> {
        let saved = (
            self.subject_comp().clone(),
            self.pose().clone(),
            self.vitals_comp().clone(),
            self.tags_mods().clone(),
            self.motion_outbox().clone(),
            self.owner_input().clone(),
            self.ecs
                .get::<crate::room_script_world::components::ScriptRequestsOutboxComponent>(
                    self.subject,
                )
                .expect("player body requests outbox")
                .clone(),
        );
        let outcome = op.run(
            &mut self.component,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject),
        );
        match outcome {
            Ok(value) => {
                if let Ok(modifiers) = self.component.movement_modifiers(
                    &mut crate::room_script_world::RoomScriptWorld::new(
                        &mut self.ecs,
                        self.subject,
                    ),
                ) {
                    self.modifiers = modifiers;
                }
                self.refresh_movement_eligibility();
                Ok(value)
            }
            Err(error) => {
                self.ecs.entity_mut(self.subject).insert(saved);
                Err(error.to_string())
            }
        }
    }

    fn take_health_update(&mut self) -> Option<EntityComponent> {
        let update = self.vitals_comp_mut().vitals.take_cumulative_update()?;
        Self::sync_body_health_logged(self);
        Some(update)
    }

    fn snapshot(&self) -> Option<&Snapshot> {
        self.component.snapshot()
    }

    #[cfg(test)]
    fn begin_state(&mut self, instance: u16, raw: u16) -> Result<(), InitFault> {
        self.component.begin_state(
            instance,
            raw,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject),
        )
    }

    #[cfg(any(test, feature = "test-support"))]
    fn random_checkpoint(&self) -> Option<crate::script_init::RandomCheckpoint> {
        self.component
            .snapshot()
            .map(|_| self.component.random_checkpoint())
    }

    fn encoder(&self) -> SnapshotEncoder<'_> {
        SnapshotEncoder::new(&self.env().graphs, &self.codecs)
    }

    fn advance(&mut self, command: Command, mover: &Mover, step: BodyStep) -> io::Result<()> {
        if command.frame <= self.frame
            || (step != BodyStep::UnposedTimer && command.frame != self.frame.saturating_add(1))
        {
            return Err(unsupported(
                "the owner VM frame is outside the command sequence",
            ));
        }
        #[cfg(feature = "inspector")]
        let trace_charge = (step == BodyStep::Posed
            && crate::owner_trace::playtest_enabled()
            && command.buttons != self.component.command_buttons())
        .then(|| self.ult_charge_percent());
        #[cfg(feature = "inspector")]
        if step != BodyStep::UnposedTimer
            && (crate::owner_trace::enabled() || crate::owner_trace::playtest_enabled())
        {
            let buttons = self.component.command_buttons();
            let throttle = [command.right, command.forward];
            if step == BodyStep::UnposedBoundary
                || command.buttons != buttons
                || command.action != 0
                || (command.buttons != 0 && throttle != self.pose().throttles)
            {
                crate::owner_trace::record(format_args!(
                    "owner-volley input body={:08x} previous={} frame={} step={step:?} buttons={buttons:#x}->{:#x} action={} right={} forward={}",
                    self.subject_comp().entity,
                    self.frame,
                    command.frame,
                    command.buttons,
                    command.action,
                    command.right,
                    command.forward
                ));
                crate::owner_trace::playtest(format_args!(
                    "ability-input body={:08x} previous={} frame={} step={step:?} buttons={buttons:#x}->{:#x} action={}",
                    self.subject_comp().entity,
                    self.frame,
                    command.frame,
                    command.buttons,
                    command.action
                ));
            }
        }
        let pose = mover.pose();
        #[cfg(feature = "inspector")]
        let before_effects = crate::owner_trace::playtest_enabled().then(|| {
            self.component
                .snapshot()
                .and_then(|snapshot| snapshot.frame_actions.back())
                .map_or(0, |action| action.callout.serial)
        });
        self.pose_mut().position = pose.position;
        self.pose_mut().eye_position = script_eye_position(self.subject_comp().hero, mover);
        // Keep ScriptEnvResource::frame in sync with the command frame so time-windowed
        // buffers (e.g. Tracer Recall's 3s ring buffer) evict expired samples accurately.
        self.env_mut().frame = command.frame;
        // Command gaps and timer advances retain the last movement record.
        if step == BodyStep::Posed {
            self.pose_mut().movement = pose;
            self.pose_mut().collision_category = mover.collision_category();
            self.record_command_view(command.frame);
        }
        // Cancellation classification reads the raw command jump bit directly
        // (previous and current command), never a logical-button mask scan.
        let pre_drive = (step == BodyStep::Posed)
            .then(|| self.live_move())
            .flatten();
        let pre_jump_held = step == BodyStep::Posed
            && self.component.command_buttons() & crate::commands::JUMP != 0;
        let mut drive_before_vm = None;
        if step == BodyStep::Posed {
            self.component.take_delivered_move_result();
            self.pose_mut().throttles = [command.right, command.forward];
            self.report_move(command.frame, mover)
                .map_err(unsupported)?;
            drive_before_vm = self.live_move();
            self.sync_foreign_watched_variables(command.frame)
                .map_err(unsupported)?;
            self.component
                .advance_command(
                    command,
                    &mut crate::room_script_world::RoomScriptWorld::new(
                        &mut self.ecs,
                        self.subject,
                    ),
                )
                .map_err(unsupported)?;
        } else {
            let boundary = step == BodyStep::UnposedBoundary;
            if boundary {
                self.pose_mut().throttles = [0; 2];
            }
            self.sync_foreign_watched_variables(command.frame)
                .map_err(unsupported)?;
            self.component
                .advance_unposed(
                    command.frame,
                    boundary,
                    &mut crate::room_script_world::RoomScriptWorld::new(
                        &mut self.ecs,
                        self.subject,
                    ),
                )
                .map_err(unsupported)?;
        }
        self.component
            .poll_voice(&mut crate::room_script_world::RoomScriptWorld::new(
                &mut self.ecs,
                self.subject,
            ))
            .map_err(unsupported)?;
        if step != BodyStep::UnposedTimer {
            self.modifiers = self
                .component
                .movement_modifiers(&mut crate::room_script_world::RoomScriptWorld::new(
                    &mut self.ecs,
                    self.subject,
                ))
                .map_err(unsupported)?;
            let scale = self
                .modifiers
                .as_ref()
                .map(crate::mover_modifiers::knockback_scale_for);
            self.tags_mods_mut().knockback_scale = scale;
        }
        if step == BodyStep::Posed {
            self.refresh_movement_eligibility();
            let delivered_move_result = self.component.take_delivered_move_result();
            // A delivered result owns retirement; a stale queued result does
            // not prevent a fresh jump from releasing the surviving drive.
            if is_jump_cancellation(
                pre_drive.is_some(),
                drive_before_vm.is_some(),
                self.live_move().is_some(),
                pre_jump_held,
                command.buttons & crate::commands::JUMP != 0,
            ) && !pre_drive.is_some_and(|(key, _, _)| Some(key) == delivered_move_result)
                && self.vitals_comp().vitals.death().is_none()
            {
                self.drive_jump_cancelled = Some(command.frame);
            }
        }
        self.frame = command.frame;
        crate::room_script_world::RoomScriptWorld::step_blink_sweep_on_entity(
            &mut self.ecs,
            self.subject,
            command.frame.saturating_add(1),
        );
        crate::room_script_world::RoomScriptWorld::step_recall_rewind_on_entity(
            &mut self.ecs,
            self.subject,
            command.frame.saturating_add(1),
        );
        #[cfg(feature = "inspector")]
        if let Some(before) = trace_charge {
            crate::owner_trace::playtest(format_args!(
                "ability-charge body={:08x} frame={} before={before} after={}",
                self.subject_comp().entity,
                command.frame,
                self.ult_charge_percent()
            ));
        }
        #[cfg(feature = "inspector")]
        if let Some((before, snapshot)) = before_effects.zip(self.component.snapshot()) {
            for action in snapshot
                .frame_actions
                .iter()
                .rev()
                .take_while(|action| action.callout.serial > before)
            {
                let callout = action.callout;
                let Some(instance) = snapshot.instances.get(&callout.instance) else {
                    continue;
                };
                let effect = self
                    .env()
                    .graphs
                    .graph(instance.graph)
                    .and_then(|graph| graph.node(callout.position))
                    .filter(|node| node.class == "STUStatescriptActionEffect")
                    .and_then(|node| {
                        crate::script_graph::asset_guid(&node.fields["m_effect"]["m_effect"])
                    });
                if let Some(effect) = effect {
                    crate::owner_trace::playtest(format_args!(
                        "combat effect emitted body={:08X} vm_frame={} serial={} effect={effect:016X}",
                        snapshot.entity, self.frame, callout.serial
                    ));
                }
            }
        }
        Ok(())
    }

    fn frame_ms(&self) -> u32 {
        FRAME_MS as u32
    }

    fn take_velocity_changes(&mut self) -> Vec<(u32, crate::mover::VelocityChange, bool)> {
        if self.vitals_comp().vitals.death().is_some() {
            self.motion_outbox_mut().velocity_changes.clear();
        }
        std::mem::take(&mut self.motion_outbox_mut().velocity_changes)
    }

    fn continuous_corrections(&self) -> bool {
        self.continuous_corrections && self.modifiers.is_some()
    }

    fn requires_server_motion_window(&self) -> bool {
        self.component.requires_server_motion_window()
    }

    fn take_scripted_motion(&mut self) -> Option<(u32, ScriptedMotion)> {
        if self.vitals_comp().vitals.death().is_some() {
            return None;
        }
        self.motion_outbox_mut().scripted_motion.pop_front()
    }

    fn owner_move(&self) -> Option<(MoveToKey, [f64; 3], f64)> {
        self.live_move()
    }

    fn take_owner_motion_release(&mut self, at_frame: Option<u32>) -> bool {
        // A release only counts for the present frame it was stamped with: no
        // stamp, a stale stamp, or a stamp consumed earlier all return false,
        // and the stamp is always cleared (never carried).
        self.drive_jump_cancelled
            .take()
            .is_some_and(|frame| Some(frame) == at_frame)
    }

    fn movement_modifiers(&self) -> Option<&BTreeMap<ModifierKey, Modifier>> {
        self.modifiers.as_ref()
    }

    fn projectile_leases(&self) -> Option<&ProjectileLeases> {
        (!self.leases.blocks().is_empty()).then_some(&self.leases)
    }

    fn take_shots(&mut self, command: Option<Command>, mover: &Mover) -> Vec<PosedShot> {
        self.take_posed_shots(command, mover)
    }
}
