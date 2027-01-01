use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, BufReader},
    path::Path,
};

use super::{GameMap, JunkensteinGate, SpawnAnchor, SpawnAnchors, invalid};
use crate::script_graph::GraphStore;
use orpheus_core::parse_guid;

pub(super) fn read_junkenstein_map(
    path: &Path,
    map: &GameMap,
    graphs: &GraphStore,
) -> io::Result<(JunkensteinGate, SpawnAnchors)> {
    let data: serde_json::Value =
        serde_json::from_reader(BufReader::new(File::open(path)?)).map_err(invalid)?;
    let guid = |value: &serde_json::Value| value.as_str().and_then(parse_guid);
    if data["version"].as_u64() != Some(1) || guid(&data["map"]) != Some(map.map_guid) {
        return Err(invalid(
            "Junkenstein placement data identifies a different map or format",
        ));
    }
    let first = map
        .first_entity
        .ok_or_else(|| invalid("Junkenstein map has no valid first ENTITY index"))?;
    let entities = data["entities"]
        .as_array()
        .ok_or_else(|| invalid("Junkenstein placement data has no entities array"))?;
    let mut matching_gates = Vec::new();
    for (record_idx, entry) in entities.iter().enumerate() {
        if entry["record_metadata"]
            .as_str()
            .filter(|hex| hex.len() == 88)
            .and_then(|hex| hex.get(72..76))
            != Some("0000")
        {
            continue;
        }
        let Some(definition) = entry["definition"].as_str() else {
            continue;
        };
        let Some(components) = data["definitions"][definition]["components"]["entries"].as_array()
        else {
            continue;
        };
        let has_gate_tag = components.iter().any(|row| {
            let value = &row["value"];
            value["$"] == "STUTargetTagComponent"
                && value["m_targetTags"].as_array().is_some_and(|tags| {
                    tags.iter()
                        .any(|tag| guid(tag) == Some(JunkensteinGate::TAG))
                })
        });
        if has_gate_tag {
            matching_gates.push((record_idx as u32, entry, components));
        }
    }
    if matching_gates.len() != 1 {
        return Err(invalid(
            "Junkenstein placement data must contain a unique tagged gate record",
        ));
    }
    let (record, entry, components) = matching_gates[0];
    let gate_placeable = first
        .checked_add(record)
        .ok_or_else(|| invalid("Junkenstein gate entity index overflow"))?;
    if entry["index"].as_u64() != Some(u64::from(record)) {
        return Err(invalid(
            "Junkenstein gate record index does not match its array position",
        ));
    }
    let tags = components.iter().filter_map(|row| {
        let value = &row["value"];
        (value["$"] == "STUTargetTagComponent").then_some(&value["m_targetTags"])
    });
    let placed = entry["components"]
        .as_array()
        .ok_or_else(|| invalid("Junkenstein gate has no placed components"))?;
    let placed_tags = placed.iter().filter_map(|row| {
        (row["class"] == "STUTargetTagInstanceData").then_some(&row["fields"]["m_targetTags"])
    });
    let tags: Vec<_> = tags.collect();
    let placed_tags: Vec<_> = placed_tags.collect();
    if tags.len() != 1
        || placed_tags.len() > 1
        || placed_tags
            .iter()
            .any(|tags| !tags.is_null() && !tags.as_array().is_some_and(Vec::is_empty))
        || !tags[0].as_array().is_some_and(|tags| {
            tags.iter()
                .any(|tag| guid(tag) == Some(JunkensteinGate::TAG))
        })
    {
        return Err(invalid(
            "Junkenstein gate is missing its unique definition tag",
        ));
    }
    let script = placed
        .iter()
        .find(|row| row["class"] == "STUStatescriptComponentInstanceData")
        .and_then(|row| {
            guid(&row["fields"][crate::schema::fields::SPAWN_ANCHOR_TAG][0]["m_graph"])
        });
    let Some(graph) = script
        .filter(|raw| raw >> 48 == 0x0580)
        .and_then(|raw| u32::try_from(raw & 0xffff_ffff).ok())
        .filter(|&graph| graphs.graph(graph).is_some())
    else {
        return Err(invalid(
            "Junkenstein gate is missing its authored StateScript graph",
        ));
    };
    let position: [f32; 3] = serde_json::from_value(entry["position"].clone()).map_err(invalid)?;
    if position.iter().any(|coordinate| !coordinate.is_finite()) {
        return Err(invalid("Junkenstein gate has an invalid position"));
    }
    let gate = JunkensteinGate {
        entity: 0x8000_0000 | gate_placeable,
        position: position.map(f64::from),
        graph,
    };
    let mut gate_map = map.clone();
    if !gate_map.placeables.contains(&gate_placeable) {
        gate_map.placeables.push(gate_placeable);
        gate_map.placeables.sort_unstable();
    }
    let anchors = read_spawn_anchors(&data, &gate_map)?;
    if anchors.targets(JunkensteinGate::TAG) != Some(&[gate.entity]) {
        return Err(invalid(
            "Junkenstein gate tag does not uniquely resolve to its placement",
        ));
    }
    Ok((gate, anchors))
}

fn read_spawn_anchors(data: &serde_json::Value, map: &GameMap) -> io::Result<SpawnAnchors> {
    let mut anchors = SpawnAnchors::default();
    let first = map.first_entity.expect("validated first entity");
    for &flat in &map.placeables {
        let Some(index) = flat.checked_sub(first) else {
            continue;
        };
        let placement = &data["entities"][index as usize];
        let Some(definition) = placement["definition"].as_str() else {
            continue;
        };
        let defaults = data["definitions"][definition]["components"]["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| &row["value"])
            .filter(|row| row["$"] == "STUTargetTagComponent")
            .collect::<Vec<_>>();
        let overrides = placement["components"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| row["class"] == "STUTargetTagInstanceData")
            .map(|row| &row["fields"])
            .collect::<Vec<_>>();
        let valid_components = defaults.len() == 1 && overrides.len() <= 1;
        let tags = |rows: Vec<&serde_json::Value>| -> BTreeSet<u64> {
            rows.into_iter()
                .flat_map(|row| row["m_targetTags"].as_array().into_iter().flatten())
                .filter_map(|value| value.as_str().and_then(parse_guid))
                .collect()
        };
        let defaults = tags(defaults);
        let overrides = tags(overrides);
        if defaults.is_empty() && overrides.is_empty() {
            continue;
        }
        let entity = 0x8000_0000 | flat;
        let valid_tags = valid_components && (defaults.is_empty() || overrides.is_empty());
        for &tag in defaults.union(&overrides) {
            let targets = anchors
                .tagged
                .entry(tag)
                .or_insert_with(|| Some(Vec::new()));
            if !valid_tags {
                *targets = None;
            } else if let Some(targets) = targets {
                targets.push(entity);
            }
        }
        let position: [f32; 3] =
            serde_json::from_value(placement["position"].clone()).map_err(invalid)?;
        let rotation: [f32; 4] =
            serde_json::from_value(placement["rotation"].clone()).map_err(invalid)?;
        let [x, y, z, w] = rotation.map(f64::from);
        let forward = [
            2.0 * (x * z + w * y),
            2.0 * (y * z - w * x),
            1.0 - 2.0 * (x * x + y * y),
        ]
        .map(|value| f64::from(value as f32));
        if placement["index"].as_u64() != Some(u64::from(index))
            || placement["record_metadata"]
                .as_str()
                .filter(|hex| hex.len() == 88)
                .and_then(|hex| hex.get(72..76))
                != Some("0000")
            || position.iter().any(|axis| !axis.is_finite())
            || rotation
                .iter()
                .any(|axis| !(-1.0001..=1.0001).contains(axis))
        {
            return Err(invalid(
                "Junkenstein tagged placement has an invalid transform",
            ));
        }
        anchors.transforms.insert(
            entity,
            SpawnAnchor {
                position: position.map(f64::from),
                forward,
            },
        );
    }
    Ok(anchors)
}
