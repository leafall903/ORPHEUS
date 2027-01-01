//! AI overrides, display names, witch-staff tracking, and gate team assignment
//! for [`super::ecs_host::RoomScriptWorld`].

use super::{
    RoomScriptWorld,
    components::{RoomPlacementIdentities, RoomPlacementTeams},
};
use crate::script_init::*;

impl RoomScriptWorld<'_> {
    pub(super) fn ecs_assign_team(&mut self, site: Site, entity: u32, team: i8) -> bool {
        if self.owner_input().is_some() {
            if !self.is_owner_site(site) || !crate::script_expr::valid_entity(entity) {
                return false;
            }
            if let Some(frame) = self.env().spatial_frame.clone() {
                if let Some(outbox) = self.requests_mut() {
                    outbox
                        .script_requests
                        .queue_assign_team(&frame, site.entity, entity, team);
                }
            }
            return true;
        }
        if self
            .publication_subject()
            .is_some_and(|subject| subject.wire == site.entity && subject.wire == entity)
            && self
                .world
                .get_resource::<RoomPlacementIdentities>()
                .is_some_and(|placements| placements.0.contains(&entity))
        {
            self.world
                .get_resource_or_insert_with(RoomPlacementTeams::default)
                .0
                .insert(entity, team);
            return true;
        }
        let Some(gate) = self.gate_mut() else {
            return false;
        };
        if site.entity != gate.entity || entity != gate.entity {
            return false;
        }
        gate.team = Some(team);
        true
    }

    pub(super) fn ecs_set_display_name(
        &mut self,
        site: Site,
        entity: u32,
        name: u64,
        active: bool,
    ) -> bool {
        if self.npc_pair().is_some() {
            return self.npc_set_display_name(site, entity, name, active);
        }
        let Some(sub) = self.subject_comp() else {
            return false;
        };
        if site.entity != sub.entity || entity != sub.entity {
            return false;
        }
        let Some(tags) = self.tags_mods_mut() else {
            return false;
        };
        if active {
            tags.display_names.insert(site, name);
        } else {
            tags.display_names.remove(&site);
        }
        true
    }

    pub(super) fn ecs_body_display_name(&self, site: Site, entity: u32) -> Option<String> {
        if self.npc_pair().is_some() {
            return self.npc_body_display_name(entity);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        self.ai_control()?.body_display_names.get(&entity).cloned()
    }

    pub(super) fn ecs_ai_walk_speed(&self, site: Site) -> Option<f64> {
        let sub = self.subject_comp()?;
        (site.entity == sub.entity)
            .then(|| self.pose().map(|p| p.walk_speed))
            .flatten()
    }

    pub(super) fn ecs_ai_control_override(
        &mut self,
        site: Site,
        record: AiControlOverride,
        active: bool,
    ) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_ai_control_override(site, record, active);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        let ai = self.ai_control_mut()?;
        let key = (site.instance, site.node.unwrap_or(0));
        if active {
            ai.ai_control_overrides.insert(key, record);
        } else {
            ai.ai_control_overrides.remove(&key);
        }
        Some(true)
    }

    pub(super) fn ecs_ai_facing(
        &mut self,
        site: Site,
        record: AiFacing,
        active: bool,
    ) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_ai_facing(site, record, active);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        let ai = self.ai_control_mut()?;
        let key = (site.instance, site.node.unwrap_or(0));
        if active {
            ai.ai_facing.insert(key, record);
        } else {
            ai.ai_facing.remove(&key);
        }
        Some(true)
    }

    pub(super) fn ecs_ai_weapon_override(
        &mut self,
        site: Site,
        record: AiWeaponOverride,
        active: bool,
    ) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_ai_weapon_override(site, record, active);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        // Stock non-owner hosts and human bodies without an AI controller
        // have no matching weapon slot for their own body.
        if sub.owner == 0 && (self.owner_input().is_none() || self.ai_control().is_none()) {
            return (record.target == sub.entity && site.node.is_some()).then_some(false);
        }
        let ai = self.ai_control_mut()?;
        let key = (site.instance, site.node.unwrap_or(0));
        if active {
            ai.ai_weapon_overrides.insert(key, record);
        } else {
            ai.ai_weapon_overrides.remove(&key);
        }
        Some(true)
    }

    pub(super) fn ecs_ai_behavior_request(
        &mut self,
        site: Site,
        record: AiBehaviorRequest,
        active: bool,
    ) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_ai_behavior_request(site, record, active);
        }
        None
    }

    pub(super) fn ecs_selects_ai_behavior(&self, site: Site) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_selects_ai_behavior(site);
        }
        let sub = self.subject_comp()?;
        (self.owner_input().is_none() && sub.owner == 0 && site.entity == sub.entity)
            .then(|| sub.placement_graphs.contains(&site.graph))
    }

    pub(super) fn ecs_set_ai_control_setting(
        &mut self,
        site: Site,
        scalar: f32,
        flag: bool,
    ) -> bool {
        if self.npc_pair().is_some() {
            return self.npc_set_ai_control_setting(site, scalar, flag);
        }
        false
    }

    pub(super) fn ecs_set_encounter_model_enabled(&mut self, site: Site, enabled: bool) -> bool {
        if self.npc_pair().is_some() {
            return self.npc_set_encounter_model_enabled(site, enabled);
        }
        if self.is_owner_site(site) {
            if let Some(tags) = self.tags_mods_mut() {
                tags.model_suppressed = !enabled;
                return true;
            }
        }
        false
    }

    pub(super) fn ecs_summoner_beam_damage(
        &mut self,
        site: Site,
        target: u32,
        amount: f64,
    ) -> bool {
        if self.npc_pair().is_some() {
            return self.npc_summoner_beam_damage(site, target, amount);
        }
        if !amount.is_finite() || amount <= 0.0 {
            return false;
        }
        self.ecs_queue_modify_health(site, target, -amount, None)
    }

    pub(super) fn ecs_objective_route_active(&self, site: Site) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_objective_route_active(site);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        self.ai_control()?.objective_route_active
    }

    pub(super) fn ecs_request_corpse_retirement(
        &mut self,
        site: Site,
        entity: u32,
        phase_exit: bool,
    ) -> bool {
        if self.npc_pair().is_some() {
            return self.npc_request_corpse_retirement(site, entity, phase_exit);
        }
        if self.owner_input().is_some() {
            return self.owner_request_corpse_retirement(site, entity);
        }
        if crate::game_combat::request_deployable_retirement(self.world, self.subject) {
            return true;
        }
        let Some(sub) = self.subject_comp() else {
            return false;
        };
        if site.entity != sub.entity || entity != sub.entity {
            return false;
        }
        if let Some(ai) = self.ai_control_mut() {
            ai.retirement_requested = true;
            return true;
        }
        if let Some(sub_mut) = self.subject_comp_mut() {
            sub_mut.dead = true;
            return true;
        }
        false
    }
}
