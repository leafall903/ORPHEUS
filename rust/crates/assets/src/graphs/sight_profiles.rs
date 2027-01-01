//! Static sight masks from the .097 profiles referenced by server trackers.

use super::{BTreeMap, BTreeSet, Install, Json, Result, guid_text, guid_type};
use crate::prop_shapes::{DEFAULT_MASK, default_ray_mask, pack_domino_flags};
use orpheus_stu::{Asset, Value};

const RAY_PROFILE: u16 = 0x097;

pub(super) fn derive_ray_profiles(install: &Install) -> Result<BTreeMap<String, u16>> {
    let stored = install.stored_guids(RAY_PROFILE);
    let mut masks = BTreeMap::new();
    for (guid, profile) in install.stu_all(&stored) {
        if let Some(mask) = static_ray_mask(&profile?).filter(|&m| m != 0) {
            masks.insert(guid_text(guid), mask);
        }
    }
    Ok(masks)
}

fn static_ray_mask(asset: &Asset) -> Option<u16> {
    let root = asset.root().filter(|root| root.class == 0x8EFC_337B)?;
    let field = match root.stored(0x2C54_AEAF) {
        Some(Value::Null) | None => root.stored(0xCBCB_2AB9)?,
        Some(cat) => cat,
    };
    if matches!(field, Value::Null) {
        return Some(DEFAULT_MASK);
    }
    let flags = asset
        .resolve(field)
        .filter(|flags| flags.class == 0x933A_D0A9)?;
    let mask = pack_domino_flags(flags);
    Some(if mask == 0 { DEFAULT_MASK } else { mask })
}

pub(super) fn derive<'a>(
    install: &Install,
    graphs: impl Iterator<Item = &'a Json>,
) -> Result<BTreeMap<String, u16>> {
    let references: BTreeSet<_> = graphs
        .filter_map(|graph| graph["nodes"].as_array())
        .flatten()
        .filter_map(sight_reference)
        .collect();
    let stored: Vec<_> = install
        .stored_guids(RAY_PROFILE)
        .into_iter()
        .filter(|guid| references.contains(guid))
        .collect();
    let mut masks = BTreeMap::new();
    for (guid, profile) in install.stu_all(&stored) {
        if let Some(mask) = static_sight_mask(&profile?) {
            masks.insert(guid_text(guid), mask);
        }
    }
    Ok(masks)
}

fn sight_reference(node: &Json) -> Option<u64> {
    let sight = &node["fields"]["m_3D667CE3"];
    let profile = &sight["m_C1903771"];
    let client_only = &node["client_only"];
    if node["class"] != "STUStatescriptStateTrackTargets"
        || client_only.as_bool() == Some(true)
        || client_only.as_u64().is_some_and(|flag| flag != 0)
        || sight["$"] != "STUConfigVarFilter"
        || profile["$"] != "STU_20DB8AB5"
        || !profile["m_resourceKey"].is_null()
    {
        return None;
    }
    let guid = u64::from_str_radix(profile["m_C1903771"].as_str()?.strip_prefix("0x")?, 16).ok()?;
    (guid_type(guid) == RAY_PROFILE).then_some(guid)
}

fn static_sight_mask(asset: &Asset) -> Option<u16> {
    let root = asset.root().filter(|root| root.class == 0x8EFC_337B)?;
    // The adjacent m_CBCB2AB9 flags feed a different query input.
    match root.get("m_category")? {
        Value::Null => Some(DEFAULT_MASK),
        category => {
            let flags = asset
                .resolve(category)
                .filter(|flags| flags.class == 0x933A_D0A9)?;
            default_ray_mask(flags)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orpheus_stu::Object;
    use serde_json::json;

    fn authored_flags(first_bit: u64) -> Value {
        Value::Object(Object::new(
            0x933A_D0A9,
            vec![(0xED81_9119, Value::UInt(first_bit))],
        ))
    }

    #[test]
    fn static_sight_mask_reads_only_the_static_category() {
        let fixture: Json = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/statescript-profiled-radius-v1.json"
        ))
        .unwrap();
        let expected = fixture["expected"]["static_sight_mask"].as_u64().unwrap() as u16;
        for (static_category, adjacent_flags, mask) in [
            (authored_flags(1), authored_flags(0), Some(expected)),
            (Value::Null, authored_flags(0), Some(expected)),
            (authored_flags(0), authored_flags(1), None),
        ] {
            let asset = Asset {
                instances: vec![Some(Object::new(
                    0x8EFC_337B,
                    vec![
                        (0x2C54_AEAF, static_category),
                        (0xCBCB_2AB9, adjacent_flags),
                    ],
                ))],
            };
            assert_eq!(static_sight_mask(&asset), mask);
        }
    }

    #[test]
    fn static_ray_mask_matches_explicit_category_and_m_cbcb2ab9_fallback() {
        let fixture: Json = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/static-tracker-profile-v1.json"
        ))
        .unwrap();
        let flag_id = |name: &str| match name {
            "m_13F177D2" => 0x13F1_77D2_u32,
            "m_B97596D2" => 0xB975_96D2_u32,
            "m_breakable" => 0x7E48_C526_u32,
            "m_34858FD7" => 0x3485_8FD7_u32,
            other => panic!("unexpected flag {other}"),
        };
        let build_obj = |names: &serde_json::Value| {
            let fields = names
                .as_array()
                .unwrap()
                .iter()
                .map(|n| (flag_id(n.as_str().unwrap()), Value::UInt(1)))
                .collect();
            Value::Object(Object::new(0x933A_D0A9, fields))
        };
        let static_flags = build_obj(&fixture["input"]["static_flags"]);
        let category_flags = build_obj(&fixture["input"]["category_flags"]);
        let explicit = Asset {
            instances: vec![Some(Object::new(
                0x8EFC_337B,
                vec![
                    (0x2C54_AEAF, category_flags),
                    (0xCBCB_2AB9, static_flags.clone()),
                ],
            ))],
        };
        let omitted = Asset {
            instances: vec![Some(Object::new(
                0x8EFC_337B,
                vec![(0x2C54_AEAF, Value::Null), (0xCBCB_2AB9, static_flags)],
            ))],
        };
        assert_eq!(
            static_ray_mask(&explicit),
            Some(fixture["expected"]["explicit_category"].as_u64().unwrap() as u16)
        );
        assert_eq!(
            static_ray_mask(&omitted),
            Some(fixture["expected"]["category_omitted"].as_u64().unwrap() as u16)
        );
    }

    #[test]
    fn sight_reference_requires_a_server_tracker_with_an_authored_profile() {
        let mut node = json!({
            "class": "STUStatescriptStateTrackTargets",
            "client_only": 0,
            "fields": {
                "m_3D667CE3": {
                    "$": "STUConfigVarFilter",
                    "m_C1903771": {"$": "STU_20DB8AB5", "m_C1903771": "0x06900000000000AA"}
                }
            }
        });
        assert_eq!(sight_reference(&node), Some(0x0690_0000_0000_00AA));
        node["client_only"] = json!(1);
        assert_eq!(sight_reference(&node), None);
        node["client_only"] = json!(true);
        assert_eq!(sight_reference(&node), None);
        node["client_only"] = json!(false);
        node["fields"]["m_3D667CE3"]["m_C1903771"]["m_resourceKey"] = json!("local override");
        assert_eq!(sight_reference(&node), None);
    }
}
