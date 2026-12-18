//! Elimination (`0x1C`) mode runtime: no-respawn rounds, hero lockout, tiebreaker point.

use std::collections::BTreeSet;

use crate::pvp_rules::{
    ELIMINATION_ROUND_SECONDS, ELIMINATION_ROUNDS_TO_WIN, ELIMINATION_TIEBREAKER_SECONDS,
    MatchPhase,
};
use crate::room_primitives::{ActorSample, DynamicBarrierRegistry};

#[derive(Clone, Debug)]
pub struct EliminationRound {
    pub phase: MatchPhase,
    pub deadline: f64,
    pub round_seconds: f64,
    pub tiebreaker_seconds: f64,
    pub rounds_to_win: u8,
    pub scores: [u8; 2],
    pub round_index: u8,
    pub lockout_heroes: [BTreeSet<u64>; 2],
    pub round_heroes: [BTreeSet<u64>; 2],
    pub tiebreaker_unlocked: bool,
    pub winner: Option<u8>,
    pub barriers: DynamicBarrierRegistry,
}

impl EliminationRound {
    pub fn new(barriers: DynamicBarrierRegistry) -> Self {
        Self {
            phase: MatchPhase::Assemble,
            deadline: 0.0,
            round_seconds: ELIMINATION_ROUND_SECONDS,
            tiebreaker_seconds: ELIMINATION_TIEBREAKER_SECONDS,
            rounds_to_win: ELIMINATION_ROUNDS_TO_WIN,
            scores: [0, 0],
            round_index: 0,
            lockout_heroes: [BTreeSet::new(), BTreeSet::new()],
            round_heroes: [BTreeSet::new(), BTreeSet::new()],
            tiebreaker_unlocked: false,
            winner: None,
            barriers,
        }
    }

    pub fn start_setup(&mut self, now: f64) {
        let before = self.phase;
        self.phase = MatchPhase::Setup;
        self.deadline = now + 10.0;
        self.tiebreaker_unlocked = false;
        self.round_heroes[0].clear();
        self.round_heroes[1].clear();
        super::transition_spawn_doors(&mut self.barriers, (before, 0), (self.phase, 0), now);
    }

    pub fn record_hero_pick(&mut self, team: u8, hero: u64) {
        if usize::from(team) < 2 && hero != 0 {
            self.round_heroes[usize::from(team)].insert(hero);
        }
    }

    pub fn is_hero_locked(&self, team: u8, hero: u64) -> bool {
        usize::from(team) < 2 && self.lockout_heroes[usize::from(team)].contains(&hero)
    }

    fn award_round(&mut self, winning_team: u8, now: f64) {
        let idx = usize::from(winning_team);
        if idx >= 2 {
            return;
        }
        self.scores[idx] = self.scores[idx].saturating_add(1);
        let heroes: Vec<u64> = self.round_heroes[idx].iter().copied().collect();
        self.lockout_heroes[idx].extend(heroes);
        self.round_index = self.round_index.saturating_add(1);
        if self.scores[idx] >= self.rounds_to_win {
            self.phase = MatchPhase::Complete;
            self.winner = Some(winning_team);
        } else {
            self.start_setup(now);
        }
    }

    pub fn advance(&mut self, now: f64, actors: &[ActorSample]) {
        match self.phase {
            MatchPhase::Waiting | MatchPhase::Complete | MatchPhase::RoundEnd => {}
            MatchPhase::Assemble | MatchPhase::Setup => {
                if now >= self.deadline {
                    let before = self.phase;
                    self.phase = MatchPhase::Active;
                    self.deadline = now + self.round_seconds;
                    self.tiebreaker_unlocked = false;
                    super::transition_spawn_doors(
                        &mut self.barriers,
                        (before, 0),
                        (self.phase, 0),
                        now,
                    );
                }
            }
            MatchPhase::Active => {
                let alive0 = actors.iter().any(|a| a.team == 0 && a.alive);
                let alive1 = actors.iter().any(|a| a.team == 1 && a.alive);
                if !actors.is_empty() {
                    if !alive0 && alive1 {
                        self.award_round(1, now);
                        return;
                    }
                    if !alive1 && alive0 {
                        self.award_round(0, now);
                        return;
                    }
                }
                if now >= self.deadline {
                    self.phase = MatchPhase::Unlock;
                    self.tiebreaker_unlocked = true;
                    self.deadline = now + self.tiebreaker_seconds;
                }
            }
            MatchPhase::Unlock => {
                let alive0 = actors.iter().any(|a| a.team == 0 && a.alive);
                let alive1 = actors.iter().any(|a| a.team == 1 && a.alive);
                if !actors.is_empty() {
                    if !alive0 && alive1 {
                        self.award_round(1, now);
                        return;
                    }
                    if !alive1 && alive0 {
                        self.award_round(0, now);
                        return;
                    }
                }
                if now >= self.deadline {
                    let count0 = actors.iter().filter(|a| a.team == 0 && a.alive).count();
                    let count1 = actors.iter().filter(|a| a.team == 1 && a.alive).count();
                    match count0.cmp(&count1) {
                        std::cmp::Ordering::Greater => self.award_round(0, now),
                        std::cmp::Ordering::Less => self.award_round(1, now),
                        std::cmp::Ordering::Equal => self.start_setup(now),
                    }
                }
            }
        }
    }
}
