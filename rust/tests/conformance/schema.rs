use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Tier1Corpus {
    pub schema_version: u32,
    pub tier: String,
    pub description: String,
    pub heroes: Vec<HeroSpec>,
}

#[derive(Debug, Deserialize)]
pub struct HeroSpec {
    pub id: String,
    pub name: String,
    pub hero_guid: String,
    pub body_guid: String,
    pub role: String,
    pub base_max_hp: f64,
    pub signature_passives: Vec<String>,
    pub expect_spawned_entities: Vec<String>,
    pub expect_voice_cues: Vec<String>,
    pub expect_anim_script_chunks: bool,
    pub ability_probes: Vec<AbilityProbeSpec>,
}

#[derive(Debug, Deserialize)]
pub struct AbilityProbeSpec {
    pub slot: String,
    pub label: String,
    pub kind: String,
}

#[derive(Debug, Deserialize)]
pub struct Tier2Corpus {
    pub schema_version: u32,
    pub tier: String,
    pub description: String,
    pub scenarios: Vec<Tier2Scenario>,
}

#[derive(Debug, Deserialize)]
pub struct Tier2Scenario {
    pub id: String,
    pub category: String,
    pub actor: PeerHeroRef,
    pub target: PeerHeroRef,
    pub distance_m: f64,
    pub action: serde_json::Value,
    pub counter_proof: serde_json::Value,
    pub expect_damage: bool,
}

#[derive(Debug, Deserialize)]
pub struct PeerHeroRef {
    pub hero_guid: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct Tier3Corpus {
    pub schema_version: u32,
    pub tier: String,
    pub description: String,
    pub synergies: Vec<Tier3Synergy>,
}

#[derive(Debug, Deserialize)]
pub struct Tier3Synergy {
    pub id: String,
    pub actors: Vec<SynergyActor>,
    pub goal: String,
}

#[derive(Debug, Deserialize)]
pub struct SynergyActor {
    pub role: String,
    pub hero_guid: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct Tier4Corpus {
    pub schema_version: u32,
    pub tier: String,
    pub description: String,
    pub checks: Vec<Tier4Check>,
}

#[derive(Debug, Deserialize)]
pub struct Tier4Check {
    pub id: String,
    pub category: String,
    pub description: String,
}

#[derive(Debug)]
pub struct AllCorpora {
    pub tier1: Tier1Corpus,
    pub tier2: Tier2Corpus,
    pub tier3: Tier3Corpus,
    pub tier4: Tier4Corpus,
}

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn load_all_corpora() -> Result<AllCorpora, String> {
    let dir = repo_root().join("fixtures").join("conformance");
    let read_json = |name: &str| -> Result<String, String> {
        let path = dir.join(name);
        fs::read_to_string(&path).map_err(|err| format!("read {}: {err}", path.display()))
    };
    let tier1: Tier1Corpus =
        serde_json::from_str(&read_json("tier1_heroes_32_v1.json")?).map_err(|e| e.to_string())?;
    let tier2: Tier2Corpus =
        serde_json::from_str(&read_json("tier2_passives_and_controls_v1.json")?)
            .map_err(|e| e.to_string())?;
    let tier3: Tier3Corpus = serde_json::from_str(&read_json("tier3_team_synergies_v1.json")?)
        .map_err(|e| e.to_string())?;
    let tier4: Tier4Corpus =
        serde_json::from_str(&read_json("tier4_core_world_v1.json")?).map_err(|e| e.to_string())?;
    Ok(AllCorpora {
        tier1,
        tier2,
        tier3,
        tier4,
    })
}

pub fn parse_hex_guid(raw: &str) -> Result<u64, String> {
    let trimmed = raw.trim().trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(trimmed, 16).map_err(|err| format!("invalid hex guid '{raw}': {err}"))
}

pub fn validate_corpora(corpora: &AllCorpora) -> Result<(), String> {
    if corpora.tier1.heroes.len() != 32 {
        return Err(format!(
            "expected 32 heroes in tier1, found {}",
            corpora.tier1.heroes.len()
        ));
    }
    let mut hero_ids = HashSet::new();
    let mut hero_guids = HashSet::new();
    let mut body_guids = HashSet::new();
    for hero in &corpora.tier1.heroes {
        if !hero_ids.insert(hero.id.clone()) {
            return Err(format!("duplicate hero id {}", hero.id));
        }
        let hg = parse_hex_guid(&hero.hero_guid)?;
        let bg = parse_hex_guid(&hero.body_guid)?;
        if !hero_guids.insert(hg) {
            return Err(format!("duplicate hero_guid {}", hero.hero_guid));
        }
        if !body_guids.insert(bg) {
            return Err(format!("duplicate body_guid {}", hero.body_guid));
        }
        if hero.ability_probes.is_empty() {
            return Err(format!("hero {} has no ability_probes", hero.id));
        }
        if hero.expect_spawned_entities.is_empty()
            || hero.expect_voice_cues.is_empty()
            || !hero.expect_anim_script_chunks
        {
            return Err(format!(
                "hero {} missing 4-channel entity/voice/anim expectations",
                hero.id
            ));
        }
    }
    if corpora.tier2.scenarios.len() < 44 {
        return Err(format!(
            "expected >= 44 tier2 scenarios, found {}",
            corpora.tier2.scenarios.len()
        ));
    }
    let mut tier2_ids = HashSet::new();
    for s in &corpora.tier2.scenarios {
        if !tier2_ids.insert(s.id.clone()) {
            return Err(format!("duplicate tier2 scenario {}", s.id));
        }
        parse_hex_guid(&s.actor.hero_guid)?;
        parse_hex_guid(&s.target.hero_guid)?;
    }
    if corpora.tier3.synergies.len() < 20 {
        return Err(format!(
            "expected >= 20 tier3 synergies, found {}",
            corpora.tier3.synergies.len()
        ));
    }
    let mut tier3_ids = HashSet::new();
    for s in &corpora.tier3.synergies {
        if !tier3_ids.insert(s.id.clone()) {
            return Err(format!("duplicate tier3 synergy {}", s.id));
        }
        if s.actors.len() < 3 {
            return Err(format!("tier3 synergy {} needs >= 3 actors", s.id));
        }
        for a in &s.actors {
            parse_hex_guid(&a.hero_guid)?;
        }
    }
    if corpora.tier4.checks.len() < 28 {
        return Err(format!(
            "expected >= 28 tier4 checks, found {}",
            corpora.tier4.checks.len()
        ));
    }
    let mut tier4_ids = HashSet::new();
    for c in &corpora.tier4.checks {
        if !tier4_ids.insert(c.id.clone()) {
            return Err(format!("duplicate tier4 check {}", c.id));
        }
    }
    Ok(())
}

pub fn validate_mandatory_mechanics(corpora: &AllCorpora) -> Result<(), String> {
    let tier4_ids: HashSet<&str> = corpora.tier4.checks.iter().map(|c| c.id.as_str()).collect();
    let required_tier4 = [
        "pr_bot_headshot_zone_vs_bodyshot",
        "pr_bot_non_crit_weapon_on_head",
        "pr_bot_kill_elim_feed_and_respawn",
        "pr_hero_swap_inside_spawn_room",
        "pr_hero_swap_blocked_outside_spawn_room",
        "pr_hero_swap_reenter_spawn_room_succeeds",
        "pr_target_hero_console_swap",
        "world_shoot_through_railing_and_break",
        "world_solid_wall_blocks_hitscan_and_projectiles",
        "world_melee_breaks_breakable_prop",
        "av_opening_and_ability_voice_lines",
        "av_communication_wheel_emote_animation",
        "av_communication_wheel_voiceline_and_greeting",
        "av_communication_wheel_spray_entity",
        "av_weapon_fire_and_reload_animation_chunks",
        "av_deployable_and_projectile_entities",
        "world_movement_wasd_jump_crouch_slope",
        "world_fall_damage_and_environmental_cliff_kill",
        "world_health_pack_pickup_respawn_and_sombra_hack",
        "world_spawn_room_passive_healing",
        "world_ultimate_charge_and_ult_station",
        "world_damage_falloff_and_armor_mitigation",
        "world_quick_melee_and_animation_cancel",
        "world_player_headshot_and_death_respawn_loop",
        "world_custom_game_lobby_and_late_join_cleanup",
    ];
    for id in required_tier4 {
        if !tier4_ids.contains(id) {
            return Err(format!("missing mandatory tier4 check '{id}'"));
        }
    }

    let tier2_ids: HashSet<&str> = corpora
        .tier2
        .scenarios
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    for id in [
        "cc_cassidy_flashbang_stun",
        "cc_ana_sleep_and_wake_on_damage",
        "root_junkrat_steel_trap_allows_shooting",
        "hack_sombra_silences_abilities",
        "hack_sombra_emp_strips_zen_shields",
        "passive_genji_swift_strike_reset_on_elim",
        "passive_dva_eject_on_mech_break",
        "passive_genji_hanzo_wall_climb",
        "passive_baptiste_exo_boots_superjump",
    ] {
        if !tier2_ids.contains(id) {
            return Err(format!("missing mandatory tier2 scenario '{id}'"));
        }
    }
    Ok(())
}
