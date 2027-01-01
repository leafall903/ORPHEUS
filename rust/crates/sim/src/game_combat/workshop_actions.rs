//! Layer 2 OW1 Workshop combat/stat actions (health, damage scaling, ammo, cooldowns).

use std::time::Duration;

use crate::{
    game_combat::{BotState, PlayerBodyState, RoomSimulation, bot_health_update},
    vitals::{ArmorRule, DamageOptions, Death},
    world::{EntityUpdate, Operation},
};

const MAX_SCRIPTED_AMMO: f64 = 9999.0;

impl RoomSimulation {
    pub(super) fn workshop_actor_key(&self, entity: u32) -> u32 {
        if self.actors_index().by_wire.contains_key(&entity) {
            return entity;
        }
        self.resolve_workshop_player_ecs(entity)
            .and_then(|ecs| self.world.get::<PlayerBodyState>(ecs))
            .map_or(entity, |state| state.owner)
    }

    /// Outgoing and incoming Workshop damage multipliers for `wire` (player body wire or bot wire).
    pub(super) fn workshop_damage_scales(&self, wire: u32) -> (f64, f64) {
        let ws = &self.services().workshop_state;
        if ws.damage_dealt_scales.is_empty() && ws.damage_received_scales.is_empty() {
            return (1.0, 1.0);
        }
        let key = self
            .actors_index()
            .players_by_wire
            .get(&wire)
            .and_then(|&ecs| self.world.get::<PlayerBodyState>(ecs))
            .map_or(wire, |state| state.owner);
        let out = ws
            .damage_dealt_scales
            .get(&key)
            .or_else(|| ws.damage_dealt_scales.get(&wire))
            .copied()
            .unwrap_or(1.0);
        let inc = ws
            .damage_received_scales
            .get(&key)
            .or_else(|| ws.damage_received_scales.get(&wire))
            .copied()
            .unwrap_or(1.0);
        (out, inc)
    }

    pub(super) fn set_workshop_damage_dealt(&mut self, entity: u32, percent: f64) {
        if !percent.is_finite() {
            return;
        }
        let key = self.workshop_actor_key(entity);
        let scale = (percent / 100.0).clamp(0.0, 10.0);
        self.services_mut()
            .workshop_state
            .damage_dealt_scales
            .insert(key, scale);
    }

    pub(super) fn set_workshop_damage_received(&mut self, entity: u32, percent: f64) {
        if !percent.is_finite() {
            return;
        }
        let key = self.workshop_actor_key(entity);
        let scale = (percent / 100.0).clamp(0.0, 10.0);
        self.services_mut()
            .workshop_state
            .damage_received_scales
            .insert(key, scale);
    }

    /// `Damage` and `Kill` on a bot. False when `entity` is not one.
    pub(super) fn apply_workshop_bot_damage(
        &mut self,
        entity: u32,
        attacker: Option<u32>,
        amount: f64,
        tick: u32,
    ) -> bool {
        let Some(&ecs) = self.actors_index().by_wire.get(&entity) else {
            return false;
        };
        let now = f64::from(tick) * crate::game_clock::TICK_PERIOD.as_secs_f64();
        let source = Death {
            time: now,
            frame: tick,
            killer: attacker.unwrap_or(0),
        };
        let update = self.world.get_mut::<BotState>(ecs).and_then(|state| {
            let state = state.into_inner();
            let damage = Self::damage_bot_with_hit_options(
                state,
                amount.max(0.0),
                source,
                Duration::from_secs_f64(now),
                None,
                DamageOptions {
                    armor_rule: ArmorRule::Ignore,
                    health_floor: None,
                },
            )?;
            let update = bot_health_update(state, damage.killed);
            Some((update, damage))
        });
        if let Some((update, damage)) = update {
            self.events_mut().scripted_health.push(update);
            self.log_workshop_health_change(
                source.killer,
                entity,
                -damage.dealt,
                damage.killed,
                false,
            );
        }
        true
    }

    /// `Heal` on a bot. False when `entity` is not one.
    pub(super) fn apply_workshop_bot_heal(&mut self, entity: u32, amount: f64, tick: u32) -> bool {
        let Some(&ecs) = self.actors_index().by_wire.get(&entity) else {
            return false;
        };
        let health = self
            .world
            .get::<BotState>(ecs)
            .map(|state| state.vitals.total());
        if let Some(health) = health {
            self.apply_workshop_player_health(entity, health + amount.max(0.0), tick);
        }
        true
    }

    pub(super) fn apply_workshop_player_health(&mut self, entity: u32, amount: f64, tick: u32) {
        if !amount.is_finite() || amount < 0.0 {
            return;
        }
        let now_secs = f64::from(tick) * crate::game_clock::TICK_PERIOD.as_secs_f64();
        let now = Duration::from_secs_f64(now_secs);
        let death = Death {
            time: now_secs,
            frame: tick,
            killer: 0,
        };

        if let Some(&ecs) = self.actors_index().by_wire.get(&entity) {
            let update = self.world.get_mut::<BotState>(ecs).and_then(|state| {
                let state = state.into_inner();
                if state.bot.dead {
                    return None;
                }
                let target_hp = amount.clamp(0.0, state.vitals.maximum());
                let delta = target_hp - state.vitals.total();
                if delta > 1e-6 {
                    let healed = state.vitals.heal(delta);
                    if healed > 0.0 {
                        if let Some(script) = &mut state.stock_script {
                            script.on_heal(state.vitals.total());
                        }
                        return Some(bot_health_update(state, false));
                    }
                    None
                } else if delta < -1e-6 {
                    let dmg = Self::damage_bot_with_hit_options(
                        state,
                        -delta,
                        death,
                        now,
                        None,
                        DamageOptions {
                            armor_rule: ArmorRule::Ignore,
                            health_floor: None,
                        },
                    )?;
                    Some(bot_health_update(state, dmg.killed))
                } else {
                    None
                }
            });
            if let Some(update) = update {
                self.events_mut().scripted_health.push(update);
            }
            return;
        }

        if let Some(ecs) = self.resolve_workshop_player_ecs(entity) {
            let info = self.world.get::<PlayerBodyState>(ecs).and_then(|state| {
                if !state.alive() {
                    return None;
                }
                let vitals = state.vitals()?;
                Some((state.id, vitals.total(), vitals.maximum()))
            });
            let Some((id, current, maximum)) = info else {
                return;
            };
            let target_hp = amount.clamp(0.0, maximum);
            let delta = target_hp - current;
            if delta > 1e-6 {
                let mut health_update = None;
                if let Some(state) = self.world.get_mut::<PlayerBodyState>(ecs) {
                    let state = state.into_inner();
                    state.heal(delta);
                    if let Some(component) = state.take_health_update() {
                        health_update = Some(EntityUpdate {
                            entity: state.id.entity,
                            operation: Some(Operation::Update(vec![component])),
                            ..EntityUpdate::default()
                        });
                    }
                }
                if let Some(update) = health_update {
                    self.events_mut().scripted_health.push(update);
                }
            } else if delta < -1e-6 {
                if let Some((_, _, Some(health))) = self.damage_player_body_with_options(
                    id,
                    -delta,
                    death,
                    None,
                    DamageOptions {
                        armor_rule: ArmorRule::Ignore,
                        health_floor: None,
                    },
                ) {
                    self.events_mut().scripted_health.push(health);
                }
            }
        }
    }

    pub(super) fn apply_workshop_ammo(&mut self, entity: u32, clip: u8, ammo: f64) {
        if !ammo.is_finite() || ammo < 0.0 {
            return;
        }
        let clip = clip.min(1);
        let key = self.workshop_actor_key(entity);
        let clamped = self
            .services()
            .workshop_state
            .actor_max_ammo
            .get(&(key, clip))
            .copied()
            .filter(|&max_ammo| max_ammo > 0.0)
            .map_or(ammo, |max_ammo| ammo.min(max_ammo))
            .clamp(0.0, MAX_SCRIPTED_AMMO);
        self.services_mut()
            .workshop_state
            .actor_ammo
            .insert((key, clip), clamped);

        if clip == 0 {
            if let Some(ecs) = self.resolve_workshop_player_ecs(entity) {
                if let Some(mut state) = self.world.get_mut::<PlayerBodyState>(ecs) {
                    if let Some(runtime) = state.runtime.as_deref_mut() {
                        if let Err(error) = runtime.set_weapon_clip(clamped.round() as i64) {
                            orpheus_core::log_warn!(
                                "workshop",
                                "Set Ammo on body {entity:08X}: {error:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    pub(super) fn apply_workshop_max_ammo(&mut self, entity: u32, clip: u8, ammo: f64) {
        if !ammo.is_finite() || ammo < 0.0 {
            return;
        }
        let clip = clip.min(1);
        let key = self.workshop_actor_key(entity);
        let ws = &mut self.services_mut().workshop_state;
        ws.actor_max_ammo.insert((key, clip), ammo);
        if let Some(cur) = ws.actor_ammo.get_mut(&(key, clip)) {
            if *cur > ammo {
                *cur = ammo;
            }
        }

        if clip == 0 {
            if let Some(ecs) = self.resolve_workshop_player_ecs(entity) {
                if let Some(mut state) = self.world.get_mut::<PlayerBodyState>(ecs) {
                    if let Some(runtime) = state.runtime.as_deref_mut() {
                        if let Err(error) = runtime.set_weapon_clip_size(ammo.round() as i64) {
                            orpheus_core::log_warn!(
                                "workshop",
                                "Set Max Ammo on body {entity:08X}: {error:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    pub(super) fn apply_workshop_ability_cooldown(
        &mut self,
        entity: u32,
        button_mask: u32,
        cooldown: f64,
    ) {
        if button_mask == 0 || !cooldown.is_finite() || cooldown < 0.0 {
            return;
        }
        if let Some(&ecs) = self.actors_index().by_wire.get(&entity) {
            if let Some(mut state) = self.world.get_mut::<BotState>(ecs) {
                if let Some(script) = state.stock_script.as_mut() {
                    script.set_ability_cooldown(button_mask, cooldown);
                }
            }
            return;
        }
        if let Some(ecs) = self.resolve_workshop_player_ecs(entity) {
            if let Some(mut state) = self.world.get_mut::<PlayerBodyState>(ecs) {
                if let Some(rt) = state.runtime.as_deref_mut() {
                    if let Err(error) = rt.set_ability_cooldown(button_mask, cooldown) {
                        orpheus_core::log_warn!(
                            "workshop",
                            "Set Ability Cooldown on body {entity:08X}: {error}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use orpheus_workshop::{WorkshopValue, parse_workshop};

    use crate::{
        commands::{Command, FIRE, JUMP},
        contact_world::ContactWorld,
        game_combat::{BotState, PlayerBodyState, RoomSimulation},
        game_replication::BodyId,
        mover::Mover,
        mover_settings::MoverSettings,
    };

    const FLOOR_MASK: u16 = 0x08;
    const SYNTHETIC_HERO: u64 = 0x0000_0000_0000_0001;

    #[test]
    fn dummy_bots_get_a_controller_that_names_them_in_the_kill_feed() {
        let heroes = crate::game_heroes::HeroCatalog::from_json(
            r#"{
                "0x0000000000001001": {"name": "Dummy Alpha", "class": "Damage", "body": "0x0000000000002001"}
            }"#,
        )
        .unwrap();
        let program = parse_workshop(
            r#"
rule("Bots")
{
    event { Ongoing - Global; }
    actions
    {
        Create Dummy Bot(Hero(Dummy Alpha), Team 1, 1, Vector(0, 0, 5), Forward);
        Create Dummy Bot(Hero(Dummy Alpha), Team 2, 0, Vector(0, 0, 6), Forward);
        Create Dummy Bot(Hero(Dummy Alpha), Team 2, 1, Vector(0, 0, 7), Forward);
        Wait(0.016, Ignore Condition);
        Destroy Dummy Bot(Team 2, 0);
        Destroy Dummy Bot(Team 1, 1);
        Create Dummy Bot(Hero(Dummy Alpha), Team 2, 2, Vector(0, 0, 8), Forward);
        Wait(0.016, Ignore Condition);
        Start Forcing Dummy Bot Name(Players In Slot(1, Team 2), "Target");
        Wait(0.016, Ignore Condition);
        Stop Forcing Dummy Bot Name(Players In Slot(1, Team 2));
    }
}
"#,
        )
        .expect("parse dummy bots");
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.set_workshop_heroes(Arc::new(heroes));
        room.attach_workshop_program(program);

        let seats = |room: &RoomSimulation| {
            let mut seats: Vec<_> = room
                .seated_bots()
                .into_iter()
                .map(|bot| {
                    assert!(bot.hidden);
                    (bot.team, bot.slot)
                })
                .collect();
            seats.sort_unstable();
            seats
        };
        room.step_workshop_tick(1);
        assert_eq!(seats(&room), [(0, 0), (1, 22), (1, 23)]);
        room.step_workshop_tick(2);
        assert_eq!(seats(&room), [(1, 22), (1, 23)]);

        let names = |room: &RoomSimulation| {
            let mut names: Vec<_> = room.seated_bots().into_iter().map(|bot| bot.name).collect();
            names.sort_unstable();
            names
        };
        assert_eq!(names(&room), ["Dummy Alpha", "Dummy Alpha"]);
        room.step_workshop_tick(3);
        assert_eq!(names(&room), ["Dummy Alpha", "Target"]);
        room.step_workshop_tick(4);
        assert_eq!(names(&room), ["Dummy Alpha", "Dummy Alpha"]);
    }

    #[test]
    fn health_damage_scales_ammo_and_disallow_button_apply_to_dummy_bots_and_humans() {
        let heroes = Arc::new(
            crate::game_heroes::HeroCatalog::from_json(
                r#"{
                    "0x0000000000001001": {"name": "Dummy Alpha", "class": "Damage", "body": "0x0000000000002001"}
                }"#,
            )
            .unwrap(),
        );
        let src = r#"
rule("Setup Combat Modifiers And Restrictions")
{
    event { Ongoing - Global; }
    actions
    {
        Create Dummy Bot(Hero(Dummy Alpha), Team 2, 0, Vector(0, 0, 5), Forward);
        Wait(0.016, Ignore Condition);
        Global.Bot = Players In Slot(0, Team 2);
        Global.Human = Players In Slot(0, Team 1);
        Set Player Health(Global.Bot, 75);
        Set Damage Dealt(Global.Human, 150);
        Set Damage Received(Global.Bot, 200);
        Set Max Ammo(Global.Human, 0, 30);
        Set Ammo(Global.Human, 0, 18);
        Disallow Button(Global.Human, Button(Jump));
        Disallow Button(Global.Bot, Button(Primary Fire));
        Start Holding Button(Global.Bot, Button(Primary Fire));
        Wait(0.016, Ignore Condition);
        Global.BotHpAfter = Health(Global.Bot);
        Global.HumanAmmo = Ammo(Global.Human, 0);
        Global.HumanMaxAmmo = Max Ammo(Global.Human, 0);
        Allow Button(Global.Human, Button(Jump));
        Allow Button(Global.Bot, Button(Primary Fire));
    }
}
"#;
        let program = parse_workshop(src).expect("parse room actions");
        assert!(program.unknown_names.is_empty());
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.set_workshop_heroes(heroes);
        room.attach_workshop_program(program);

        let body = BodyId {
            entity: 0xa000_0100,
            generation: 1,
        };
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(Vec::new()).unwrap()),
            [0.0, 0.0, 0.0],
            0,
            FLOOR_MASK,
        )
        .unwrap();
        room.spawn_player_body(PlayerBodyState::new(
            body,
            1,
            0,
            0,
            SYNTHETIC_HERO,
            mover,
            None,
            1,
            None,
        ))
        .unwrap();

        // Tick 1 spawns dummy bot; Tick 2 sets health/scales/ammo/disallow.
        room.step_workshop_tick(1);
        room.step_workshop_tick(2);

        let bot_wire = *room
            .services()
            .workshop_state
            .dummy_bots
            .get(&(1, 0))
            .unwrap();
        let bot_ecs = *room.actors_index().by_wire.get(&bot_wire).unwrap();
        let bot_hp = room.world.get::<BotState>(bot_ecs).unwrap().vitals.total();
        assert!((bot_hp - 75.0).abs() < 1e-6, "expected 75 HP, got {bot_hp}");

        let (human_out, _, _, _, _) = room.actor_combat_modifiers(body.entity);
        let (_, bot_in, _, _, _) = room.actor_combat_modifiers(bot_wire);
        assert!((human_out - 1.5).abs() < 1e-6);
        assert!((bot_in - 2.0).abs() < 1e-6);

        // Disallow Button suppresses Jump on human Command and Primary Fire on dummy bot.
        let mut cmd = Command {
            frame: 3,
            buttons: JUMP | FIRE,
            ..Command::default()
        };
        room.apply_workshop_player_command(1, &mut cmd);
        assert_eq!(cmd.buttons & JUMP, 0, "Jump must be disallowed");
        assert_eq!(cmd.buttons & FIRE, FIRE, "Primary Fire stays allowed");
        assert_eq!(
            room.world
                .get::<BotState>(bot_ecs)
                .unwrap()
                .bot
                .workshop_command_buttons(3)
                & FIRE,
            0,
            "disallowed Primary Fire must be masked on dummy bot"
        );

        // Tick 3 reads Health/Ammo/Max Ammo back in VM and re-allows buttons.
        room.step_workshop_tick(3);
        let vm = room.workshop_vm().unwrap();
        assert_eq!(
            vm.global_var("BotHpAfter"),
            Some(&WorkshopValue::Number(75.0))
        );
        assert_eq!(
            vm.global_var("HumanAmmo"),
            Some(&WorkshopValue::Number(18.0))
        );
        assert_eq!(
            vm.global_var("HumanMaxAmmo"),
            Some(&WorkshopValue::Number(30.0))
        );

        let mut cmd2 = Command {
            frame: 4,
            buttons: JUMP,
            ..Command::default()
        };
        room.apply_workshop_player_command(1, &mut cmd2);
        assert_eq!(cmd2.buttons & JUMP, JUMP, "Allow Button must restore Jump");
        assert_eq!(
            room.world
                .get::<BotState>(bot_ecs)
                .unwrap()
                .bot
                .workshop_command_buttons(4)
                & FIRE,
            FIRE,
            "Allow Button must restore Primary Fire on dummy bot"
        );
    }
}
