//! Layer 2 Native OW1 Workshop bridge (`orpheus-workshop`) on `RoomSimulation`.
//!
//! Runs strictly after Layer 1 (base mode / ECS / StateScript) and strictly before
//! Layer 3 (`orpheus-lua-mod` Super-Mod overlay), keeping Workshop variables and
//! rule execution completely isolated from Lua Super-Mods.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use orpheus_workshop::{
    WorkshopEffect, WorkshopEvent, WorkshopEventKind, WorkshopPlayerState, WorkshopProgram,
    WorkshopStatus, WorkshopVm, WorkshopWorldSnapshot,
};

use crate::{
    commands::Command,
    game_bots::{
        BOT_ENTITY, Bot, WorkshopBotControl, WorkshopFacingControl, WorkshopThrottleControl,
    },
    game_combat::{
        BotState, PlayerBodyState, PlayerDeath, RoomSimulation, bot_create, eye_height,
        stock_bot::{BodyEntry, StockBotScript},
    },
    game_heroes::HeroCatalog,
    game_hitscan::{TargetHistory, direction_for_angles},
    game_instance::PARTICIPANTS,
    game_replication::OwnerBodyRuntime,
    mover::VelocityChange,
    mover_posture::{CROUCHED, IN_AIR},
    pvp_mode::MatchPhase,
    room_membership::ModeFacts,
    scene_assets::BotQueries,
    script_init::{Relocation, ScriptedMotion},
    script_runtime::held_button_mask,
    sim_ecs::CombatActorKind,
    vitals::{Death, Vitals},
    world::{EntityUpdate, Operation},
};

const MAX_WORKSHOP_MESSAGES: usize = 64;

/// One `Small Message` or `Big Message`, kept until every viewer had time to be sent it.
pub(crate) struct WorkshopMessage {
    pub(crate) id: u64,
    pub(crate) audience: Vec<u32>,
    pub(crate) text: String,
}
const MAX_WORKSHOP_DUMMY_BOTS: usize = 24;

#[derive(Default)]
pub(super) struct RoomWorkshopState {
    pub(super) vm: Option<WorkshopVm>,
    pub(super) heroes: Option<Arc<HeroCatalog>>,
    pub(super) rays: Option<Arc<crate::collision_scene::CollisionScene>>,
    pub(super) bot_anim_timing: Option<Arc<crate::anim_timing::AnimationTiming>>,
    pub(super) player_gravity_scales: HashMap<u32, f64>,
    /// The longest wait before a player comes back, by owner.
    pub(super) respawn_limits: HashMap<u32, Duration>,
    pub(super) player_controls: HashMap<u32, WorkshopBotControl>,
    pub(super) allowed_heroes: HashMap<u32, HashSet<u64>>,
    /// Players whose hero left their allowed list and who still have to be shown the picker.
    pub(super) hero_select_due: HashSet<u32>,
    /// Each player's last movement (forward, right) and buttons, before the script changes them.
    pub(super) player_input: HashMap<u32, (i8, i8, u32)>,
    pub(super) damage_dealt_scales: HashMap<u32, f64>,
    pub(super) damage_received_scales: HashMap<u32, f64>,
    pub(super) actor_ammo: HashMap<(u32, u8), f64>,
    pub(super) actor_max_ammo: HashMap<(u32, u8), f64>,
    pub(super) messages: Vec<WorkshopMessage>,
    /// Counts every message since the room opened; script reloads do not reset it.
    pub(super) message_count: u64,
    pub(super) dummy_bots: HashMap<(u8, u8), u32>,
    /// Names a script forced on its dummy bots, by team and slot, so they survive a respawn.
    pub(super) dummy_bot_names: HashMap<(u8, u8), String>,
    pub(super) events: super::workshop_events::WorkshopEventLog,
}

impl RoomSimulation {
    pub fn set_workshop_heroes(&mut self, heroes: Arc<HeroCatalog>) {
        self.services_mut().workshop_state.heroes = Some(heroes);
    }

    /// Only Practice Range rooms load the bot weapon scripts on their own. Dummy bots need them on
    /// every map, or a bot told to hold Primary Fire never shoots.
    fn enable_workshop_bot_scripts(&mut self) {
        if self.config().stock_bots.is_some() {
            return;
        }
        let (Some((graphs, mode)), Some(codecs)) = (
            self.config().script_graphs.clone(),
            self.config().script_codecs.clone(),
        ) else {
            return;
        };
        self.enable_stock_bot_scripts(graphs, codecs, mode);
        if let Some(timing) = self.services_mut().workshop_state.bot_anim_timing.clone() {
            self.set_stock_bot_anim_timing(timing);
        }
    }

    pub fn attach_workshop_program(&mut self, program: WorkshopProgram) {
        self.destroy_all_workshop_dummy_bots();
        self.enable_workshop_bot_scripts();
        let ws = &mut self.services_mut().workshop_state;
        ws.vm = Some(WorkshopVm::new(program));
        ws.player_gravity_scales.clear();
        ws.respawn_limits.clear();
        ws.player_controls.clear();
        ws.allowed_heroes.clear();
        ws.hero_select_due.clear();
        ws.player_input.clear();
        ws.damage_dealt_scales.clear();
        ws.damage_received_scales.clear();
        ws.actor_ammo.clear();
        ws.actor_max_ammo.clear();
        ws.messages.clear();
        ws.events = super::workshop_events::WorkshopEventLog::default();
        self.clear_workshop_tick_latches();
    }

    /// Safely apply Workshop forced buttons, facing, and throttle onto a human player's `Command`.
    pub fn apply_workshop_player_command(&mut self, owner: u32, command: &mut Command) {
        if self.has_workshop_program() {
            let input = (command.forward, command.right, command.buttons);
            self.services_mut()
                .workshop_state
                .player_input
                .insert(owner, input);
            #[cfg(feature = "lua-mods")]
            let lua_sets_scales = self.services().mod_host.is_some();
            #[cfg(not(feature = "lua-mods"))]
            let lua_sets_scales = false;
            if !lua_sets_scales {
                self.apply_workshop_player_scales(owner);
            }
        }
        if !self
            .services()
            .workshop_state
            .player_controls
            .contains_key(&owner)
        {
            return;
        }
        let (cur_yaw, cur_pitch) = self
            .resolve_workshop_player_ecs(owner)
            .and_then(|ecs| self.world.get::<PlayerBodyState>(ecs))
            .map_or((command.yaw, command.pitch), |state| {
                let pose = state.mover.pose();
                (pose.yaw, pose.pitch)
            });
        if let Some(ctrl) = self
            .services_mut()
            .workshop_state
            .player_controls
            .get_mut(&owner)
        {
            ctrl.apply_to_command(cur_yaw, cur_pitch, command.frame, command);
        }
    }

    /// Keep `Set Gravity` on the player's mover. Runs with every command, since a respawn or a hero
    /// change starts a new mover.
    // TODO: `Set Move Speed` too. A speed scale other than 1 in the movement record makes the client
    // drop the connection, so the wire field has to be fixed first.
    fn apply_workshop_player_scales(&mut self, owner: u32) {
        let state = &self.services().workshop_state;
        let gravity = state.player_gravity_scales.get(&owner).copied();
        let Some(gravity) = gravity else {
            return;
        };
        let Some(ecs) = self.resolve_workshop_player_ecs(owner) else {
            return;
        };
        if let Some(mut body) = self.world.get_mut::<PlayerBodyState>(ecs) {
            let (old_gravity, old_speed) = body.mover.mod_scales();
            if gravity != old_gravity {
                if let Err(error) = body.mover.set_mod_scales(gravity, old_speed) {
                    orpheus_core::log_warn!("workshop", "gravity scale for {owner:08X}: {error}");
                }
            }
        }
    }

    fn set_workshop_allowed_heroes(&mut self, entity: u32, heroes: Option<Vec<String>>) {
        let current = self
            .resolve_workshop_player_ecs(entity)
            .and_then(|ecs| self.world.get::<PlayerBodyState>(ecs))
            .map(|state| state.hero);
        let ws = &mut self.services_mut().workshop_state;
        let Some(heroes) = heroes else {
            ws.allowed_heroes.remove(&entity);
            return;
        };
        let Some(catalog) = ws.heroes.as_deref() else {
            return;
        };
        let allowed = heroes
            .iter()
            .filter_map(|name| catalog.find_hero(name))
            .map(|hero| hero.guid)
            .collect();
        ws.allowed_heroes.insert(entity, allowed);
        if current.is_some_and(|hero| !self.workshop_allows_hero(entity, hero)) {
            self.services_mut()
                .workshop_state
                .hero_select_due
                .insert(entity);
        }
    }

    /// Whether the script lets this player pick `hero`; true without a list.
    pub(crate) fn workshop_allows_hero(&self, owner: u32, hero: u64) -> bool {
        self.services()
            .workshop_state
            .allowed_heroes
            .get(&owner)
            .is_none_or(|allowed| allowed.contains(&hero))
    }

    pub(crate) fn take_workshop_hero_select(&mut self, owner: u32) -> bool {
        self.services_mut()
            .workshop_state
            .hero_select_due
            .remove(&owner)
    }

    /// The running script and the graphs that hold the game's own Workshop presenters.
    pub(crate) fn workshop_presentation(
        &self,
    ) -> Option<(&crate::script_graph::GraphStore, &WorkshopVm)> {
        let (graphs, _) = self.config().script_graphs.as_ref()?;
        Some((graphs, self.services().workshop_state.vm.as_ref()?))
    }

    pub(crate) fn recent_workshop_messages(&self) -> &[WorkshopMessage] {
        &self.services().workshop_state.messages
    }

    pub fn has_workshop_program(&self) -> bool {
        self.services().workshop_state.vm.is_some()
    }

    pub fn workshop_status(&self) -> Option<WorkshopStatus> {
        self.services()
            .workshop_state
            .vm
            .as_ref()
            .map(WorkshopVm::status)
    }

    /// HUD texts and world marks the local player sees now; empty without a Workshop script.
    pub fn workshop_hud(&self) -> orpheus_workshop::WorkshopOverlay {
        self.services()
            .workshop_state
            .vm
            .as_ref()
            .map(WorkshopVm::overlay)
            .unwrap_or_default()
    }

    fn push_workshop_message(&mut self, audience: Vec<u32>, text: String) {
        let state = &mut self.services_mut().workshop_state;
        state.message_count += 1;
        let message = WorkshopMessage {
            id: state.message_count,
            audience,
            text,
        };
        if state.messages.len() >= MAX_WORKSHOP_MESSAGES {
            state.messages.remove(0);
        }
        state.messages.push(message);
    }

    #[cfg(test)]
    pub fn workshop_messages(&self) -> Vec<&str> {
        self.recent_workshop_messages()
            .iter()
            .map(|message| message.text.as_str())
            .collect()
    }

    #[cfg(test)]
    pub fn workshop_vm(&self) -> Option<&WorkshopVm> {
        self.services().workshop_state.vm.as_ref()
    }

    pub(super) fn resolve_workshop_player_ecs(
        &self,
        wire_or_owner: u32,
    ) -> Option<bevy_ecs::entity::Entity> {
        let players = &self.actors_index().players_by_wire;
        players.get(&wire_or_owner).copied().or_else(|| {
            players.values().copied().find(|&ecs| {
                self.world
                    .get::<PlayerBodyState>(ecs)
                    .is_some_and(|p| p.owner == wire_or_owner)
            })
        })
    }

    /// The body scripts see as the source of a hit. A program names a player by owner, and the
    /// victim's script stops when it looks that number up as a body.
    fn workshop_body_wire(&self, wire_or_owner: u32) -> u32 {
        self.resolve_workshop_player_ecs(wire_or_owner)
            .and_then(|ecs| self.world.get::<PlayerBodyState>(ecs))
            .map_or(wire_or_owner, |state| state.id.entity)
    }

    fn workshop_shots(&self, owner: u32) -> Vec<(String, [u32; 2])> {
        let heroes = self.services().workshop_state.heroes.as_deref();
        let Some(board) = self.services().scoreboard.player(owner) else {
            return Vec::new();
        };
        board
            .per_hero
            .iter()
            .filter_map(|(&guid, record)| {
                let shots = [record.shots_fired, record.shots_hit]
                    .map(|count| u32::try_from(count).unwrap_or(u32::MAX));
                Some((heroes?.get(guid)?.script_name().to_owned(), shots))
            })
            .collect()
    }

    fn build_workshop_snapshot(
        &self,
        tick: u32,
        queries: Option<&BotQueries<'_>>,
    ) -> WorkshopWorldSnapshot {
        let players_by_wire = &self.actors_index().players_by_wire;
        let dummy_bots = &self.services().workshop_state.dummy_bots;
        let heroes = self.services().workshop_state.heroes.as_deref();
        let mut players = Vec::with_capacity(players_by_wire.len() + dummy_bots.len());
        for &ecs in players_by_wire.values() {
            let Some(state) = self.world.get::<PlayerBodyState>(ecs) else {
                continue;
            };
            let hero_name = heroes
                .and_then(|cat| cat.get(state.hero))
                .map(|h| h.script_name().to_owned())
                .unwrap_or_else(|| format!("0x{:016X}", state.hero));
            let (health, max_health) = state
                .vitals()
                .map(|v| (v.total(), v.maximum()))
                .unwrap_or((200.0, 200.0));
            let pose = state.mover.pose();
            let runtime = state.runtime.as_deref();
            let ult_charge = runtime.map_or(0.0, OwnerBodyRuntime::ult_charge_percent);
            let using_ultimate = runtime.is_some_and(OwnerBodyRuntime::is_ult_active);
            let using_ability_1 =
                runtime.is_some_and(|r| runtime_ability_running_for_mask(r, 0x0008));
            let using_ability_2 =
                runtime.is_some_and(|r| runtime_ability_running_for_mask(r, 0x0010));
            let clip = runtime.and_then(OwnerBodyRuntime::weapon_clip);
            let ws = &self.services().workshop_state;
            let ammo = [
                // The weapon counts its own rounds; a scripted count goes stale with the
                // next shot.
                clip.map_or_else(
                    || ws.actor_ammo.get(&(state.owner, 0)).copied().unwrap_or(0.0),
                    |[left, _]| left as f64,
                ),
                ws.actor_ammo.get(&(state.owner, 1)).copied().unwrap_or(0.0),
            ];
            let max_ammo = [
                // The weapon knows its own size too; a scripted one belongs to the last hero.
                clip.map_or_else(
                    || {
                        ws.actor_max_ammo
                            .get(&(state.owner, 0))
                            .copied()
                            .unwrap_or(0.0)
                    },
                    |[_, size]| size as f64,
                ),
                ws.actor_max_ammo
                    .get(&(state.owner, 1))
                    .copied()
                    .unwrap_or(0.0),
            ];
            let alive = state.alive();
            let grounded_jump = alive && state.workshop_grounded_jump;
            // What the player presses, before the script takes buttons away.
            let (forward, right, pressed) = ws
                .player_input
                .get(&state.owner)
                .copied()
                .unwrap_or_default();
            let axis = |value: i8| (f64::from(value) / 127.0).clamp(-1.0, 1.0);
            let throttle = [-axis(right), 0.0, axis(forward)];
            let held_buttons = state.last_buttons
                | pressed
                | if grounded_jump {
                    state.workshop_grounded_jump_buttons
                } else {
                    0
                };
            let grounded = pose.flags & IN_AIR == 0 || grounded_jump;
            let crouching = state.mover.crouched();
            let eye_position = state.script_eye_position().unwrap_or([
                pose.position[0],
                pose.position[1] + state.mover.eye_height(),
                pose.position[2],
            ]);
            let facing = direction_for_angles(pose.yaw, pose.pitch);
            let altitude = if grounded {
                0.0
            } else {
                queries
                    .and_then(|q| q.floor_below(pose.position))
                    .map_or(pose.position[1].max(0.0), |floor_y| {
                        (pose.position[1] - floor_y).max(0.0)
                    })
            };
            players.push(WorkshopPlayerState {
                entity: state.owner,
                slot: state.slot,
                team: state.team,
                hero_name,
                position: pose.position,
                eye_position,
                facing,
                velocity: pose.velocity,
                altitude,
                health,
                max_health,
                ult_charge,
                alive,
                grounded,
                crouching,
                is_dummy_bot: false,
                has_spawned: true,
                using_ultimate,
                using_ability_1,
                using_ability_2,
                in_alternate_form: false,
                ammo,
                max_ammo,
                held_buttons,
                throttle,
                in_spawn_room: self.player_in_spawn_room(state.owner),
                statuses: Vec::new(),
                shots: self.workshop_shots(state.owner),
            });
        }
        for (&(_, slot), &wire) in dummy_bots {
            let Some(&ecs) = self.actors_index().by_wire.get(&wire) else {
                continue;
            };
            let Some(bot_state) = self.world.get::<BotState>(ecs) else {
                continue;
            };
            let hero_name = heroes
                .and_then(|cat| cat.get(bot_state.bot.spawn.hero))
                .map(|h| h.script_name().to_owned())
                .unwrap_or_else(|| bot_state.bot.spawn.name.clone());
            let movement = bot_state.bot.movement(tick);
            let alive = !bot_state.bot.dead && bot_state.vitals.death().is_none();
            let grounded = movement.flags & IN_AIR == 0;
            let crouching = movement.flags & CROUCHED != 0;
            let eye_position = [
                bot_state.bot.position[0],
                bot_state.bot.position[1] + eye_height(bot_state.bot.spawn.hero, crouching),
                bot_state.bot.position[2],
            ];
            let facing = direction_for_angles(movement.yaw, movement.pitch);
            let altitude = if grounded {
                0.0
            } else {
                queries
                    .and_then(|q| q.floor_below(bot_state.bot.position))
                    .map_or(bot_state.bot.position[1].max(0.0), |floor_y| {
                        (bot_state.bot.position[1] - floor_y).max(0.0)
                    })
            };
            players.push(WorkshopPlayerState {
                entity: wire,
                slot,
                team: bot_state.bot.spawn.team,
                hero_name,
                position: bot_state.bot.position,
                eye_position,
                facing,
                velocity: bot_state.bot.velocity,
                altitude,
                health: bot_state.vitals.total(),
                max_health: bot_state.vitals.maximum(),
                ult_charge: 0.0,
                alive,
                grounded,
                crouching,
                is_dummy_bot: true,
                // Joining comes first: a bot counts as spawned from its second tick.
                has_spawned: self.services().workshop_state.events.knows(wire),
                using_ultimate: false,
                using_ability_1: false,
                using_ability_2: false,
                in_alternate_form: false,
                ammo: [
                    self.services()
                        .workshop_state
                        .actor_ammo
                        .get(&(wire, 0))
                        .copied()
                        .unwrap_or(0.0),
                    self.services()
                        .workshop_state
                        .actor_ammo
                        .get(&(wire, 1))
                        .copied()
                        .unwrap_or(0.0),
                ],
                max_ammo: [
                    self.services()
                        .workshop_state
                        .actor_max_ammo
                        .get(&(wire, 0))
                        .copied()
                        .unwrap_or(0.0),
                    self.services()
                        .workshop_state
                        .actor_max_ammo
                        .get(&(wire, 1))
                        .copied()
                        .unwrap_or(0.0),
                ],
                held_buttons: bot_state.bot.workshop_effective_buttons(tick),
                throttle: [0.0; 3],
                in_spawn_room: false,
                statuses: Vec::new(),
                shots: Vec::new(),
            });
        }
        players.sort_unstable_by_key(|p| (p.team, p.slot, p.entity));
        let game_in_progress = self
            .pvp_objective()
            .is_none_or(|pvp| matches!(pvp.phase(), MatchPhase::Active | MatchPhase::Unlock));
        let objective_index =
            self.pvp_objective()
                .map_or(0, |pvp| match pvp.membership_objective() {
                    ModeFacts::Submap(stage) | ModeFacts::Objective(stage, _, _) => stage,
                    ModeFacts::Global => 0,
                });
        let elapsed_seconds = f64::from(tick) * crate::game_clock::TICK_PERIOD.as_secs_f64();
        WorkshopWorldSnapshot {
            tick,
            players,
            game_in_progress,
            elapsed_seconds,
            server_load: 0.0,
            map_name: self.config().map_name.clone(),
            objective_index,
            ground: self.workshop_ground(),
            sight: self.workshop_sight(),
        }
    }

    fn clear_workshop_tick_latches(&mut self) {
        let entities: Vec<bevy_ecs::entity::Entity> = self
            .actors_index()
            .players_by_wire
            .values()
            .copied()
            .collect();
        for ecs in entities {
            if let Some(mut state) = self.world.get_mut::<PlayerBodyState>(ecs) {
                state.clear_workshop_grounded_jump();
            }
        }
    }

    /// Execute Layer 2 OW1 Workshop `Ongoing` rules and pending `Wait` timers for this tick.
    pub fn step_workshop_tick(&mut self, tick: u32) {
        self.step_workshop_tick_with_queries(tick, None);
    }

    pub(super) fn step_workshop_tick_with_queries(
        &mut self,
        tick: u32,
        queries: Option<&BotQueries<'_>>,
    ) {
        if self.services().workshop_state.vm.is_none() {
            return;
        }
        let snapshot = self.build_workshop_snapshot(tick, queries);
        self.clear_workshop_tick_latches();
        let events = self.take_workshop_events(&snapshot);
        let effects = match self.services_mut().workshop_state.vm.as_mut() {
            Some(vm) => {
                let mut effects = Vec::new();
                for event in events {
                    effects.extend(vm.dispatch_event(&snapshot, event));
                }
                effects.extend(vm.step_tick(&snapshot));
                effects
            }
            None => return,
        };
        self.apply_workshop_effects(effects, tick);
    }

    /// Dispatch a discrete Layer 2 OW1 Workshop `Player Dealt Damage` / `Player Took Damage` event.
    pub fn workshop_dispatch_damage(
        &mut self,
        attacker: Option<u32>,
        victim: u32,
        damage: f64,
        tick: u32,
    ) {
        if self.services().workshop_state.vm.is_none() {
            return;
        }
        let snapshot = self.build_workshop_snapshot(tick, None);
        let mut effects = Vec::new();
        if let Some(vm) = self.services_mut().workshop_state.vm.as_mut() {
            if let Some(att) = attacker {
                effects.extend(vm.dispatch_event(
                    &snapshot,
                    WorkshopEvent {
                        kind: WorkshopEventKind::PlayerDealtDamage,
                        event_player: Some(att),
                        attacker: Some(att),
                        victim: Some(victim),
                        healer: None,
                        critical: false,
                        damage,
                    },
                ));
            }
            effects.extend(vm.dispatch_event(
                &snapshot,
                WorkshopEvent {
                    kind: WorkshopEventKind::PlayerTookDamage,
                    event_player: Some(victim),
                    attacker,
                    victim: Some(victim),
                    healer: None,
                    critical: false,
                    damage,
                },
            ));
        }
        self.apply_workshop_effects(effects, tick);
    }

    fn mutate_workshop_control(&mut self, entity: u32, f: impl FnOnce(&mut WorkshopBotControl)) {
        if let Some(&ecs) = self.actors_index().by_wire.get(&entity) {
            if let Some(mut bot_state) = self.world.get_mut::<BotState>(ecs) {
                f(bot_state.bot.workshop_control_mut());
            }
            return;
        }
        if let Some(ecs) = self.resolve_workshop_player_ecs(entity) {
            if let Some(owner) = self.world.get::<PlayerBodyState>(ecs).map(|s| s.owner) {
                let ctrl = self
                    .services_mut()
                    .workshop_state
                    .player_controls
                    .entry(owner)
                    .or_default();
                f(ctrl);
            }
        }
    }

    /// A death is reported to the room, which brings the player back later.
    fn damage_workshop_player(&mut self, target: u32, source: Option<u32>, amount: f64, tick: u32) {
        let Some((body, team)) = self
            .resolve_workshop_player_ecs(target)
            .and_then(|ecs| self.world.get::<PlayerBodyState>(ecs))
            .map(|state| (state.id, state.team))
        else {
            return;
        };
        let wire = body.entity;
        let killer = source.unwrap_or(0);
        let death = Death {
            time: Self::sim_now_secs(tick),
            frame: tick,
            killer,
        };
        let Some((owner, outcome, health)) =
            self.damage_player_body_by_wire(body, amount, death, None)
        else {
            return;
        };
        self.events_mut().scripted_health.extend(health);
        if outcome.killed {
            self.remove_actor_status(wire);
            self.events_mut().player_deaths.push(PlayerDeath {
                owner,
                body,
                source: killer,
                killed_by: killer != 0 && killer != wire,
            });
            self.record_enemy_elimination(killer, wire, team, tick);
        }
    }

    fn apply_workshop_effects(&mut self, effects: Vec<WorkshopEffect>, tick: u32) {
        for effect in effects {
            match effect {
                WorkshopEffect::Teleport { entity, position } => {
                    if let Some(&ecs) = self.actors_index().by_wire.get(&entity) {
                        if position.iter().all(|v| v.is_finite()) {
                            if let Some(mut state) = self.world.get_mut::<BotState>(ecs) {
                                state.bot.position = position;
                                // A bot on its way back returns where the program just put it.
                                if let Some((place, _, _)) = &mut state.resurrect_pending {
                                    *place = position;
                                }
                            }
                        }
                    } else if let (Some(reloc), Some(ecs)) = (
                        Relocation::new(position),
                        self.resolve_workshop_player_ecs(entity),
                    ) {
                        if let Some(mut state) = self.world.get_mut::<PlayerBodyState>(ecs) {
                            state
                                .mover
                                .queue_scripted_motion(tick, ScriptedMotion::Teleport(reloc));
                        }
                    }
                }
                WorkshopEffect::ApplyImpulse { entity, velocity } => {
                    let change = VelocityChange::Impulse(velocity);
                    if change.valid() {
                        if let Some(&ecs) = self.actors_index().by_wire.get(&entity) {
                            if let Some(mut state) = self.world.get_mut::<BotState>(ecs) {
                                state.bot.queue_velocity_changes(vec![(tick, change)]);
                            }
                        } else if let Some(ecs) = self.resolve_workshop_player_ecs(entity) {
                            if let Some(mut state) = self.world.get_mut::<PlayerBodyState>(ecs) {
                                state.mover.queue_velocity_change(tick, change);
                            }
                        }
                    }
                }
                WorkshopEffect::SetGravityPercent { entity, percent } => {
                    let scale = (percent / 100.0).clamp(0.05, 5.0);
                    self.services_mut()
                        .workshop_state
                        .player_gravity_scales
                        .insert(entity, scale);
                    if let Some(&ecs) = self.actors_index().by_wire.get(&entity) {
                        if let Some(mut state) = self.world.get_mut::<BotState>(ecs) {
                            state.bot.workshop_control_mut().gravity_scale = scale;
                        }
                    }
                }
                WorkshopEffect::SetMoveSpeedPercent { entity, percent } => {
                    let scale = (percent / 100.0).clamp(0.1, 5.0);
                    if let Some(&ecs) = self.actors_index().by_wire.get(&entity) {
                        if let Some(mut state) = self.world.get_mut::<BotState>(ecs) {
                            state.bot.workshop_control_mut().speed_scale = scale;
                        }
                    }
                }
                WorkshopEffect::Damage {
                    target,
                    attacker,
                    amount,
                } => {
                    let attacker = attacker.map(|id| self.workshop_body_wire(id));
                    if self.apply_workshop_bot_damage(target, attacker, amount, tick) {
                        continue;
                    }
                    self.damage_workshop_player(target, attacker, amount, tick);
                }
                WorkshopEffect::Heal { target, amount, .. } => {
                    if self.apply_workshop_bot_heal(target, amount, tick) {
                        continue;
                    }
                    if let Some(ecs) = self.resolve_workshop_player_ecs(target) {
                        let mut health_update = None;
                        if let Some(state) = self.world.get_mut::<PlayerBodyState>(ecs) {
                            let state = state.into_inner();
                            if state.alive() {
                                state.heal(amount);
                                if let Some(component) = state.take_health_update() {
                                    health_update = Some(EntityUpdate {
                                        entity: state.id.entity,
                                        operation: Some(Operation::Update(vec![component])),
                                        ..EntityUpdate::default()
                                    });
                                }
                            }
                        }
                        if let Some(update) = health_update {
                            self.events_mut().scripted_health.push(update);
                        }
                    }
                }
                WorkshopEffect::Kill { target, killer } => {
                    let killer = killer.map(|id| self.workshop_body_wire(id));
                    if self.apply_workshop_bot_damage(target, killer, 10_000.0, tick) {
                        continue;
                    }
                    self.damage_workshop_player(target, killer, 10_000.0, tick);
                }
                WorkshopEffect::SetUltimateCharge { entity, percent } => {
                    let mut diag = None;
                    if let Some(ecs) = self.resolve_workshop_player_ecs(entity) {
                        if let Some(mut state) = self.world.get_mut::<PlayerBodyState>(ecs) {
                            if let Some(rt) = state.runtime.as_deref_mut() {
                                if let Err(err) = rt.set_ult_charge_percent(percent) {
                                    diag = Some(format!("workshop set ult charge: {err}"));
                                }
                            }
                        }
                    }
                    if let Some(msg) = diag {
                        self.record_diagnostic(msg);
                    }
                }
                // The large centred form has no known presenter for server text yet.
                WorkshopEffect::SmallMessage { audience, text }
                | WorkshopEffect::BigMessage { audience, text } => {
                    self.push_workshop_message(audience, text);
                }
                WorkshopEffect::CreateDummyBot {
                    hero,
                    team,
                    slot,
                    position,
                    facing,
                } => {
                    self.spawn_workshop_dummy_bot(&hero, team, slot, position, facing, tick);
                }
                WorkshopEffect::DestroyDummyBot { team, slot } => {
                    self.destroy_workshop_dummy_bot(team, slot);
                }
                WorkshopEffect::DestroyAllDummyBots => {
                    self.destroy_all_workshop_dummy_bots();
                }
                WorkshopEffect::PressButton {
                    entity,
                    button_mask,
                } => {
                    self.mutate_workshop_control(entity, |ctrl| ctrl.press_button(button_mask));
                }
                WorkshopEffect::StartHoldingButton {
                    entity,
                    button_mask,
                } => {
                    self.mutate_workshop_control(entity, |ctrl| {
                        ctrl.start_holding_button(button_mask)
                    });
                }
                WorkshopEffect::StopHoldingButton {
                    entity,
                    button_mask,
                } => {
                    self.mutate_workshop_control(entity, |ctrl| {
                        ctrl.stop_holding_button(button_mask)
                    });
                }
                WorkshopEffect::SetFacingControl {
                    entity,
                    direction,
                    turn_rate,
                    to_player,
                } => {
                    self.mutate_workshop_control(entity, |ctrl| {
                        ctrl.facing = Some(WorkshopFacingControl {
                            direction,
                            turn_rate,
                            to_player,
                        });
                    });
                }
                WorkshopEffect::SetFacing {
                    entity,
                    direction,
                    to_player,
                } => self.turn_workshop_bot(entity, direction, to_player),
                WorkshopEffect::StopFacingControl { entity } => {
                    self.mutate_workshop_control(entity, |ctrl| ctrl.facing = None);
                }
                WorkshopEffect::SetThrottleControl {
                    entity,
                    direction,
                    magnitude,
                    to_player,
                    add_to_existing,
                } => {
                    self.mutate_workshop_control(entity, |ctrl| {
                        ctrl.throttle = Some(WorkshopThrottleControl {
                            direction,
                            magnitude,
                            to_player,
                            add_to_existing,
                        });
                    });
                }
                WorkshopEffect::StopThrottleControl { entity } => {
                    self.mutate_workshop_control(entity, |ctrl| ctrl.throttle = None);
                }
                WorkshopEffect::SetRespawnMaxTime { entity, seconds } => {
                    let owner = self
                        .resolve_workshop_player_ecs(entity)
                        .and_then(|ecs| self.world.get::<PlayerBodyState>(ecs))
                        .map(|state| state.owner);
                    if let (Some(owner), Ok(limit)) = (owner, Duration::try_from_secs_f64(seconds))
                    {
                        let state = &mut self.services_mut().workshop_state;
                        state.respawn_limits.insert(owner, limit);
                    }
                }
                WorkshopEffect::SetAllowedHeroes { entity, heroes } => {
                    self.set_workshop_allowed_heroes(entity, heroes);
                }
                WorkshopEffect::SetPlayerHealth { entity, amount } => {
                    self.apply_workshop_player_health(entity, amount, tick);
                }
                WorkshopEffect::SetDamageDealtPercent { entity, percent } => {
                    self.set_workshop_damage_dealt(entity, percent);
                }
                WorkshopEffect::SetDamageReceivedPercent { entity, percent } => {
                    self.set_workshop_damage_received(entity, percent);
                }
                WorkshopEffect::SetAmmo { entity, clip, ammo } => {
                    self.apply_workshop_ammo(entity, clip, ammo);
                }
                WorkshopEffect::SetMaxAmmo { entity, clip, ammo } => {
                    self.apply_workshop_max_ammo(entity, clip, ammo);
                }
                WorkshopEffect::SetAbilityCooldown {
                    entity,
                    button_mask,
                    cooldown,
                } => {
                    self.apply_workshop_ability_cooldown(entity, button_mask, cooldown);
                }
                WorkshopEffect::AllowButton {
                    entity,
                    button_mask,
                } => {
                    self.mutate_workshop_control(entity, |ctrl| {
                        ctrl.disallowed_buttons &= !button_mask;
                    });
                }
                WorkshopEffect::DisallowButton {
                    entity,
                    button_mask,
                } => {
                    self.mutate_workshop_control(entity, |ctrl| {
                        ctrl.disallowed_buttons |= button_mask;
                    });
                }
                WorkshopEffect::Respawn { .. }
                | WorkshopEffect::SetStatus { .. }
                | WorkshopEffect::ClearStatus { .. }
                | WorkshopEffect::CreateHudText { .. }
                | WorkshopEffect::DestroyHudText { .. }
                | WorkshopEffect::DestroyAllHudText => {}
                WorkshopEffect::WorkshopEntity { .. }
                | WorkshopEffect::DestroyWorkshopEntity { .. } => {}
                WorkshopEffect::RoomAction { name, args } => {
                    self.apply_workshop_room_action(&name, &args);
                }
            }
        }
    }

    fn spawn_workshop_dummy_bot(
        &mut self,
        hero_query: &str,
        team: u8,
        slot: i32,
        position: [f64; 3],
        facing: [f64; 3],
        tick: u32,
    ) {
        if !position.iter().all(|axis| axis.is_finite()) {
            return;
        }
        let team = team.min(1);
        let resolved_slot = {
            let dummy_bots = &self.services().workshop_state.dummy_bots;
            if dummy_bots.len() >= MAX_WORKSHOP_DUMMY_BOTS {
                return;
            }
            if slot < 0 {
                let Some(free) = (0u8..MAX_WORKSHOP_DUMMY_BOTS as u8)
                    .find(|&candidate| !dummy_bots.contains_key(&(team, candidate)))
                else {
                    return;
                };
                free
            } else {
                let Ok(explicit) = u8::try_from(slot) else {
                    return;
                };
                if usize::from(explicit) >= MAX_WORKSHOP_DUMMY_BOTS
                    || dummy_bots.contains_key(&(team, explicit))
                {
                    return;
                }
                explicit
            }
        };

        let resolved = self
            .services()
            .workshop_state
            .heroes
            .as_deref()
            .and_then(|cat| cat.find_hero(hero_query))
            .map(|h| (h.guid, h.body, h.name.clone()));
        let (hero, body, display_name, hero_body) = match resolved {
            Some((hero, body, name)) => (hero, body, name, true),
            None => {
                // Fall back to an existing room bot template when HeroCatalog has no match.
                let Some(template) = self
                    .actors_index()
                    .by_wire
                    .values()
                    .find_map(|&e| self.world.get::<BotState>(e))
                    .map(|s| {
                        (
                            s.bot.spawn.hero,
                            s.bot.spawn.body,
                            s.bot.spawn.name.clone(),
                            s.bot.spawn.hero_body,
                        )
                    })
                else {
                    return;
                };
                template
            }
        };

        let wire = self.actors_index().next_bot;
        if !(BOT_ENTITY..0xd000_0000).contains(&wire)
            || self.actors_index().by_wire.contains_key(&wire)
        {
            return;
        }
        self.actors_index_mut().next_bot = wire.saturating_add(1);

        let yaw = if facing[0].is_finite()
            && facing[2].is_finite()
            && facing[0].hypot(facing[2]) > 1e-6
        {
            (facing[0].atan2(facing[2]) * 65_536.0 / std::f64::consts::TAU).round() as i32
        } else {
            0
        };
        let health = 200.0;
        let mut bot = Bot::workshop_dummy(
            wire,
            hero,
            body,
            display_name,
            team,
            health,
            position,
            yaw,
            hero_body,
            tick,
        );
        // The client names a bot in the kill feed by its controller.
        bot.slot = self.free_dummy_seat(team);
        let mut stock_script = self
            .config()
            .stock_bots
            .as_ref()
            .and_then(|catalog| StockBotScript::start(catalog, &bot, tick, BodyEntry::Initial));
        if let (Some(controller), Some(script)) = (bot.controller(), stock_script.as_mut()) {
            script.set_controller(controller);
        }
        let vitals = Vitals::new(health, 0.0, 0.0);
        if let Ok(update) = bot_create(&bot, Some(&vitals)) {
            let state = BotState {
                bot,
                vitals,
                history: TargetHistory::new(None),
                respawn_at: None,
                resurrect_pending: None,
                enemy: None,
                stock_script,
                base_target_tags: Default::default(),
            };
            let entity = self.world.spawn(state).id();
            self.actors_index_mut().by_wire.insert(wire, entity);
            self.actors_index_mut().entity_registry.register(
                wire,
                entity,
                CombatActorKind::StockBot,
            );
            self.events_mut().created.push(update);
            self.services_mut()
                .workshop_state
                .dummy_bots
                .insert((team, resolved_slot), wire);
        }
    }

    /// A participant seat no bot uses. The teams search from opposite ends, because a controller
    /// keeps its team when the next bot takes over the seat.
    fn free_dummy_seat(&self, team: u8) -> Option<u8> {
        let players = self.actors_index().players_by_wire.values();
        let taken: HashSet<u8> = players
            .filter_map(|&ecs| Some(self.world.get::<PlayerBodyState>(ecs)?.slot))
            .chain(self.seated_bots().iter().map(|bot| bot.slot))
            .collect();
        let first = self.actors_index().players_by_wire.len() as u8;
        let mut free = (first..PARTICIPANTS as u8).filter(|seat| !taken.contains(seat));
        if team == 0 {
            free.next()
        } else {
            free.next_back()
        }
    }

    fn destroy_workshop_dummy_bot(&mut self, team: u8, slot: u8) {
        let key = (team.min(1), slot);
        self.services_mut()
            .workshop_state
            .dummy_bot_names
            .remove(&key);
        if let Some(wire) = self.services_mut().workshop_state.dummy_bots.remove(&key) {
            self.despawn_workshop_dummy_bot_wire(wire);
        }
    }

    fn destroy_all_workshop_dummy_bots(&mut self) {
        self.services_mut().workshop_state.dummy_bot_names.clear();
        let mut wires: Vec<u32> = self
            .services_mut()
            .workshop_state
            .dummy_bots
            .drain()
            .map(|(_, wire)| wire)
            .collect();
        wires.sort_unstable();
        for wire in wires {
            self.despawn_workshop_dummy_bot_wire(wire);
        }
    }

    fn despawn_workshop_dummy_bot_wire(&mut self, wire: u32) {
        if let Some(ecs_entity) = self.actors_index_mut().by_wire.shift_remove(&wire) {
            self.world.despawn(ecs_entity);
            self.actors_index_mut().entity_registry.remove(wire);
            self.remove_actor_status(wire);
            let ws = &mut self.services_mut().workshop_state;
            ws.damage_dealt_scales.remove(&wire);
            ws.damage_received_scales.remove(&wire);
            ws.actor_ammo.remove(&(wire, 0));
            ws.actor_ammo.remove(&(wire, 1));
            ws.actor_max_ammo.remove(&(wire, 0));
            ws.actor_max_ammo.remove(&(wire, 1));
            Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(wire);
            self.events_mut().retired_enemies.push(wire);
        }
    }
}

/// The logical button a graph field names: the bare number, or the authored `STUConfigVarLogicalButton`.
fn authored_button(value: &serde_json::Value) -> Option<u8> {
    value
        .as_u64()
        .or_else(|| value.get("m_logicalButton")?.as_u64())
        .and_then(|button| u8::try_from(button).ok())
}

fn runtime_ability_running_for_mask(runtime: &dyn OwnerBodyRuntime, button_mask: u32) -> bool {
    let Some(snapshot) = runtime.snapshot() else {
        return false;
    };
    let graphs = runtime.encoder().graphs;
    snapshot.instances.values().any(|inst| {
        let Some(graph) = graphs.graph(inst.graph) else {
            return false;
        };
        inst.states.iter().any(|(&raw, state)| {
            if !state.ability_running() {
                return false;
            }
            let Some(node) = graph.state(usize::from(raw)) else {
                return false;
            };
            [
                crate::schema::fields::VM_FIELD_A5F1A77B,
                crate::schema::fields::VM_FIELD_A368407D,
            ]
            .iter()
            .any(|field_name| {
                let Some(val) = node.fields.get(*field_name) else {
                    return false;
                };
                let btn = authored_button(val);
                btn.and_then(held_button_mask) == Some(button_mask)
            })
        })
    })
}

#[cfg(test)]
mod tests;
