use super::*;
use crate::schema::{classes, fields};

/// Read the reference in GetGameRulesetValue(entity.member(identifier)).
/// The same bytecode outside a rule lookup still reads an ordinary entity variable.
pub(super) fn ruleset_member(operand: &Json) -> Option<(&Json, u32)> {
    if !is_expression(class(operand)) {
        return None;
    }
    let expression = Expression::read(operand).ok()?;
    let [load, source, identifier_op, key, member, end] = expression.code else {
        return None;
    };
    if (
        load.as_u64(),
        identifier_op.as_u64(),
        member.as_u64(),
        end.as_u64(),
    ) != (Some(14), Some(7), Some(15), Some(0))
    {
        return None;
    }
    let entity = expression.configs.get(usize::from(byte(source, 1).ok()?))?;
    let id = identifier(expression.dynamics.get(usize::from(byte(key, 3).ok()?))?).ok()?;
    Some((entity, id))
}

impl Evaluator {
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn config_value_fallback(
        &mut self,
        config: &Json,
        fields: &serde_json::Map<String, Json>,
        class: &str,
        value: &Json,
        nested: usize,
        context: &mut dyn Context,
        initial: Value,
    ) -> Result<Value, EvalError> {
        let result = match class {
            classes::EXPR_CLASS_783B4CF0 | classes::EXPR_CLASS_68883EAC => {
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                let shield_id = child(config, fields::EXPR_FIELD_7BE02F89);
                let empty_shield_id = shield_id.is_null()
                    || (self::class(shield_id) == Some("STUConfigVarIdentifier")
                        && native_fields(shield_id, &["m_identifier", "m_resourceKey"])
                        && child(shield_id, "m_identifier").is_null()
                        && child(shield_id, "m_resourceKey").is_null());
                if !native_fields(
                    config,
                    &[
                        "m_entity",
                        fields::EXPR_FIELD_7E8B666C,
                        fields::EXPR_FIELD_7BE02F89,
                    ],
                ) || !empty_shield_id
                {
                    return Err(unsupported());
                }
                let selector = child(config, fields::EXPR_FIELD_7E8B666C);
                let kind = if selector.is_null() {
                    PoolKind::Health
                } else {
                    if !native_shape(
                        selector,
                        classes::EXPR_CLASS_297E1A30,
                        Some(fields::EXPR_FIELD_7E8B666C),
                    ) {
                        return Err(unsupported());
                    }
                    match child(selector, fields::EXPR_FIELD_7E8B666C).as_i64() {
                        Some(0) => PoolKind::Health,
                        Some(1) => PoolKind::Armour,
                        Some(2) => PoolKind::Shields,
                        _ => return Err(unsupported()),
                    }
                };
                let target = child(config, "m_entity");
                let value = self.config(target, context, nested)?;
                let health = health_amount(
                    target,
                    &value,
                    Some(kind),
                    class == classes::EXPR_CLASS_68883EAC,
                    context,
                )
                .ok_or_else(unsupported)?;
                Value::Float(rounded(health))
            }
            classes::EXPR_CLASS_FDBB0B67 => {
                let target = child(config, "m_entity");
                let entity = match self.config(target, context, nested)? {
                    Value::Entity(entity) => entity,
                    Value::Null => 0,
                    _ => return Err(EvalError::UnsupportedConfig(class.into())),
                };
                if entity == 0 || entity & 0x1fff_ffff == 0x1fff_ffff {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                let scale = context
                    .body_scale(entity)
                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?;
                Value::Float(scale)
            }
            classes::EXPR_CLASS_88687E54 => {
                let origin = match self.scalar_config(
                    child(config, fields::EXPR_FIELD_A8D12F28),
                    context,
                    nested,
                    Value::Null,
                )? {
                    Value::Vector(pos) if pos.iter().all(|c| c.is_finite()) => Some(pos),
                    Value::Entity(e) if valid_entity(e) => context.authored_position(e),
                    _ => None,
                };
                let max_dist_cfg = child(config, fields::EXPR_FIELD_83C99CE5);
                let max_dist = if max_dist_cfg.is_null() {
                    None
                } else {
                    match self.scalar_config(max_dist_cfg, context, nested, Value::Null)? {
                        Value::Float(d) if d.is_finite() && d > 0.0 => Some(d),
                        Value::Integer(d) if d > 0 => Some(d as f64),
                        Value::Null => None,
                        _ => {
                            return Err(EvalError::MalformedConfig(
                                "invalid pit check ray distance",
                            ));
                        }
                    }
                };
                let over_pit = origin.zip(max_dist).is_some_and(|(pos, dist)| {
                    context
                        .spatial_ray_cast(pos, [0.0, -1.0, 0.0], dist)
                        .is_some_and(|hit| hit.is_none())
                });
                Value::Bool(over_pit)
            }
            classes::PRACTICE_PICKER_STATE if native_shape(config, class, None) => {
                context.native(config).unwrap_or_else(|| context.owner())
            }
            classes::EXPR_CLASS_108E49CC if native_shape(config, class, Some("m_entity")) => {
                let _entity = self.config(child(config, "m_entity"), context, nested)?;
                context.native(config).unwrap_or(Value::Bool(false))
            }
            classes::EXPR_CLASS_BD82DDBE if native_shape(config, class, None) => {
                context.native(config).unwrap_or(Value::Bool(false))
            }
            classes::EXPR_CLASS_295F1CDE if native_shape(config, class, None) => {
                self.charge()?;
                match context.optional_ruleset(0x254b) {
                    None | Some(Value::Null) => Value::Float(1.0),
                    Some(value @ (Value::Integer(_) | Value::Float(_)))
                        if rounded(to_float(&value)).is_finite() =>
                    {
                        Value::Float(rounded(to_float(&value)))
                    }
                    _ => {
                        return Err(EvalError::MalformedConfig(
                            "invalid barrier health multiplier",
                        ));
                    }
                }
            }
            classes::CONTROL_HUD_VAR_OPERAND => {
                if let Some((source, id)) = ruleset_member(value) {
                    let subject = self.config(source, context, nested)?;
                    if let Value::Entity(entity) = &subject {
                        if let Some(rule) = context.entity_ruleset(*entity, id) {
                            return Ok(rule);
                        }
                    }
                    let key = entity_member(&subject, &Value::Integer(i64::from(id)), context)?;
                    return Ok(u32::try_from(to_int(&key, 0))
                        .ok()
                        .map_or(Value::Null, |key| context.ruleset(key)));
                }
                let key = match dynamic(value)? {
                    Some(variable) => Some(variable.id),
                    None => u32::try_from(to_int(&self.config(value, context, nested)?, 0)).ok(),
                };
                key.map_or(Value::Null, |key| context.ruleset(key))
            }
            classes::EXPR_CLASS_91EFD5B1 => {
                let value = self.config(value, context, nested)?;
                if value == Value::Null {
                    self.config(child(config, "m_default"), context, nested)?
                } else {
                    value
                }
            }
            classes::EXPR_CLASS_3ACE35FB => {
                let Some(variable) = dynamic(child(config, fields::EXPR_FIELD_E50CF556))? else {
                    return Ok(Value::Bool(false));
                };
                let priority = stack_priority(child(config, fields::EXPR_FIELD_012B7AF7))?;
                let top = context
                    .would_stack_to_top(variable, priority)
                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?;
                Value::Bool(top)
            }
            classes::EXPR_CLASS_45EDF12D if child(config, "m_key").is_null() => {
                let container = self.config(
                    child(config, fields::CART_TRACKING_PARAM_B),
                    context,
                    nested,
                )?;
                let value = self.config(value, context, nested)?;
                Value::Bool(contains(&container, &value))
            }
            classes::EXPR_CLASS_7197C080 => {
                let base = to_float(&self.config(
                    child(config, fields::EXPR_FIELD_01AFADB6),
                    context,
                    nested,
                )?);
                let least = to_float(&self.config(
                    child(config, fields::EXPR_FIELD_EA70ACC2),
                    context,
                    nested,
                )?);
                let scalar = child(config, fields::EXPR_FIELD_69A20070);
                let scalar = if scalar.is_null() {
                    1.0
                } else {
                    to_float(&self.config(scalar, context, nested)?)
                };
                let product = rounded(base * scalar);
                Value::Float(if product > least { product } else { least })
            }
            classes::CONTROL_HUD_BRANCH_STATE => {
                let _pos = self.config(child(config, "m_position"), context, nested)?;
                let _rad = self.config(child(config, "m_radius"), context, nested)?;
                context.native(config).unwrap_or(Value::Null)
            }
            classes::NATIVE_ANCHOR_QUERY | classes::ENTITY_TAG_METADATA
                if native_shape(config, class, None) =>
            {
                match context.native(config) {
                    Some(value) => value,
                    None if !context.strict() => {
                        context.note_tolerated_config(class);
                        Value::Null
                    }
                    None => return Err(EvalError::UnsupportedConfig(class.into())),
                }
            }
            _ => {
                if let Some(field) = resource_field(class) {
                    return Ok(Value::Asset(resource(child(config, field)).unwrap_or(0)));
                }
                if fields.contains_key("m_resourceKey") {
                    if let Some(guid) = fields
                        .iter()
                        .filter(|(key, _)| key.as_str() != "m_resourceKey")
                        .filter_map(|(_, value)| resource(value))
                        .find(|&guid| guid != 0)
                    {
                        return Ok(Value::Asset(guid));
                    }
                }
                if let Some(value) = context.native(config) {
                    return Ok(value);
                }
                if matches!(
                    class,
                    classes::EXPR_CLASS_4FC9D3E1
                        | classes::EXPR_CLASS_7DCA538E
                        | classes::NATIVE_NPC_TARGET
                ) && context.native_uses_initial(config)
                {
                    return Ok(initial);
                }
                match class {
                    classes::EXPR_CLASS_CC623180 => Value::Bool(true),
                    classes::EXPR_CLASS_98E9109B => Value::Bool(false),
                    classes::EXPR_CLASS_F9F1DB8A => Value::Bool(false),
                    classes::EXPR_CLASS_5E75FF05 => Value::Integer(0),
                    classes::EXPR_CLASS_C76C63AF => Value::Float(0.0),
                    _ => return Err(EvalError::UnsupportedConfig(class.into())),
                }
            }
        };
        Ok(result)
    }
}
