//! `WorldCombat` capability sub-trait for StateScript hosts.

use serde_json::Value as Json;

use crate::{script_expr, script_runtime::PoolKind, script_wire::Variables};

use super::super::world_types::{
    BeamContact, CombatModEntry, DeflectState, GenericBeamContact, GroundWave, HitTags, Site,
};

pub trait WorldCombat {
    fn summoner_beam_contact(&self, _site: Site) -> Option<BeamContact> {
        None
    }

    fn generic_beam_contact(
        &self,
        _site: Site,
        _origin: Option<[f64; 3]>,
        _direction: Option<[f64; 3]>,
        _length: Option<f64>,
        _radius: f64,
        _filter: &Json,
    ) -> Option<GenericBeamContact> {
        None
    }

    #[must_use]
    fn queue_modify_health(
        &mut self,
        site: Site,
        target: u32,
        delta: f64,
        _impulse: Option<[f64; 3]>,
    ) -> bool {
        if delta != 0.0 {
            self.queue_health_change(site, target, delta)
        } else {
            false
        }
    }

    #[must_use]
    fn set_combat_mod(&mut self, _site: Site, _entry: Option<CombatModEntry>) -> bool;

    #[must_use]
    fn set_deflect_state(&mut self, _site: Site, _state: Option<DeflectState>) -> bool;

    /// Replace the site's targets and named values. Exit withdraws both collections.
    #[must_use]
    fn set_target_status(
        &mut self,
        _site: Site,
        _effect: u64,
        _targets: &[u32],
        _params: Variables,
    ) -> bool;

    #[must_use]
    fn set_target_aura(
        &mut self,
        _site: Site,
        _targets: &[u32],
        _effect: u64,
        _param: Option<f64>,
        _parameters: &Variables,
        _elapsed_ms: u64,
    ) -> bool;

    fn can_break_breakables(&self, _site: Site) -> bool;

    #[must_use]
    fn break_breakables_in_sphere(&mut self, _site: Site, _center: [f64; 3], _radius: f64) -> bool;

    #[must_use]
    fn summoner_beam_damage(&mut self, _site: Site, _target: u32, _amount: f64) -> bool;

    #[must_use]
    fn emit_contact_effect(
        &mut self,
        _site: Site,
        _source: u32,
        _resource: u64,
        _targets: &[u32],
    ) -> bool;

    #[must_use]
    fn self_damage(&mut self, _site: Site, _amount: f64) -> bool;

    /// Admit a signed health request for application by the world.
    #[must_use]
    fn queue_health_change(&mut self, site: Site, target: u32, delta: f64) -> bool;

    /// Admit every signed change together or leave the host queue unchanged.
    #[must_use]
    fn queue_health_changes(&mut self, _site: Site, _changes: &[(u32, f64)]) -> bool;

    #[must_use]
    fn queue_contact_damage(
        &mut self,
        _site: Site,
        _source_frame: u32,
        _damage: f64,
        _changes: &[(u32, Option<[f64; 3]>)],
    ) -> bool;

    /// Restore the owner's shield pools. A zero amount checks support without changing health.
    #[must_use]
    fn recharge_shields(&mut self, _site: Site, _amount: f64) -> bool;

    #[must_use]
    fn explosion_damage(&mut self, _site: Site, _target: u32, _amount: f64) -> bool;

    fn entity_knockback_scale(&self, _site: Site, _entity: u32) -> f64 {
        1.0
    }

    fn entity_health(
        &self,
        site: Site,
        entity: u32,
        kind: Option<PoolKind>,
        maximum: bool,
    ) -> Option<f64> {
        (entity == site.entity)
            .then(|| self.body_health(site, kind, maximum))
            .flatten()
    }

    fn total_health(&self, site: Site, entity: u32) -> script_expr::HealthQuery {
        self.entity_health(site, entity, None, false).map_or(
            script_expr::HealthQuery::Unavailable,
            script_expr::HealthQuery::Present,
        )
    }

    #[must_use]
    fn queue_modify_health_with_meta(
        &mut self,
        site: Site,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
        _loadout: Option<u64>,
        _tags: HitTags,
    ) -> bool {
        self.queue_modify_health(site, target, delta, impulse)
    }

    #[allow(clippy::too_many_arguments)]
    #[must_use]
    fn queue_modify_health_with_instigator(
        &mut self,
        site: Site,
        _instigator: Option<u32>,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
        loadout: Option<u64>,
        tags: HitTags,
    ) -> bool;

    #[must_use]
    fn set_same_team_contact_suppressed(&mut self, _site: Site, _suppressed: bool) -> bool;

    #[must_use]
    fn set_outgoing_damage_filter(&mut self, _site: Site, _adjustment: Option<f64>) -> bool;

    /// Whether the local combat accumulator is available to this state's owner.
    /// `None` means the host cannot establish availability for this binding.
    fn local_combat_context_available(&self, _site: Site) -> Option<bool> {
        None
    }

    /// A missing kind reads the total across all pools.
    fn body_health(&self, _site: Site, _kind: Option<PoolKind>, _maximum: bool) -> Option<f64> {
        None
    }

    fn add_health_pool(
        &mut self,
        _site: Site,
        _kind: PoolKind,
        _maximum: f64,
        _current: f64,
    ) -> Option<u32> {
        None
    }

    fn add_timed_health_pool(
        &mut self,
        site: Site,
        kind: PoolKind,
        maximum: f64,
        current: f64,
    ) -> Option<u32> {
        self.add_health_pool(site, kind, maximum, current)
    }

    /// Acquire a temporary shield and return its release handle. Concurrent
    /// nonstacking registrations for one identifier share a balance but
    /// release independently.
    fn add_temporary_shield(
        &mut self,
        _site: Site,
        _identifier: u64,
        _amount: f64,
        _stacked: bool,
    ) -> Option<u32> {
        None
    }

    fn temporary_shield_current(&self, _site: Site, _identifier: u64) -> Option<f64> {
        None
    }

    /// Each scoped armour grant expires independently of other grants of the same type.
    fn add_temporary_armour(&mut self, _site: Site, _identifier: u64, _amount: f64) -> Option<u32> {
        None
    }

    fn temporary_armour_current(&self, _site: Site, _identifier: u64) -> Option<f64> {
        None
    }

    /// Drain only the named pool and return its remaining amount.
    fn drain_temporary_shield(
        &mut self,
        _site: Site,
        _identifier: u64,
        _amount: f64,
    ) -> Option<f64> {
        None
    }

    fn health_pool_current(&self, _site: Site, _pool: u32) -> Option<f64> {
        None
    }

    fn drain_health_pool(&mut self, _site: Site, _pool: u32, _amount: f64) -> Option<f64> {
        None
    }

    fn remove_health_pool(&mut self, _site: Site, _pool: u32) -> Option<f64> {
        None
    }

    /// The inner None denotes a live component whose body has already died.
    fn add_wave_health(&mut self, _site: Site, _amount: f64) -> Option<Option<u32>> {
        None
    }

    /// Ordered bound combat bodies for the supported scene query.
    fn combat_targets(&self, _site: Site, _config: &Json) -> Option<Vec<u32>> {
        None
    }

    fn ground_wave_targets(
        &self,
        _site: Site,
        _wave: &GroundWave,
        _reach: f64,
    ) -> Option<Vec<u32>> {
        None
    }

    fn shockwave_targets(&mut self, _site: Site, _reach: f64) -> Option<Vec<u32>> {
        None
    }

    #[must_use]
    fn modify_health(&mut self, _site: Site, _elapsed_ms: u64) -> bool;

    /// Active additive cooldown-rate modifier for `site`, if tracked by the host.
    #[must_use]
    fn cooldown_rate_modifier(&self, site: Site) -> Option<f64>;
}
