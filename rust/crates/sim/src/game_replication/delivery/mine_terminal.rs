//! Mine delivery lifecycle: terminal-projection-then-`Destroy` retirement.
//!
//! Split from `input_and_weapons`: the bounded terminal hold, the authored
//! end-callout projection riding the entity's last record, and the bare
//! `Destroy` fallback all live here.

use super::MINE_NOTICE_MAX_CONCURRENT;
use super::*;

/// Minimum simulation time (milliseconds) the owner's stream holds the
/// terminal projection before its `Destroy`, counted from the first
/// submission, whatever the acknowledgement does. A notice host with
/// unique catalog evidence takes the passive state over instead, and the
/// hold is skipped for that owner's acknowledged terminal.
pub(in crate::game_replication) const MINE_TERMINAL_DISPLAY_MS: u64 = 1500;
/// Independent no-acknowledgement bound (simulation milliseconds): an
/// unacknowledged terminal expires here regardless of the display hold.
pub(in crate::game_replication) const MINE_TERMINAL_NOACK_MS: u64 = 3000;

/// The room frame grid the authored callout stamps use; terminal deltas are
/// framed on it (same grid the display hold and its release rounding obey).
const MINE_TERMINAL_FRAME_GRID_MS: u32 = 16;

/// The author's deployment latch of the Venom Mine definition graph:
/// graph 0x0057 Entry @0 runs SetVar @32 writing `true` into dynamic var
/// 1859 (instance scope, sync-declared in the graph's variable table), and
/// the presenter never clears it ? it marks "deployed" for the held-item
/// cosmetic. The owner's terminal presentation copy flips this latch to
/// `false` (see
/// [`crate::script_snapshot_wire::ProjectedSnapshot::with_deployment_latch_cleared`]);
/// gameplay, callouts and the observer copy are untouched.
const MINE_DEPLOYMENT_LATCH: u32 = 1859;

impl WorldDelivery {
    /// The actor's `Destroy` record, shared by the immediate and the
    /// terminal-acknowledged retirement paths.
    pub(in crate::game_replication) fn push_mine_destroy(
        &mut self,
        view: MineView,
        encoder: Option<&SnapshotEncoder<'_>>,
    ) {
        if let (false, Some(snapshot)) = (
            view.terminal_acked,
            self.mine_end_projection.get(&view.wire).cloned(),
        ) {
            // The terminal never reached the viewer (the no-acknowledgement
            // bound expired with the delta still unacknowledged, or the
            // baseline never landed): re-frame the same delta ? same
            // authored callout serials, resend-eligible semantics ? one
            // last time beside the `Destroy`. An acknowledged terminal is
            // never repeated: its callouts already executed client-side.
            let again = encoder.and_then(|encoder| {
                self.scene_views.get_mut(&view.wire).and_then(|stream| {
                    encoder
                        .queue_delta(
                            stream,
                            &snapshot,
                            crate::script_stream::DeltaKind::Observer { resend: true },
                            16, // the room frame grid the authored callout stamps use
                        )
                        .ok()
                        .flatten()
                })
            });
            self.mine_end_projection.remove(&view.wire);
            if let Some(chunk) = again.filter(|chunk| {
                ensure_script_chunk_fits(
                    &chunk.update,
                    "mine destroy projection exceeds the datagram budget",
                )
                .is_ok()
            }) {
                let last = chunk.last;
                self.push(Record {
                    update: chunk.update,
                    delivery: Delivery::MineScene { view, last },
                });
                self.push(Record {
                    update: EntityUpdate {
                        entity: view.wire,
                        operation: Some(Operation::Destroy),
                        ..EntityUpdate::default()
                    },
                    delivery: Delivery::MineActor {
                        view,
                        destroy: true,
                    },
                });
                return;
            }
        } else {
            self.mine_end_projection.remove(&view.wire);
        }
        self.push(Record {
            update: EntityUpdate {
                entity: view.wire,
                operation: Some(Operation::Destroy),
                ..EntityUpdate::default()
            },
            delivery: Delivery::MineActor {
                view,
                destroy: true,
            },
        });
    }

    /// Retirement of a gone actor's viewer without a terminal projection:
    /// drop the scene view; bare `Destroy` iff the create reached transport.
    pub(in crate::game_replication) fn retire_mine_view(&mut self, mut view: MineView) {
        view.terminal_pending = false;
        view.terminal_acked = false;
        self.scene_views.remove(&view.wire);
        self.created.remove(&view.wire);
        self.mine_end_projection.remove(&view.wire);
        self.mine_notice_projection.remove(&view.wire);
        if view.create_sent {
            self.mine_retiring.insert(view.wire, view);
            self.push_mine_destroy(view, None);
        }
    }

    /// Submit the owner's terminal projection as the standard acknowledged
    /// observer delta (resend-eligible until the client answers). Returns
    /// whether the delta rode out; a stream without an acknowledged base
    /// cannot carry it, and the caller parks the snapshot for the late pass.
    pub(in crate::game_replication) fn submit_mine_terminal_delta(
        &mut self,
        view: MineView,
        snapshot: &crate::script_snapshot_wire::ProjectedSnapshot,
        encoder: &SnapshotEncoder<'_>,
    ) -> io::Result<bool> {
        let Some(stream) = self.scene_views.get_mut(&view.wire) else {
            return Ok(false);
        };
        if stream.base().is_none() {
            return Ok(false);
        }
        let Some(chunk) = encoder
            .queue_delta(
                stream,
                snapshot,
                crate::script_stream::DeltaKind::Observer { resend: true },
                MINE_TERMINAL_FRAME_GRID_MS,
            )
            .ok()
            .flatten()
        else {
            // No observable delta (nothing declared moved, no callouts):
            // fall back to the full rebase so the terminal projection still
            // precedes the withheld `Destroy` (phase-18 contract). A real
            // pack always carries its authored end chain, so it rides the
            // delta above; the fallback only covers callout-free graphs.
            return self
                .present_mine_terminal(view, snapshot, encoder)
                .map(|()| true);
        };
        ensure_script_chunk_fits(
            &chunk.update,
            "mine terminal delta exceeds the datagram budget",
        )?;
        self.push(Record {
            update: chunk.update,
            delivery: Delivery::MineScene {
                view,
                last: chunk.last,
            },
        });
        Ok(true)
    }

    /// Sync the deployable actors of one room tick: creations, baselines,
    /// the retirement pass with its display window, and the handoff guards.
    /// Reconcile the deployed Venom Mines for this viewer: every live actor
    /// this connection has not been shown yet gets the accepted create (the
    /// landing position rides the movement block, the team tag the comp-26
    /// update), and every seen actor that left the room is destroyed or
    /// terminal-projected, like the reference lane's per-viewer delivery.
    pub fn sync_mines(&mut self, simulation: &mut RoomSimulation) -> io::Result<()> {
        if !self.can_handle_game_message() {
            return Ok(());
        }
        let mines = simulation.live_mines();
        let clock_ms = crate::game_combat::mine_room::mine_clock_ms(&simulation.world);
        // The `Destroy` behind a terminal projection releases under two
        // independent conditions: the projection was acknowledged AND it
        // has ridden the stream for at least `mine_terminal_display_ms()`
        // since its first submission (the accepted 1500 ms display window,
        // counted only while the terminal projection is the owner's whole
        // notice); or the independent no-acknowledgement bound
        // `MINE_TERMINAL_NOACK_MS` (counted from the first pass that saw
        // the retirement) expired. Game removal is immediate either way:
        // only the owner's notice display is held.
        let scripts = simulation.script_graphs_and_codecs();
        let encoder = scripts
            .as_ref()
            .map(|(graphs, codecs)| SnapshotEncoder::new(graphs, codecs));
        let graphs_for_notice = scripts.map(|(graphs, _)| graphs);
        let mut notice_slots = MINE_NOTICE_MAX_CONCURRENT.saturating_sub(self.mine_notices.len());
        let due: Vec<_> = self
            .mine_retiring
            .values()
            .filter(|view| {
                let notice_ready = self.mine_notice_projection.contains_key(&view.wire)
                    && graphs_for_notice.is_some_and(|graphs| {
                        graphs
                            .notice_host_definition(view.notice_definition)
                            .is_some()
                    });
                view.terminal_pending
                    && (view.terminal_acked
                        && (
                            // The parked passive snapshot for this very
                            // wire means the notice host will present it ?
                            // release the model on the acknowledgement
                            // instead of counting the display window, as
                            // long as a concurrent-notice slot is free;
                            // otherwise the held presentation keeps its
                            // window (bounded overlap, nothing overwritten).
                            // The no-acknowledgement bound expires
                            // unacknowledged terminals either way.
                            notice_ready && {
                                let free = notice_slots > 0;
                                notice_slots -= usize::from(free);
                                free
                            } || view.terminal_submitted_at.is_some_and(|at| {
                                clock_ms.saturating_sub(at) >= MINE_TERMINAL_DISPLAY_MS
                            })
                        )
                        || clock_ms >= view.terminal_noack_at)
            })
            .copied()
            .collect();
        for mut view in due {
            view.terminal_pending = false;
            view.terminal_acked = false;
            let passive = view
                .owner_view
                .then(|| self.mine_notice_projection.remove(&view.wire))
                .flatten();
            self.mine_retiring.insert(view.wire, view);
            self.push_mine_destroy(view, encoder.as_ref());
            if let (Some(passive), Some(host)) = (
                passive,
                graphs_for_notice
                    .and_then(|graphs| graphs.notice_host_definition(view.notice_definition)),
            ) {
                let position = view
                    .notice_position_bits
                    .map(|bits| f32::from_bits(bits) as f64);
                self.publish_mine_notice(
                    host,
                    position,
                    view.notice_team,
                    &passive,
                    encoder.as_ref(),
                    clock_ms,
                )?;
            }
        }
        self.expire_mine_notices(clock_ms);
        let gone: Vec<_> = self
            .mine_seen
            .values()
            .copied()
            .filter(|view| {
                !mines
                    .iter()
                    .any(|mine| mine.entity == view.actor && mine.generation == view.generation)
            })
            .collect();
        for mut view in gone {
            self.mine_seen.remove(&view.actor);
            // A terminal record for this (actor, generation) serves every
            // viewer's pass of the same tick; the next combat step prunes it.
            let Some(outcome) = view
                .create_sent
                .then_some(())
                .and_then(|()| simulation.mine_outcome(view.actor, view.generation))
            else {
                self.retire_mine_view(view);
                continue;
            };
            let callouts = outcome.end_callouts.clone();
            let Some(baseline) = outcome.baseline.as_ref() else {
                self.retire_mine_view(view);
                continue;
            };
            let Some((graphs, codecs)) = scripts else {
                self.retire_mine_view(view);
                continue;
            };
            let Some(encoder) = encoder.as_ref() else {
                self.retire_mine_view(view);
                continue;
            };
            // The `Destroy` is withheld (display window, with an
            // independent no-acknowledgement bound) only for the viewer
            // whose stream carried the presentation; other viewers get the
            // terminal delta beside the immediate `Destroy` (resendable
            // until acked while the stream retires).
            view.terminal_pending = view.owner_view;
            view.terminal_acked = false;
            view.terminal_submitted_at = None;
            view.terminal_noack_at = clock_ms.saturating_add(MINE_TERMINAL_NOACK_MS);
            let patched = baseline.with_declared_variable(
                graphs,
                outcome.end.variable,
                crate::script_wire::Value::Bool(true),
            );
            // The owner's passive terminal state (flag, latch, ended
            // visual states ? no authored callouts) is parked for the
            // notice host, which presents it as a plain full projection,
            // when the catalog resolves exactly one. A replacement
            // retires bare and never reaches this branch, so it never
            // spawns a helper.
            if view.owner_view
                && graphs
                    .notice_host_definition(view.notice_definition)
                    .is_some()
            {
                let passive = patched
                    .snapshot
                    .clone()
                    .with_deployment_latch_cleared(MINE_DEPLOYMENT_LATCH)
                    .for_scene_entity(view.wire)
                    .with_visual_states_ended(graphs, codecs);
                self.mine_notice_projection.insert(view.wire, passive);
            }
            // The authored end chain ran at recording time; merge its
            // callouts into this viewer's terminal snapshot. The delta
            // carrier selects them by their authored serials against the
            // acknowledged baseline watermark, exactly like every other
            // scene frame action; a pack without the chain sends the plain
            // flag delta, and a viewer whose baseline has not been
            // acknowledged parks the snapshot for the late pass below.
            let merged = {
                //(owner presentation only): clear the
                // author's deployment latch on the terminal copy so the
                // client leaves the deployed-idle presentation at the
                // event; observers keep the latch exactly as before.
                let snapshot = if view.owner_view {
                    patched
                        .snapshot
                        .with_deployment_latch_cleared(MINE_DEPLOYMENT_LATCH)
                } else {
                    patched.snapshot
                };
                snapshot
                    .for_scene_entity(view.wire)
                    .with_appended_callouts(callouts.into_iter().map(|callout| {
                        crate::script_init::FrameAction {
                            callout,
                            values: Default::default(),
                        }
                    }))
                    .with_visual_states_ended(graphs, codecs)
            };
            let submitted = self
                .scene_views
                .get(&view.wire)
                .is_some_and(|stream| stream.base().is_some());
            // The terminal snapshot stays parked for every viewer that got a
            // delta: an acknowledged one clears it with the `Destroy`, an
            // expired-unacknowledged one re-frames it beside the `Destroy`
            // (same serials, resend-eligible once). A viewer without an
            // acknowledged baseline never receives the delta (nothing is
            // displaying) and gets the bare `Destroy`.

            if view.owner_view {
                // The projection rides the acknowledged scene delta (the
                // same carrier the late pass and the scene-script channel
                // use): authored actions replay at the retirement event,
                // and the withheld `Destroy` still obeys the display
                // window below. A viewer whose stream cannot take the
                // delta yet keeps the snapshot parked for the late pass.
                let submitted = self.submit_mine_terminal_delta(view, &merged, encoder)?;
                if !submitted {
                    self.mine_end_projection.insert(view.wire, merged);
                }
                view.terminal_pending = true;
                view.terminal_acked = false;
                view.terminal_submitted_at = submitted.then_some(clock_ms);
                self.mine_retiring.insert(view.wire, view);
            } else {
                if submitted {
                    self.present_mine_terminal(view, &merged, encoder)?;
                }
                self.mine_retiring.insert(view.wire, view);
                self.push_mine_destroy(view, None);
            }
        }
        // Owner terminals parked behind a pending baseline: the projection
        // framed exactly like an ordinary submit rides out the moment the
        // baseline is acknowledged; the no-acknowledgement bound keeps the
        // wait bounded either way.
        let late: Vec<u32> = self
            .mine_retiring
            .iter()
            .filter(|(_, view)| {
                view.terminal_pending
                    && !view.terminal_acked
                    && view.terminal_submitted_at.is_none()
            })
            .map(|(wire, _)| *wire)
            .collect();
        for wire in late {
            let Some(stream) = self.scene_views.get_mut(&wire) else {
                continue;
            };
            // A viewer with an acknowledged baseline may already have had
            // its watermark cleared by that ack (`awaiting_owner_startup`:
            // acknowledged traffic, no current base) ? that viewer is owed
            // the projection right now. Only a viewer that never received
            // any baseline at all is skipped here.
            if stream.base().is_none() && !stream.awaiting_owner_startup() {
                continue;
            }
            // One projection per retirement: the late pass consumes it, so
            // the no-acknowledgement bound cannot frame it twice.
            let Some(snapshot) = self.mine_end_projection.remove(&wire) else {
                continue;
            };
            let Some(chunk) = encoder.as_ref().and_then(|encoder| {
                encoder
                    .queue_delta(
                        stream,
                        &snapshot,
                        crate::script_stream::DeltaKind::Observer { resend: true },
                        MINE_TERMINAL_FRAME_GRID_MS,
                    )
                    .ok()
                    .flatten()
            }) else {
                continue;
            };
            ensure_script_chunk_fits(
                &chunk.update,
                "mine terminal delta exceeds the datagram budget",
            )?;
            let Some(view) = self.mine_retiring.get_mut(&wire) else {
                continue;
            };
            view.terminal_submitted_at = Some(clock_ms);
            let view = *view;
            self.push(Record {
                update: chunk.update,
                delivery: Delivery::MineScene {
                    view,
                    last: chunk.last,
                },
            });
        }
        // In-flight records the gone views superseded stop being current
        // exactly here; prune so the same pass no longer offers them.
        self.remove_stale();
        let live: Vec<_> = mines.iter().map(|mine| mine.entity).collect();
        for mine in mines {
            if let Some(&view) = self.mine_seen.get(&mine.entity) {
                let wire = view.wire;
                // The create has been acknowledged when the viewer's created
                // set names the wire it saw; the baseline then follows once.
                if self.created.contains(&wire) && !self.scene_views.contains_key(&wire) {
                    if let Some(baseline) = simulation.mine_baseline(mine.entity).as_deref() {
                        if let Some((graphs, codecs)) = simulation.script_graphs_and_codecs() {
                            let encoder = SnapshotEncoder::new(graphs, codecs);
                            // Every viewer ? the thrower included ? receives
                            // the untouched shared frozen baseline: end states
                            // ride only the terminal projection, at the event.
                            self.present_mine_baseline(view, baseline, &encoder)?;
                        }
                    }
                }
                continue;
            }
            let entity = if let Some(&(token, wire)) = self.mine_owner_handoffs.get(&mine.entity) {
                let active = self
                    .body_script
                    .as_ref()
                    .and_then(|body| body.projectiles.as_ref())
                    .is_some_and(|tracker| tracker.contains(token));
                if active || self.projectile_destroys.contains_key(&wire) {
                    continue;
                }
                wire
            } else if let Some(&(batch, wire)) = self.mine_observer_handoffs.get(&mine.entity) {
                if self.observed_projectiles.contains(batch) {
                    continue;
                }
                wire
            } else {
                mine.entity
            };
            if self.mine_retiring.contains_key(&entity)
                || self.mine_seen.values().any(|view| view.wire == entity)
            {
                continue;
            }
            let view = MineView {
                actor: mine.entity,
                generation: mine.generation,
                wire: entity,
                create_sent: false,
                records_in_flight: 0,
                // The durable thrower discriminator, same condition as the
                // component-72 owner link; stored so the terminal record can
                // pick the right retire branch once the handoff maps are gone.
                owner_view: simulation
                    .player_body_by_owner(self.owner)
                    .is_some_and(|body| body.id.entity == mine.owner && body.alive())
                    && self.identity_ready(self.owner),
                terminal_pending: false,
                terminal_acked: false,
                terminal_submitted_at: None,
                terminal_noack_at: 0,
                notice_position_bits: mine.position.map(|axis| (axis as f32).to_bits()),
                notice_team: crate::match_scene::team_bit(mine.team)
                    .map_err(|error| invalid(error.to_string()))?,
                notice_definition: mine.definition,
            };
            let team = crate::match_scene::team_bit(mine.team)
                .map_err(|error| invalid(error.to_string()))?;
            let mut create = Create::new(mine.definition, Vec::new());
            let supports_skin = simulation.script_graphs().is_some_and(|g| {
                g.entity_create_components(mine.definition)
                    .has_skin_override
            });
            create.skin = if supports_skin {
                mine.skin
            } else {
                SkinTheme::default()
            };
            create.position = mine.position.map(|axis| axis as f32);
            let (yaw, body_pitch) = crate::game_combat::mine_room::surface_angles(mine.normal);
            create.movement = Some(Movement {
                position: mine.position,
                yaw,
                body_pitch,
                ..Movement::default()
            });
            create.frame_lead = Some(0);
            // The thrower's own viewer learns the mine's pet-owner reference
            // as its live controller wire (comp 72 = this viewer's owner
            // entity), resolved through the controller-to-body mapping and
            // accepted only under the condition stored in `view.owner_view`.
            if view.owner_view {
                create.components.push(WorldComponent {
                    index: 72,
                    fields: vec![Some(crate::world::ComponentValue::Entity(self.owner))],
                });
            }
            self.push(Record {
                update: EntityUpdate {
                    entity,
                    operation: Some(Operation::Create(Box::new(create))),
                    ..EntityUpdate::default()
                },
                delivery: Delivery::MineActor {
                    view,
                    destroy: false,
                },
            });
            self.push(Record {
                update: EntityUpdate {
                    entity,
                    operation: Some(Operation::Update(vec![WorldComponent {
                        index: 26,
                        fields: vec![Some(crate::world::ComponentValue::Id(team))],
                    }])),
                    ..EntityUpdate::default()
                },
                delivery: Delivery::MineActor {
                    view,
                    destroy: false,
                },
            });
            self.mine_seen.insert(mine.entity, view);
        }
        self.mine_owner_handoffs
            .retain(|actor, _| live.contains(actor));
        self.mine_observer_handoffs
            .retain(|actor, _| live.contains(actor));
        Ok(())
    }
}
