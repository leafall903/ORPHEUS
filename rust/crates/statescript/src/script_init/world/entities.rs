//! `WorldEntities` capability sub-trait for StateScript hosts.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use crate::{
    script_expr::{self, EntityRelation, OnFire, RoomEntityFacts},
    script_wire::Value,
};

use super::super::world_types::{HealthTargetFacts, Site, TargetTagEffect};

pub trait WorldEntities {
    fn body_display_name(&self, _site: Site, _entity: u32) -> Option<String> {
        None
    }

    fn objective_route_active(&self, _site: Site) -> Option<bool> {
        None
    }

    fn entity_exists(&self, _entity: u32) -> Option<bool> {
        None
    }

    fn entity_alive(&self, _site: Site, _entity: u32) -> bool {
        false
    }

    /// Signed native index; -1 means known no team, None means unavailable.
    fn viewer_team(&self, _site: Site) -> Option<i8> {
        None
    }

    fn entity_team(&self, _site: Site, _entity: u32) -> Option<i8> {
        None
    }

    fn entity_hero(&self, _site: Site, _entity: u32) -> Option<u64> {
        None
    }

    fn hero_definition(&self, _site: Site, _hero: u64) -> Option<u64> {
        None
    }

    fn entity_definition(&self, _site: Site, _entity: u32) -> Option<u64> {
        None
    }

    fn status_script_graph(&self, _effect: u64) -> Option<u32> {
        None
    }

    fn ruleset(&mut self, _id: u32) -> Option<Value> {
        None
    }

    /// Partial publication overrides cannot prove that a rule is absent.
    fn ruleset_present(&self, _id: u32) -> Option<bool> {
        None
    }

    fn entity_ruleset(&mut self, _entity: u32, _id: u32) -> Option<Value> {
        None
    }

    /// Opaque identity of a live actor in the current room sample. Compare
    /// tokens only for the same entity ID within this room.
    fn room_actor_identity(&self, _entity: u32) -> Option<u64> {
        None
    }

    /// Activity of the component's own body at this site. None means unavailable.
    fn body_active(&self, _site: Site) -> Option<bool> {
        None
    }

    /// Includes registered bodies that are dead. None means no facts are available.
    fn room_entities(&self) -> Option<&BTreeMap<u32, RoomEntityFacts>> {
        None
    }

    fn engine_setting(&self, _site: Site, _key: u32) -> script_expr::EngineSetting {
        script_expr::EngineSetting::Unavailable
    }

    /// Whether the process has a local presentation command at this site.
    /// Remote player and AI commands do not supply this fact.
    fn local_command_present(&self, _site: Site) -> Option<bool> {
        None
    }

    /// Base index of the host's fixed random sequence, when available.
    fn fixed_random_index(&mut self, _site: Site) -> Option<i64> {
        None
    }

    /// Read an indexed sample in the inclusive bounds without advancing a stream.
    fn fixed_random(&mut self, _site: Site, _index: i64, _low: i32, _high: i32) -> Option<i32> {
        None
    }

    fn native(&mut self, _site: Site, _config: &Json) -> Option<Value> {
        None
    }

    fn native_uses_initial(&self, _site: Site, _config: &Json) -> bool {
        false
    }

    fn body_scale(&mut self, _site: Site, _target: u32, _override_value: &Value) -> Option<f64> {
        None
    }

    fn has_target_tag(&self, _site: Site, _entity: u32, _tag: u64) -> Option<bool> {
        None
    }

    /// Add an authored base tag for the lifetime of a live entity.
    /// Returns `None` if this host does not provide target-tag actions,
    /// `Some(false)` if the target/tag is invalid, or `Some(true)` if applied.
    #[must_use]
    fn add_target_tag(&mut self, _site: Site, _entity: u32, _tag: u64) -> Option<bool> {
        None
    }

    /// Remove an authored base tag from a live entity.
    /// Returns `None` if this host does not provide target-tag actions,
    /// `Some(false)` if the target/tag is invalid, or `Some(true)` if applied.
    #[must_use]
    fn remove_target_tag(&mut self, _site: Site, _entity: u32, _tag: u64) -> Option<bool> {
        None
    }

    fn participant_targets(&self, _site: Site, _filter: &Json) -> Option<Vec<u32>> {
        None
    }

    fn encounter_body_alive(&self, _entity: u32) -> Option<bool> {
        None
    }

    #[must_use]
    fn assign_team(&mut self, _site: Site, _entity: u32, _team: i8) -> bool;

    /// Whether a playing seat has loaded. Spectators do not count.
    fn has_loaded_players(&self) -> Option<bool> {
        None
    }

    /// Loaded playing seats and capacity for the requested team.
    fn team_slots(&self, _team: u8) -> Option<(usize, usize)> {
        None
    }

    fn team_members(&self, _team: u8) -> Option<u32> {
        None
    }

    #[must_use]
    fn set_target_tag_effect(
        &mut self,
        _site: Site,
        _effect: TargetTagEffect,
        _active: bool,
    ) -> bool {
        false
    }

    fn scene_filter_policy(
        &self,
        _site: Site,
        _filter: &Json,
    ) -> Option<script_expr::SceneFilterPolicy> {
        None
    }

    /// Resolve a scene filter during delivery of a settled health target.
    fn settled_scene_filter_policy(
        &self,
        site: Site,
        filter: &Json,
        _target: &HealthTargetFacts,
    ) -> Option<script_expr::SceneFilterPolicy> {
        self.scene_filter_policy(site, filter)
    }

    fn entity_filter_flags(&self, _site: Site, _entity: u32) -> Option<u64> {
        None
    }

    fn entities_hostile(
        &self,
        _site: Site,
        _source: u32,
        _target: u32,
        _option: bool,
    ) -> Option<bool> {
        None
    }

    /// Resolve hostility using a target sampled at health settlement.
    fn settled_entities_hostile(
        &self,
        site: Site,
        source: u32,
        target: &HealthTargetFacts,
        option: bool,
    ) -> Option<bool> {
        self.entities_hostile(site, source, target.target, option)
    }

    fn entities_friendly(
        &self,
        _site: Site,
        _source: u32,
        _target: u32,
        _option: bool,
    ) -> Option<bool> {
        None
    }

    fn settled_entities_friendly(
        &self,
        site: Site,
        source: u32,
        target: &HealthTargetFacts,
        option: bool,
    ) -> Option<bool> {
        self.entities_friendly(site, source, target.target, option)
    }

    fn body_on_fire(&mut self, _site: Site, _entity: u32) -> Option<OnFire> {
        None
    }

    fn entity_component92(&self, _site: Site, _entity: u32) -> Option<bool> {
        None
    }

    /// None means this relationship is unsupported for the supplied entity.
    fn related_entity(
        &mut self,
        _site: Site,
        _relation: EntityRelation,
        _entity: u32,
    ) -> Option<u32> {
        None
    }

    /// Some(0) denotes a supported lookup with no linked entity in this slot.
    fn linked_entity(&mut self, _site: Site, _entity: u32, _slot: u32) -> Option<u32> {
        None
    }

    /// None leaves an encountered AI candidate explicitly unsupported.
    #[must_use]
    fn set_display_name(&mut self, _site: Site, _entity: u32, _name: u64, _active: bool) -> bool {
        false
    }

    /// Resolve the generation in the room snapshot used to admit script effects.
    fn room_body_generation(&self, _wire: u32) -> Option<u64> {
        None
    }

    /// Resolve the session actor collection for an authored placement send.
    fn placement_session_actors(&self, _source: Site) -> Option<Vec<u32>> {
        None
    }

    /// Write an entity-scoped variable on a foreign entity (e.g. `STU_0BDBC7B2` `RemoteSetVar`).
    #[must_use]
    fn write_foreign_entity_variable(
        &mut self,
        _site: Site,
        _target: u32,
        _variable: u32,
        _value: Value,
    ) -> bool;
}
