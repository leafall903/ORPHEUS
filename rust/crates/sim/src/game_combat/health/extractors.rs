//! Pure CASC graph extractors for status effect parameters (chill buildup, stun duration).

/// Inspect a retail chill-buildup effect graph for its decay window and stack threshold.
pub(crate) fn extract_chill_stack_params(graph: &crate::script_graph::Graph) -> Option<(u32, u8)> {
    let decay_secs = graph.nodes.iter().find_map(|node| {
        (node.class == "STUStatescriptStateWait")
            .then(|| node.field("m_timeout.m_value").and_then(|v| v.as_f64()))
            .flatten()
            .filter(|&s| s.is_finite() && s > 0.0)
    })?;
    let decay_ticks = (decay_secs / crate::game_clock::TICK_PERIOD.as_secs_f64())
        .ceil()
        .max(1.0) as u32;
    let threshold = graph
        .nodes
        .iter()
        .find_map(|node| {
            if node.class != "STUStatescriptStateBooleanSwitch" {
                return None;
            }
            crate::schema::json_field_chain(
                &node.fields,
                &[
                    "m_condition",
                    "m_expression",
                    crate::schema::fields::PREDICATE_CONDITION_EXPR,
                ],
            )
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| arr.iter().find_map(serde_json::Value::as_f64))
            .filter(|&v| v.is_finite() && v >= 1.0 && v <= f64::from(u8::MAX))
            .map(|v| v.round() as u8)
        })
        .or_else(|| {
            // Retail 104319 chill buildup graphs (e.g. G2935 pos=33) store `[step, max]`
            // (e.g. `[0.04, 1.0]`) in a `STUConfigVarExpressionData` `m_D99EF254` array.
            fn find_step_max(val: &serde_json::Value) -> Option<u8> {
                match val {
                    serde_json::Value::Object(map) => {
                        if let Some(arr) = map
                            .get(crate::schema::fields::PREDICATE_CONDITION_EXPR)
                            .and_then(serde_json::Value::as_array)
                        {
                            if arr.len() == 2 {
                                if let (Some(step), Some(max)) = (arr[0].as_f64(), arr[1].as_f64())
                                {
                                    if step.is_finite()
                                        && max.is_finite()
                                        && step > 0.0
                                        && step < max
                                        && max <= 10.0
                                    {
                                        return Some(
                                            (max / step).round().clamp(1.0, f64::from(u8::MAX))
                                                as u8,
                                        );
                                    }
                                }
                            }
                        }
                        map.values().find_map(find_step_max)
                    }
                    serde_json::Value::Array(items) => items.iter().find_map(find_step_max),
                    _ => None,
                }
            }
            graph.nodes.iter().find_map(|n| find_step_max(&n.fields))
        })?;
    Some((decay_ticks, threshold))
}

/// Inspect a retail effect wrapper graph for a `STUStatescriptActionPlayScript`
/// overriding the authored stun/control duration variable (`0x0D800000000000D7`).
pub(crate) fn extract_wrapper_stun_seconds(
    graphs: &crate::script_graph::GraphStore,
    mode: u64,
    wrapper_graph: u32,
) -> Option<f64> {
    struct ModeVarContext<'a> {
        graphs: &'a crate::script_graph::GraphStore,
        mode: u64,
    }
    impl crate::script_expr::Context for ModeVarContext<'_> {
        fn native(&mut self, config: &serde_json::Value) -> Option<crate::script_wire::Value> {
            if config.get("$").and_then(serde_json::Value::as_str)
                == Some(crate::schema::classes::ENTITY_TAG_METADATA)
            {
                return Some(crate::script_wire::Value::Entity(
                    crate::script_runtime::GAME_MODE_ENTITY,
                ));
            }
            None
        }
        fn entity_member(&mut self, entity: u32, id: u32) -> Option<crate::script_wire::Value> {
            if entity != crate::script_runtime::GAME_MODE_ENTITY {
                return None;
            }
            let vars = self.graphs.mode_variables(self.mode)?;
            Some(vars.get(&id).copied().map_or(
                crate::script_wire::Value::Bool(false),
                crate::script_wire::Value::from,
            ))
        }
    }

    const DURATION_VAR_GUID: u64 = 0x0d80_0000_0000_00d7;
    let graph = graphs.graph(wrapper_graph)?;
    let mut ctx = ModeVarContext { graphs, mode };
    for node in &graph.nodes {
        if node.class != "STUStatescriptActionPlayScript" {
            continue;
        }
        let Some(spec) = crate::schema::node_field_chain(
            node,
            &[
                crate::schema::fields::HEALTH_SPEC_WRAPPER,
                crate::schema::fields::HEALTH_SPEC_INNER,
            ],
        ) else {
            continue;
        };
        let Some(rows) = spec
            .get(crate::schema::fields::HEALTH_POOL_CAPACITY)
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        for row in rows {
            if crate::script_graph::asset_guid(
                row.get(crate::schema::fields::HEALTH_POOL_DESCRIPTOR)?,
            ) == Some(DURATION_VAR_GUID)
            {
                let value_cfg = row.get("m_value")?;
                if let Ok(val) = crate::script_expr::evaluate(value_cfg, &mut ctx) {
                    let secs = match val {
                        crate::script_wire::Value::Float(v) => v,
                        crate::script_wire::Value::Integer(v) => v as f64,
                        _ => 0.0,
                    };
                    if secs.is_finite() && secs > 0.0 {
                        return Some(secs);
                    }
                }
                // Fall back to the target graph's public schema default for `DURATION_VAR_GUID`.
                if let Some(target_idx) = spec
                    .get("m_graph")
                    .and_then(crate::script_graph::asset_guid)
                    .and_then(crate::script_graph::graph_asset_index)
                {
                    if let Some(entries) = graphs
                        .graph(target_idx)
                        .and_then(|g| g.fields.get("m_publicSchema"))
                        .and_then(|s| s.get("m_entries"))
                        .and_then(|e| e.as_array())
                    {
                        for entry in entries {
                            if crate::script_graph::asset_guid(
                                entry.get(crate::schema::fields::HEALTH_POOL_DESCRIPTOR)?,
                            ) == Some(DURATION_VAR_GUID)
                            {
                                if let Ok(val) =
                                    crate::script_expr::evaluate(entry.get("m_value")?, &mut ctx)
                                {
                                    let secs = match val {
                                        crate::script_wire::Value::Float(v) => v,
                                        crate::script_wire::Value::Integer(v) => v as f64,
                                        _ => 0.0,
                                    };
                                    if secs.is_finite() && secs > 0.0 {
                                        return Some(secs);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}
