//! `WorldMovement` implementation for `RoomScriptWorld`.

use serde_json::Value as Json;

use super::super::{RoomScriptWorld, components::RoomRailDrive};
use crate::{
    game_combat::dynamic_definitions,
    script_expr::{AngleQuery, VelocityQuery},
    script_init::*,
    script_wire::Value,
};

impl WorldMovement for RoomScriptWorld<'_> {
    fn has_rail_speed(&self, site: Site) -> bool {
        self.world
            .get::<RoomRailDrive>(self.subject)
            .is_some_and(|drive| {
                [&drive.player, &drive.automatic, &drive.hold, &drive.retreat]
                    .into_iter()
                    .any(|source| source.source == site)
            })
    }

    fn set_rail_speed(&mut self, site: Site, now_ms: u64, speed: Option<f64>) -> bool {
        let Some(mut drive) = self.world.get_mut::<RoomRailDrive>(self.subject) else {
            return false;
        };
        let drive = &mut *drive;
        let Some(source) = [
            &mut drive.player,
            &mut drive.automatic,
            &mut drive.hold,
            &mut drive.retreat,
        ]
        .into_iter()
        .find(|source| source.source == site) else {
            return false;
        };
        let since = source.command.map_or(now_ms, |(since, _)| since);
        source.command = speed.map(|speed| (since, speed));
        true
    }

    fn edit_velocity(&mut self, site: Site, frame: u32, value: Value, cap: bool) -> bool {
        self.ecs_edit_velocity(site, frame, value, cap)
    }

    fn cap_horizontal_velocity(&mut self, site: Site, frame: u32, cap: f64) -> bool {
        self.ecs_cap_horizontal_velocity(site, frame, cap)
    }

    fn apply_velocity_impulse(
        &mut self,
        site: Site,
        frame: u32,
        vertical: f64,
        delta: [f64; 3],
    ) -> bool {
        self.ecs_apply_velocity_impulse(site, frame, vertical, delta)
    }

    fn apply_velocity_ops(&mut self, site: Site, frame: u32, ops: &[VelocityOp]) -> bool {
        self.ecs_apply_velocity_ops(site, frame, ops)
    }

    fn queue_blink(&mut self, site: Site, frame: u32, distance: f64, dur: f64) -> bool {
        self.ecs_queue_blink(site, frame, distance, dur)
    }

    fn record_recall_sample(&mut self, site: Site, window_secs: f64) -> bool {
        self.ecs_record_recall_sample(site, window_secs)
    }

    fn execute_recall(
        &mut self,
        site: Site,
        frame: u32,
        lookback_secs: f64,
        duration_secs: f64,
    ) -> Option<[f64; 3]> {
        self.ecs_execute_recall(site, frame, lookback_secs, duration_secs)
    }

    fn can_simulate_physics_explosion(&self, site: Site) -> bool {
        dynamic_definitions::is_authorized_site(self.world, site.entity, self.subject)
            && dynamic_definitions::has_live_bodies(self.world) == Some(true)
    }

    fn apply_physics_explosion(&mut self, site: Site, request: PhysicsExplosion) -> bool {
        self.can_simulate_physics_explosion(site)
            && dynamic_definitions::apply_explosion(self.world, request)
    }

    fn entity_velocity(&self, entity: u32) -> VelocityQuery {
        match dynamic_definitions::exists(self.world, entity) {
            Some(_) => dynamic_definitions::get(self.world, entity)
                .map_or(VelocityQuery::Unbound, |body| {
                    VelocityQuery::Present(body.velocity)
                }),
            None => self.ecs_entity_velocity(entity),
        }
    }

    fn body_angle(&self, entity: u32, axis: crate::script_expr::BodyAngle) -> AngleQuery {
        self.ecs_body_angle(entity, axis)
    }

    fn known_position(&self, entity: u32) -> Option<[f64; 3]> {
        self.ecs_known_position(entity)
    }

    fn is_live_rigid_subject(&self, site: Site) -> bool {
        dynamic_definitions::subject_matches(self.world, site.entity, self.subject)
    }

    fn apply_rigid_teleport(&mut self, site: Site, relocation: Relocation) -> bool {
        if !self.is_live_rigid_subject(site) {
            return false;
        }
        let Some(destination) = relocation.teleport_destination() else {
            return false;
        };
        let Some(mut body) = self
            .world
            .get_mut::<dynamic_definitions::DynamicDefinition>(self.subject)
        else {
            return false;
        };
        body.teleport(destination);
        true
    }

    fn queue_scripted_motion(
        &mut self,
        site: Site,
        frame: u32,
        motion: ScriptedMotion,
    ) -> Option<bool> {
        self.ecs_queue_scripted_motion(site, frame, motion)
    }

    fn set_cinematic_aim_lock(&mut self, site: Site, active: bool) -> bool {
        self.ecs_set_cinematic_aim_lock(site, active)
    }

    fn set_captured_aim_lock(&mut self, site: Site, degrees: Option<[f64; 2]>) -> bool {
        self.ecs_set_captured_aim_lock(site, degrees)
    }

    fn set_pitch_lock(&mut self, site: Site, degrees: Option<f64>) -> bool {
        self.ecs_set_pitch_lock(site, degrees)
    }

    fn set_surface_target_mode(&mut self, site: Site, mode: Option<SurfaceTargetMode>) -> bool {
        self.ecs_set_surface_target_mode(site, mode)
    }

    fn set_facing_claim(&mut self, site: Site, record: AiFacing, active: bool) -> Option<bool> {
        self.ecs_set_facing_claim(site, record, active)
    }

    fn creation_position(&mut self, entity: u32) -> Option<[f64; 3]> {
        self.ecs_creation_position(entity)
    }

    fn forward(&self, entity: u32) -> Option<[f64; 3]> {
        self.ecs_forward(entity)
    }

    fn pitch(&self, entity: u32) -> Option<f64> {
        self.ecs_pitch(entity)
    }

    fn authored_position(&mut self, entity: u32) -> Option<[f64; 3]> {
        self.ecs_authored_position(entity)
    }

    fn authored_forward(&self, entity: u32) -> Option<[f64; 3]> {
        self.ecs_authored_forward(entity)
    }

    fn hook_pull_geometry(&self, site: Site) -> Option<HookPullGeometry> {
        self.ecs_hook_pull_geometry(site)
    }

    fn owner_collision_category(&self, site: Site) -> Option<u16> {
        self.ecs_owner_collision_category(site)
    }

    fn movement_sample(&self, site: Site) -> Option<MovementSample> {
        self.ecs_movement_sample(site)
    }

    fn select_landing(&mut self, site: Site) -> LandingSelection {
        self.ecs_select_landing(site, None)
    }

    fn select_landing_with_range(&mut self, site: Site, reach: Option<f64>) -> LandingSelection {
        self.ecs_select_landing(site, reach)
    }

    fn set_wall_contact_state(&mut self, site: Site, contact: bool) -> Option<WallContactState> {
        let active = self.ecs_set_wall_contact_state(site, contact)?;
        let contact_var = self.graphs().graph(site.graph).and_then(|graph| {
            graph.nodes.iter().find_map(|node| {
                if node.class != crate::schema::classes::CONDITION_PREDICATE_WRAPPER
                    && node.class != "STUStatescriptStateBooleanSwitch"
                {
                    return None;
                }
                let cond = node.fields.get("m_condition")?;
                if cond.get("$").and_then(Json::as_str) != Some("STUConfigVarDynamic") {
                    return None;
                }
                if cond
                    .get(crate::schema::fields::MODIFIER_VALUE_EXPR)
                    .and_then(Json::as_u64)
                    != Some(1)
                {
                    return None;
                }
                cond.get("m_identifier")
                    .and_then(Json::as_u64)
                    .map(|id| id as u32)
            })
        });
        Some(WallContactState {
            active,
            contact_var,
        })
    }

    fn reset_movement_state(&mut self, site: Site, _frame: u32, _mode: u8) -> bool {
        if self.is_owner_site(site) || self.subject_comp().is_some_and(|s| site.entity == s.entity)
        {
            if let Some(pose) = self.pose_mut() {
                pose.wall_contacts.clear();
            }
            true
        } else {
            false
        }
    }
}
