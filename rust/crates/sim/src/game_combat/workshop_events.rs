//! Turns settled damage, healing, deaths, joins, and leaves into Workshop rule events.

use std::collections::{HashMap, HashSet};

use orpheus_workshop::{WorkshopEvent, WorkshopEventKind, WorkshopWorldSnapshot};

use crate::{
    game_bots::WorkshopBotControl,
    game_combat::{BotState, RoomSimulation},
};

const MAX_PENDING_HITS: usize = 1024;

/// One settled health change, in world entity ids.
#[derive(Clone, Copy)]
struct SettledChange {
    source: u32,
    target: u32,
    delta: f64,
    killed: bool,
    critical: bool,
}

#[derive(Default)]
pub(super) struct WorkshopEventLog {
    changes: Vec<SettledChange>,
    /// Who damaged a living player, for `Player Earned Elimination`.
    contributors: HashMap<u32, Vec<u32>>,
    known: HashSet<u32>,
}

impl WorkshopEventLog {
    /// Whether the program has already seen this player join.
    pub(super) fn knows(&self, entity: u32) -> bool {
        self.known.contains(&entity)
    }
}

impl RoomSimulation {
    pub(super) fn log_workshop_health_change(
        &mut self,
        source: u32,
        target: u32,
        delta: f64,
        killed: bool,
        critical: bool,
    ) {
        let state = &mut self.services_mut().workshop_state;
        if state.vm.is_some() && state.events.changes.len() < MAX_PENDING_HITS {
            state.events.changes.push(SettledChange {
                source,
                target,
                delta,
                killed,
                critical,
            });
        }
    }

    /// Events since the last tick, oldest first. Only players the program can see take part.
    pub(super) fn take_workshop_events(
        &mut self,
        world: &WorkshopWorldSnapshot,
    ) -> Vec<WorkshopEvent> {
        let changes = std::mem::take(&mut self.services_mut().workshop_state.events.changes);
        let changes: Vec<_> = changes
            .into_iter()
            .map(|change| SettledChange {
                source: self.workshop_actor_key(change.source),
                target: self.workshop_actor_key(change.target),
                ..change
            })
            .collect();
        let log = &mut self.services_mut().workshop_state.events;
        let mut events = Vec::new();
        let plain = |kind, player| WorkshopEvent {
            kind,
            event_player: Some(player),
            attacker: None,
            victim: None,
            healer: None,
            damage: 0.0,
            critical: false,
        };
        let present: HashSet<u32> = world.players.iter().map(|player| player.entity).collect();
        for player in &world.players {
            if !log.known.contains(&player.entity) {
                events.push(plain(WorkshopEventKind::PlayerJoinedMatch, player.entity));
            }
        }
        let mut gone: Vec<u32> = log.known.difference(&present).copied().collect();
        gone.sort_unstable();
        for entity in gone {
            log.contributors.remove(&entity);
            events.push(plain(WorkshopEventKind::PlayerLeftMatch, entity));
        }
        for change in changes {
            let Some(target) = world.player(change.target) else {
                continue;
            };
            let source = world.player(change.source);
            if change.delta > 0.0 {
                let healer = source.map(|player| player.entity);
                let event = |kind, player| WorkshopEvent {
                    healer,
                    damage: change.delta,
                    ..plain(kind, player)
                };
                if let Some(healer) = healer {
                    events.push(event(WorkshopEventKind::PlayerDealtHealing, healer));
                }
                events.push(event(
                    WorkshopEventKind::PlayerReceivedHealing,
                    target.entity,
                ));
                continue;
            }
            let attacker = source.map(|player| player.entity);
            let event = |kind, player| WorkshopEvent {
                attacker,
                victim: Some(target.entity),
                damage: -change.delta,
                critical: change.critical,
                ..plain(kind, player)
            };
            if change.delta < 0.0 {
                if let Some(attacker) = attacker {
                    events.push(event(WorkshopEventKind::PlayerDealtDamage, attacker));
                }
                events.push(event(WorkshopEventKind::PlayerTookDamage, target.entity));
            }
            if let Some(source) = source.filter(|source| source.team != target.team) {
                let list = log.contributors.entry(target.entity).or_default();
                if !list.contains(&source.entity) {
                    list.push(source.entity);
                }
            }
            if change.killed {
                for helper in log.contributors.remove(&target.entity).unwrap_or_default() {
                    if present.contains(&helper) {
                        events.push(event(WorkshopEventKind::PlayerEarnedElimination, helper));
                    }
                }
                if let Some(attacker) = attacker.filter(|&entity| entity != target.entity) {
                    events.push(event(WorkshopEventKind::PlayerDealtFinalBlow, attacker));
                }
                events.push(event(WorkshopEventKind::PlayerDied, target.entity));
            }
        }
        log.known = present;
        events
    }

    /// A Workshop bot came back under a new id: its slot, variables, and settings follow it.
    pub(super) fn rebind_workshop_bot(
        &mut self,
        old: u32,
        new: u32,
        control: Option<Box<WorkshopBotControl>>,
    ) {
        let state = &mut self.services_mut().workshop_state;
        let Some(wire) = state.dummy_bots.values_mut().find(|wire| **wire == old) else {
            return;
        };
        *wire = new;
        if let Some(vm) = &mut state.vm {
            vm.rebind_entity(old, new);
        }
        if state.events.known.remove(&old) {
            state.events.known.insert(new);
        }
        let contributors = &mut state.events.contributors;
        if let Some(helpers) = contributors.remove(&old) {
            contributors.insert(new, helpers);
        }
        for helper in contributors.values_mut().flatten() {
            if *helper == old {
                *helper = new;
            }
        }
        for scales in [
            &mut state.damage_dealt_scales,
            &mut state.damage_received_scales,
            &mut state.player_gravity_scales,
        ] {
            if let Some(scale) = scales.remove(&old) {
                scales.insert(new, scale);
            }
        }
        for ammo in [&mut state.actor_ammo, &mut state.actor_max_ammo] {
            for clip in 0..2 {
                if let Some(count) = ammo.remove(&(old, clip)) {
                    ammo.insert((new, clip), count);
                }
            }
        }
        if let Some(control) = control {
            if let Some(&ecs) = self.actors_index().by_wire.get(&new) {
                if let Some(mut bot) = self.world.get_mut::<BotState>(ecs) {
                    *bot.bot.workshop_control_mut() = *control;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use orpheus_workshop::{WorkshopValue, parse_workshop};

    use super::*;

    #[test]
    fn a_killed_bot_raises_events_and_keeps_its_variables() {
        let heroes = crate::game_heroes::HeroCatalog::from_json(
            r#"{"0x0000000000001001": {"name": "Dummy Alpha", "class": "Damage", "body": "0x0000000000002001"}}"#,
        )
        .unwrap();
        let program = parse_workshop(
            r#"
rule("spawn")
{
    event { Ongoing - Global; }
    actions
    {
        Create Dummy Bot(Hero(Dummy Alpha), Team 2, 0, Vector(0, 0, 5), Forward);
        Create Dummy Bot(Hero(Dummy Alpha), Team 1, 0, Vector(0, 0, 9), Forward);
        Wait(0.016, Ignore Condition);
        Global.Bot = Players In Slot(0, Team 2);
        Set Player Variable(Global.Bot, Mark, 7);
        Damage(Global.Bot, Players In Slot(0, Team 1), 5);
        Wait(0.048, Ignore Condition);
        Kill(Global.Bot, Players In Slot(0, Team 1));
    }
}
rule("took")
{
    event
    {
        Player Took Damage;
        All;
        All;
    }
    actions { Global.Took += 1; }
}
rule("died")
{
    event
    {
        Player Died;
        All;
        All;
    }
    actions { Global.Died += 1; Global.Mark = Player Variable(Event Player, Mark); }
}
rule("final")
{
    event
    {
        Player Dealt Final Blow;
        Team 1;
        All;
    }
    actions { Global.Final += 1; }
}
rule("elimination")
{
    event
    {
        Player Earned Elimination;
        Team 1;
        All;
    }
    actions { Global.Elim += 1; }
}
"#,
        )
        .expect("parse");
        assert_eq!(program.unknown_summary_line(), None);
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.set_workshop_heroes(Arc::new(heroes));
        room.attach_workshop_program(program);
        for tick in 1..=8 {
            room.step_workshop_tick(tick);
        }
        let number = |room: &RoomSimulation, name: &str| {
            room.workshop_vm()
                .and_then(|vm| vm.global_var(name))
                .map(WorkshopValue::as_f64)
        };
        assert_eq!(number(&room, "took"), Some(2.0));
        for name in ["died", "final", "elim"] {
            assert_eq!(number(&room, name), Some(1.0), "{name}");
        }
        assert_eq!(number(&room, "mark"), Some(7.0));

        let old = room.services().workshop_state.dummy_bots[&(1, 0)];
        room.respawn_due(2000, Duration::from_secs(60)).unwrap();
        let new = room.services().workshop_state.dummy_bots[&(1, 0)];
        assert_ne!(old, new);
        let vm = room.workshop_vm().unwrap();
        assert_eq!(
            vm.player_var(new, "mark"),
            Some(&WorkshopValue::Number(7.0))
        );
        assert_eq!(vm.player_var(old, "mark"), None);
    }
}
