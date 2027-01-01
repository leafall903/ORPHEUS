use std::sync::OnceLock;

use super::*;
use crate::schema::{classes, fields};

#[derive(serde::Deserialize)]
struct WheelSlots {
    emote: [String; 4],
    voice: [String; 4],
    spray: [String; 4],
}

pub(super) fn wheel_slot(class: &str, action: Value) -> Option<i64> {
    static SLOTS: OnceLock<Option<WheelSlots>> = OnceLock::new();
    let slots = SLOTS
        .get_or_init(|| serde_json::from_str(include_str!("../wheel_slots.json")).ok())
        .as_ref()?;
    let actions = match class {
        classes::EXPR_CLASS_3E7F59D8 => &slots.emote,
        classes::EXPR_CLASS_955C40AE => &slots.voice,
        classes::EXPR_CLASS_2E708EC1 => &slots.spray,
        _ => return None,
    };
    let action = match &action {
        Value::Asset(action) => *action,
        Value::Array(items) => match items.as_slice() {
            [Value::Asset(action)] => *action,
            _ => return Some(-1),
        },
        _ => return Some(-1),
    };
    Some(
        actions
            .iter()
            .position(|guid| orpheus_runtime::format::parse_guid(guid) == Some(action))
            .map_or(-1, |slot| slot as i64),
    )
}

impl Evaluator {
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn config_value_direction_queries(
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
            classes::EXPR_CLASS_71A87E92 if native_shape(config, class, Some("m_entity")) => {
                if let Some(value) = context.native(config) {
                    return Ok(value);
                }
                let value = self.config(child(config, "m_entity"), context, nested)?;
                match first_scalar(&value) {
                    None | Some(Value::Entity(0) | Value::Null) => initial,
                    Some(Value::Entity(entity)) => Value::Vector(
                        context
                            .known_position(*entity)
                            .or_else(|| context.authored_position(*entity))
                            .filter(|point| point.iter().all(|axis| axis.is_finite()))
                            .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                    ),
                    Some(Value::Vector(point)) if point.iter().all(|axis| axis.is_finite()) => {
                        if *point == [0.0; 3] {
                            initial
                        } else {
                            Value::Vector(*point)
                        }
                    }
                    _ => return Err(EvalError::UnsupportedConfig(class.into())),
                }
            }
            classes::NATIVE_ENTITY_DISTANCE if native_shape(config, class, Some("m_entity")) => {
                let entity = self.config(child(config, "m_entity"), context, nested)?;
                let Some(Value::Entity(entity)) = first_scalar(&entity) else {
                    return Ok(Value::Null);
                };
                let [x, _, z] = context
                    .forward(*entity)
                    .ok_or(EvalError::UnavailableEntityDirection(*entity))?;
                let planar = x.hypot(z);
                if !planar.is_finite() || planar == 0.0 {
                    return Err(EvalError::UnavailableEntityDirection(*entity));
                }
                Value::Vector([rounded(z / planar), 0.0, rounded(-x / planar)])
            }
            classes::NATIVE_ENTITY_POSITION
            | classes::EXPR_CLASS_C8C4C20D
            | classes::EXPR_CLASS_40AC5AE4
                if native_shape(config, class, Some("m_entity")) =>
            {
                if let Some(value) = context.native(config) {
                    return Ok(value);
                }
                let value = self.config(child(config, "m_entity"), context, nested)?;
                let Some(Value::Entity(entity)) = first_scalar(&value) else {
                    return Ok(Value::Null);
                };
                if class == classes::EXPR_CLASS_40AC5AE4 {
                    let pitch = context
                        .pitch(*entity)
                        .filter(|degrees| degrees.is_finite())
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?;
                    return Ok(Value::Float(rounded(pitch)));
                }
                let forward = context
                    .forward(*entity)
                    .filter(|point| point.iter().all(|axis| axis.is_finite()))
                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?;
                if class == classes::NATIVE_ENTITY_POSITION {
                    Value::Vector(forward)
                } else {
                    let [x, _, z] = forward;
                    Value::Float(if x == 0.0 && z <= 0.0 {
                        0.0
                    } else {
                        rounded(rounded(x.atan2(z)) * rounded(180.0 / std::f64::consts::PI))
                    })
                }
            }
            classes::EXPR_CLASS_B113D362
                if native_fields(
                    config,
                    &[fields::EXPR_FIELD_7C831A8D, fields::EXPR_FIELD_C0EDD7EC],
                ) =>
            {
                let radians = |value: &Value| {
                    rounded(to_float(value) * rounded(std::f64::consts::PI / 180.0))
                };
                let yaw = radians(&self.config(
                    child(config, fields::EXPR_FIELD_7C831A8D),
                    context,
                    nested,
                )?);
                let pitch = radians(&self.config(
                    child(config, fields::EXPR_FIELD_C0EDD7EC),
                    context,
                    nested,
                )?);
                let (sin_yaw, cos_yaw) = yaw.sin_cos();
                let (sin_pitch, cos_pitch) = pitch.sin_cos();
                Value::Vector([
                    rounded(rounded(sin_yaw) * rounded(cos_pitch)),
                    -rounded(sin_pitch),
                    rounded(rounded(cos_yaw) * rounded(cos_pitch)),
                ])
            }
            "STUConfigVarAnimCategory"
                if fields.get("m_category") == Some(&Json::Null)
                    && child(config, "m_resourceKey").is_null() =>
            {
                Value::Null
            }
            _ => {
                return self
                    .config_value_extended(config, fields, class, value, nested, context, initial);
            }
        };
        Ok(result)
    }
}
