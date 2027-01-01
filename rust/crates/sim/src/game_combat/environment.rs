//! Settle authored map hazards from a room's final actor poses.

use std::time::Duration;

use crate::{map_environment::MapEnvironment, vitals::Death};

use super::{CombatError, JumpPadCooldownComponent, PlayerBodyState, RoomSimulation};

#[cfg(test)]
mod tests;

impl RoomSimulation {
    pub(super) fn ultimate_station_creates(&self) -> Vec<crate::world::EntityUpdate> {
        use crate::world::{Create, EntityUpdate, Operation};
        let Some(station) = &self.config().environment.ultimate_station else {
            return Vec::new();
        };
        // Static room IDs below the first player's allocation for the synthetic
        // Practice Range convenience station; entity definitions come from config.
        const STATION_ENTITY_BASE: u32 = 0xa000_00e8;
        station
            .visuals
            .iter()
            .enumerate()
            .filter_map(|(index, visual)| {
                let definition = visual.definition_guid()?;
                let entity = STATION_ENTITY_BASE.checked_add(index as u32)?;
                let mut create = Create::new(definition, vec![]);
                let [x, y, z] = station.position;
                create.position = [x as f32, (y + visual.height_offset) as f32, z as f32];
                Some(EntityUpdate {
                    entity,
                    operation: Some(Operation::Create(Box::new(create))),
                    ..Default::default()
                })
            })
            .collect()
    }

    fn step_ultimate_station(&mut self) {
        let Some(station) = self.config().environment.ultimate_station.clone() else {
            return;
        };
        let entities: Vec<_> = self
            .actors_index()
            .players_by_wire
            .values()
            .copied()
            .collect();
        for entity in entities {
            let Some(mut body) = self.world.get_mut::<PlayerBodyState>(entity) else {
                continue;
            };
            if !body.alive() || !station.contains(body.mover.pose().position) {
                body.used_ultimate_station = false;
                continue;
            }
            if !body.used_ultimate_station {
                let body_wire = body.id.entity;
                if let Some(runtime) = body.runtime.as_mut() {
                    body.used_ultimate_station = runtime.refill_ultimate().unwrap_or_else(|e| {
                        orpheus_core::log_warn!(
                            "ultimate_station",
                            "could not charge body {body_wire:08x}: {e}"
                        );
                        false
                    });
                }
            }
        }
    }

    pub fn spawn_room_visuals(
        &self,
    ) -> Option<(
        &[crate::map_environment::SpawnRoomVisual],
        crate::script_snapshot_wire::SnapshotEncoder<'_>,
    )> {
        let config = self.config();
        let (graphs, _) = config.script_graphs.as_ref()?;
        let codecs = config.script_codecs.as_deref()?;
        Some((
            &config.environment.spawn_room_visuals,
            crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs),
        ))
    }

    pub fn in_hero_change_room(
        &self,
        mode: u64,
        team: u8,
        feet: [f64; 3],
        active_spawn: [f64; 3],
    ) -> bool {
        self.config()
            .environment
            .allows_hero_change(mode, team, feet, active_spawn)
    }

    #[cfg(test)]
    pub(crate) fn configured_health_pack_ids(&self) -> Vec<u32> {
        self.config()
            .environment
            .health_packs()
            .iter()
            .filter_map(|pack| pack.placeable)
            .collect()
    }

    pub fn set_environment(&mut self, environment: MapEnvironment) {
        self.config_mut().environment = environment;
    }

    pub fn player_respawn_delay(&self, mode: u64) -> Option<Duration> {
        self.config().environment.player_respawn_delay(mode)
    }

    /// `delay` cut to the limit a Workshop program set for this player.
    pub fn limited_respawn_delay(&self, owner: u32, delay: Duration) -> Duration {
        let limits = &self.services().workshop_state.respawn_limits;
        limits.get(&owner).map_or(delay, |&limit| delay.min(limit))
    }

    pub(crate) fn player_position(&self, wire: u32) -> Option<[f64; 3]> {
        let &entity = self.actors_index().players_by_wire.get(&wire)?;
        let state = self.world.get::<PlayerBodyState>(entity)?;
        Some(state.mover.pose().position)
    }

    /// Whether this room defines hero-select zones (spawn rooms) at all.
    pub(crate) fn hero_select_zoned(&self) -> bool {
        self.world
            .contains_resource::<crate::room_membership::RoomMembership>()
            || self.services().pvp_objective.is_some()
    }

    pub(crate) fn player_in_spawn_room(&self, wire: u32) -> bool {
        let Some(&entity) = self.actors_index().players_by_wire.get(&wire) else {
            return false;
        };
        let Some(state) = self.world.get::<PlayerBodyState>(entity) else {
            return false;
        };
        state.alive()
            && state
                .runtime
                .as_ref()
                .is_some_and(|runtime| runtime.has_room_membership())
    }

    pub(crate) fn step_room_membership(&mut self, frame: u32) -> Result<(), CombatError> {
        use crate::{
            room_membership::RoomMembership, room_script_world::components::ScriptEnvResource,
        };
        if !self.world.contains_resource::<RoomMembership>() {
            return Ok(());
        }
        // The whole Workshop Chamber is a spawn room in Skirmish; healing there would undo all
        // damage a Workshop mode deals. Without a mode the map heals as usual.
        let healing_allowed = !self.has_workshop_program()
            || self.config().map_guid != Some(crate::game_content::WORKSHOP_CHAMBER_MAP);
        #[cfg(any(test, feature = "test-support"))]
        let healing_allowed = healing_allowed && !self.config().disable_practice_spawn_heal;
        let facts = self
            .pvp_objective()
            .map_or(crate::room_membership::ModeFacts::default(), |round| {
                round.membership_objective()
            });
        let needs_spatial = self.spatial().spatial_frame.is_none()
            || self
                .spatial()
                .spatial_frame
                .as_ref()
                .is_some_and(|(sf_frame, sf)| {
                    *sf_frame != frame
                        || self
                            .actors_index()
                            .players_by_wire
                            .keys()
                            .any(|wire| sf.actor_hero(*wire).is_none())
                });
        if needs_spatial {
            self.spatial_mut().spatial_frame = None;
            self.prepare_spatial_frame(frame)?;
        }
        let spatial = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, frame)| std::sync::Arc::clone(frame));
        {
            let mut env = self.world.resource_mut::<ScriptEnvResource>();
            env.spatial_frame = spatial;
            env.frame = frame;
        }
        let publications = self
            .world
            .resource_scope(
                |world, mut membership: bevy_ecs::change_detection::Mut<'_, RoomMembership>| {
                    membership.sample(world, frame, facts)
                },
            )
            .map_err(CombatError::RoomMembership)?;
        let players: Vec<_> = self
            .actors_index()
            .players_by_wire
            .values()
            .copied()
            .collect();
        for entity in players {
            let Some(mut state) = self.world.get_mut::<PlayerBodyState>(entity) else {
                continue;
            };
            if let Some(runtime) = state.runtime.as_mut() {
                runtime
                    .reconcile_room_membership(&publications, frame, healing_allowed)
                    .map_err(CombatError::RoomMembership)?;
            }
        }
        Ok(())
    }

    fn step_practice_ult_refill(&mut self, tick: u32) {
        const REFILL_DELAY_TICKS: u32 = 125;
        let has_ult_station = self.config().environment.ultimate_station.is_some();
        let entities: Vec<bevy_ecs::entity::Entity> = self
            .actors_index()
            .players_by_wire
            .values()
            .copied()
            .collect();
        for entity in entities {
            let mut tracker = self
                .world
                .get::<super::ecs_components::PracticeUltRefillComponent>(entity)
                .copied()
                .unwrap_or_default();
            let Some(mut body) = self.world.get_mut::<PlayerBodyState>(entity) else {
                continue;
            };
            let mut refill_diag = None;
            if !body.alive() {
                tracker.was_ult_active = false;
                tracker.refill_at_tick = None;
                if let Some(rt) = body.runtime.as_mut() {
                    rt.set_ult_charge_inhibited(false);
                }
            } else if let Some(rt) = body.runtime.as_mut() {
                let ult_active = rt.is_ult_active();
                rt.set_ult_charge_inhibited(ult_active);
                if has_ult_station {
                    if ult_active {
                        tracker.refill_at_tick = None;
                    } else if tracker.was_ult_active {
                        tracker.refill_at_tick = Some(tick.saturating_add(REFILL_DELAY_TICKS));
                    } else if tracker.refill_at_tick.is_some_and(|t| tick >= t) {
                        if let Err(err) = rt.refill_ultimate() {
                            refill_diag = Some(format!("ult station refill: {err}"));
                        }
                        tracker.refill_at_tick = None;
                    }
                }
                tracker.was_ult_active = ult_active;
            }
            if has_ult_station {
                if let Ok(mut ent) = self.world.get_entity_mut(entity) {
                    ent.insert(tracker);
                }
            }
            if let Some(msg) = refill_diag {
                self.record_diagnostic(msg);
            }
        }
    }

    pub(super) fn settle_environment(
        &mut self,
        tick: u32,
        now: Duration,
    ) -> Result<(), CombatError> {
        self.step_placed_pickups(tick, now)?;
        self.step_environment_motion(tick, now)?;
        self.step_ultimate_station();
        self.step_practice_ult_refill(tick);
        if self.config().environment.is_empty() {
            return Ok(());
        }

        let mut victims = Vec::new();
        for state in self.states() {
            let state = state?;
            if !state.bot.dead
                && state.vitals.death().is_none()
                && self.config().environment.lethal_at(state.bot.position)
            {
                victims.push(state.bot.entity);
            }
        }
        for (&wire, &entity) in &self.actors_index().players_by_wire {
            let state = self
                .world
                .get::<PlayerBodyState>(entity)
                .ok_or(CombatError::MissingPlayerBody { wire, entity })?;
            if state.id.entity != wire {
                return Err(CombatError::PlayerBodyIdentity {
                    wire,
                    actual: state.id.entity,
                });
            }
            if state.alive()
                && state.vitals().is_some()
                && self
                    .config()
                    .environment
                    .lethal_at(state.mover.pose().position)
            {
                victims.push(wire);
            }
        }

        victims.sort_unstable();
        for wire in victims {
            let killer = self
                .recent_attacker_for_environmental_kill(wire, tick)
                .unwrap_or(0);
            let cause = Death {
                time: now.as_secs_f64(),
                frame: tick,
                killer,
            };
            // Use the boundary death path so even invulnerable or duplicated
            // bodies retire cleanly upon crossing a lethal map volume.
            if let Some(outcome) = self.apply_boundary_death(wire, cause, now)? {
                if killer != 0 && outcome.killed {
                    if let Some((attacker_owner, _)) = self.resolve_player_owner(killer) {
                        self.services_mut().scoreboard.record_elimination_detail(
                            attacker_owner,
                            false,
                            true,
                            false,
                            Self::sim_now_secs(tick),
                        );
                    }
                    self.emit_ability_damage_feedback(
                        killer,
                        wire,
                        tick,
                        (-outcome.delta).max(1.0),
                        true,
                        outcome.elim_fire,
                        None,
                    );
                }
            }
        }
        Ok(())
    }

    fn step_environment_motion(&mut self, tick: u32, now: Duration) -> Result<(), CombatError> {
        let pads: Vec<_> = self.config().environment.jump_pads().to_vec();
        if !pads.is_empty() {
            let mut launches = Vec::new();
            for (&wire, &entity) in &self.actors_index().players_by_wire {
                let Some(p) = self.world.get::<PlayerBodyState>(entity) else {
                    continue;
                };
                if !p.alive() {
                    continue;
                }
                if self
                    .world
                    .get::<JumpPadCooldownComponent>(entity)
                    .is_some_and(|cd| tick < cd.ready_tick)
                {
                    continue;
                }
                let pos = p.mover.pose().position;
                for pad in &pads {
                    let d = (pos[0] - pad.position[0]).hypot(pos[2] - pad.position[2]);
                    let dy = (pos[1] - pad.position[1]).abs();
                    if d <= pad.radius && dy <= 1.2 {
                        launches.push((entity, wire, pad.velocity));
                        break;
                    }
                }
            }
            for (entity, wire, vel) in launches {
                self.world
                    .entity_mut(entity)
                    .insert(JumpPadCooldownComponent {
                        ready_tick: tick.saturating_add(24),
                    });
                self.queue_combat_impulse(wire, tick, vel)?;
            }
        }
        let platforms: Vec<_> = self.config().environment.moving_platforms().to_vec();
        if !platforms.is_empty() {
            let dt = crate::game_clock::TICK_PERIOD.as_secs_f64();
            let now_secs = now.as_secs_f64();
            let prev_secs = (now_secs - dt).max(0.0);
            let mut carries = Vec::new();
            for (&wire, &entity) in &self.actors_index().players_by_wire {
                let Some(p) = self.world.get::<PlayerBodyState>(entity) else {
                    continue;
                };
                if !p.alive() {
                    continue;
                }
                let pos = p.mover.pose().position;
                for plat in &platforms {
                    let prev_c = plat.position_at(prev_secs);
                    let cur_c = plat.position_at(now_secs);
                    let top_y = prev_c[1] + plat.half_extents[1];
                    if (pos[0] - prev_c[0]).abs() <= plat.half_extents[0] + 0.35
                        && (pos[2] - prev_c[2]).abs() <= plat.half_extents[2] + 0.35
                        && (pos[1] - top_y).abs() <= 0.55
                    {
                        let vel = [
                            (cur_c[0] - prev_c[0]) / dt,
                            (cur_c[1] - prev_c[1]) / dt,
                            (cur_c[2] - prev_c[2]) / dt,
                        ];
                        if vel[0].abs() + vel[1].abs() + vel[2].abs() > 1e-3 {
                            carries.push((wire, vel));
                        }
                        break;
                    }
                }
            }
            for (wire, vel) in carries {
                if let Err(err) = self.queue_combat_impulse(
                    wire,
                    tick,
                    [vel[0] * 0.06, vel[1] * 0.06, vel[2] * 0.06],
                ) {
                    self.record_diagnostic(format!("platform carry impulse {wire:08X}: {err:?}"));
                }
            }
        }
        Ok(())
    }
}
