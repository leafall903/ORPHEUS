use super::*;

pub(in crate::script_init) fn is_message_recipient_set(target: &Json) -> bool {
    field(target, "$").as_str() == Some(crate::schema::classes::SHAPE_CLASS_9B213168)
}

pub(in crate::script_init) fn is_projected_self_message(
    graph: &Graph,
    node: &Node,
    state: u16,
) -> bool {
    let target = field(&node.fields, "m_target");
    let notification = field(&node.fields, crate::schema::fields::PHASE_VOICE_PARAM);
    node.is_networked()
        && node.is_state()
        && !node.is_action()
        && node.state == Some(state)
        && usize::try_from(node.remote)
            .ok()
            .and_then(|slot| graph.remote_node(slot))
            .is_some_and(|remote| remote.pos == node.pos)
        && node.literal_game_message_id().is_some()
        && script_expr::native_shape(
            target,
            crate::schema::classes::SHAPE_CLASS_9B213168,
            Some("m_targets"),
        )
        && script_expr::native_shape(
            field(target, "m_targets"),
            crate::schema::classes::TARGET_ARRAY_FILTER,
            None,
        )
        && (notification.as_u64() == Some(1) || notification.as_bool() == Some(true))
        && field(&node.fields, "m_targets").is_null()
        && field(&node.fields, "m_priority").is_null()
        && !configured(node, crate::schema::fields::GRAPH_FIELD_AED90719)
        && node.valid_message_parameters(usize::MAX)
}

pub(in crate::script_init) fn persistent_message(node: &Node) -> Option<u64> {
    let message = node
        .field("m_gameMessage.m_gameMessage")
        .and_then(asset_guid)?;
    let fields = &node.fields;
    let target = field(fields, "m_target");
    if is_message_recipient_set(target)
        && field(fields, crate::schema::fields::PHASE_VOICE_PARAM).as_u64() == Some(1)
        && field(fields, "m_priority").is_null()
    {
        if message == RESULT_SUMMARY
            && script_expr::native_shape(
                field(target, "m_targets"),
                crate::schema::classes::ENTITY_TAG_METADATA,
                None,
            )
        {
            return Some(message);
        }
        if message == 0x0240_0000_0000_0744
            && script_expr::native_shape(
                field(target, "m_targets"),
                crate::schema::classes::TARGET_ARRAY_FILTER,
                None,
            )
            && field(fields, "m_params").is_null()
        {
            return Some(message);
        }
    }
    if field(target, "$").as_str() != Some(crate::schema::classes::OBJECTIVE_BODY_PHASE)
        || field(target, crate::schema::fields::SHAPE_FIELD_111E4A0E).as_u64() != Some(0)
        || field(target, crate::schema::fields::SHAPE_FIELD_6A8DB059).as_u64() != Some(1)
        || !field(fields, "m_priority").is_null()
    {
        return None;
    }
    let notify = field(fields, crate::schema::fields::PHASE_VOICE_PARAM).as_u64()?;
    // A synchronized broadcast can enable a client subscription without
    // notifying the server. Keep its state alive with its authored parent.
    if notify == 0
        && field(target, crate::schema::fields::TARGET_INNER_REF).as_u64() == Some(1)
        && node.is_networked()
        && node.remote >= 0
        && node.is_state()
        && !node.is_action()
        && field(fields, "m_targets").is_null()
        && field(fields, "m_params").is_null()
        && !configured(node, crate::schema::fields::GRAPH_FIELD_AED90719)
    {
        return Some(message);
    }
    if field(target, crate::schema::fields::TARGET_INNER_REF).as_u64() != Some(notify) {
        return None;
    }
    if notify == 0 && message == BOSS_CAMERA {
        let [focus, bone] = array_field(fields, "m_params") else {
            return None;
        };
        if message_parameter_id(focus) != 8
            || !script_expr::native_shape(
                field(focus, "m_value"),
                crate::schema::classes::TARGET_ARRAY_FILTER,
                None,
            )
            || message_parameter_id(bone) != 0x3b6
            || !matches!(script_expr::dynamic(field(bone, "m_value")), Ok(Some(variable)) if variable.id == 8695)
        {
            return None;
        }
        return Some(message);
    }
    if notify == 1 && (field(fields, "m_params").is_null() || message == POST_MATCH_PHASE) {
        return Some(message);
    }
    None
}

pub(in crate::script_init) fn sampled_room_publication(
    node: &Node,
    samples_synchronized: impl FnOnce(u64) -> bool,
) -> Option<u64> {
    let topic = node
        .literal_game_message_id()
        .filter(|id| id >> 48 == 0x0240)?;
    let target = field(&node.fields, "m_target");
    let notify = field(&node.fields, crate::schema::fields::PHASE_VOICE_PARAM).as_u64()?;
    let targets = field(target, "m_targets");
    let directed = script_expr::native_shape(
        target,
        crate::schema::classes::SHAPE_CLASS_9B213168,
        Some("m_targets"),
    ) && !targets.is_null()
        && (notify == 0
            || (notify == 1 && script_expr::dynamic(targets).is_ok_and(|var| var.is_some())));
    let broadcast = script_expr::native_fields(
        target,
        &[
            crate::schema::fields::SHAPE_FIELD_111E4A0E,
            crate::schema::fields::TARGET_INNER_REF,
            crate::schema::fields::SHAPE_FIELD_6A8DB059,
        ],
    ) && field(target, "$").as_str()
        == Some(crate::schema::classes::OBJECTIVE_BODY_PHASE)
        && field(target, crate::schema::fields::SHAPE_FIELD_111E4A0E).as_u64() == Some(0)
        && field(target, crate::schema::fields::SHAPE_FIELD_6A8DB059).as_u64() == Some(1);
    let channel = field(target, crate::schema::fields::TARGET_INNER_REF).as_u64();
    let eligible_channel = channel == Some(notify)
        || (notify == 0
            && channel == Some(1)
            && node.is_networked()
            && node.remote >= 0
            && samples_synchronized(topic));
    if node.class != crate::schema::classes::PRESENTER_BINDING_STATE
        || !node.is_state()
        || node.is_action()
        || !field(&node.fields, "m_targets").is_null()
        || !field(&node.fields, "m_priority").is_null()
        || configured(node, crate::schema::fields::GRAPH_FIELD_AED90719)
        || !(directed || (broadcast && eligible_channel && matches!(notify, 0 | 1)))
        || !node.valid_room_publication_parameters()
    {
        return None;
    }
    Some(topic)
}

pub(in crate::script_init) fn living_body_array_shape(node: &Node) -> bool {
    let filter = field(&node.fields, "m_filter");
    filter.get("$").and_then(Json::as_str) == Some("STUConfigVarFilter")
        && filter
            .get(crate::schema::fields::ENTITY_FILTER_ALIVE_MASK)
            .and_then(Json::as_u64)
            == Some(0x3fff_ffff)
        && filter
            .get(crate::schema::fields::ENTITY_FILTER_TYPE_MASK)
            .and_then(Json::as_u64)
            == Some(0x10)
        && filter.as_object().is_some_and(|fields| {
            fields.iter().all(|(name, value)| {
                matches!(
                    name.as_str(),
                    "$" | crate::schema::fields::ENTITY_FILTER_ALIVE_MASK
                        | crate::schema::fields::ENTITY_FILTER_TYPE_MASK
                ) || value.is_null()
                    || value.as_u64() == Some(0)
            })
        })
        && !configured(node, crate::schema::fields::SHAPE_FIELD_17A88AEF)
        && !configured(node, crate::schema::fields::SHAPE_FIELD_C485751C)
        && is_unlinked_plug(
            &node.fields,
            crate::schema::fields::RESPAWN_CANDIDATE_PARAM_A,
            "STUStatescriptOutputPlug",
        )
        && matches!(
            script_expr::dynamic(field(&node.fields, crate::schema::fields::CART_TRACKING_PARAM_C)),
            Ok(Some(target)) if target.id != 0
        )
}

/// Whether the field is a plug of the given class with an empty link list.
pub(in crate::script_init) fn is_unlinked_plug(fields: &Json, name: &str, class: &str) -> bool {
    field(fields, name).as_object().is_some_and(|plug| {
        plug.len() == 2
            && plug.get("$").and_then(Json::as_str) == Some(class)
            && plug
                .get("links")
                .and_then(Json::as_array)
                .is_some_and(Vec::is_empty)
    })
}

/// The authored build 104319 shape of an action without a payload: the node
/// header with no remote sync variables and two unlinked plugs. Every
/// `STU_E9694EFD` node in the target build has exactly this shape.
pub(in crate::script_init) fn is_bare_header_action(node: &Node) -> bool {
    const FIELDS: [&str; 8] = [
        crate::schema::fields::OWNER_WIRE_PARAM_B,
        crate::schema::fields::PRESENTER_BINDING_VAR,
        crate::schema::fields::GRAPH_FIELD_A2287776,
        crate::schema::fields::MINE_END_STATE_FIELD,
        crate::schema::fields::GRAPH_FIELD_AED90719,
        crate::schema::fields::ENCOUNTER_BINDING_FALLBACK,
        "m_inPlug",
        "m_outPlug",
    ];
    let header = |name, value| field(&node.fields, name).as_u64() == Some(value);
    node.state.is_none()
        && node.remote < 0
        && !node.server_only
        && node.fields.as_object().is_some_and(|fields| {
            fields.len() == FIELDS.len() && FIELDS.iter().all(|name| fields.contains_key(*name))
        })
        && header(crate::schema::fields::OWNER_WIRE_PARAM_B, 0)
        && header(crate::schema::fields::MINE_END_STATE_FIELD, 1)
        && header(crate::schema::fields::GRAPH_FIELD_A2287776, 0)
        && header(crate::schema::fields::GRAPH_FIELD_AED90719, 0)
        && field(&node.fields, crate::schema::fields::PRESENTER_BINDING_VAR).is_null()
        && field(
            &node.fields,
            crate::schema::fields::ENCOUNTER_BINDING_FALLBACK,
        )
        .is_null()
        && is_unlinked_plug(&node.fields, "m_inPlug", "STUStatescriptInputPlug")
        && is_unlinked_plug(&node.fields, "m_outPlug", "STUStatescriptOutputPlug")
}

pub(in crate::script_init) fn is_horizontal_velocity_clamp(node: &Node) -> bool {
    let [row] = array_field(&node.fields, crate::schema::fields::DEPLOYABLE_STEP_PARAM_B) else {
        return false;
    };
    is_local_velocity_action(node)
        && field(row, "$").as_str() == Some(crate::schema::classes::SHAPE_CLASS_20E18047)
        && script_expr::native_fields(
            row,
            &[
                crate::schema::fields::DEPLOYABLE_STEP_PARAM_A,
                "m_priority",
                crate::schema::fields::SHAPE_FIELD_8AD739CE,
                crate::schema::fields::SHAPE_FIELD_8213EB22,
            ],
        )
        && field(row, crate::schema::fields::DEPLOYABLE_STEP_PARAM_A).as_u64() == Some(1)
        && field(row, "m_priority").is_null()
        && !field(row, crate::schema::fields::SHAPE_FIELD_8AD739CE).is_null()
        && !field(row, crate::schema::fields::SHAPE_FIELD_8213EB22).is_null()
}

pub(in crate::script_init) fn is_vertical_velocity_impulse(node: &Node) -> bool {
    let [reset, impulse] =
        array_field(&node.fields, crate::schema::fields::DEPLOYABLE_STEP_PARAM_B)
    else {
        return false;
    };
    let is_row = |row: &Json, class: &str, selector: &str, index| {
        field(row, "$").as_str() == Some(class)
            && script_expr::native_fields(
                row,
                &[
                    selector,
                    "m_priority",
                    crate::schema::fields::SHAPE_FIELD_9B7A63EA,
                ],
            )
            && field(row, selector).as_u64() == Some(index)
            && field(row, "m_priority").is_null()
            && !field(row, crate::schema::fields::SHAPE_FIELD_9B7A63EA).is_null()
    };
    is_local_velocity_action(node)
        && node.runs_on_server()
        && is_row(
            reset,
            crate::schema::classes::HEALTH_MODIFIER_COND_A,
            crate::schema::fields::DEPLOYABLE_STEP_PARAM_A,
            2,
        )
        && is_row(
            impulse,
            crate::schema::classes::SHAPE_CLASS_4635C5E2,
            crate::schema::fields::EXPR_FIELD_CFEC5F76,
            1,
        )
}

pub(in crate::script_init) fn is_local_velocity_action(node: &Node) -> bool {
    let fields = &node.fields;
    node.state.is_none()
        && node.remote == -1
        && node.is_action()
        && !node.is_state()
        && script_expr::native_fields(
            fields,
            &[
                crate::schema::fields::ENCOUNTER_BINDING_FALLBACK,
                crate::schema::fields::PRESENTER_BINDING_VAR,
                crate::schema::fields::GRAPH_FIELD_A2287776,
                crate::schema::fields::GRAPH_FIELD_AED90719,
                crate::schema::fields::OWNER_WIRE_PARAM_B,
                crate::schema::fields::MINE_END_STATE_FIELD,
                crate::schema::fields::DEPLOYABLE_STEP_PARAM_B,
                "m_inPlug",
                "m_outPlug",
            ],
        )
        && field(fields, crate::schema::fields::ENCOUNTER_BINDING_FALLBACK).is_null()
        && field(fields, crate::schema::fields::PRESENTER_BINDING_VAR).is_null()
        && [
            crate::schema::fields::GRAPH_FIELD_A2287776,
            crate::schema::fields::GRAPH_FIELD_AED90719,
        ]
        .iter()
        .all(|name| {
            let value = field(fields, name);
            matches!(value, Json::Null | Json::Bool(false)) || value.as_u64() == Some(0)
        })
}

// Presentation state classes that resolve to the PC base State when not server-only.
pub(in crate::script_init) fn encounter_base_state_shape(node: &Node) -> bool {
    node.is_state()
        && !node.server_only
        && matches!(
            node.class.as_str(),
            crate::schema::classes::SHAPE_CLASS_87621906
                | crate::schema::classes::SHAPE_CLASS_0DB9E66B
                | crate::schema::classes::SHAPE_CLASS_200B27C5
                | crate::schema::classes::SHAPE_CLASS_AF1A4047
                | crate::schema::classes::SHAPE_CLASS_55F72184
                | crate::schema::classes::SHAPE_CLASS_E834E718
                | crate::schema::classes::SHAPE_CLASS_632B74B9
                | crate::schema::classes::ENEMY_ABILITY_ACTIVATION_STATE
                | crate::schema::classes::SHAPE_CLASS_D52B9026
                | crate::schema::classes::SHAPE_CLASS_724DFBC6
                | crate::schema::classes::SHAPE_CLASS_93088159
                | crate::schema::classes::SHAPE_CLASS_E0D2F3AA
                | crate::schema::classes::SHAPE_CLASS_B17E88C9
                | crate::schema::classes::SHAPE_CLASS_4531992F
                | crate::schema::classes::SHAPE_CLASS_F4BBA185
                | crate::schema::classes::SHAPE_CLASS_14611C1B
                | crate::schema::classes::SHAPE_CLASS_6A6BBB8D
                | crate::schema::classes::SHAPE_CLASS_918B3FA9
                | crate::schema::classes::SHAPE_CLASS_531AA630
                | crate::schema::classes::SHAPE_CLASS_76F3EAEF
        )
}

pub(in crate::script_init) fn is_health_capacity_pool(node: &Node) -> bool {
    node.is_networked()
        && field(&node.fields, crate::schema::fields::SHAPE_FIELD_CEAB19E8).is_null()
        && field(&node.fields, crate::schema::fields::SHAPE_FIELD_BCFDD2E9)
            .get("$")
            .and_then(Json::as_str)
            == Some("STUConfigVarDynamic")
        && field(&node.fields, "m_amount")
            .get("$")
            .and_then(Json::as_str)
            == Some("STUConfigVarDynamic")
        && field(
            field(&node.fields, "m_amount"),
            crate::schema::fields::MODIFIER_VALUE_EXPR,
        )
        .as_u64()
            == Some(1)
        && pool_kind(field(
            &node.fields,
            crate::schema::fields::EXPR_FIELD_7E8B666C,
        )) == Some(PoolKind::Health)
}

pub(in crate::script_init) fn is_client_subgraph_controller(graph: &Graph, node: &Node) -> bool {
    // The controller is replicated, but its specialized branch starts on the client.
    const BRANCH: &str = crate::schema::fields::SUBGRAPH_PLUG_WRAPPER;
    let plug = field(&node.fields, BRANCH);
    node.is_networked()
        && field(plug, "$").as_str() == Some(crate::schema::classes::SHAPE_CLASS_904BFCEC)
        && array_field(plug, "links").len() == 1
        && node
            .links(BRANCH)
            .next()
            .and_then(|(position, _)| graph.node(position?))
            .is_some_and(|target| target.client_only && !target.server_only)
}

pub(in crate::script_init) fn is_owner_movement_sampler(node: &Node) -> bool {
    node.is_networked()
        && node.remote == -1
        && [
            crate::schema::fields::SHAPE_FIELD_A10CC74B,
            crate::schema::fields::GRAPH_FIELD_0B1AA8CA,
            crate::schema::fields::SHAPE_FIELD_4F8F2F3F,
            crate::schema::fields::PRESENTER_BINDING_VAR,
            crate::schema::fields::ENCOUNTER_BINDING_FALLBACK,
        ]
        .iter()
        .all(|name| field(&node.fields, name).is_null())
        && MOVEMENT_BOOLEAN_OUTPUTS
            .iter()
            .all(|name| script_expr::lvalue(field(&node.fields, name)).is_ok())
}

pub(in crate::script_init) fn is_networked_for_code_synced(node: &Node) -> bool {
    node.is_networked()
        && node.remote >= 0
        && field(&node.fields, crate::schema::fields::SHAPE_FIELD_DC897C87).as_u64() == Some(1)
        && field(&node.fields, crate::schema::fields::SHAPE_FIELD_598E32D5).as_u64() == Some(0)
        && field(&node.fields, crate::schema::fields::SHAPE_FIELD_0582B0E4).as_u64() == Some(0)
        && field(&node.fields, crate::schema::fields::GRAPH_FIELD_0B1AA8CA).is_null()
        && field(&node.fields, "m_values")
            .as_array()
            .is_some_and(|values| {
                !values.is_empty()
                    && values.iter().all(|value| {
                        field(value, "$").as_str() == Some("STUStatescriptForCodeValue")
                            && field(field(value, "m_value"), "$").as_str().is_some()
                    })
            })
}

pub(in crate::script_init) fn is_base_health_pool(node: &Node) -> bool {
    let config = |name| field(&node.fields, name);
    let is_owner =
        |value| script_expr::native_shape(value, crate::schema::classes::TARGET_ARRAY_FILTER, None);
    let flag = |name, expected| {
        let value = config(name);
        script_expr::native_shape(value, "STUConfigVarBool", Some("m_value"))
            && match field(value, "m_value") {
                Json::Bool(flag) => *flag == expected,
                Json::Number(flag) => flag.as_u64() == Some(u64::from(expected)),
                _ => false,
            }
    };
    let source = config(crate::schema::fields::EXPR_FIELD_69A20070);
    node.is_networked()
        && [
            crate::schema::fields::EXPR_FIELD_7BE02F89,
            crate::schema::fields::SHAPE_FIELD_C99FAFDD,
            crate::schema::fields::SHAPE_FIELD_FF79E783,
            crate::schema::fields::SHAPE_FIELD_AF1104D0,
            crate::schema::fields::SHAPE_FIELD_BFA825EA,
        ]
        .into_iter()
        .all(|name| config(name).is_null())
        && pool_kind(config(crate::schema::fields::EXPR_FIELD_7E8B666C)).is_some()
        && is_owner(config(crate::schema::fields::PROXIMITY_PARAM_C))
        && script_expr::native_shape(
            source,
            crate::schema::classes::SHAPE_CLASS_FEDD683C,
            Some("m_entity"),
        )
        && is_owner(field(source, "m_entity"))
        && (config(crate::schema::fields::SHAPE_FIELD_4895B8B6).is_null()
            || flag(crate::schema::fields::SHAPE_FIELD_4895B8B6, true))
        && flag(crate::schema::fields::SHAPE_FIELD_64839023, false)
        && flag(crate::schema::fields::SHAPE_FIELD_0E8A5C8E, false)
        && (config(crate::schema::fields::SHAPE_FIELD_CEAB19E8).is_null()
            || matches!(
                script_expr::lvalue(config(crate::schema::fields::SHAPE_FIELD_CEAB19E8)),
                Ok(Some(_))
            ))
}

pub(in crate::script_init) fn named_temporary_pool(
    node: &Node,
    raw: u16,
) -> Option<(PoolKind, u64)> {
    let config = |name| field(&node.fields, name);
    let flag = |name, enabled| {
        let value = config(name);
        script_expr::native_shape(value, "STUConfigVarBool", Some("m_value"))
            && (field(value, "m_value").as_bool() == Some(enabled)
                || field(value, "m_value").as_u64() == Some(u64::from(enabled)))
    };
    let source = config(crate::schema::fields::EXPR_FIELD_69A20070);
    let kind = pool_kind(config(crate::schema::fields::EXPR_FIELD_7E8B666C))?;
    if !matches!(kind, PoolKind::Shields | PoolKind::Armour)
        || !node.is_networked()
        || node.state != Some(raw)
        || !node.is_state()
        || node.is_action()
        || !flag(crate::schema::fields::SHAPE_FIELD_0E8A5C8E, true)
        || !flag(crate::schema::fields::SHAPE_FIELD_64839023, false)
        || !is_self_target(node, crate::schema::fields::PROXIMITY_PARAM_C)
        || !script_expr::native_shape(
            source,
            crate::schema::classes::SHAPE_CLASS_FEDD683C,
            Some("m_entity"),
        )
        || !script_expr::native_shape(
            field(source, "m_entity"),
            crate::schema::classes::TARGET_ARRAY_FILTER,
            None,
        )
        || ![
            crate::schema::fields::SHAPE_FIELD_4895B8B6,
            crate::schema::fields::SHAPE_FIELD_FF79E783,
            crate::schema::fields::SHAPE_FIELD_AF1104D0,
            crate::schema::fields::SHAPE_FIELD_BFA825EA,
        ]
        .into_iter()
        .all(|name| config(name).is_null())
        || (kind != PoolKind::Armour
            && !config(crate::schema::fields::SHAPE_FIELD_BCFDD2E9).is_null())
        || ![
            crate::schema::fields::SHAPE_FIELD_CEAB19E8,
            crate::schema::fields::SHAPE_FIELD_C99FAFDD,
        ]
        .into_iter()
        .all(|name| {
            config(name).is_null()
                || matches!(
                    script_expr::lvalue(config(name)),
                    Ok(Some(Variable {
                        scope: Scope::Instance,
                        ..
                    }))
                )
        })
        || !node.fields.as_object()?.iter().all(|(name, value)| {
            value.is_null()
                || matches!(
                    name.as_str(),
                    crate::schema::fields::PROXIMITY_PARAM_C
                        | crate::schema::fields::EXPR_FIELD_69A20070
                        | crate::schema::fields::EXPR_FIELD_7E8B666C
                        | crate::schema::fields::EXPR_FIELD_7BE02F89
                        | crate::schema::fields::SHAPE_FIELD_0E8A5C8E
                        | crate::schema::fields::SHAPE_FIELD_64839023
                        | "m_amount"
                        | crate::schema::fields::SHAPE_FIELD_BCFDD2E9
                        | crate::schema::fields::SHAPE_FIELD_CEAB19E8
                        | crate::schema::fields::SHAPE_FIELD_C99FAFDD
                        | crate::schema::fields::GRAPH_FIELD_A2287776
                        | crate::schema::fields::GRAPH_FIELD_AED90719
                        | crate::schema::fields::OWNER_WIRE_PARAM_B
                        | crate::schema::fields::MINE_END_STATE_FIELD
                        | crate::schema::fields::PRESENTER_BINDING_VAR
                        | crate::schema::fields::ENCOUNTER_BINDING_FALLBACK
                        | crate::schema::fields::PROJECTILE_CONTROLLER_LINK
                        | "m_beginPlug"
                        | "m_onBeginPlug"
                        | "m_onEndPlug"
                        | "m_onAbortPlug"
                        | "m_onFinishedPlug"
                        | "m_subgraphPlug"
                )
        })
    {
        return None;
    }
    Some((
        kind,
        script_expr::named_shield_identifier(config(crate::schema::fields::EXPR_FIELD_7BE02F89))?,
    ))
}

pub(in crate::script_init) fn is_wave_health_pool(node: &Node) -> bool {
    let config = |name| field(&node.fields, name);
    let amount = config("m_amount");
    let source = field(amount, crate::schema::fields::CART_TRACKING_PARAM_B);
    let pool_source = config(crate::schema::fields::EXPR_FIELD_69A20070);
    node.is_networked()
        && pool_kind(config(crate::schema::fields::EXPR_FIELD_7E8B666C)) == Some(PoolKind::Health)
        && script_expr::native_shape(
            pool_source,
            crate::schema::classes::SHAPE_CLASS_FEDD683C,
            Some("m_entity"),
        )
        && script_expr::native_shape(
            field(pool_source, "m_entity"),
            crate::schema::classes::TARGET_ARRAY_FILTER,
            None,
        )
        && [
            crate::schema::fields::SHAPE_FIELD_64839023,
            crate::schema::fields::SHAPE_FIELD_0E8A5C8E,
        ]
        .into_iter()
        .all(|name| {
            let value = config(name);
            script_expr::native_shape(value, "STUConfigVarBool", Some("m_value"))
                && (matches!(field(value, "m_value"), Json::Bool(false))
                    || field(value, "m_value").as_u64() == Some(0))
        })
        && [
            crate::schema::fields::EXPR_FIELD_7BE02F89,
            crate::schema::fields::SHAPE_FIELD_BCFDD2E9,
            crate::schema::fields::SHAPE_FIELD_4895B8B6,
            crate::schema::fields::SHAPE_FIELD_CEAB19E8,
            crate::schema::fields::SHAPE_FIELD_C99FAFDD,
            crate::schema::fields::SHAPE_FIELD_FF79E783,
            crate::schema::fields::SHAPE_FIELD_AF1104D0,
            crate::schema::fields::SHAPE_FIELD_BFA825EA,
        ]
        .into_iter()
        .all(|name| config(name).is_null())
        && field(amount, "$").as_str() == Some(crate::schema::classes::EXPR_CLASS_4BD39CFD)
        && script_expr::native_fields(
            amount,
            &[crate::schema::fields::CART_TRACKING_PARAM_B, "m_index"],
        )
        && script_expr::dynamic(field(amount, "m_index"))
            == Ok(Some(Variable {
                scope: Scope::Instance,
                id: 9948,
            }))
        && script_expr::native_shape(
            source,
            crate::schema::classes::CONFIG_VAR_ENTITY_REF,
            Some("m_configVars"),
        )
        && array_field(source, "m_configVars").len() == 4
        && array_field(source, "m_configVars").iter().all(|value| {
            script_expr::native_shape(value, "STUConfigVarInt", Some("m_value"))
                && field(value, "m_value").as_u64().is_some()
        })
}

pub(in crate::script_init) fn pool_kind(value: &Json) -> Option<PoolKind> {
    match value.as_u64()? {
        0 => Some(PoolKind::Health),
        1 => Some(PoolKind::Armour),
        2 => Some(PoolKind::Shields),
        _ => None,
    }
}

pub(in crate::script_init) fn pool_number(value: Value) -> Option<f64> {
    match value {
        Value::Float(amount) => Some(amount),
        Value::Integer(amount) => Some(amount as f64),
        _ => None,
    }
}

pub(in crate::script_init) fn ability_is_stacked(node: &Node) -> bool {
    !field(&node.fields, "m_out_StackVar").is_null()
        && !field(&node.fields, crate::schema::fields::SHAPE_FIELD_5E561E77).is_null()
}

pub(in crate::script_init) fn configured(node: &Node, name: &str) -> bool {
    match field(&node.fields, name) {
        Json::Null | Json::Bool(false) => false,
        Json::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        Json::String(value) => !value.is_empty(),
        Json::Array(value) => !value.is_empty(),
        Json::Object(value) => !value.is_empty(),
        Json::Bool(true) => true,
    }
}

pub(in crate::script_init) fn field<'a>(fields: &'a Json, name: &str) -> &'a Json {
    fields.get(name).unwrap_or(&Json::Null)
}

pub(in crate::script_init) fn array_field<'a>(fields: &'a Json, name: &str) -> &'a [Json] {
    field(fields, name).as_array().map_or(&[], Vec::as_slice)
}

pub(in crate::script_init) fn raw_indices(values: &[Json]) -> impl Iterator<Item = u16> + '_ {
    values
        .iter()
        .filter_map(|value| u16::try_from(value.as_u64()?).ok())
}

pub(in crate::script_init) fn case_path(case: Option<usize>) -> String {
    case.map_or_else(
        || crate::schema::fields::CONTROL_HUD_ROTATION_PLUG.into(),
        |index| {
            format!(
                "{}[{index}]",
                crate::schema::fields::OBJECTIVE_HEADING_ASSET
            )
        },
    )
}

pub(in crate::script_init) fn branch_path(branch: bool) -> &'static str {
    if branch {
        "m_trueSubgraphPlug"
    } else {
        "m_falseSubgraphPlug"
    }
}

pub(in crate::script_init) fn array_insertion_index(mut value: &Value) -> i32 {
    while let Value::Array(items) = value {
        let Some(first) = items.first() else {
            return -1;
        };
        value = first;
    }
    match value {
        Value::Null => 0,
        Value::Bool(value) => i32::from(*value),
        Value::Integer(value) => *value as i32,
        Value::Float(value) => {
            let value = *value as f32;
            let rounded = (if value < 0.0 {
                value - 0.5
            } else {
                value + 0.5
            })
            .trunc();
            if rounded.is_finite() && (-2147483648.0..2147483648.0).contains(&f64::from(rounded)) {
                rounded as i32
            } else {
                i32::MIN
            }
        }
        _ => -1,
    }
}

pub(in crate::script_init) fn same(a: &Value, b: &Value) -> bool {
    a == b || matches!((a, b), (Value::Float(a), Value::Float(b)) if a.is_nan() && b.is_nan())
}

pub(in crate::script_init) fn source_key(instance: u16, variable: Variable) -> VarKey {
    match variable.scope {
        Scope::Instance => VarKey::Instance(instance, variable.id),
        Scope::Entity => VarKey::Entity(variable.id),
    }
}

pub(in crate::script_init) fn stored(snapshot: &Snapshot, key: VarKey) -> Value {
    match key {
        VarKey::Entity(id) => snapshot.variables.get(&id),
        VarKey::Instance(instance, id) => snapshot
            .instances
            .get(&instance)
            .and_then(|instance| instance.variables.get(&id)),
    }
    .cloned()
    .unwrap_or(Value::Null)
}

pub(in crate::script_init) fn shot_delay(ordinal: u32, rate: f64) -> u64 {
    ((f64::from(ordinal) / rate) as f32 * 1000.0).round() as u64
}

pub(in crate::script_init) fn chase_value(value: &Value) -> Value {
    match value {
        Value::Vector(_) => value.clone(),
        _ => Value::Float(script_expr::to_float(value)),
    }
}

pub(in crate::script_init) fn chase_vector(value: Value) -> [f64; 3] {
    match value {
        Value::Vector(vector) => vector,
        _ => [script_expr::to_float(&value), 0.0, 0.0],
    }
}

pub(in crate::script_init) fn chase_lerp(current: Value, destination: Value, share: f64) -> Value {
    let interpolate = |from: f64, to: f64| f64::from((from + (to - from) * share) as f32);
    if let (Value::Float(current), Value::Float(destination)) = (&current, &destination) {
        return Value::Float(interpolate(*current, *destination));
    }
    let current = chase_vector(current);
    let destination = chase_vector(destination);
    Value::Vector(std::array::from_fn(|axis| {
        interpolate(current[axis], destination[axis])
    }))
}

pub(in crate::script_init) fn chase_step(
    current: Value,
    destination: Value,
    step: f64,
) -> (Value, bool) {
    if let (Value::Float(current), Value::Float(destination)) = (&current, &destination) {
        let delta = f64::from((*destination - *current) as f32);
        return if delta.abs() <= step {
            (Value::Float(*destination), true)
        } else {
            let next = *current + if delta > 0.0 { step } else { -step };
            (Value::Float(f64::from(next as f32)), false)
        };
    }
    let current = chase_vector(current);
    let destination = chase_vector(destination);
    let delta: [f64; 3] =
        std::array::from_fn(|axis| f64::from((destination[axis] - current[axis]) as f32));
    let length = f64::from((delta.iter().map(|value| value * value).sum::<f64>().sqrt()) as f32);
    if length <= step {
        (Value::Vector(destination), true)
    } else {
        let next = std::array::from_fn(|axis| {
            f64::from((current[axis] + delta[axis] * step / length) as f32)
        });
        (Value::Vector(next), false)
    }
}

pub(in crate::script_init) fn is_parent_owned_timed_graph(node: &Node) -> bool {
    field(&node.fields, crate::schema::fields::SHAPE_FIELD_ED97A97C).is_null()
        && is_parent_owned_graph(node)
}

pub(in crate::script_init) fn parent_owned_graph_duration(node: &Node) -> Option<&Json> {
    if node.class != crate::schema::classes::SHAPE_CLASS_54FEB21C {
        return None;
    }
    let duration = field(&node.fields, crate::schema::fields::SHAPE_FIELD_ED97A97C);
    ((duration.get("$").and_then(Json::as_str) == Some("STUConfigVarFloat")
        && duration
            .get("m_value")
            .and_then(Json::as_f64)
            .is_some_and(f64::is_finite)
        || script_expr::dynamic(duration).is_ok_and(|v| v.is_some()))
        && is_parent_owned_graph(node))
    .then_some(duration)
}

pub(in crate::script_init) fn is_parent_owned_graph(node: &Node) -> bool {
    let has_no_finish_operand = [
        crate::schema::fields::SHAPE_FIELD_7C8AD485,
        crate::schema::fields::SHAPE_FIELD_C7A42E2A,
        crate::schema::fields::SHAPE_FIELD_F8CE386A,
        crate::schema::fields::SHAPE_FIELD_C46403A5,
    ]
    .iter()
    .all(|name| field(&node.fields, name).is_null());
    let alternate = field(&node.fields, crate::schema::fields::SHAPE_FIELD_E5790891);
    let has_no_alternate = alternate.is_null()
        || (alternate.is_object()
            && matches!(
                alternate.get("$").and_then(Json::as_str),
                Some(
                    "Plug"
                        | "STUStatescriptOutputPlug"
                        | crate::schema::classes::SHAPE_CLASS_904BFCEC
                )
            )
            && alternate.as_object().is_some_and(|fields| {
                fields.keys().all(|name| {
                    matches!(
                        name.as_str(),
                        "$" | "links" | crate::schema::fields::SUBGRAPH_PLUG_GRAPH
                    )
                })
            })
            && alternate
                .get("links")
                .is_some_and(|value| value.as_array().is_some_and(Vec::is_empty))
            && alternate
                .get(crate::schema::fields::SUBGRAPH_PLUG_GRAPH)
                .is_none_or(|value| {
                    value.is_null() || value.as_array().is_some_and(Vec::is_empty)
                }));
    has_no_finish_operand && has_no_alternate
}
