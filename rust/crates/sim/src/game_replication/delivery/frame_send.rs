use super::*;

impl WorldDelivery {
    /// Consume queued records that actually entered the outbound packet.
    ///
    /// Indexes must be sorted ascending as returned by [`Self::sent_indices`].
    /// Keeping index-based removal guarantees we only drop records from the
    /// successful send, even when eligibility skipped an earlier queue entry.
    pub fn sent(&mut self, indexes: &[usize]) {
        if indexes.is_empty() {
            return;
        }
        for &index in indexes {
            let record = &self.queued[index];
            if let Delivery::SceneScript { last }
            | Delivery::MineScene { last, .. }
            | Delivery::MineNotice { last, .. } = record.delivery
            {
                if last != 0 {
                    if let Some(stream) = self.scene_views.get_mut(&record.update.entity) {
                        stream.sent(last);
                    }
                }
            }
            if let Delivery::MineNotice { .. } = record.delivery {
                if let Some(notice) = self
                    .mine_notices
                    .iter_mut()
                    .find(|notice| notice.wire == record.update.entity)
                {
                    notice.create_sent |=
                        matches!(record.update.operation, Some(Operation::Create(_)));
                    notice.destroy_sent |=
                        matches!(record.update.operation, Some(Operation::Destroy));
                    notice.records_in_flight = notice.records_in_flight.saturating_add(1);
                }
            }
            if let Delivery::MineActor {
                view,
                destroy: false,
            }
            | Delivery::MineScene { view, .. } = record.delivery
            {
                if let Some(current) = self.mine_seen.get_mut(&view.actor) {
                    if current.generation == view.generation && current.wire == view.wire {
                        current.create_sent |=
                            matches!(record.update.operation, Some(Operation::Create(_)));
                        current.records_in_flight = current.records_in_flight.saturating_add(1);
                    }
                }
            }
        }
        if let Some(control) = &mut self.temporary_control {
            for &index in indexes {
                if let Delivery::TemporaryControlScript {
                    source,
                    target,
                    last,
                } = self.queued[index].delivery
                {
                    if control.active && control.source == source && control.lease.target == target
                    {
                        control.stream.sent(last);
                    }
                }
            }
        }
        if let Some(script) = &mut self.body_script {
            for &index in indexes {
                match self.queued[index].delivery {
                    Delivery::BodyScript { id, last, .. } if id == script.id => script.sent(last),
                    _ => {}
                }
            }
        }
        let mut selected = indexes.iter().copied().peekable();
        let mut index = 0;
        self.queued.retain(|_| {
            let keep = selected.next_if_eq(&index).is_none();
            index += 1;
            keep
        });
    }

    pub fn sent_indices(ready: &[Ready<'_>], sent: &[RecordSource]) -> Vec<usize> {
        let mut indexes: Vec<usize> = sent
            .iter()
            .filter_map(|source| match *source {
                RecordSource::Queued(index) => Some(ready[index].index),
                RecordSource::Movement(_) => None,
            })
            .collect();
        indexes.sort_unstable();
        indexes
    }

    /// Whether this owner body is currently inside a server-driven motion
    /// camera window (e.g. `STU_4773DA56` dash or `server_only` `STU_316CFEF2`
    /// movement modifier + its bounded tail) that should stream at 62.5 Hz.
    pub fn has_server_camera_motion(&self) -> bool {
        self.body_script.as_ref().is_some_and(|script| {
            script.server_camera_window
                && script
                    .corrections
                    .as_ref()
                    .is_some_and(|history| history.impulse_correction().is_some())
        })
    }

    /// Whether this peer currently has active server-driven motion, temporary
    /// possession, or detached impulse corrections that should stream at 62.5 Hz.
    pub fn has_high_rate_motion(&self, simulation: Option<&RoomSimulation>) -> bool {
        if self.has_server_camera_motion()
            || self.temporary_control.as_ref().is_some_and(|c| c.active)
            || self
                .body_script
                .as_ref()
                .and_then(|s| s.corrections.as_ref())
                .is_some_and(|history| history.impulse_correction().is_some())
            || self
                .detached_motion
                .as_ref()
                .is_some_and(|(_, history)| history.impulse_correction().is_some())
        {
            return true;
        }
        let Some(sim) = simulation else {
            return false;
        };
        let Some(body) = self.body else {
            return false;
        };
        sim.player_body(body.id)
            .is_some_and(|state| state.mover.has_active_server_displacement())
    }

    pub fn send_frame<E>(
        &mut self,
        tick: u32,
        mut movements: Vec<EntityUpdate>,
        reliable_only: bool,
        mut simulation: Option<&mut RoomSimulation>,
        egress: &mut GameEgress<Arc<Record>>,
        send: impl FnOnce(Vec<u8>) -> Result<u32, E>,
    ) -> Result<SentFrame, SendError<E>> {
        // Numbered notices can still be retransmitted after an entity starts
        // retiring. Keep its destroy behind the acknowledged reliable prefix.
        let pending = egress.oldest_pending_reliable();
        self.entity_notice_ordinals
            .retain(|_, ordinal| u64::from(*ordinal) >= pending);
        if let Some(update) = self.team_updates.get_mut(&self.owner) {
            if update
                .roster
                .is_some_and(|ordinal| u64::from(ordinal) < pending)
            {
                update.roster = None;
            }
        }
        if !reliable_only {
            if let Some(simulation) = simulation.as_deref_mut() {
                self.prepare_body_updates(simulation);
            }
        }
        let script = self.body_script.as_ref();
        let hero_eligible = script.is_some_and(|script| script.continuous_corrections);
        let script_history = script.and_then(|script| {
            script
                .corrections
                .as_ref()
                .map(|history| (script.id, history))
        });
        let detached = script_history.is_none();
        let owner_history = script_history.or_else(|| {
            let (id, history) = self.detached_motion.as_ref()?;
            (self.body.is_some_and(|body| body.id == *id)).then_some((*id, history))
        });
        let history = owner_history.map(|(_, history)| history);
        let pending = self.current_owner_correction();
        let protect_correction = pending.is_some()
            || history.is_some_and(|history| history.impulse_correction().is_some());
        let correction = if reliable_only {
            None
        } else {
            let ack_floor = self.last_command_ack;
            let ack_lead = history.map_or(
                crate::mover_correction::MIN_ACK_LEAD,
                crate::mover_correction::CorrectionHistory::ack_lead,
            );
            let passes_ack = |candidate: &crate::mover_correction::Correction| {
                protect_correction
                    || ack_floor
                        .is_none_or(|floor| candidate.frame().saturating_add(ack_lead) >= floor)
            };
            owner_history
                .and_then(|(id, history)| {
                    history.candidate_with_mode(
                        tick,
                        self.created.contains(&id.entity),
                        hero_eligible,
                    )
                })
                .or_else(|| {
                    pending
                        .filter(|pending| {
                            pending.retry
                                && pending.pose.frame() <= tick
                                && self.created.contains(&pending.id.entity)
                        })
                        .map(|pending| pending.pose)
                })
                .filter(passes_ack)
        };
        if let Some(last) = self.last_sent_remote_movement {
            movements.sort_unstable_by_key(|record| (record.entity <= last, record.entity));
        }
        let mut detached_priority = 0usize;
        if let (Some(sim), Some(body)) = (simulation.as_deref(), self.body) {
            let mut non_priority = Vec::with_capacity(movements.len());
            let mut priority = Vec::new();
            for record in movements.drain(..) {
                if sim.is_player_owned_moving_pet(record.entity, body.id.entity, self.owner) {
                    priority.push(record);
                } else {
                    non_priority.push(record);
                }
            }
            detached_priority = priority.len();
            movements = non_priority;
            movements.extend(priority);
        }
        if let (Some(sim), Some(control)) = (
            simulation.as_deref(),
            self.temporary_control
                .as_ref()
                .filter(|c| c.active && self.created.contains(&c.lease.target)),
        ) {
            if let Some(mut pose) = sim.temporary_control_movement(control.lease.target) {
                let f = pose.frame.unwrap_or(tick).min(tick);
                pose.frame = Some(f);
                movements.push(EntityUpdate {
                    entity: control.lease.target,
                    movement: Some(pose),
                    ..EntityUpdate::default()
                });
                detached_priority += 1;
            }
        }
        let owner_index = correction
            .map(|correction| {
                let index = movements.len();
                movements.push(EntityUpdate {
                    entity: correction.entity(),
                    movement: Some(correction.pose()),
                    ..EntityUpdate::default()
                });
                index
            })
            .or_else(|| {
                if reliable_only {
                    return None;
                }
                let (sim, body) = simulation.as_deref().zip(self.body)?;
                if !self.created.contains(&body.id.entity) {
                    return None;
                }
                let state = sim.player_body(body.id)?;
                if state.mover.character_collision_for_snapshot(tick)
                    && !state.mover.input_disabled_for_snapshot(tick)
                    && !state.mover.is_rooted_for_snapshot(tick)
                {
                    return None;
                }
                let mut pose = state.mover.pose();
                pose.frame = Some(pose.frame.unwrap_or(tick).min(tick));
                let index = movements.len();
                movements.push(EntityUpdate {
                    entity: body.id.entity,
                    movement: Some(pose),
                    ..EntityUpdate::default()
                });
                Some(index)
            });
        let priority_movements = detached_priority + usize::from(owner_index.is_some());
        let mut queued = self.ready();
        let is_bot_chunk = |item: &Ready<'_>| {
            let record = item.record;
            matches!(
                record.delivery,
                Delivery::SceneScript { last }
                    if record.update.chunk.is_some()
                        && self.bots.contains_key(&record.update.entity)
                        && !self.pet_script_entities.contains(&record.update.entity)
                        && !self
                            .retiring_nameplate_chunks
                            .contains(&(record.update.entity, last))
            )
        };
        // A mixed packet can be acknowledged even when the receiver drops
        // the NPC chunk. Give each class a send opportunity under sustained
        // traffic and let the ordinary stream handle acknowledgements.
        let contention =
            !reliable_only && egress.has_queued_reliable() && queued.iter().any(is_bot_chunk);
        let bot_turn = contention && self.bot_chunk_waited;
        if contention {
            queued.retain(|item| is_bot_chunk(item) == bot_turn);
        }
        let newest = self.command_ack(tick);
        let floor = self.last_command_ack;
        let compute_ack = |has_owner_correction: bool| {
            let selected = has_owner_correction.then_some(()).and(correction.as_ref());
            let ack = history.map_or(newest, |history| {
                history.command_ack(tick, Some(newest), selected)
            });
            let ack_lead = history.map_or(
                crate::mover_correction::MIN_ACK_LEAD,
                crate::mover_correction::CorrectionHistory::ack_lead,
            );
            let ack = pending.map_or(ack, |pending| {
                selected
                    .unwrap_or(&pending.pose)
                    .limit_replay_ack_with_lead(ack, ack_lead)
            });
            floor.map_or(ack, |min_ack| ack.max(min_ack))
        };
        let sent = egress.send_frame_with_messages(
            FrameRecords {
                tick,
                queued: &queued,
                movements: &movements,
                owner_correction: owner_index.is_some(),
                priority_movements,
                reliable_only,
            },
            !bot_turn,
            |records| {
                let has_owner = owner_index.is_some_and(|index| {
                    records
                        .iter()
                        .any(|record| std::ptr::eq(*record, &movements[index]))
                });
                compute_ack(has_owner)
            },
            |source| match source {
                RecordSource::Queued(index) => queued[index].tracked(),
                RecordSource::Movement(_) => unreachable!("movement records are not retried"),
            },
            send,
        )?;
        let indexes = Self::sent_indices(&queued, &sent.records);
        let sent_has_owner =
            owner_index.is_some_and(|index| sent.records.contains(&RecordSource::Movement(index)));
        let sent_ack = compute_ack(sent_has_owner);
        let has_admitted_input = self.input.admitted.is_some();
        if let Some(entity) = sent.records.iter().rev().find_map(|source| match *source {
            RecordSource::Movement(index) if Some(index) != owner_index => {
                Some(movements[index].entity)
            }
            _ => None,
        }) {
            self.last_sent_remote_movement = Some(entity);
        }
        for &index in &indexes {
            if let Delivery::ObservedProjectile {
                id,
                step: super::observed_projectiles::ProjectileDelivery::Launch,
            } = self.queued[index].delivery
            {
                self.observed_projectiles.launch_sent(id, tick);
            }
        }
        #[cfg(feature = "inspector")]
        if crate::owner_trace::playtest_enabled() {
            for &index in &indexes {
                self.trace_playtest_delivery(&self.queued[index], sent.sequence, "sent");
            }
        }
        self.sent(&indexes);
        if has_admitted_input {
            self.last_command_ack = Some(
                self.last_command_ack
                    .map_or(sent_ack, |prev| prev.max(sent_ack)),
            );
        }
        if !reliable_only {
            self.bot_chunk_waited = contention && !bot_turn;
        }
        let selected = owner_index
            .zip(correction)
            .filter(|(index, _)| sent.records.contains(&RecordSource::Movement(*index)));
        if let Some((_, correction)) = selected {
            if let Some(body) = self.body.filter(|_| protect_correction) {
                egress.track_owner_correction(sent.sequence);
                self.pending_owner_correction = Some(PendingOwnerCorrection {
                    id: body.id,
                    sequence: sent.sequence,
                    pose: correction,
                    retry: false,
                    sent_at: self.last_input_received,
                });
            }
            if detached {
                if let Some((_, history)) = &mut self.detached_motion {
                    if history.sent(&correction) && history.impulse_correction().is_none() {
                        self.detached_motion = None;
                    }
                }
            } else if let Some(script) = &mut self.body_script {
                script.correction_sent(&correction);
            }
        }
        Ok(sent)
    }
}
