//! Authored spatial queries on the native TrackTargets state.

use serde_json::Value as Json;

use crate::script_expr::{Variable, lvalue, native_fields, native_shape};

use super::{Node, asset_guid, neutral_flag, valid_output_plug};

pub(crate) struct ViewTrack<'a> {
    pub(crate) origin: &'a Json,
    pub(crate) offset: &'a Json,
    pub(crate) eye_heading: Option<&'a Json>,
    pub(crate) range: &'a Json,
    pub(crate) aperture: &'a Json,
    pub(crate) limit: &'a Json,
    pub(crate) output: Variable,
    pub(crate) profile: Option<&'a Json>,
    pub(crate) excluded_tags: Option<&'a Json>,
    pub(crate) masks: [u64; 3],
    pub(crate) team_mode: u64,
    pub(crate) condition: Option<&'a Json>,
    pub(crate) ranking: &'a Json,
    pub(crate) period: u32,
}

impl Node {
    /// An owner-centred radius query that can use the pivot of a placed entity.
    pub fn tracks_placed_actor_radius(&self) -> bool {
        let fields = &self.fields;
        self.class == "STUStatescriptStateTrackTargets"
            && self.runs_on_server()
            && self.is_state()
            && !self.is_action()
            && fields[crate::schema::fields::GRAPH_FIELD_DD792FF0].as_u64() == Some(4)
            && native_shape(
                &fields[crate::schema::fields::GRAPH_FIELD_8DCA77B6],
                crate::schema::classes::TARGET_ARRAY_FILTER,
                None,
            )
            && !fields["m_radius"].is_null()
            && [
                crate::schema::fields::ENEMY_RANGE_OVERRIDE,
                crate::schema::fields::GRAPH_FIELD_B3A77CD0,
                crate::schema::fields::GRAPH_FIELD_A30B383E,
                crate::schema::fields::GRAPH_FIELD_16BDE607,
                crate::schema::fields::GRAPH_FIELD_3D667CE3,
            ]
            .iter()
            .all(|field| fields[*field].is_null())
    }

    /// Track static placements by a literal tag and radius around the owner.
    pub(crate) fn tagged_placement_radius(&self) -> Option<(u64, usize)> {
        let fields = &self.fields;
        let owner = |value| native_shape(value, crate::schema::classes::TARGET_ARRAY_FILTER, None);
        let filter = &fields["m_filter"];
        let ranking = &fields[crate::schema::fields::VIEW_TARGET_PRIORITY];
        let integer = |value: &Json| {
            native_shape(value, "STUConfigVarInt", Some("m_value"))
                .then(|| value["m_value"].as_u64())
                .flatten()
        };
        if self.class != "STUStatescriptStateTrackTargets"
            || !self.runs_on_server()
            || !self.is_state()
            || self.is_action()
            || fields[crate::schema::fields::GRAPH_FIELD_DD792FF0].as_u64() != Some(3)
            || !owner(&fields[crate::schema::fields::GRAPH_FIELD_8DCA77B6])
            || fields["m_radius"].is_null()
            || lvalue(&fields[crate::schema::fields::TRACK_TARGETS_DETONATE_VAR])
                .ok()
                .flatten()
                .is_none()
            || ![
                crate::schema::fields::ENEMY_RANGE_OVERRIDE,
                crate::schema::fields::GRAPH_FIELD_16BDE607,
                crate::schema::fields::GRAPH_FIELD_1C2A9945,
                crate::schema::fields::GRAPH_FIELD_32AFE9AA,
                crate::schema::fields::GRAPH_FIELD_3D667CE3,
                crate::schema::fields::GRAPH_FIELD_A30B383E,
                crate::schema::fields::GRAPH_FIELD_B3A77CD0,
                crate::schema::fields::GRAPH_FIELD_C39691D9,
                crate::schema::fields::GRAPH_FIELD_D59188D5,
            ]
            .iter()
            .all(|&name| neutral_flag(&fields[name]))
            || filter["$"] != "STUConfigVarFilter"
            || !filter.as_object()?.iter().all(|(name, value)| {
                matches!(
                    name.as_str(),
                    "$" | crate::schema::fields::ENTITY_FILTER_OWNER_MODE
                ) || neutral_flag(value)
            })
            || ranking["$"] != crate::schema::classes::GRAPH_CLASS_7658FFA9
            || !native_fields(
                ranking,
                &[
                    "m_position",
                    crate::schema::fields::VIEW_TARGET_RADIUS,
                    crate::schema::fields::VIEW_TARGET_RELATION,
                ],
            )
            || !owner(&ranking["m_position"])
            || integer(&ranking[crate::schema::fields::VIEW_TARGET_RELATION]) != Some(0)
        {
            return None;
        }
        let tag = crate::script_expr::target_tag_config(
            &filter[crate::schema::fields::ENTITY_FILTER_OWNER_MODE],
        )?;
        let limit = usize::try_from(integer(
            &ranking[crate::schema::fields::VIEW_TARGET_RADIUS],
        )?)
        .ok()?;
        (tag != 0 && limit > 0).then_some((tag, limit))
    }

    /// Omnidirectional TrackTargets with an authored world-space sight origin.
    pub fn radius_sight_profile(&self) -> Option<u64> {
        let fields = &self.fields;
        let sight = &fields[crate::schema::fields::GRAPH_FIELD_3D667CE3];
        let profile = &sight[crate::schema::fields::EXPR_FIELD_C1903771];
        if self.class != "STUStatescriptStateTrackTargets"
            || !self.runs_on_server()
            || !self.is_state()
            || self.is_action()
            || !matches!(
                fields[crate::schema::fields::GRAPH_FIELD_DD792FF0].as_u64(),
                Some(1 | 2)
            )
            || fields[crate::schema::fields::GRAPH_FIELD_32AFE9AA].as_u64() != Some(1)
            || fields["m_radius"].is_null()
            || fields[crate::schema::fields::GRAPH_FIELD_D59188D5].is_null()
            || [
                crate::schema::fields::ENEMY_RANGE_OVERRIDE,
                crate::schema::fields::GRAPH_FIELD_B3A77CD0,
                crate::schema::fields::GRAPH_FIELD_16BDE607,
            ]
            .iter()
            .any(|field| !fields[*field].is_null())
            || ![
                crate::schema::fields::GRAPH_FIELD_E46A19A3,
                crate::schema::fields::GRAPH_FIELD_A30B383E,
                crate::schema::fields::GRAPH_FIELD_D45E22FA,
            ]
            .iter()
            .all(|field| {
                let angle = &fields[*field];
                native_shape(angle, "STUConfigVarFloat", Some("m_value"))
                    && angle["m_value"].as_f64() == Some(360.0)
            })
            || sight["$"] != "STUConfigVarFilter"
            || !sight.as_object()?.iter().all(|(key, value)| {
                key == "$"
                    || key == crate::schema::fields::EXPR_FIELD_C1903771
                    || neutral_flag(value)
            })
            || profile["$"] != crate::schema::classes::EXPR_CLASS_20DB8AB5
            || !native_fields(
                profile,
                &["m_resourceKey", crate::schema::fields::EXPR_FIELD_C1903771],
            )
            || !profile["m_resourceKey"].is_null()
        {
            return None;
        }
        asset_guid(&profile[crate::schema::fields::EXPR_FIELD_C1903771])
            .filter(|guid| guid >> 48 == 0x0690)
    }

    pub(crate) fn view_track(&self) -> Option<ViewTrack<'_>> {
        if self.class != "STUStatescriptStateTrackTargets"
            || !self.runs_on_server()
            || !self.is_networked()
            || self.state.is_none()
            || self.remote != -1
            || self.state_behavior.is_some()
            || self.action_behavior.is_some()
        {
            return None;
        }
        let f = self.fields.as_object()?;
        let eye_heading = f
            .get(crate::schema::fields::GRAPH_FIELD_D45E22FA)
            .filter(|value| !value.is_null());
        let sight = &self.fields[crate::schema::fields::GRAPH_FIELD_3D667CE3];
        let aimed_filter = eye_heading.is_some() && !sight.is_null();
        if let Some(heading) = eye_heading {
            let own_operand = |config: &Json, class| {
                native_shape(config, class, Some("m_entity"))
                    && native_shape(
                        &config["m_entity"],
                        crate::schema::classes::TARGET_ARRAY_FILTER,
                        None,
                    )
            };
            if !own_operand(heading, crate::schema::classes::EXPR_CLASS_C8C4C20D)
                || !own_operand(
                    f.get(crate::schema::fields::ENEMY_RANGE_OVERRIDE)?,
                    crate::schema::classes::EXPR_CLASS_21A13145,
                )
                || !self.fields[crate::schema::fields::GRAPH_FIELD_8DCA77B6].is_null()
            {
                return None;
            }
        }
        if !f.iter().all(|(key, value)| match key.as_str() {
            crate::schema::fields::GRAPH_FIELD_1C2A9945 if aimed_filter => {
                matches!(value.as_u64(), Some(0 | 1))
            }
            crate::schema::fields::GRAPH_FIELD_0297060F
            | crate::schema::fields::GRAPH_FIELD_08285CD6
            | crate::schema::fields::GRAPH_FIELD_1C2A9945
            | crate::schema::fields::OWNER_WIRE_PARAM_B
            | crate::schema::fields::GRAPH_FIELD_32AFE9AA
            | crate::schema::fields::GRAPH_FIELD_95FFC3C5
            | crate::schema::fields::GRAPH_FIELD_E4A295CE => value.as_u64() == Some(1),
            crate::schema::fields::GRAPH_FIELD_43478CAD if aimed_filter => {
                matches!(value.as_u64(), Some(0 | 3))
            }
            crate::schema::fields::GRAPH_FIELD_43478CAD => value.as_u64() == Some(3),
            crate::schema::fields::GRAPH_FIELD_24A4AB8A if aimed_filter => {
                value.is_null() || crate::script_expr::dynamic(value).ok().flatten().is_some()
            }
            crate::schema::fields::GRAPH_FIELD_E474FFD6
            | crate::schema::fields::GRAPH_FIELD_8CBE558B
                if aimed_filter =>
            {
                value.is_null() || value["$"] == "STUConfigVarBool"
            }
            crate::schema::fields::GRAPH_FIELD_8D13DD07
            | crate::schema::fields::GRAPH_FIELD_2F5FAF65
                if aimed_filter =>
            {
                neutral_flag(value)
            }
            crate::schema::fields::ENEMY_RANGE_OVERRIDE
            | crate::schema::fields::GRAPH_FIELD_3D667CE3
            | crate::schema::fields::VIEW_TARGET_PRIORITY
            | crate::schema::fields::TRACK_TARGETS_DETONATE_VAR
            | crate::schema::fields::GRAPH_FIELD_8DCA77B6
            | crate::schema::fields::GRAPH_FIELD_A30B383E
            | crate::schema::fields::GRAPH_FIELD_C39691D9
            | crate::schema::fields::GRAPH_FIELD_D45E22FA
            | crate::schema::fields::GRAPH_FIELD_DD792FF0
            | "m_filter"
            | "m_radius" => true,
            "m_transitionPlug" => {
                value.is_null()
                    || value
                        .as_array()
                        .is_some_and(|plugs| plugs.iter().all(valid_output_plug))
            }
            "m_subgraphPlug" if eye_heading.is_some() => {
                value.is_null() || valid_output_plug(value)
            }
            crate::schema::fields::GRAPH_FIELD_0B1AA8CA if eye_heading.is_some() => {
                value.is_null()
                    || value
                        .as_object()
                        .is_some_and(|item| item.len() == 1 && value["item"].as_u64().is_some())
            }
            crate::schema::fields::PROJECTILE_CONTROLLER_LINK
            | "m_beginPlug"
            | "m_onBeginPlug"
            | "m_onEndPlug"
            | "m_subgraphPlug" => {
                value.is_null()
                    || valid_output_plug(value)
                        && value["links"].as_array().is_some_and(Vec::is_empty)
            }
            // Unknown non-neutral settings must not silently change query semantics.
            _ => neutral_flag(value),
        }) || [
            crate::schema::fields::GRAPH_FIELD_0297060F,
            crate::schema::fields::GRAPH_FIELD_08285CD6,
            crate::schema::fields::GRAPH_FIELD_1C2A9945,
            crate::schema::fields::OWNER_WIRE_PARAM_B,
            crate::schema::fields::GRAPH_FIELD_32AFE9AA,
            crate::schema::fields::GRAPH_FIELD_95FFC3C5,
            crate::schema::fields::GRAPH_FIELD_E4A295CE,
            crate::schema::fields::GRAPH_FIELD_43478CAD,
        ]
        .iter()
        .any(|key| !f.contains_key(*key))
        {
            return None;
        }
        let filter = f.get("m_filter")?;
        let raw_team_mode = filter[crate::schema::fields::ENTITY_FILTER_TAGS]
            .as_u64()
            .unwrap_or(0);
        let filter_relation = filter[crate::schema::fields::ENTITY_FILTER_CATEGORY]
            .as_u64()
            .unwrap_or(0);
        let team_mode = if raw_team_mode != 0 {
            raw_team_mode
        } else if aimed_filter && (filter_relation & 1) != 0 {
            2
        } else if aimed_filter && filter_relation == 6 {
            1
        } else {
            0
        };
        let relation_ok = if eye_heading.is_some() && !aimed_filter {
            filter_relation == 0
        } else {
            matches!(filter_relation, 1 | 4 | 6)
        };
        if filter["$"] != "STUConfigVarFilter"
            || !relation_ok
            || !filter.as_object()?.iter().all(|(key, value)| {
                matches!(
                    key.as_str(),
                    "$" | crate::schema::fields::ENTITY_FILTER_CATEGORY
                        | crate::schema::fields::ENTITY_FILTER_ALIVE_MASK
                        | crate::schema::fields::ENTITY_FILTER_INCLUDE_SELF
                        | crate::schema::fields::ENTITY_FILTER_TYPE_MASK
                ) || (aimed_filter
                    && match key.as_str() {
                        crate::schema::fields::ENTITY_FILTER_TAGS => {
                            matches!(value.as_u64(), Some(0..=2))
                        }
                        "m_condition" => {
                            value.is_null()
                                || value["$"] == crate::schema::classes::DEPLOYABLE_HEALTH_DESC
                        }
                        crate::schema::fields::ENTITY_FILTER_MAX_RANGE => {
                            value.is_null()
                                || crate::script_expr::target_tag_config(value).is_some()
                        }
                        _ => false,
                    })
                    || neutral_flag(value)
            })
        {
            return None;
        }
        let profile = if eye_heading.is_some() && !aimed_filter {
            None
        } else {
            if sight["$"] != "STUConfigVarFilter"
                || !sight.as_object()?.iter().all(|(key, value)| {
                    matches!(
                        key.as_str(),
                        "$" | crate::schema::fields::EXPR_FIELD_C1903771
                    ) || neutral_flag(value)
                })
            {
                return None;
            }
            let config = &sight[crate::schema::fields::EXPR_FIELD_C1903771];
            let dynamic = crate::script_expr::dynamic(config).ok().flatten().is_some()
                && native_fields(
                    config,
                    &["m_identifier", crate::schema::fields::MODIFIER_VALUE_EXPR],
                );
            if !dynamic {
                if config["$"] != crate::schema::classes::EXPR_CLASS_20DB8AB5
                    || !native_fields(
                        config,
                        &[crate::schema::fields::EXPR_FIELD_C1903771, "m_resourceKey"],
                    )
                    || !config["m_resourceKey"].is_null()
                {
                    return None;
                }
                asset_guid(&config[crate::schema::fields::EXPR_FIELD_C1903771])
                    .filter(|guid| guid >> 48 == 0x0690)?;
            }
            Some(config)
        };
        let ranking = f
            .get(crate::schema::fields::VIEW_TARGET_PRIORITY)
            .unwrap_or(&Json::Null);
        if !ranking.is_null()
            && (ranking["$"] != crate::schema::classes::GRAPH_CLASS_B61DA2A5
                || !ranking[crate::schema::fields::VIEW_TARGET_ANGLE].is_array())
        {
            return None;
        }
        let origin = &self.fields[crate::schema::fields::GRAPH_FIELD_8DCA77B6];
        if eye_heading.is_none()
            && !native_shape(origin, crate::schema::classes::TARGET_ARRAY_FILTER, None)
        {
            return None;
        }
        let period = *[1, 3, 6, 12, 30].get(
            usize::try_from(
                f.get(crate::schema::fields::GRAPH_FIELD_DD792FF0)?
                    .as_u64()?,
            )
            .ok()?,
        )?;
        Some(ViewTrack {
            origin,
            offset: f.get(crate::schema::fields::ENEMY_RANGE_OVERRIDE)?,
            eye_heading,
            range: f.get("m_radius")?,
            aperture: f.get(crate::schema::fields::GRAPH_FIELD_A30B383E)?,
            limit: &self.fields[crate::schema::fields::GRAPH_FIELD_C39691D9],
            output: lvalue(f.get(crate::schema::fields::TRACK_TARGETS_DETONATE_VAR)?)
                .ok()
                .flatten()?,
            profile,
            excluded_tags: filter
                .get(crate::schema::fields::ENTITY_FILTER_MAX_RANGE)
                .filter(|value| !value.is_null()),
            masks: [
                filter[crate::schema::fields::ENTITY_FILTER_ALIVE_MASK].as_u64()?,
                filter[crate::schema::fields::ENTITY_FILTER_INCLUDE_SELF].as_u64()?,
                filter[crate::schema::fields::ENTITY_FILTER_TYPE_MASK].as_u64()?,
            ],
            team_mode,
            condition: filter.get("m_condition").filter(|value| !value.is_null()),
            ranking,
            period,
        })
    }
}
