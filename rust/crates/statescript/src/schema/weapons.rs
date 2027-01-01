//! Typed domain decoders for weapon spread, terrain rebound, hitscan policies,
//! projectile impact spawns, and enemy weapon expiry profiles.

use serde_json::Value as Json;

use super::{classes, fields, i64_field, is_stu_type, non_null_field, str_field};
use crate::{
    script_expr::{EvalError, Value, truthy},
    script_graph::Node,
};

/// Decoded terrain/actor rebound flags and bounce limit from a volley config.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawTerrainReboundFlags {
    pub rebound_wall: bool,
    pub rebound_floor: bool,
    pub rebound_ceiling: bool,
    pub rebound_actor: bool,
}

impl RawTerrainReboundFlags {
    pub fn decode(
        config: &Json,
        evaluate: &mut impl FnMut(&Json) -> Result<Value, EvalError>,
    ) -> Result<Option<Self>, EvalError> {
        if !is_stu_type(config, classes::PROJECTILE_TERRAIN_REBOUND) {
            return Ok(None);
        }
        let rebound_wall = non_null_field(config, fields::REBOUND_WALL)
            .map(|v| evaluate(v).map(|val| truthy(&val)))
            .transpose()?
            .unwrap_or(false);
        let rebound_floor = match config.get(fields::REBOUND_FLOOR) {
            None => rebound_wall,
            Some(v) if v.is_null() => false,
            Some(v) => truthy(&evaluate(v)?),
        };
        let rebound_ceiling = match config.get(fields::REBOUND_CEILING) {
            None => rebound_wall,
            Some(v) if v.is_null() => false,
            Some(v) => truthy(&evaluate(v)?),
        };
        let rebound_actor = match non_null_field(config, fields::REBOUND_ACTOR) {
            None => false,
            Some(v) => truthy(&evaluate(v)?),
        };
        Ok(Some(Self {
            rebound_wall,
            rebound_floor,
            rebound_ceiling,
            rebound_actor,
        }))
    }

    pub fn any_enabled(self) -> bool {
        self.rebound_wall || self.rebound_floor || self.rebound_ceiling || self.rebound_actor
    }
}

/// Conservative 104319 projectile-expiry transition profile check.
pub fn is_known_projectile_expiry_profile_104319(transition: &Json) -> bool {
    let Some(obj) = transition.as_object() else {
        return false;
    };
    if !is_stu_type(transition, classes::VOLLEY_EXPIRY_TRANSITION) {
        return false;
    }
    let flag_literal = &transition[fields::EXPIRY_ENABLED_FLAG];
    if str_field(flag_literal, "$") != Some("STUConfigVarBool")
        || !(flag_literal["m_value"].as_bool() == Some(true)
            || flag_literal["m_value"].as_i64() == Some(1))
    {
        return false;
    }
    for name in [fields::EXPIRY_FRAMES_A, fields::EXPIRY_FRAMES_B] {
        let literal = &transition[name];
        if str_field(literal, "$") != Some("STUConfigVarInt")
            || i64_field(literal, "m_value") != Some(180)
        {
            return false;
        }
    }
    for name in [
        fields::EXPIRY_ENABLED_FLAG,
        fields::EXPIRY_FRAMES_A,
        fields::EXPIRY_FRAMES_B,
    ] {
        let literal = &transition[name];
        if !literal[fields::CONFIG_VAR_MODIFIER].is_null()
            && i64_field(literal, fields::CONFIG_VAR_MODIFIER) != Some(0)
        {
            return false;
        }
        if !literal.as_object().is_some_and(|members| {
            members.iter().all(|(key, value)| {
                matches!(key.as_str(), "$" | "m_value" | fields::CONFIG_VAR_MODIFIER)
                    || value.is_null()
            })
        }) {
            return false;
        }
    }
    obj.iter().all(|(key, value)| {
        matches!(
            key.as_str(),
            "$" | "m_volley"
                | fields::EXPIRY_ENABLED_FLAG
                | fields::EXPIRY_FRAMES_A
                | fields::EXPIRY_FRAMES_B
        ) || value.is_null()
    })
}

/// Launch pattern kind decoded from a volley/hitscan node's `VOLLEY_LAUNCH_PATTERN`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchPatternKind<'a> {
    Ring(&'a Json),
    FanSpread(&'a Json),
    Direct(&'a Json),
    Other(&'a Json),
}

impl<'a> LaunchPatternKind<'a> {
    pub fn from_node(node: &'a Node) -> Option<Self> {
        Self::from_json(node.field(fields::VOLLEY_LAUNCH_PATTERN)?)
    }

    pub fn from_json(launch: &'a Json) -> Option<Self> {
        if !launch.is_object() {
            return None;
        }
        Some(match super::stu_type(launch) {
            Some(classes::LAUNCH_RING_PATTERN) => Self::Ring(launch),
            Some(classes::LAUNCH_FAN_SPREAD) => Self::FanSpread(launch),
            Some(classes::LAUNCH_DIRECT_PROJECTILE) => Self::Direct(launch),
            _ => Self::Other(launch),
        })
    }
}
