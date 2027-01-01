//! Dynamic ray receiver bindings from entity definitions and .098 records.

use super::{
    BTreeMap, BTreeSet, ENTITY, Install, Result, asset_error, guid_name, guid_text, guid_type,
};
use orpheus_stu::{Asset, Object, Value};
use serde::Serialize;

const RECEIVER: u16 = 0x098;
const PROFILE: u16 = 0x097;
const RECEIVER_COMPONENT: u32 = 0x5ECE_FF67;
const RECEIVER_CLASS: u32 = 0x39B5_90A9;
const OVERRIDE_CLASS: u32 = 0x82E6_31CB;
const RESULT_CLASS: u32 = 0x0051_316E;

#[derive(Serialize)]
pub(super) struct Catalog {
    bindings: BTreeMap<String, String>,
    receivers: BTreeMap<String, Receiver>,
}

#[derive(Serialize)]
struct Receiver {
    default: [u32; 2],
    overrides: BTreeMap<String, [u32; 2]>,
}

pub(super) fn derive(install: &Install) -> Result<Catalog> {
    let mut bindings = BTreeMap::new();
    let mut referenced = BTreeSet::new();
    for (definition, asset) in install.stu_all(&install.stored_guids(ENTITY)) {
        // As with the mover catalog, some unrelated definitions cannot be decoded.
        let Ok(asset) = asset else {
            continue;
        };
        if let Some(receiver) = receiver_binding(&asset)? {
            bindings.insert(guid_text(definition), guid_text(receiver));
            referenced.insert(receiver);
        }
    }

    let mut receivers = BTreeMap::new();
    for (guid, asset) in install.stu_all(&referenced.into_iter().collect::<Vec<_>>()) {
        let receiver = read_receiver(&asset?)
            .map_err(|error| asset_error(format!("{}: {error}", guid_name(guid))))?;
        receivers.insert(guid_text(guid), receiver);
    }
    Ok(Catalog {
        bindings,
        receivers,
    })
}

fn receiver_binding(asset: &Asset) -> Result<Option<u64>> {
    let Some(Value::Map(components)) = asset.root().and_then(|root| root.get("m_componentMap"))
    else {
        return Ok(None);
    };
    let mut bindings = components
        .iter()
        .filter_map(|(_, index)| asset.instances.get((*index)?)?.as_ref())
        .filter(|component| component.is_a(RECEIVER_COMPONENT))
        .map(|component| component.guid("m_raycastReceiver"))
        .filter(|&guid| guid != 0);
    let Some(receiver) = bindings.next() else {
        return Ok(None);
    };
    if guid_type(receiver) != RECEIVER || bindings.any(|other| other != receiver) {
        return Err(asset_error(
            "invalid or ambiguous entity ray receiver binding",
        ));
    }
    Ok(Some(receiver))
}

fn read_receiver(asset: &Asset) -> Result<Receiver> {
    let root = asset
        .root()
        .filter(|root| root.is_a(RECEIVER_CLASS))
        .ok_or_else(|| asset_error("invalid ray receiver root"))?;
    let default = [
        flags(asset, root, "m_DC35ABD3")?,
        flags(asset, root, "m_DE3392C3")?,
    ];
    let mut overrides = BTreeMap::new();
    if let Some(Value::Array(rows)) = root.get("m_6228373E") {
        for row in rows {
            let row = asset
                .resolve(row)
                .filter(|row| row.is_a(OVERRIDE_CLASS))
                .ok_or_else(|| asset_error("invalid ray receiver override"))?;
            let Some(Value::Array(profiles)) = row.get("m_354CDA7A") else {
                continue;
            };
            let result = [
                flags(asset, row, "m_8EB25F67")?,
                flags(asset, row, "m_C258455A")?,
            ];
            for profile in profiles {
                let Value::Guid(profile) = profile else {
                    return Err(asset_error("invalid ray receiver profile reference"));
                };
                if *profile == 0 {
                    continue;
                }
                if guid_type(*profile) != PROFILE {
                    return Err(asset_error("invalid ray receiver profile type"));
                }
                if overrides
                    .insert(guid_text(*profile), result)
                    .is_some_and(|old| old != result)
                {
                    return Err(asset_error("conflicting ray receiver profile results"));
                }
            }
        }
    }
    Ok(Receiver { default, overrides })
}

fn flags(asset: &Asset, row: &Object, field: &str) -> Result<u32> {
    match row.get(field) {
        None | Some(Value::Null) => Ok(0),
        Some(value) => {
            let result = asset
                .resolve(value)
                .filter(|result| result.is_a(RESULT_CLASS))
                .ok_or_else(|| asset_error("invalid ray receiver result"))?;
            u32::try_from(result.u64("m_flags").unwrap_or(0))
                .map_err(|_| asset_error("ray receiver result flags exceed 32 bits"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    #[test]
    fn authored_receivers_keep_an_empty_override_and_both_result_fields() {
        let fixture: Json = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/statescript-ray-receiver-v1.json"
        ))
        .unwrap();
        let expected = &fixture["input"]["catalog"];
        let profile = |key| {
            u64::from_str_radix(
                expected["profiles"][key]
                    .as_str()
                    .unwrap()
                    .trim_start_matches("0x"),
                16,
            )
            .unwrap()
        };
        let binding = expected["table"]["bindings"]
            .as_object()
            .unwrap()
            .values()
            .next()
            .unwrap();
        let receiver =
            u64::from_str_radix(binding.as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
        let definition = Asset {
            instances: vec![
                Some(Object::new(
                    0x73BB_2F3A,
                    vec![(0x8AF8_F4F5, Value::Map(vec![(0, Some(1))]))],
                )),
                Some(Object::new(
                    RECEIVER_COMPONENT,
                    vec![(0x6ADA_2BDF, Value::Guid(receiver))],
                )),
            ],
        };
        assert_eq!(receiver_binding(&definition).unwrap(), Some(receiver));
        let result = |bits| {
            Value::Object(Object::new(
                RESULT_CLASS,
                vec![(0x7EEF_B57A, Value::UInt(bits))],
            ))
        };
        let rule = |guid, same_team, external| {
            Value::Object(Object::new(
                OVERRIDE_CLASS,
                vec![
                    (0x354C_DA7A, Value::Array(vec![Value::Guid(guid)])),
                    (0x8EB2_5F67, same_team),
                    (0xC258_455A, external),
                ],
            ))
        };
        let asset = Asset {
            instances: vec![Some(Object::new(
                RECEIVER_CLASS,
                vec![
                    (0xDC35_ABD3, result(3)),
                    (0xDE33_92C3, result(13)),
                    (
                        0x6228_373E,
                        Value::Array(vec![
                            rule(profile("empty"), Value::Null, Value::Null),
                            rule(profile("external"), Value::Null, result(1)),
                        ]),
                    ),
                ],
            ))],
        };
        assert_eq!(
            json!(read_receiver(&asset).unwrap()),
            expected["table"]["receivers"][binding.as_str().unwrap()]
        );
    }
}
