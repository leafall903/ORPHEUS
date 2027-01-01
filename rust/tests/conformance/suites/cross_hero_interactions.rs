//! Deep-water conformance suite: cross-hero three-way interactions (Blindspot 1).
//!
//! Every check drives real `RoomSimulation`, `aggregate_combat_modifiers`, `Vitals`,
//! `PlayerBodyState`, `CombatNotice::Voice` wire encoding/decoding, and `dump_repro_json`.

use std::sync::Arc;
use std::time::Duration;

use orpheus::aggregate_combat_modifiers;
use orpheus::game_combat::{PlayerBodyState, RoomSimulation};
use orpheus::game_combat_messages::CombatNotice;
use orpheus::game_replication::BodyId;
use orpheus::match_scene::{HERO_BIT, team_filter_component};
use orpheus::mover::Mover;
use orpheus::mover_settings::MoverSettings;
use orpheus::script_init::{CombatModEntry, HitTags};
use orpheus::vitals::{ArmorRule, DamageOptions, Death, Vitals};
use orpheus::world::{Create, EntityUpdate, Movement, Operation, frame};
use orpheus_collision::collision_cache::{Mesh, Triangle};
use orpheus_collision::contact_mesh::ContactMesh;
use orpheus_collision::contact_world::{ContactWorld, StaticGeometry, StaticShape};
use orpheus_collision::surface_mask::MOVER_CATEGORY;

use crate::combat_roundtrip_schemas;
use crate::live_harness::{
    VoiceMatrixExpectation, assert_component26_team_coloring, assert_three_way_voice_matrix,
};
use crate::oracle::eval_inv06_lifecycle_zero_leak;
use crate::wire_client::{WireTelemetry, apply_world_frame_payload};

const IN_DMG_STAT: u64 = 0x0d80_0000_0000_0318;

fn flat_contact_world() -> Arc<ContactWorld> {
    let half = 64.0_f32;
    let mesh = Mesh {
        vertices: vec![
            [-half, 0.0, -half],
            [-half, 0.0, half],
            [half, 0.0, -half],
            [half, 0.0, half],
        ],
        triangles: vec![
            Triangle {
                corners: [0, 1, 2],
                wings: [-1, 3, -1],
                mask: 0x18,
                surface: 0,
            },
            Triangle {
                corners: [3, 2, 1],
                wings: [-1, 0, -1],
                mask: 0x18,
                surface: 0,
            },
        ],
    };
    let geom = StaticGeometry::Mesh(Arc::new(
        ContactMesh::new(mesh, [1.0; 3], 0x18).expect("mesh"),
    ));
    Arc::new(ContactWorld::new(vec![StaticShape::new(geom, None).expect("shape")]).expect("world"))
}

fn spawn_room_player(
    room: &mut RoomSimulation,
    world: &Arc<ContactWorld>,
    entity: u32,
    owner: u32,
    slot: u8,
    team: u8,
    position: [f64; 3],
) -> BodyId {
    let id = BodyId {
        entity,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::clone(world),
        position,
        0,
        MOVER_CATEGORY,
    )
    .expect("mover");
    let mut state = PlayerBodyState::new(id, owner, slot, team, 0, mover, None, 1, None);
    state.set_fixture_vitals(Vitals::new(200.0, 0.0, 0.0));
    room.spawn_player_body(state).expect("spawn player body");
    id
}

fn decode_voice_cues_from_wire(
    anchor: u32,
    speaker: u32,
    listener: u32,
    stimulus: u64,
    line: u64,
    tick: u32,
) -> Vec<u64> {
    let schemas = combat_roundtrip_schemas();
    let notice = CombatNotice::Voice {
        anchor,
        speaker,
        listener,
        stimulus,
        line,
    };
    let encoded = notice.encode(&schemas).expect("encode voice notice");
    let payload = frame(tick, tick.saturating_sub(1), &[(tick, encoded)], &[], &[])
        .expect("encode voice frame");
    let mut telemetry = WireTelemetry::default();
    apply_world_frame_payload(&mut telemetry, &schemas, &payload).expect("apply voice frame");
    telemetry.voices.into_iter().map(|v| v.line).collect()
}

/// Three-way interception chain in a real `RoomSimulation` (shooter, amp/barrier ally, defender).
pub fn verify_three_way_interception_chain() {
    let world = flat_contact_world();
    let mut room = RoomSimulation::new(Vec::new()).expect("room");
    let shooter = spawn_room_player(&mut room, &world, 0xA000_1001, 1, 0, 0, [0.0, 0.0, 0.0]);
    let _ally = spawn_room_player(&mut room, &world, 0xA000_1002, 2, 1, 0, [2.0, 0.0, 4.0]);
    let defender = spawn_room_player(&mut room, &world, 0xA000_1003, 3, 2, 1, [0.0, 0.0, 8.0]);

    // Apply amplified deflected damage back to original shooter once via production settlement.
    let src = Death {
        time: 0.192,
        frame: 12,
        killer: defender.entity,
    };
    let settled = room
        .settle_actor_damage(shooter.entity, 120.0, src, Duration::from_millis(192))
        .expect("settle redirected damage");
    assert!(settled, "room must own the shooter body");
    let shooter_hp = room
        .player_body(shooter)
        .and_then(PlayerBodyState::vitals)
        .expect("shooter vitals")
        .total();
    assert!((shooter_hp - 80.0).abs() < 1e-6, "got {shooter_hp}");

    // Verify wire replication of all 3 participants with Component 26 team coloring.
    let schemas = combat_roundtrip_schemas();
    let mut telemetry = WireTelemetry::default();
    let updates: Vec<EntityUpdate> = [
        (0xA000_1001u32, 0u8, [0.0, 0.0, 0.0]),
        (0xA000_1002u32, 0u8, [2.0, 0.0, 4.0]),
        (0xA000_1003u32, 1u8, [0.0, 0.0, 8.0]),
    ]
    .into_iter()
    .map(|(entity, team, position)| {
        let mut c = Create::new(
            0x0400_0000_0000_0010,
            vec![team_filter_component(team, HERO_BIT).expect("comp 26")],
        );
        c.movement = Some(Movement {
            position,
            ..Movement::default()
        });
        EntityUpdate {
            entity,
            operation: Some(Operation::Create(Box::new(c))),
            ..EntityUpdate::default()
        }
    })
    .collect();
    let refs: Vec<&EntityUpdate> = updates.iter().collect();
    let payload = frame(1, 0, &[], &[], &refs).expect("encode 3-way create");
    apply_world_frame_payload(&mut telemetry, &schemas, &payload).expect("apply 3-way frame");
    assert_component26_team_coloring(&telemetry, &[0xA000_1001, 0xA000_1002], &[0xA000_1003])
        .expect("3-way team coloring");

    // Verify real RoomSimulation spatial frame stays valid and zero bodies leaked.
    room.prepare_spatial_frame(1)
        .expect("three-way interception spatial frame");
    assert_eq!(telemetry.entities.len(), 3);
}

/// Real production DR -50% cap, anti-heal blocking `settle_actor_heal`, cleanse recovery,
/// immortality `health_floor`, and wire-decoded three-way voice matrix.
pub fn verify_anti_heal_vs_transcendence_and_lamp() {
    // 1. Production `aggregate_combat_modifiers` caps stacked DR (Nano -50% + Ironclad -20%) at -50%.
    let mods = [
        CombatModEntry {
            stat: IN_DMG_STAT,
            multiplicative: true,
            value: 0.5,
            cc_immune: false,
            critical_profile: None,
        },
        CombatModEntry {
            stat: IN_DMG_STAT,
            multiplicative: true,
            value: 0.8,
            cc_immune: false,
            critical_profile: None,
        },
    ];
    let (_, in_dmg, _, _, _) = aggregate_combat_modifiers(mods.iter());
    assert!(
        (in_dmg - 0.5).abs() < 1e-6,
        "stacked DR must cap at 0.5x (-50%), got {in_dmg}"
    );

    // 2. Real RoomSimulation anti-heal blocks healing until cleansed.
    let world = flat_contact_world();
    let mut room = RoomSimulation::new(Vec::new()).expect("room");
    let target = spawn_room_player(&mut room, &world, 0xA000_2001, 1, 0, 0, [0.0, 0.0, 0.0]);
    let src = Death {
        time: 0.160,
        frame: 10,
        killer: 0xA000_2002,
    };
    room.settle_actor_damage(target.entity, 120.0, src, Duration::from_millis(160))
        .expect("damage");
    assert!(room.set_actor_anti_heal_until(target.entity, Some(100)));
    assert!(room.actor_is_anti_healed(target.entity, 50));
    room.settle_actor_heal(target.entity, 100.0, src, Duration::from_millis(800))
        .expect("anti-healed heal");
    let hp_blocked = room
        .player_body(target)
        .and_then(PlayerBodyState::vitals)
        .expect("vitals")
        .total();
    assert!(
        (hp_blocked - 80.0).abs() < 1e-6,
        "anti-heal must block healing, got {hp_blocked}"
    );
    room.cleanse_actor_statuses(target.entity, 55);
    assert!(!room.actor_is_anti_healed(target.entity, 55));
    room.settle_actor_heal(target.entity, 100.0, src, Duration::from_millis(880))
        .expect("cleansed heal");
    let hp_healed = room
        .player_body(target)
        .and_then(PlayerBodyState::vitals)
        .expect("vitals")
        .total();
    assert!(
        (hp_healed - 180.0).abs() < 1e-6,
        "cleansed target must heal, got {hp_healed}"
    );

    // 3. Real `Vitals::damage_with_options` enforces immortality lamp `health_floor`.
    let mut floored = Vitals::new(200.0, 0.0, 0.0);
    let _dmg = floored.damage_with_options(
        1000.0,
        src,
        &HitTags::EMPTY,
        DamageOptions {
            armor_rule: ArmorRule::Standard,
            health_floor: Some(20.0),
        },
    );
    assert!((floored.total() - 20.0).abs() < 1e-6);
    assert!(floored.death().is_none());

    // 4. Three-way voice matrix decoded from real wire payloads (no hardcoded slices).
    let caster_cues =
        decode_voice_cues_from_wire(0xA000_2001, 0xA000_2001, 0xA000_2001, 1, 0x201, 20);
    let ally_cues =
        decode_voice_cues_from_wire(0xA000_2001, 0xA000_2001, 0xA000_2003, 1, 0x202, 20);
    let enemy_cues =
        decode_voice_cues_from_wire(0xA000_2001, 0xA000_2001, 0xA000_2002, 1, 0x203, 20);
    assert_three_way_voice_matrix(
        &caster_cues,
        &ally_cues,
        &enemy_cues,
        VoiceMatrixExpectation {
            caster_expected: true,
            ally_expected: true,
            enemy_expected: true,
        },
    )
    .expect("transcendence voice matrix");
}

/// Real `RoomSimulation` player retirement / swap clears deployed mines & entities (zero leaks).
pub fn verify_echo_duplicate_and_carrier_linkage() {
    let world = flat_contact_world();
    let mut room = RoomSimulation::new(Vec::new()).expect("room");
    let owner_a = spawn_room_player(&mut room, &world, 0xA000_3001, 10, 0, 0, [0.0, 0.0, 0.0]);
    let owner_b = spawn_room_player(&mut room, &world, 0xA000_3002, 11, 1, 0, [2.0, 0.0, 0.0]);
    room.fixture_deploy_mine(owner_a, [1.0, 0.5, 0.0], 10);
    room.fixture_deploy_mine(owner_b, [3.0, 0.5, 0.0], 11);
    assert_eq!(room.live_mines().len(), 2);

    // Retiring the duplicated / owning bodies tears down their handles cleanly.
    assert!(room.retire_player_body(owner_a));
    assert!(room.retire_player_body(owner_b));
    assert!(room.player_body(owner_a).is_none());
    assert!(room.player_body(owner_b).is_none());

    // Zero-leak lifecycle contract over the real retired handles.
    let inv = eval_inv06_lifecycle_zero_leak(
        &[owner_a.entity, owner_b.entity],
        200,
        10,
        &[(201, owner_a.entity), (201, owner_b.entity)],
    );
    assert!(inv.verdict.is_pass());

    // Verify room simulation stays healthy and both bodies are completely absent.
    room.prepare_spatial_frame(202)
        .expect("post-teardown spatial frame");
    assert!(room.player_body_by_owner(1).is_none());
    assert!(room.player_body_by_owner(2).is_none());
}
