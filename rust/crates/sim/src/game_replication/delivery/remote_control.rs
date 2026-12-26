//! Temporary possession keeps the player's original ECS body and VM alive.

use super::*;

impl WorldDelivery {
    pub(super) fn queue_temporary_possession(&mut self) {
        let Some(control) = &self.temporary_control else {
            return;
        };
        let Some(body) = self.body.filter(|b| b.id == control.source) else {
            return;
        };
        let (target, components) = if control.active {
            (
                control.lease.target,
                Possession::temporary_control(
                    control.lease.target,
                    control.source.entity,
                    body.hero,
                ),
            )
        } else {
            (
                control.source.entity,
                Possession {
                    body: control.source.entity,
                    hero: body.hero,
                    skin: None,
                }
                .components(),
            )
        };
        self.push(Record {
            update: EntityUpdate {
                entity: self.owner,
                operation: Some(Operation::Update(components.to_vec())),
                ..Default::default()
            },
            delivery: Delivery::TemporaryPossession {
                source: body.id,
                target,
            },
        });
    }

    pub(super) fn refresh_temporary_control(
        &mut self,
        scene: &mut PreparedScene,
        frame_us: u32,
    ) -> io::Result<()> {
        let Some(source) = self.body.map(|b| b.id) else {
            return Ok(());
        };
        let requested = scene
            .simulation_mut()
            .temporary_control_request(source)
            .filter(|lease| {
                scene
                    .simulation()
                    .controllable_pet(source, lease.target)
                    .is_some()
                    && self.created.contains(&lease.target)
                    && self
                        .scene_views
                        .get(&lease.target)
                        .is_none_or(|view| view.base().is_some())
            });
        let current = self
            .temporary_control
            .as_ref()
            .filter(|control| control.active && control.source == source)
            .map(|control| control.lease);
        if current == requested {
            return Ok(());
        }
        let mut returning_to_owner = false;
        if let Some(control) = &mut self.temporary_control {
            scene
                .simulation_mut()
                .stop_temporary_control(control.source, control.lease.target);
            if control.active && requested.is_none() {
                returning_to_owner = true;
            }
            control.active = false;
            control.possession_acked = false;
        }
        if returning_to_owner {
            if let Some(body_script) = self
                .body_script
                .as_mut()
                .filter(|script| script.id == source)
            {
                body_script.open_return_smoothing_window(frame_us);
            }
        }
        if let Some(lease) = requested {
            let Some((definition, position, yaw, team)) =
                scene.simulation().controllable_pet(source, lease.target)
            else {
                return Ok(());
            };
            let (sim, rays) = scene.simulation_and_rays();
            let position = sim.temporary_control_spawn_position(lease.target, position, Some(rays));
            let mover = scene.player_spawn_mover_at(definition, team, position, yaw)?;
            if scene
                .simulation_mut()
                .start_temporary_control(source, lease.target, mover)
            {
                // Drop any observer stream for this pet so only the owner
                // `TemporaryControlDelivery::stream` drives it while possessed.
                self.scene_views.remove(&lease.target);
                self.observer_clean_identities.remove(&lease.target);
                self.temporary_control = Some(TemporaryControlDelivery {
                    source,
                    lease,
                    active: true,
                    possession_acked: false,
                    stream: BodyStream::new(lease.target),
                });
            }
        }
        self.queue_temporary_possession();
        self.remove_stale();
        Ok(())
    }

    pub(super) fn drive_temporary_control(
        &mut self,
        scene: &mut PreparedScene,
        command: Command,
        frame_us: u32,
        budget: usize,
    ) -> io::Result<Command> {
        self.refresh_temporary_control(scene, frame_us)?;
        let Some((source, lease)) = self
            .temporary_control
            .as_ref()
            .filter(|control| control.active)
            .map(|control| (control.source, control.lease))
        else {
            return Ok(command);
        };
        let team = scene
            .simulation()
            .player_body(source)
            .map_or(self.viewer_team, |p| p.team);
        let frame = scene.simulation().movement_contact_frame();
        let blockers = frame.as_ref().map_or_else(Vec::new, |frame| {
            self.owner_movement_blockers(frame, lease.target, team)
        });
        let (simulation, rays) = scene.simulation_and_rays();
        simulation.advance_temporary_control(
            source,
            lease.target,
            command,
            rays,
            f64::from(frame_us) / 1_000_000.0,
            budget,
            &blockers,
        )?;
        let Some(body) = simulation.player_body(source) else {
            return Ok(command);
        };
        let pose = body.mover.pose();
        Ok(Command {
            frame: command.frame,
            yaw: pose.yaw,
            pitch: pose.pitch,
            ..Default::default()
        })
    }

    pub(super) fn present_temporary_control(
        &mut self,
        scene: &PreparedScene,
        _tick: u32,
    ) -> io::Result<()> {
        let references = self.projectile_reference_aliases(scene.simulation());
        let Some(control) = &mut self.temporary_control else {
            return Ok(());
        };
        if !control.active
            || !control.possession_acked
            || !self.created.contains(&control.lease.target)
        {
            return Ok(());
        }
        if control.stream.pending().next().is_some() {
            return Ok(());
        }
        control.stream.create_arrived();
        let Some(projection) = scene
            .simulation()
            .temporary_control_projection(control.lease.target)
        else {
            return Ok(());
        };
        let encoder = projection.encoder;
        let chunk = if let Some((_, base)) = control.stream.base() {
            let command_frame = scene
                .simulation()
                .temporary_control_command_frame(control.lease.target)
                .unwrap_or(0);
            let same_frame = command_frame > 0 && command_frame == control.stream.command_frame();
            let Some(kind) = control
                .stream
                .owner_kind(command_frame, same_frame, false)
                .map_err(invalid)?
            else {
                return Ok(());
            };
            let mut snapshot = match encoder.project_next(projection.snapshot, base) {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    orpheus_core::log_warn!(
                        "remote_control",
                        "temporary control delta projection skipped on {:08X}: {error}",
                        control.lease.target
                    );
                    return Ok(());
                }
            };
            snapshot.map_entity_references(|id| references.resolve(id));
            if same_frame && &snapshot == control.stream.latest_snapshot().unwrap_or(base) {
                return Ok(());
            }
            encoder
                .queue_delta(&mut control.stream, &snapshot, kind, 16)
                .map_err(invalid)?
        } else {
            let mut snapshot = match encoder.project(projection.snapshot, View::Owner) {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    let selected: Vec<u16> = projection
                        .snapshot
                        .instances
                        .keys()
                        .copied()
                        .filter(|&id| {
                            let mut cur = Some(id);
                            while let Some(cid) = cur {
                                let Some(inst) = projection.snapshot.instances.get(&cid) else {
                                    return false;
                                };
                                if inst.is_server_only()
                                    || encoder.graphs.graph(inst.graph).is_none_or(|g| {
                                        projection.snapshot.diagnostics.iter().any(|d| {
                                            d.site.instance == cid
                                                && crate::script_snapshot_wire::SnapshotEncoder::scene_diagnostic_blocks(g, d)
                                        })
                                    })
                                {
                                    return false;
                                }
                                cur = inst.parent.map(|p| p.0);
                            }
                            true
                        })
                        .collect();
                    match encoder
                        .project_owner_selected(projection.snapshot, &selected)
                        .ok()
                        .filter(|_| !selected.is_empty())
                    {
                        Some(snapshot) => snapshot,
                        None => {
                            orpheus_core::log_warn!(
                                "remote_control",
                                "temporary control initial projection skipped on {:08X}: {error}",
                                control.lease.target
                            );
                            return Ok(());
                        }
                    }
                }
            };
            snapshot.map_entity_references(|id| references.resolve(id));
            Some(
                encoder
                    .queue_full_replaying_callouts(&mut control.stream, &snapshot)
                    .map_err(invalid)?,
            )
        };
        let Some(chunk) = chunk else {
            return Ok(());
        };
        ensure_script_chunk_fits(
            &chunk.update,
            "controlled character owner frame exceeds datagram budget",
        )?;
        let source = control.source;
        let target = control.lease.target;
        self.push(Record {
            update: chunk.update,
            delivery: Delivery::TemporaryControlScript {
                source,
                target,
                last: chunk.last,
            },
        });
        Ok(())
    }

    pub fn advance_death_spectate(
        &mut self,
        simulation: &crate::game_combat::RoomSimulation,
        now: Duration,
    ) {
        let Some(body) = self.body else {
            self.death_started_at = None;
            self.death_view_target = None;
            return;
        };
        if simulation.pending_player_respawn(body.id).is_none() {
            self.death_started_at = None;
            self.death_view_target = None;
            return;
        }
        let started = *self.death_started_at.get_or_insert(now);
        if now.saturating_sub(started) < Duration::from_millis(1500) {
            return;
        }
        let own_pos = simulation
            .player_body(body.id)
            .map(|s| s.mover.pose().position)
            .unwrap_or([0.0; 3]);
        let next_target = simulation
            .living_allies_for_spectate(self.viewer_team, body.id.entity)
            .into_iter()
            .filter(|(wire, _)| self.created.contains(wire))
            .min_by(|(wa, pa), (wb, pb)| {
                let da = (pa[0] - own_pos[0])
                    .hypot(pa[2] - own_pos[2])
                    .hypot(pa[1] - own_pos[1]);
                let db = (pb[0] - own_pos[0])
                    .hypot(pb[2] - own_pos[2])
                    .hypot(pb[1] - own_pos[1]);
                da.total_cmp(&db).then_with(|| wa.cmp(wb))
            })
            .map(|(wire, _)| wire);
        if next_target != self.death_view_target {
            let target_entity = next_target.unwrap_or(body.id.entity);
            self.push(Record {
                update: EntityUpdate {
                    entity: self.owner,
                    operation: Some(Operation::Update(vec![Possession::death_spectate(
                        body.id.entity,
                        target_entity,
                    )])),
                    ..Default::default()
                },
                delivery: Delivery::TemporaryPossession {
                    source: body.id,
                    target: target_entity,
                },
            });
            self.death_view_target = next_target;
        }
    }
}
