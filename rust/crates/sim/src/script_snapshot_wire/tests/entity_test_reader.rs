//! Independent reader for the entity inputs in captured observer script frames.
//! State payloads follow this section and are intentionally outside this probe.

use crate::bits::BitReader;
use crate::script_wire::{Value, Variables};

fn value(reader: &mut BitReader<'_>, depth: usize) -> Value {
    assert!(
        depth < 64,
        "nested script value exceeded the test reader limit"
    );
    match reader.bits(4).unwrap() {
        0 => Value::Bool(reader.bit().unwrap()),
        1 => Value::Integer(reader.bits(4).unwrap() as i64),
        2 => Value::Integer(reader.signed(8).unwrap()),
        3 => Value::Integer(reader.signed(16).unwrap()),
        4 => Value::Integer(reader.signed(32).unwrap()),
        5 => Value::Float(reader.bits(4).unwrap() as f64),
        6 => Value::Float(reader.signed(8).unwrap() as f64),
        8 => Value::Float(f64::from(reader.f32().unwrap())),
        9 => {
            let guid = if reader.bit().unwrap() {
                let kind = reader.bits(16).unwrap();
                (kind << 48)
                    | if kind == 0 {
                        0
                    } else {
                        u64::from(reader.w_var().unwrap())
                    }
            } else {
                let mask = reader.bits(8).unwrap();
                let mut guid = 0;
                for part in 0..8 {
                    if mask & (1 << part) != 0 {
                        guid |= reader.bits(8).unwrap() << (part * 8);
                    }
                }
                guid
            };
            Value::Asset(guid)
        }
        12 => {
            let present = [
                reader.bit().unwrap(),
                reader.bit().unwrap(),
                reader.bit().unwrap(),
            ];
            Value::Vector(present.map(|yes| {
                if yes {
                    f64::from(reader.f32().unwrap())
                } else {
                    0.0
                }
            }))
        }
        13 => Value::Entity(if reader.bit().unwrap() {
            reader.bits(32).unwrap() as u32
        } else {
            0
        }),
        14 => Value::Handle {
            kind: reader.bits(3).unwrap() as u8,
            instance: reader.w_var().unwrap(),
            state: reader.w_u16().unwrap(),
            extra: reader.w_u16().unwrap(),
        },
        15 => match reader.bits(3).unwrap() {
            2 => {
                let mut bytes = Vec::new();
                loop {
                    let byte = reader.bits(8).unwrap() as u8;
                    if byte == 0 {
                        break;
                    }
                    bytes.push(byte);
                }
                Value::String(String::from_utf8(bytes).unwrap())
            }
            3 => Value::Null,
            6 => {
                let count = usize::from(reader.w_u16().unwrap());
                let indexed = reader.bit().unwrap();
                if count != 0 {
                    assert!(!reader.bit().unwrap(), "shared value tags not emitted");
                }
                if indexed {
                    let mut pairs = Vec::with_capacity(count);
                    for index in 0..count {
                        if index != 0 {
                            assert!(reader.bit().unwrap());
                        }
                        let key = Value::Integer(reader.bits(16).unwrap() as i64);
                        pairs.push((key, value(reader, depth + 1)));
                    }
                    Value::Map(pairs)
                } else {
                    Value::Array((0..count).map(|_| value(reader, depth + 1)).collect())
                }
            }
            7 => {
                let count = usize::from(reader.w_u16().unwrap());
                assert!(!reader.bit().unwrap());
                if count != 0 {
                    assert!(!reader.bit().unwrap());
                }
                Value::Map(
                    (0..count)
                        .map(|_| (value(reader, depth + 1), value(reader, depth + 1)))
                        .collect(),
                )
            }
            tag => panic!("unsupported extended script value {tag}"),
        },
        tag => panic!("unsupported script value {tag}"),
    }
}

pub(crate) fn remote_entity_variables(mut reader: BitReader<'_>, baseline: bool) -> Variables {
    assert!(!reader.bit().unwrap(), "expected an observer frame");
    assert!(!reader.bit().unwrap(), "expected an observer frame");
    loop {
        if reader.w_u16().unwrap() == 0 {
            break;
        }
        let descriptor = if baseline {
            true
        } else if reader.bit().unwrap() {
            false // Removed instance.
        } else {
            reader.bit().unwrap()
        };
        if descriptor {
            reader.advance(16).unwrap(); // Graph index.
            assert_eq!(reader.bits(2).unwrap(), 0);
            if reader.bit().unwrap() {
                reader.w_var().unwrap(); // Parent instance and state.
                reader.w_var().unwrap();
            }
            assert!(!reader.bit().unwrap(), "descriptor references not emitted");
        }
    }
    let mut variables = Variables::new();
    if reader.bit().unwrap() {
        loop {
            let id = reader.w_var().unwrap();
            if id == 0 {
                break;
            }
            variables.insert(id, value(&mut reader, 0));
            assert!(
                !reader.bit().unwrap(),
                "observer values must be resolved, without private bindings"
            );
        }
    }
    variables
}

// Owner globals precede state payloads, so this reader never needs a state codec.
#[derive(Clone, Debug, Default)]
pub(crate) struct OwnerEntityInputs {
    graphs: std::collections::BTreeMap<u16, u32>,
    pub(crate) values: crate::script_wire::Variables,
    pub(crate) bindings: crate::script_wire::Bindings,
    pub(crate) last: u32,
    pub(crate) command_frame: Option<u32>,
}
impl OwnerEntityInputs {
    pub(crate) fn apply(
        &mut self,
        mut reader: crate::bits::BitReader<'_>,
        first: u32,
        span: u32,
        mut state_width: impl FnMut(u32) -> Option<u8>,
    ) {
        let last = first.checked_add(span).unwrap();
        if last <= self.last {
            return;
        }
        assert!(
            first <= self.last.saturating_add(1),
            "owner input chunk skipped its baseline"
        );
        let baseline = first == 0;
        assert!(!reader.bit().unwrap());
        let owner = reader.bit().unwrap();
        let end = if owner {
            assert!(!baseline);
            reader.bit().unwrap(); // Initial/correction flag.
            let frame = reader.w_var().unwrap();
            assert_ne!(frame, 0);
            self.command_frame = Some(frame);
            let width = reader.w_var().unwrap() as usize;
            assert!(width <= reader.left());
            Some(reader.position() + width)
        } else {
            None
        };
        if baseline {
            assert!(self.graphs.is_empty());
        }
        let mut id = 0u16;
        loop {
            let step = reader.w_u16().unwrap();
            if step == 0 {
                break;
            }
            id = id.checked_add(step).unwrap();
            let descriptor = if baseline {
                true
            } else if reader.bit().unwrap() {
                self.graphs.remove(&id);
                false
            } else {
                reader.bit().unwrap()
            };
            if descriptor {
                let graph = reader.bits(16).unwrap() as u32;
                assert_eq!(reader.bits(2).unwrap(), 0);
                if reader.bit().unwrap() {
                    reader.w_var().unwrap();
                    reader.w_var().unwrap();
                }
                assert!(!reader.bit().unwrap());
                assert!(state_width(graph).is_some());
                if let Some(previous) = self.graphs.insert(id, graph) {
                    assert_eq!(previous, graph);
                }
            }
        }
        if reader.bit().unwrap() {
            loop {
                let variable = reader.w_var().unwrap();
                if variable == 0 {
                    break;
                }
                let received = value(&mut reader, 0);
                let count = if !reader.bit().unwrap() {
                    0
                } else if !reader.bit().unwrap() {
                    1
                } else if !reader.bit().unwrap() {
                    2
                } else {
                    reader.w_u16().unwrap() as usize
                };
                let mut links = Vec::with_capacity(count);
                for _ in 0..count {
                    assert!(!reader.bit().unwrap(), "unsupported native binding path");
                    let source = if reader.bit().unwrap() {
                        assert!(!reader.bit().unwrap());
                        reader.w_u16().unwrap()
                    } else {
                        panic!("ENTITY binding cannot use instance zero")
                    };
                    let state_bits = state_width(self.graphs[&source]).unwrap();
                    let state = reader.bits(usize::from(state_bits)).unwrap() as u16;
                    let slot = if reader.bit().unwrap() {
                        u8::try_from(reader.w_var().unwrap()).unwrap()
                    } else {
                        0
                    };
                    let (priority, above) = if reader.bit().unwrap() {
                        assert!(reader.bit().unwrap());
                        let negative = reader.bit().unwrap();
                        let magnitude = i16::try_from(reader.w_var().unwrap()).unwrap();
                        let priority =
                            i8::try_from(if negative { -magnitude } else { magnitude }).unwrap();
                        (priority, reader.bit().unwrap())
                    } else {
                        (0, true)
                    };
                    assert!(
                        !reader.bit().unwrap(),
                        "unsupported per-frame native binding resolution"
                    );
                    links.push(crate::script_wire::Binding {
                        instance: source,
                        state,
                        state_bits,
                        slot,
                        priority,
                        above,
                    });
                }
                self.values.insert(variable, received);
                if links.is_empty() {
                    self.bindings.remove(&variable);
                } else {
                    self.bindings.insert(variable, links);
                }
            }
        }
        assert!(end.is_none_or(|end| reader.position() <= end));
        self.last = last;
    }
}

#[test]
fn owner_entity_reader_keeps_and_releases_native_priority_bindings() {
    use crate::{
        bits::BitWriter,
        script_wire::{self, Binding, Bindings, ValueEncoding},
    };
    let a = Binding {
        instance: 1,
        state: 3,
        state_bits: 5,
        slot: 0,
        priority: 8,
        above: false,
    };
    let b = Binding {
        instance: 1,
        state: 4,
        state_bits: 5,
        slot: 2,
        priority: -7,
        above: true,
    };
    let baseline_values = Variables::from([(33, Value::Bool(true)), (7605, Value::Integer(7))]);
    let baseline_bindings = Bindings::from([(33, vec![a, b])]);
    let mut baseline = BitWriter::new();
    baseline.bits(0, 2).unwrap();
    baseline.w_u16(1);
    script_wire::write_descriptor(&mut baseline, 0x4321, None).unwrap();
    baseline.w_u16(0);
    script_wire::bound_variable_list(
        &mut baseline,
        &baseline_values,
        ValueEncoding::Compact,
        0,
        &baseline_bindings,
    )
    .unwrap();
    baseline.bits(0b10101, 5).unwrap();
    let width = |graph| {
        assert_eq!(graph, 0x4321);
        Some(5)
    };
    let mut reader = OwnerEntityInputs::default();
    reader.apply(
        BitReader::with_range(baseline.as_bytes(), 0, baseline.bit_len()).unwrap(),
        0,
        1,
        width,
    );
    assert_eq!(reader.values, baseline_values);
    assert_eq!(reader.bindings, baseline_bindings);
    let update_values = Variables::from([(33, Value::Bool(false)), (7605, Value::Float(1.5))]);
    let update_bindings = Bindings::from([(7605, vec![b, a, b])]);
    let mut body = BitWriter::new();
    body.w_u16(0);
    script_wire::bound_variable_list(
        &mut body,
        &update_values,
        ValueEncoding::Compact,
        0,
        &update_bindings,
    )
    .unwrap();
    body.bits(0b111001, 6).unwrap();
    let mut owner = BitWriter::new();
    owner.bits(2, 2).unwrap();
    owner.bit(false);
    owner.w_var(97);
    owner.w_var(body.bit_len() as u32);
    owner.append(&body);
    reader.apply(
        BitReader::with_range(owner.as_bytes(), 0, owner.bit_len()).unwrap(),
        2,
        1,
        width,
    );
    assert_eq!(reader.command_frame, Some(97));
    assert_eq!(reader.values, update_values);
    assert_eq!(reader.bindings, update_bindings);
    assert_eq!(reader.last, 3);
    reader.apply(
        BitReader::with_range(baseline.as_bytes(), 0, baseline.bit_len()).unwrap(),
        0,
        1,
        width,
    );
    assert_eq!(
        reader.values, update_values,
        "replayed baseline cannot resurrect a released lock"
    );
}

#[test]
fn kill_feed_admission_contract() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/kill-feed-admission-v1.json"
    )))
    .unwrap();
    let input = &fixture["input"];
    let pulsers = input["pulsers"].as_array().unwrap();
    let first_count = input["first_count"].as_u64().unwrap() as u8;
    let next_count = input["next_count"].as_u64().unwrap() as u8;
    assert_eq!(pulsers.len(), 2);

    // First pulse at 463ms (fresh within 500ms at 463ms, stale at 964ms)
    let p1 = crate::script_snapshot_wire::client_pulse_payload(
        first_count,
        Some(pulsers[0][0].as_u64().unwrap()),
        pulsers[0][0].as_u64().unwrap(),
    );
    assert_eq!(
        p1.get("count"),
        Some(&Value::Integer(i64::from(first_count)))
    );
    assert_eq!(p1.get("fresh"), Some(&Value::Bool(true)));

    let p2_stale = crate::script_snapshot_wire::client_pulse_payload(
        next_count,
        Some(pulsers[0][0].as_u64().unwrap()),
        pulsers[1][0].as_u64().unwrap(),
    );
    assert_eq!(
        p2_stale.get("count"),
        Some(&Value::Integer(i64::from(next_count)))
    );
    assert_eq!(p2_stale.get("fresh"), Some(&Value::Bool(false)));

    let p2_fresh = crate::script_snapshot_wire::client_pulse_payload(
        next_count,
        Some(pulsers[1][0].as_u64().unwrap()),
        pulsers[1][0].as_u64().unwrap(),
    );
    assert_eq!(p2_fresh.get("fresh"), Some(&Value::Bool(true)));
}

#[test]
fn stage_4e_contract_catalog_fixtures_are_valid_json() {
    let fixtures: &[(&str, &str)] = &[
        (
            "authored-created-entity-closure-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/authored-created-entity-closure-v1.json"
            ),
        ),
        (
            "hero-death-ally-selection-v1.json",
            include_str!("../../../../../../fixtures/behavior/hero-death-ally-selection-v1.json"),
        ),
        (
            "pet-placement-pose-v1.json",
            include_str!("../../../../../../fixtures/behavior/pet-placement-pose-v1.json"),
        ),
        (
            "placement-probe-confirmation-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/placement-probe-confirmation-v1.json"
            ),
        ),
        (
            "possessed-hero-form-v1.json",
            include_str!("../../../../../../fixtures/behavior/possessed-hero-form-v1.json"),
        ),
        (
            "practice-ultimate-station-v1.json",
            include_str!("../../../../../../fixtures/behavior/practice-ultimate-station-v1.json"),
        ),
        (
            "projectile-authored-predicted-release-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/projectile-authored-predicted-release-v1.json"
            ),
        ),
        (
            "projectile-native-motion-v1.json",
            include_str!("../../../../../../fixtures/behavior/projectile-native-motion-v1.json"),
        ),
        (
            "recipient-control-caster-v1.json",
            include_str!("../../../../../../fixtures/behavior/recipient-control-caster-v1.json"),
        ),
        (
            "repeated-ultimate-cast-presentation-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/repeated-ultimate-cast-presentation-v1.json"
            ),
        ),
        (
            "summon-cast-voice-v1.json",
            include_str!("../../../../../../fixtures/behavior/summon-cast-voice-v1.json"),
        ),
        (
            "support-healing-coverage-v1.json",
            include_str!("../../../../../../fixtures/behavior/support-healing-coverage-v1.json"),
        ),
        (
            "support-marker-peer-consumer-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/support-marker-peer-consumer-v1.json"
            ),
        ),
        (
            "support-target-marker-coverage-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/support-target-marker-coverage-v1.json"
            ),
        ),
        (
            "targeted-orb-presentation-v1.json",
            include_str!("../../../../../../fixtures/behavior/targeted-orb-presentation-v1.json"),
        ),
        (
            "targeted-orb-retarget-v1.json",
            include_str!("../../../../../../fixtures/behavior/targeted-orb-retarget-v1.json"),
        ),
        (
            "team-reveal-v1.json",
            include_str!("../../../../../../fixtures/behavior/team-reveal-v1.json"),
        ),
        (
            "baptiste-authored-health-floor-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/baptiste-authored-health-floor-v1.json"
            ),
        ),
        (
            "baptiste-matrix-production-v1.json",
            include_str!("../../../../../../fixtures/behavior/baptiste-matrix-production-v1.json"),
        ),
        (
            "charge-and-controlled-projectiles-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/charge-and-controlled-projectiles-v1.json"
            ),
        ),
        (
            "dva-self-destruct-v1.json",
            include_str!("../../../../../../fixtures/behavior/dva-self-destruct-v1.json"),
        ),
        (
            "hero-field-effects-v1.json",
            include_str!("../../../../../../fixtures/behavior/hero-field-effects-v1.json"),
        ),
        (
            "hero-live-regressions-2ba-v1.json",
            include_str!("../../../../../../fixtures/behavior/hero-live-regressions-2ba-v1.json"),
        ),
        (
            "hero-live-regressions-33c-v1.json",
            include_str!("../../../../../../fixtures/behavior/hero-live-regressions-33c-v1.json"),
        ),
        (
            "matrix-native-death-feed-v1.json",
            include_str!("../../../../../../fixtures/behavior/matrix-native-death-feed-v1.json"),
        ),
        (
            "orisa-native-actor-presentation-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/orisa-native-actor-presentation-v1.json"
            ),
        ),
        (
            "orisa-supercharger-aura-v1.json",
            include_str!("../../../../../../fixtures/behavior/orisa-supercharger-aura-v1.json"),
        ),
        (
            "practice-ice-and-arrows-v1.json",
            include_str!("../../../../../../fixtures/behavior/practice-ice-and-arrows-v1.json"),
        ),
        (
            "reinhardt-cast-recovery-v1.json",
            include_str!("../../../../../../fixtures/behavior/reinhardt-cast-recovery-v1.json"),
        ),
        (
            "reinhardt-contact-recast-v1.json",
            include_str!("../../../../../../fixtures/behavior/reinhardt-contact-recast-v1.json"),
        ),
        (
            "reinhardt-hammer-chain-v1.json",
            include_str!("../../../../../../fixtures/behavior/reinhardt-hammer-chain-v1.json"),
        ),
        (
            "reinhardt-locomotion-coherence-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/reinhardt-locomotion-coherence-v1.json"
            ),
        ),
        (
            "reinhardt-native-visual-context-v1.json",
            include_str!(
                "../../../../../../fixtures/behavior/reinhardt-native-visual-context-v1.json"
            ),
        ),
        (
            "reinhardt-practice-owner-v1.json",
            include_str!("../../../../../../fixtures/behavior/reinhardt-practice-owner-v1.json"),
        ),
        (
            "chain-hook-recipient-pull-v1.json",
            include_str!("../../../../../../fixtures/behavior/chain-hook-recipient-pull-v1.json"),
        ),
        (
            "genji-authored-cooldown-v1.json",
            include_str!("../../../../../../fixtures/behavior/genji-authored-cooldown-v1.json"),
        ),
        (
            "genji-authored-deflect-v1.json",
            include_str!("../../../../../../fixtures/behavior/genji-authored-deflect-v1.json"),
        ),
        (
            "genji-climb-worker-v1.json",
            include_str!("../../../../../../fixtures/behavior/genji-climb-worker-v1.json"),
        ),
        (
            "hook-blocked-recovery-v1.json",
            include_str!("../../../../../../fixtures/behavior/hook-blocked-recovery-v1.json"),
        ),
        (
            "hook-natural-worker-v1.json",
            include_str!("../../../../../../fixtures/behavior/hook-natural-worker-v1.json"),
        ),
        (
            "hook-repeated-secondary-v1.json",
            include_str!("../../../../../../fixtures/behavior/hook-repeated-secondary-v1.json"),
        ),
        (
            "hook-side-placement-v1.json",
            include_str!("../../../../../../fixtures/behavior/hook-side-placement-v1.json"),
        ),
        (
            "lucio-movement-v1.json",
            include_str!("../../../../../../fixtures/behavior/lucio-movement-v1.json"),
        ),
        (
            "rip-tire-control-cycle-v1.json",
            include_str!("../../../../../../fixtures/behavior/rip-tire-control-cycle-v1.json"),
        ),
        (
            "rip-tire-native-camera-v1.json",
            include_str!("../../../../../../fixtures/behavior/rip-tire-native-camera-v1.json"),
        ),
        (
            "winston-jump-cycle-v1.json",
            include_str!("../../../../../../fixtures/behavior/winston-jump-cycle-v1.json"),
        ),
        (
            "winston-primal-knockback-v1.json",
            include_str!("../../../../../../fixtures/behavior/winston-primal-knockback-v1.json"),
        ),
        (
            "blizzard-cold-native-v1.json",
            include_str!("../../../../../../fixtures/behavior/blizzard-cold-native-v1.json"),
        ),
        (
            "meteor-obstacle-recovery-v1.json",
            include_str!("../../../../../../fixtures/behavior/meteor-obstacle-recovery-v1.json"),
        ),
        (
            "sigma-flux-cycle-v1.json",
            include_str!("../../../../../../fixtures/behavior/sigma-flux-cycle-v1.json"),
        ),
        (
            "zarya-particle-cannon-v1.json",
            include_str!("../../../../../../fixtures/behavior/zarya-particle-cannon-v1.json"),
        ),
    ];
    for &(name, raw) in fixtures {
        let doc: serde_json::Value =
            serde_json::from_str(raw).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert!(doc.is_object(), "{name} must decode to a JSON object");
    }
}
