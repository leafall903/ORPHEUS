use super::*;

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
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
        let effect = if node.class == "STU_CB4905E9" {
            asset_guid(field(field(&node.fields, "m_script"), "m_graph")).or_else(|| {
                asset_guid(field(
                    field(field(&node.fields, "m_69F4B52C"), "m_6525E98B"),
                    "m_graph",
                ))
            })
        } else {
            asset_guid(field(field(&node.fields, "m_A76A8CF6"), "m_A76A8CF6"))
        }
        .unwrap_or(0);
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::TargetAura { effect };
        }
        let status = self.world.admits_target_status(site, effect);
        let watcher = status.then_some(key);
        let target_field = field(&node.fields, "m_targets");
        let target_val = if target_field.is_null() {
            Value::Entity(site.entity)
        } else {
            self.evaluate(id, node, target_field, watcher)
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
        if status {
            if let Some(parameters) = self.message_parameters(id, node, watcher)? {
                self.world
                    .set_target_status(site, effect, &targets, parameters);
            }
            return Ok(());
        }
        let mut parameters = Variables::new();
        let mut param = None;
        for (index, row) in array_field(&node.fields, "m_params").iter().enumerate() {
            let Some(value) = self.evaluate(id, node, field(row, "m_value"), None) else {
                continue;
            };
            if index == 0 {
                param = pool_number(value.clone()).filter(|v| v.is_finite());
            }
            if let Some(identifier) = asset_guid(field(row, "m_B5051BCE")) {
                parameters.insert(u32::from(identifier as u16), value);
            }
        }
        let _ = self
            .world
            .set_target_aura(site, &targets, effect, param, &parameters, elapsed_ms);
        Ok(())
    }

    pub(in crate::script_init) fn clear_target_aura(&mut self, site: Site, effect: u64) {
        if self.world.admits_target_status(site, effect) {
            self.world
                .set_target_status(site, effect, &[], Variables::new());
        } else {
            self.world
                .set_target_aura(site, &[], effect, None, &Variables::new(), 0);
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
                    field(field(&node.fields, "m_69F4B52C"), "m_6525E98B"),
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
        let Ok(child) = self.machine.next_instance_id(scope.is_isolated()) else {
            return Ok(());
        };
        if self
            .create(
                child,
                graph,
                Some((id, key.raw)),
                Variables::new(),
                crate::script_init::Startup::Ordinary,
                scope,
            )
            .is_ok()
        {
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::TargetSubScript { child: Some(child) };
            }
        }
        Ok(())
    }
}
