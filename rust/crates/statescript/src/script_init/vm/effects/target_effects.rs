use super::*;

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    pub(in crate::script_init) fn tick_summoner_beam_damage(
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
            .expect("Summoner beam damage");
        let site = self.site(key.instance, node);
        let target = self.creation_scalar(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::PROXIMITY_PARAM_C),
            Value::Null,
        )?;
        let targets: Vec<u32> = match target {
            Some(Value::Entity(entity)) if script_expr::valid_entity(entity) => vec![entity],
            Some(Value::Array(items)) => items
                .into_iter()
                .filter_map(|item| match item {
                    Value::Entity(entity) if script_expr::valid_entity(entity) => Some(entity),
                    _ => None,
                })
                .collect(),
            _ => return Ok(()),
        };
        if targets.is_empty() {
            return Ok(());
        }
        let rate = self
            .creation_scalar(
                key.instance,
                node,
                &node.fields["m_modifyHealth"]["m_amount"],
                Value::Null,
            )?
            .and_then(pool_number)
            .filter(|amount| amount.is_finite() && *amount >= 0.0);
        let Some(rate) = rate else {
            self.report(
                site,
                Issue::UnsupportedField("Summoner beam damage service"),
            );
            return Ok(());
        };
        let amount = f64::from((rate * elapsed_ms as f64 / 1000.0) as f32);
        for target in targets {
            if !self
                .world
                .combat_mut()
                .is_some_and(|__w| __w.summoner_beam_damage(site, target, amount))
            {
                self.report(
                    site,
                    Issue::UnsupportedField("Summoner beam damage service"),
                );
            }
        }
        Ok(())
    }
    #[inline(never)]
    pub(in crate::script_init) fn refresh_target_aura(
        &mut self,
        key: StateKey,
        node: &Node,
        elapsed_ms: u64,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        // a target subscript is a lifetime-bound recipient graph, not a child
        // running on the caster. keep its typed graph identity through the host.
        let effect = if node.class == crate::schema::classes::EFFECT_CLASS_CB4905E9 {
            asset_guid(field(field(&node.fields, "m_script"), "m_graph")).or_else(|| {
                asset_guid(field(
                    field(
                        field(&node.fields, crate::schema::fields::HEALTH_SPEC_WRAPPER),
                        crate::schema::fields::HEALTH_SPEC_INNER,
                    ),
                    "m_graph",
                ))
            })
        } else {
            asset_guid(field(
                field(&node.fields, crate::schema::fields::PROXIMITY_PARAM_B),
                crate::schema::fields::PROXIMITY_PARAM_B,
            ))
        }
        .unwrap_or(0);
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::TargetAura { effect };
        }
        let target_field = field(&node.fields, "m_targets");
        let target_val = if target_field.is_null() {
            Value::Entity(site.entity)
        } else {
            self.evaluate(id, node, target_field, Some(key))
                .unwrap_or(Value::Null)
        };
        let mut targets = Vec::new();
        match target_val {
            Value::Entity(e) if script_expr::valid_entity(e) => targets.push(e),
            Value::Array(items) => {
                for item in items {
                    if let Value::Entity(e) = item {
                        if script_expr::valid_entity(e) {
                            targets.push(e);
                        }
                    }
                }
            }
            _ => {}
        }
        if node.class == crate::schema::classes::PROXIMITY_TRIGGER_STATE
            && !field(
                &node.fields,
                crate::schema::fields::PLAYER_ABILITY_EXTRA_CFG,
            )
            .is_null()
        {
            let host = self.evaluate(
                id,
                node,
                field(
                    &node.fields,
                    crate::schema::fields::PLAYER_ABILITY_EXTRA_CFG,
                ),
                Some(key),
            );
            if host == Some(Value::Entity(site.entity)) {
                if let Some(child_graph) = self
                    .world
                    .entities()
                    .and_then(|__w| __w.status_script_graph(effect))
                {
                    self.retain_target_children(key, &targets)?;
                    for target in targets {
                        if self
                            .state(key)
                            .is_some_and(|s| s.target_children.contains_key(&target))
                        {
                            continue;
                        }
                        let previous = self
                            .parameters
                            .replace(Arc::new(Variables::from([(92, Value::Entity(target))])));
                        let mut entry_params = Variables::new();
                        for row in array_field(&node.fields, "m_params") {
                            if let (Some(identifier), Some(value)) = (
                                asset_guid(field(
                                    row,
                                    crate::schema::fields::MODE_PLACEMENT_BINDING,
                                )),
                                self.evaluate(id, node, field(row, "m_value"), Some(key)),
                            ) {
                                entry_params.insert(u32::from(identifier as u16), value);
                            }
                        }
                        self.parameters = previous;
                        let mut initial_vars =
                            Variables::from([(SCRIPT_SOURCE, Value::Entity(site.entity))]);
                        if let Some(child_def) = self.graphs.graph(child_graph) {
                            for entry in &child_def.nodes {
                                if entry.class != "STUStatescriptEntryGameMessage"
                                    || asset_guid(field(
                                        field(&entry.fields, "m_gameMessage"),
                                        "m_gameMessage",
                                    )) != Some(0x0240_0000_0000_000f)
                                {
                                    continue;
                                }
                                for row in array_field(&entry.fields, "m_params") {
                                    let Some(identifier) = asset_guid(field(
                                        row,
                                        crate::schema::fields::MODE_PLACEMENT_BINDING,
                                    )) else {
                                        continue;
                                    };
                                    let Some(value) =
                                        entry_params.get(&u32::from(identifier as u16))
                                    else {
                                        continue;
                                    };
                                    let out = field(row, "m_out_Var");
                                    if field(out, crate::schema::fields::MODIFIER_VALUE_EXPR)
                                        .as_u64()
                                        == Some(0)
                                    {
                                        if let Some(var) = field(out, "m_identifier")
                                            .as_u64()
                                            .and_then(|v| u32::try_from(v).ok())
                                        {
                                            initial_vars.insert(var, value.clone());
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(child) =
                            self.ensure_target_child(key, target, child_graph, false, None, || {
                                initial_vars.clone()
                            })?
                        {
                            self.machine.queue_entries_from(
                                self.graphs,
                                Some(child),
                                Some(target),
                                0x0240_0000_0000_000f,
                                entry_params,
                                self.machine.now_ms,
                            )?;
                        }
                    }
                    return Ok(());
                }
            }
        }
        if let Some(parameters) = self.message_parameters(id, node, Some(key))? {
            if self
                .world
                .combat_mut()
                .is_some_and(|__w| __w.set_target_status(site, effect, &targets, parameters))
            {
                return Ok(());
            }
        }
        let mut parameters = Variables::new();
        let mut param = None;
        for (index, row) in array_field(&node.fields, "m_params").iter().enumerate() {
            let Some(value) = self.evaluate(id, node, field(row, "m_value"), Some(key)) else {
                continue;
            };
            if index == 0 {
                param = pool_number(value.clone()).filter(|v| v.is_finite());
            }
            if let Some(identifier) =
                asset_guid(field(row, crate::schema::fields::MODE_PLACEMENT_BINDING))
            {
                parameters.insert(u32::from(identifier as u16), value);
            }
        }
        if !self.world.combat_mut().is_some_and(|__w| {
            __w.set_target_aura(site, &targets, effect, param, &parameters, elapsed_ms)
        }) {
            self.report(site, Issue::UnsupportedField("target aura service"));
        }
        Ok(())
    }

    pub(in crate::script_init) fn clear_target_aura(&mut self, site: Site, effect: u64) {
        if self
            .world
            .combat_mut()
            .is_some_and(|__w| __w.set_target_status(site, effect, &[], Variables::new()))
        {
            return;
        }
        if !self
            .world
            .combat_mut()
            .is_some_and(|__w| __w.set_target_aura(site, &[], effect, None, &Variables::new(), 0))
        {
            self.report(site, Issue::UnsupportedField("target aura service"));
        }
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_target_subscript(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        if !field(&node.fields, "m_targets").is_null() {
            self.refresh_target_aura(key, node, 0)?;
            self.register_tick(key, self.machine.now_ms);
            return Ok(());
        }
        let graph_guid =
            asset_guid(field(field(&node.fields, "m_script"), "m_graph")).or_else(|| {
                asset_guid(field(
                    field(
                        field(&node.fields, crate::schema::fields::HEALTH_SPEC_WRAPPER),
                        crate::schema::fields::HEALTH_SPEC_INNER,
                    ),
                    "m_graph",
                ))
            });
        let Some(guid) = graph_guid else {
            return Ok(());
        };
        let graph = u32::from(guid as u16);
        if self.graphs.graph(graph).is_none() {
            return Ok(());
        }
        let scope = self.instance_scope(id);
        let child = self.machine.next_instance_id(scope.is_isolated())?;
        self.create(
            child,
            graph,
            Some((id, key.raw)),
            Variables::new(),
            crate::script_init::Startup::Ordinary,
            scope,
        )?;
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::TargetSubScript { child: Some(child) };
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_deflect(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let reflect =
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_8B251D53).as_u64() != Some(1);
        let angle_field = field(&node.fields, crate::schema::fields::EFFECT_FIELD_025D0C39);
        let half_angle_deg = if angle_field.is_null() {
            90.0
        } else {
            let Some(a) = self
                .evaluate(id, node, angle_field, None)
                .and_then(pool_number)
                .filter(|a| a.is_finite() && *a > 0.0 && *a <= 180.0)
            else {
                self.report(site, Issue::UnsupportedField("deflect half angle"));
                return Ok(());
            };
            a
        };
        let (mut range, mut width) = (0.0_f64, 0.0_f64);
        if let Some(boxes) = node.field("m_boxes").and_then(|v| v.as_array()) {
            for b in boxes {
                for (k, is_max) in [
                    (crate::schema::fields::EFFECT_FIELD_CBA118B2, false),
                    (crate::schema::fields::EFFECT_FIELD_AEF67365, true),
                ] {
                    if let Some(val) = b.get(k).and_then(|c| self.evaluate(id, node, c, None)) {
                        match val {
                            Value::Vector(v) => {
                                width = width.max(v[0].abs()).max(v[1].abs());
                                if is_max || v[2] > 0.0 {
                                    range = range.max(v[2]);
                                }
                            }
                            other => {
                                if let Some(x) =
                                    pool_number(other).filter(|x| x.is_finite() && *x > 0.0)
                                {
                                    if is_max {
                                        width = width.max(x);
                                    } else {
                                        range = range.max(x);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::DeflectProjectiles {
                reflect,
                half_angle_deg,
                range,
                width,
            };
        }
        if !self.world.combat_mut().is_some_and(|__w| {
            __w.set_deflect_state(
                site,
                Some(crate::script_init::DeflectState {
                    reflect,
                    half_angle_deg,
                    range,
                    width,
                }),
            )
        }) {
            self.report(site, Issue::UnsupportedField("deflect state service"));
        }
        Ok(())
    }
}
