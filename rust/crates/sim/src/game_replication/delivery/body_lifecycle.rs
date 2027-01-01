use super::*;
use crate::game_combat::PlayerSpawnVoice;

impl WorldDelivery {
    pub fn advance_player_respawn(
        &mut self,
        scene: &mut PreparedScene,
        viewer: &PlayerAppearance<'_>,
        tick: u32,
        quanta: u32,
        now: Duration,
    ) -> io::Result<()> {
        let Some(body) = self.body else {
            return Ok(());
        };
        if !scene.simulation().is_player_respawn_due(body.id, now) {
            scene.simulation_mut().sync_player_death_hud(body.id, now);
            self.advance_death_spectate(scene.simulation(), now);
            return Ok(());
        }
        if self.input.work.iter().any(|work| {
            // A partial command encodes work for the old mover. Ordered
            // messages and skin choices get a chance to replace that body.
            !matches!(work, InputWork::Command { pending: None, .. })
        }) {
            return Ok(());
        }
        let Some(entity) = self.next_body(now) else {
            return Ok(());
        };
        // A startup attempt is transactional. A rejected body leaves the
        // corpse and its selection in place without repeating startup.
        scene.simulation_mut().clear_player_respawn(body.id);
        let hero = scene
            .heroes()
            .get(body.hero)
            .cloned()
            .ok_or_else(|| invalid("active player hero is absent from the scene catalog"))?;
        let pose = match scene.simulation_mut().take_player_resurrect_pose(body.id) {
            Some(pos) => Some(pos),
            None => scene.respawn_pose(body.id, tick)?,
        };
        self.switch_at(
            scene,
            viewer,
            tick,
            quanta,
            entity,
            (&hero, body.skin),
            pose,
            BodyTransition::Respawn,
        )
    }

    pub(in crate::game_replication) fn next_body(&self, now: Duration) -> Option<u32> {
        let suffix = self.body.map_or(0, |body| body.id.entity & 0xff);
        (0..255)
            .map(|offset| self.owner | ((suffix + offset) % 255 + 1))
            .find(|&entity| {
                self.bodies.get(&entity).is_none_or(
                    |(_, lifetime)| matches!(lifetime, Lifetime::ReusableAt(at) if now >= *at),
                )
            })
    }

    pub fn advance_body_swap(
        &mut self,
        scene: &mut PreparedScene,
        viewer: &PlayerAppearance<'_>,
        tick: u32,
        quanta: u32,
        now: Duration,
    ) -> io::Result<()> {
        let Some(body) = self.body else {
            return Ok(());
        };
        if self.input.work.iter().any(|work| {
            matches!(
                work,
                InputWork::Command {
                    pending: Some(_),
                    ..
                }
            )
        }) {
            return Ok(());
        }
        let Some(entity) = self.next_body(now) else {
            return Ok(());
        };
        let mut pending_revert = None;
        let swap = {
            let duplicate_revert = scene
                .simulation_mut()
                .take_pending_duplicate_revert_entry(self.owner);
            let is_revert = duplicate_revert.is_some();
            if let Some(pending) = duplicate_revert {
                pending_revert = Some(pending);
            }
            let duplicate_revert = duplicate_revert.map(|p| p.original_body);
            let old_body_template = scene
                .simulation()
                .player_body(body.id)
                .map(|s| s.body_template);
            let is_possessable_entity = old_body_template.is_some_and(|old_body| {
                scene
                    .simulation()
                    .config()
                    .script_graphs
                    .as_ref()
                    .is_some_and(|(g, _)| g.entity_body(old_body).is_some())
            });
            let Some(state) = scene.simulation_mut().player_body_mut(body.id) else {
                return Ok(());
            };
            let Some(new_body) = duplicate_revert.or_else(|| {
                state
                    .runtime
                    .as_mut()
                    .and_then(|runtime| runtime.take_body_swap())
            }) else {
                return Ok(());
            };
            if new_body == state.body_template {
                return Ok(());
            }
            let pose = state.mover.pose();
            let old_body = state.body_template;
            let detached_component = if !is_revert && is_possessable_entity {
                state.runtime.take().and_then(|rt| rt.into_component())
            } else {
                None
            };
            (
                new_body,
                old_body,
                pose.position,
                pose.velocity,
                pose.yaw,
                detached_component,
            )
        };
        scene
            .simulation_mut()
            .retire_boarded_pet(body.id.entity, swap.0);
        if let Some(component) = swap.5 {
            scene.simulation_mut().retain_unpossessed_entity_pet(
                body.id.entity,
                body.hero,
                viewer.team,
                swap.1,
                swap.2,
                swap.3,
                swap.4,
                component,
                tick,
            );
        }
        let mut hero = scene
            .heroes()
            .get(body.hero)
            .cloned()
            .ok_or_else(|| invalid("active player hero is absent from the scene catalog"))?;
        hero.body = swap.0;
        self.switch_at(
            scene,
            viewer,
            tick,
            quanta,
            entity,
            (&hero, body.skin),
            Some((swap.2, swap.4)),
            BodyTransition::Transfer,
        )?;
        if let (Some(pending), Some(new_body)) = (pending_revert, self.body) {
            scene
                .simulation_mut()
                .apply_pending_duplicate_revert(new_body.id, pending, tick);
        }
        Ok(())
    }

    pub fn advance_auto_practice_hero(
        &mut self,
        scene: &mut PreparedScene,
        viewer: &PlayerAppearance<'_>,
        tick: u32,
        quanta: u32,
        now: Duration,
        auto_hero: Option<orpheus_core::HeroGuid>,
    ) -> io::Result<()> {
        let Some(hero_guid) = auto_hero else {
            return Ok(());
        };
        if self.body.is_some() || !self.mode_ready() || self.controller.latest_data() == 0 {
            return Ok(());
        }
        let Some(hero) = scene.heroes().get(hero_guid.raw()).cloned() else {
            return Ok(());
        };
        let Some(entity) = self.next_body(now) else {
            return Ok(());
        };
        let skin = viewer
            .card
            .skins
            .get(&hero.guid)
            .copied()
            .unwrap_or_default();
        self.switch_at(
            scene,
            viewer,
            tick,
            quanta,
            entity,
            (&hero, skin),
            None,
            BodyTransition::Create,
        )
    }

    #[cfg(feature = "lua-mods")]
    pub fn advance_mod_hero_switch(
        &mut self,
        scene: &mut PreparedScene,
        viewer: &PlayerAppearance<'_>,
        tick: u32,
        quanta: u32,
        now: Duration,
    ) -> io::Result<()> {
        let Some(target_hero) = scene.simulation_mut().take_mod_hero_switch(self.owner) else {
            return Ok(());
        };
        let Some(hero) = scene.heroes().get(target_hero).cloned() else {
            return Ok(());
        };
        let Some(entity) = self.next_body(now) else {
            return Ok(());
        };
        let skin = viewer
            .card
            .skins
            .get(&target_hero)
            .copied()
            .unwrap_or_default();
        let current_pose = self
            .body
            .and_then(|body| scene.simulation().player_body(body.id))
            .map(|state| state.mover.pose())
            .filter(|pose| pose.position.into_iter().all(f64::is_finite))
            .map(|pose| (pose.position, pose.yaw));
        // Clear pending wheel/emote inputs targeting the retiring body before switching heroes.
        self.input.work.retain(|item| {
            !matches!(
                item,
                InputWork::WheelAction { .. } | InputWork::WheelUse { .. }
            )
        });
        let transition = if self.body.is_some_and(|body| body.hero == hero.guid) {
            BodyTransition::SkinRefresh
        } else {
            BodyTransition::Create
        };
        self.switch_at(
            scene,
            viewer,
            tick,
            quanta,
            entity,
            (&hero, skin),
            current_pose,
            transition,
        )
    }

    #[cfg(feature = "lua-mods")]
    pub fn advance_mod_skin_override(
        &mut self,
        scene: &mut PreparedScene,
        viewer: &PlayerAppearance<'_>,
        tick: u32,
        quanta: u32,
        now: Duration,
    ) -> io::Result<()> {
        let Some(override_opt) = scene.simulation_mut().take_mod_skin_update(self.owner) else {
            return Ok(());
        };
        let Some(body) = self.body else {
            return Ok(());
        };
        let Some(hero) = scene.heroes().get(body.hero).cloned() else {
            return Ok(());
        };
        let base_skin = viewer
            .card
            .skins
            .get(&body.hero)
            .copied()
            .unwrap_or_default();
        let effective_skin = match override_opt {
            Some(ovr) => crate::world::SkinTheme {
                guid: ovr.skin_guid.unwrap_or(base_skin.guid),
                golden: ovr.golden.unwrap_or(base_skin.golden),
            },
            None => base_skin,
        };
        if effective_skin == body.skin {
            return Ok(());
        }
        let Some(entity) = self.next_body(now) else {
            return Ok(());
        };
        let current_pose = scene
            .simulation()
            .player_body(body.id)
            .map(|state| state.mover.pose())
            .filter(|pose| pose.position.into_iter().all(f64::is_finite))
            .map(|pose| (pose.position, pose.yaw));
        self.switch_at(
            scene,
            viewer,
            tick,
            quanta,
            entity,
            (&hero, effective_skin),
            current_pose,
            BodyTransition::SkinRefresh,
        )
    }

    pub(in crate::game_replication) fn switch(
        &mut self,
        scene: &mut PreparedScene,
        viewer: &PlayerAppearance<'_>,
        tick: u32,
        quanta: u32,
        entity: u32,
        selection: (&Hero, SkinTheme),
    ) -> io::Result<()> {
        self.switch_at(
            scene,
            viewer,
            tick,
            quanta,
            entity,
            selection,
            None,
            BodyTransition::Create,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::game_replication) fn switch_at(
        &mut self,
        scene: &mut PreparedScene,
        viewer: &PlayerAppearance<'_>,
        tick: u32,
        quanta: u32,
        entity: u32,
        selection: (&Hero, SkinTheme),
        override_pose: Option<([f64; 3], i32)>,
        transition: BodyTransition,
    ) -> io::Result<()> {
        let (initial_hero, skin) = selection;
        let mut effective_hero = initial_hero.clone();
        let make_mover = |body_def: u64| -> io::Result<Mover> {
            match override_pose {
                Some((position, yaw)) => {
                    scene.player_spawn_mover_at(body_def, viewer.team, position, yaw)
                }
                None => scene.player_spawn_mover_for_slot(
                    body_def,
                    viewer.team,
                    viewer.slot.max(0) as usize,
                ),
            }
        };
        let mut mover = make_mover(effective_hero.body)?;
        let mut movement = mover.pose();
        let generation = scene
            .simulation()
            .next_player_generation(self.owner, self.generation)?;
        let id = BodyId { entity, generation };
        let body = Body {
            id,
            hero: effective_hero.guid,
            skin,
        };
        let body_filter = crate::match_scene::HERO_BIT | team_bit(viewer.team)?;
        let start_frame = self.input.processed.unwrap_or(tick);
        let slot = u8::try_from(viewer.slot).map_err(invalid)?;
        let start_candidate = |hero_def: &Hero,
                               current_mover: &Mover,
                               current_pose: Movement,
                               is_transfer_spawn: bool| {
            scene
                .owner_body_runtime_for_transfer(
                    hero_def,
                    OwnerBodySpawn {
                        slot,
                        controller: self.owner,
                        entity,
                        body_filter,
                        frame: start_frame,
                        pose: current_pose,
                        eye_position: crate::game_combat::script_eye_position(
                            hero_def.guid,
                            current_mover,
                        ),
                        skin: skin.guid,
                        quanta,
                    },
                    is_transfer_spawn,
                )
                .and_then(|mut runtime| {
                    if let Some(runtime) = &mut runtime {
                        runtime.set_wheel_cosmetics(
                            viewer
                                .card
                                .wheel_cosmetics
                                .get(&hero_def.guid)
                                .copied()
                                .unwrap_or_default(),
                        );
                    }
                    let script = runtime
                        .as_deref()
                        .map(|runtime| {
                            BodyScript::new(body, start_frame, self.input.processed, runtime)
                        })
                        .transpose()?;
                    Ok((runtime, script))
                })
        };
        let candidate = start_candidate(
            &effective_hero,
            &mover,
            movement,
            transition == BodyTransition::Transfer,
        );
        let (mut runtime, mut script) = match candidate {
            Ok(candidate) => candidate,
            Err(error) => {
                self.record_diagnostic(format!(
                    "body startup rejected for controller {:08X}: {error}",
                    self.owner
                ));
                return Ok(());
            }
        };
        // If startup statescript immediately requested possession of an authored alternate
        // hero body (e.g. STU_B6E3C77D + STU_CA861E44), swap directly before creating on wire.
        // A mid-life possession transfer already selected its alternate body.
        if transition != BodyTransition::Transfer {
            if let Some(swap_body) = runtime
                .as_mut()
                .and_then(|rt| rt.take_body_swap())
                .filter(|&b| b != effective_hero.body)
            {
                let mut swapped_hero = effective_hero.clone();
                swapped_hero.body = swap_body;
                match make_mover(swapped_hero.body) {
                    Ok(swapped_mover) => {
                        let swapped_movement = swapped_mover.pose();
                        match start_candidate(
                            &swapped_hero,
                            &swapped_mover,
                            swapped_movement,
                            false,
                        ) {
                            Ok((Some(swapped_rt), swapped_script)) => {
                                effective_hero = swapped_hero;
                                mover = swapped_mover;
                                movement = swapped_movement;
                                runtime = Some(swapped_rt);
                                script = swapped_script;
                            }
                            Ok((None, _)) => {
                                self.record_diagnostic(format!(
                                    "body swap startup returned None for {:016X} -> {:016X}",
                                    effective_hero.body, swap_body
                                ));
                            }
                            Err(error) => {
                                self.record_diagnostic(format!(
                                    "body swap startup rejected for {:016X} -> {:016X}: {error}",
                                    effective_hero.body, swap_body
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        self.record_diagnostic(format!(
                            "body swap mover rejected for {:016X} -> {:016X}: {error}",
                            effective_hero.body, swap_body
                        ));
                    }
                }
            }
        }
        // Queue on the final startup candidate, before the corpse is replaced.
        let spawn_voice = match transition {
            BodyTransition::Create => PlayerSpawnVoice::HeroSelect,
            BodyTransition::Respawn => {
                match runtime.as_mut().map_or(Ok(0), |rt| rt.receive_respawn()) {
                    // With a reset recipient, the authored lifecycle owns the cue.
                    Ok(0) => PlayerSpawnVoice::Respawn,
                    Ok(_) => PlayerSpawnVoice::None,
                    Err(error) => {
                        orpheus_core::log_warn!(
                            "body_lifecycle",
                            "body respawn rejected for controller {:08X}: {error}",
                            self.owner
                        );
                        return Ok(());
                    }
                }
            }
            BodyTransition::SkinRefresh | BodyTransition::Transfer => PlayerSpawnVoice::None,
        };
        let pose = owner_pose(movement);
        let hero = &effective_hero;
        let body_create_input = BodyCreate {
            entity,
            hero,
            team_bit: body_filter,
            position: pose.position,
            yaw: pose.yaw,
            skin,
            vitals: runtime.as_deref().and_then(OwnerBodyRuntime::vitals),
        };
        let pet_owner = runtime.as_deref().and_then(OwnerBodyRuntime::pet_owner);
        let create = crate::game_body::body_create_with_pet_owner(
            BodyCreate {
                entity,
                hero,
                team_bit: body_filter,
                position: pose.position,
                yaw: pose.yaw,
                skin,
                vitals: body_create_input.vitals,
            },
            BodyView::Owner {
                pose: Some(pose),
                leases: runtime
                    .as_deref()
                    .and_then(OwnerBodyRuntime::projectile_leases)
                    .map_or(&[], ProjectileLeases::blocks),
            },
            scene.pools(),
            pet_owner,
        );
        let observer_create = crate::game_body::body_create_with_pet_owner(
            body_create_input,
            BodyView::Observer,
            scene.pools(),
            pet_owner,
        );
        let possession = Possession {
            body: entity,
            hero: hero.guid,
            skin: (skin.guid != 0).then_some(skin.guid),
        };
        let mut controller = self.controller.clone();
        let open = self.assembly_confirmed;
        let frame = self.selection_frame(scene, open, Some(hero.guid))?;
        let controller_full = controller.latest_data() == 0;
        let close = if (controller_full || frame.skins != self.controller_skins)
            && !self.controller_phase_ready(scene)
        {
            None
        } else {
            Self::controller_chunk(
                &mut controller,
                scene,
                self.command_ack(tick),
                frame,
                self.controller_skins,
            )?
        };

        let state = PlayerBodyState::new(
            id,
            self.owner,
            slot,
            viewer.team,
            hero.guid,
            mover,
            runtime,
            start_frame,
            Some(observer_create),
        )
        .with_body_template(hero.body);
        if transition == BodyTransition::Transfer {
            scene.simulation_mut().swap_player_body(state)?;
        } else {
            if let Some(control) = self.temporary_control.take() {
                if control.active {
                    scene
                        .simulation_mut()
                        .stop_temporary_control(control.source, control.lease.target);
                }
            }
            if transition == BodyTransition::Create {
                scene
                    .simulation_mut()
                    .clear_owner_duplicate_reverts(self.owner);
            }
            scene
                .simulation_mut()
                .spawn_player_body_with_voice(state, spawn_voice)?;
        }
        if let Err(err) = scene.simulation_mut().step_room_membership(tick) {
            self.record_diagnostic(format!("room membership on spawn: {err}"));
        }
        self.controller = controller;
        self.generation = generation;
        self.bodies.insert(entity, (generation, Lifetime::Live));
        self.created.remove(&entity);
        self.control_body_round = scene.control_round().map(|round| round.round_index);
        let old = self.body.replace(body);
        self.cancel_body_script(None);
        self.body_script = script;
        self.bound = None;
        self.death_started_at = None;
        self.death_view_target = None;
        self.select_open = open;
        self.push(Record {
            update: create,
            delivery: Delivery::CreateBody(id),
        });
        self.push(Record {
            update: EntityUpdate {
                entity: self.owner,
                operation: Some(Operation::Update(
                    viewer.card.possession_components(possession),
                )),
                ..EntityUpdate::default()
            },
            delivery: Delivery::Possession(id),
        });
        if let Some(old) = old {
            self.retire_body(old.id);
        }
        self.controller_pending = close.is_none().then_some(frame);
        self.presentation_due |= self.controller_pending.is_some();
        if let Some(close) = close {
            self.controller_skins = frame.skins;
            if controller_full {
                self.note_controller_full(frame);
            }
            self.push(close);
        }
        self.remove_stale();
        Ok(())
    }

    pub(in crate::game_replication) fn retire_body(&mut self, id: BodyId) {
        if self
            .pending_owner_correction
            .is_some_and(|pending| pending.id == id)
        {
            self.pending_owner_correction = None;
        }
        if self
            .detached_motion
            .as_ref()
            .is_some_and(|(owner, _)| *owner == id)
        {
            self.detached_motion = None;
        }
        self.created.remove(&id.entity);
        self.health_updates.remove(&id.entity);
        self.bodies
            .insert(id.entity, (id.generation, Lifetime::Retiring));
        self.push(Record {
            update: EntityUpdate {
                entity: id.entity,
                operation: Some(Operation::Destroy),
                ..EntityUpdate::default()
            },
            delivery: Delivery::DestroyBody(id),
        });
    }

    pub(in crate::game_replication) fn controller_chunk(
        controller: &mut Stream,
        scene: &PreparedScene,
        command_frame: u32,
        frame: ControllerFrame<'_>,
        previous_skins: bool,
    ) -> io::Result<Option<Record>> {
        if controller.data_in_flight() {
            return Ok(None);
        }
        let chunk = if controller.latest_data() == 0 {
            controller.full_owner(command_frame, |cmfd| {
                scene.controller().controller_frame(cmfd, frame)
            })
        } else {
            controller.reliable_owner_delta(command_frame, |cmfd| {
                scene
                    .controller()
                    .selection_delta(cmfd, frame, frame.skins != previous_skins)
            })
        }
        .map_err(invalid)?;
        Ok(Some(Record::script(
            chunk,
            frame.hero.is_some() && !frame.select_open,
        )))
    }

    pub(crate) fn selection_frame(
        &mut self,
        scene: &PreparedScene,
        open: bool,
        hero: Option<u64>,
    ) -> io::Result<ControllerFrame<'static>> {
        let assembling = if self.viewer_team < 2
            && scene.has_objective_presenter()
            && scene.custom_mode_view().is_some()
        {
            scene.picker_assembling(&mut self.picker, self.viewer_team, self.owner)?
        } else {
            open && !scene.map().pve_encounter
                && (self.controller.latest_data() == 0
                    || scene.map().mode_guid == crate::game_content::PRACTICE_RANGE_MODE
                    || matches!(
                        scene.selected_phase(),
                        Some(MatchPhase::Waiting | MatchPhase::Assemble)
                    ))
        };
        let target_console = (scene.map().hero_target_console.is_some()
            && scene.controller().has_target_console())
        .then(|| {
            let picker_body = if self.practice_target_picker_open {
                self.body.map_or(0, |b| b.id.entity)
            } else {
                0
            };
            (
                picker_body,
                scene.simulation().practice_target_hero().unwrap_or(0),
            )
        });
        Ok(ControllerFrame {
            select_open: open,
            skins: assembling,
            hide_assemble: scene.hide_assemble(),
            disallow_select: self
                .body
                .is_some_and(|b| !scene.player_in_spawn_room(b.id.entity)),
            hero,
            confirmed_hero: self.assembly_choice.filter(|_| self.assembly_confirmed),
            send_selection: self.refresh_selection
                || scene.has_objective_presenter()
                || open != self.select_open,
            objective: scene.hero_select_objective(self.viewer_team),
            select_locked: self.select_lock_wanted(scene),
            target_console,
            ..ControllerFrame::default()
        })
    }

    /// Retail 288B lock: outside a hero-select zone (spawn room) the
    /// client must not be able to open its own picker locally.
    pub(in crate::game_replication) fn select_lock_wanted(&self, scene: &PreparedScene) -> bool {
        let Some(body) = self.body else {
            return false;
        };
        scene.hero_select_zoned()
            && !self.assembly_confirmed
            && !scene.holds_assembly_spawn(self.viewer_team)
            && !scene.player_in_spawn_room(body.id.entity)
    }

    pub(in crate::game_replication) fn note_controller_full(&mut self, frame: ControllerFrame<'_>) {
        self.controller_allow_select = !frame.disallow_select;
        self.controller_select_locked = frame.select_locked;
        self.controller_target_console = frame.target_console;
    }

    pub(in crate::game_replication) fn sync_target_console(
        &mut self,
        scene: &PreparedScene,
        tick: u32,
    ) -> io::Result<()> {
        if scene.map().hero_target_console.is_none()
            || !scene.controller().has_target_console()
            || self.controller.latest_data() == 0
            || self.controller.data_in_flight()
        {
            return Ok(());
        }
        let picker_body = if self.practice_target_picker_open {
            self.body.map_or(0, |b| b.id.entity)
        } else {
            0
        };
        let target_hero = scene.simulation().practice_target_hero().unwrap_or(0);
        let desired = Some((picker_body, target_hero));
        if desired == self.controller_target_console {
            return Ok(());
        }
        let command_frame = self.command_ack(tick);
        let chunk = self
            .controller
            .reliable_owner_delta(command_frame, |cmfd| {
                scene
                    .controller()
                    .target_console_delta(cmfd, picker_body, target_hero)
                    .and_then(|delta| delta.ok_or(crate::script_wire::WireError::SlotOutOfRange))
            })
            .map_err(invalid)?;
        self.controller_target_console = desired;
        self.push(Record::script(chunk, !self.select_open));
        self.remove_stale();
        Ok(())
    }

    pub(in crate::game_replication) fn sync_select_lock(
        &mut self,
        scene: &PreparedScene,
        tick: u32,
    ) -> io::Result<()> {
        let locked = self.select_lock_wanted(scene);
        if locked == self.controller_select_locked
            || !scene.controller().has_select_lock()
            || self.controller.latest_data() == 0
            || self.controller.data_in_flight()
        {
            return Ok(());
        }
        let command_frame = self.command_ack(tick);
        let chunk = self
            .controller
            .reliable_owner_delta(command_frame, |cmfd| {
                scene
                    .controller()
                    .select_lock_delta(cmfd, locked)
                    .and_then(|delta| delta.ok_or(crate::script_wire::WireError::SlotOutOfRange))
            })
            .map_err(invalid)?;
        self.controller_select_locked = locked;
        self.push(Record::script(chunk, !self.select_open));
        self.remove_stale();
        Ok(())
    }

    pub(in crate::game_replication) fn queue_controller(
        &mut self,
        scene: &PreparedScene,
        tick: u32,
        open: bool,
        hero: Option<u64>,
    ) -> io::Result<()> {
        let command_frame = self.command_ack(tick);
        let frame = self.selection_frame(scene, open, hero)?;
        let full = self.controller.latest_data() == 0;
        self.select_open = open;
        if (full || frame.skins != self.controller_skins) && !self.controller_phase_ready(scene) {
            self.controller_pending = Some(frame);
            self.presentation_due = true;
            return Ok(());
        }
        let record = Self::controller_chunk(
            &mut self.controller,
            scene,
            command_frame,
            frame,
            self.controller_skins,
        )?;
        self.controller_pending = record.is_none().then_some(frame);
        if let Some(record) = record {
            self.controller_skins = frame.skins;
            if full {
                self.note_controller_full(frame);
            }
            self.push(record);
        }
        self.remove_stale();
        Ok(())
    }

    pub(in crate::game_replication) fn near_practice_console_at(&self, pos: [f64; 3]) -> bool {
        let Some(console) = self.practice_console_pos else {
            return false;
        };
        (pos[0] - console[0]).hypot(pos[2] - console[2]) <= 2.2
            && (pos[1] - console[1]).abs() <= 2.0
    }

    pub(in crate::game_replication) fn near_practice_console(&self, scene: &PreparedScene) -> bool {
        let Some(body) = self.body else {
            return false;
        };
        let Some(pos) = scene.simulation().player_position(body.id.entity) else {
            return false;
        };
        self.near_practice_console_at(pos)
    }

    pub(in crate::game_replication) fn sync_allow_select(
        &mut self,
        scene: &PreparedScene,
        tick: u32,
    ) -> io::Result<()> {
        let allow = self.body.is_none()
            || self
                .body
                .is_some_and(|b| scene.player_in_spawn_room(b.id.entity));
        if allow == self.controller_allow_select
            || self.controller.latest_data() == 0
            || self.controller.data_in_flight()
        {
            return Ok(());
        }
        let command_frame = self.command_ack(tick);
        let chunk = self
            .controller
            .reliable_owner_delta(command_frame, |cmfd| {
                scene.controller().allow_select_delta(cmfd, allow)
            })
            .map_err(invalid)?;
        self.controller_allow_select = allow;
        self.push(Record::script(chunk, !self.select_open));
        self.remove_stale();
        Ok(())
    }

    pub fn movement(
        &self,
        scene: &PreparedScene,
        tick: u32,
    ) -> Result<Vec<EntityUpdate>, CombatError> {
        if !self
            .started
            .is_some_and(|started| tick.saturating_sub(started) >= BOT_RECORD_DELAY)
        {
            return Ok(Vec::new());
        }
        let mut updates: Vec<_> = scene
            .bots()?
            .filter(|bot| self.created.contains(&bot.entity) && bot.record_due(tick, SEND_EVERY))
            .map(|bot| EntityUpdate {
                entity: bot.entity,
                movement: Some(bot.movement(tick)),
                ..EntityUpdate::default()
            })
            .collect();
        // The room already selected this world send, which can fall between
        // exact cadence multiples when the clock skips simulation ticks.
        for (entity, mut movement) in scene
            .simulation()
            .observer_player_movements(self.owner, tick)
        {
            if self.created.contains(&entity) {
                if let Some(frame) = movement.frame {
                    if frame > tick {
                        movement.frame = Some(tick);
                    }
                }
                updates.push(EntityUpdate {
                    entity,
                    movement: Some(movement),
                    ..EntityUpdate::default()
                });
            }
        }
        let active_temp_target = self
            .temporary_control
            .as_ref()
            .filter(|control| control.active)
            .map(|control| control.lease.target);
        updates.extend(
            scene
                .simulation()
                .published_pet_movements()
                .filter(|update| {
                    active_temp_target != Some(update.entity)
                        && self.tracks_current_bot(update.entity)
                        && self.created.contains(&update.entity)
                        && scene
                            .simulation()
                            .pet_staged_reveal_frame(update.entity)
                            .is_none_or(|reveal_frame| {
                                tick >= reveal_frame
                                    && self
                                        .scene_views
                                        .get(&update.entity)
                                        .is_some_and(|stream| stream.base().is_some())
                            })
                })
                .map(|mut update| {
                    if let Some(movement) = update.movement.as_mut() {
                        if let Some(frame) = movement.frame {
                            if frame > tick {
                                movement.frame = Some(tick);
                            }
                        }
                    }
                    update
                }),
        );
        Ok(updates)
    }
}
