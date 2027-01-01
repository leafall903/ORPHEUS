use super::*;

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    #[inline(never)]
    pub(in crate::script_init) fn begin_grapple(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        // The graph supplies the attachment offset and minimum cable length.
        // Its nested movement modifiers also feed the owner's ordinary mover.
        let anchor = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_865F3D01),
            None,
        ) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            _ => {
                self.post(id, Event::Finish(key.raw))?;
                return Ok(());
            }
        };
        let attach_offset = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::GRAPH_FIELD_3BC31C57),
            None,
        ) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            _ => return self.post(id, Event::Finish(key.raw)),
        };
        let min_rope_len = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_189141AE),
                None,
            )
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r >= 0.0);
        let (Some(pos), Some(min_rope_len)) = (self.world.position(site.entity), min_rope_len)
        else {
            return self.post(id, Event::Finish(key.raw));
        };
        let dx = anchor[0] - (pos[0] + attach_offset[0]);
        let dy = anchor[1] - (pos[1] + attach_offset[1]);
        let dz = anchor[2] - (pos[2] + attach_offset[2]);
        let initial_dist = dx.hypot(dy).hypot(dz);
        let rope_len = initial_dist.max(min_rope_len);
        let jump_was_held = self.effective_button_held(11);
        if let Some(state) = self.state_mut(key) {
            state.grapple = Some(Box::new(crate::script_init::TetherConstraint {
                anchor,
                attach_offset,
                rope_len,
                min_rope_len,
                jump_was_held,
            }));
        }
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_grapple(
        &mut self,
        key: StateKey,
        node: &Node,
        elapsed_ms: u64,
    ) -> Result<(), InitFault> {
        let jump_held = self.effective_button_held(11);
        let jump_just_pressed = if let Some(cable) = self
            .state_mut(key)
            .and_then(|state| state.grapple.as_deref_mut())
        {
            let rising = jump_held && !cable.jump_was_held;
            cable.jump_was_held = jump_held;
            rising
        } else {
            false
        };
        if jump_just_pressed
            && self
                .evaluate(
                    key.instance,
                    node,
                    field(&node.fields, crate::schema::fields::EFFECT_FIELD_9A855ABA),
                    Some(key),
                )
                .is_some_and(|value| truthy(&value))
        {
            return self.post(key.instance, Event::Finish(key.raw));
        }
        if elapsed_ms != 0 {
            let site = self.site(key.instance, node);
            if let Some(pos) = self.world.position(site.entity) {
                if let Some(cable) = self
                    .state_mut(key)
                    .and_then(|state| state.grapple.as_deref_mut())
                {
                    cable.shorten_at(pos);
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_recall_history(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let Some(window_secs) = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_F0BE865D),
                None,
            )
            .and_then(pool_number)
            .filter(|w| w.is_finite() && *w > 0.0)
        else {
            return Ok(());
        };
        if !self
            .world
            .movement_mut()
            .is_some_and(|__w| __w.record_recall_sample(site, window_secs))
        {
            self.report(site, Issue::UnsupportedField("recall sample service"));
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_recall_rewind(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let frame = self.machine.frame.saturating_add(1);
        let Some(lookback_secs) = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_6B5DA460),
                Some(key),
            )
            .and_then(pool_number)
            .filter(|f| f.is_finite() && *f > 0.0)
        else {
            return Ok(());
        };
        let Some(duration_secs) = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_FAF3B2D3),
                Some(key),
            )
            .and_then(pool_number)
            .filter(|f| f.is_finite() && *f > 0.0)
        else {
            return Ok(());
        };
        if self
            .world
            .movement_mut()
            .and_then(|__w| __w.execute_recall(site, frame, lookback_secs, duration_secs))
            .is_none()
        {
            self.report(site, Issue::UnsupportedField("recall rewind service"));
        }
        let duration_ms = (duration_secs * 1000.0).round().max(16.0) as u64;
        self.post_after(id, duration_ms, Event::Timer(key.raw, 1))?;
        Ok(())
    }
}
