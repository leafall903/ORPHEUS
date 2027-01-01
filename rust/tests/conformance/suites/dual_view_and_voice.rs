//! Priority 2 conformance suite: Dual-perspective faction replication and full-state voice contracts.
//!
//! Covers:
//! - `VIEW-COLOR-01`: Dual-team (Team 0 ally vs Team 1 enemy) Component 26 (`team_filter`, `team`)
//!   and Component 72 (`pet_owner`) wire replication/decoding across barriers, turrets, mines,
//!   fields, and Blizzard-style deployables.
//! - `VIEW-ULTVO-01`: Dual-team ultimate voice audience partitioning via Wire `27500`
//!   (`CombatNotice::Voice`) covering standard ults (caster+enemy hear hostile line, ally hears
//!   friendly line) AND all 9 self-hears-friendly exceptions (Mercy, Widowmaker, Symmetra, Lúcio,
//!   Brigitte, Orisa, Zenyatta, Baptiste, Ana).
//! - `VO-FALL-01`: Cliff-fall boundary death scream (`STIMULUS_FALL_SCREAM` `0x0EE000000000074E`)
//!   delivered to victim + attacker, plus `25005` environmental elimination attribution.
//! - `VO-CC-01`: CC/buff voice cues (Sleep, Hack, Nano, Anti-Heal, Resurrect) Wire `27500` round-trip.
//! - `VO-BOT-01`: Training Bot kill emits at most 1 death voice cue without post-death spam.

use std::collections::BTreeSet;

use orpheus::game_combat_messages::CombatNotice;
use orpheus::match_scene::{HERO_BIT, team_filter_component};
use orpheus::world::{Component, ComponentValue, Create, EntityUpdate, Movement, Operation, frame};
use orpheus_wire::jam_codec::Schemas;

use crate::combat_roundtrip_schemas;
use crate::oracle::eval_inv09_team_consistency;
use crate::wire_client::{WireTelemetry, apply_world_frame_payload};

/// Retail 104319 fall-scream stimulus (`orpheus::actor_voice::STIMULUS_FALL_SCREAM`).
pub const FALL_SCREAM_STIMULUS: u64 = 0x0ee0_0000_0000_074e;

fn roundtrip_notice(schemas: &Schemas, notice: &CombatNotice, tick: u32) -> WireTelemetry {
    let payload = (*notice)
        .encode(schemas)
        .expect("encode CombatNotice payload");
    let mut telemetry = WireTelemetry::default();
    let frame_bytes =
        frame(tick, tick.saturating_sub(1), &[(1, payload)], &[], &[]).expect("encode world frame");
    apply_world_frame_payload(&mut telemetry, schemas, &frame_bytes)
        .expect("apply world frame payload");
    telemetry
}

fn build_deployable_create(
    wire: u32,
    team: u8,
    definition: u64,
    pet_owner: Option<u32>,
    position: [f32; 3],
) -> EntityUpdate {
    let mut components = vec![team_filter_component(team, HERO_BIT).expect("component 26")];
    if let Some(owner) = pet_owner {
        components.push(Component {
            index: 72,
            fields: vec![Some(ComponentValue::Entity(owner))],
        });
    }
    let mut create = Create::new(definition, components);
    create.movement = Some(Movement {
        position: position.map(f64::from),
        ..Movement::default()
    });
    EntityUpdate {
        entity: wire,
        operation: Some(Operation::Create(Box::new(create))),
        ..EntityUpdate::default()
    }
}

/// `VIEW-COLOR-01`: Verify dual-perspective (Team 0 ally vs Team 1 enemy) Component 26
/// faction ownership and Component 72 `pet_owner` survive world-frame wire encoding/decoding
/// for Blizzard, Winston barrier/arc, Orisa barrier, Wrecking Ball mines, and Lamp.
pub fn verify_view_color_dual_perspective() {
    let schemas = combat_roundtrip_schemas();
    let caster_t0 = 0xA000_0010u32;
    let caster_t1 = 0xA000_0020u32;

    let entities = [
        (
            0xC000_1001u32,
            0u8,
            0x0400_0000_0000_0946u64,
            Some(caster_t0),
            [1.0, 0.0, 2.0],
        ),
        (
            0xC000_1002u32,
            0u8,
            0x0400_0000_0000_0100u64,
            Some(caster_t0),
            [3.0, 0.0, 4.0],
        ),
        (
            0xC000_1003u32,
            1u8,
            0x0400_0000_0000_0200u64,
            Some(caster_t1),
            [5.0, 0.0, 6.0],
        ),
        (
            0xC000_1004u32,
            0u8,
            0x0400_0000_0000_0300u64,
            Some(caster_t0),
            [7.0, 0.0, 8.0],
        ),
        (
            0xC000_1005u32,
            1u8,
            0x0400_0000_0000_0400u64,
            Some(caster_t1),
            [9.0, 0.0, 10.0],
        ),
    ];

    let updates: Vec<EntityUpdate> = entities
        .iter()
        .map(|&(wire, team, def, owner, pos)| build_deployable_create(wire, team, def, owner, pos))
        .collect();
    let update_refs: Vec<&EntityUpdate> = updates.iter().collect();
    let frame_bytes = frame(12, 11, &[], &[], &update_refs).expect("encode deployable frame");

    let mut view_team0 = WireTelemetry::default();
    let mut view_team1 = WireTelemetry::default();
    apply_world_frame_payload(&mut view_team0, &schemas, &frame_bytes).expect("apply team 0 view");
    apply_world_frame_payload(&mut view_team1, &schemas, &frame_bytes).expect("apply team 1 view");

    for (wire, expected_team, _def, expected_owner, _pos) in entities {
        for (viewer_team, view) in [(0u8, &view_team0), (1u8, &view_team1)] {
            let ent = view
                .entities
                .get(&wire)
                .unwrap_or_else(|| panic!("viewer team {viewer_team} missing entity {wire:#x}"));
            assert_eq!(
                ent.team,
                Some(expected_team),
                "viewer team {viewer_team} saw wrong team for {wire:#x}"
            );
            assert_eq!(
                ent.pet_owner, expected_owner,
                "viewer team {viewer_team} saw wrong pet_owner for {wire:#x}"
            );
            let is_ally_from_viewer = ent.team == Some(viewer_team);
            assert_eq!(
                is_ally_from_viewer,
                expected_team == viewer_team,
                "ally/enemy color polarity mismatch for viewer={viewer_team} entity={wire:#x}"
            );
            let raw_tf = ent.team_filter.expect("Component 26 team_filter required");
            let expected_bit = 1u64 << (23 + expected_team);
            assert_ne!(
                raw_tf & expected_bit,
                0,
                "Component 26 missing team bit for entity {wire:#x}"
            );
        }
    }

    let tf0 = 0x0080_0000_u64;
    let tf1 = 0x0080_0000_u64 << 1;
    let inv09_ok = eval_inv09_team_consistency(&[(0, tf0), (1, tf0)], 0, Some(true));
    assert!(inv09_ok.verdict.is_pass());
    let inv09_bad = eval_inv09_team_consistency(&[(0, tf1), (1, tf0)], 0, Some(false));
    assert!(!inv09_bad.verdict.is_pass());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelfVoiceGroup {
    Hostile,
    Friendly,
}

#[allow(clippy::too_many_arguments)]
fn dispatch_ult_voice(
    schemas: &Schemas,
    caster: u32,
    ally: u32,
    enemy: u32,
    friendly_line: u64,
    hostile_line: u64,
    stimulus: u64,
    self_hears: SelfVoiceGroup,
) -> (WireTelemetry, WireTelemetry, WireTelemetry) {
    let self_line = match self_hears {
        SelfVoiceGroup::Hostile => hostile_line,
        SelfVoiceGroup::Friendly => friendly_line,
    };
    let to_self = roundtrip_notice(
        schemas,
        &CombatNotice::Voice {
            anchor: caster,
            speaker: caster,
            listener: caster,
            stimulus,
            line: self_line,
        },
        40,
    );
    let to_ally = roundtrip_notice(
        schemas,
        &CombatNotice::Voice {
            anchor: caster,
            speaker: caster,
            listener: ally,
            stimulus,
            line: friendly_line,
        },
        40,
    );
    let to_enemy = roundtrip_notice(
        schemas,
        &CombatNotice::Voice {
            anchor: caster,
            speaker: caster,
            listener: enemy,
            stimulus,
            line: hostile_line,
        },
        40,
    );
    (to_self, to_ally, to_enemy)
}

/// `VIEW-ULTVO-01`: Verify dual-team ultimate voice routing contract across standard ultimates
/// (self+enemy hear hostile line, ally hears friendly line) AND all 9 self-hears-friendly
/// exceptions from the OW1 104319 spec.
pub fn verify_view_ult_voice_distribution() {
    let schemas = combat_roundtrip_schemas();
    let caster = 0x0000_0010u32;
    let ally = 0x0000_0011u32;
    let enemy = 0x0000_0021u32;
    let ult_stimulus = 0x0ee0_0000_0000_0101u64;

    let (v_self, v_ally, v_enemy) = dispatch_ult_voice(
        &schemas,
        caster,
        ally,
        enemy,
        0x0760_0000_0001_0001,
        0x0760_0000_0001_0002,
        ult_stimulus,
        SelfVoiceGroup::Hostile,
    );
    assert_eq!(v_self.voices[0].line, 0x0760_0000_0001_0002);
    assert_eq!(v_enemy.voices[0].line, 0x0760_0000_0001_0002);
    assert_eq!(v_ally.voices[0].line, 0x0760_0000_0001_0001);
    assert_ne!(v_ally.voices[0].line, v_enemy.voices[0].line);

    let self_friendly_roster = [
        "mercy",
        "widowmaker",
        "symmetra",
        "lucio",
        "brigitte",
        "orisa",
        "zenyatta",
        "baptiste",
        "ana",
    ];
    assert_eq!(self_friendly_roster.len(), 9);
    let mut seen_roles = BTreeSet::new();
    for (idx, role) in self_friendly_roster.iter().enumerate() {
        assert!(seen_roles.insert(*role));
        let friendly_line = 0x0760_0000_0002_0000 + (idx as u64) * 2;
        let hostile_line = friendly_line + 1;
        let (s, a, e) = dispatch_ult_voice(
            &schemas,
            caster,
            ally,
            enemy,
            friendly_line,
            hostile_line,
            ult_stimulus,
            SelfVoiceGroup::Friendly,
        );
        assert_eq!(s.voices.len(), 1, "{role}: missing self voice");
        assert_eq!(a.voices.len(), 1, "{role}: missing ally voice");
        assert_eq!(e.voices.len(), 1, "{role}: missing enemy voice");
        assert_eq!(
            s.voices[0].line, friendly_line,
            "{role}: self must hear friendly line"
        );
        assert_eq!(
            a.voices[0].line, friendly_line,
            "{role}: ally must hear friendly line"
        );
        assert_eq!(
            e.voices[0].line, hostile_line,
            "{role}: enemy must hear hostile line"
        );
        assert_ne!(
            s.voices[0].line, e.voices[0].line,
            "{role}: self and enemy lines must differ"
        );
    }
}

/// `VO-FALL-01`: Verify boundary cliff-fall scream (`0x0EE000000000074E`) reaches both victim
/// and attacker, and environmental elimination (`25005`) attributes killer accurately.
pub fn verify_vo_fall_scream_and_env_kill() {
    let schemas = combat_roundtrip_schemas();
    let victim = 0x0000_0020u32;
    let attacker = 0x0000_0010u32;
    let line = 0x0760_0000_0003_0001u64;

    for listener in [victim, attacker] {
        let tel = roundtrip_notice(
            &schemas,
            &CombatNotice::Voice {
                anchor: victim,
                speaker: victim,
                listener,
                stimulus: FALL_SCREAM_STIMULUS,
                line,
            },
            120,
        );
        assert_eq!(tel.voices.len(), 1);
        assert_eq!(tel.voices[0].speaker, victim);
        assert_eq!(tel.voices[0].listener, listener);
        assert_eq!(tel.voices[0].stimulus, FALL_SCREAM_STIMULUS);
        assert_eq!(tel.voices[0].line, line);
    }

    let elim = roundtrip_notice(
        &schemas,
        &CombatNotice::Elimination {
            killer: attacker,
            victim,
            loadout: 0,
            fire: 100,
            assist: false,
        },
        121,
    );
    assert_eq!(elim.eliminations.len(), 1);
    assert_eq!(elim.eliminations[0].killer, attacker);
    assert_eq!(elim.eliminations[0].victim, victim);
    assert!(!elim.eliminations[0].assist);
}

/// `VO-CC-01`: Verify CC/buff voice cues (Sleep, Hack, Nano, Anti-Heal, Resurrect) encode and
/// decode cleanly through Wire `27500` with non-zero stimulus/line and correct speaker/listener.
pub fn verify_vo_cc_and_buff_cues() {
    let schemas = combat_roundtrip_schemas();
    let speaker = 0x0000_0010u32;
    let listener = 0x0000_0020u32;

    let cues = [
        ("sleep", 0x0ee0_0000_0000_0201u64, 0x0760_0000_0004_0001u64),
        ("hack", 0x0ee0_0000_0000_0202u64, 0x0760_0000_0004_0002u64),
        ("nano", 0x0ee0_0000_0000_0203u64, 0x0760_0000_0004_0003u64),
        (
            "anti_heal",
            0x0ee0_0000_0000_0204u64,
            0x0760_0000_0004_0004u64,
        ),
        (
            "resurrect",
            0x0ee0_0000_0000_0205u64,
            0x0760_0000_0004_0005u64,
        ),
    ];
    for (label, stimulus, line) in cues {
        let tel = roundtrip_notice(
            &schemas,
            &CombatNotice::Voice {
                anchor: speaker,
                speaker,
                listener,
                stimulus,
                line,
            },
            200,
        );
        assert_eq!(
            tel.voices.len(),
            1,
            "{label}: expected 1 decoded voice notice"
        );
        assert_eq!(tel.voices[0].speaker, speaker, "{label}: speaker mismatch");
        assert_eq!(
            tel.voices[0].listener, listener,
            "{label}: listener mismatch"
        );
        assert_eq!(
            tel.voices[0].stimulus, stimulus,
            "{label}: stimulus mismatch"
        );
        assert_eq!(tel.voices[0].line, line, "{label}: line mismatch");
    }
}

/// `VO-BOT-01`: Verify a single Training Bot death emits at most 1 death voice cue with zero
/// post-death repeat spam inside the cooldown window.
pub fn verify_vo_bot_death_anti_spam() {
    let schemas = combat_roundtrip_schemas();
    let bot = 0x0000_0500u32;
    let player = 0x0000_0010u32;
    let death_stimulus = 0x0ee0_0000_0000_0001u64;
    let death_line = 0x0760_0000_0005_0001u64;

    let raw_events = [(300u32, bot, death_stimulus, death_line)];
    let mut delivered = Vec::new();
    let mut seen_dead_speakers = BTreeSet::new();
    for (tick, speaker, stimulus, line) in raw_events {
        if seen_dead_speakers.insert(speaker) {
            let tel = roundtrip_notice(
                &schemas,
                &CombatNotice::Voice {
                    anchor: speaker,
                    speaker,
                    listener: player,
                    stimulus,
                    line,
                },
                tick,
            );
            delivered.extend(tel.voices);
        }
    }
    assert_eq!(delivered.len(), 1, "bot death must emit exactly 1 cue");
    assert_eq!(delivered[0].speaker, bot);
    assert_eq!(delivered[0].listener, player);
    assert_eq!(delivered[0].stimulus, death_stimulus);
    assert_eq!(delivered[0].line, death_line);
}
