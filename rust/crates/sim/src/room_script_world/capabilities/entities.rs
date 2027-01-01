//! `WorldEntities` implementation for `RoomScriptWorld`.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use super::super::{RoomScriptWorld, components::*};
use crate::{
    game_combat::{RoomSpatialFrame, dynamic_definitions},
    script_expr::{EngineSetting, EntityRelation, OnFire, RoomEntityFacts, SceneFilterPolicy},
    script_init::*,
    script_wire::Value,
};

impl WorldEntities for RoomScriptWorld<'_> {
    fn body_display_name(&self, site: Site, entity: u32) -> Option<String> {
        self.ecs_body_display_name(site, entity)
    }

    fn objective_route_active(&self, site: Site) -> Option<bool> {
        self.ecs_objective_route_active(site)
    }

    fn entity_exists(&self, entity: u32) -> Option<bool> {
        self.ecs_entity_exists(entity)
    }

    fn entity_alive(&self, site: Site, entity: u32) -> bool {
        self.ecs_entity_alive(site, entity)
    }

    fn viewer_team(&self, _site: Site) -> Option<i8> {
        self.viewer_team
    }

    fn entity_team(&self, site: Site, entity: u32) -> Option<i8> {
        self.ecs_entity_team(site, entity)
    }

    fn entity_hero(&self, site: Site, entity: u32) -> Option<u64> {
        self.ecs_entity_hero(site, entity)
    }

    fn hero_definition(&self, _site: Site, hero: u64) -> Option<u64> {
        self.ecs_hero_definition(hero)
    }

    fn entity_definition(&self, site: Site, entity: u32) -> Option<u64> {
        self.ecs_entity_definition(site, entity)
    }

    fn ruleset(&mut self, id: u32) -> Option<Value> {
        self.ecs_ruleset(id)
    }

    fn has_loaded_players(&self) -> Option<bool> {
        if self.publication_subject()?.wire != crate::world::GAME_MODE_ENTITY {
            return None;
        }
        let sample = self.world.get_resource::<RoomLoadingSample>()?;
        Some(sample.loaded.iter().any(|&count| count > 0))
    }

    fn team_slots(&self, team: u8) -> Option<(usize, usize)> {
        if self.publication_subject()?.wire != crate::world::GAME_MODE_ENTITY {
            return None;
        }
        let sample = self.world.get_resource::<RoomLoadingSample>()?;
        let i = usize::from(team);
        Some((
            *sample.loaded.get(i)?,
            usize::from(sample.capacities.get(i).copied().flatten()?),
        ))
    }

    fn ruleset_present(&self, id: u32) -> Option<bool> {
        if self.publication_subject()?.wire != crate::world::GAME_MODE_ENTITY {
            return None;
        }
        let rules = self.world.get_resource::<AreaModeRules>()?;
        Some(
            rules.0.contains_key(&id)
                || self
                    .world
                    .get::<RoomPublicationRules>(self.subject)
                    .is_some_and(|overrides| overrides.0.contains_key(&id)),
        )
    }

    fn entity_ruleset(&mut self, entity: u32, id: u32) -> Option<Value> {
        self.ecs_entity_ruleset(entity, id)
    }

    fn room_actor_identity(&self, entity: u32) -> Option<u64> {
        self.ecs_room_actor_identity(entity)
    }

    fn body_active(&self, site: Site) -> Option<bool> {
        self.ecs_body_active(site)
    }

    fn room_entities(&self) -> Option<&BTreeMap<u32, RoomEntityFacts>> {
        self.spatial_frame()
            .and_then(RoomSpatialFrame::entity_facts)
    }

    fn engine_setting(&self, _site: Site, key: u32) -> EngineSetting {
        crate::body_ruleset::engine_setting(self.graphs(), self.mode(), key)
    }

    fn local_command_present(&self, site: Site) -> Option<bool> {
        self.ecs_local_command_present(site)
    }

    fn native(&mut self, site: Site, config: &Json) -> Option<Value> {
        if self.has_rail_speed(site)
            && crate::script_expr::native_shape(
                config,
                crate::schema::classes::NATIVE_ENTITY_CAPABILITY,
                None,
            )
        {
            // Retail's native query returns the midpoint without a match balance record.
            return Some(Value::Float(0.5));
        }
        self.ecs_native(site, config)
    }

    fn native_uses_initial(&self, site: Site, config: &Json) -> bool {
        self.ecs_native_uses_initial(site, config)
    }

    fn body_scale(&mut self, site: Site, target: u32, override_value: &Value) -> Option<f64> {
        self.ecs_body_scale(site, target, override_value)
    }

    fn has_target_tag(&self, site: Site, entity: u32, tag: u64) -> Option<bool> {
        if dynamic_definitions::is_authorized_site(self.world, site.entity, self.subject) {
            if let Some(present) = dynamic_definitions::has_tag(self.world, entity, tag) {
                return Some(present);
            }
        }
        self.ecs_has_target_tag(site, entity, tag)
    }

    fn add_target_tag(&mut self, site: Site, entity: u32, tag: u64) -> Option<bool> {
        if !dynamic_definitions::is_authorized_site(self.world, site.entity, self.subject) {
            return None;
        }
        Some(
            crate::script_expr::valid_entity(entity)
                && tag != 0
                && dynamic_definitions::set_tag(self.world, entity, tag, true),
        )
    }

    fn remove_target_tag(&mut self, site: Site, entity: u32, tag: u64) -> Option<bool> {
        if !dynamic_definitions::is_authorized_site(self.world, site.entity, self.subject) {
            return None;
        }
        Some(
            crate::script_expr::valid_entity(entity)
                && tag != 0
                && dynamic_definitions::set_tag(self.world, entity, tag, false),
        )
    }

    fn participant_targets(&self, site: Site, filter: &Json) -> Option<Vec<u32>> {
        self.ecs_participant_targets(site, filter)
    }

    fn encounter_body_alive(&self, entity: u32) -> Option<bool> {
        self.ecs_encounter_body_alive(entity)
    }

    fn assign_team(&mut self, site: Site, entity: u32, team: i8) -> bool {
        self.ecs_assign_team(site, entity, team)
    }

    fn team_members(&self, team: u8) -> Option<u32> {
        self.ecs_team_members(team)
    }

    fn set_target_tag_effect(&mut self, site: Site, effect: TargetTagEffect, active: bool) -> bool {
        self.ecs_set_target_tag_effect(site, effect, active)
    }

    fn scene_filter_policy(&self, site: Site, filter: &Json) -> Option<SceneFilterPolicy> {
        self.ecs_scene_filter_policy(site, filter)
    }

    fn settled_scene_filter_policy(
        &self,
        site: Site,
        filter: &Json,
        target: &HealthTargetFacts,
    ) -> Option<SceneFilterPolicy> {
        self.ecs_settled_scene_filter_policy(site, filter, target)
    }

    fn entity_filter_flags(&self, site: Site, entity: u32) -> Option<u64> {
        self.ecs_entity_filter_flags(site, entity)
    }

    fn entities_hostile(&self, site: Site, source: u32, target: u32, option: bool) -> Option<bool> {
        self.ecs_entities_hostile(site, source, target, option)
    }

    fn entities_friendly(
        &self,
        site: Site,
        source: u32,
        target: u32,
        option: bool,
    ) -> Option<bool> {
        self.ecs_entities_friendly(site, source, target, option)
    }

    fn settled_entities_hostile(
        &self,
        site: Site,
        source: u32,
        target: &HealthTargetFacts,
        option: bool,
    ) -> Option<bool> {
        self.ecs_settled_entities_hostile(site, source, target, option)
    }

    fn body_on_fire(&mut self, site: Site, entity: u32) -> Option<OnFire> {
        self.ecs_body_on_fire(site, entity)
    }

    fn entity_component92(&self, site: Site, entity: u32) -> Option<bool> {
        self.ecs_entity_component92(site, entity)
    }

    fn related_entity(&mut self, site: Site, relation: EntityRelation, entity: u32) -> Option<u32> {
        self.ecs_related_entity(site, relation, entity)
    }

    fn linked_entity(&mut self, site: Site, entity: u32, slot: u32) -> Option<u32> {
        self.ecs_linked_entity(site, entity, slot)
    }

    fn set_display_name(&mut self, site: Site, entity: u32, name: u64, active: bool) -> bool {
        self.ecs_set_display_name(site, entity, name, active)
    }

    fn room_body_generation(&self, wire: u32) -> Option<u64> {
        self.ecs_room_body_generation(wire)
    }

    fn placement_session_actors(&self, source: Site) -> Option<Vec<u32>> {
        let sample = self.placement_sample(source)?;
        Some(
            sample
                .spatial
                .candidates()
                .iter()
                .map(|actor| actor.entity)
                .collect(),
        )
    }

    fn status_script_graph(&self, effect: u64) -> Option<u32> {
        self.env().status_scripts.graph_for(effect)
    }

    fn write_foreign_entity_variable(
        &mut self,
        site: Site,
        target: u32,
        variable: u32,
        value: Value,
    ) -> bool {
        self.ecs_write_foreign_entity_variable(site, target, variable, value)
    }
}
