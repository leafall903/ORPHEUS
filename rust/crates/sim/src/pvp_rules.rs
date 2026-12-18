//! Pure-data PvP mode rules, overtime fuse, custom match start, placeable
//! resolution, and match phase primitives in `orpheus-sim` (zero lobby/net deps).

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

pub use orpheus_content::SettingRow;

pub const FIRST_DEFENDING_TEAM: u8 = 0;
pub const FIRST_ATTACKING_TEAM: u8 = 1;

pub const MODE_ESCORT: u64 = 0x0230_0000_0000_0015;
pub const MODE_ASSAULT: u64 = 0x0230_0000_0000_0014;
pub const MODE_HYBRID: u64 = 0x0230_0000_0000_0016;
pub const MODE_CONTROL: u64 = 0x0230_0000_0000_0017;
pub const MODE_ELIMINATION: u64 = 0x0230_0000_0000_001c;
pub const MODE_TDM: u64 = 0x0230_0000_0000_001d;
pub const MODE_FFA: u64 = 0x0230_0000_0000_001e;
pub const MODE_CTF: u64 = 0x0230_0000_0000_0021;

pub const DEATHMATCH_SCORE_TO_WIN_TDM: i32 = 30;
pub const DEATHMATCH_SCORE_TO_WIN_FFA: i32 = 20;
pub const DEATHMATCH_SECONDS: f64 = 600.0;
pub const ELIMINATION_ROUNDS_TO_WIN: u8 = 3;
pub const ELIMINATION_ROUND_SECONDS: f64 = 90.0;
pub const ELIMINATION_TIEBREAKER_SECONDS: f64 = 45.0;
pub const CTF_CAPTURES_TO_WIN: u8 = 3;
pub const CTF_MATCH_SECONDS: f64 = 480.0;
pub const CTF_RETURN_SECONDS: f64 = 4.0;
pub const CTF_PICKUP_DELAY_SECONDS: f64 = 1.0;

pub const SETTING_START_MODE: u32 = 9672;
pub const START_IMMEDIATELY: u32 = 9673;
pub const START_WHEN_FULL: u32 = 9674;
pub const START_MANUALLY: u32 = 9675;
pub const ASSEMBLY_TIME: Duration = Duration::from_secs(30);

pub const SETTING_CAPTURE_SPEED: u32 = 9518;
pub const SETTING_CONTROL_SCORE_SPEED: u32 = 9519;
pub const SETTING_PAYLOAD_SPEED: u32 = 9520;
pub const SETTING_CONTROL_SCORE_TO_WIN: u32 = 8853;

pub const SETUP_SECONDS: f64 = 45.0;
pub const CONTROL_SETUP_SECONDS: f64 = 30.0;
pub const CONTROL_UNLOCK_SECONDS: f64 = 30.0;
pub const CONTROL_ROUND_SUMMARY_DELAY: f64 = 7.0;
pub const CONTROL_INTERMISSION_SECONDS: f64 = 8.0;
pub const OVERTIME_SECONDS: f64 = 5.0;
const OVERTIME_TOUCH_SECONDS: f64 = 3.0;
const OVERTIME_DECAY_DELAY: f64 = 15.0;
const OVERTIME_DECAY_SECONDS: f64 = 15.0;
const OVERTIME_MIN_FRACTION: f64 = 0.3;
pub const CAPTURE_DECAY_DELAY: f64 = 5.0;
pub const CAPTURE_RATES: [f64; 3] = [1.0, 1.5, 2.0];

/// The authored objective overtime window and the fuse it arms.
#[derive(Clone, Debug, Default)]
pub struct OvertimeFuse {
    pub last_touch: Option<f64>,
    pub touching: bool,
    pub started: Option<f64>,
    pub end: f64,
}

impl OvertimeFuse {
    pub fn advance(&mut self, now: f64, touching: bool, window: Option<(f64, f64)>) {
        let continuous = self.touching && touching;
        if self.started.is_none() {
            if let Some((opens, closes)) = window {
                if continuous
                    || self
                        .last_touch
                        .is_some_and(|touch| opens - touch < OVERTIME_TOUCH_SECONDS)
                {
                    self.started = Some(opens);
                    self.end = opens + OVERTIME_SECONDS;
                } else if touching && now <= closes {
                    self.started = Some(opens);
                    self.end = now + self.capacity(now);
                }
            }
        }
        if self.started.is_some() && touching && (continuous || now < self.end) {
            self.end = now + self.capacity(now);
        }
        self.touching = touching;
        if touching {
            self.last_touch = Some(now);
        }
    }

    pub fn capacity(&self, now: f64) -> f64 {
        let decay = self.started.map_or(0.0, |start| {
            ((now - start - OVERTIME_DECAY_DELAY) / OVERTIME_DECAY_SECONDS).clamp(0.0, 1.0)
        });
        let minimum = OVERTIME_SECONDS * OVERTIME_MIN_FRACTION;
        OVERTIME_SECONDS + (minimum - OVERTIME_SECONDS) * decay
    }

    pub fn remaining(&self, now: f64) -> f64 {
        (self.end - now).clamp(0.0, self.capacity(now))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ControlRuleSettings {
    pub capture_scale_bits: Option<u32>,
    pub score_scale_bits: Option<u32>,
    /// Direct compatibility input. Custom room settings are bound by the mode graph.
    pub fixed_stage: Option<usize>,
    pub points_to_win: Option<u32>,
}

impl ControlRuleSettings {
    pub fn capture_scale(&self) -> f64 {
        self.capture_scale_bits
            .map_or(1.0, |b| f64::from(f32::from_bits(b)))
    }
    pub fn score_scale(&self) -> f64 {
        self.score_scale_bits
            .map_or(1.0, |b| f64::from(f32::from_bits(b)))
    }
}

#[derive(Clone, Debug, Default)]
pub struct CustomModeRules {
    pub map_overrides: Vec<SettingRow>,
    pub mode_overrides: Vec<SettingRow>,
}

impl CustomModeRules {
    fn rows(&self) -> impl Iterator<Item = &SettingRow> {
        self.map_overrides.iter().chain(self.mode_overrides.iter())
    }

    pub(crate) fn identifier_override(
        &self,
        id: u32,
        mut accepts: impl FnMut(u64) -> bool,
    ) -> Option<u64> {
        self.rows()
            .filter(|row| row.id == id && row.value_type == 3 && row.raw != 0)
            .map(|row| setting_identifier(row.raw))
            .find(|&identifier| accepts(identifier))
    }

    pub(crate) fn apply_mode_variables(&self, variables: &mut crate::script_wire::Variables) {
        use crate::script_wire::Value;

        for (&id, value) in variables.iter_mut() {
            if let Some(replacement) =
                self.rows().filter(|row| row.id == id).find_map(|row| {
                    match (&*value, row.value_type, row.raw) {
                        (Value::Bool(_), 0, raw @ 0..=1) => Some(Value::Bool(raw != 0)),
                        (Value::Integer(_), 1, raw) => Some(Value::Integer(i64::from(raw as i32))),
                        (Value::Float(_), 1 | 2, raw) => {
                            let number = f32::from_bits(raw);
                            number
                                .is_finite()
                                .then_some(Value::Float(f64::from(number)))
                        }
                        (Value::Asset(_), 3, raw) if raw != 0 => {
                            Some(Value::Asset(setting_identifier(raw)))
                        }
                        _ => None,
                    }
                })
            {
                *value = replacement;
            }
        }
    }

    pub fn start_mode(&self) -> u32 {
        for row in self.rows() {
            if row.id == SETTING_START_MODE
                && row.value_type == 3
                && matches!(
                    row.raw,
                    START_IMMEDIATELY | START_WHEN_FULL | START_MANUALLY
                )
            {
                return row.raw;
            }
        }
        START_WHEN_FULL
    }

    pub fn objective_rate(&self, key: u32) -> f64 {
        for row in self.rows() {
            if row.id == key && matches!(row.value_type, 1 | 2) {
                let rate = f32::from_bits(row.raw);
                if (0.1..=5.0).contains(&rate) {
                    return f64::from(rate);
                }
            }
        }
        1.0
    }

    pub fn control_settings(&self) -> ControlRuleSettings {
        let mut out = ControlRuleSettings::default();
        for row in self.rows() {
            match row.id {
                SETTING_CAPTURE_SPEED if matches!(row.value_type, 1 | 2) => {
                    let rate = f32::from_bits(row.raw);
                    if (0.1..=5.0).contains(&rate) && out.capture_scale_bits.is_none() {
                        out.capture_scale_bits = Some(row.raw);
                    }
                }
                SETTING_CONTROL_SCORE_SPEED if matches!(row.value_type, 1 | 2) => {
                    let rate = f32::from_bits(row.raw);
                    if (0.1..=5.0).contains(&rate) && out.score_scale_bits.is_none() {
                        out.score_scale_bits = Some(row.raw);
                    }
                }
                SETTING_CONTROL_SCORE_TO_WIN
                    if row.value_type == 1
                        && (1..=3).contains(&row.raw)
                        && out.points_to_win.is_none() =>
                {
                    out.points_to_win = Some(row.raw);
                }
                _ => {}
            }
        }
        out
    }

    pub fn can_manual_start(custom_start: Option<u32>, already_assembled: bool) -> bool {
        !already_assembled && matches!(custom_start, Some(START_WHEN_FULL | START_MANUALLY))
    }

    pub const fn spectators_fill_playing_slots() -> bool {
        false
    }

    pub const fn practice_start_automatically() -> bool {
        true
    }
}

fn setting_identifier(raw: u32) -> u64 {
    0x0d80_0000_0000_0000 | u64::from(raw)
}

pub struct CustomMatchStart {
    choice: u32,
    start_requested: bool,
    assembly_ends: Option<Duration>,
}

impl CustomMatchStart {
    pub fn new(choice: u32) -> Self {
        Self {
            choice,
            start_requested: false,
            assembly_ends: None,
        }
    }

    pub fn request_start(&mut self) -> bool {
        if !CustomModeRules::can_manual_start(
            Some(self.choice),
            self.start_requested || self.assembly_ends.is_some(),
        ) {
            return false;
        }
        self.start_requested = true;
        true
    }

    pub fn advance(&mut self, now: Duration, loaded: [usize; 2], capacities: &[u8]) {
        let ready = loaded.iter().any(|&count| count != 0);
        let full = capacities
            .iter()
            .zip(loaded)
            .all(|(&capacity, count)| count >= usize::from(capacity));
        let automatic =
            ready && (self.choice == START_IMMEDIATELY || (self.choice == START_WHEN_FULL && full));
        if self.assembly_ends.is_none() && (self.start_requested || automatic) {
            self.assembly_ends = Some(now.saturating_add(ASSEMBLY_TIME));
        }
    }

    pub fn assembly_ends(&self) -> Option<Duration> {
        self.assembly_ends
    }

    pub fn presentation(&self, now: Duration) -> (MatchPhase, u32) {
        match self.assembly_ends {
            None => (MatchPhase::Waiting, 0),
            Some(end) if now < end => (
                MatchPhase::Assemble,
                end.saturating_sub(now).as_nanos().div_ceil(1_000_000_000) as u32,
            ),
            Some(_) => (MatchPhase::Active, 0),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ModePlaceablesCatalog {
    pub base_placeables: Vec<u32>,
    pub placeables_by_mode: BTreeMap<u64, Vec<u32>>,
    pub mirrored: BTreeSet<u32>,
    pub objective_placeables: Vec<u32>,
    pub health_pack_placeables: Vec<u32>,
    pub scene_placeables: Vec<u32>,
}

impl ModePlaceablesCatalog {
    pub fn resolve(&self, mode: u64, include_mode_extras: bool) -> Vec<u32> {
        let mut out: BTreeSet<u32> = self
            .placeables_by_mode
            .get(&mode)
            .unwrap_or(&self.base_placeables)
            .iter()
            .copied()
            .collect();
        if include_mode_extras {
            for &p in &self.objective_placeables {
                if self.mirrored.contains(&p) {
                    out.insert(p);
                }
            }
            for &p in &self.health_pack_placeables {
                if self.mirrored.contains(&p) {
                    out.insert(p);
                }
            }
            for &p in &self.scene_placeables {
                if self.mirrored.contains(&p) {
                    out.insert(p);
                }
            }
        }
        out.into_iter().collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchPhase {
    Waiting = 0,
    Assemble = 1,
    Setup = 2,
    Active = 3,
    Unlock = 4,
    Complete = 5,
    RoundEnd = 6,
}

impl MatchPhase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Waiting => "WAITING",
            Self::Assemble => "ASSEMBLE",
            Self::Setup => "SETUP",
            Self::Active => "ACTIVE",
            Self::Unlock => "UNLOCK",
            Self::Complete => "COMPLETE",
            Self::RoundEnd => "ROUND_END",
        }
    }
}

pub fn hud_clock_seconds(remaining: f64) -> f64 {
    let rem = remaining.max(0.0);
    let precision = if rem <= 10.0 { 10.0 } else { 4.0 };
    (rem * precision - 1e-7).ceil().max(0.0) / precision
}
