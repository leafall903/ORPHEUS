//! Keep placed AREA trackers and their mode's networked effect receivers.

use super::*;
use crate::graphs::area_placements::{
    PlacementGraph, broadcast_topics, mode_main_graph, placement_graph,
};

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
    def_cache: &DefCache,
    mode_ids: &BTreeMap<u32, Vec<u64>>,
    roots: &mut BTreeSet<u32>,
) -> BTreeMap<u64, Json> {
    let mut candidates: BTreeMap<_, Vec<_>> = headers
        .keys()
        .filter_map(|&map| {
            let parsed = maps.get(&map)?;
            (!parsed.capture_areas.is_empty())
                .then(|| (map, placements(parsed, def_cache).collect()))
        })
        .collect();
    let graph_guids: BTreeSet<_> = candidates
        .values()
        .flatten()
        .flat_map(|row| row.bindings.keys())
        .map(|&graph| guid_from_parts(0x01B, u64::from(graph)))
        .collect();
    let graphs: BTreeMap<_, _> = install
        .stu_all(&graph_guids.into_iter().collect::<Vec<_>>())
        .into_iter()
        .filter_map(|(guid, asset)| Some((guid as u32, placement_graph(&asset.ok()?))))
        .collect();
    candidates.retain(|_, rows| {
        rows.iter().any(|row| {
            !row.boxes.is_empty()
                && row
                    .bindings
                    .keys()
                    .any(|graph| graphs.get(graph).is_some_and(|usage| usage.tracks_area))
        })
    });

    let mode_guids: BTreeSet<_> = candidates
        .keys()
        .flat_map(|map| &headers[map].modes)
        .map(|&mode| guid_from_parts(GAMEMODE_TYPE, u64::from(mode)))
        .collect();
    let mode_graphs: BTreeMap<_, _> = install
        .stu_all(&mode_guids.into_iter().collect::<Vec<_>>())
        .into_iter()
        .filter_map(|(mode, asset)| Some((mode, mode_main_graph(&asset.ok()?)?)))
        .collect();
    let main_graphs: BTreeSet<_> = mode_graphs.values().copied().collect();
    let topics: BTreeMap<_, _> = install
        .stu_all(&main_graphs.into_iter().collect::<Vec<_>>())
        .into_iter()
        .filter_map(|(graph, asset)| Some((graph, broadcast_topics(&asset.ok()?))))
        .collect();

    let mut by_map = BTreeMap::new();
    for (map, rows) in candidates {
        let mut by_mode = Map::new();
        for &mode in &headers[&map].modes {
            let identifiers = mode_ids.get(&mode).map_or(&[][..], Vec::as_slice);
            let guid = guid_from_parts(GAMEMODE_TYPE, u64::from(mode));
            let Some(topics) = mode_graphs.get(&guid).and_then(|graph| topics.get(graph)) else {
                continue;
            };
            let selected = select_placements(&rows, &graphs, identifiers, topics, def_cache, roots);
            if !selected.is_empty() {
                by_mode.insert(guid_hex(guid), Json::Array(selected));
            }
        }
        if !by_mode.is_empty() {
            by_map.insert(map, Json::Object(by_mode));
        }
    }
    by_map
}

fn placements<'a>(
    parsed: &'a ParsedMap,
    def_cache: &'a DefCache,
) -> impl Iterator<Item = Placement<'a>> {
    parsed
        .entities
        .iter()
        .enumerate()
        .filter(|(_, entity)| entity.client_id == 0)
        .filter_map(|(index, entity)| {
            let bindings = placement_script_bindings(entity, def_cache);
            let boxes = entity
                .capture_area
                .and_then(|area| parsed.capture_areas.get(&area))
                .map_or(&[][..], Vec::as_slice);
            (!bindings.is_empty()).then_some(Placement {
                entity,
                placeable: parsed.first_entity + index as u32,
                boxes,
                bindings,
            })
        })
}

fn select_placements(
    placements: &[Placement<'_>],
    graphs: &BTreeMap<u32, PlacementGraph>,
    identifiers: &[u64],
    topics: &BTreeSet<u64>,
    def_cache: &DefCache,
    roots: &mut BTreeSet<u32>,
) -> Vec<Json> {
    let mut rows = Vec::new();
    let mut selected_roots = BTreeSet::new();
    let mut has_tracker = false;
    for row in placements
        .iter()
        .filter(|row| row.entity.identifier == 0 || identifiers.contains(&row.entity.identifier))
    {
        let mut has_boxes = false;
        let bindings: BTreeMap<_, _> = row
            .bindings
            .iter()
            .filter_map(|(&graph, variables)| {
                let usage = graphs.get(&graph)?;
                let tracks = usage.tracks_area && !row.boxes.is_empty();
                has_boxes |= tracks;
                (tracks || !topics.is_disjoint(&usage.effect_topics))
                    .then(|| (graph, variables.clone()))
            })
            .collect();
        if bindings.is_empty() {
            continue;
        }
        has_tracker |= has_boxes;
        selected_roots.extend(bindings.keys().copied());
        let tags: BTreeSet<_> = target_tags(&row.entity.components)
            .into_iter()
            .map(|tag| TAG_TYPE_PREFIX | u64::from(tag))
            .chain(
                def_cache
                    .target_tags
                    .get(&(row.entity.definition as u32))
                    .into_iter()
                    .flatten()
                    .copied(),
            )
            .collect();
        rows.push(json!({
            "placeable": row.placeable,
            "definition": row.entity.definition,
            "position": row.entity.position.map(f64::from),
            "rotation": row.entity.rotation.map(f64::from),
            "scale": row.entity.scale.map(f64::from),
            "script_bindings": script_binding_rows(bindings),
            "target_tags": tags,
            "trigger_boxes": if has_boxes { row.boxes } else { &[] },
        }));
    }
    if has_tracker {
        roots.extend(selected_roots);
        rows
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests;
