//! Authored node-shape predicates and StateScript value conversion helpers.

use serde_json::Value as Json;

use crate::{
    script_expr::{self, Scope, Variable},
    script_graph::{Graph, Node, asset_guid, message_parameter_id},
    script_runtime::{BOSS_CAMERA, POST_MATCH_PHASE, PoolKind, RESULT_SUMMARY},
    script_wire::Value,
};

use super::{
    MOVEMENT_BOOLEAN_OUTPUTS,
    machine::{RegisteredClass, RegisteredState, VarKey},
    types::Snapshot,
};

/// Find the equipped voice slot in the pulse's authored client fallback.
pub(super) fn equipped_voice_pulse_slot<'a>(graph: &'a Graph, pulse: &Node) -> Option<&'a Json> {
    let single_link = |node: &Node, path| {
        let mut links = node.links(path);
        let (position, "m_inPlug") = links.next()? else {
            return None;
        };
        let target = graph.node(position?)?;
        (links.next().is_none() && target.client_only).then_some(target)
    };
    let filter = single_link(pulse, crate::schema::fields::SHAPE_FIELD_B6A27F9A)?;
    let condition = filter.field("m_condition")?;
    if filter.class != crate::schema::classes::CONDITION_PREDICATE_WRAPPER
        || !script_expr::native_shape(
            condition,
            crate::schema::classes::SHAPE_CLASS_7F6B4BDE,
            Some("m_entity"),
        )
        || !script_expr::native_shape(
            field(condition, "m_entity"),
            crate::schema::classes::TARGET_ARRAY_FILTER,
            None,
        )
    {
        return None;
    }
    let assignment = single_link(filter, "m_falsePlug")?;
    let effect = assignment.field("m_value")?;
    let own_controller = |target| {
        script_expr::native_shape(
            target,
            crate::schema::classes::EXPR_CLASS_F7262B36,
            Some(crate::schema::fields::EXPR_FIELD_801B298F),
        ) && script_expr::native_shape(
            field(target, crate::schema::fields::EXPR_FIELD_801B298F),
            crate::schema::classes::TARGET_ARRAY_FILTER,
            None,
        )
    };
    if assignment.class != "STUStatescriptActionSetVar"
        || !script_expr::native_fields(effect, &["m_hero", "m_target", "m_slot", "m_resourceKey"])
        || field(effect, "$").as_str() != Some(crate::schema::classes::SHAPE_CLASS_2977339D)
        || !field(effect, "m_resourceKey").is_null()
        || !own_controller(field(effect, "m_target"))
    {
        return None;
    }
    let hero = field(effect, "m_hero");
    if !script_expr::native_fields(hero, &["m_entity", "m_resourceKey"])
        || field(hero, "$").as_str() != Some(crate::schema::classes::EXPR_CLASS_93DCDDFD)
        || !field(hero, "m_resourceKey").is_null()
        || !own_controller(field(hero, "m_entity"))
    {
        return None;
    }
    effect.get("m_slot")
}

pub(super) fn participant_filter(node: &Node) -> Option<&Json> {
    let filter = field(&node.fields, "m_filter");
    (filter.get("$").and_then(Json::as_str) == Some("STUConfigVarFilter")
        && [
            crate::schema::fields::ENTITY_FILTER_OWNER_MODE,
            crate::schema::fields::ENTITY_FILTER_SORT,
            crate::schema::fields::ENTITY_FILTER_MAX_RANGE,
        ]
        .iter()
        .all(|name| field(&node.fields, name).is_null()))
    .then_some(filter)
}

pub(super) fn placement_collection_tag(node: &Node) -> Option<u64> {
    if !field(
        &node.fields,
        crate::schema::fields::ENTITY_FILTER_OWNER_MODE,
    )
    .is_null()
    {
        return None;
    }
    script_expr::target_tag_config(static_target_operand(node)?).filter(|&tag| tag != 0)
}

pub(super) fn dynamic_placement_collection(node: &Node) -> Option<&Json> {
    let operand = static_target_operand(node)?;
    (field(&node.fields, crate::schema::fields::ENTITY_FILTER_SORT).is_null()
        && field(operand, "$").as_str() == Some(crate::schema::classes::DEPLOYABLE_HEALTH_DESC))
    .then_some(operand)
}

pub(super) fn scene_placement_collection(node: &Node) -> Option<&Json> {
    let operand = static_target_operand(node)?;
    (field(&node.fields, crate::schema::fields::ENTITY_FILTER_SORT).is_null()
        && (script_expr::dynamic(operand).is_ok_and(|variable| variable.is_some())
            || script_expr::target_tag_config(operand).is_some_and(|tag| tag != 0)))
    .then_some(operand)
}

pub(super) fn excluded_target_tags(node: &Node) -> Option<(u64, u64)> {
    if !field(&node.fields, "m_filter").is_null()
        || !field(&node.fields, crate::schema::fields::ENTITY_FILTER_SORT).is_null()
    {
        return None;
    }
    let tag = script_expr::target_tag_config(field(
        &node.fields,
        crate::schema::fields::ENTITY_FILTER_OWNER_MODE,
    ))
    .filter(|&tag| tag != 0)?;
    let excluded = script_expr::target_tag_config(field(
        &node.fields,
        crate::schema::fields::ENTITY_FILTER_MAX_RANGE,
    ))
    .filter(|&tag| tag != 0)?;
    Some((tag, excluded))
}

pub(super) fn required_target_operands(node: &Node) -> Option<(&Json, &Json)> {
    let fields = &node.fields;
    let primary = field(fields, crate::schema::fields::ENTITY_FILTER_OWNER_MODE);
    let required = field(fields, crate::schema::fields::ENTITY_FILTER_SORT);
    (!primary.is_null()
        && !required.is_null()
        && field(fields, "m_filter").is_null()
        && field(fields, crate::schema::fields::ENTITY_FILTER_MAX_RANGE).is_null())
    .then_some((primary, required))
}

pub(super) fn static_target_operand(node: &Node) -> Option<&Json> {
    if !field(&node.fields, "m_filter").is_null()
        || !field(&node.fields, crate::schema::fields::ENTITY_FILTER_MAX_RANGE).is_null()
    {
        return None;
    }
    let primary = field(
        &node.fields,
        crate::schema::fields::ENTITY_FILTER_OWNER_MODE,
    );
    let required = field(&node.fields, crate::schema::fields::ENTITY_FILTER_SORT);
    match (primary.is_null(), required.is_null()) {
        (false, true) => Some(primary),
        (true, false) => Some(required),
        _ => None,
    }
}

pub(super) fn is_entry(node: &Node) -> bool {
    matches!(
        node.class.as_str(),
        "STUStatescriptEntry" | crate::schema::classes::SHAPE_CLASS_571CC72E
    )
}

pub(super) fn registered_state(graph: &Graph, node: &Node) -> Option<RegisteredState> {
    registered_state_for_subject(graph, node, false)
}

pub(super) fn registered_state_for_subject(
    graph: &Graph,
    node: &Node,
    rigid: bool,
) -> Option<RegisteredState> {
    let linked_state = node.class == crate::schema::classes::PVE_WAVE_TRIGGER;
    if !node.runs_on_server() || (!node.is_networked() && !linked_state) {
        return None;
    }
    let fields = &node.fields;
    let flag = |name, expected| {
        let config = field(fields, name);
        script_expr::native_shape(config, "STUConfigVarBool", Some("m_value"))
            && (field(config, "m_value").as_bool() == Some(expected)
                || field(config, "m_value").as_u64() == Some(u64::from(expected)))
    };
    let has_raw_state_slot = || {
        node.is_state()
            && !node.is_action()
            && node
                .state
                .and_then(|slot| graph.state(usize::from(slot)))
                .is_some_and(|linked| linked.pos == node.pos)
    };
    let has_local_state_slot = || node.remote == -1 && has_raw_state_slot();
    let has_remote_state_slot = || {
        has_raw_state_slot()
            && usize::try_from(node.remote)
                .ok()
                .and_then(|slot| graph.remote_node(slot))
                .is_some_and(|linked| linked.pos == node.pos)
    };
    // The static form has only the protected-entity rule. The phase-ability form
    // (`m_7E42F868=1, m_D82DB14B=1, m_DFD8E2EA=1`, e.g. Moira Fade) also suppresses
    // the actor model while active so it cannot be targeted or damaged.
    let suppresses_model = node.class == crate::schema::classes::PRESENTER_MODEL_ATTACHMENT
        && has_remote_state_slot()
        && flag(crate::schema::fields::PET_ATTACH_PARAM_C, true)
        && (registered_state_fields(node, crate::schema::fields::PET_ATTACH_PARAM_C)
            || (flag(crate::schema::fields::PLAYER_ABILITY_SCALAR_B, true)
                && flag(crate::schema::fields::SHAPE_FIELD_DFD8E2EA, true)));
    let class = match node.class.as_str() {
        crate::schema::classes::SHAPE_CLASS_9935FBC8
            if has_remote_state_slot()
                && (captured_aim_lock_shape(node) || cinematic_aim_lock_shape(node)) =>
        {
            RegisteredClass::CinematicAim
        }
        // The native begin/end pair maintains one ordered list per class.
        // Both authored type values use the same registration and link codec.
        crate::schema::classes::PVE_WAVE_TRIGGER
            if has_local_state_slot()
                && matches!(field(&node.fields, "m_type").as_u64(), Some(0 | 1)) =>
        {
            RegisteredClass::State9028E035
        }
        // CBAD60/CBADC0 use the shared linked-state registry. The client
        // resolves its authored blend tree and level from the active chain.
        crate::schema::classes::SHAPE_CLASS_A875CA49 if has_remote_state_slot() => {
            RegisteredClass::AnimationBlendTree
        }
        crate::schema::classes::SHAPE_CLASS_43994F1B
        | crate::schema::classes::SHAPE_CLASS_93B8758C
            if has_local_state_slot() =>
        {
            resource_free_linked_class(node)?
        }
        crate::schema::classes::PRESENTER_MODEL_ATTACHMENT if suppresses_model => {
            RegisteredClass::EntityControl
        }
        crate::schema::classes::PRESENTER_MODEL_ATTACHMENT
            if has_remote_state_slot() && is_projected_model_control(node) =>
        {
            RegisteredClass::EntityControl
        }
        crate::schema::classes::PRESENTER_MODEL_ATTACHMENT
            if !node.server_only
                && has_remote_state_slot()
                && (flag(crate::schema::fields::SHAPE_FIELD_381879C1, true)
                    || flag(crate::schema::fields::SHAPE_FIELD_381879C1, false)
                    || (field(fields, crate::schema::fields::SHAPE_FIELD_381879C1).is_null()
                        && flag(crate::schema::fields::PLAYER_ABILITY_SCALAR_B, true)
                        && flag(crate::schema::fields::SHAPE_FIELD_DFD8E2EA, false)))
                && flag(crate::schema::fields::PET_ATTACH_PARAM_C, true)
                && (field(fields, crate::schema::fields::SHAPE_FIELD_069FD7A5).is_null()
                    || script_expr::native_shape(
                        field(fields, crate::schema::fields::SHAPE_FIELD_069FD7A5),
                        "STUConfigVarFloat",
                        Some("m_value"),
                    ))
                && registered_state_fields_with(
                    node,
                    &[
                        crate::schema::fields::SHAPE_FIELD_069FD7A5,
                        crate::schema::fields::SHAPE_FIELD_381879C1,
                        crate::schema::fields::SHAPE_FIELD_3C443404,
                        crate::schema::fields::SHAPE_FIELD_72FD7742,
                        crate::schema::fields::PET_ATTACH_PARAM_C,
                        crate::schema::fields::PRESENTER_BINDING_VAR,
                        crate::schema::fields::ENCOUNTER_BINDING_FALLBACK,
                        crate::schema::fields::SHAPE_FIELD_C3E68133,
                        crate::schema::fields::PLAYER_ABILITY_SCALAR_B,
                        crate::schema::fields::SHAPE_FIELD_DFD8E2EA,
                    ],
                ) =>
        {
            RegisteredClass::EntityControl
        }
        // The rigid variant registers a replicated control state. Its begin
        // plug supplies the motion action. It has no encounter-model claim.
        crate::schema::classes::PRESENTER_MODEL_ATTACHMENT
            if rigid
                && !node.server_only
                && has_remote_state_slot()
                && flag(crate::schema::fields::SHAPE_FIELD_381879C1, true)
                && flag(crate::schema::fields::PET_ATTACH_PARAM_C, true)
                && flag(crate::schema::fields::SHAPE_FIELD_DFD8E2EA, false)
                && flag(crate::schema::fields::SHAPE_FIELD_6771D268, true)
                && registered_state_fields_with(
                    node,
                    &[
                        crate::schema::fields::SHAPE_FIELD_381879C1,
                        crate::schema::fields::PET_ATTACH_PARAM_C,
                        crate::schema::fields::SHAPE_FIELD_DFD8E2EA,
                        crate::schema::fields::SHAPE_FIELD_6771D268,
                    ],
                ) =>
        {
            RegisteredClass::EntityControl
        }
        crate::schema::classes::PRESENTER_MODEL_ATTACHMENT if has_remote_state_slot() => {
            if !flag(crate::schema::fields::PET_ATTACH_PARAM_C, false)
                || !flag(crate::schema::fields::PLAYER_ABILITY_SCALAR_B, false)
                || [
                    crate::schema::fields::SHAPE_FIELD_069FD7A5,
                    crate::schema::fields::SHAPE_FIELD_72FD7742,
                    crate::schema::fields::SHAPE_FIELD_381879C1,
                    crate::schema::fields::SHAPE_FIELD_C3E68133,
                    crate::schema::fields::SHAPE_FIELD_3C443404,
                    crate::schema::fields::SHAPE_FIELD_DFD8E2EA,
                    crate::schema::fields::SHAPE_FIELD_6771D268,
                ]
                .iter()
                .any(|name| !field(fields, name).is_null())
            {
                return None;
            }
            RegisteredClass::EntityControl
        }
        _ => return None,
    };
    Some(RegisteredState {
        class,
        server_only: node.server_only,
        suppresses_model,
    })
}

fn resource_free_linked_class(node: &Node) -> Option<RegisteredClass> {
    let (resource, class) = match node.class.as_str() {
        crate::schema::classes::SHAPE_CLASS_43994F1B => {
            ("m_contactSet", RegisteredClass::State43994F1B)
        }
        crate::schema::classes::SHAPE_CLASS_93B8758C => (
            crate::schema::fields::SHAPE_FIELD_A5B7A147,
            RegisteredClass::State93B8758C,
        ),
        _ => return None,
    };
    // Native records 1122/1121 share the registered-state lifecycle.
    // A configured contact or material resource requires a separate host effect.
    (is_self_target(node, crate::schema::fields::SHAPE_FIELD_4A5CA514)
        && field(&node.fields, resource).is_null()
        && registered_state_fields(node, crate::schema::fields::SHAPE_FIELD_4A5CA514))
    .then_some(class)
}

fn registered_state_fields(node: &Node, operand: &str) -> bool {
    registered_state_fields_with(node, &[operand])
}

fn registered_state_fields_with(node: &Node, operands: &[&str]) -> bool {
    node.fields.as_object().is_some_and(|fields| {
        fields.iter().all(|(name, value)| {
            value.is_null()
                || operands.contains(&name.as_str())
                || match name.as_str() {
                    crate::schema::fields::GRAPH_FIELD_0B1AA8CA
                    | "m_beginPlug"
                    | crate::schema::fields::PROJECTILE_CONTROLLER_LINK
                    | "m_onBeginPlug"
                    | "m_onEndPlug"
                    | "m_subgraphPlug" => true,
                    crate::schema::fields::GRAPH_FIELD_A2287776
                    | crate::schema::fields::GRAPH_FIELD_AED90719
                    | crate::schema::fields::MINE_END_STATE_FIELD => {
                        value.as_bool() == Some(false) || value.as_u64() == Some(0)
                    }
                    crate::schema::fields::OWNER_WIRE_PARAM_B => {
                        value.as_bool() == Some(true) || value.as_u64() == Some(1)
                    }
                    _ => false,
                }
        })
    })
}

fn is_projected_model_control(node: &Node) -> bool {
    let fields = &node.fields;
    let first = field(fields, crate::schema::fields::SHAPE_FIELD_381879C1);
    let second = field(fields, crate::schema::fields::PET_ATTACH_PARAM_C);
    let literal = |name, value| {
        let config = field(fields, name);
        script_expr::native_shape(config, "STUConfigVarBool", Some("m_value"))
            && field(config, "m_value").as_u64() == Some(value)
    };
    if node.server_only || first != second {
        return false;
    }
    // The synchronized scene-model states carry their viewer condition in the
    // client graph and declare the instance variables needed to evaluate it.
    (literal(crate::schema::fields::SHAPE_FIELD_381879C1, 1)
        && literal(crate::schema::fields::PLAYER_ABILITY_SCALAR_B, 1)
        && literal(crate::schema::fields::SHAPE_FIELD_DFD8E2EA, 0)
        && registered_state_fields_with(
            node,
            &[
                crate::schema::fields::SHAPE_FIELD_381879C1,
                crate::schema::fields::PET_ATTACH_PARAM_C,
                crate::schema::fields::PLAYER_ABILITY_SCALAR_B,
                crate::schema::fields::SHAPE_FIELD_DFD8E2EA,
            ],
        ))
        || (field(first, "$").as_str() == Some(crate::schema::classes::DEPLOYABLE_HEALTH_DESC)
            && first
                .get("m_configVars")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|configs| {
                    configs.iter().any(|config| {
                        script_expr::native_shape(
                            config,
                            crate::schema::classes::SHAPE_CLASS_4E59CD2E,
                            None,
                        )
                    })
                })
            && field(fields, crate::schema::fields::ENCOUNTER_BINDING_FALLBACK)
                .as_array()
                .is_some_and(|vars| !vars.is_empty())
            && field(fields, crate::schema::fields::PRESENTER_BINDING_VAR)
                == field(fields, crate::schema::fields::ENCOUNTER_BINDING_FALLBACK)
            && registered_state_fields_with(
                node,
                &[
                    crate::schema::fields::SHAPE_FIELD_381879C1,
                    crate::schema::fields::PET_ATTACH_PARAM_C,
                    crate::schema::fields::ENCOUNTER_BINDING_FALLBACK,
                    crate::schema::fields::PRESENTER_BINDING_VAR,
                ],
            ))
}

pub(super) fn captured_aim_lock_shape(node: &Node) -> bool {
    let fields = &node.fields;
    field(fields, crate::schema::fields::MODIFY_HEALTH_TYPE).as_u64() == Some(1)
        && field(fields, crate::schema::fields::SHAPE_FIELD_4BE66EFF).is_null()
        && [
            crate::schema::fields::SHAPE_FIELD_A53161C8,
            crate::schema::fields::SHAPE_FIELD_AB37A892,
        ]
        .iter()
        .all(|name| {
            matches!(script_expr::dynamic(field(fields,name)), Ok(Some(variable))
                if variable.scope == Scope::Instance)
        })
        && [
            crate::schema::fields::SHAPE_FIELD_C33684DE,
            crate::schema::fields::SHAPE_FIELD_8FA7FF85,
            crate::schema::fields::SHAPE_FIELD_D6119DFB,
            crate::schema::fields::SHAPE_FIELD_83221709,
        ]
        .iter()
        .all(|name| {
            let config = field(fields, name);
            script_expr::native_shape(config, "STUConfigVarInt", Some("m_value"))
                && field(config, "m_value").as_i64() == Some(0)
        })
}

pub(super) fn cinematic_aim_lock_shape(node: &Node) -> bool {
    let fields = &node.fields;
    let self_angle = |name, class| {
        let config = field(fields, name);
        script_expr::native_shape(config, class, Some("m_entity"))
            && script_expr::native_shape(
                field(config, "m_entity"),
                crate::schema::classes::TARGET_ARRAY_FILTER,
                None,
            )
    };
    field(fields, crate::schema::fields::MODIFY_HEALTH_TYPE).as_u64() == Some(1)
        && field(fields, crate::schema::fields::SHAPE_FIELD_4BE66EFF).is_null()
        && self_angle(
            crate::schema::fields::SHAPE_FIELD_A53161C8,
            crate::schema::classes::EXPR_CLASS_CC53F52B,
        )
        && self_angle(
            crate::schema::fields::SHAPE_FIELD_AB37A892,
            crate::schema::classes::EXPR_CLASS_7BE6D76D,
        )
        && [
            crate::schema::fields::SHAPE_FIELD_C33684DE,
            crate::schema::fields::SHAPE_FIELD_8FA7FF85,
            crate::schema::fields::SHAPE_FIELD_D6119DFB,
            crate::schema::fields::SHAPE_FIELD_83221709,
        ]
        .iter()
        .all(|name| {
            let config = field(fields, name);
            script_expr::native_shape(config, "STUConfigVarInt", Some("m_value"))
                && field(config, "m_value").as_i64() == Some(0)
        })
}

pub(super) fn is_self_target(node: &Node, name: &str) -> bool {
    script_expr::native_shape(
        field(&node.fields, name),
        crate::schema::classes::TARGET_ARRAY_FILTER,
        None,
    )
}

pub(super) struct ImmediateSelfDamage {
    pub(super) amount: f64,
    pub(super) skip_dead_owner: bool,
}

pub(super) fn immediate_self_damage(node: &Node, state: u16) -> Option<ImmediateSelfDamage> {
    let fields = &node.fields;
    let effect = field(fields, "m_modifyHealth");
    let amount = field(effect, "m_amount");
    let source = field(effect, crate::schema::fields::SHAPE_FIELD_724CBA57);
    if !node.is_networked()
        || node.state != Some(state)
        || node.remote != -1
        || !node.is_state()
        || node.is_action()
        || field(fields, crate::schema::fields::GRAPH_FIELD_DD792FF0).as_u64() != Some(3)
        || field(fields, crate::schema::fields::CART_TRACKING_PARAM_A).as_u64() != Some(0)
        || field(fields, crate::schema::fields::SPATIAL_QUERY_RADIUS).as_u64() != Some(1)
        || !is_self_target(node, crate::schema::fields::PROXIMITY_PARAM_C)
        || field(effect, "$").as_str() != Some("STUStatescriptModifyHealth")
        || field(effect, crate::schema::fields::MODIFY_HEALTH_TYPE).as_u64() != Some(1)
        || !script_expr::native_shape(source, crate::schema::classes::TARGET_ARRAY_FILTER, None)
        || !script_expr::native_shape(amount, "STUConfigVarInt", Some("m_value"))
    {
        return None;
    }

    let amount = i32::try_from(field(amount, "m_value").as_i64()?).ok()?;
    if amount <= 0 {
        return None;
    }
    let instigator = field(effect, "m_instigator");
    let skip_dead_owner = instigator.is_null();
    // The reference only handles the no-instigator cleanup at this amount.
    if (skip_dead_owner && amount != 10_000)
        || (!skip_dead_owner
            && !script_expr::native_shape(
                instigator,
                crate::schema::classes::TARGET_ARRAY_FILTER,
                None,
            ))
        || !effect.as_object()?.iter().all(|(name, value)| {
            value.is_null()
                || match name.as_str() {
                    "$"
                    | crate::schema::fields::MODIFY_HEALTH_TYPE
                    | "m_amount"
                    | crate::schema::fields::SHAPE_FIELD_724CBA57
                    | "m_instigator" => true,
                    crate::schema::fields::MODIFY_HEALTH_DAMAGE_TAGS => {
                        !skip_dead_owner
                            && value.as_array().is_some_and(|tags| {
                                tags.len() <= super::world::MAX_HIT_TAGS
                                    && tags.iter().all(|tag| {
                                        script_expr::native_shape(
                                            tag,
                                            "STUStatescriptModifyHealthTag",
                                            Some(crate::schema::fields::DAMAGE_TAG_ASSET),
                                        ) && script_expr::named_shield_identifier(field(
                                            tag,
                                            crate::schema::fields::DAMAGE_TAG_ASSET,
                                        ))
                                        .is_some()
                                    })
                            })
                    }
                    crate::schema::fields::SHAPE_FIELD_F8EA2036 => {
                        !skip_dead_owner
                            && script_expr::native_shape(value, "STUConfigVarBool", Some("m_value"))
                            && (field(value, "m_value").as_bool() == Some(true)
                                || field(value, "m_value").as_u64() == Some(1))
                    }
                    crate::schema::fields::CONFIG_VAR_MODIFIER
                    | crate::schema::fields::SHAPE_FIELD_430E83BE => value.as_u64() == Some(0),
                    _ => false,
                }
        })
        || !fields.as_object()?.iter().all(|(name, value)| {
            value.is_null()
                || match name.as_str() {
                    crate::schema::fields::GRAPH_FIELD_DD792FF0
                    | crate::schema::fields::CART_TRACKING_PARAM_A
                    | crate::schema::fields::SPATIAL_QUERY_RADIUS
                    | "m_modifyHealth"
                    | crate::schema::fields::PROXIMITY_PARAM_C => true,
                    crate::schema::fields::OWNER_WIRE_PARAM_B => {
                        value.as_bool() == Some(true) || value.as_u64() == Some(1)
                    }
                    crate::schema::fields::GRAPH_FIELD_A2287776
                    | crate::schema::fields::GRAPH_FIELD_AED90719
                    | crate::schema::fields::MINE_END_STATE_FIELD => {
                        value.as_bool() == Some(false) || value.as_u64() == Some(0)
                    }
                    crate::schema::fields::SHAPE_FIELD_79758CE9
                    | crate::schema::fields::SHAPE_FIELD_FF9E82FA
                    | crate::schema::fields::SHAPE_FIELD_48BED081 => {
                        script_expr::native_shape(value, "STUConfigVarBool", Some("m_value"))
                            && (field(value, "m_value").as_bool() == Some(false)
                                || field(value, "m_value").as_u64() == Some(0))
                    }
                    "m_beginPlug" => is_unlinked_plug(fields, name, "STUStatescriptInputPlug"),
                    crate::schema::fields::PROJECTILE_CONTROLLER_LINK => {
                        is_unlinked_plug(fields, name, crate::schema::classes::SHAPE_CLASS_1CCEA5F7)
                    }
                    "m_onBeginPlug" => {
                        is_unlinked_plug(fields, name, crate::schema::classes::SHAPE_CLASS_DA98CA6D)
                    }
                    "m_onAbortPlug" | "m_onFinishedPlug" | "m_onEndPlug" => {
                        is_unlinked_plug(fields, name, "STUStatescriptOutputPlug")
                    }
                    "m_subgraphPlug" => {
                        field(value, "$").as_str()
                            == Some(crate::schema::classes::SHAPE_CLASS_904BFCEC)
                            && field(value, "links").as_array().is_some_and(Vec::is_empty)
                            && field(value, crate::schema::fields::SUBGRAPH_PLUG_GRAPH).is_null()
                            && value.as_object().is_some_and(|plug| {
                                plug.keys().all(|key| {
                                    matches!(
                                        key.as_str(),
                                        "$" | "links" | crate::schema::fields::SUBGRAPH_PLUG_GRAPH
                                    )
                                })
                            })
                    }
                    _ => false,
                }
        })
    {
        return None;
    }

    Some(ImmediateSelfDamage {
        amount: f64::from(amount as f32),
        skip_dead_owner,
    })
}

pub(super) fn is_named_shield_decay(node: &Node, state: u16) -> bool {
    let fields = &node.fields;
    let effect = field(fields, "m_modifyHealth");
    let interval = field(fields, crate::schema::fields::SHAPE_FIELD_95F1FB0B);
    let tags = field(effect, crate::schema::fields::MODIFY_HEALTH_DAMAGE_TAGS);
    let flag = |value: &Json, expected| {
        script_expr::native_shape(value, "STUConfigVarBool", Some("m_value"))
            && (field(value, "m_value").as_bool() == Some(expected)
                || field(value, "m_value").as_u64() == Some(u64::from(expected)))
    };
    node.is_networked()
        && node.state == Some(state)
        && node.remote == -1
        && node.is_state()
        && !node.is_action()
        && field(fields, crate::schema::fields::GRAPH_FIELD_DD792FF0).as_u64() == Some(2)
        && field(fields, crate::schema::fields::CART_TRACKING_PARAM_A).as_u64() == Some(1)
        && field(fields, crate::schema::fields::SPATIAL_QUERY_RADIUS).as_u64() == Some(1)
        && script_expr::native_shape(interval, "STUConfigVarInt", Some("m_value"))
        && field(interval, "m_value").as_u64() == Some(1)
        && script_expr::named_shield_identifier(field(
            fields,
            crate::schema::fields::EXPR_FIELD_7BE02F89,
        ))
        .is_some()
        && is_self_target(node, crate::schema::fields::PROXIMITY_PARAM_C)
        && field(effect, "$").as_str() == Some("STUStatescriptModifyHealth")
        && field(effect, crate::schema::fields::MODIFY_HEALTH_TYPE).as_u64() == Some(1)
        && script_expr::native_shape(
            field(effect, crate::schema::fields::SHAPE_FIELD_724CBA57),
            crate::schema::classes::TARGET_ARRAY_FILTER,
            None,
        )
        && !field(effect, "m_amount").is_null()
        && (tags.is_null()
            || tags.as_array().is_some_and(|tags| {
                tags.len() <= super::world::MAX_HIT_TAGS
                    && tags.iter().all(|tag| {
                        script_expr::native_shape(
                            tag,
                            "STUStatescriptModifyHealthTag",
                            Some(crate::schema::fields::DAMAGE_TAG_ASSET),
                        ) && script_expr::named_shield_identifier(field(
                            tag,
                            crate::schema::fields::DAMAGE_TAG_ASSET,
                        ))
                        .is_some()
                    })
            }))
        && effect.as_object().is_some_and(|fields| {
            fields.iter().all(|(name, value)| {
                value.is_null()
                    || match name.as_str() {
                        "$"
                        | crate::schema::fields::SHAPE_FIELD_724CBA57
                        | crate::schema::fields::MODIFY_HEALTH_TYPE
                        | "m_amount"
                        | crate::schema::fields::MODIFY_HEALTH_DAMAGE_TAGS => true,
                        crate::schema::fields::SHAPE_FIELD_430E83BE => value.as_u64() == Some(0),
                        crate::schema::fields::SHAPE_FIELD_62E3835A => flag(value, false),
                        crate::schema::fields::SHAPE_FIELD_F8EA2036 => flag(value, true),
                        _ => false,
                    }
            })
        })
        && fields.as_object().is_some_and(|fields| {
            fields.iter().all(|(name, value)| {
                value.is_null()
                    || match name.as_str() {
                        crate::schema::fields::GRAPH_FIELD_DD792FF0
                        | crate::schema::fields::CART_TRACKING_PARAM_A
                        | crate::schema::fields::SPATIAL_QUERY_RADIUS
                        | crate::schema::fields::SHAPE_FIELD_95F1FB0B
                        | crate::schema::fields::EXPR_FIELD_7BE02F89
                        | crate::schema::fields::PROXIMITY_PARAM_C
                        | "m_modifyHealth"
                        | crate::schema::fields::OWNER_WIRE_PARAM_B
                        | "m_beginPlug"
                        | crate::schema::fields::PROJECTILE_CONTROLLER_LINK
                        | "m_onBeginPlug"
                        | "m_onEndPlug"
                        | "m_subgraphPlug"
                        | "m_onFinishedPlug"
                        | "m_onAbortPlug" => true,
                        crate::schema::fields::SHAPE_FIELD_48BED081
                        | crate::schema::fields::SHAPE_FIELD_79758CE9
                        | crate::schema::fields::SHAPE_FIELD_FF9E82FA => flag(value, false),
                        crate::schema::fields::GRAPH_FIELD_A2287776
                        | crate::schema::fields::GRAPH_FIELD_AED90719
                        | crate::schema::fields::MINE_END_STATE_FIELD => {
                            value.as_u64() == Some(0) || value.as_bool() == Some(false)
                        }
                        _ => false,
                    }
            })
        })
}

pub(super) fn is_self_shield_recharge(node: &Node, state: u16) -> bool {
    let fields = &node.fields;
    let effect = field(fields, "m_modifyHealth");
    let interval = field(fields, crate::schema::fields::SHAPE_FIELD_95F1FB0B);
    let amount = field(effect, "m_amount");
    let off =
        |value: &Json| matches!(value, Json::Null | Json::Bool(false)) || value.as_u64() == Some(0);
    let supported_rate = match field(amount, "$").as_str() {
        Some(class @ ("STUConfigVarInt" | "STUConfigVarFloat")) => {
            script_expr::native_shape(amount, class, Some("m_value"))
                && field(amount, "m_value").is_number()
        }
        Some("STUConfigVarDynamic") => {
            script_expr::native_fields(
                amount,
                &["m_identifier", crate::schema::fields::MODIFIER_VALUE_EXPR],
            ) && script_expr::dynamic(amount).is_ok_and(|operand| operand.is_some())
        }
        Some(crate::schema::classes::DEPLOYABLE_HEALTH_DESC | "STUConfigVarExpression") => {
            script_expr::native_fields(amount, &["m_expression", "m_configVars"])
                && field(amount, "m_expression").is_object()
        }
        _ => false,
    };

    node.server_only
        && !node.client_only
        && node.state == Some(state)
        && node.remote == -1
        && node.is_state()
        && !node.is_action()
        && field(fields, crate::schema::fields::GRAPH_FIELD_DD792FF0).as_u64() == Some(3)
        && field(fields, crate::schema::fields::CART_TRACKING_PARAM_A).as_u64() == Some(1)
        && off(field(fields, crate::schema::fields::SPATIAL_QUERY_RADIUS))
        && script_expr::native_shape(interval, "STUConfigVarInt", Some("m_value"))
        && field(interval, "m_value").as_u64() == Some(1)
        && is_self_target(node, crate::schema::fields::PROXIMITY_PARAM_C)
        && field(effect, "$").as_str() == Some("STUStatescriptModifyHealth")
        && field(effect, crate::schema::fields::MODIFY_HEALTH_TYPE).as_u64() == Some(0)
        && script_expr::native_shape(
            field(effect, crate::schema::fields::SHAPE_FIELD_724CBA57),
            crate::schema::classes::TARGET_ARRAY_FILTER,
            None,
        )
        && supported_rate
        && effect.as_object().is_some_and(|fields| {
            fields.iter().all(|(name, value)| match name.as_str() {
                "$"
                | crate::schema::fields::MODIFY_HEALTH_TYPE
                | "m_amount"
                | crate::schema::fields::SHAPE_FIELD_724CBA57 => true,
                crate::schema::fields::CONFIG_VAR_MODIFIER
                | crate::schema::fields::SHAPE_FIELD_430E83BE => value.as_u64() == Some(0),
                _ => value.is_null(),
            })
        })
        && fields.as_object().is_some_and(|fields| {
            fields.iter().all(|(name, value)| match name.as_str() {
                crate::schema::fields::GRAPH_FIELD_DD792FF0
                | crate::schema::fields::CART_TRACKING_PARAM_A
                | crate::schema::fields::SPATIAL_QUERY_RADIUS
                | crate::schema::fields::SHAPE_FIELD_95F1FB0B
                | "m_modifyHealth"
                | crate::schema::fields::PROXIMITY_PARAM_C
                | crate::schema::fields::OWNER_WIRE_PARAM_B
                | "m_beginPlug"
                | crate::schema::fields::PROJECTILE_CONTROLLER_LINK
                | "m_onBeginPlug"
                | "m_onEndPlug"
                | "m_subgraphPlug"
                | "m_onAbortPlug"
                | "m_onFinishedPlug" => true,
                crate::schema::fields::GRAPH_FIELD_A2287776
                | crate::schema::fields::GRAPH_FIELD_AED90719
                | crate::schema::fields::MINE_END_STATE_FIELD => off(value),
                crate::schema::fields::SHAPE_FIELD_48BED081 => {
                    value.is_null()
                        || (script_expr::native_shape(value, "STUConfigVarBool", Some("m_value"))
                            && !field(value, "m_value").is_null()
                            && off(field(value, "m_value")))
                }
                // Container bookkeeping has no health effect.
                crate::schema::fields::GRAPH_FIELD_0B1AA8CA => {
                    value.is_null()
                        || value.as_object().is_some_and(|item| {
                            item.len() == 1 && field(value, "item").as_u64().is_some()
                        })
                }
                _ => value.is_null(),
            })
        })
}

pub(super) fn is_self_stat_timer(node: &Node) -> bool {
    if node.remote != -1
        || !field(&node.fields, "m_stats").is_null()
        || !is_stat_target(field(&node.fields, "m_targets"))
    {
        return false;
    }
    let stat = field(&node.fields, "m_stat");
    let stat_list = field(&node.fields, crate::schema::fields::SHAPE_FIELD_D32CB484);
    let is_stat = |value| asset_guid(value).is_some_and(|id| id >> 48 == 0x0860);
    if node.server_only {
        is_stat(stat) && stat_list.is_null()
    } else {
        node.is_networked()
            && ((is_stat(stat) && stat_list.is_null())
                || (stat.is_null()
                    && matches!(stat_list.as_array().map(Vec::as_slice), Some([entry]) if is_stat(entry))))
    }
}

fn is_stat_target(target: &Json) -> bool {
    let variable_target = |target: &Json| {
        native_dynamic_operand(target)
            && field(target, "m_identifier")
                .as_u64()
                .is_some_and(|id| id != 0)
    };
    script_expr::native_shape(target, crate::schema::classes::TARGET_ARRAY_FILTER, None)
        || variable_target(target)
        || script_expr::native_entity_operand(target, crate::schema::classes::NATIVE_NPC_TARGET)
            .is_some_and(|entity| {
                script_expr::native_shape(entity, crate::schema::classes::TARGET_ARRAY_FILTER, None)
                    || variable_target(entity)
            })
}

pub(super) fn is_stat_action(node: &Node) -> bool {
    let fields = &node.fields;
    if !node.runs_on_server()
        || node.remote != -1
        || node.state.is_some()
        || node.is_state()
        || !node.is_action()
        || !is_stat_target(field(fields, "m_targets"))
    {
        return false;
    }
    let stat = field(fields, "m_stat");
    let stats = field(fields, "m_stats");
    let is_stat = |value| asset_guid(value).is_some_and(|id| id >> 48 == 0x0860);
    let valid_list = stats
        .as_array()
        .is_some_and(|items| !items.is_empty() && items.iter().all(is_stat));
    let stat_selection = (stat.is_null() || is_stat(stat))
        && (stats.is_null() || valid_list)
        && (!stat.is_null() || valid_list);
    let amount = field(fields, "m_amount");
    let output = field(fields, "m_outPlug");
    let output_states = field(output, crate::schema::fields::SUBGRAPH_PLUG_GRAPH);
    let neutral_flag =
        |value: &Json| matches!(value, Json::Null | Json::Bool(false)) || value.as_u64() == Some(0);
    stat_selection
        && (native_integer_operand(amount)
            || native_dynamic_operand(amount)
            || native_expression_operand(amount))
        && (field(fields, "m_inPlug").is_null()
            || is_unlinked_plug(fields, "m_inPlug", "STUStatescriptInputPlug"))
        && matches!(
            field(output, "$").as_str(),
            Some("STUStatescriptOutputPlug" | "Plug")
        )
        && script_expr::native_fields(
            output,
            &["links", crate::schema::fields::SUBGRAPH_PLUG_GRAPH],
        )
        && (output_states.is_null() || output_states.as_array().is_some_and(Vec::is_empty))
        && field(output, "links").as_array().is_some_and(|links| {
            links.iter().all(|link| {
                matches!(
                    link.as_array().map(Vec::as_slice),
                    Some([position, input])
                        if (position.is_null()
                            || position.as_u64().is_some_and(|pos| u16::try_from(pos).is_ok()))
                            && input.as_str().is_some_and(|name| !name.is_empty())
                )
            })
        })
        && fields.as_object().is_some_and(|fields| {
            fields.iter().all(|(name, value)| match name.as_str() {
                crate::schema::fields::OWNER_WIRE_PARAM_B
                | crate::schema::fields::GRAPH_FIELD_A2287776
                | crate::schema::fields::GRAPH_FIELD_AED90719 => neutral_flag(value),
                crate::schema::fields::MINE_END_STATE_FIELD => {
                    value.as_bool() == Some(true) || value.as_u64() == Some(1)
                }
                "m_amount" | "m_inPlug" | "m_outPlug" | "m_stat" | "m_stats" | "m_targets" => true,
                crate::schema::fields::SHAPE_FIELD_D32CB484 => {
                    value.is_null()
                        || value
                            .as_array()
                            .is_some_and(|items| items.iter().all(is_stat))
                }
                _ => value.is_null(),
            })
        })
}

pub(super) fn is_elapsed_wait(node: &Node) -> bool {
    let dynamic = field(&node.fields, crate::schema::fields::SHAPE_FIELD_BF1A93B0);
    if matches!(dynamic, Json::Null | Json::Bool(false)) || dynamic.as_u64() == Some(0) {
        return true;
    }
    let rearm = field(&node.fields, crate::schema::fields::VOICE_STIMULUS_PARAM);
    let timeout = field(&node.fields, "m_timeout");
    let scope = field(timeout, crate::schema::fields::MODIFIER_VALUE_EXPR);
    let is_flag = |value: &Json| {
        matches!(value, Json::Null | Json::Bool(_)) || matches!(value.as_u64(), Some(0 | 1))
    };
    node.remote == -1
        && (dynamic.as_bool() == Some(true) || dynamic.as_u64() == Some(1))
        && is_flag(rearm)
        && is_flag(scope)
        && script_expr::native_fields(
            timeout,
            &["m_identifier", crate::schema::fields::MODIFIER_VALUE_EXPR],
        )
        && script_expr::dynamic(timeout).is_ok_and(|value| value.is_some())
}

pub(super) fn is_literal_frame_wait(node: &Node) -> bool {
    let duration = field(&node.fields, crate::schema::fields::SHAPE_FIELD_3016B9A1);
    let rearm = field(&node.fields, crate::schema::fields::VOICE_STIMULUS_PARAM);
    node.remote == -1
        && (matches!(rearm, Json::Null | Json::Bool(false)) || rearm.as_u64() == Some(0))
        && script_expr::native_shape(duration, "STUConfigVarInt", Some("m_value"))
        && field(duration, "m_value")
            .as_u64()
            .is_some_and(|count| i32::try_from(count).is_ok())
}

pub(super) fn is_cinematic_time_scale_envelope(graph: &Graph, node: &Node, state: u16) -> bool {
    let scale = field(&node.fields, crate::schema::fields::CONTROL_HUD_PHASE_PARAM);
    let scale_matches = match field(scale, "$").as_str() {
        Some("STUConfigVarDynamic") => {
            script_expr::native_fields(
                scale,
                &["m_identifier", crate::schema::fields::MODIFIER_VALUE_EXPR],
            ) && script_expr::dynamic(scale).is_ok_and(|value| value.is_some())
        }
        Some(crate::schema::classes::DEPLOYABLE_HEALTH_DESC) => {
            script_expr::native_fields(scale, &["m_expression", "m_configVars"])
                && field(scale, "m_expression").is_object()
                && field(scale, "m_configVars").is_array()
        }
        _ => false,
    };
    node.is_networked()
        && node.is_state()
        && !node.is_action()
        && node.state == Some(state)
        && graph
            .state(usize::from(state))
            .is_some_and(|owner| owner.pos == node.pos)
        && usize::try_from(node.remote)
            .ok()
            .and_then(|slot| graph.remote_node(slot))
            .is_some_and(|remote| remote.pos == node.pos)
        && [
            crate::schema::fields::SHAPE_FIELD_17D12F6B,
            crate::schema::fields::SHAPE_FIELD_D8989B37,
            crate::schema::fields::SHAPE_FIELD_89C63AB3,
        ]
        .into_iter()
        .all(|name| {
            let operand = field(&node.fields, name);
            script_expr::native_shape(operand, "STUConfigVarInt", Some("m_value"))
                && field(operand, "m_value")
                    .as_i64()
                    .is_some_and(|value| i32::try_from(value).is_ok())
        })
        && scale_matches
}

pub(super) fn is_static_map_explosion(graph: &Graph, node: &Node, state: u16) -> bool {
    if !node.runs_on_server()
        || !node.is_state()
        || node.is_action()
        || node.state != Some(state)
        || graph
            .state(usize::from(state))
            .is_none_or(|owner| owner.pos != node.pos)
    {
        return false;
    }
    let visibility_matches = if node.server_only {
        node.remote == -1
    } else {
        usize::try_from(node.remote)
            .ok()
            .and_then(|slot| graph.remote_node(slot))
            .is_some_and(|remote| remote.pos == node.pos)
    };

    let fields = &node.fields;
    let position = field(fields, "m_position");
    let direction = field(fields, "m_direction");
    let scalar = field(fields, crate::schema::fields::SHAPE_FIELD_D80AEDB1);
    let extra_scalar = field(fields, crate::schema::fields::SHAPE_FIELD_3E3DFE0F);
    let optional_float = field(fields, crate::schema::fields::SHAPE_FIELD_015FF666);
    let owner = field(fields, crate::schema::fields::GRAPH_FIELD_0B1AA8CA);
    let literal_number = |config| native_integer_operand(config) || explosion_float(config);
    let number = |config| literal_number(config) || native_expression_operand(config);
    visibility_matches
        // The impulse flag is an authored byte (class default 1). Roadhog's
        // extracted map explosions carry 1, the hook-attached variants carry
        // 0, and both classes of node die on a host without dynamic map
        // bodies exactly the same way, so the world probe — not the flag —
        // decides the no-op. Accept either authored value.
        && matches!(field(fields, crate::schema::fields::SHAPE_FIELD_86CE02DE).as_u64(), Some(0) | Some(1))
        && field(fields, crate::schema::fields::GRAPH_FIELD_A2287776).as_u64() == Some(0)
        && field(fields, crate::schema::fields::GRAPH_FIELD_AED90719).as_u64() == Some(0)
        && [crate::schema::fields::SHAPE_FIELD_17E9238F, crate::schema::fields::SHAPE_FIELD_4A518273, "m_falloff"]
            .into_iter()
            .all(|name| field(fields, name).is_null())
        && (owner.is_null()
            || owner
                .as_object()
                .is_some_and(|item| item.len() == 1 && field(owner, "item").as_u64().is_some()))
        && is_empty_optional_plug(field(fields, crate::schema::fields::PROJECTILE_CONTROLLER_LINK), crate::schema::classes::SHAPE_CLASS_1CCEA5F7)
        && explosion_subgraph(graph, node)
        && explosion_position(position)
        && (direction.is_null() || explosion_direction(direction))
        && number(field(fields, "m_radius"))
        && explosion_float(field(fields, crate::schema::fields::SHAPE_FIELD_65438EEB))
        && (native_integer_operand(field(fields, crate::schema::fields::SHAPE_FIELD_66D29548))
            || native_dynamic_operand(field(fields, crate::schema::fields::SHAPE_FIELD_66D29548)))
        && {
            let strength = field(fields, crate::schema::fields::SHAPE_FIELD_6EFD110C);
            native_integer_operand(strength)
                || explosion_float(strength)
                || native_expression_operand(strength)
        }
        && number(scalar)
        && (extra_scalar.is_null() || literal_number(extra_scalar))
        && (optional_float.is_null() || explosion_float(optional_float))
        && explosion_sync_matches(graph, fields)
}

// A burst may own a nested burst. Only accept the authored single-child
// chain when the plug and the state table agree. The VM enters the child
// through the normal subgraph path and checks its own fields independently.
pub(super) fn explosion_subgraph(graph: &Graph, node: &Node) -> bool {
    let plug = field(&node.fields, "m_subgraphPlug");
    let class = crate::schema::classes::SHAPE_CLASS_904BFCEC;
    if is_empty_optional_plug(plug, class) {
        return true;
    }
    let Some([index]) = field(plug, crate::schema::fields::SUBGRAPH_PLUG_GRAPH)
        .as_array()
        .map(Vec::as_slice)
    else {
        return false;
    };
    let Some(child) = index
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .and_then(|i| graph.state(i))
    else {
        return false;
    };
    field(plug, "$").as_str() == Some(class)
        && child.pos != node.pos
        && child.class == node.class
        && field(plug, "links")
            .as_array()
            .is_some_and(|links| links.len() == 1)
        && node
            .links("m_subgraphPlug")
            .eq([(Some(child.pos), "m_beginPlug")])
}

pub(super) fn is_empty_optional_plug(config: &Json, class: &str) -> bool {
    let data = field(config, crate::schema::fields::SUBGRAPH_PLUG_GRAPH);
    config.is_null()
        || (field(config, "$").as_str() == Some(class)
            && field(config, "links").as_array().is_some_and(Vec::is_empty)
            && (data.is_null() || data.as_array().is_some_and(Vec::is_empty)))
}

fn explosion_sync_matches(graph: &Graph, fields: &Json) -> bool {
    let sync = field(fields, crate::schema::fields::PRESENTER_BINDING_VAR);
    sync == field(fields, crate::schema::fields::ENCOUNTER_BINDING_FALLBACK)
        && (sync.is_null()
            || sync.as_array().is_some_and(|rows| {
                rows.iter().all(|row| {
                    script_expr::native_fields(
                        row,
                        &[
                            crate::schema::fields::HEALTH_POOL_DESCRIPTOR,
                            crate::schema::fields::ENCOUNTER_SYNC_ENABLED,
                        ],
                    ) && field(row, "$").as_str() == Some("STUStatescriptRemoteSyncVar")
                        && field(row, crate::schema::fields::ENCOUNTER_SYNC_ENABLED).as_u64()
                            == Some(0)
                        && asset_guid(field(row, crate::schema::fields::HEALTH_POOL_DESCRIPTOR))
                            .is_some_and(|resource| {
                                let variable = resource as u32;
                                resource >> 52 == 0x0d8
                                    && variable != 0
                                    && graph
                                        .sync_vars
                                        .iter()
                                        .any(|entry| entry.0 == Some(variable) && entry.1 == 0)
                            })
                })
            }))
}

/// The hook pull's timed state shape: a server-run, non-networked state with
/// base lifecycle only — the prepared codec marks the class VERIFIED with no
/// bytes. Its authored operands are the duration float and an expression
/// position (entity/bone/point); the event list and the finish and subgraph
/// plugs are empty. Only the duration drives the server lifecycle; the
/// position operand does not imply server movement.
pub(super) fn timed_position_duration(node: &Node) -> Option<&Json> {
    let fields = &node.fields;
    let duration = field(fields, crate::schema::fields::SHAPE_FIELD_710CF237);
    (node.class == crate::schema::classes::SHAPE_CLASS_1F5ED928
        && node.is_state()
        && node.runs_on_server()
        && node.remote == -1
        && field(fields, "m_priority").is_null()
        && field(fields, crate::schema::fields::ENCOUNTER_BINDING_FALLBACK).is_null()
        && field(fields, crate::schema::fields::PRESENTER_BINDING_VAR).is_null()
        && field(fields, crate::schema::fields::SHAPE_FIELD_4F8F2F3F).is_null()
        && field(fields, "m_stateGroup").is_null()
        && field(fields, "m_transitionPlug").is_null()
        && field(fields, crate::schema::fields::GRAPH_FIELD_A2287776).as_u64() == Some(0)
        && field(fields, crate::schema::fields::GRAPH_FIELD_AED90719).as_u64() == Some(0)
        && field(fields, crate::schema::fields::MINE_END_STATE_FIELD).as_u64() == Some(0)
        && explosion_float(duration)
        && field(fields, crate::schema::fields::SHAPE_FIELD_03AD31B9)
            .get("$")
            .and_then(Json::as_str)
            == Some(crate::schema::classes::DEPLOYABLE_HEALTH_DESC)
        && field(fields, crate::schema::fields::SHAPE_FIELD_03AD31B9)
            .get("m_expression")
            .is_some_and(Json::is_object)
        && field(fields, crate::schema::fields::SHAPE_FIELD_03AD31B9)
            .get("m_configVars")
            .is_some_and(Json::is_array)
        && field(fields, crate::schema::fields::PROJECTILE_CONTROLLER_LINK)
            .get("$")
            .and_then(Json::as_str)
            == Some(crate::schema::classes::SHAPE_CLASS_1CCEA5F7)
        && field(fields, crate::schema::fields::PROJECTILE_CONTROLLER_LINK)
            .get("links")
            .is_some_and(|links| links.as_array().is_some_and(Vec::is_empty))
        && node.links("m_beginPlug").next().is_none()
        && node.links("m_onFinishedPlug").next().is_none()
        && node.links("m_subgraphPlug").next().is_none())
    .then_some(duration)
}

fn explosion_position(config: &Json) -> bool {
    match field(config, "$").as_str() {
        Some(crate::schema::classes::EXPR_CLASS_71A87E92) => {
            script_expr::native_shape(
                config,
                crate::schema::classes::EXPR_CLASS_71A87E92,
                Some("m_entity"),
            ) && native_dynamic_operand(field(config, "m_entity"))
        }
        Some(crate::schema::classes::TARGET_ARRAY_FILTER) => {
            script_expr::native_shape(config, crate::schema::classes::TARGET_ARRAY_FILTER, None)
        }
        Some("STUConfigVarDynamic") => native_dynamic_operand(config),
        _ => native_expression_operand(config),
    }
}

fn explosion_direction(config: &Json) -> bool {
    let Some(class) = field(config, "$").as_str() else {
        return false;
    };
    match class {
        crate::schema::classes::EXPR_CLASS_2200A66D
        | crate::schema::classes::EXPR_CLASS_309B0570 => {
            script_expr::native_fields(
                config,
                &["m_entity", crate::schema::fields::EXPR_FIELD_5B94EDB8],
            ) && field(config, crate::schema::fields::EXPR_FIELD_5B94EDB8).is_null()
                && script_expr::native_shape(
                    field(config, "m_entity"),
                    crate::schema::classes::TARGET_ARRAY_FILTER,
                    None,
                )
        }
        "STUConfigVarDynamic" => native_dynamic_operand(config),
        _ => native_expression_operand(config),
    }
}

fn native_integer_operand(config: &Json) -> bool {
    script_expr::native_shape(config, "STUConfigVarInt", Some("m_value"))
        && field(config, "m_value")
            .as_i64()
            .is_some_and(|value| i32::try_from(value).is_ok())
}

fn explosion_float(config: &Json) -> bool {
    script_expr::native_shape(config, "STUConfigVarFloat", Some("m_value"))
        && field(config, "m_value")
            .as_f64()
            .is_some_and(|value| (value as f32).is_finite())
}

fn native_expression_operand(config: &Json) -> bool {
    let vars = field(config, "m_configVars");
    matches!(
        field(config, "$").as_str(),
        Some(crate::schema::classes::DEPLOYABLE_HEALTH_DESC | "STUConfigVarExpression")
    ) && script_expr::native_fields(config, &["m_expression", "m_configVars"])
        && field(config, "m_expression").is_object()
        && (vars.is_null() || vars.is_array())
}

fn native_dynamic_operand(config: &Json) -> bool {
    field(config, "$").as_str() == Some("STUConfigVarDynamic")
        && script_expr::native_fields(
            config,
            &["m_identifier", crate::schema::fields::MODIFIER_VALUE_EXPR],
        )
        && script_expr::dynamic(config).is_ok_and(|value| value.is_some())
}

/// A compiled zero curve has no velocity contribution. Keep its authored
/// lifetime instead of substituting a launch or a ground-contact timeout.
pub(in crate::script_init) fn is_zero_motion_curve(node: &Node) -> bool {
    let source = field(&node.fields, crate::schema::fields::SHAPE_FIELD_E16940C4);
    let curve = field(source, "m_compiled");
    let Some(times) = field(curve, "m_timeKeys").as_array() else {
        return false;
    };
    let Some(values) = field(curve, "m_valueKeys").as_array() else {
        return false;
    };
    source.get("$").and_then(Json::as_str) == Some("STUAnimCurve")
        && curve.get("$").and_then(Json::as_str) == Some("STUAnimCurveCompiled")
        && !times.is_empty()
        && times.len() == values.len()
        && times.iter().all(|v| v.as_f64().is_some_and(f64::is_finite))
        && times.windows(2).all(|p| p[0].as_f64() <= p[1].as_f64())
        && values.iter().all(|v| v.as_f64() == Some(0.0))
}

mod predicates;
pub(in crate::script_init) use predicates::*;
