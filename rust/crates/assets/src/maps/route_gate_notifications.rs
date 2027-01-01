//! Collect tagged route-gate notification subscriptions from placed entities.

use super::*;
use crate::graphs::subscribes_to_route_gate_notification;

struct Placement {
    identifier: u64,
    tags: BTreeSet<u64>,
    bindings: BTreeMap<u32, BTreeMap<u32, Json>>,
}

pub(super) fn attach(
    install: &Install,
    headers: &BTreeMap<u64, MapHeader>,
    maps: &HashMap<u64, ParsedMap>,
    def_cache: &DefCache,
    mode_ids: &BTreeMap<u32, Vec<u64>>,
    catalog: &mut Map<String, Json>,
    roots: &mut BTreeSet<u32>,
) -> Result<()> {
    let mut candidates = BTreeMap::new();
    let mut graph_guids = BTreeSet::new();
    for &map in headers.keys() {
        let key = guid_hex(map);
        let entry = &catalog[&key];
        let tags_by_mode: BTreeMap<_, _> = headers[&map]
            .modes
            .iter()
            .filter_map(|&mode| {
                let rail = entry
                    .get(format!("{}_rail", pvp_mode_prefix(mode)?))?
                    .as_array()?;
                Some((mode, route_tags(rail)))
            })
            .filter(|(_, tags)| !tags.is_empty())
            .collect();
        let all_tags: BTreeSet<_> = tags_by_mode.values().flatten().copied().collect();
        if all_tags.is_empty() {
            continue;
        }

        let parsed = &maps[&map];
        let mut placements = BTreeMap::new();
        for row in entry["tagged_placement_positions"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let tags: BTreeSet<_> = row["target_tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Json::as_u64)
                .collect();
            if tags.is_disjoint(&all_tags) {
                continue;
            }
            let placeable = row["placeable"]
                .as_u64()
                .and_then(|id| u32::try_from(id).ok())
                .ok_or_else(|| asset_error(format!("missing tagged placement number on {key}")))?;
            let Some(entity) = placeable
                .checked_sub(parsed.first_entity)
                .and_then(|offset| parsed.entities.get(offset as usize))
            else {
                return Err(asset_error(format!(
                    "invalid tagged placement {placeable} on {key}"
                )));
            };
            let bindings = placement_script_bindings(entity, def_cache);
            if !bindings.is_empty() {
                graph_guids.extend(
                    bindings
                        .keys()
                        .map(|&graph| guid_from_parts(0x01B, u64::from(graph))),
                );
                placements.insert(
                    placeable,
                    Placement {
                        identifier: entity.identifier,
                        tags,
                        bindings,
                    },
                );
            }
        }
        candidates.insert(key, (tags_by_mode, placements));
    }

    let subscribers: BTreeSet<_> = install
        .stu_all(&graph_guids.into_iter().collect::<Vec<_>>())
        .into_iter()
        .filter_map(|(guid, result)| {
            result
                .ok()
                .filter(subscribes_to_route_gate_notification)
                .map(|_| guid as u32)
        })
        .collect();
    for (key, (tags_by_mode, mut placements)) in candidates {
        for placement in placements.values_mut() {
            placement
                .bindings
                .retain(|graph, _| subscribers.contains(graph));
        }
        let mut by_mode = Map::new();
        for (mode, tags) in tags_by_mode {
            let identifiers = mode_ids.get(&mode).map_or(&[][..], Vec::as_slice);
            let rows = select_placements(&placements, &tags, identifiers, roots);
            if !rows.is_empty() {
                by_mode.insert(
                    guid_hex(guid_from_parts(GAMEMODE_TYPE, u64::from(mode))),
                    json!(rows),
                );
            }
        }
        if !by_mode.is_empty() {
            if let Some(Json::Object(entry)) = catalog.get_mut(&key) {
                entry.insert(
                    "route_gate_notification_placements_by_mode".into(),
                    Json::Object(by_mode),
                );
            }
        }
    }
    Ok(())
}

fn route_tags(rail: &[Json]) -> BTreeSet<u64> {
    rail.iter()
        .flat_map(|node| ["open_gate", "close_gate"].map(|key| node[key].as_u64()))
        .flatten()
        .filter(|&tag| tag != 0)
        .map(|tag| TAG_TYPE_PREFIX | tag)
        .collect()
}

fn select_placements(
    placements: &BTreeMap<u32, Placement>,
    route_tags: &BTreeSet<u64>,
    identifiers: &[u64],
    roots: &mut BTreeSet<u32>,
) -> Vec<Json> {
    placements
        .iter()
        .filter(|(_, row)| {
            !row.bindings.is_empty()
                && !row.tags.is_disjoint(route_tags)
                && (row.identifier == 0 || identifiers.contains(&row.identifier))
        })
        .map(|(&placeable, row)| {
            roots.extend(row.bindings.keys().copied());
            json!({
                "placeable": placeable,
                "target_tags": row.tags,
                "script_bindings": script_binding_rows(row.bindings.clone()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_only_tagged_subscribers_admitted_by_the_mode() {
        let fixture: Json = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/route-gate-notification-placements-v1.json"
        ))
        .unwrap();
        let input = &fixture["input"];
        let mut placements = BTreeMap::new();
        for row in input["placements"].as_array().unwrap() {
            let graph = row["graph"].as_u64().unwrap() as u32;
            let tags = row["tags"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| TAG_TYPE_PREFIX | value.as_u64().unwrap())
                .collect();
            let bindings = if row["subscribes"].as_bool().unwrap() {
                BTreeMap::from([(graph, BTreeMap::new())])
            } else {
                BTreeMap::new()
            };
            placements.insert(
                row["placeable"].as_u64().unwrap() as u32,
                Placement {
                    identifier: row["identifier"].as_u64().unwrap(),
                    tags,
                    bindings,
                },
            );
        }
        let tags = route_tags(input["rail"].as_array().unwrap());
        let mut roots = BTreeSet::new();
        let rows = select_placements(
            &placements,
            &tags,
            &[input["mode_identifier"].as_u64().unwrap()],
            &mut roots,
        );
        let ids: Vec<_> = rows.iter().map(|row| row["placeable"].clone()).collect();
        assert_eq!(json!(ids), fixture["expected"]["placeables"]);
        assert_eq!(json!(roots), fixture["expected"]["graph_roots"]);
    }
}
