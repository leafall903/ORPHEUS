//! `WorldCombat` implementation for `RoomScriptWorld`.

use serde_json::Value as Json;

use super::super::RoomScriptWorld;
use crate::{script_expr::HealthQuery, script_init::*, script_wire::Variables, vitals::PoolKind};

impl WorldCombat for RoomScriptWorld<'_> {
    fn summoner_beam_contact(&self, site: Site) -> Option<BeamContact> {
        self.ecs_summoner_beam_contact(site)
    }

    fn generic_beam_contact(
        &self,
        site: Site,
        origin: Option<[f64; 3]>,
        direction: Option<[f64; 3]>,
        length: Option<f64>,
        radius: f64,
        filter: &Json,
    ) -> Option<GenericBeamContact> {
        self.ecs_generic_beam_contact(site, origin, direction, length, radius, filter)
    }

    fn queue_modify_health(
        &mut self,
        site: Site,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
    ) -> bool {
        self.ecs_queue_modify_health(site, target, delta, impulse)
    }

    fn set_combat_mod(&mut self, site: Site, entry: Option<CombatModEntry>) -> bool {
        self.ecs_set_combat_mod(site, entry)
    }

    fn set_deflect_state(&mut self, site: Site, state: Option<DeflectState>) -> bool {
        self.ecs_set_deflect_state(site, state)
    }

    fn set_target_aura(
        &mut self,
        site: Site,
        targets: &[u32],
        effect: u64,
        param: Option<f64>,
        parameters: &Variables,
        elapsed_ms: u64,
    ) -> bool {
        self.ecs_set_target_aura(site, targets, effect, param, parameters, elapsed_ms)
    }

    fn summoner_beam_damage(&mut self, site: Site, target: u32, amount: f64) -> bool {
        self.ecs_summoner_beam_damage(site, target, amount)
    }

    fn can_break_breakables(&self, site: Site) -> bool {
        self.spatial_frame().is_some()
            && self.subject_comp().is_some_and(|s| site.entity == s.entity)
    }

    fn break_breakables_in_sphere(&mut self, _site: Site, center: [f64; 3], radius: f64) -> bool {
        if let Some(frame) = self.spatial_frame() {
            frame.break_in_sphere(center, radius);
            return true;
        }
        false
    }

    fn emit_contact_effect(
        &mut self,
        site: Site,
        source: u32,
        resource: u64,
        targets: &[u32],
    ) -> bool {
        self.ecs_emit_contact_effect(site, source, resource, targets)
    }

    fn self_damage(&mut self, site: Site, amount: f64) -> bool {
        self.ecs_self_damage(site, amount)
    }

    fn queue_health_change(&mut self, site: Site, target: u32, delta: f64) -> bool {
        self.ecs_queue_health_change(site, target, delta)
    }

    fn queue_health_changes(&mut self, site: Site, changes: &[(u32, f64)]) -> bool {
        self.ecs_queue_health_changes(site, changes)
    }

    fn queue_contact_damage(
        &mut self,
        site: Site,
        source_frame: u32,
        damage: f64,
        changes: &[(u32, Option<[f64; 3]>)],
    ) -> bool {
        self.ecs_queue_contact_damage(site, source_frame, damage, changes)
    }

    fn recharge_shields(&mut self, site: Site, amount: f64) -> bool {
        self.ecs_recharge_shields(site, amount)
    }

    fn explosion_damage(&mut self, site: Site, target: u32, amount: f64) -> bool {
        self.ecs_explosion_damage(site, target, amount)
    }

    fn entity_knockback_scale(&self, site: Site, entity: u32) -> f64 {
        self.ecs_entity_knockback_scale(site, entity)
    }

    fn entity_health(
        &self,
        site: Site,
        entity: u32,
        kind: Option<PoolKind>,
        maximum: bool,
    ) -> Option<f64> {
        self.ecs_entity_health(site, entity, kind, maximum)
    }

    fn total_health(&self, site: Site, entity: u32) -> HealthQuery {
        self.ecs_total_health(site, entity)
    }

    fn queue_modify_health_with_meta(
        &mut self,
        site: Site,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
        loadout: Option<u64>,
        tags: HitTags,
    ) -> bool {
        self.ecs_queue_modify_health_with_meta(site, target, delta, impulse, loadout, tags)
    }

    #[allow(clippy::too_many_arguments)]
    fn queue_modify_health_with_instigator(
        &mut self,
        site: Site,
        instigator: Option<u32>,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
        loadout: Option<u64>,
        tags: HitTags,
    ) -> bool {
        (self.healing_allowed || delta <= 0.0)
            && self.ecs_queue_modify_health_with_instigator(
                site, instigator, target, delta, impulse, loadout, tags,
            )
    }

    fn set_same_team_contact_suppressed(&mut self, site: Site, suppressed: bool) -> bool {
        self.ecs_set_same_team_contact_suppressed(site, suppressed)
    }

    fn set_outgoing_damage_filter(&mut self, site: Site, adjustment: Option<f64>) -> bool {
        self.ecs_set_outgoing_damage_filter(site, adjustment)
    }

    fn local_combat_context_available(&self, site: Site) -> Option<bool> {
        self.ecs_local_combat_context_available(site)
    }

    fn body_health(&self, site: Site, kind: Option<PoolKind>, maximum: bool) -> Option<f64> {
        self.ecs_body_health(site, kind, maximum)
    }

    fn add_health_pool(
        &mut self,
        site: Site,
        kind: PoolKind,
        maximum: f64,
        current: f64,
    ) -> Option<u32> {
        self.ecs_add_health_pool(site, kind, maximum, current)
    }

    fn add_timed_health_pool(
        &mut self,
        site: Site,
        kind: PoolKind,
        maximum: f64,
        current: f64,
    ) -> Option<u32> {
        self.ecs_add_timed_health_pool(site, kind, maximum, current)
    }

    fn add_temporary_shield(
        &mut self,
        site: Site,
        identifier: u64,
        amount: f64,
        stacked: bool,
    ) -> Option<u32> {
        self.ecs_add_temporary_shield(site, identifier, amount, stacked)
    }

    fn add_temporary_armour(&mut self, site: Site, identifier: u64, amount: f64) -> Option<u32> {
        self.ecs_add_temporary_armour(site, identifier, amount)
    }

    fn temporary_armour_current(&self, site: Site, identifier: u64) -> Option<f64> {
        self.ecs_temporary_armour_current(site, identifier)
    }

    fn temporary_shield_current(&self, site: Site, identifier: u64) -> Option<f64> {
        self.ecs_temporary_shield_current(site, identifier)
    }

    fn drain_temporary_shield(&mut self, site: Site, identifier: u64, amount: f64) -> Option<f64> {
        self.ecs_drain_temporary_shield(site, identifier, amount)
    }

    fn health_pool_current(&self, site: Site, pool: u32) -> Option<f64> {
        self.ecs_health_pool_current(site, pool)
    }

    fn drain_health_pool(&mut self, site: Site, pool: u32, amount: f64) -> Option<f64> {
        self.ecs_drain_health_pool(site, pool, amount)
    }

    fn remove_health_pool(&mut self, site: Site, pool: u32) -> Option<f64> {
        self.ecs_remove_health_pool(site, pool)
    }

    fn add_wave_health(&mut self, site: Site, amount: f64) -> Option<Option<u32>> {
        self.ecs_add_wave_health(site, amount)
    }

    fn combat_targets(&self, site: Site, config: &Json) -> Option<Vec<u32>> {
        self.ecs_combat_targets(site, config)
    }

    fn modify_health(&mut self, _site: Site, _elapsed_ms: u64) -> bool {
        false
    }

    fn ground_wave_targets(&self, site: Site, wave: &GroundWave, reach: f64) -> Option<Vec<u32>> {
        self.ecs_ground_wave_targets(site, wave, reach)
    }

    fn shockwave_targets(&mut self, site: Site, reach: f64) -> Option<Vec<u32>> {
        self.ecs_shockwave_targets(site, reach)
    }

    fn set_target_status(
        &mut self,
        _site: Site,
        _effect: u64,
        _targets: &[u32],
        _params: Variables,
    ) -> bool {
        // Defer to `set_target_aura` so `param` and `elapsed_ms` are preserved.
        false
    }

    fn cooldown_rate_modifier(&self, site: Site) -> Option<f64> {
        if self.is_owner_site(site) || self.subject_comp().is_some_and(|s| site.entity == s.entity)
        {
            Some(0.0)
        } else {
            None
        }
    }
}
