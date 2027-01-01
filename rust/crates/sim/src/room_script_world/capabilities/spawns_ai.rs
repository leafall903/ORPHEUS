//! `WorldSpawnsAi` implementation for `RoomScriptWorld`.

use serde_json::Value as Json;

use super::super::RoomScriptWorld;
use crate::{
    game_combat::dynamic_definitions,
    script_init::*,
    script_wire::{Value, Variables},
};

impl WorldSpawnsAi for RoomScriptWorld<'_> {
    fn spawn_pet(&mut self, site: Site, spawn: PetSpawn) -> Option<u32> {
        self.ecs_spawn_pet(site, spawn)
    }

    fn creation_primary_possessor(&mut self, site: Site, entity: u32) -> Option<u32> {
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        if entity == 0 {
            return Some(0);
        }
        if sub.controller != 0 && (entity == sub.entity || entity == sub.controller) {
            return Some(sub.controller);
        }
        self.spatial_frame()?.primary_possessor(entity)
    }

    fn despawn_pet(&mut self, site: Site, entity: u32) -> bool {
        self.ecs_despawn_pet(site, entity)
    }

    fn request_possess_entity(&mut self, site: Site, target: u32) -> bool {
        self.ecs_request_possess_entity(site, target)
    }

    fn duplicate_target_entity(&mut self, site: Site, target: u32) -> bool {
        self.ecs_duplicate_target_entity(site, target)
    }

    fn retire_definitions(&mut self, site: Site, entities: &[u32]) -> bool {
        if !dynamic_definitions::is_authorized_site(self.world, site.entity, self.subject) {
            // NPC pairs retire via `request_corpse_retirement` so their teardown hooks run.
            if self.npc_pair().is_some() {
                return false;
            }
            // Non-NPC subjects may treat an empty retirement set as a no-op or retire
            // themselves (never a foreign entity).
            if self.subject_comp().is_some_and(|s| site.entity == s.entity)
                && (entities.is_empty()
                    || (entities.iter().all(|&e| e == site.entity)
                        && entities
                            .iter()
                            .all(|&e| dynamic_definitions::exists(self.world, e) == Some(true))))
            {
                for &entity in entities {
                    dynamic_definitions::retire(self.world, entity);
                }
                return true;
            }
            return false;
        }
        for &entity in entities {
            dynamic_definitions::retire(self.world, entity);
        }
        true
    }

    fn request_corpse_retirement(&mut self, site: Site, entity: u32, phase_exit: bool) -> bool {
        self.ecs_request_corpse_retirement(site, entity, phase_exit)
    }

    fn ai_behavior_request(
        &mut self,
        site: Site,
        record: AiBehaviorRequest,
        active: bool,
    ) -> Option<bool> {
        self.ecs_ai_behavior_request(site, record, active)
    }

    fn supports_static_model_protection(&self, site: Site) -> bool {
        self.ecs_supports_static_model_protection(site)
    }

    fn set_encounter_model_enabled(&mut self, site: Site, enabled: bool) -> bool {
        self.ecs_set_encounter_model_enabled(site, enabled)
    }

    fn set_ai_control_setting(&mut self, site: Site, scalar: f32, flag: bool) -> bool {
        self.ecs_set_ai_control_setting(site, scalar, flag)
    }

    fn ai_control_override(
        &mut self,
        site: Site,
        record: AiControlOverride,
        active: bool,
    ) -> Option<bool> {
        self.ecs_ai_control_override(site, record, active)
    }

    fn ai_facing(&mut self, site: Site, record: AiFacing, active: bool) -> Option<bool> {
        self.ecs_ai_facing(site, record, active)
    }

    fn ai_weapon_override(
        &mut self,
        site: Site,
        record: AiWeaponOverride,
        active: bool,
    ) -> Option<bool> {
        self.ecs_ai_weapon_override(site, record, active)
    }

    fn create_entity(
        &mut self,
        site: Site,
        request: &EntityCreation,
    ) -> Result<Option<u32>, String> {
        self.ecs_create_entity(site, request)
    }

    fn ai_walk_speed(&self, site: Site) -> Option<f64> {
        self.ecs_ai_walk_speed(site)
    }

    fn selects_ai_behavior(&mut self, site: Site) -> Option<bool> {
        self.ecs_selects_ai_behavior(site)
    }

    fn spawn_placement_probe(
        &mut self,
        site: Site,
        point: [f64; 3],
        facing: [f64; 3],
    ) -> Option<PlacementProbeSpawn> {
        let source_graph = self.graphs().graph(site.graph)?;
        let (message_id, listener_params) = source_graph.nodes.iter().find_map(|node| {
            if node.class != "STUStatescriptEntryGameMessage" {
                return None;
            }
            let msg = node.game_message_id()?;
            let params = node.fields.get("m_params")?.as_array()?;
            if params.len() < 2 {
                return None;
            }
            Some((msg, params))
        })?;
        let (probe_graph, sender_node) = self
            .graphs()
            .find_graph(|graph| {
                graph.nodes.iter().any(|node| {
                    node.class == "STUStatescriptActionSendGameMessage"
                        && node.game_message_id() == Some(message_id)
                })
            })
            .and_then(|graph| {
                let sender = graph.nodes.iter().find(|node| {
                    node.class == "STUStatescriptActionSendGameMessage"
                        && node.game_message_id() == Some(message_id)
                })?;
                Some((graph, sender))
            })?;
        let sender_params = sender_node.fields.get("m_params")?.as_array()?;
        let mut variables = Variables::new();
        let vectors = [point, facing];
        for (idx, listener_entry) in listener_params.iter().take(2).enumerate() {
            let param_guid = listener_entry
                .get(crate::schema::fields::MODE_PLACEMENT_BINDING)
                .and_then(Json::as_str)
                .or_else(|| {
                    listener_entry
                        .get(crate::schema::fields::HEALTH_POOL_DESCRIPTOR)
                        .and_then(Json::as_str)
                });
            let key = sender_params
                .iter()
                .find(|entry| {
                    let g = entry
                        .get(crate::schema::fields::MODE_PLACEMENT_BINDING)
                        .and_then(Json::as_str);
                    param_guid.is_some() && g == param_guid
                })
                .and_then(|entry| {
                    entry
                        .get("m_value")
                        .and_then(|v| v.get("m_identifier"))
                        .and_then(Json::as_u64)
                })
                .map(|v| v as u32)?;
            variables.insert(key, Value::Vector(vectors[idx]));
        }
        Some(PlacementProbeSpawn {
            graph: probe_graph.index,
            variables,
        })
    }
}
