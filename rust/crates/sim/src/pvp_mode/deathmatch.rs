//! Team Deathmatch (`0x1D`) and Free-For-All Deathmatch (`0x1E`) mode runtime.

use std::collections::BTreeMap;

use crate::pvp_rules::{
    DEATHMATCH_SCORE_TO_WIN_FFA, DEATHMATCH_SCORE_TO_WIN_TDM, DEATHMATCH_SECONDS, MatchPhase,
    SETUP_SECONDS,
};
use crate::room_primitives::{ActorSample, DynamicBarrierRegistry};

#[derive(Clone, Debug)]
pub struct DeathmatchRound {
    pub ffa: bool,
    pub phase: MatchPhase,
    pub deadline: f64,
    pub match_seconds: f64,
    pub score_to_win: i32,
    pub suicide_penalty: bool,
    pub solo_skirmish: bool,
    pub team_scores: [i32; 2],
    pub player_scores: BTreeMap<u32, i32>,
    pub player_order: Vec<u32>,
    pub winner: Option<u8>,
    pub barriers: DynamicBarrierRegistry,
}

impl DeathmatchRound {
    pub fn new_tdm(barriers: DynamicBarrierRegistry) -> Self {
        Self {
            ffa: false,
            phase: MatchPhase::Assemble,
            deadline: 0.0,
            match_seconds: DEATHMATCH_SECONDS,
            score_to_win: DEATHMATCH_SCORE_TO_WIN_TDM,
            suicide_penalty: true,
            solo_skirmish: false,
            team_scores: [0, 0],
            player_scores: BTreeMap::new(),
            player_order: Vec::new(),
            winner: None,
            barriers,
        }
    }

    pub fn new_ffa(barriers: DynamicBarrierRegistry, solo_skirmish: bool) -> Self {
        Self {
            ffa: true,
            phase: MatchPhase::Assemble,
            deadline: 0.0,
            match_seconds: DEATHMATCH_SECONDS,
            score_to_win: DEATHMATCH_SCORE_TO_WIN_FFA,
            suicide_penalty: true,
            solo_skirmish,
            team_scores: [0, 0],
            player_scores: BTreeMap::new(),
            player_order: Vec::new(),
            winner: None,
            barriers,
        }
    }

    pub fn start_setup(&mut self, now: f64) {
        let before = self.phase;
        self.phase = MatchPhase::Setup;
        self.deadline = now + SETUP_SECONDS.min(10.0);
        super::transition_spawn_doors(&mut self.barriers, (before, 0), (self.phase, 0), now);
    }

    pub fn start_active(&mut self, now: f64) {
        let before = self.phase;
        self.phase = MatchPhase::Active;
        self.deadline = now + self.match_seconds;
        super::transition_spawn_doors(&mut self.barriers, (before, 0), (self.phase, 0), now);
    }

    pub fn record_kill(
        &mut self,
        killer_wire: Option<u32>,
        killer_team: Option<u8>,
        victim_wire: u32,
        victim_team: u8,
    ) {
        if self.phase != MatchPhase::Active {
            return;
        }
        let is_suicide = killer_wire.is_none_or(|k| k == victim_wire);
        if self.ffa {
            if is_suicide {
                if self.suicide_penalty {
                    let score = self.player_scores.entry(victim_wire).or_insert(0);
                    *score = (*score - 1).max(0);
                }
            } else if let Some(killer) = killer_wire {
                if !self.player_order.contains(&killer) {
                    self.player_order.push(killer);
                }
                let score = self.player_scores.entry(killer).or_insert(0);
                *score += 1;
                if *score >= self.score_to_win {
                    self.phase = MatchPhase::Complete;
                    self.winner = Some(0);
                }
            }
            return;
        }
        if is_suicide || killer_team == Some(victim_team) {
            if self.suicide_penalty && usize::from(victim_team) < 2 {
                self.team_scores[usize::from(victim_team)] =
                    (self.team_scores[usize::from(victim_team)] - 1).max(0);
            }
        } else if let Some(kt) = killer_team.filter(|&t| t < 2) {
            self.team_scores[usize::from(kt)] += 1;
            if self.team_scores[usize::from(kt)] >= self.score_to_win {
                self.phase = MatchPhase::Complete;
                self.winner = Some(kt);
            }
        }
    }

    /// Top-4 FFA placements sorted by descending score, then earliest arrival.
    pub fn ffa_top_placements(&self, limit: usize) -> Vec<(u32, i32)> {
        let mut entries: Vec<(u32, i32)> =
            self.player_scores.iter().map(|(&w, &s)| (w, s)).collect();
        entries.sort_by(|(wa, sa), (wb, sb)| {
            sb.cmp(sa).then_with(|| {
                let ia = self
                    .player_order
                    .iter()
                    .position(|w| w == wa)
                    .unwrap_or(usize::MAX);
                let ib = self
                    .player_order
                    .iter()
                    .position(|w| w == wb)
                    .unwrap_or(usize::MAX);
                ia.cmp(&ib)
            })
        });
        entries.truncate(limit);
        entries
    }

    pub fn advance(&mut self, now: f64, _actors: &[ActorSample]) {
        match self.phase {
            MatchPhase::Waiting | MatchPhase::Complete | MatchPhase::RoundEnd => {}
            MatchPhase::Assemble | MatchPhase::Setup => {
                if now >= self.deadline {
                    self.start_active(now);
                }
            }
            MatchPhase::Active | MatchPhase::Unlock => {
                if now >= self.deadline {
                    self.phase = MatchPhase::Complete;
                    if !self.ffa {
                        self.winner = match self.team_scores[0].cmp(&self.team_scores[1]) {
                            std::cmp::Ordering::Greater => Some(0),
                            std::cmp::Ordering::Less => Some(1),
                            std::cmp::Ordering::Equal => None,
                        };
                    } else if !self.player_scores.is_empty() {
                        self.winner = Some(0);
                    }
                }
            }
        }
    }
}
