use super::{acknowledged_contact, *};

impl WorldDelivery {
    pub(in crate::game_replication) fn advance_command(
        &mut self,
        scene: &mut PreparedScene,
        mut command: Command,
        pending: &mut Option<PendingCommand>,
        frame_us: u32,
        budget: usize,
    ) -> io::Result<(usize, bool)> {
        if frame_us > 0 {
            self.last_frame_us = frame_us;
        }
        let measured_rtt_us = self.measured_rtt_us;
        let Some(id) = self.body.map(|body| body.id) else {
            return Ok((1, true));
        };
        scene
            .simulation_mut()
            .apply_workshop_player_command(self.owner, &mut command);
        #[cfg(feature = "lua-mods")]
        {
            let injected = scene.simulation_mut().take_mod_injected_buttons(self.owner);
            if injected != 0 {
                command.buttons |= injected;
            }
        }
        let command = match self.drive_temporary_control(scene, command, frame_us, budget) {
            Ok(cmd) => cmd,
            Err(error) => {
                orpheus_core::log_warn!(
                    "remote_control",
                    "temporary control step failed for owner {:08X}: {error}",
                    self.owner
                );
                command
            }
        };
        let needs_deadeye = scene.simulation().player_body(id).and_then(|state| {
            state
                .runtime
                .as_deref()
                .filter(|runtime| runtime.has_deadeye())
                .map(|_| (state.team, state.id.entity))
        });
        if let Some((team, body_entity)) = needs_deadeye {
            if let Ok(deadeye) = scene.deadeye_scene_for(team, Some(body_entity)) {
                if let Some(runtime) = scene
                    .simulation_mut()
                    .player_body_mut(id)
                    .and_then(|state| state.runtime.as_deref_mut())
                {
                    runtime.set_deadeye_targets(deadeye);
                }
            }
        }
        let movement_scale = scene
            .simulation()
            .pvp_objective()
            .map_or(1.0, |mode| mode.movement_scale());
        let (simulation, rays) = scene.simulation_and_rays();
        let motion_frame = simulation.movement_contact_frame();
        let Some(state) = simulation.player_body_mut(id) else {
            return Ok((1, true));
        };
        let alive = state.alive();
        state.mover.set_player_dead(!alive);
        let pending = pending.get_or_insert_with(|| {
            PendingCommand::new(
                state.mover.pending_poses(command),
                self.body_script.as_ref(),
            )
        });
        let mut used = 0;
        let mut fault = None;
        let team = state.team;
        let blockers = motion_frame.as_ref().map_or_else(Vec::new, |frame| {
            self.owner_movement_blockers(frame, id.entity, team)
        });
        let world_started = self.world_started();
        let created = &self.created;
        let pending_respawn = &self.pending_respawn_presentation;
        let can_contact =
            |entity| world_started && acknowledged_contact(entity, created, pending_respawn);
        let previously_processed = self.input.processed;
        let script = &mut self.body_script;
        let detached_motion = &mut self.detached_motion;
        let PlayerBodyState {
            mover,
            runtime,
            frame: body_frame,
            fields,
            launches,
            hitscan,
            ..
        } = state;
        let mut buffers = StepBuffers {
            frame: body_frame,
            fields,
            launches,
            hitscan,
        };
        if let Some((script, runtime)) = script.as_mut().zip(runtime.as_deref_mut()) {
            for (frame, step) in pending.gap.by_ref().take(budget) {
                used += 1;
                let neutral = Command {
                    frame,
                    ..Command::default()
                };
                if let Err(error) = script.advance_step(
                    runtime,
                    mover,
                    &mut buffers,
                    neutral,
                    step,
                    frame_us,
                    previously_processed,
                    &blockers,
                ) {
                    mover.track_modifiers(frame, &BTreeMap::new());
                    mover.clear_pending_script_motion();
                    pending.gap = ScriptGap::default();
                    fault = Some((frame, step, error));
                    break;
                }
            }
        }
        if fault.is_none() && used < budget && pending.poses.len() != 0 {
            if let Some(runtime) = runtime.as_deref_mut() {
                stage_scripted_motion(runtime, mover);
            }
        }
        let mut posed_inputs: Vec<(u32, u32, u32)> = Vec::new();
        let dt = f64::from(frame_us) * movement_scale / 1_000_000.0;
        let stepped = mover.step_pending(
            rays,
            &mut pending.poses,
            dt,
            budget - used,
            || blockers.as_slice(),
            |mover, command| {
                if alive {
                    let pose = mover.pose();
                    posed_inputs.push((command.buttons, pose.flags, pose.air_ticks));
                    if let Some(frame) = &motion_frame {
                        // Use the resulting capsule on every posed frame, before
                        // saving it for owner correction or running body scripts.
                        let separation = frame.ally_separation_where(
                            id.entity,
                            team,
                            mover.contact_capsule(),
                            dt,
                            can_contact,
                        );
                        mover.apply_ally_separation(separation, &[], dt);
                    }
                }
                if script.is_none()
                    && frame_us != 0
                    && mover.needs_owner_correction_at(command.frame)
                {
                    if detached_motion
                        .as_ref()
                        .is_some_and(|(owner, _)| *owner != id)
                    {
                        *detached_motion = None;
                    }
                    let (_, history) = detached_motion.get_or_insert_with(|| {
                        let mut history = CorrectionHistory::new(id.entity, id.generation)
                            .with_processed_at_spawn(previously_processed);
                        if let Some(rtt_us) = measured_rtt_us {
                            history.set_measured_rtt_us(rtt_us, frame_us);
                        }
                        (id, history)
                    });
                    history.swept_motion(command.frame, frame_us);
                }
                if let Some((_, history)) =
                    detached_motion.as_mut().filter(|(owner, _)| *owner == id)
                {
                    history.record(mover.pose());
                }
                if let Some(script) = script.as_mut() {
                    // The pose already moved even if the state's next update fails.
                    script.record_authoritative_movement(
                        mover,
                        command.frame,
                        frame_us,
                        previously_processed,
                    );
                    if fault.is_some() {
                        if let Some(history) = script.scripted_motion_history() {
                            history.record(mover.pose());
                        }
                    }
                }
                if let Some((script, runtime)) = script
                    .as_mut()
                    .zip(runtime.as_deref_mut())
                    .filter(|_| fault.is_none())
                {
                    if let Err(error) = script.advance_step(
                        runtime,
                        mover,
                        &mut buffers,
                        command,
                        BodyStep::Posed,
                        frame_us,
                        previously_processed,
                        &blockers,
                    ) {
                        mover.track_modifiers(command.frame, &BTreeMap::new());
                        mover.clear_pending_script_motion();
                        fault = Some((command.frame, BodyStep::Posed, error));
                    } else {
                        stage_scripted_motion(runtime, mover);
                    }
                }
            },
        );
        let complete = pending.poses.len() == 0;
        if alive && !posed_inputs.is_empty() {
            if let Some(state) = simulation.player_body_mut(id) {
                for (buttons, pose_flags, air_ticks) in posed_inputs {
                    state.record_posed_command(buttons, pose_flags, air_ticks);
                }
            }
        }
        if let Some((frame, step, error)) = fault {
            let message = format!(
                "body {:08X} owner statescript stopped at frame {frame} during {step:?}: {error}",
                id.entity
            );
            orpheus_core::log_warn!("statescript", "{message}");
            self.record_diagnostic(message);
            #[cfg(any(test, feature = "test-support"))]
            {
                self.owner_script_fault = Some(OwnerScriptFault {
                    id,
                    frame,
                    step: Some(step),
                    error,
                });
            }
            self.cancel_body_script(Some(simulation));
        }
        match stepped {
            Ok(n) => used += n,
            Err(error) => self.record_diagnostic(format!(
                "mover contact fault for controller {:08X}: {error}",
                self.owner
            )),
        }
        Ok((used, complete))
    }
}
