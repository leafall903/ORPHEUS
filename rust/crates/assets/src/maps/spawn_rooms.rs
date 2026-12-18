//! Project authored spawn-room membership providers into per-mode AREA bindings.

use super::*;
use crate::graphs::{publishes_spawn_room_membership, target_tags_u64};

struct Placement<'a> {
    entity: &'a EntityPlaceable,
    placeable: u32,
    boxes: &'a [[f64; 10]],
    bindings: BTreeMap<u32, BTreeMap<u32, Json>>,
}

pub(super) fn derive(
    install: &Install,
    headers: &BTreeMap<u64, MapHeader>,
    maps: &HashMap<u64, ParsedMap>,
    definitions: &HashMap<u64, Asset>,
    def_cache: &DefCache,
    mode_ids: &BTreeMap<u32, Vec<u64>>,
    roots: &mut BTreeSet<u32>,
) -> Result<BTreeMap<u64, Json>> {
    let candidates: BTreeMap<_, Vec<_>> = maps
        .iter()
        .map(|(&map, parsed)| (map, area_placements(parsed, def_cache).collect()))
        .collect();
    let graph_guids: Vec<_> = candidates
        .values()
        .flatten()
        .flat_map(|row| row.bindings.keys())
        .map(|&graph| guid_from_parts(0x01B, u64::from(graph)))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let publishers: BTreeSet<_> = install
        .stu_all(&graph_guids)
        .into_iter()
        .filter_map(|(guid, result)| {
            result
                .ok()
                .filter(publishes_spawn_room_membership)
                .map(|_| guid as u32)
        })
        .collect();
    let mut result = BTreeMap::new();
    for (map, placements) in candidates {
        let rows = placements
            .into_iter()
            .filter_map(|mut row| {
                row.bindings.retain(|graph, _| publishers.contains(graph));
                (!row.bindings.is_empty()).then_some(row)
            })
            .map(|row| placement_row(row, definitions))
            .collect::<Result<Vec<_>>>()?;
        let mut by_mode = Map::new();
        for &mode in &headers[&map].modes {
            let mut selected = Vec::new();
            for (identifier, graphs, row) in &rows {
                if *identifier == 0
                    || mode_ids
                        .get(&mode)
                        .is_some_and(|ids| ids.contains(identifier))
                {
                    roots.extend(graphs.iter().copied());
                    selected.push(row.clone());
                }
            }
            if !selected.is_empty() {
                let key = guid_hex(guid_from_parts(GAMEMODE_TYPE, u64::from(mode)));
                by_mode.insert(key, Json::Array(selected));
            }
        }
        if !by_mode.is_empty() {
            result.insert(map, Json::Object(by_mode));
        }
    }
    Ok(result)
}

fn area_placements<'a>(
    parsed: &'a ParsedMap,
    def_cache: &'a DefCache,
) -> impl Iterator<Item = Placement<'a>> {
    parsed
        .entities
        .iter()
        .enumerate()
        .filter(|(_, entity)| entity.client_id == 0)
        .filter_map(|(index, entity)| {
            let boxes = parsed.capture_areas.get(&entity.capture_area?)?;
            let bindings = placement_script_bindings(entity, def_cache);
            (!bindings.is_empty()).then_some(Placement {
                entity,
                placeable: parsed.first_entity + index as u32,
                boxes,
                bindings,
            })
        })
}

fn placement_row(
    row: Placement<'_>,
    definitions: &HashMap<u64, Asset>,
) -> Result<(u64, Vec<u32>, Json)> {
    let definition_tags = definitions
        .get(&row.entity.definition)
        .map(target_tags_u64)
        .transpose()?
        .unwrap_or_default();
    let tags: BTreeSet<_> = target_tags(&row.entity.components)
        .into_iter()
        .map(|tag| TAG_TYPE_PREFIX | u64::from(tag))
        .chain(definition_tags)
        .collect();
    Ok((
        row.entity.identifier,
        row.bindings.keys().copied().collect(),
        json!({
            "placeable": row.placeable,
            "position": row.entity.position.map(f64::from),
            "script_bindings": script_binding_rows(row.bindings),
            "target_tags": tags,
            "trigger_boxes": row.boxes,
        }),
    ))
}
