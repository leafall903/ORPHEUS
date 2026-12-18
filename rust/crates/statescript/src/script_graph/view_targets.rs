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
            && fields["m_DD792FF0"].as_u64() == Some(4)
            && native_shape(&fields["m_8DCA77B6"], "STU_B5A0CAF0", None)
            && !fields["m_radius"].is_null()
            && [
                "m_05BE62DD",
                "m_B3A77CD0",
                "m_A30B383E",
                "m_16BDE607",
                "m_3D667CE3",
            ]
            .iter()
            .all(|field| fields[*field].is_null())
    }

    /// Track static placements by a literal tag and radius around the owner.
    pub(crate) fn tagged_placement_radius(&self) -> Option<(u64, usize)> {
        let fields = &self.fields;
        let owner = |value| native_shape(value, "STU_B5A0CAF0", None);
        let filter = &fields["m_filter"];
        let ranking = &fields["m_84E5DE4E"];
        let integer = |value: &Json| {
            native_shape(value, "STUConfigVarInt", Some("m_value"))
                .then(|| value["m_value"].as_u64())
                .flatten()
        };
        if self.class != "STUStatescriptStateTrackTargets"
            || !self.runs_on_server()
            || !self.is_state()
            || self.is_action()
            || fields["m_DD792FF0"].as_u64() != Some(3)
            || !owner(&fields["m_8DCA77B6"])
            || fields["m_radius"].is_null()
            || lvalue(&fields["m_8A2905A0"]).ok().flatten().is_none()
            || ![
                "m_05BE62DD",
                "m_16BDE607",
                "m_1C2A9945",
                "m_32AFE9AA",
                "m_3D667CE3",
                "m_A30B383E",
                "m_B3A77CD0",
                "m_C39691D9",
                "m_D59188D5",
            ]
            .iter()
            .all(|&name| neutral_flag(&fields[name]))
            || filter["$"] != "STUConfigVarFilter"
            || !filter.as_object()?.iter().all(|(name, value)| {
                matches!(name.as_str(), "$" | "m_9C7BD8B8") || neutral_flag(value)
            })
            || ranking["$"] != "STU_7658FFA9"
            || !native_fields(ranking, &["m_position", "m_2AFC083F", "m_ABC68B33"])
            || !owner(&ranking["m_position"])
            || integer(&ranking["m_ABC68B33"]) != Some(0)
        {
            return None;
        }
        let tag = crate::script_expr::target_tag_config(&filter["m_9C7BD8B8"])?;
        let limit = usize::try_from(integer(&ranking["m_2AFC083F"])?).ok()?;
        (tag != 0 && limit > 0).then_some((tag, limit))
    }

    /// Omnidirectional TrackTargets with an authored world-space sight origin.
    pub fn radius_sight_profile(&self) -> Option<u64> {
        let fields = &self.fields;
        let sight = &fields["m_3D667CE3"];
        let profile = &sight["m_C1903771"];
        if self.class != "STUStatescriptStateTrackTargets"
            || !self.runs_on_server()
            || !self.is_state()
            || self.is_action()
            || !matches!(fields["m_DD792FF0"].as_u64(), Some(1 | 2))
            || fields["m_32AFE9AA"].as_u64() != Some(1)
            || fields["m_radius"].is_null()
            || fields["m_D59188D5"].is_null()
            || ["m_05BE62DD", "m_B3A77CD0", "m_16BDE607"]
                .iter()
                .any(|field| !fields[*field].is_null())
            || !["m_E46A19A3", "m_A30B383E", "m_D45E22FA"]
                .iter()
                .all(|field| {
                    let angle = &fields[*field];
                    native_shape(angle, "STUConfigVarFloat", Some("m_value"))
                        && angle["m_value"].as_f64() == Some(360.0)
                })
            || sight["$"] != "STUConfigVarFilter"
            || !sight
                .as_object()?
                .iter()
                .all(|(key, value)| key == "$" || key == "m_C1903771" || neutral_flag(value))
            || profile["$"] != "STU_20DB8AB5"
            || !native_fields(profile, &["m_resourceKey", "m_C1903771"])
            || !profile["m_resourceKey"].is_null()
        {
            return None;
        }
        asset_guid(&profile["m_C1903771"]).filter(|guid| guid >> 48 == 0x0690)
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
        let eye_heading = f.get("m_D45E22FA").filter(|value| !value.is_null());
        let sight = &self.fields["m_3D667CE3"];
        let aimed_filter = eye_heading.is_some() && !sight.is_null();
        if let Some(heading) = eye_heading {
            let own_operand = |config: &Json, class| {
                native_shape(config, class, Some("m_entity"))
                    && native_shape(&config["m_entity"], "STU_B5A0CAF0", None)
            };
            if !own_operand(heading, "STU_C8C4C20D")
                || !own_operand(f.get("m_05BE62DD")?, "STU_21A13145")
                || !self.fields["m_8DCA77B6"].is_null()
            {
                return None;
            }
        }
        if !f.iter().all(|(key, value)| match key.as_str() {
            "m_1C2A9945" if aimed_filter => matches!(value.as_u64(), Some(0 | 1)),
            "m_0297060F" | "m_08285CD6" | "m_1C2A9945" | "m_2BBEEAB8" | "m_32AFE9AA"
            | "m_95FFC3C5" | "m_E4A295CE" => value.as_u64() == Some(1),
            "m_43478CAD" => value.as_u64() == Some(3),
            "m_05BE62DD" | "m_3D667CE3" | "m_84E5DE4E" | "m_8A2905A0" | "m_8DCA77B6"
            | "m_A30B383E" | "m_C39691D9" | "m_D45E22FA" | "m_DD792FF0" | "m_filter"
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
            "m_0B1AA8CA" if eye_heading.is_some() => {
                value.is_null()
                    || value
                        .as_object()
                        .is_some_and(|item| item.len() == 1 && value["item"].as_u64().is_some())
            }
            "m_F198FD3A" | "m_beginPlug" | "m_onBeginPlug" | "m_onEndPlug" | "m_subgraphPlug" => {
                value.is_null()
                    || valid_output_plug(value)
                        && value["links"].as_array().is_some_and(Vec::is_empty)
            }
            // Unknown non-neutral settings must not silently change query semantics.
            _ => neutral_flag(value),
        }) || [
            "m_0297060F",
            "m_08285CD6",
            "m_1C2A9945",
            "m_2BBEEAB8",
            "m_32AFE9AA",
            "m_95FFC3C5",
            "m_E4A295CE",
            "m_43478CAD",
        ]
        .iter()
        .any(|key| !f.contains_key(*key))
        {
            return None;
        }
        let filter = f.get("m_filter")?;
        let team_mode = filter["m_27CF71D5"].as_u64().unwrap_or(0);
        if filter["$"] != "STUConfigVarFilter"
            || filter["m_89831602"]
                != if eye_heading.is_some() && !aimed_filter {
                    0
                } else {
                    4
                }
            || !filter.as_object()?.iter().all(|(key, value)| {
                matches!(
                    key.as_str(),
                    "$" | "m_89831602" | "m_84065FD1" | "m_1E14CCA8" | "m_4EA686DB"
                ) || (aimed_filter
                    && match key.as_str() {
                        "m_27CF71D5" => matches!(value.as_u64(), Some(0..=2)),
                        "m_condition" => value.is_null() || value["$"] == "STU_919FD47C",
                        "m_8B2A4DF3" => {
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
                    matches!(key.as_str(), "$" | "m_C1903771") || neutral_flag(value)
                })
            {
                return None;
            }
            let config = &sight["m_C1903771"];
            let dynamic = crate::script_expr::dynamic(config).ok().flatten().is_some()
                && native_fields(config, &["m_identifier", "m_60DB8F99"]);
            if !dynamic {
                if config["$"] != "STU_20DB8AB5"
                    || !native_fields(config, &["m_C1903771", "m_resourceKey"])
                    || !config["m_resourceKey"].is_null()
                {
                    return None;
                }
                asset_guid(&config["m_C1903771"]).filter(|guid| guid >> 48 == 0x0690)?;
            }
            Some(config)
        };
        let ranking = f.get("m_84E5DE4E")?;
        if ranking["$"] != "STU_B61DA2A5" || !ranking["m_503F0304"].is_array() {
            return None;
        }
        let origin = &self.fields["m_8DCA77B6"];
        if eye_heading.is_none() && !native_shape(origin, "STU_B5A0CAF0", None) {
            return None;
        }
        let period =
            *[1, 3, 6, 12, 30].get(usize::try_from(f.get("m_DD792FF0")?.as_u64()?).ok()?)?;
        Some(ViewTrack {
            origin,
            offset: f.get("m_05BE62DD")?,
            eye_heading,
            range: f.get("m_radius")?,
            aperture: f.get("m_A30B383E")?,
            limit: &self.fields["m_C39691D9"],
            output: lvalue(f.get("m_8A2905A0")?).ok().flatten()?,
            profile,
            excluded_tags: filter.get("m_8B2A4DF3").filter(|value| !value.is_null()),
            masks: [
                filter["m_84065FD1"].as_u64()?,
                filter["m_1E14CCA8"].as_u64()?,
                filter["m_4EA686DB"].as_u64()?,
            ],
            team_mode,
            condition: filter.get("m_condition").filter(|value| !value.is_null()),
            ranking,
            period,
        })
    }
}
