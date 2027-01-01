//! Native STU expression evaluation, entity variables, metadata queries,
//! participant filtering, and static anchor lookups for [`super::ecs_host::RoomScriptWorld`].

use serde_json::Value as Json;

use super::{RoomScriptWorld, components::RoomPlacementTeams};
use crate::{
    entity_script_host::EntityScriptHost,
    game_combat::{BotState, PlayerBodyState, RoomActorsIndexResource},
    script_expr::{EntityRelation, EquippedCosmetic, OnFire, native_shape},
    script_init::*,
    script_wire::Value,
    world::{GAME_MODE_ENTITY, player_entity},
};

const HUD_HEALTH: u32 = 1732;

impl RoomScriptWorld<'_> {
    pub(super) fn ecs_entity_variable(&self, entity: u32, id: u32) -> Option<Value> {
        if self.npc_pair().is_some() {
            return self.npc_entity_variable(entity, id);
        }
        if self.owner_input().is_some() {
            return self.owner_entity_variable(entity, id);
        }
        if self.gate().is_some() {
            return EntityScriptHost::resolve_mode_entity_variable(
                entity,
                GAME_MODE_ENTITY,
                &self.env().mode_variables,
                id,
            );
        }
        if let Some(enc) = self.encounter() {
            return EntityScriptHost::resolve_mode_entity_variable(
                entity,
                enc.gate.entity,
                &enc.gate_variables,
                id,
            );
        }
        if let Some(variables) = self
            .world
            .get_resource::<super::components::RoomPlacementScriptVariables>()
            .and_then(|placements| placements.0.get(&entity))
        {
            return Some(variables.get(&id).cloned().unwrap_or(Value::Null));
        }
        if entity == GAME_MODE_ENTITY {
            if let Some(value) = self
                .world
                .get::<super::components::RoomPublicationModeInputs>(self.subject)
                .and_then(|inputs| inputs.0.get(&id))
            {
                return Some(value.clone());
            }
            return self
                .graphs()
                .mode_variables(self.mode())
                .map(|variables| variables.get(&id).copied().map_or(Value::Null, Value::from));
        }
        if self.publication_subject().is_some() {
            return self.spatial_frame()?.actor_variable(entity, id);
        }
        let sub = self.subject_comp()?;
        if entity != sub.entity {
            if let Some(frame) = self.spatial_frame() {
                if let Some(value) = frame.actor_variable(entity, id) {
                    return Some(value);
                }
                if frame.actor_pose(entity).is_some() {
                    return Some(Value::Null);
                }
            }
            return None;
        }
        let vitals = &self.vitals_comp()?.vitals;
        match id {
            OWNER_HEALTH | HUD_HEALTH => Some(Value::Float(vitals.total())),
            HUD_MAX_HEALTH => Some(Value::Float(vitals.maximum())),
            _ => None,
        }
    }

    pub(super) fn ecs_native(&self, site: Site, config: &Json) -> Option<Value> {
        if config.get("$").and_then(Json::as_str)
            == Some(crate::schema::classes::NATIVE_TUNING_LOOKUP)
        {
            let param = config.get(crate::schema::fields::NATIVE_PARAM)?;
            if param.get("$").and_then(Json::as_str)
                == Some(crate::schema::classes::NATIVE_TUNING_GUID)
            {
                let hex = param
                    .get(crate::schema::fields::NATIVE_PARAM)
                    .and_then(Json::as_str)?;
                let raw = hex.strip_prefix("0x").or_else(|| hex.strip_prefix("0X"))?;
                let guid = u64::from_str_radix(raw, 16).ok()?;
                return crate::body_ruleset::tuning_float(self.graphs(), guid).map(Value::Float);
            }
            return None;
        }
        if self.npc_pair().is_some() {
            return self.npc_native(site, config);
        }
        if self.owner_input().is_some() {
            return self.owner_native(site, config);
        }
        if self.gate().is_some() {
            return EntityScriptHost::resolve_mode_entity_native(config, GAME_MODE_ENTITY);
        }
        if site.entity == GAME_MODE_ENTITY
            && self
                .publication_subject()
                .is_some_and(|subject| subject.wire == site.entity)
            && native_shape(config, crate::schema::classes::NATIVE_MODE_ENTITY, None)
        {
            return Some(Value::Entity(site.entity));
        }
        if self
            .publication_subject()
            .is_some_and(|subject| subject.wire == site.entity)
            && (site.entity == GAME_MODE_ENTITY
                || self
                    .world
                    .contains_resource::<super::components::RoomStartupScripts>()
                || self
                    .world
                    .get::<super::components::RoomPublicationModeInputs>(self.subject)
                    .is_some())
            && native_shape(config, crate::schema::classes::ENTITY_TAG_METADATA, None)
        {
            return Some(Value::Entity(GAME_MODE_ENTITY));
        }
        if let Some(enc) = self.encounter() {
            if native_shape(config, crate::schema::classes::ENTITY_TAG_METADATA, None) {
                return Some(Value::Entity(GAME_MODE_ENTITY));
            }
            if site.entity == GAME_MODE_ENTITY
                && native_shape(config, crate::schema::classes::NATIVE_ROOM_MEMBERSHIP, None)
            {
                return Some(Value::Entity(0));
            }
            if site.entity == GAME_MODE_ENTITY
                && config["$"] == crate::schema::classes::NATIVE_CHARGE_EFFECT_PARAMS
                && crate::script_expr::native_fields(
                    config,
                    &[
                        "m_filter",
                        crate::schema::fields::ENTITY_FILTER_OWNER_MODE,
                        crate::schema::fields::ENTITY_FILTER_SORT,
                        crate::schema::fields::ENTITY_FILTER_MAX_RANGE,
                    ],
                )
                && [
                    "m_filter",
                    crate::schema::fields::ENTITY_FILTER_OWNER_MODE,
                    crate::schema::fields::ENTITY_FILTER_MAX_RANGE,
                ]
                .iter()
                .all(|key| config[key].is_null())
            {
                let tag = crate::script_expr::target_tag_config(
                    &config[crate::schema::fields::ENTITY_FILTER_SORT],
                )?;
                let entity = enc.anchors.targets(tag)?.first().copied().or_else(|| {
                    let index = self.world.resource::<RoomActorsIndexResource>();
                    index.by_wire.keys().copied().find(|&body| {
                        crate::game_combat::encounter_body_has_target_tag_in_world(
                            self.world, body, tag,
                        ) == Some(true)
                    })
                });
                return Some(Value::Entity(entity.unwrap_or(0)));
            }
            return (site.entity == GAME_MODE_ENTITY
                && native_shape(
                    config,
                    crate::schema::classes::NATIVE_ENCOUNTER_QUERY,
                    Some("m_resourceKey"),
                )
                && config
                    .get("m_resourceKey")
                    .is_some_and(serde_json::Value::is_null))
            .then_some(Value::Asset(enc.difficulty));
        }
        if let Some(sub) = self.subject_comp() {
            if site.entity == sub.entity {
                if let Some(class) = config.get("$").and_then(Json::as_str) {
                    match class {
                        crate::schema::classes::NATIVE_ENTITY_STATE_QUERY => {
                            return Some(Value::Entity(sub.entity));
                        }
                        crate::schema::classes::NATIVE_ENTITY_TEAM => {
                            return Some(Value::Asset(self.mode()));
                        }
                        crate::schema::classes::NATIVE_ANCHOR_QUERY => {
                            return Some(Value::Bool(
                                self.mode() == crate::game_content::TUTORIAL_MODE,
                            ));
                        }
                        crate::schema::classes::NATIVE_ACTOR_STATUS
                        | crate::schema::classes::NATIVE_MATCH_FLAG => {
                            return Some(Value::Bool(false));
                        }
                        crate::schema::classes::NATIVE_EQUIPPED_COSMETIC
                            if sub.owner == 0
                                && self.ecs_entity_exists(GAME_MODE_ENTITY) == Some(false)
                                && native_shape(config, class, Some("m_entity"))
                                && config.get("m_entity").is_some_and(|mode| {
                                    native_shape(
                                        mode,
                                        crate::schema::classes::ENTITY_TAG_METADATA,
                                        None,
                                    )
                                }) =>
                        {
                            return Some(Value::Bool(false));
                        }
                        crate::schema::classes::NATIVE_PLAYER_METADATA if sub.owner == 0 => {
                            return Some(Value::Null);
                        }
                        // Room bots have none, like the authored NPCs; their death handler asks.
                        crate::schema::classes::NATIVE_MODE_ENTITY
                            if sub.owner == 0 && native_shape(config, class, None) =>
                        {
                            return Some(Value::Entity(0));
                        }
                        crate::schema::classes::NATIVE_ACTOR_GROUNDED
                            if sub.owner == 0
                                && (crate::script_expr::is_zeroed_owner_selector(config)
                                    || crate::script_expr::native_fields(
                                        config,
                                        &[
                                            crate::schema::fields::EXPRESSION_VALUE_PARAM,
                                            crate::schema::fields::NATIVE_OPERAND_A,
                                            crate::schema::fields::NATIVE_OPERAND_B,
                                            crate::schema::fields::NATIVE_OPERAND_C,
                                            crate::schema::fields::NATIVE_OPERAND_D,
                                        ],
                                    )) =>
                        {
                            return Some(Value::Null);
                        }
                        // An owned actor calls out to its team exactly as its owner does.
                        crate::schema::classes::NATIVE_ACTOR_GROUNDED
                            if sub.owner != 0
                                && config
                                    .get(crate::schema::fields::EXPRESSION_VALUE_PARAM)
                                    .is_some_and(|own| {
                                        native_shape(
                                            own,
                                            crate::schema::classes::TARGET_ARRAY_FILTER,
                                            None,
                                        )
                                    }) =>
                        {
                            let position = self.pose()?.position;
                            return Some(
                                self.ally_entities(config, sub.entity, sub.team, position),
                            );
                        }
                        crate::schema::classes::NATIVE_ACTOR_VELOCITY
                            if sub.owner != 0
                                && config.get("m_target").is_some_and(|own| {
                                    native_shape(
                                        own,
                                        crate::schema::classes::TARGET_ARRAY_FILTER,
                                        None,
                                    )
                                }) =>
                        {
                            return Some(Value::Null);
                        }
                        crate::schema::classes::ENTITY_TAG_METADATA if sub.owner != 0 => {
                            return self
                                .graphs()
                                .mode_variables(self.mode())
                                .map(|_| Value::Entity(GAME_MODE_ENTITY));
                        }
                        _ if sub.owner != 0 => return None,
                        _ => {}
                    }
                }
                if native_shape(config, crate::schema::classes::ENTITY_TAG_METADATA, None) {
                    return Some(Value::Entity(GAME_MODE_ENTITY));
                }
                if crate::script_expr::is_zeroed_owner_selector(config) {
                    return Some(Value::Entity(sub.entity));
                }
            }
        }
        None
    }

    pub(super) fn ecs_native_uses_initial(&self, site: Site, config: &Json) -> bool {
        if self.npc_pair().is_some() {
            return self.npc_native_uses_initial(site, config);
        }
        false
    }

    pub(super) fn ecs_entity_ruleset(&self, entity: u32, id: u32) -> Option<Value> {
        if entity == GAME_MODE_ENTITY {
            return self
                .world
                .get::<super::components::RoomPublicationRules>(self.subject)
                .and_then(|rules| rules.0.get(&id).cloned())
                .or_else(|| {
                    match self
                        .world
                        .get_resource::<super::components::AreaModeRules>()
                    {
                        Some(rules) => rules.0.get(&id).cloned(),
                        None => self.graphs().mode_ruleset_value(self.mode(), 0, id),
                    }
                });
        }
        let hero = self
            .spatial_frame()
            .and_then(|frame| frame.actor_hero(entity))
            .or_else(|| {
                self.subject_comp()
                    .filter(|sub| sub.entity == entity)
                    .map(|sub| sub.hero)
            })
            .filter(|&hero| hero != 0)?;
        crate::body_ruleset::get(
            self.graphs(),
            self.mode(),
            hero,
            crate::body_ruleset::ActorKind::Player,
            id,
        )
    }

    pub(super) fn ecs_ruleset(&self, id: u32) -> Option<Value> {
        if let Some(value) = self
            .world
            .get::<super::components::RoomPublicationRules>(self.subject)
            .and_then(|rules| rules.0.get(&id))
        {
            return Some(value.clone());
        }
        if self
            .publication_subject()
            .is_some_and(|s| s.wire == GAME_MODE_ENTITY)
        {
            if let Some(rules) = self
                .world
                .get_resource::<super::components::AreaModeRules>()
            {
                return rules.0.get(&id).cloned();
            }
        }
        if self.npc_pair().is_some() {
            return self.npc_ruleset(id);
        }
        let sub = self.subject_comp()?;
        if sub.hero != 0 || self.owner_input().is_some() {
            return crate::body_ruleset::get(
                self.graphs(),
                self.mode(),
                sub.hero,
                crate::body_ruleset::ActorKind::Player,
                id,
            );
        }
        None
    }

    pub(super) fn ecs_static_target(&self, tag: u64) -> Option<u32> {
        if self.npc_pair().is_some() {
            return self.npc_static_target(tag);
        }
        let enc = self.encounter()?;
        match enc.anchors.targets(tag)? {
            &[entity] => Some(entity),
            _ => None,
        }
    }

    pub(super) fn ecs_team_members(&self, team: u8) -> Option<u32> {
        if self.npc_pair().is_some() {
            return self.npc_team_members(team);
        }
        if let Some(counts) = self.env().team_member_counts {
            return counts.count(team);
        }
        // A prepared encounter can run before the room has admitted any seats.
        let enc = self.encounter()?;
        (team < 5).then_some(u32::from(team == enc.director_team))
    }

    pub(super) fn ecs_participant_targets(&self, site: Site, filter: &Json) -> Option<Vec<u32>> {
        if self.owner_input().is_some() {
            return self.owner_participant_targets(site, filter);
        }
        if let Some(enc) = self.encounter() {
            let filter = filter.as_object()?;
            let player_query = filter
                .get(crate::schema::fields::ENTITY_FILTER_ALIVE_MASK)
                .and_then(Json::as_u64)
                == Some(0x40000)
                && filter
                    .get(crate::schema::fields::ENTITY_FILTER_INCLUDE_SELF)
                    .and_then(Json::as_u64)
                    == Some(0x800000);
            let enemy_query = filter
                .get(crate::schema::fields::ENTITY_FILTER_ALIVE_MASK)
                .and_then(Json::as_u64)
                == Some(1)
                && filter
                    .get(crate::schema::fields::ENTITY_FILTER_INCLUDE_SELF)
                    .and_then(Json::as_u64)
                    == Some(0x1000000);
            let masks = [
                (
                    crate::schema::fields::ENTITY_FILTER_ALIVE_MASK,
                    if player_query { 0x40000 } else { 1 },
                ),
                (
                    crate::schema::fields::ENTITY_FILTER_INCLUDE_SELF,
                    if player_query { 0x800000 } else { 0x1000000 },
                ),
                (crate::schema::fields::ENTITY_FILTER_TYPE_MASK, 0x10),
            ];
            if site.entity != GAME_MODE_ENTITY
                || !(player_query || enemy_query)
                || enc.director_team != 0
                || filter
                    .get(crate::schema::fields::ENTITY_FILTER_SORT)
                    .is_some_and(|v| !v.is_null())
                || !masks
                    .iter()
                    .all(|(k, v)| filter.get(*k).and_then(Json::as_u64) == Some(*v))
                || filter.iter().any(|(k, v)| {
                    k != "$"
                        && !masks.iter().any(|(m, _)| k == m)
                        && !v.is_null()
                        && v.as_u64() != Some(0)
                })
            {
                return None;
            }
            let index = self.world.resource::<RoomActorsIndexResource>();
            return Some(if player_query {
                let mut players: Vec<u32> = index
                    .players_by_wire
                    .iter()
                    .filter_map(|(&wire, &entity)| {
                        let state = self.world.get::<PlayerBodyState>(entity)?;
                        (state.team == 0 && state.alive()).then_some(wire)
                    })
                    .collect();
                if players.is_empty() {
                    vec![player_entity(0)]
                } else {
                    players.sort_unstable();
                    players
                }
            } else {
                index
                    .by_wire
                    .values()
                    .filter_map(|&entity| self.world.get::<BotState>(entity))
                    .filter(|state| state.bot.spawn.team == 1 && !state.bot.dead)
                    .map(|state| state.bot.entity)
                    .collect()
            });
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        let Some(frame) = self.spatial_frame() else {
            return Some(Vec::new());
        };
        let mut matches = Vec::new();
        for candidate in frame.candidates() {
            let flags = self
                .ecs_entity_filter_flags(site, candidate.entity)
                .unwrap_or(crate::match_scene::HERO_BIT);
            if !EntityScriptHost::matches_participant_filter(
                sub.entity,
                sub.team,
                candidate.entity,
                candidate.team,
                filter,
                Some(flags),
            ) {
                continue;
            }
            matches.push(candidate.entity);
        }
        Some(matches)
    }

    pub(super) fn ecs_related_entity(
        &self,
        site: Site,
        relation: EntityRelation,
        entity: u32,
    ) -> Option<u32> {
        if self.npc_pair().is_some() {
            return self.npc_related_entity(relation, entity);
        }
        if self.owner_input().is_some() {
            return self.owner_related_entity(site, relation, entity);
        }
        if self.encounter().is_some() {
            if (site.entity, relation) != (GAME_MODE_ENTITY, EntityRelation::CurrentPossessor) {
                return None;
            }
            return crate::game_combat::encounter_possessor_in_world(self.world, entity);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        if sub.owner != 0 {
            return match relation {
                EntityRelation::CreatorBody
                | EntityRelation::ScriptReferenceEntity
                | EntityRelation::ScriptOriginalSourceEntity
                    if entity == sub.entity =>
                {
                    Some(sub.owner)
                }
                EntityRelation::Participant => {
                    if !crate::script_expr::valid_entity(entity) {
                        Some(0)
                    } else if let Some(frame) = self.spatial_frame() {
                        frame
                            .actor_creator(entity)
                            .or_else(|| frame.actor_owner(entity))
                            .or(Some(entity))
                    } else if entity == sub.entity && sub.owner != 0 {
                        Some(sub.owner)
                    } else {
                        Some(entity)
                    }
                }
                EntityRelation::OwningController if entity == sub.entity => Some(
                    self.world
                        .get::<super::components::AuthoredPetOwner>(self.subject)
                        .map_or(sub.controller, |owner| owner.0),
                ),
                EntityRelation::CurrentPossessor | EntityRelation::AiControlEntity
                    if entity == sub.entity =>
                {
                    Some(sub.controller)
                }
                EntityRelation::AiControlEntity if entity == sub.owner => self
                    .spatial_frame()
                    .and_then(|f| f.actor_controller(entity))
                    .or(Some(sub.controller)),
                EntityRelation::PossessedBody | EntityRelation::ControllerBodyField
                    if entity == 0 =>
                {
                    Some(0)
                }
                EntityRelation::OwningController | EntityRelation::CurrentPossessor => {
                    let frame = self.spatial_frame()?;
                    if !crate::script_expr::valid_entity(entity)
                        || frame.is_retired(entity)
                        || frame.is_unowned_body(entity)
                    {
                        Some(0)
                    } else {
                        frame.last_controller(entity)
                    }
                }
                EntityRelation::PossessedBody => self.spatial_frame()?.controller_body(entity),
                _ => None,
            };
        }
        match relation {
            // An owned subject answers its creator relation from the owner
            // the room mounted at startup; that fact is independent of the
            // controller, which resolves through the arms below.
            EntityRelation::CreatorBody if entity == sub.entity && sub.owner != 0 => {
                Some(sub.owner)
            }
            EntityRelation::Participant => {
                if !crate::script_expr::valid_entity(entity) {
                    Some(0)
                } else if let Some(frame) = self.spatial_frame() {
                    frame
                        .actor_creator(entity)
                        .or_else(|| frame.actor_owner(entity))
                        .or(Some(entity))
                } else if entity == sub.entity && sub.owner != 0 {
                    Some(sub.owner)
                } else {
                    Some(entity)
                }
            }
            EntityRelation::PossessedBody
                if entity == sub.entity && sub.placement_graphs.contains(&site.graph) =>
            {
                Some(sub.entity)
            }
            EntityRelation::OwningController | EntityRelation::CurrentPossessor
                if entity == sub.entity =>
            {
                Some(sub.controller)
            }
            // A damage receiver or status script can query an attacker's owning
            // controller / current possessor, not only its own body.
            EntityRelation::OwningController | EntityRelation::CurrentPossessor => {
                let frame = self.spatial_frame()?;
                if !crate::script_expr::valid_entity(entity)
                    || frame.is_retired(entity)
                    || frame.is_unowned_body(entity)
                {
                    Some(0)
                } else {
                    frame.last_controller(entity)
                }
            }
            EntityRelation::AiControlEntity if entity == sub.entity => Some(0),
            EntityRelation::PossessedBody | EntityRelation::ControllerBodyField if entity == 0 => {
                Some(0)
            }
            EntityRelation::PossessedBody if sub.controller != 0 && entity == sub.controller => {
                Some(sub.entity)
            }
            EntityRelation::PossessedBody => self.spatial_frame()?.controller_body(entity),
            _ => None,
        }
    }

    pub(super) fn ecs_linked_entity(&self, _site: Site, entity: u32, slot: u32) -> Option<u32> {
        if self.npc_pair().is_some() {
            return self.npc_linked_entity(entity, slot);
        }
        None
    }

    pub(super) fn ecs_entity_team(&self, site: Site, entity: u32) -> Option<i8> {
        if let Some(team) = self
            .world
            .get_resource::<RoomPlacementTeams>()
            .and_then(|teams| teams.0.get(&entity))
        {
            return Some(*team);
        }
        if self
            .publication_subject()
            .is_some_and(|s| s.wire == site.entity)
        {
            if let Some(player) = self
                .world
                .get_resource::<RoomActorsIndexResource>()
                .and_then(|index| index.players_by_owner.get(&entity))
                .and_then(|handle| {
                    self.world
                        .get::<PlayerBodyState>(handle.entity)
                        .filter(|state| state.id == handle.id)
                })
            {
                return i8::try_from(player.team).ok();
            }
            return self
                .spatial_frame()?
                .candidates()
                .iter()
                .find(|candidate| candidate.entity == entity)
                .and_then(|candidate| candidate.team)
                .and_then(|team| i8::try_from(team).ok());
        }
        if self.npc_pair().is_some() {
            return self.npc_entity_team(entity);
        }
        if self.owner_input().is_some() {
            return self.owner_entity_team(site, entity);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        if entity == sub.entity {
            return sub.team.and_then(|t| i8::try_from(t).ok());
        }
        self.spatial_frame()?
            .candidates()
            .iter()
            .find(|c| c.entity == entity)
            .and_then(|c| c.team)
            .and_then(|t| i8::try_from(t).ok())
    }

    pub(super) fn ecs_entity_hero(&self, site: Site, entity: u32) -> Option<u64> {
        if self.npc_pair().is_some() {
            return self.npc_entity_hero(site, entity);
        }
        if let Some(sub) = self.subject_comp() {
            if entity == sub.entity && sub.hero != 0 {
                return Some(sub.hero);
            }
        }
        self.spatial_frame()?.actor_hero(entity)
    }

    pub(super) fn ecs_entity_definition(&self, site: Site, entity: u32) -> Option<u64> {
        if let Some(body) = super::dynamic_definitions::get(self.world, entity) {
            return Some(body.definition);
        }
        if self.npc_pair().is_some() {
            return self.npc_entity_definition(site, entity);
        }
        if self.owner_input().is_some() {
            return self.owner_entity_definition(site, entity);
        }
        let sub = self.subject_comp()?;
        if site.entity == sub.entity && entity == sub.entity && sub.body_definition != 0 {
            return Some(sub.body_definition);
        }
        // Any other room identity answers from the frozen frame table (the
        // creator's body definition for a deployed actor's hero query).
        self.spatial_frame()?.actor_definition(entity)
    }

    pub(super) fn ecs_equipped_cosmetic(
        &self,
        entity: u32,
        slot: usize,
        cosmetic: EquippedCosmetic,
    ) -> Option<u64> {
        let sub = self.subject_comp()?;
        if !sub.matches_site_entity(entity) {
            return None;
        }
        let owner = self.owner_input()?;
        let slots = match cosmetic {
            EquippedCosmetic::Spray => &owner.wheel_cosmetics.sprays,
            EquippedCosmetic::EmoteAlias => &owner.wheel_cosmetics.emote_aliases,
            EquippedCosmetic::EmoteBlendTree => &owner.wheel_cosmetics.emote_blend_trees,
        };
        slots.get(slot).copied()
    }

    pub(super) fn ecs_animation_duration(
        &self,
        site: Site,
        blend_tree: u64,
        alias: u64,
        category: u64,
    ) -> Option<f64> {
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        self.env().anim_timing.as_deref()?.duration(
            sub.body_definition,
            blend_tree,
            alias,
            category,
        )
    }

    pub(super) fn ecs_local_command_present(&self, site: Site) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_local_command_present(site);
        }
        let sub = self.subject_comp()?;
        (self
            .world
            .get::<super::components::ScriptMotionOutboxComponent>(self.subject)
            .is_some()
            && crate::script_expr::valid_entity(sub.entity)
            && site.entity == sub.entity)
            .then_some(false)
    }

    pub(super) fn ecs_has_dynamic_map_rigid_bodies(&self, site: Site) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_has_dynamic_map_rigid_bodies(site);
        }
        let sub = self.subject_comp()?;
        (site.entity == sub.entity).then_some(false)
    }

    pub(super) fn ecs_local_combat_context_available(&self, site: Site) -> Option<bool> {
        if self.npc_pair().is_some() {
            return Some(false);
        }
        let sub = self.subject_comp()?;
        (self
            .world
            .get::<super::components::ScriptMotionOutboxComponent>(self.subject)
            .is_some()
            && crate::script_expr::valid_entity(sub.entity)
            && site.entity == sub.entity)
            .then_some(false)
    }

    pub(super) fn ecs_for_code_transport(&self, site: Site) -> Option<bool> {
        (self.subject_comp().is_some()
            || self
                .publication_subject()
                .is_some_and(|subject| subject.wire == site.entity))
        .then_some(false)
    }

    pub(super) fn ecs_body_on_fire(&self, site: Site, entity: u32) -> Option<OnFire> {
        if self.npc_pair().is_some() {
            return self.npc_body_on_fire(site, entity);
        }
        if self.owner_input().is_some() {
            let sub = self.subject_comp()?;
            return self
                .owner_related_entity(site, EntityRelation::CurrentPossessor, entity)
                .map(|_| OnFire::Active(sub.controller_on_fire));
        }
        let sub = self.subject_comp()?;
        if !sub.matches_site_entity(site.entity) || !sub.matches_site_entity(entity) {
            return None;
        }
        Some(OnFire::Active(sub.controller_on_fire))
    }

    pub(super) fn ecs_body_has_hardpoint(
        &self,
        site: Site,
        entity: u32,
        hardpoint: u64,
    ) -> Option<bool> {
        let sub = self.subject_comp()?;
        if site.entity != sub.entity || entity != sub.entity {
            return None;
        }
        let pose = self.pose()?;
        Some(
            pose.model_hardpoints
                .as_deref()?
                .reference_position(hardpoint)
                .is_some(),
        )
    }

    pub(super) fn ecs_body_active(&self, site: Site) -> Option<bool> {
        if self.owner_input().is_some() {
            self.is_owner_site(site).then_some(())?;
            let dead = self
                .vitals_comp()
                .is_some_and(|v| v.vitals.death().is_some());
            return self
                .env()
                .room_activity
                .map(|activity| activity.allows_body_activity() && !dead);
        }
        let sub = self.subject_comp()?;
        (sub.owner == 0 && site.entity == sub.entity).then_some(true)
    }

    pub(super) fn ecs_room_actor_identity(&self, entity: u32) -> Option<u64> {
        self.spatial_frame()?.actor_identity(entity)
    }

    pub(super) fn ecs_room_body_generation(&self, wire: u32) -> Option<u64> {
        self.spatial_frame()?.body_generation(wire)
    }

    pub(super) fn ecs_outline_context_available(&self, site: Site) -> Option<bool> {
        if self.npc_pair().is_some() {
            return Some(false);
        }
        let sub = self.subject_comp()?;
        (crate::script_expr::valid_entity(sub.entity) && site.entity == sub.entity).then_some(false)
    }

    pub(super) fn ecs_supports_static_model_protection(&self, site: Site) -> bool {
        if self.npc_pair().is_some() {
            return self.npc_supports_static_model_protection(site);
        }
        self.is_owner_site(site)
    }

    pub(super) fn ecs_spatial_binding_owner_available(&self, site: Site) -> Option<bool> {
        let sub = self.subject_comp()?;
        (crate::script_expr::valid_entity(sub.entity) && site.entity == sub.entity).then_some(false)
    }

    pub(super) fn ecs_voice_category_service_available(&self, site: Site) -> Option<bool> {
        if self.placed_voice_emitter(site).is_some() {
            return Some(false);
        }
        let sub = self.subject_comp()?;
        (crate::script_expr::valid_entity(sub.entity) && site.entity == sub.entity).then_some(false)
    }

    pub(super) fn ecs_player_stats_available(&self, site: Site) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_player_stats_service_available(site);
        }
        if self.owner_input().is_some() {
            return self.is_owner_site(site).then_some(true);
        }
        let sub = self.subject_comp()?;
        (crate::script_expr::valid_entity(sub.entity) && site.entity == sub.entity).then_some(false)
    }

    pub(super) fn ecs_player_stats_service_available(&self, site: Site) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_player_stats_service_available(site);
        }
        if self.owner_input().is_some() {
            return self.is_owner_site(site).then_some(true);
        }
        let sub = self.subject_comp()?;
        if !crate::script_expr::valid_entity(sub.entity) || site.entity != sub.entity {
            return None;
        }
        Some(sub.owner != 0)
    }

    pub(super) fn ecs_player_stats_sink_ready(&self, site: Site) -> bool {
        if self.owner_input().is_some() {
            return self.is_owner_site(site);
        }
        self.subject_comp().is_some_and(|sub| {
            sub.owner != 0
                && crate::script_expr::valid_entity(sub.entity)
                && site.entity == sub.entity
        })
    }

    pub(super) fn ecs_record_player_stat(
        &mut self,
        site: Site,
        target: u32,
        stat: u64,
        amount: f64,
    ) -> bool {
        let allowed = self.is_owner_site(site)
            || self.subject_comp().is_some_and(|sub| {
                sub.owner != 0
                    && crate::script_expr::valid_entity(sub.entity)
                    && site.entity == sub.entity
            });
        if !allowed {
            return false;
        }
        let frame = self.env().spatial_frame.clone();
        if let (Some(frame), Some(outbox)) = (frame.as_deref(), self.requests_mut()) {
            outbox
                .script_requests
                .queue_record_stat(frame, target, stat, amount);
        }
        true
    }

    pub(super) fn ecs_combat_targets(&self, site: Site, config: &Json) -> Option<Vec<u32>> {
        if config.get("$").and_then(Json::as_str)
            == Some(crate::schema::classes::NATIVE_ON_FIRE_METRIC)
            && self.placement_sample(site).is_some()
        {
            return self.placement_session_actors(site);
        }
        if self.npc_pair().is_some() {
            return self.npc_combat_targets(site, config);
        }
        None
    }

    pub(super) fn ecs_targets_with_tag(
        &self,
        site: Site,
        tag: u64,
        excluded: u64,
    ) -> Option<Vec<u32>> {
        if self.npc_pair().is_some() {
            return self.npc_targets_with_tag(site, tag, excluded);
        }
        if self.is_owner_site(site) {
            let Some(entities) = self.spatial_frame().and_then(|f| f.entity_facts()) else {
                return Some(Vec::new());
            };
            let matches = entities
                .iter()
                .filter_map(|(&entity, facts)| {
                    (facts.tags.presence(tag) == Some(true)
                        && facts.tags.presence(excluded) != Some(true))
                    .then_some(entity)
                })
                .collect();
            return Some(matches);
        }
        None
    }

    pub(super) fn ecs_tagged_placements(&self, site: Site, tag: u64) -> Option<&[u32]> {
        if self.npc_pair().is_some() {
            return self.npc_tagged_placements(site, tag);
        }
        if self
            .publication_subject()
            .is_some_and(|s| s.wire == site.entity)
        {
            let areas = self
                .world
                .get_resource::<super::components::PlacementAreas>()?;
            return Some(areas.1.get(&tag).map_or(&[], Vec::as_slice));
        }
        None
    }

    pub(super) fn ecs_tagged_collection_placements(
        &self,
        site: Site,
        tag: u64,
    ) -> Option<Vec<u32>> {
        let mut entities = self.ecs_tagged_placements(site, tag)?.to_vec();
        if let Some(tagged) = self
            .publication_subject()
            .filter(|subject| subject.wire == site.entity)
            .and_then(|_| {
                self.world
                    .get_resource::<super::components::RoomSpawnTags>()
            })
            .and_then(|spawns| spawns.0.get(&tag))
        {
            entities.extend_from_slice(tagged);
            entities.sort_unstable();
            entities.dedup();
        }
        Some(entities)
    }

    pub(super) fn ecs_entity_component92(&self, site: Site, entity: u32) -> Option<bool> {
        if self.npc_pair().is_some() {
            return self.npc_entity_component92(site, entity);
        }
        let subject = self.subject_comp()?;
        if (self.is_owner_site(site) || (subject.owner != 0 && site.entity == subject.entity))
            && entity == subject.controller
            && entity != subject.entity
            && crate::script_expr::valid_entity(entity)
        {
            return self
                .graphs()
                .entity_body(crate::match_scene::PLAYER_DEFINITION)?
                .component92_present;
        }
        None
    }

    pub(super) fn ecs_accepts_client_self_message(&self, site: Site, topic: u64) -> bool {
        if self.npc_pair().is_some() {
            return false;
        }
        let Some(sub) = self.subject_comp() else {
            return false;
        };
        site.entity == sub.entity && !self.graphs().has_server_message_receiver(topic)
    }

    pub(super) fn ecs_write_foreign_entity_variable(
        &mut self,
        site: Site,
        target: u32,
        variable: u32,
        value: Value,
    ) -> bool {
        if self.npc_pair().is_some() {
            return self.npc_write_foreign_entity_variable(site, target, variable, value);
        }
        let Some(entity) = self.subject_comp().map(|s| s.entity) else {
            return false;
        };
        if site.entity != entity || target == entity {
            return false;
        }
        let frame = self.env().spatial_frame.clone();
        frame.as_deref().is_some_and(|frame| {
            self.requests_mut().is_some_and(|o| {
                o.script_requests
                    .queue_entity_variable_write(frame, target, variable, value)
            })
        })
    }
}
