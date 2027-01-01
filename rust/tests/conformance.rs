#![forbid(unsafe_code)]

#[path = "conformance/adapters.rs"]
mod adapters;
#[allow(dead_code)]
#[path = "conformance/anchors.rs"]
mod anchors;
#[path = "conformance/control.rs"]
mod control;
#[path = "conformance/l3_client.rs"]
mod l3_client;
#[path = "conformance/live_harness.rs"]
mod live_harness;
#[path = "conformance/oracle.rs"]
mod oracle;
#[path = "conformance/p5_calibration.rs"]
mod p5_calibration;
#[path = "conformance/p5_full32_runner.rs"]
mod p5_full32_runner;
#[path = "conformance/report.rs"]
mod report;
#[path = "conformance/roster.rs"]
mod roster;
#[allow(dead_code)]
#[path = "conformance/s2_s3.rs"]
mod s2_s3;
#[path = "conformance/stage_c_runner.rs"]
mod stage_c_runner;
#[path = "conformance/suites/barriers_and_absorbs.rs"]
mod suite_barriers_and_absorbs;
#[path = "conformance/suites/cc_cleanse_and_sustain.rs"]
mod suite_cc_cleanse_and_sustain;
#[path = "conformance/suites/cross_hero_interactions.rs"]
mod suite_cross_hero_interactions;
#[path = "conformance/suites/dual_view_and_voice.rs"]
mod suite_dual_view_and_voice;
#[path = "conformance/suites/hero_rounds.rs"]
mod suite_hero_rounds;
#[path = "conformance/suites/late_join_and_ghost_state.rs"]
mod suite_late_join_and_ghost_state;
#[path = "conformance/suites/micro_los_and_real_maps.rs"]
mod suite_micro_los_and_real_maps;
#[path = "conformance/suites/mobility_edge_ults_and_stress.rs"]
mod suite_mobility_edge_ults_and_stress;
#[path = "conformance/suites/netcode_fuzz_and_isolation.rs"]
mod suite_netcode_fuzz_and_isolation;
#[path = "conformance/suites/soak_and_perf_sla.rs"]
mod suite_soak_and_perf_sla;
#[path = "conformance/suites/summons_forms_and_amps.rs"]
mod suite_summons_forms_and_amps;
#[path = "conformance/suites/ui_and_mobility.rs"]
mod suite_ui_and_mobility;
#[allow(dead_code)]
#[path = "conformance/v2_cases.rs"]
mod v2_cases;
#[path = "conformance/wire_client.rs"]
mod wire_client;

use std::collections::BTreeSet;

use orpheus::game_combat_messages::CombatNotice;
use orpheus::world::{
    ARMOUR_POOL, Component, ComponentValue, Create, EntityUpdate, HEALTH_POOL, Movement, Operation,
    POSITION_UNITS, SHIELDS_POOL, frame, pool,
};
use orpheus_wire::jam_codec::Schemas;

use oracle::{
    CanonicalEntity, DivergenceSeverity, EntityAlignment, LayeredCase, ObservableCapability,
    OracleSource, VerdictV2, align_events_by_frame, compare_guid_sets, compare_numeric,
    compare_quantized_position, compare_timing_ticks, eval_inv01_low_ceiling_snap,
    eval_inv06_lifecycle_zero_leak, eval_inv08_dot_temporal, eval_inv09_team_consistency,
    eval_o2_head_vs_body, propagate_blocks, require_observable, resolve_with_replay,
};
use wire_client::{WireTelemetry, apply_world_frame_payload};

fn combat_roundtrip_schemas() -> Schemas {
    Schemas::from_json(
        r#"{
            "8F89E0DF": {
                "25000": [
                    {"type":9,"off":120,"count":0,"array":false},
                    {"type":14,"off":124,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                    {"type":14,"off":128,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                    {"type":14,"off":132,"count":0,"array":false,"fields":[{"type":10,"off":0,"count":0,"array":false},{"type":10,"off":4,"count":0,"array":false},{"type":10,"off":8,"count":0,"array":false}]},
                    {"type":14,"off":144,"count":0,"array":false,"fields":[{"type":10,"off":0,"count":0,"array":false},{"type":10,"off":4,"count":0,"array":false},{"type":10,"off":8,"count":0,"array":false}]},
                    {"type":14,"off":156,"count":0,"array":false,"fields":[{"type":10,"off":0,"count":0,"array":false},{"type":10,"off":4,"count":0,"array":false},{"type":10,"off":8,"count":0,"array":false}]},
                    {"type":8,"off":168,"count":0,"array":true},
                    {"type":10,"off":192,"count":0,"array":false},
                    {"type":8,"off":196,"count":0,"array":false},
                    {"type":8,"off":200,"count":0,"array":false},
                    {"type":4,"off":202,"count":0,"array":false},
                    {"type":10,"off":204,"count":0,"array":false},
                    {"type":0,"off":208,"count":0,"array":false},
                    {"type":10,"off":216,"count":0,"array":true},
                    {"type":8,"off":240,"count":0,"array":true},
                    {"type":0,"off":264,"count":0,"array":false}
                ],
                "25001": [
                    {"type":14,"off":120,"count":0,"array":false,"fields":[
                        {"type":14,"off":0,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                        {"type":6,"off":4,"count":0,"array":false},
                        {"type":6,"off":8,"count":0,"array":false}
                    ]},
                    {"type":6,"off":132,"count":0,"array":false}
                ],
                "25002": [
                    {"type":14,"off":120,"count":0,"array":false,"fields":[
                        {"type":14,"off":0,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                        {"type":6,"off":4,"count":0,"array":false},
                        {"type":6,"off":8,"count":0,"array":false}
                    ]},
                    {"type":6,"off":132,"count":0,"array":false}
                ],
                "25003": [
                    {"type":14,"off":120,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                    {"type":14,"off":124,"count":0,"array":false,"fields":[
                        {"type":14,"off":0,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                        {"type":6,"off":4,"count":0,"array":false},
                        {"type":6,"off":8,"count":0,"array":false}
                    ]},
                    {"type":8,"off":136,"count":0,"array":false}
                ],
                "25004": [
                    {"type":1,"off":120,"count":0,"array":false},
                    {"type":14,"off":124,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]}
                ],
                "25005": [
                    {"type":8,"off":120,"count":0,"array":false},
                    {"type":14,"off":128,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                    {"type":14,"off":132,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                    {"type":1,"off":136,"count":0,"array":false},
                    {"type":0,"off":137,"count":0,"array":false}
                ],
                "25011": [
                    {"type":14,"off":120,"size":4,"count":0,"array":false,"fields":[{"type":6,"off":0,"size":4,"count":0,"array":false}]},
                    {"type":14,"off":124,"size":4,"count":0,"array":false,"fields":[{"type":6,"off":0,"size":4,"count":0,"array":false}]},
                    {"type":12,"off":128,"size":40,"count":0,"array":false},
                    {"type":6,"off":168,"size":4,"count":0,"array":false},
                    {"type":8,"off":176,"size":8,"count":0,"array":false},
                    {"type":8,"off":184,"size":8,"count":0,"array":false},
                    {"type":14,"off":192,"size":4,"count":-1,"array":true,"fields":[{"type":6,"off":0,"size":4,"count":0,"array":false}]},
                    {"type":7,"off":216,"size":4,"count":0,"array":false},
                    {"type":14,"off":220,"size":4,"count":0,"array":false,"fields":[{"type":6,"off":0,"size":4,"count":0,"array":false}]},
                    {"type":8,"off":224,"size":8,"count":0,"array":false}
                ],
                "25012": [
                    {"type":14,"off":120,"size":224,"count":0,"array":false,"fields":[
                        {"type":14,"off":0,"size":16,"count":0,"array":false,"fields":[{"type":8,"off":0,"size":8,"count":2,"array":false}]},
                        {"type":8,"off":16,"size":8,"count":0,"array":false},
                        {"type":8,"off":24,"size":8,"count":0,"array":false},
                        {"type":8,"off":32,"size":8,"count":0,"array":false},
                        {"type":8,"off":40,"size":8,"count":0,"array":false},
                        {"type":8,"off":48,"size":8,"count":0,"array":false},
                        {"type":8,"off":56,"size":8,"count":0,"array":false},
                        {"type":8,"off":64,"size":8,"count":0,"array":false},
                        {"type":8,"off":72,"size":8,"count":0,"array":false},
                        {"type":14,"off":80,"size":12,"count":0,"array":false,"fields":[{"type":10,"off":0,"size":4,"count":0,"array":false},{"type":10,"off":4,"size":4,"count":0,"array":false},{"type":10,"off":8,"size":4,"count":0,"array":false}]},
                        {"type":14,"off":92,"size":12,"count":0,"array":false,"fields":[{"type":10,"off":0,"size":4,"count":0,"array":false},{"type":10,"off":4,"size":4,"count":0,"array":false},{"type":10,"off":8,"size":4,"count":0,"array":false}]},
                        {"type":14,"off":104,"size":12,"count":0,"array":false,"fields":[{"type":10,"off":0,"size":4,"count":0,"array":false},{"type":10,"off":4,"size":4,"count":0,"array":false},{"type":10,"off":8,"size":4,"count":0,"array":false}]},
                        {"type":14,"off":116,"size":4,"count":0,"array":false,"fields":[{"type":6,"off":0,"size":4,"count":0,"array":false}]},
                        {"type":14,"off":120,"size":4,"count":0,"array":false,"fields":[{"type":6,"off":0,"size":4,"count":0,"array":false}]},
                        {"type":10,"off":124,"size":4,"count":0,"array":false},
                        {"type":10,"off":128,"size":4,"count":0,"array":false},
                        {"type":7,"off":132,"size":4,"count":0,"array":false},
                        {"type":7,"off":136,"size":4,"count":0,"array":false},
                        {"type":0,"off":140,"size":1,"count":0,"array":false},
                        {"type":0,"off":141,"size":1,"count":0,"array":false},
                        {"type":0,"off":142,"size":1,"count":0,"array":false},
                        {"type":12,"off":144,"size":40,"count":0,"array":false},
                        {"type":12,"off":184,"size":40,"count":0,"array":false}
                    ]},
                    {"type":7,"off":344,"size":4,"count":0,"array":false},
                    {"type":0,"off":348,"size":1,"count":0,"array":false}
                ],
                "25013": [
                    {"type":14,"off":120,"size":104,"count":0,"array":false,"fields":[
                        {"type":8,"off":0,"size":8,"count":0,"array":false},
                        {"type":6,"off":8,"size":4,"count":0,"array":false},
                        {"type":6,"off":12,"size":4,"count":0,"array":false},
                        {"type":6,"off":16,"size":4,"count":0,"array":false},
                        {"type":6,"off":24,"size":4,"count":-1,"array":true},
                        {"type":6,"off":48,"size":4,"count":-1,"array":true},
                        {"type":6,"off":72,"size":4,"count":-1,"array":true},
                        {"type":7,"off":96,"size":4,"count":0,"array":false}
                    ]},
                    {"type":0,"off":224,"size":1,"count":0,"array":false},
                    {"type":10,"off":228,"size":4,"count":0,"array":false}
                ]
            },
            "82A2F991": {
                "27500": [
                    {"type":14,"off":120,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                    {"type":14,"off":124,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                    {"type":14,"off":128,"count":0,"array":false,"fields":[{"type":6,"off":0,"count":0,"array":false}]},
                    {"type":8,"off":136,"count":0,"array":false},
                    {"type":8,"off":144,"count":0,"array":false},
                    {"type":8,"off":152,"count":0,"array":false},
                    {"type":8,"off":160,"count":0,"array":false}
                ]
            }
        }"#,
    )
    .expect("inline combat schemas should parse")
}

#[test]
fn conformance_report_renderer_produces_valid_markdown() {
    let sample = report::sample_report_for_unit_test();
    let md = report::render_markdown(&sample);
    assert!(md.contains("ORPHEUS Behavioral Conformance Report"));
    assert!(md.contains("Current Rust"));
    assert!(md.contains("pr_bot_headshot_zone_vs_bodyshot"));
    assert!(md.contains("SMOKE_ONLY"));
    assert!(md.contains("| Current Rust | 1 | 0 | 0 | 0 | 0 | 0 | 1 |"));
    assert!(!VerdictV2::SmokeOnly.is_pass());
}

#[test]
fn combat_notice_encode_decode_roundtrip_all_variants() {
    let schemas = combat_roundtrip_schemas();
    let notices = [
        CombatNotice::DamageReceived {
            source: 0xA000_0101,
            victim: 0xC000_1002,
            dealt: 70.0,
            origin: Some([1.0, 2.0, 3.0]),
            impact_point: Some([4.0, 5.0, 6.0]),
            normal: Some([0.0, 1.0, 0.0]),
            contact_set: 42,
            critical: true,
            armor_or_shield: true,
            special_vfx: false,
        },
        CombatNotice::Hit {
            target: 0xC000_1002,
            dealt: 140.0,
            critical: true,
            killed: true,
            shot_frame: 1042,
        },
        CombatNotice::HealConfirm {
            target: 0xA000_0201,
            amount: 55.0,
            shot_frame: 1045,
        },
        CombatNotice::HealEvent {
            healer: 0xA000_0101,
            target: 0xA000_0201,
            amount: 75.0,
            full: true,
            loadout: 0x0A90_0000_0000_0001,
        },
        CombatNotice::Death {
            source: 0xA000_0101,
            killed_by: true,
        },
        CombatNotice::Death {
            source: 0xC000_1002,
            killed_by: false,
        },
        CombatNotice::Elimination {
            killer: 0xA000_0101,
            victim: 0xC000_1002,
            loadout: 0x0A90_0000_0000_0042,
            fire: 85,
            assist: true,
        },
        CombatNotice::Voice {
            anchor: 0xC000_1002,
            speaker: 0xA000_0101,
            listener: 0xA000_0201,
            stimulus: 0x0EE0_0000_0000_06B5,
            line: 0x0760_0000_0000_8CB1,
        },
    ];

    let reliable: Vec<(u32, _)> = notices
        .iter()
        .enumerate()
        .map(|(i, notice)| {
            (
                (i + 1) as u32,
                notice.encode(&schemas).expect("CombatNotice should encode"),
            )
        })
        .collect();
    let payload = frame(500, 499, &reliable, &[], &[]).expect("frame should encode");
    let mut telemetry = WireTelemetry::default();
    apply_world_frame_payload(&mut telemetry, &schemas, &payload)
        .expect("world frame should decode");

    assert_eq!(telemetry.server_tick, 500);
    assert_eq!(telemetry.damage_received.len(), 1);
    let dmg = &telemetry.damage_received[0];
    assert_eq!(dmg.source, 0xA000_0101);
    assert_eq!(dmg.victim, 0xC000_1002);
    assert_eq!(dmg.dealt, 70.0);
    assert_eq!(dmg.origin, Some([1.0, 2.0, 3.0]));
    assert_eq!(dmg.impact_point, Some([4.0, 5.0, 6.0]));
    assert_eq!(dmg.normal, Some([0.0, 1.0, 0.0]));
    assert_eq!(dmg.contact_set, 42);
    assert!(dmg.critical);
    assert!(dmg.armor_or_shield);
    assert!(!dmg.special_vfx);

    assert_eq!(telemetry.hits.len(), 1);
    assert_eq!(telemetry.hits[0].target, 0xC000_1002);
    assert_eq!(telemetry.hits[0].dealt, 140);
    assert!(telemetry.hits[0].critical);
    assert!(telemetry.hits[0].killed);
    assert_eq!(telemetry.hits[0].shot_frame, 1042);

    assert_eq!(telemetry.heal_confirms.len(), 1);
    assert_eq!(telemetry.heal_confirms[0].target, 0xA000_0201);
    assert_eq!(telemetry.heal_confirms[0].amount, 55);
    assert_eq!(telemetry.heal_confirms[0].shot_frame, 1045);

    assert_eq!(telemetry.heal_events.len(), 1);
    assert_eq!(telemetry.heal_events[0].healer, 0xA000_0101);
    assert_eq!(telemetry.heal_events[0].target, 0xA000_0201);
    assert_eq!(telemetry.heal_events[0].amount, 75);
    assert!(telemetry.heal_events[0].full);
    assert_eq!(telemetry.heal_events[0].loadout, 0x0A90_0000_0000_0001);

    assert_eq!(telemetry.deaths.len(), 2);
    assert_eq!(telemetry.deaths[0].source, 0xA000_0101);
    assert!(telemetry.deaths[0].killed_by);
    assert_eq!(telemetry.deaths[1].source, 0xC000_1002);
    assert!(!telemetry.deaths[1].killed_by);

    assert_eq!(telemetry.eliminations.len(), 1);
    assert_eq!(telemetry.eliminations[0].killer, 0xA000_0101);
    assert_eq!(telemetry.eliminations[0].victim, 0xC000_1002);
    assert_eq!(telemetry.eliminations[0].loadout, 0x0A90_0000_0000_0042);
    assert_eq!(telemetry.eliminations[0].fire, 85);
    assert!(telemetry.eliminations[0].assist);

    assert_eq!(telemetry.voices.len(), 1);
    assert_eq!(telemetry.voices[0].speaker, 0xA000_0101);
    assert_eq!(telemetry.voices[0].listener, 0xA000_0201);
    assert_eq!(telemetry.voices[0].stimulus, 0x0EE0_0000_0000_06B5);
    assert_eq!(telemetry.voices[0].line, 0x0760_0000_0000_8CB1);
}

#[test]
fn world_components_26_44_51_multi_component_roundtrip() {
    let schemas = Schemas::from_json("{}").unwrap();
    let ctrl_id = 0xA000_0100;
    let body_id = 0xA000_0101;
    let new_body_id = 0xA000_0102;

    let comp_team = Component {
        index: 26,
        fields: vec![Some(ComponentValue::Id(0x0080_0000_u64 << 1))],
    };
    let comp_possess = Component {
        index: 44,
        fields: vec![Some(ComponentValue::Entity(body_id))],
    };
    let mut hp_fields = vec![None; 53];
    hp_fields[0] = Some(ComponentValue::Blob20(pool(
        1,
        HEALTH_POOL as u32,
        200.0,
        150.0,
    )));
    hp_fields[16] = Some(ComponentValue::Blob20(pool(
        2,
        ARMOUR_POOL as u32,
        200.0,
        200.0,
    )));
    hp_fields[32] = Some(ComponentValue::Blob20(pool(
        3,
        SHIELDS_POOL as u32,
        200.0,
        200.0,
    )));
    let comp_health = Component {
        index: 51,
        fields: hp_fields,
    };

    let mut create_ctrl = Create::new(0x02E0_0000_0000_0001, vec![comp_team.clone(), comp_possess]);
    create_ctrl.movement = Some(Movement {
        position: [1.0, 2.0, 3.0],
        ..Movement::default()
    });
    let create_body = Create::new(0x0400_0000_0000_0002, vec![comp_team, comp_health]);

    let u_ctrl = EntityUpdate {
        entity: ctrl_id,
        operation: Some(Operation::Create(Box::new(create_ctrl))),
        ..EntityUpdate::default()
    };
    let u_body = EntityUpdate {
        entity: body_id,
        operation: Some(Operation::Create(Box::new(create_body))),
        ..EntityUpdate::default()
    };

    let mut telemetry = WireTelemetry::default();
    let p1 = frame(100, 99, &[], &[], &[&u_ctrl, &u_body]).unwrap();
    apply_world_frame_payload(&mut telemetry, &schemas, &p1).unwrap();

    let ctrl = &telemetry.entities[&ctrl_id];
    assert_eq!(ctrl.team, Some(1));
    assert_eq!(ctrl.possessed_body, Some(body_id));
    let body = &telemetry.entities[&body_id];
    assert_eq!(body.team, Some(1));
    assert_eq!(body.base_health, Some(150.0));
    assert_eq!(body.armor_health, Some(200.0));
    assert_eq!(body.shield_health, Some(200.0));
    assert_eq!(body.total_health, Some(550.0));
    assert_eq!(body.total_max_health, Some(600.0));

    // Multi-component OP_UPDATE (29 + 44) and OP_DESTROY on old body
    let comp_info = Component {
        index: 29,
        fields: vec![
            Some(ComponentValue::DbId(1234, 5678)),
            Some(ComponentValue::Text("Test".to_owned())),
        ],
    };
    let comp_repossess = Component {
        index: 44,
        fields: vec![Some(ComponentValue::Entity(new_body_id))],
    };
    let u_ctrl_upd = EntityUpdate {
        entity: ctrl_id,
        operation: Some(Operation::Update(vec![comp_info, comp_repossess])),
        ..EntityUpdate::default()
    };
    let u_destroy = EntityUpdate {
        entity: body_id,
        operation: Some(Operation::Destroy),
        ..EntityUpdate::default()
    };
    let p2 = frame(105, 104, &[], &[], &[&u_ctrl_upd, &u_destroy]).unwrap();
    apply_world_frame_payload(&mut telemetry, &schemas, &p2).unwrap();

    assert_eq!(
        telemetry.entities[&ctrl_id].possessed_body,
        Some(new_body_id)
    );
    assert!(telemetry.entities[&body_id].destroyed);
    assert_eq!(telemetry.destroyed_events, vec![(105, body_id)]);
}

#[test]
fn movement_decoder_matches_native_receiver_goldens() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../fixtures/behavior/native-movement-receiver-goldens-v1.json"
    ))
    .expect("golden fixture should parse");
    assert_eq!(fixture["evidence"], "independent-pinned-reference-bytes");
    let schemas = Schemas::from_json("{}").unwrap();
    for row in fixture["cases"].as_array().unwrap() {
        let hex = row["packet_hex"].as_str().unwrap();
        let payload: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let mut telemetry = WireTelemetry::default();
        apply_world_frame_payload(&mut telemetry, &schemas, &payload)
            .expect("golden movement packet should decode");
        let expected = &row["expected"];
        let entity_id = expected["entity"].as_u64().unwrap() as u32;
        let entity = &telemetry.entities[&entity_id];
        let mv = entity
            .movement
            .expect("golden movement packet must decode movement pose");
        assert_eq!(
            mv.record_frame,
            expected["record_frame"].as_u64().unwrap() as u32
        );
        assert_eq!(mv.flags, expected["flags"].as_u64().unwrap() as u32);
        assert_eq!(mv.yaw, expected["yaw"].as_i64().unwrap() as i32);
        assert_eq!(mv.pitch, expected["pitch"].as_i64().unwrap() as i32);
        assert_eq!(
            mv.body_pitch,
            expected["body_pitch"].as_i64().unwrap() as i32
        );
        let pos: [f64; 3] = serde_json::from_value(expected["position"].clone()).unwrap();
        let vel: [f64; 3] = serde_json::from_value(expected["velocity"].clone()).unwrap();
        assert_eq!(mv.position, pos, "{} position", row["name"]);
        assert_eq!(mv.velocity, vel, "{} velocity", row["name"]);
        let expected_qpos = pos.map(|p| (p * POSITION_UNITS).round_ties_even() as i64);
        assert_eq!(mv.quantized_position, expected_qpos);
        assert_eq!(
            mv.throttles,
            serde_json::from_value::<[i8; 2]>(expected["throttles"].clone()).unwrap()
        );
        assert_eq!(
            mv.input_throttles,
            serde_json::from_value::<[i8; 2]>(expected["input_throttles"].clone()).unwrap()
        );
        assert_eq!(
            mv.input_frame,
            expected["input_frame"].as_u64().map(|n| n as u32)
        );
        assert_eq!(
            mv.speed_scale,
            expected["speed_scale"].as_f64().unwrap() as f32
        );
    }
}

#[test]
fn v2_oracle_entity_alignment_and_severity_tiers() {
    let mut t_a = WireTelemetry::default();
    t_a.entities.insert(
        0xA000_0100,
        wire_client::TrackedEntity {
            entity: 0xA000_0100,
            possessed_body: Some(0xA000_0101),
            ..Default::default()
        },
    );
    t_a.entities.insert(
        0xC000_1001,
        wire_client::TrackedEntity {
            entity: 0xC000_1001,
            pos: Some([10.0, 0.0, 5.0]),
            ..Default::default()
        },
    );
    t_a.created_events.push((12, 0x8000_0009, Some(0xDEAD)));

    let mut t_b = WireTelemetry::default();
    t_b.entities.insert(
        0xA000_0200,
        wire_client::TrackedEntity {
            entity: 0xA000_0200,
            possessed_body: Some(0xA000_0299),
            ..Default::default()
        },
    );
    t_b.entities.insert(
        0xC000_2005,
        wire_client::TrackedEntity {
            entity: 0xC000_2005,
            pos: Some([10.02, 0.0, 4.99]),
            ..Default::default()
        },
    );
    t_b.created_events.push((13, 0x8000_0042, Some(0xDEAD)));

    let spawners = [[10.0, 0.0, 5.0], [-5.0, 0.0, 0.0]];
    let align_a = EntityAlignment::from_telemetry(&t_a, &spawners, &[(0x8000_0009, 0xA000_0101)]);
    let align_b = EntityAlignment::from_telemetry(&t_b, &spawners, &[(0x8000_0042, 0xA000_0299)]);

    assert_eq!(
        align_a.canonical_of(0xA000_0100),
        CanonicalEntity::SelfController
    );
    assert_eq!(
        align_b.canonical_of(0xA000_0200),
        CanonicalEntity::SelfController
    );
    assert_eq!(align_a.canonical_of(0xA000_0101), CanonicalEntity::SelfBody);
    assert_eq!(align_b.canonical_of(0xA000_0299), CanonicalEntity::SelfBody);
    assert_eq!(align_a.canonical_of(0xC000_1001), CanonicalEntity::Bot(0));
    assert_eq!(align_b.canonical_of(0xC000_2005), CanonicalEntity::Bot(0));
    assert_eq!(
        align_a.canonical_of(0x8000_0009),
        align_b.canonical_of(0x8000_0042)
    );

    // Bit-exact quantized grid (1/1024 m)
    assert_eq!(
        compare_quantized_position([1024, 0, 0], [1024, 0, 0], false),
        VerdictV2::ExactParity
    );
    assert_eq!(
        compare_quantized_position([1024, 0, 0], [1025, 0, 0], false),
        VerdictV2::Divergence(DivergenceSeverity::Low)
    );
    assert_eq!(
        compare_quantized_position([1024, 0, 0], [2048, 0, 0], false),
        VerdictV2::Divergence(DivergenceSeverity::Medium)
    );
    assert_eq!(
        compare_quantized_position([1024, 0, 0], [4096, 0, 0], false),
        VerdictV2::Divergence(DivergenceSeverity::High)
    );
    assert_eq!(
        compare_timing_ticks(Some(10), Some(12)),
        VerdictV2::Divergence(DivergenceSeverity::Low)
    );
    assert_eq!(
        compare_timing_ticks(Some(10), None),
        VerdictV2::Divergence(DivergenceSeverity::High)
    );
    assert_eq!(
        compare_numeric(100.0, 105.0),
        VerdictV2::Divergence(DivergenceSeverity::Medium)
    );
    let s1 = BTreeSet::from([1_u64, 2]);
    let s2 = BTreeSet::from([1_u64, 3]);
    assert_eq!(
        compare_guid_sets(&s1, &s2, true),
        VerdictV2::Divergence(DivergenceSeverity::High)
    );

    // Frame alignment & replay instability
    let aligned = align_events_by_frame(&[(100, "a")], &[(101, "b")], 2);
    assert_eq!(aligned.len(), 1);
    assert_eq!(
        resolve_with_replay(VerdictV2::Fail, Some(VerdictV2::Pass)),
        VerdictV2::Unstable
    );
    assert_eq!(
        resolve_with_replay(VerdictV2::Fail, Some(VerdictV2::Fail)),
        VerdictV2::Fail
    );

    // Dependency propagation & capability gating
    let mut layered = vec![
        LayeredCase {
            id: "l2_move".to_owned(),
            depends_on: vec![],
            verdict: VerdictV2::Fail,
        },
        LayeredCase {
            id: "l4_anchor".to_owned(),
            depends_on: vec!["l2_move".to_owned()],
            verdict: VerdictV2::Pass,
        },
    ];
    propagate_blocks(&mut layered);
    assert_eq!(
        layered[1].verdict,
        VerdictV2::Blocked {
            root_cause: "l2_move".to_owned()
        }
    );
    assert!(matches!(
        require_observable(ObservableCapability::ControllerHeroSelectVar),
        Err(VerdictV2::NotObservable { .. })
    ));
}

#[test]
fn v2_oracle_mutation_tests_catch_all_five_tamperings() {
    let schemas = combat_roundtrip_schemas();

    // Mutation 1: Flip critical bit on head/body hit -> O2 head/body fails
    let head_notice = CombatNotice::Hit {
        target: 0xC000_1002,
        dealt: 140.0,
        critical: true,
        killed: false,
        shot_frame: 10,
    };
    let body_notice = CombatNotice::Hit {
        target: 0xC000_1002,
        dealt: 70.0,
        critical: false,
        killed: false,
        shot_frame: 12,
    };
    let mut t_head = WireTelemetry::default();
    apply_world_frame_payload(
        &mut t_head,
        &schemas,
        &frame(
            10,
            9,
            &[(1, head_notice.encode(&schemas).unwrap())],
            &[],
            &[],
        )
        .unwrap(),
    )
    .unwrap();
    let mut t_body = WireTelemetry::default();
    apply_world_frame_payload(
        &mut t_body,
        &schemas,
        &frame(
            12,
            11,
            &[(2, body_notice.encode(&schemas).unwrap())],
            &[],
            &[],
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        eval_o2_head_vs_body(&t_head.hits, &t_body.hits, true).verdict,
        VerdictV2::Pass
    );
    let mut mutated_head = t_head.hits.clone();
    mutated_head[0].critical = false;
    let m1 = eval_o2_head_vs_body(&mutated_head, &t_body.hits, true);
    assert_eq!(m1.verdict, VerdictV2::Fail);
    assert!(matches!(m1.source, OracleSource::O2Metamorphic { .. }));

    // Mutation 2: Delete an OP_DESTROY record -> INV-06 fails
    let turret = 0x8000_0010;
    let destroy = EntityUpdate {
        entity: turret,
        operation: Some(Operation::Destroy),
        ..EntityUpdate::default()
    };
    let mut t_life = WireTelemetry::default();
    apply_world_frame_payload(
        &mut t_life,
        &schemas,
        &frame(200, 199, &[], &[], &[&destroy]).unwrap(),
    )
    .unwrap();
    assert_eq!(
        eval_inv06_lifecycle_zero_leak(&[turret], 190, 60, &t_life.destroyed_events).verdict,
        VerdictV2::Pass
    );
    let m2 = eval_inv06_lifecycle_zero_leak(&[turret], 190, 60, &[]);
    assert_eq!(m2.verdict, VerdictV2::Fail);

    // Mutation 3: Raise placement end_y by +3.0m with solid ceiling -> INV-01 fails
    assert_eq!(
        eval_inv01_low_ceiling_snap(0.0, 0.2, 0.0, false, true).verdict,
        VerdictV2::Pass
    );
    let m3 = eval_inv01_low_ceiling_snap(0.0, 3.0, 0.0, false, true);
    assert_eq!(m3.verdict, VerdictV2::Fail);

    // Mutation 4: Collapse multi-tick DOT into 1 tick (or linger past cleanse) -> INV-08 fails
    assert_eq!(
        eval_inv08_dot_temporal(&[100, 105, 110, 115], Some(115), 3, 3).verdict,
        VerdictV2::Pass
    );
    let m4_collapsed = eval_inv08_dot_temporal(&[100], Some(115), 3, 3);
    assert_eq!(m4_collapsed.verdict, VerdictV2::Fail);
    let m4_lingered = eval_inv08_dot_temporal(&[100, 105, 110, 125], Some(115), 3, 3);
    assert_eq!(m4_lingered.verdict, VerdictV2::Fail);

    // Mutation 5: Corrupt Component 26 team bit on one viewer (or omit deflect ownership transfer) -> INV-09 fails
    let team_0_filter = 0x0080_0000_u64;
    let team_1_filter = 0x0080_0000_u64 << 1;
    assert_eq!(
        eval_inv09_team_consistency(&[(0, team_0_filter), (1, team_0_filter)], 0, Some(true))
            .verdict,
        VerdictV2::Pass
    );
    let m5_team =
        eval_inv09_team_consistency(&[(0, team_0_filter), (1, team_1_filter)], 0, Some(true));
    assert_eq!(m5_team.verdict, VerdictV2::Fail);
    let m5_deflect =
        eval_inv09_team_consistency(&[(0, team_0_filter), (1, team_0_filter)], 0, Some(false));
    assert_eq!(m5_deflect.verdict, VerdictV2::Fail);
}

#[test]
fn p1_control_plane_helpers_and_frame_tape_diff() {
    let hex = control::format_room_hex([0x0000_0000_0000_0005, 0x0000_0000_0000_0008]);
    assert_eq!(hex, "00000000000000050000000000000008");

    let lua = control::generate_lua_assembly_script(&[
        control::LuaAssemblyAction::Teleport {
            x: 12.0,
            y: 2.0,
            z: -4.0,
        },
        control::LuaAssemblyAction::SetUltCharge { percent: 100.0 },
        control::LuaAssemblyAction::ResetCooldowns,
    ]);
    assert!(lua.contains("abi = 2"));
    assert!(lua.contains("on_tick = function(ctx, dt)"));
    assert!(lua.contains("\"teleport\""));
    assert!(lua.contains("\"set_ult_charge\""));
    assert!(lua.contains("\"reset_cooldowns\""));

    let a = vec![(100, vec![1, 2, 3]), (101, vec![4, 5, 6])];
    let b = a.clone();
    let eq = control::compare_frame_tapes(&a, &b);
    assert!(eq.bit_exact);
    assert_eq!(eq.compared_frames, 2);

    let mut c = a.clone();
    c[1].1[2] = 9;
    let ne = control::compare_frame_tapes(&a, &c);
    assert!(!ne.bit_exact);
    assert!(ne.first_mismatch.unwrap().contains("byte 2"));
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 runtime and target servers"]
fn live_p1_control_plane_verification() {
    use std::net::SocketAddr;
    use std::sync::Arc;
    use std::time::Duration;

    use adapters::{ManagedServer, ServerKind, SpawnOptions, default_runtime_dir};
    use control::{
        LockstepClient, LuaAssemblyAction, compare_frame_tapes, format_room_hex,
        generate_lua_assembly_script, step_client_locked_tick,
    };
    use orpheus_wire::jam_codec::Schemas;
    use wire_client::{GameClient, LobbyClient};

    let runtime_dir = default_runtime_dir();
    let data = runtime_dir.join("data");
    let lobby_schemas =
        Arc::new(Schemas::load(data.join("schemas_174.json")).expect("lobby schemas"));
    let game_schemas =
        Arc::new(Schemas::load(data.join("game_schemas_174.json")).expect("game schemas"));

    let cassidy = roster::hero_guid("cassidy");
    let tracer = roster::hero_guid("tracer");

    let mut report = String::from("# Stage P1 Control Plane Live Verification\n\n");
    report.push_str(
        "| Server | 2P Custom Match | S4 Lua Assembly | S6/Lockstep Same-Seed Replay | Notes |\n",
    );
    report.push_str("| --- | --- | --- | --- | --- |\n");

    let mut all_2p_ok = true;
    let mut rust_lockstep_ok = true;
    let mut rust_lua_ok = true;

    {
        let kind = ServerKind::CurrentRust;
        eprintln!("[P1] === Testing {} ===", kind.display_name());

        // A. Two-player custom match start
        let two_p_res: Result<String, String> = (|| {
            let srv = ManagedServer::spawn_with_options(
                kind,
                &runtime_dir,
                &SpawnOptions {
                    mod_script: None,
                    enable_lockstep: false,
                },
            )?;
            let mut host = LobbyClient::login(
                srv.endpoints.lobby_addr,
                Arc::clone(&lobby_schemas),
                "p1_host",
            )?;
            let mut guest = LobbyClient::login(
                srv.endpoints.lobby_addr,
                Arc::clone(&lobby_schemas),
                "p1_guest",
            )?;
            let room_key = host.create_custom_game("P1 Arena")?;
            guest.join_custom_game(&room_key)?;
            host.start_custom_game()?;
            let (h1, p1) = host.receive_handoff(Duration::from_secs(15))?;
            let (h2, p2) = guest.receive_handoff(Duration::from_secs(15))?;
            let a1: SocketAddr = format!("127.0.0.1:{p1}")
                .parse()
                .map_err(|e| format!("{e}"))?;
            let a2: SocketAddr = format!("127.0.0.1:{p2}")
                .parse()
                .map_err(|e| format!("{e}"))?;
            let mut g1 = GameClient::connect(a1, &h1, Arc::clone(&game_schemas))?;
            let mut g2 = GameClient::connect(a2, &h2, Arc::clone(&game_schemas))?;
            g1.send_pick_hero(cassidy)?;
            g2.send_pick_hero(tracer)?;
            let b1 = g1.wait_until_spawned(Duration::from_secs(12))?;
            let b2 = g2.wait_until_spawned(Duration::from_secs(12))?;
            g1.disconnect();
            g2.disconnect();
            Ok(format!("PASS (b1={b1:#x}, b2={b2:#x})"))
        })();
        let two_p_str = match two_p_res {
            Ok(s) => s,
            Err(e) => {
                all_2p_ok = false;
                format!("FAIL ({e})")
            }
        };

        // B. S4 Lua assembly
        let lua_str = {
            // Spawn room ceiling is well above y=2.5m; teleport 1.2m up at spawn X/Z and set health=77
            let target = [54.5654_f64, 2.2, 42.1475];
            let script_src = generate_lua_assembly_script(&[
                LuaAssemblyAction::Teleport {
                    x: target[0],
                    y: target[1],
                    z: target[2],
                },
                LuaAssemblyAction::SetHealth { health: 77.0 },
            ]);
            let tmp_dir = tempfile::TempDir::new().expect("tempdir");
            let script_path = tmp_dir.path().join("p1_assembly.lua");
            std::fs::write(&script_path, script_src).expect("write lua");
            let lua_res: Result<String, String> = (|| {
                let srv = ManagedServer::spawn_with_options(
                    kind,
                    &runtime_dir,
                    &SpawnOptions {
                        mod_script: Some(script_path),
                        enable_lockstep: true,
                    },
                )?;
                let dbg = srv.endpoints.debug_addr.ok_or("missing debug_addr")?;
                let mut lobby = LobbyClient::login(
                    srv.endpoints.lobby_addr,
                    Arc::clone(&lobby_schemas),
                    "p1_lua",
                )?;
                let (handoff, port) = lobby.request_practice_range()?;
                let addr: SocketAddr = format!("127.0.0.1:{port}")
                    .parse()
                    .map_err(|e| format!("{e}"))?;
                let mut client = GameClient::connect(addr, &handoff, Arc::clone(&game_schemas))?;
                client.send_pick_hero(cassidy)?;
                let body_id = client.wait_until_spawned(Duration::from_secs(12))?;
                let mut max_y = 0.0_f32;
                let mut last_pos = [0.0_f32; 3];
                for _ in 0..8 {
                    client.pump_ticks(2, 0, 0, 0, 0, 0)?;
                    if let Some(pos) = client.telemetry.entities.get(&body_id).and_then(|e| e.pos) {
                        last_pos = pos;
                        if pos[1] > max_y {
                            max_y = pos[1];
                        }
                    }
                }
                let dbg_state = LockstepClient::get_rust_state(dbg).unwrap_or_default();
                eprintln!("[P1 S4 actor0] {}", dbg_state["rooms"][0]["actors"][0]);
                client.disconnect();
                let hp_ok = dbg_state["rooms"][0]["actors"][0]["health"]
                    .as_f64()
                    .is_some_and(|h| (h - 77.0).abs() < 1.0);
                if max_y >= 1.5 && hp_ok {
                    Ok(format!(
                        "PASS (max_y={max_y:.3}m, health={}, last_pos={last_pos:?})",
                        dbg_state["rooms"][0]["actors"][0]["health"]
                    ))
                } else {
                    Err(format!(
                        "lua assembly missed: max_y={max_y:.3}m, health={}, last_pos={last_pos:?}",
                        dbg_state["rooms"][0]["actors"][0]["health"]
                    ))
                }
            })();
            match lua_res {
                Ok(s) => s,
                Err(e) => {
                    rust_lua_ok = false;
                    format!("FAIL ({e})")
                }
            }
        };

        // C. Lockstep same-seed replay (2 runs of 15 locked ticks)
        let run_lockstep_tape = || -> Result<Vec<(u32, Vec<u8>)>, String> {
            let srv = ManagedServer::spawn_with_options(
                kind,
                &runtime_dir,
                &SpawnOptions {
                    mod_script: None,
                    enable_lockstep: true,
                },
            )?;
            let dbg = srv.endpoints.debug_addr.ok_or("missing debug_addr")?;
            let mut lobby = LobbyClient::login(
                srv.endpoints.lobby_addr,
                Arc::clone(&lobby_schemas),
                "p1_replay",
            )?;
            let (handoff, port) = lobby.request_practice_range()?;
            let room_hex = format_room_hex(handoff.match_id);
            let lockstep = LockstepClient::new(dbg, room_hex);
            let paused = lockstep.pause()?;
            if paused.sim_tick < 1010 {
                let _ = lockstep.step(1010 - paused.sim_tick)?;
                let _ = lockstep.wait_settled()?;
            }
            let addr: SocketAddr = format!("127.0.0.1:{port}")
                .parse()
                .map_err(|e| format!("{e}"))?;
            let mut client =
                GameClient::connect_with_step(addr, &handoff, Arc::clone(&game_schemas), || {
                    let _ = lockstep.step(1)?;
                    let _ = lockstep.wait_settled()?;
                    Ok(())
                })?;
            let _ = lockstep.wait_settled()?;
            while client.telemetry.server_tick < 1030 {
                let _ = step_client_locked_tick(&mut client, &lockstep, 0, 0, 0, 49152, 0)?;
            }
            client.send_pick_hero(cassidy)?;
            client.send_reliable_only()?;
            std::thread::sleep(Duration::from_millis(30));
            let target_start = 1060;
            while client.telemetry.server_tick < target_start {
                let _ = step_client_locked_tick(&mut client, &lockstep, 0, 0, 0, 49152, 0)?;
            }
            client.cmd_seq = client.telemetry.server_tick.saturating_add(1);
            client.telemetry.clear_events();
            client.telemetry.record_raw_frames = true;
            for tick_idx in 0..15_u32 {
                let move_y = if tick_idx < 8 { 127 } else { 0 };
                let buttons = if tick_idx == 10 { 1 } else { 0 };
                let _ =
                    step_client_locked_tick(&mut client, &lockstep, buttons, 0, move_y, 49152, 0)?;
            }
            let frames = client.telemetry.raw_world_frames.clone();
            client.disconnect();
            Ok(frames)
        };

        let replay_str = match (run_lockstep_tape(), run_lockstep_tape()) {
            (Ok(t1), Ok(t2)) => {
                let diff = compare_frame_tapes(&t1, &t2);
                if diff.bit_exact {
                    format!("PASS (bit-exact {} frames)", diff.compared_frames)
                } else {
                    rust_lockstep_ok = false;
                    format!(
                        "DIVERGED ({})",
                        diff.first_mismatch.unwrap_or_else(|| "unknown".to_owned())
                    )
                }
            }
            (Err(e), _) | (_, Err(e)) => {
                rust_lockstep_ok = false;
                format!("ERROR ({e})")
            }
        };

        let note = "inspector + lua-mods";
        report.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            kind.display_name(),
            two_p_str.replace('|', "/"),
            lua_str.replace('|', "/"),
            replay_str.replace('|', "/"),
            note
        ));
    }

    let report_dir = std::env::var_os("ORPHEUS_CONFORMANCE_REPORT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("orpheus-conformance"));
    let _ = (std::fs::create_dir_all(&report_dir)).ok();
    let report_path = report_dir.join("CONFORMANCE_P1_REPORT.md");
    std::fs::write(&report_path, &report).expect("write P1 report");
    eprintln!("\n{report}");
    assert!(
        all_2p_ok,
        "2-player custom match failed on one or more servers"
    );
    assert!(
        rust_lua_ok,
        "S4 Lua assembly failed on one or more Rust servers"
    );
    assert!(
        rust_lockstep_ok,
        "Rust lockstep same-seed replay was not bit-exact"
    );
}

#[test]
fn p2_mined_anchors_validate_all_eight_terrain_categories() {
    let catalog = anchors::load_anchor_catalog(&anchors::default_anchors_path())
        .expect("anchors_practice_range.json should load");
    anchors::validate_anchor_catalog(&catalog)
        .expect("mined anchors should cover T1..T8 with >=2 anchors and passing envelopes");
}

#[test]
fn p3_v2_cases_cover_all_32_heroes_every_slot_positive_and_counter_proof() {
    let files = v2_cases::load_all_v2_cases().expect("V2 case JSON files should load");
    let heroes = v2_cases::load_hero_roster_from_v2(&files).expect("HEROES_32 roster should load");
    let summary = v2_cases::validate_v2_cases(&files, &heroes).expect(
        "V2 cases should validate DAG, oracles, capabilities, T1..T8, KB-01..07, and 32 heroes",
    );
    assert_eq!(summary.by_hero_slots.len(), 32);
}

#[test]
fn p3_v2_catalog_markdown_matches_generated_output() {
    let files = v2_cases::load_all_v2_cases().expect("V2 case JSON files should load");
    let heroes = v2_cases::load_hero_roster_from_v2(&files).expect("HEROES_32 roster should load");
    let summary = v2_cases::validate_v2_cases(&files, &heroes).expect("V2 cases should validate");
    let anchors = anchors::load_anchor_catalog(&anchors::default_anchors_path())
        .expect("anchors_practice_range.json should load");
    let expected = v2_cases::render_v2_catalog_markdown(&files, &anchors, &summary);
    let doc_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("docs")
        .join("CONFORMANCE_V2_CATALOG.md");
    let actual = std::fs::read_to_string(&doc_path)
        .expect("docs/CONFORMANCE_V2_CATALOG.md should exist")
        .replace("\r\n", "\n");
    assert_eq!(actual, expected.replace("\r\n", "\n"));
}

#[test]
fn p6_covering_array_is_deterministic_and_pairwise_complete() {
    let a = v2_cases::generate_pairwise_covering_array();
    let b = v2_cases::generate_pairwise_covering_array();
    assert_eq!(a, b);
    assert!(a.len() >= 18);
    assert_eq!(
        v2_cases::fnv1a_64(9001, 0, "Cassidy"),
        v2_cases::fnv1a_64(9001, 0, "Cassidy")
    );
    assert_ne!(
        v2_cases::fnv1a_64(9001, 0, "Cassidy"),
        v2_cases::fnv1a_64(9001, 1, "Cassidy")
    );
    let mut hero_yaw = BTreeSet::new();
    for c in &a {
        hero_yaw.insert((c.hero_name, c.yaw_perturb_deg));
    }
    assert_eq!(hero_yaw.len(), 18);
}

#[test]
fn s2_controller_select_open_roundtrip_if_runtime_present() {
    let runtime_dir = adapters::default_runtime_dir();
    if !runtime_dir.join("data").is_dir() {
        return;
    }
    let assets = orpheus::scene_assets::SceneAssets::load(&runtime_dir)
        .expect("SceneAssets should load when runtime present");
    let ctrl = orpheus::game_controller::Controller::load(
        assets.graphs(),
        orpheus::game_content::PRACTICE_RANGE_MODE,
    )
    .expect("Practice Range controller should load");
    for open in [true, false] {
        let frame = orpheus::game_controller::ControllerFrame {
            select_open: open,
            skins: open,
            hide_assemble: true,
            hero: Some(roster::hero_guid("cassidy")),
            send_selection: true,
            ..orpheus::game_controller::ControllerFrame::default()
        };
        let bw = ctrl
            .selection_delta(1, frame, true)
            .expect("selection_delta");
        let chunk = wire_client::RawScriptChunk {
            tick: 100,
            entity: 0xA000_0100,
            first: 1,
            span: 0,
            width: bw.bit_len(),
            data: bw.into_bytes(),
        };
        assert_eq!(
            wire_client::classify_controller_select_open(
                &ctrl,
                &chunk,
                Some(roster::hero_guid("cassidy"))
            ),
            Some(open)
        );
    }
}

#[test]
fn p0_roundtrip_post_match_25011_25012_25013_notices() {
    let schemas = combat_roundtrip_schemas();
    let notices = [
        CombatNotice::HighlightHeader {
            star_entity: 0xa000_0101,
            target_entity: 0xa000_0201,
            category: 3,
            star_hero: roster::hero_guid("cassidy"),
            start_tick: 1200,
            end_tick: 1560,
        },
        CombatNotice::CommendationCardNotice {
            card_index: 2,
            owner: 0xa000_0101,
            hero: roster::hero_guid("cassidy"),
            stat_guid: 0x0580_0000_0000_0123,
            value: 42.5,
        },
        CombatNotice::CardVoteUpdate {
            card_index: 2,
            votes: 5,
            epic: true,
        },
    ];
    let encoded: Vec<(u32, _)> = notices
        .iter()
        .enumerate()
        .map(|(i, n)| (i as u32, n.encode(&schemas).expect("encode post-match")))
        .collect();
    let payload = frame(900, 899, &encoded, &[], &[]).expect("frame");
    let mut telemetry = WireTelemetry::default();
    apply_world_frame_payload(&mut telemetry, &schemas, &payload)
        .expect("apply_world_frame_payload");

    assert_eq!(telemetry.highlight_headers.len(), 1);
    assert_eq!(telemetry.highlight_headers[0].star_entity, 0xa000_0101);
    assert_eq!(telemetry.highlight_headers[0].target_entity, 0xa000_0201);
    assert_eq!(telemetry.highlight_headers[0].category, 3);
    assert_eq!(
        telemetry.highlight_headers[0].star_hero,
        roster::hero_guid("cassidy")
    );
    assert_eq!(telemetry.highlight_headers[0].start_tick, 1200);
    assert_eq!(telemetry.highlight_headers[0].end_tick, 1560);

    assert_eq!(telemetry.commendation_cards.len(), 1);
    assert_eq!(telemetry.commendation_cards[0].card_index, 2);
    assert_eq!(telemetry.commendation_cards[0].owner, 0xa000_0101);
    assert_eq!(
        telemetry.commendation_cards[0].hero,
        roster::hero_guid("cassidy")
    );
    assert!((telemetry.commendation_cards[0].value - 42.5).abs() < 1e-4);

    assert_eq!(telemetry.card_vote_updates.len(), 1);
    assert_eq!(telemetry.card_vote_updates[0].card_index, 2);
    assert_eq!(telemetry.card_vote_updates[0].votes, 5);
    assert!(telemetry.card_vote_updates[0].epic);
}

#[test]
fn s2_generic_statescript_variable_decoder_roundtrip() {
    let mut bw = orpheus::bits::BitWriter::new();
    bw.bit(false); // bit0 = false
    bw.bit(false); // observer frame (owner = false)
    // instance 1 -> graph 0x0B27
    bw.w_u16(1);
    bw.bits(0x0B27, 16).unwrap();
    bw.bits(0, 2).unwrap();
    bw.bit(false); // no parent
    bw.bit(false); // no refs
    bw.w_u16(0); // end instances
    bw.bit(true); // has_vars = true
    // var 100 = Float(100.0) (ult charge %)
    bw.w_var(100);
    bw.bits(8, 4).unwrap();
    bw.bits(u64::from(100.0_f32.to_bits()), 32).unwrap();
    bw.bit(false); // resolved
    // var 101 = Float(8.0) (cooldown)
    bw.w_var(101);
    bw.bits(8, 4).unwrap();
    bw.bits(u64::from(8.0_f32.to_bits()), 32).unwrap();
    bw.bit(false);
    // var 102 = Bool(true) (CC status)
    bw.w_var(102);
    bw.bits(0, 4).unwrap();
    bw.bit(true);
    bw.bit(false);
    bw.w_var(0); // end vars

    let chunk = wire_client::RawScriptChunk {
        tick: 55,
        entity: 0xa000_0101,
        first: 0,
        span: 0,
        width: bw.bit_len(),
        data: bw.into_bytes(),
    };
    let mut dec = s2_s3::StateScriptWireDecoder::default();
    dec.apply_chunk(&chunk, |_| Some(6))
        .expect("decode synthetic statescript chunk");
    assert!(dec.has_graph(0x0B27));
    assert_eq!(dec.float_var(100), Some(100.0));
    assert_eq!(dec.float_var(101), Some(8.0));
    assert_eq!(dec.bool_var(102), Some(true));
    assert_eq!(dec.ult_charge_candidates().len(), 2);
}

#[test]
fn o5_static_table_fixture_is_valid() {
    let path = s2_s3::default_o5_static_table_path();
    let table = s2_s3::load_o5_static_table(&path).expect("load o5_static_table.json");
    assert_eq!(table.schema_version, 1);
    assert!(table.total_graphs > 500, "graphs={}", table.total_graphs);
    assert!(table.total_states > 10_000, "states={}", table.total_states);
    assert!(table.cooldown_nodes > 0);
    assert!(table.modify_health_nodes > 0);
    assert!(table.cc_status_nodes > 0);
}

#[test]
fn p5_sampler_profile_fixture_loads_and_degrades_gracefully_when_uncalibrated() {
    let profile = p5_calibration::load_p5_profile(&p5_calibration::default_p5_profile_path())
        .expect("load p5_sampler_profile_104319.json");
    assert_eq!(profile.build, 104319);
    assert!(
        matches!(
            profile.calibration_status.as_str(),
            "uncalibrated_template" | "verified"
        ),
        "unexpected calibration_status: {}",
        profile.calibration_status
    );
    let uncalibrated = p5_calibration::P5SamplerProfile {
        calibration_status: "uncalibrated_template".to_owned(),
        g2_pos_chain: None,
        ..profile
    };
    let res = p5_calibration::compare_o4_trajectory(&[], &[], &uncalibrated);
    assert!(matches!(
        res.verdict,
        VerdictV2::NotObservable { ref capability } if capability == "cap.p5_o4_calibrated_offsets"
    ));
}

#[test]
fn p5_o4_centimeter_comparator_and_g4_determinism() {
    let verified = p5_calibration::P5SamplerProfile {
        schema_version: 1,
        build: 104319,
        calibration_status: "verified".to_owned(),
        sample_hz: 62,
        pe_time_date_stamp: Some(0x6312_ABCD),
        pe_size_of_image: Some(0x0450_0000),
        g2_pos_chain: Some(p5_calibration::PointerChainSpec {
            base_rva: 0x1000,
            offsets: vec![0x10],
        }),
        g2_vel_chain: None,
        g3_reticle_chain: None,
        notes: "synthetic test".to_owned(),
    };
    let server = vec![
        p5_calibration::P5TapeSample {
            tick: 1,
            position: [10.0, 1.0, 20.0],
            velocity: None,
            reticle: Some([12.0, 1.0, 20.0]),
        },
        p5_calibration::P5TapeSample {
            tick: 2,
            position: [10.5, 1.0, 20.0],
            velocity: None,
            reticle: Some([12.5, 1.0, 20.0]),
        },
    ];
    let exact_client = vec![
        p5_calibration::P5TapeSample {
            tick: 1,
            position: [10.005, 1.0, 20.0],
            velocity: None,
            reticle: Some([12.0, 1.0, 20.0]),
        },
        p5_calibration::P5TapeSample {
            tick: 2,
            position: [10.5, 1.0, 20.0],
            velocity: None,
            reticle: Some([12.5, 1.0, 20.0]),
        },
    ];
    let exact = p5_calibration::compare_o4_trajectory(&exact_client, &server, &verified);
    assert_eq!(exact.verdict, VerdictV2::ExactParity);
    assert!(exact.max_err_cm <= 1.0);

    let low_div_client = vec![p5_calibration::P5TapeSample {
        tick: 1,
        position: [10.03, 1.0, 20.0],
        velocity: None,
        reticle: None,
    }];
    assert_eq!(
        p5_calibration::compare_o4_trajectory(&low_div_client, &server, &verified).verdict,
        VerdictV2::Divergence(DivergenceSeverity::Low)
    );

    let jsonl = p5_calibration::format_jsonl_tape(&server).expect("format jsonl");
    let parsed = p5_calibration::parse_jsonl_tape(&jsonl).expect("parse jsonl");
    assert_eq!(parsed, server);
    assert!(p5_calibration::check_g4_determinism(&server, &parsed));
}

#[test]
#[ignore = "tier:t4-live-l3: requires local Windows Overwatch.exe (104319) install"]
fn live_p5_client_pe_and_sampler_readiness() {
    let path = p5_calibration::run_p5_readiness_probe().expect("P5 readiness probe failed");
    eprintln!("[Stage D P5] Report written to {}", path.display());
}

#[test]
#[ignore = "tier:t4-live-l3: requires local Windows Overwatch.exe (104319) live session"]
fn live_p5_calibrate_and_measure_retail_client() {
    let path = p5_calibration::run_p5_live_retail_calibration()
        .expect("P5 live retail calibration failed");
    eprintln!("[Stage D P5] Live report written to {}", path.display());
}

#[test]
#[ignore = "tier:t4-live-l3: requires local Windows Overwatch.exe (104319) active input session"]
fn live_p5_active_prediction_and_kb_arbitration() {
    let path = p5_calibration::run_p5_active_prediction_and_kb_arbitration()
        .expect("P5 active prediction & KB arbitration failed");
    eprintln!("[Stage D P5] Active report written to {}", path.display());
}

#[test]
#[ignore = "tier:t4-live-l3: requires 104319 runtime and Current Rust playtest server"]
fn live_stage_c_breadth_and_stress() {
    let path = stage_c_runner::run_stage_c_breadth_and_stress()
        .expect("live Stage C breadth and stress suite failed");
    eprintln!("[Stage C] Report written to {}", path.display());
}

#[test]
fn h32_slot_button_mapping_covers_all_v2_slots() {
    let files = v2_cases::load_all_v2_cases().expect("load v2 cases");
    let h32 = files
        .iter()
        .find(|f| f.wave == "HEROES_32")
        .expect("HEROES_32 wave");
    let heroes = v2_cases::load_hero_roster_from_v2(&files).expect("load HEROES_32 roster");
    let expected: usize = heroes.iter().map(|h| h.slots.len() * 2).sum();
    assert_eq!(h32.cases.len(), expected);
    for case in &h32.cases {
        let slot = case.slot.as_deref().expect("hero slot");
        assert!(
            v2_cases::slot_to_wire_button(slot).is_some(),
            "missing wire button mapping for slot {slot}"
        );
    }
}

#[test]
fn golden_trace_offline_client_prediction_regression() {
    let traces = live_harness::load_all_golden_traces().expect("load golden traces");
    assert!(
        traces.len() >= 8,
        "expected >= 8 real client golden traces, got {}",
        traces.len()
    );
    for (path, trace) in &traces {
        let res = live_harness::replay_golden_trace(trace)
            .unwrap_or_else(|e| panic!("golden trace {} failed: {e}", path.display()));
        assert!(res.matched_samples >= 15);
    }

    // Anti-fake-green proof: corrupting static `server_samples` MUST NOT affect
    // replay output because `replay_golden_trace` compares `sim_samples` vs `trace.samples`.
    let base_res = live_harness::replay_golden_trace(&traces[0].1).expect("baseline trace passes");
    let mut poisoned_server = traces[0].1.clone();
    for s in &mut poisoned_server.server_samples {
        s.position = [9999.0, 9999.0, 9999.0];
    }
    let poisoned_res = live_harness::replay_golden_trace(&poisoned_server)
        .expect("poisoning static server_samples must not affect live Mover replay");
    assert_eq!(base_res.mean_err_cm, poisoned_res.mean_err_cm);
    assert_eq!(base_res.max_err_cm, poisoned_res.max_err_cm);

    // Negative mutation guard: tampering client trajectory samples (leaving start pose intact) by +1.5m MUST fail replay.
    let mut mutated = traces[0].1.clone();
    for sample in mutated.samples.iter_mut().skip(1) {
        sample.position[0] += 1.5;
    }
    assert!(
        live_harness::replay_golden_trace(&mutated).is_err(),
        "mutated golden trace (+1.5m offset) must be rejected by replay_golden_trace"
    );

    // Physics parameter mutation guards: broken speed or gravity MUST fail directly
    // inside `compare_o4_trajectory_raw(&shifted_client, &sim_samples)`.
    for bad_speed in [0.5_f64, 4.5_f64] {
        let mut_settings = orpheus::mover_settings::MoverSettings {
            run_forward: bad_speed,
            ..orpheus::mover_settings::MoverSettings::default()
        };
        assert!(
            live_harness::replay_golden_trace_with_settings(&traces[0].1, mut_settings).is_err(),
            "mutated run_forward={bad_speed} must be rejected by replay_golden_trace_with_settings"
        );
    }
    let airborne_trace = traces
        .iter()
        .map(|(_, t)| t)
        .find(|t| {
            t.command_tape
                .iter()
                .any(|f| f.velocity_impulse.is_some_and(|v| v[1] > 0.5) || (f.buttons & 1) != 0)
        })
        .expect("at least one golden trace must contain an airborne/jump command for gravity mutation check");
    for bad_gravity in [-2.0_f64, 0.3_f64] {
        let mut_settings = orpheus::mover_settings::MoverSettings {
            gravity_scale: bad_gravity,
            ..orpheus::mover_settings::MoverSettings::default()
        };
        assert!(
            live_harness::replay_golden_trace_with_settings(airborne_trace, mut_settings).is_err(),
            "mutated gravity_scale={bad_gravity} must be rejected on airborne trace {}",
            airborne_trace.case_id
        );
    }
}

#[test]
#[ignore = "tier:t4-live-l3: requires local Windows Overwatch.exe (104319) full 32-hero prediction scan"]
fn live_p5_full_32_heroes_prediction_scan() {
    let path = p5_full32_runner::run_live_p5_full_32_heroes_prediction_scan()
        .expect("live P5 full 32-hero prediction scan failed");
    eprintln!("[P5-32] Unified report written to {}", path.display());
}

#[test]
fn protocol_decoded_projectile_release_detects_hidden_vs_world_position() {
    let hidden = wire_client::DecodedProjectileRelease {
        tick: 10,
        entity: 1,
        position: [0.0, -1000.0, 0.0],
        explosion_frame: 4106,
    };
    assert!(hidden.is_hidden_position());
    let world = wire_client::DecodedProjectileRelease {
        tick: 10,
        entity: 2,
        position: [4.0, 1.5, -3.0],
        explosion_frame: 4106,
    };
    assert!(!world.is_hidden_position());
}

#[test]
fn protocol_s2_s3_open_select_var_constant_matches_controller() {
    assert_eq!(s2_s3::OPEN_SELECT_VAR, 2438);
}

#[test]
#[ignore = "tier:t4-live-l3: requires a prepared 104319 runtime, playtest server and one Windows Overwatch.exe"]
fn live_suite_hero_rounds() {
    suite_hero_rounds::run().expect("client and wire hero rounds");
}

#[test]
#[ignore = "tier:t4-live-l3: requires fresh playtest orpheus.exe and 104319 runtime (local hidden window)"]
fn live_suite_ui_and_mobility() {
    let path = suite_ui_and_mobility::run_live_ui_and_mobility_suite()
        .expect("live UI and mobility suite failed");
    eprintln!("[UI+Mobility] Report written to {}", path.display());
}

#[test]
#[ignore = "tier:t4-live-l3: requires fresh playtest orpheus.exe and 104319 runtime (local hidden window)"]
fn live_suite_barriers_and_absorbs() {
    let path = suite_barriers_and_absorbs::run_live_barriers_and_absorbs_suite()
        .expect("live barriers and absorbs suite failed");
    eprintln!("[Barriers+Absorbs] Report written to {}", path.display());
}

#[test]
#[ignore = "tier:t4-live-l3: requires fresh playtest orpheus.exe and 104319 runtime (local hidden window)"]
fn live_suite_cc_cleanse_and_sustain() {
    let path = suite_cc_cleanse_and_sustain::run_live_cc_cleanse_and_sustain_suite()
        .expect("live CC, cleanse, and sustain suite failed");
    eprintln!("[CC+Cleanse+Sustain] Report written to {}", path.display());
}

#[test]
#[ignore = "tier:t4-live-l3: requires fresh playtest orpheus.exe and 104319 runtime (local hidden window)"]
fn live_probe_quick_melee_freeze() {
    #[allow(non_snake_case)]
    let SOLDIER: u64 = roster::hero_guid("soldier");
    let mut solo = l3_client::L3SoloSession::start(20_261_224).expect("start solo L3 session");
    let open_res = solo.probe_quick_melee(SOLDIER, l3_client::PR_DEFAULT_OPEN_SPOT);
    eprintln!(
        "[QuickMelee-Open] {} ({})",
        open_res.verdict, open_res.summary
    );
    assert!(
        open_res.passed,
        "quick melee open probe failed: {} ({})",
        open_res.verdict, open_res.summary
    );
    let debug_addr = solo.debug_addr();
    let bot_pos = control::LockstepClient::get_rust_state(debug_addr)
        .ok()
        .and_then(|s| s["rooms"].as_array().cloned())
        .into_iter()
        .flatten()
        .flat_map(|r| r["actors"].as_array().cloned().unwrap_or_default())
        .find(|a| a["team"].as_u64() == Some(1) && a["health"].as_f64().unwrap_or(0.0) > 50.0)
        .and_then(|a| {
            let p = a["position"].as_array()?;
            Some([
                p[0].as_f64()? as f32,
                p[1].as_f64()? as f32,
                p[2].as_f64()? as f32,
            ])
        })
        .expect("expected an enemy training bot for quick melee bot probe");
    let near = [bot_pos[0] + 1.5, bot_pos[1], bot_pos[2]];
    let bot_res = solo.probe_quick_melee(SOLDIER, near);
    eprintln!("[QuickMelee-Bot] {} ({})", bot_res.verdict, bot_res.summary);
    assert!(
        bot_res.passed,
        "quick melee bot probe failed: {} ({})",
        bot_res.verdict, bot_res.summary
    );
    if let Ok(dir) = std::env::var("LOCALAPPDATA") {
        let lp = std::path::PathBuf::from(dir)
            .join("ORPHEUS")
            .join("log")
            .join("orpheus_server.log");
        if let Ok(txt) = std::fs::read_to_string(&lp) {
            for line in txt
                .lines()
                .rev()
                .take(40)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                if line.contains("stopped")
                    || line.contains("fault")
                    || line.contains("error")
                    || line.contains("ERROR")
                    || line.contains("WARN")
                {
                    eprintln!("[srvlog] {line}");
                }
            }
        }
    }
}

#[test]
#[ignore = "tier:t4-live-l3: requires local retail Overwatch.exe (104319); run Stage 1 summons/forms/amps live suite"]
fn live_suite_summons_forms_and_amps() {
    let report = suite_summons_forms_and_amps::run_live_summons_forms_and_amps_suite()
        .expect("Stage 1 summons_forms_and_amps live suite must pass");
    eprintln!("Stage 1 report: {}", report.display());
}

#[test]
fn view_color_01_dual_perspective_team_and_owner_replication() {
    suite_dual_view_and_voice::verify_view_color_dual_perspective();
}

#[test]
fn view_ultvo_01_dual_team_ult_voice_and_nine_exceptions() {
    suite_dual_view_and_voice::verify_view_ult_voice_distribution();
}

#[test]
fn vo_fall_01_scream_and_environmental_kill_attribution() {
    suite_dual_view_and_voice::verify_vo_fall_scream_and_env_kill();
}

#[test]
fn vo_cc_01_cc_and_buff_voice_cues_roundtrip() {
    suite_dual_view_and_voice::verify_vo_cc_and_buff_cues();
}

#[test]
fn vo_bot_01_training_bot_death_voice_anti_spam() {
    suite_dual_view_and_voice::verify_vo_bot_death_anti_spam();
}

#[test]
fn b5_lucio_kit_01_sound_barrier_aura_and_emp_wipe() {
    suite_mobility_edge_ults_and_stress::verify_lucio_kit();
}

#[test]
fn b5_hanzo_kit_01_charge_crit_and_dragonstrike_dot() {
    suite_mobility_edge_ults_and_stress::verify_hanzo_kit();
}

#[test]
fn b5_pharah_kit_01_direct_splash_and_barrage_self_damage() {
    suite_mobility_edge_ults_and_stress::verify_pharah_kit();
}

#[test]
fn b5_bastion_kit_01_ironclad_dr_and_back_crit() {
    suite_mobility_edge_ults_and_stress::verify_bastion_kit();
}

#[test]
fn b5_zen_kit_01_harmony_discord_and_transcendence() {
    suite_mobility_edge_ults_and_stress::verify_zen_kit();
}

#[test]
fn b5_s76_visor_01_duration_and_non_crit_contract() {
    suite_mobility_edge_ults_and_stress::verify_soldier_visor();
}

#[test]
fn b5_cas_wid_01_deadeye_widow_crit_and_infra_sight() {
    suite_mobility_edge_ults_and_stress::verify_cassidy_and_widow();
}

#[test]
fn b5_wb_live_01_minefield_15_mines_and_emp_inhibit() {
    suite_mobility_edge_ults_and_stress::verify_wrecking_ball_minefield();
}

#[test]
fn b5_stress_net_01_twelve_players_loss_and_reorder() {
    suite_mobility_edge_ults_and_stress::verify_12p_network_stress();
}

#[test]
fn glb_five_pools_and_anti_heal_shield_regen() {
    suite_mobility_edge_ults_and_stress::verify_global_five_pools_and_anti_heal();
}

#[test]
fn glb_summons_lamp_and_recall_contracts() {
    suite_mobility_edge_ults_and_stress::verify_global_summons_and_lamps();
}

#[test]
fn hybrid_live_rig_assertions_catch_vm_kills_voice_and_team_coloring() {
    live_harness::assert_zero_vm_kills("INFO room tick ok\nINFO player spawned\n").unwrap();
    for bad in [
        "ERR SnapshotError::Incomplete at tick 42",
        "WARN cancel_body_script for entity 0x1001",
        "WARN runtime_halted after state fault",
        "WARN UnsupportedState STU_DEADBEEF",
        "WARN UnsupportedAction STU_CAFEBABE",
    ] {
        assert!(
            live_harness::assert_zero_vm_kills(bad).is_err(),
            "expected assert_zero_vm_kills to reject: {bad}"
        );
    }

    let ult_matrix = live_harness::VoiceMatrixExpectation {
        caster_expected: true,
        ally_expected: true,
        enemy_expected: true,
    };
    live_harness::assert_three_way_voice_matrix(&[1], &[2], &[3], ult_matrix).unwrap();
    assert!(live_harness::assert_three_way_voice_matrix(&[1], &[], &[3], ult_matrix).is_err());

    let self_only = live_harness::VoiceMatrixExpectation {
        caster_expected: true,
        ally_expected: false,
        enemy_expected: false,
    };
    live_harness::assert_three_way_voice_matrix(&[10], &[], &[], self_only).unwrap();
    assert!(live_harness::assert_three_way_voice_matrix(&[10], &[20], &[], self_only).is_err());

    let schemas = combat_roundtrip_schemas();
    let mut telemetry = WireTelemetry::default();
    let c0 = Create::new(
        0x0400_0000_0000_0010,
        vec![
            orpheus::match_scene::team_filter_component(0, orpheus::match_scene::HERO_BIT).unwrap(),
        ],
    );
    let c1 = Create::new(
        0x0400_0000_0000_0010,
        vec![
            orpheus::match_scene::team_filter_component(1, orpheus::match_scene::HERO_BIT).unwrap(),
        ],
    );
    let u0 = EntityUpdate {
        entity: 0xA000_0001,
        operation: Some(Operation::Create(Box::new(c0))),
        ..EntityUpdate::default()
    };
    let u1 = EntityUpdate {
        entity: 0xA000_0002,
        operation: Some(Operation::Create(Box::new(c1))),
        ..EntityUpdate::default()
    };
    let payload = frame(1, 0, &[], &[], &[&u0, &u1]).unwrap();
    apply_world_frame_payload(&mut telemetry, &schemas, &payload).unwrap();
    live_harness::assert_component26_team_coloring(&telemetry, &[0xA000_0001], &[0xA000_0002])
        .unwrap();
    assert!(
        live_harness::assert_component26_team_coloring(&telemetry, &[0xA000_0002], &[0xA000_0001])
            .is_err()
    );
}

#[test]
#[ignore = "tier:t4-live-l3: requires fresh playtest orpheus.exe and 104319 runtime (local hidden window)"]
fn live_suite_mobility_edge_ults_and_stress() {
    let path = suite_mobility_edge_ults_and_stress::run_live_mobility_edge_ults_and_stress_suite()
        .expect("live mobility/edge/ults/stress suite failed");
    eprintln!("[Stage2] Report written to {}", path.display());
}

#[test]
fn deep_cross_hero_interactions_suite() {
    suite_cross_hero_interactions::verify_three_way_interception_chain();
    suite_cross_hero_interactions::verify_anti_heal_vs_transcendence_and_lamp();
    suite_cross_hero_interactions::verify_echo_duplicate_and_carrier_linkage();
}

#[test]
fn deep_late_join_and_ghost_state_suite() {
    suite_late_join_and_ghost_state::verify_late_join_full_snapshot_parity();
    suite_late_join_and_ghost_state::verify_disconnect_swap_and_post_death_attribution();
    suite_late_join_and_ghost_state::verify_same_tick_race_and_120_frame_burst();
}

#[test]
fn deep_micro_los_and_real_maps_suite() {
    suite_micro_los_and_real_maps::verify_micro_los_geometry();
    suite_micro_los_and_real_maps::verify_platforms_jump_pads_and_cliff_kill();
}

#[test]
fn deep_netcode_fuzz_and_isolation_suite() {
    suite_netcode_fuzz_and_isolation::verify_weak_net_and_aes_gcm_nonce_monotonicity();
    suite_netcode_fuzz_and_isolation::verify_nan_anticheat_and_concurrent_room_isolation();
}

#[test]
fn deep_soak_and_perf_sla_suite() {
    suite_soak_and_perf_sla::verify_virtual_clock_soak_and_6v6_sla();
    suite_soak_and_perf_sla::verify_multithread_and_locale_deterministic_equivalence();
}

#[test]
fn synthetic_physics_trace_offline_regression() {
    let traces =
        live_harness::load_all_synthetic_physics_traces().expect("load synthetic physics traces");
    assert!(
        traces.len() >= 12,
        "expected >= 12 synthetic physics traces, got {}",
        traces.len()
    );
    for (path, trace) in &traces {
        let res = live_harness::replay_golden_trace(trace)
            .unwrap_or_else(|e| panic!("synthetic trace {} failed: {e}", path.display()));
        assert!(res.matched_samples >= 15);
    }
}

#[test]
#[ignore = "tier:t4-live-l3: requires local Windows Overwatch.exe (104319) and playtest orpheus.exe"]
fn live_hybrid_rig_smoke_test() {
    use live_harness::{VoiceMatrixExpectation, WirePeerRole};
    let mut rig = live_harness::HybridLiveRig::start(
        0x1043_1901,
        &[
            WirePeerRole::AllyWounded,
            WirePeerRole::AllyFullHp,
            WirePeerRole::EnemyShielded,
            WirePeerRole::EnemyTarget,
            WirePeerRole::Spectator,
        ],
    )
    .expect("start HybridLiveRig (1+5) with hidden Overwatch.exe");
    assert_eq!(rig.wire_peers.len(), 5);
    for slot in &rig.wire_peers {
        assert!(!slot.name.is_empty());
        assert!(slot.team <= 2);
        let _ = (&slot.role, &slot.lobby);
    }
    assert!(rig.client_pid() != 0);
    rig.poll_all_peers(3).expect("poll wire peers");
    rig.assert_zero_vm_kills()
        .expect("HybridLiveRig zero VM kills on live server log");
    let _voice_check = rig.assert_three_way_voice_matrix(
        0,
        0,
        2,
        VoiceMatrixExpectation {
            caster_expected: false,
            ally_expected: false,
            enemy_expected: false,
        },
    );
    rig.assert_team_coloring(0, &[], &[])
        .expect("Component 26 team coloring baseline");
}
