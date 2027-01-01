//! StateScript continuous state effects, health pools, AI overrides, stacks, and weapon volleys.

use crate::schema::{classes, fields};
use std::{collections::BTreeMap, sync::Arc};

use orpheus_runtime::format::parse_guid;
use serde_json::Value as Json;

use crate::{
    script_expr::{self, Scope, Variable, truthy},
    script_graph::{Node, asset_guid},
    script_modifiers::{DirectionModifier, Modifier, ModifierKey, Operation, SPEED_SLOT, narrow},
    script_runtime::{FRAME_MS, GAME_MODE_ENTITY, MAX_MOVEMENT_AXIS, PoolKind},
    script_wire::{Value, Variables},
};

use super::Vm;
use crate::script_init::{
    ABILITY_PUSHED, ABILITY_RUNNING, HUD_HEALTH, HUD_MAX_HEALTH, LINK_PRIORITY, MAX_PENDING_SHOTS,
    MAX_PLUG_DEPTH, OWNER_HEALTH, SCRIPT_SOURCE, SUBGRAPH_STATES,
    machine::{Event, LinkValue, StateKey, VarKey, VariableLink, Volley},
    shapes::{
        array_field, chase_lerp, chase_step, chase_value, configured, field, immediate_self_damage,
        named_temporary_pool, pool_kind, pool_number, raw_indices, same, shot_delay, source_key,
        stored,
    },
    types::{ChasePayload, InitFault, Issue, ReportedShot, ShotEvent, StateKind},
    world::{
        AiBehaviorRequest, AiControlOverride, AiFacing, AiWeaponOverride, PetSpawn, Site,
        TargetTagEffect, VelocityAxis, VelocityOp,
    },
};

mod kinematics_motion;
mod kinematics_status;
mod kinematics_typed;
mod motion_waves;
mod placement_cast;
mod target_effects;
mod tracking_ai;
mod volley_presentation;
mod weapons_stacks;

/// A ModifyHealth that finishes (`m_8B707686`) without the continuous flag
/// but with a period (`m_95F1FB0B`) applies its amount over that period.
pub(in crate::script_init) fn timed_health_spread(node: &Node) -> bool {
    node.class == "STUStatescriptStateModifyHealth"
        && field(&node.fields, fields::CART_TRACKING_PARAM_A).as_u64() != Some(1)
        && field(&node.fields, fields::SPATIAL_QUERY_RADIUS).as_u64() == Some(1)
        && !field(&node.fields, fields::SHAPE_FIELD_95F1FB0B).is_null()
}

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    /// The authored spread period of a continuous ModifyHealth, in seconds.
    pub(in crate::script_init) fn modify_health_period(
        &mut self,
        id: u16,
        node: &Node,
    ) -> Option<f64> {
        let period_field = field(&node.fields, fields::SHAPE_FIELD_95F1FB0B);
        if period_field.is_null() {
            return Some(1.0);
        }
        self.evaluate(id, node, period_field, None)
            .and_then(pool_number)
            .filter(|period| period.is_finite() && *period > 0.0)
    }

    pub(in crate::script_init) fn begin_target_tag(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let add = field(&node.fields, "m_targetTags");
        let suppress = field(&node.fields, fields::EFFECT_FIELD_44D1BE94);
        let (literal, present) = match (add.is_null(), suppress.is_null()) {
            (false, true) => (add, true),
            (true, false) => (suppress, false),
            _ => {
                self.report(site, Issue::UnsupportedField("target tag operands"));
                return Ok(());
            }
        };
        let Some(tag) = script_expr::target_tag_config(literal).filter(|&tag| tag != 0) else {
            self.report(site, Issue::UnsupportedField("target tag literal"));
            return Ok(());
        };
        let Some(Value::Entity(entity)) = self.evaluate(
            key.instance,
            node,
            field(&node.fields, fields::GRAPH_FIELD_31714AFC),
            None,
        ) else {
            self.report(site, Issue::UnsupportedField("target tag entity"));
            return Ok(());
        };
        let effect = TargetTagEffect {
            entity,
            tag,
            present,
        };
        if !self
            .world
            .entities_mut()
            .is_some_and(|__w| __w.set_target_tag_effect(site, effect, true))
        {
            self.report(site, Issue::UnsupportedField("target tag effect"));
            return Ok(());
        }
        let target_generation = self
            .world
            .entities()
            .and_then(|__w| __w.room_body_generation(entity));
        self.state_mut(key).expect("active target tag").kind = StateKind::TargetTag {
            effect: Some(effect),
            target_generation,
        };
        Ok(())
    }

    pub(in crate::script_init) fn ai_behavior_value(
        &mut self,
        key: StateKey,
        node: &Node,
        name: &str,
        default: f64,
    ) -> Result<Option<Value>, InitFault> {
        let mut config = field(&node.fields, name);
        for _ in 0..MAX_PLUG_DEPTH {
            self.spend("AI behavior scalar")?;
            if config.is_null() {
                return Ok(Some(Value::Float(default)));
            }
            if script_expr::native_shape(
                config,
                classes::CONFIG_VAR_ENTITY_REF,
                Some("m_configVars"),
            ) {
                config = config
                    .get("m_configVars")
                    .and_then(Json::as_array)
                    .and_then(|items| items.first())
                    .unwrap_or(&Json::Null);
            } else {
                return Ok(self
                    .evaluate(key.instance, node, config, Some(key))
                    .map(|value| {
                        if value == Value::Null {
                            Value::Float(default)
                        } else {
                            value
                        }
                    }));
            }
        }
        self.report(
            self.site(key.instance, node),
            Issue::UnsupportedField("AI behavior config depth"),
        );
        Ok(None)
    }

    pub(in crate::script_init) fn update_ai_behavior(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let previous = match self.state(key).map(|state| state.kind) {
            Some(StateKind::AiBehavior { record }) => record,
            _ => return Ok(()),
        };
        let (priority, prefer_later) = if let Some(previous) = previous {
            (previous.priority, previous.prefer_later)
        } else {
            let cfg = field(&node.fields, "m_priority");
            if cfg.is_null() {
                (0.0, false)
            } else {
                if !script_expr::native_fields(cfg, &["m_priority", "m_resourceKey"])
                    || field(cfg, "$").as_str() != Some(classes::EXPR_CLASS_8A491388)
                    || !field(cfg, "m_resourceKey").is_null()
                    || !field(cfg, "m_priority")
                        .as_str()
                        .and_then(parse_guid)
                        .is_some_and(|guid| guid >> 48 == 0x0c40)
                {
                    self.report(
                        site,
                        Issue::UnsupportedField("AI behavior priority resource"),
                    );
                    return Ok(());
                }
                match script_expr::stack_priority(cfg) {
                    Ok(priority) => (f64::from(priority.level), priority.above_equals),
                    Err(error) => {
                        self.report(site, Issue::Expression(error));
                        return Ok(());
                    }
                }
            }
        };
        let Some(flag) = self.ai_behavior_value(key, node, fields::EFFECT_FIELD_88881C38, 0.0)?
        else {
            return Ok(());
        };
        let mut shared = [0.0; 2];
        for (number, name) in shared
            .iter_mut()
            .zip([fields::EFFECT_FIELD_36998F8A, fields::EFFECT_FIELD_44064F45])
        {
            let Some(value) = self.ai_behavior_value(key, node, name, 0.0)? else {
                return Ok(());
            };
            *number = script_expr::to_float(&value);
        }
        let (class, fields): (&'static str, &[(&str, f64)]) = match node.class.as_str() {
            classes::EFFECT_CLASS_B61E6681 => (
                classes::EFFECT_CLASS_B61E6681,
                &[(fields::EFFECT_FIELD_203D6B00, 0.0), ("m_weight", 0.0)],
            ),
            classes::EFFECT_CLASS_CFA338CB => (
                classes::EFFECT_CLASS_CFA338CB,
                &[
                    (fields::EFFECT_FIELD_DC8A3A89, 0.0),
                    (fields::EFFECT_FIELD_503D6044, 0.0),
                    (fields::EFFECT_FIELD_157D72D1, 0.0),
                ],
            ),
            classes::EFFECT_CLASS_600E3C59 => (
                classes::EFFECT_CLASS_600E3C59,
                &[
                    (fields::EFFECT_FIELD_D655C99A, 2.0),
                    ("m_width", 2.0),
                    ("m_weight", 0.0),
                    ("", 0.0),
                    (fields::EFFECT_FIELD_B802CBBA, 1.0),
                ],
            ),
            _ => unreachable!("AI behavior class"),
        };
        let mut inputs = [0.0; 5];
        for (index, (name, default)) in fields.iter().enumerate() {
            if name.is_empty() {
                continue;
            }
            let Some(value) = self.ai_behavior_value(key, node, name, *default)? else {
                return Ok(());
            };
            inputs[index] = script_expr::to_float(&value);
        }
        if class == classes::EFFECT_CLASS_CFA338CB {
            inputs[2] =
                f64::from((inputs[2] * f64::from((std::f64::consts::PI / 180.0) as f32)) as f32);
        }
        if class == classes::EFFECT_CLASS_600E3C59 {
            inputs[3] = f64::from(
                match field(&node.fields, fields::GRAPH_FIELD_DD792FF0).as_u64() {
                    Some(0) => 1.0f32 / 60.0,
                    Some(1) => 0.05,
                    Some(2) => 0.1,
                    Some(4) => 0.5,
                    _ => 0.2,
                },
            );
        }
        if shared
            .iter()
            .chain(inputs.iter())
            .any(|value| !value.is_finite())
        {
            self.report(site, Issue::UnsupportedField("AI behavior finite inputs"));
            return Ok(());
        }
        let record = AiBehaviorRequest {
            class,
            priority,
            prefer_later,
            flag: truthy(&flag),
            shared,
            inputs,
        };
        match self
            .world
            .spawns_ai_mut()
            .and_then(|__w| __w.ai_behavior_request(site, record, true))
        {
            Some(true) => {
                self.state_mut(key).expect("active AI behavior").kind = StateKind::AiBehavior {
                    record: Some(record),
                }
            }
            Some(false) => (),
            None => self.report(site, Issue::UnsupportedField("AI behavior component")),
        }
        Ok(())
    }

    pub(in crate::script_init) fn refresh_contact(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let Some(value) = self.evaluate(
            key.instance,
            node,
            field(&node.fields, fields::GRAPH_FIELD_53FCEDBF),
            Some(key),
        ) else {
            return Ok(());
        };
        let targets = match value {
            Value::Array(items) => items,
            Value::Null => Vec::new(),
            value => vec![value],
        };
        let mut entities = Vec::with_capacity(targets.len());
        for value in targets {
            self.spend("contact effect target")?;
            let Value::Entity(entity) = value else {
                if matches!(value, Value::Null | Value::Integer(0) | Value::Bool(false)) {
                    continue;
                }
                self.report(site, Issue::UnsupportedField("contact effect target"));
                return Ok(());
            };
            if !script_expr::valid_entity(entity) {
                continue;
            }
            entities.push(entity);
        }
        if entities.is_empty() {
            return Ok(());
        }
        // The state admission already checked the immutable resource and sync binding.
        let resource = node.field("m_contactSet.m_contactSet").and_then(asset_guid);
        if !resource.is_some_and(|resource| {
            self.world
                .combat_mut()
                .is_some_and(|__w| __w.emit_contact_effect(site, site.entity, resource, &entities))
        }) {
            self.report(site, Issue::UnsupportedField("contact effect service"));
        }
        Ok(())
    }

    pub(in crate::script_init) fn begin_npc_health_change(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        if self
            .world
            .combat_mut()
            .is_some_and(|__w| __w.modify_health(site, 0))
        {
            self.register_tick(key, self.machine.now_ms);
            return Ok(());
        }
        if let Some(damage) = immediate_self_damage(node, key.raw) {
            if !damage.skip_dead_owner || !self.machine.owner_dead {
                return self.apply_npc_self_damage(site, damage.amount);
            }
            return Ok(());
        }
        let Some(target) = self.creation_scalar(
            key.instance,
            node,
            field(&node.fields, fields::PROXIMITY_PARAM_C),
            Value::Null,
        )?
        else {
            return Ok(());
        };
        if matches!(target, Value::Null | Value::Integer(0) | Value::Entity(0))
            || target == Value::Array(Vec::new())
        {
            return Ok(());
        }
        let config = field(&node.fields, "m_modifyHealth");
        let is_npc_explosion_shape = node.pos == 38
            && matches!(target, Value::Entity(e) if e != site.entity && script_expr::valid_entity(e))
            && field(config, fields::MODIFY_HEALTH_TYPE).as_u64() == Some(1)
            && field(&node.fields, fields::SHAPE_FIELD_95F1FB0B).is_null();
        if !is_npc_explosion_shape {
            let entities: Vec<u32> = match &target {
                Value::Entity(entity) if script_expr::valid_entity(*entity) => vec![*entity],
                Value::Array(items) => items
                    .iter()
                    .filter_map(|v| match *v {
                        Value::Entity(entity) if script_expr::valid_entity(entity) => Some(entity),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            if !entities.is_empty() {
                let amount = self
                    .creation_scalar(key.instance, node, field(config, "m_amount"), Value::Null)?
                    .and_then(pool_number)
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .unwrap_or(0.0);
                if amount > 0.0 {
                    let is_heal = field(config, fields::MODIFY_HEALTH_TYPE).as_u64() == Some(0);
                    let delta = if is_heal { amount } else { -amount };
                    let mut any_accepted = false;
                    for entity in &entities {
                        any_accepted |= self
                            .world
                            .combat_mut()
                            .is_some_and(|__w| __w.queue_health_change(site, *entity, delta));
                    }
                    if any_accepted {
                        self.post(key.instance, Event::Finish(key.raw))?;
                        return Ok(());
                    }
                } else {
                    self.post(key.instance, Event::Finish(key.raw))?;
                    return Ok(());
                }
            } else if matches!(target, Value::Array(_) | Value::Entity(0)) {
                return Ok(());
            }
        }
        let Value::Entity(target) = target else {
            self.report(site, Issue::UnsupportedField("NPC damage target"));
            return Ok(());
        };
        if node.pos != 38
            || target == site.entity
            || !script_expr::valid_entity(target)
            || field(config, fields::MODIFY_HEALTH_TYPE).as_u64() != Some(1)
            || !field(&node.fields, fields::SHAPE_FIELD_95F1FB0B).is_null()
        {
            self.report(site, Issue::UnsupportedField("NPC health service"));
            return Ok(());
        }
        for name in ["m_instigator", fields::SHAPE_FIELD_724CBA57] {
            if self.creation_scalar(key.instance, node, field(config, name), Value::Null)?
                != Some(Value::Entity(site.entity))
            {
                self.report(site, Issue::UnsupportedField("NPC damage source"));
                return Ok(());
            }
        }
        let Some(amount) = self
            .creation_scalar(key.instance, node, field(config, "m_amount"), Value::Null)?
            .and_then(pool_number)
            .filter(|amount| (0.0..=f64::from(f32::MAX)).contains(amount))
        else {
            self.report(site, Issue::UnsupportedField("NPC damage amount"));
            return Ok(());
        };
        let amount = f64::from(amount as f32);
        if self
            .world
            .combat_mut()
            .is_some_and(|__w| __w.explosion_damage(site, target, amount))
        {
            self.post(key.instance, Event::Finish(key.raw))?;
        } else {
            self.report(
                site,
                Issue::UnsupportedField("NPC explosion damage service"),
            );
        }
        Ok(())
    }

    pub(in crate::script_init) fn apply_npc_self_damage(
        &mut self,
        site: Site,
        amount: f64,
    ) -> Result<(), InitFault> {
        if !self
            .world
            .combat_mut()
            .is_some_and(|__w| __w.self_damage(site, amount))
        {
            self.report(site, Issue::UnsupportedField("NPC self damage service"));
        }
        self.publish_health_totals(site)
    }

    pub(in crate::script_init) fn update_named_shield_decay(
        &mut self,
        key: StateKey,
        node: &Node,
        elapsed_ms: u64,
    ) -> Result<bool, InitFault> {
        let site = self.site(key.instance, node);
        if self.machine.owner_dead {
            self.post(key.instance, Event::Finish(key.raw))?;
            return Ok(false);
        }
        let identifier =
            script_expr::named_shield_identifier(field(&node.fields, fields::EXPR_FIELD_7BE02F89))
                .expect("validated named shield identifier");
        let effect = field(&node.fields, "m_modifyHealth");
        let Some(rate) = self
            .creation_scalar(key.instance, node, field(effect, "m_amount"), Value::Null)?
            .and_then(pool_number)
            .filter(|rate| *rate > 0.0 && *rate <= f64::from(f32::MAX))
        else {
            self.report(site, Issue::UnsupportedField("named shield decay rate"));
            return Ok(false);
        };
        let amount = rate * (elapsed_ms as f64 / 1_000.0);
        let Some(remaining) = self
            .world
            .combat_mut()
            .and_then(|__w| __w.drain_temporary_shield(site, identifier, amount))
        else {
            self.report(site, Issue::UnsupportedField("named shield decay service"));
            return Ok(false);
        };
        if elapsed_ms != 0 {
            self.publish_health_totals(site)?;
        }
        if remaining <= 0.0 {
            self.post(key.instance, Event::Finish(key.raw))?;
            return Ok(false);
        }
        Ok(true)
    }

    pub(in crate::script_init) fn begin_shield_recharge(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        if !script_expr::valid_entity(site.entity)
            || !self
                .world
                .combat_mut()
                .is_some_and(|__w| __w.recharge_shields(site, 0.0))
        {
            self.report(site, Issue::UnsupportedField("shield recharge service"));
            return Ok(());
        }
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    pub(in crate::script_init) fn tick_shield_recharge(
        &mut self,
        key: StateKey,
        elapsed_ms: u64,
    ) -> Result<(), InitFault> {
        if self.machine.owner_dead || elapsed_ms == 0 {
            return Ok(());
        }
        let node = self
            .graph(key.instance)
            .state(usize::from(key.raw))
            .expect("shield recharge");
        let site = self.site(key.instance, node);
        let config = field(&node.fields, "m_modifyHealth");
        let rate = self
            .creation_scalar(key.instance, node, field(config, "m_amount"), Value::Null)?
            .and_then(pool_number)
            .filter(|rate| (0.0..=f64::from(f32::MAX)).contains(rate));
        let Some(rate) = rate else {
            self.report(site, Issue::UnsupportedField("shield recharge rate"));
            return Ok(());
        };
        if !self
            .world
            .combat_mut()
            .is_some_and(|__w| __w.recharge_shields(site, rate * elapsed_ms as f64 / 1000.0))
        {
            self.report(site, Issue::UnsupportedField("shield recharge service"));
        }
        self.publish_health_totals(site)
    }

    pub(in crate::script_init) fn refresh_ground_ray(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let fields = &node.fields;
        let segment = &fields[fields::GRAPH_FIELD_F5732403];
        let origin = self.evaluate_at(site, &fields[fields::GRAPH_FIELD_3BC31C57], None);
        let direction = self.evaluate_at(site, &segment["m_direction"], None);
        let length = self
            .evaluate_at(site, &segment[fields::EFFECT_FIELD_6A79BD98], None)
            .and_then(pool_number);
        let (Some(Value::Vector(origin)), Some(Value::Vector(direction)), Some(length)) =
            (origin, direction, length)
        else {
            self.report(site, Issue::UnsupportedField("ground ray geometry"));
            return Ok(());
        };
        if !length.is_finite() || length <= 0.0 || direction != [0.0, -1.0, 0.0] {
            self.report(site, Issue::UnsupportedField("ground ray segment"));
            return Ok(());
        }
        let Some(hit) = ({
            let __arg1 = self.machine.frame;
            self.world
                .spatial()
                .and_then(|__w| __w.ability_ground_ray(site, __arg1, origin, direction, length))
        }) else {
            self.report(site, Issue::UnsupportedField("ground ray collision scene"));
            return Ok(());
        };
        let output = |field: &str| {
            let variable = script_expr::lvalue(&fields["m_target"][field])
                .ok()
                .flatten()
                .expect("ground ray output");
            source_key(key.instance, variable)
        };
        if let Some(contact) = hit.as_ref() {
            self.write(
                output(fields::GRAPH_FIELD_5ED803CF),
                Value::Vector(contact.point),
            )?;
        }
        self.write(
            output(fields::GRAPH_FIELD_7BA44A69),
            Value::Bool(hit.is_some()),
        )?;
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    pub(in crate::script_init) fn refresh_summoner_beam_ray(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let segment = field(&node.fields, fields::GRAPH_FIELD_F5732403);
        let offset = self
            .evaluate(
                key.instance,
                node,
                field(&node.fields, fields::GRAPH_FIELD_3BC31C57),
                None,
            )
            .and_then(|v| match v {
                Value::Vector(pos) if pos.iter().all(|a| a.is_finite()) => Some(pos),
                _ => None,
            });
        let reference = if field(&node.fields, fields::EFFECT_FIELD_56B8547E).is_null() {
            None
        } else {
            match self.evaluate(
                key.instance,
                node,
                field(&node.fields, fields::EFFECT_FIELD_56B8547E),
                None,
            ) {
                Some(Value::Entity(entity)) if script_expr::valid_entity(entity) => Some(entity),
                _ => None,
            }
        };
        let origin = match (reference, offset) {
            (Some(entity), Some(offset)) => self
                .world
                .spatial_mut()
                .and_then(|__w| __w.body_bone_point(entity, 0, offset))
                .or_else(|| {
                    let forward = self
                        .world
                        .movement()
                        .and_then(|__m| __m.authored_forward(entity));
                    let position = self
                        .world
                        .movement()
                        .and_then(|__m| __m.known_position(entity));
                    script_expr::body_space_point(position?, forward, offset)
                }),
            (Some(entity), None) => self
                .world
                .spatial()
                .and_then(|__w| __w.body_eye_position(entity))
                .or_else(|| self.world.position(entity)),
            (None, offset) => offset,
        };
        let (direction, length) = if segment.get("$").and_then(Json::as_str)
            == Some(classes::EFFECT_CLASS_E5D454BA)
        {
            let end_pos = match self.evaluate(
                key.instance,
                node,
                field(segment, fields::EXPR_FIELD_BD631144),
                None,
            ) {
                Some(Value::Vector(pos)) if pos.iter().all(|a| a.is_finite()) => Some(pos),
                _ => match self.evaluate(key.instance, node, field(segment, "m_entity"), None) {
                    Some(Value::Entity(entity)) if script_expr::valid_entity(entity) => {
                        self.world.position(entity)
                    }
                    _ => None,
                },
            };
            match (origin.or_else(|| self.world.position(site.entity)), end_pos) {
                (Some(start), Some(end)) => {
                    let delta = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
                    let dist = delta[0].hypot(delta[1]).hypot(delta[2]);
                    if dist.is_finite() && dist > 1e-6 {
                        (Some(delta.map(|a| a / dist)), Some(dist))
                    } else {
                        (None, None)
                    }
                }
                _ => (None, None),
            }
        } else {
            let direction = self
                .evaluate(key.instance, node, field(segment, "m_direction"), None)
                .and_then(|v| match v {
                    Value::Vector(dir) if dir.iter().all(|a| a.is_finite()) => Some(dir),
                    _ => None,
                });
            let length = self
                .evaluate(
                    key.instance,
                    node,
                    field(segment, fields::EFFECT_FIELD_6A79BD98),
                    None,
                )
                .and_then(pool_number)
                .filter(|len| len.is_finite() && *len > 0.0);
            (direction, length)
        };
        let radius = self
            .evaluate(
                key.instance,
                node,
                field(&node.fields, fields::ENTITY_FILTER_SOURCE),
                None,
            )
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(0.0);
        let filter = match field(&node.fields, "m_filter") {
            f if !f.is_null() => f,
            _ => field(&node.fields, fields::GRAPH_FIELD_3D667CE3),
        };
        let generic = self.world.combat().and_then(|__w| {
            __w.generic_beam_contact(site, origin, direction, length, radius, filter)
        });
        let (entity, hit, point, normal, distance) = if let Some(contact) = generic {
            (
                contact.entity,
                contact.hit,
                contact.point,
                contact.normal,
                contact.distance,
            )
        } else if let Some(contact) = self
            .world
            .combat()
            .and_then(|__w| __w.summoner_beam_contact(site))
        {
            (contact.entity, contact.hit, None, None, None)
        } else {
            self.report(site, Issue::UnsupportedField("Summoner beam ray service"));
            return Ok(());
        };
        let outputs = field(&node.fields, "m_target");
        for (name, value) in [
            (
                fields::EFFECT_FIELD_692DFF72,
                entity.map_or(Value::Null, Value::Entity),
            ),
            (fields::EFFECT_FIELD_750377AA, Value::Bool(hit)),
            (fields::GRAPH_FIELD_7BA44A69, Value::Bool(hit)),
            (fields::EFFECT_FIELD_0CBF2A15, Value::Bool(hit)),
        ] {
            if let Some(output) = script_expr::lvalue(field(outputs, name))
                .map_err(|_| InitFault::InvalidRoot(key.instance))?
            {
                self.write(source_key(key.instance, output), value)?;
            }
        }
        for (name, vector) in [
            (fields::GRAPH_FIELD_5ED803CF, point),
            (fields::EFFECT_FIELD_F2F8606D, point),
            (fields::EFFECT_FIELD_A7C2505B, normal),
        ] {
            if let Some(vector) = vector {
                if let Some(output) = script_expr::lvalue(field(outputs, name))
                    .map_err(|_| InitFault::InvalidRoot(key.instance))?
                {
                    self.write(source_key(key.instance, output), Value::Vector(vector))?;
                }
            }
        }
        if let Some(distance) = distance {
            if let Some(output) = script_expr::lvalue(field(outputs, fields::EFFECT_FIELD_98DC2D67))
                .map_err(|_| InitFault::InvalidRoot(key.instance))?
            {
                self.write(source_key(key.instance, output), Value::Float(distance))?;
            }
        }
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    pub(in crate::script_init) fn apply_generic_modify_health(
        &mut self,
        key: StateKey,
        node: &Node,
        elapsed_ms: Option<u64>,
    ) -> Result<(), InitFault> {
        let targets = self.evaluate_modify_health_targets(key, node);
        if targets.is_empty() {
            return Ok(());
        }
        self.apply_generic_modify_health_to_targets(key, node, elapsed_ms, &targets)
    }

    /// Retail `m_DD792FF0 == 1` (`STUStatescriptStateModifyHealth` on-target-enter mode,
    /// e.g. Wrecking Ball Fireball `0x1203:63`): fire once for each entity entering the
    /// tracked target set, and allow a fresh hit only after that entity leaves and re-enters.
    pub(in crate::script_init) fn apply_generic_modify_health_on_enter(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<bool, InitFault> {
        let current = self.evaluate_modify_health_targets(key, node);
        let previous = self
            .state(key)
            .map(|state| state.tracked_targets.as_slice())
            .unwrap_or(&[]);
        let newly_entered: Vec<u32> = current
            .iter()
            .copied()
            .filter(|entity| !previous.contains(entity))
            .collect();
        if let Some(state) = self.state_mut(key) {
            state.tracked_targets = current;
        }
        if newly_entered.is_empty() {
            return Ok(false);
        }
        self.apply_generic_modify_health_to_targets(key, node, None, &newly_entered)?;
        Ok(true)
    }

    pub(in crate::script_init) fn evaluate_modify_health_targets(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Vec<u32> {
        let id = key.instance;
        let site = self.site(id, node);
        let target_field = field(&node.fields, fields::PROXIMITY_PARAM_C);
        let target_value = if target_field.is_null() {
            Value::Entity(site.entity)
        } else {
            match self.evaluate(id, node, target_field, None) {
                Some(value) => value,
                None => return Vec::new(),
            }
        };
        let items = match target_value {
            Value::Array(items) => items,
            Value::Null => Vec::new(),
            other => vec![other],
        };
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            if let Value::Entity(target) = item {
                if script_expr::valid_entity(target) && !out.contains(&target) {
                    out.push(target);
                }
            }
        }
        out
    }

    pub(in crate::script_init) fn apply_generic_modify_health_to_targets(
        &mut self,
        key: StateKey,
        node: &Node,
        elapsed_ms: Option<u64>,
        targets: &[u32],
    ) -> Result<(), InitFault> {
        if self.machine.owner_dead || elapsed_ms == Some(0) || targets.is_empty() {
            return Ok(());
        }
        let id = key.instance;
        let site = self.site(id, node);
        let effect = field(&node.fields, "m_modifyHealth");
        let target_lvalue = script_expr::lvalue(field(&node.fields, fields::PROXIMITY_PARAM_C))
            .ok()
            .flatten()
            .map(|var| source_key(id, var));
        let direct_knockback = if elapsed_ms.is_none() {
            match self.evaluate(id, node, field(effect, fields::EFFECT_FIELD_1376B4DF), None) {
                Some(Value::Vector(v))
                    if v.iter().all(|c| c.is_finite()) && {
                        let mag = v[0].hypot(v[1]).hypot(v[2]);
                        mag > 1e-4 && mag <= 45.0
                    } =>
                {
                    Some(v)
                }
                _ => None,
            }
        } else {
            None
        };
        let knockback = if elapsed_ms.is_none() && direct_knockback.is_none() {
            crate::script_init::Knockback::from_authored(effect, &mut |cfg| {
                self.evaluate(id, node, cfg, None).ok_or_else(|| {
                    script_expr::EvalError::UnsupportedConfig("modify health knockback".into())
                })
            })
        } else {
            None
        };
        let damage = field(effect, fields::MODIFY_HEALTH_TYPE).as_u64() == Some(1);
        let kb_origin = if knockback.is_some() {
            let origin_field = field(effect, fields::VM_FIELD_C0139FA6);
            if origin_field.is_null() {
                self.world.position(site.entity)
            } else {
                match self.evaluate(id, node, origin_field, None) {
                    Some(Value::Vector(pos)) if pos.iter().all(|a| a.is_finite()) => Some(pos),
                    Some(Value::Entity(entity)) if script_expr::valid_entity(entity) => {
                        self.world.position(entity)
                    }
                    _ => self.world.position(site.entity),
                }
            }
        } else {
            None
        };
        let loadout = {
            let l = field(effect, "m_loadout");
            asset_guid(field(l, "m_loadout")).or_else(|| match self.evaluate(id, node, l, None) {
                Some(Value::Asset(g)) if g != 0 => Some(g),
                _ => None,
            })
        };
        let instigator = match self.evaluate(id, node, field(effect, "m_instigator"), None) {
            Some(Value::Entity(entity)) if script_expr::valid_entity(entity) => Some(entity),
            _ => match self
                .machine
                .value(VarKey::Instance(key.instance, SCRIPT_SOURCE), None)
            {
                Value::Entity(entity) if script_expr::valid_entity(entity) => Some(entity),
                _ => None,
            },
        };
        for &target in targets {
            if let Some(tk) = target_lvalue {
                self.machine
                    .links
                    .entry(tk)
                    .or_default()
                    .push(VariableLink {
                        state: key,
                        priority: crate::script_expr::StackPriority {
                            level: i8::MAX,
                            above_equals: true,
                        },
                        output: LinkValue::Fixed(Value::Entity(target)),
                        stack: false,
                    });
            }
            let mut amount = self
                .evaluate(id, node, field(effect, "m_amount"), None)
                .as_ref()
                .and_then(script_expr::first_scalar)
                .cloned()
                .and_then(pool_number)
                .filter(|amount| amount.is_finite() && *amount > 0.0)
                .unwrap_or(0.0);
            if let Some(ms) = elapsed_ms {
                let Some(period) = self.modify_health_period(id, node) else {
                    self.report(site, Issue::UnsupportedField("modify health period"));
                    return Ok(());
                };
                amount = f64::from((amount / period * (ms as f64 / 1000.0)) as f32);
                if !amount.is_finite() || amount <= 0.0 {
                    amount = 0.0;
                }
            }
            let delta = if amount > 0.0 {
                if damage { -amount } else { amount }
            } else {
                0.0
            };
            let mut hit_tags = crate::script_init::HitTags::EMPTY;
            for row in array_field(effect, fields::MODIFY_HEALTH_DAMAGE_TAGS) {
                let tag_cfg = field(row, fields::DAMAGE_TAG_ASSET);
                if let Some(guid) =
                    asset_guid(field(tag_cfg, "m_identifier")).or_else(|| {
                        match self.evaluate(id, node, tag_cfg, None) {
                            Some(Value::Asset(g)) if g != 0 => Some(g),
                            _ => None,
                        }
                    })
                {
                    if !hit_tags.push(guid) {
                        self.report(site, Issue::UnsupportedField("hit tag capacity"));
                    }
                }
            }
            if let Some(tk) = target_lvalue {
                if let Some(list) = self.machine.links.get_mut(&tk) {
                    list.pop();
                    if list.is_empty() {
                        self.machine.links.remove(&tk);
                    }
                }
            }
            let impulse = direct_knockback.or_else(|| {
                let kb = knockback.as_ref()?;
                let origin = kb_origin?;
                let target_pos = self.world.position(target)?;
                let target_scale = self
                    .world
                    .combat()
                    .map_or(0.0, |__w| __w.entity_knockback_scale(site, target))
                    as f32;
                let [dx, dy, dz] = std::array::from_fn(|axis| target_pos[axis] - origin[axis]);
                let distance = dx.hypot(dy).hypot(dz);
                if dx == 0.0 && dz == 0.0 {
                    let forward = self
                        .world
                        .movement()
                        .and_then(|__w| __w.forward(site.entity))
                        .unwrap_or([0.0; 3]);
                    kb.radial_delta([forward[0], forward[2]], distance, true, target_scale)
                } else {
                    kb.radial_delta([dx, dz], distance, true, target_scale)
                }
            });
            if delta != 0.0 || impulse.is_some() {
                if let Some(combat) = self.world.combat_mut() {
                    let _applied = combat.queue_modify_health_with_instigator(
                        site, instigator, target, delta, impulse, loadout, hit_tags,
                    );
                } else {
                    self.report(site, Issue::UnsupportedField("modify health service"));
                }
            }
        }
        Ok(())
    }

    pub(in crate::script_init) fn refresh_generic_tracked_targets(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        if self.machine.owner_dead {
            return self.publish_tracked_targets(key, node, Vec::new());
        }
        if let Some((tag, limit)) = node.tagged_placement_radius() {
            self.register_tick(key, self.machine.now_ms);
            let radius = self
                .evaluate(id, node, field(&node.fields, "m_radius"), None)
                .and_then(pool_number)
                .filter(|radius| radius.is_finite() && *radius >= 0.0);
            let center = self
                .world
                .position(site.entity)
                .filter(|center| center.iter().all(|coordinate| coordinate.is_finite()));
            let Some((center, radius)) = center.zip(radius) else {
                self.report(
                    site,
                    Issue::UnsupportedField("placed target search geometry"),
                );
                return Ok(());
            };
            let Some(mut targets) = self
                .world
                .spatial()
                .and_then(|__w| __w.tagged_placement_targets(site, tag, center, radius))
            else {
                self.report(site, Issue::UnsupportedField("tagged placement search"));
                return Ok(());
            };
            targets.truncate(limit);
            return self.publish_tracked_targets(key, node, targets);
        }
        if node.tracks_placed_actor_radius() && {
            let __arg1 = self.machine.now_ms;
            self.world
                .spatial()
                .and_then(|__w| __w.placed_radius_sample(site, __arg1))
        } == Some(false)
        {
            // A timer may run between room frames. Keep the last measured list
            // until the host has a sample for this simulation time.
            self.register_tick(key, self.machine.now_ms);
            return Ok(());
        }
        if let Some(profile) = node.radius_sight_profile().filter(|_| {
            self.world
                .spatial()
                .is_some_and(|__w| __w.has_profiled_radius_targets(site))
        }) {
            self.register_tick(key, self.machine.now_ms);
            let center = self.evaluate(
                id,
                node,
                field(&node.fields, fields::GRAPH_FIELD_D59188D5),
                None,
            );
            let radius = self
                .evaluate(id, node, field(&node.fields, "m_radius"), None)
                .and_then(pool_number)
                .filter(|radius| radius.is_finite() && *radius >= 0.0);
            let (Some(Value::Vector(center)), Some(radius)) = (center, radius) else {
                return Ok(());
            };
            if center.iter().any(|coordinate| !coordinate.is_finite()) {
                return Ok(());
            }
            let Some(candidates) = ({
                let __arg1 = self.machine.now_ms;
                self.world.spatial_mut().and_then(|__w| {
                    __w.profiled_radius_targets(site, __arg1, center, radius, profile)
                })
            }) else {
                return Ok(());
            };
            return self.filter_tracked_samples(
                key,
                node,
                candidates,
                field(&node.fields, "m_filter"),
            );
        }
        let origin_field = field(&node.fields, fields::GRAPH_FIELD_8DCA77B6);
        let offset_field = field(&node.fields, fields::ENEMY_RANGE_OVERRIDE);
        // Without a reference entity, the supplied center is already in world
        // coordinates. An expression may itself add a displacement to a body.
        let origin = if origin_field.is_null() {
            if offset_field.is_null() {
                site.entity
            } else {
                0
            }
        } else {
            match self.evaluate(id, node, origin_field, None) {
                Some(Value::Entity(entity)) if script_expr::valid_entity(entity) => entity,
                _ => return self.publish_tracked_targets(key, node, Vec::new()),
            }
        };
        let offset = if offset_field.is_null() {
            [0.0; 3]
        } else {
            match self.evaluate(id, node, offset_field, None) {
                Some(Value::Vector(v)) if v.iter().all(|a| a.is_finite()) => v,
                Some(Value::Entity(body)) if origin == 0 && script_expr::valid_entity(body) => {
                    let Some(pos) = self.world.position(body) else {
                        return self.publish_tracked_targets(key, node, Vec::new());
                    };
                    pos
                }
                _ => return self.publish_tracked_targets(key, node, Vec::new()),
            }
        };
        let radius = self
            .evaluate(id, node, field(&node.fields, "m_radius"), None)
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(0.0);
        if radius <= 0.0 {
            return self.publish_tracked_targets(key, node, Vec::new());
        }
        let local_space =
            origin != 0 && field(&node.fields, fields::GRAPH_FIELD_0297060F).as_u64() == Some(1);
        let end_field = field(&node.fields, fields::GRAPH_FIELD_B3A77CD0);
        let end_offset = if end_field.is_null() {
            None
        } else {
            match self.evaluate(id, node, end_field, None) {
                Some(Value::Vector(v)) if v.iter().all(|a| a.is_finite()) => Some(v),
                _ => None,
            }
        };
        let cylinder_radius = self
            .evaluate(
                id,
                node,
                field(&node.fields, fields::GRAPH_FIELD_16BDE607),
                None,
            )
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(0.0);
        let filter = match field(&node.fields, "m_filter") {
            f if !f.is_null() => f,
            _ => field(&node.fields, fields::GRAPH_FIELD_3D667CE3),
        };
        let visible = field(&node.fields, fields::GRAPH_FIELD_32AFE9AA).as_u64() == Some(1)
            && (field(&node.fields, fields::GRAPH_FIELD_08285CD6).as_u64() != Some(0)
                || !field(&node.fields, fields::GRAPH_FIELD_3D667CE3).is_null());
        let sight_origin_field = field(&node.fields, fields::GRAPH_FIELD_D59188D5);
        let sight_origin = if !visible || sight_origin_field.is_null() {
            None
        } else {
            match self.evaluate(id, node, sight_origin_field, None) {
                Some(Value::Vector(v)) if v.iter().all(|a| a.is_finite()) => Some(v),
                _ => return self.publish_tracked_targets(key, node, Vec::new()),
            }
        };
        let angle_field = field(&node.fields, fields::GRAPH_FIELD_A30B383E);
        let angle = if angle_field.is_null() {
            None
        } else {
            let Some(angle) = self
                .evaluate(id, node, angle_field, None)
                .and_then(pool_number)
                .filter(|a| (0.0..=360.0).contains(a))
            else {
                self.report(site, Issue::UnsupportedField("cone target angle"));
                return self.publish_tracked_targets(key, node, Vec::new());
            };
            Some(angle)
        };
        let yaw_deg = self
            .evaluate(
                id,
                node,
                field(&node.fields, fields::GRAPH_FIELD_D45E22FA),
                None,
            )
            .and_then(pool_number)
            .filter(|v| v.is_finite());
        let pitch_deg = self
            .evaluate(
                id,
                node,
                field(&node.fields, fields::GRAPH_FIELD_E46A19A3),
                None,
            )
            .and_then(pool_number)
            .filter(|v| v.is_finite());
        let use_cone = cylinder_radius > 0.0
            || yaw_deg.is_some()
            || pitch_deg.is_some()
            || angle.is_some_and(|a| a < 360.0);
        let candidates = if use_cone {
            let angle = angle.unwrap_or(0.0);
            let cone_offset = if local_space && offset != [0.0; 3] {
                if let Some(fwd) = self.world.movement().and_then(|w| w.forward(origin)) {
                    let hlen = fwd[0].hypot(fwd[2]);
                    if hlen > 1e-6 {
                        let (fx, fz) = (fwd[0] / hlen, fwd[2] / hlen);
                        [
                            offset[0] * fz + offset[2] * fx,
                            offset[1],
                            -offset[0] * fx + offset[2] * fz,
                        ]
                    } else {
                        offset
                    }
                } else {
                    offset
                }
            } else {
                offset
            };
            let Some(candidates) = self.world.spatial().and_then(|__w| {
                __w.cone_targets_with_sight_origin(
                    site,
                    origin,
                    cone_offset,
                    radius,
                    angle,
                    cylinder_radius,
                    yaw_deg,
                    pitch_deg,
                    sight_origin,
                    visible,
                    filter,
                )
            }) else {
                return self.publish_tracked_targets(key, node, Vec::new());
            };
            candidates
        } else {
            let Some(candidates) = self.world.spatial_mut().and_then(|__w| {
                __w.swept_tracked_targets(
                    site,
                    origin,
                    offset,
                    end_offset,
                    local_space,
                    radius,
                    sight_origin,
                    visible,
                    filter,
                )
            }) else {
                return self.publish_tracked_targets(key, node, Vec::new());
            };
            candidates
        };
        self.filter_tracked_samples(key, node, candidates, filter)
    }

    fn filter_tracked_samples(
        &mut self,
        key: StateKey,
        node: &Node,
        candidates: Vec<crate::script_init::TrackedTarget>,
        filter: &Json,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        // The host supplies ranked spatial candidates. Apply the authored
        // count only after masks, relationship, tags and the target predicate.
        let limit_config = field(&node.fields, fields::GRAPH_FIELD_C39691D9);
        let limit = if limit_config.is_null() {
            usize::MAX
        } else {
            let Some(limit) = self
                .evaluate(id, node, limit_config, None)
                .and_then(|value| match value {
                    Value::Integer(n) => usize::try_from(n).ok(),
                    _ => None,
                })
            else {
                self.report(site, Issue::UnsupportedField("tracked target limit"));
                return self.publish_tracked_targets(key, node, Vec::new());
            };
            limit
        };
        let mut targets = Vec::with_capacity(candidates.len().min(limit));
        let condition = field(filter, "m_condition");
        let masks = script_expr::entity_masks(filter);
        let team_mode = filter[fields::ENTITY_FILTER_TAGS].as_u64().unwrap_or(0);
        let source_team = (team_mode == 1)
            .then(|| {
                self.world
                    .entities()
                    .and_then(|__w| __w.entity_team(site, site.entity))
            })
            .flatten()
            .filter(|team| *team >= 0);
        for sample in candidates
            .into_iter()
            .take(if limit == 0 { 0 } else { usize::MAX })
        {
            let candidate = sample.entity;
            self.spend("generic tracked target condition")?;
            if !script_expr::valid_entity(candidate) {
                continue;
            }
            // Reuse the native OR/AND/exclusion composition after spatial admission;
            // a relationship-any clause can admit a class-any miss.
            let relationships = [
                fields::ENTITY_FILTER_TAGS,
                fields::ENTITY_FILTER_RELATION,
                fields::ENTITY_FILTER_CATEGORY,
            ]
            .map(|field| filter[field].as_u64().unwrap_or(0));
            let flags = self
                .world
                .entities()
                .and_then(|__w| __w.entity_filter_flags(site, candidate));
            let hostile = (candidate == site.entity).then_some(false).or_else(|| {
                self.world
                    .entities()
                    .and_then(|__w| __w.entities_hostile(site, site.entity, candidate, false))
            });
            if let (true, Some(flags), Some(masks), Some(hostile)) = (
                relationships.iter().any(|&mask| mask != 0),
                flags,
                masks,
                hostile,
            ) {
                if relationships.iter().any(|&mask| mask & !7 != 0)
                    || !script_expr::matches_native_filter_masks(
                        flags,
                        masks,
                        relationships,
                        hostile,
                        candidate == site.entity,
                    )
                {
                    continue;
                }
            } else {
                if flags.is_some_and(|flags| {
                    !masks.is_some_and(|masks| script_expr::matches_entity_masks(masks, flags))
                }) {
                    continue;
                }
                let eligible = match team_mode {
                    1 => source_team.is_some_and(|team| {
                        self.world
                            .entities()
                            .and_then(|__w| __w.entity_team(site, candidate))
                            == Some(team)
                    }),
                    2 => {
                        self.world.entities().and_then(|__w| {
                            __w.entities_hostile(site, site.entity, candidate, false)
                        }) == Some(true)
                    }
                    _ => true,
                };
                if !eligible {
                    continue;
                }
            }
            match script_expr::excluded_tags_admit(
                field(filter, fields::ENTITY_FILTER_MAX_RANGE),
                |tag| {
                    self.world
                        .entities()
                        .and_then(|__w| __w.has_target_tag(site, candidate, tag))
                },
            ) {
                Ok(Some(true)) => (),
                Ok(Some(false)) => continue,
                Ok(None) => {
                    self.report(site, Issue::ObservationUnavailable);
                    continue;
                }
                Err(error) => {
                    self.report(site, Issue::Expression(error));
                    continue;
                }
            }
            let accepted = if condition.is_null() {
                true
            } else {
                let previous = self
                    .parameters
                    .replace(Arc::new(Variables::from([(8, Value::Entity(candidate))])));
                let value = self.evaluate(id, node, condition, None);
                self.parameters = previous;
                value.is_some_and(|v| truthy(&v))
            };
            if accepted {
                targets.push(sample);
                if targets.len() == limit {
                    break;
                }
            }
        }
        self.publish_tracked_samples(key, node, targets)
    }
}
