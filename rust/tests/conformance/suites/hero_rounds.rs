//! One original client and three wire players. Only the T4 entry point opens a
//! client. The schedule and the acceptance predicates are also tested offline.
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

use crate::{
    live_harness::{HybridLiveRig, WirePeerRole},
    wire_client::{WireTelemetry, aim_angles},
};
use serde::Deserialize;

#[path = "hero_rounds/live.rs"]
mod live;
#[path = "hero_rounds/observe.rs"]
mod observe;
#[path = "hero_rounds/tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Key {
    Primary,
    Secondary,
    Ability1,
    Ability2,
    Ultimate,
}

impl Key {
    fn mask(self) -> u16 {
        match self {
            Self::Primary => 1,
            Self::Secondary => 2,
            Self::Ability1 => 8,
            Self::Ability2 => 16,
            Self::Ultimate => 32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Effect {
    Damage,
    Leech,
    Phase,
    Relocate,
    AreaDamage,
    Rise,
    Dome,
    Primal,
    Scoped,
    Recoil,
    FusedBlast,
    Companion,
    Repair,
    Transform,
    Tank,
    ProjectileHit,
    Stasis,
    Wall,
    Freeze,
    Displace,
    Salvo,
    ChargedOrb,
    Turret,
    Pads,
    Panel,
    Heal,
    ScopedHeal,
    Sleep,
    AntiHeal,
    Boost,
    Amplify,
    Aura,
    Regenerate,
    Field,
    Matrix,
}

impl Effect {
    fn targets_ally(self) -> bool {
        matches!(
            self,
            Self::Heal
                | Self::ScopedHeal
                | Self::Boost
                | Self::Aura
                | Self::Regenerate
                | Self::Field
        )
    }

    fn floor_aim(self) -> bool {
        matches!(
            self,
            Self::Relocate
                | Self::Wall
                | Self::Pads
                | Self::Turret
                | Self::Field
                | Self::Matrix
                | Self::Panel
                | Self::Displace
                | Self::AntiHeal
                | Self::Freeze
                | Self::FusedBlast
        )
    }

    fn test_shot(self) -> bool {
        matches!(self, Self::Field | Self::Matrix)
    }

    fn needs_confirm(self) -> bool {
        matches!(
            self,
            Self::Relocate | Self::Wall | Self::Pads | Self::Matrix | Self::Panel
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Cast(Key, Effect, u32);

impl Cast {
    /// Input windows are relative to the observed server tick. Follow-up
    /// inputs must have an intervening release, even on slow debug builds.
    fn buttons(self, elapsed: u32) -> u16 {
        let Self(key, effect, _) = self;
        let trigger = key.mask();
        let fire = Key::Primary.mask();
        match effect {
            Effect::Scoped | Effect::ScopedHeal if elapsed < 42 => {
                trigger | if (27..38).contains(&elapsed) { fire } else { 0 }
            }
            Effect::ChargedOrb if elapsed < 72 => trigger,
            Effect::Repair if elapsed < 58 => trigger,
            Effect::Tank | Effect::Transform if (102..125).contains(&elapsed) => fire,
            Effect::Transform if (150..164).contains(&elapsed) => trigger,
            Effect::Primal if (35..63).contains(&elapsed) => fire,
            Effect::Turret if (61..76).contains(&elapsed) => trigger,
            _ if elapsed < 14 => trigger,
            _ if effect.needs_confirm() && (27..43).contains(&elapsed) => fire,
            _ => 0,
        }
    }
}

#[derive(Deserialize)]
struct Round {
    hero: String,
    primary: Effect,
    casts: Vec<Cast>,
}

impl Round {
    fn id(&self) -> String {
        format!("H10-{}", self.hero.to_ascii_uppercase())
    }
}

fn rounds() -> Result<Vec<Round>, String> {
    #[derive(Deserialize)]
    struct Contract {
        target_build: u32,
        rounds: Vec<Round>,
    }
    let contract: Contract = serde_json::from_str(include_str!(
        "../../../../fixtures/behavior/hero-ability-rounds-v1.json"
    ))
    .map_err(|e| e.to_string())?;
    if contract.target_build != 104319 || contract.rounds.is_empty() {
        return Err("empty or wrong-build hero schedule".into());
    }
    Ok(contract.rounds)
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Actor {
    entity: u32,
    generation: u64,
    hero_guid: u64,
    team: u8,
    position: [f32; 3],
    yaw: i32,
    pitch: i32,
    alive: bool,
    health: f32,
    max_health: f32,
    buttons: u32,
    incoming_damage_mult: f32,
    invulnerable: bool,
    cc_immune: bool,
    stunned: bool,
    sleeping: bool,
    anti_heal: bool,
    script_active: bool,
    ult_charge: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
struct View {
    caster: Actor,
    ally: Actor,
    enemy: Actor,
}

impl View {
    fn validate(self, hero: u64) -> Result<(), String> {
        let Self {
            caster,
            ally,
            enemy,
        } = self;
        if caster.hero_guid != hero
            || !caster.script_active
            || caster.team != ally.team
            || caster.team == enemy.team
            || caster.team > 1
            || enemy.team > 1
            || caster.entity == ally.entity
            || caster.entity == enemy.entity
            || ally.entity == enemy.entity
        {
            return Err("wrong hero, inactive script or invalid team assignment".into());
        }
        for a in [caster, ally, enemy] {
            if !a.alive
                || a.entity == 0
                || a.generation == 0
                || !(a.health > 0. && a.max_health > 0.)
                || !a.position.iter().all(|p| p.is_finite())
            {
                return Err("invalid or dead participant at baseline".into());
            }
        }
        Ok(())
    }
}

fn horizontal(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

pub(super) fn run() -> Result<(), String> {
    let selected: Vec<_> = rounds()?
        .into_iter()
        .filter(|round| crate::l3_client::case_enabled(&round.id()))
        .collect();
    if selected.is_empty() {
        return Err("no H10 hero matched ORPHEUS_CONFORMANCE_ONLY".into());
    }
    let (a, b) =
        crate::anchors::hybrid_duel_lane(&crate::adapters::default_runtime_dir(), &[5., 4.5, 6.])
            .ok_or("missing grounded Hybrid duel lane")?;
    let mut rig = HybridLiveRig::start(
        10_431_910,
        &[
            WirePeerRole::AllyWounded,
            WirePeerRole::EnemyTarget,
            WirePeerRole::AllyFullHp,
        ],
    )?;
    for (p, hero) in rig
        .wire_peers
        .iter_mut()
        .zip(["soldier", "roadhog", "cassidy"])
    {
        p.game.send_pick_hero(crate::roster::hero_guid(hero))?;
    }
    rig.wait_for_all_wire_entities(Duration::from_secs(20))?;
    rig.wait_for_protagonist_entity(Duration::from_secs(65))?;
    let lane = live::Lane::new(&rig, a, b)?;
    let mut results = Vec::new();
    let mut failed = Vec::new();
    for round in selected {
        let id = round.id();
        let result = live::play(&mut rig, &round, lane, &mut results);
        rig.clear_lua_mod()?;
        rig.assert_zero_vm_kills()?;
        if let Err(err) = result {
            failed.push(format!("{id} {err}"));
            results.push(format!("{id} FAIL {err}"));
        }
    }
    let dir = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("hero_rounds.txt"), results.join("\n")).map_err(|e| e.to_string())?;
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}
