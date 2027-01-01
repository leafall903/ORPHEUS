//! `WorldSpawnsAi` capability sub-trait for StateScript hosts.

use super::super::world_types::{
    AiBehaviorRequest, AiControlOverride, AiFacing, AiWeaponOverride, EntityCreation, PetSpawn,
    PlacementProbeSpawn, Site,
};

pub trait WorldSpawnsAi {
    #[must_use]
    fn spawn_pet(&mut self, _site: Site, _spawn: PetSpawn) -> Option<u32>;

    fn creation_primary_possessor(&mut self, _site: Site, _entity: u32) -> Option<u32> {
        None
    }

    #[must_use]
    fn despawn_pet(&mut self, _site: Site, _entity: u32) -> bool;

    #[must_use]
    fn request_possess_entity(&mut self, _site: Site, _target: u32) -> bool;

    /// Echo Duplicate (`STUStatescriptStateCreateEntity` with `STU_0AC15F78`):
    /// copy `target`'s hero body for the duplicate duration.
    #[must_use]
    fn duplicate_target_entity(&mut self, _site: Site, _target: u32) -> bool;

    #[must_use]
    fn request_corpse_retirement(&mut self, _site: Site, _entity: u32, _phase_exit: bool) -> bool {
        false
    }

    /// Register/update a component-88 request, or remove its state-owned record.
    #[must_use]
    fn ai_behavior_request(
        &mut self,
        _site: Site,
        _record: AiBehaviorRequest,
        _active: bool,
    ) -> Option<bool> {
        None
    }

    /// The current body supports the static protected-entity rule with an enabled baseline.
    fn supports_static_model_protection(&self, _site: Site) -> bool {
        false
    }

    #[must_use]
    fn set_encounter_model_enabled(&mut self, _site: Site, _enabled: bool) -> bool {
        false
    }

    #[must_use]
    fn set_ai_control_setting(&mut self, _site: Site, _scalar: f32, _flag: bool) -> bool {
        false
    }

    #[must_use]
    fn ai_control_override(
        &mut self,
        _site: Site,
        _record: AiControlOverride,
        _active: bool,
    ) -> Option<bool> {
        None
    }

    #[must_use]
    fn ai_facing(&mut self, _site: Site, _record: AiFacing, _active: bool) -> Option<bool> {
        None
    }

    /// None: unavailable; false: the declared controller has no matching slot;
    /// true: the record was installed and must be removed on state teardown.
    #[must_use]
    fn ai_weapon_override(
        &mut self,
        _site: Site,
        _record: AiWeaponOverride,
        _active: bool,
    ) -> Option<bool> {
        None
    }

    /// Bind a new entity synchronously, or return no entity without changing
    /// the output variable. Implementations own fresh IDs and atomic rollback;
    /// no partially initialized body may be returned or published on failure.
    fn create_entity(
        &mut self,
        _site: Site,
        _request: &EntityCreation,
    ) -> Result<Option<u32>, String>;

    #[must_use]
    fn retire_definitions(&mut self, _site: Site, _entities: &[u32]) -> bool {
        false
    }

    /// Speed for walking under this host's authored AI navigation.
    fn ai_walk_speed(&self, _site: Site) -> Option<f64> {
        None
    }

    fn selects_ai_behavior(&mut self, _site: Site) -> Option<bool> {
        None
    }

    /// Spawn a real placement-probe graph to execute and emit its authored confirmation message.
    #[must_use]
    fn spawn_placement_probe(
        &mut self,
        site: Site,
        point: [f64; 3],
        facing: [f64; 3],
    ) -> Option<PlacementProbeSpawn>;
}
