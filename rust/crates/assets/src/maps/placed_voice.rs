//! Collect server-side proximity voice graphs from authored map entities.

use super::*;
use crate::{graphs::is_placed_voice_graph, voice::entity_voice_set};

struct Placement {
    placeable: u32,
    identifier: u64,
    position: [f32; 3],
    voice_set: u64,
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
    let voice_sets: HashMap<_, _> = definitions
        .iter()
        .filter_map(|(&guid, asset)| Some((guid, entity_voice_set(asset)?)))
        .collect();
    let mut candidates = BTreeMap::new();
    let mut graph_guids = BTreeSet::new();
    for &map in headers.keys() {
        let parsed = &maps[&map];
        for (index, entity) in parsed.entities.iter().enumerate() {
            if entity.client_id != 0 {
                continue;
            }
            let Some(&voice_set) = voice_sets.get(&entity.definition) else {
                continue;
            };
            let bindings = placement_script_bindings(entity, def_cache);
            if bindings.is_empty() {
                continue;
            }
            graph_guids.extend(
                bindings
                    .keys()
                    .map(|&graph| guid_from_parts(0x01B, u64::from(graph))),
            );
            candidates
                .entry(map)
                .or_insert_with(Vec::new)
                .push(Placement {
                    placeable: parsed.first_entity + index as u32,
                    identifier: entity.identifier,
                    position: entity.position,
                    voice_set,
                    bindings,
                });
        }
    }
    let graphs: BTreeSet<_> = install
        .stu_all(&graph_guids.into_iter().collect::<Vec<_>>())
        .into_iter()
        .filter_map(|(guid, result)| {
            result
                .ok()
                .filter(is_placed_voice_graph)
                .map(|_| guid as u32)
        })
        .collect();

    let mut result = BTreeMap::new();
    for (map, placements) in candidates {
        let mut by_mode = BTreeMap::<String, Vec<Json>>::new();
        for mut placement in placements {
            placement.bindings.retain(|graph, _| graphs.contains(graph));
            if placement.bindings.is_empty() {
                continue;
            }
            let modes: Vec<_> = headers[&map]
                .modes
                .iter()
                .copied()
                .filter(|mode| {
                    placement.identifier == 0
                        || mode_ids
                            .get(mode)
                            .is_some_and(|ids| ids.contains(&placement.identifier))
                })
                .collect();
            if modes.is_empty() {
                continue;
            }
            roots.extend(placement.bindings.keys().copied());
            let row = json!({
                "placeable": placement.placeable,
                "position": placement.position.map(f64::from),
                "voice_set": placement.voice_set,
                "script_bindings": script_binding_rows(placement.bindings),
            });
            for mode in modes {
                let key = guid_hex(guid_from_parts(GAMEMODE_TYPE, u64::from(mode)));
                by_mode.entry(key).or_default().push(row.clone());
            }
        }
        if !by_mode.is_empty() {
            result.insert(map, json!(by_mode));
        }
    }
    Ok(result)
}
