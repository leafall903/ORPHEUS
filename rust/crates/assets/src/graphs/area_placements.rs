//! Discover placement AREA trackers and authored broadcast-to-effect paths.

use super::{Asset, GRAPH, Object, Types, Value, View, address, class_name};
use crate::guid_type;
use std::collections::{BTreeSet, HashSet};

const GAME_MESSAGE: u16 = 0x025;

#[derive(Default)]
pub(crate) struct PlacementGraph {
    pub(crate) tracks_area: bool,
    pub(crate) effect_topics: BTreeSet<u64>,
}

pub(crate) fn mode_main_graph(asset: &Asset) -> Option<u64> {
    let root = asset
        .root()
        .filter(|root| class_name(root) == "STUGameMode")?;
    let graph = root.guid("m_CF63B633");
    (graph != 0 && guid_type(graph) == GRAPH).then_some(graph)
}

pub(crate) fn broadcast_topics(asset: &Asset) -> BTreeSet<u64> {
    graph_objects(asset, "m_nodes")
        .filter(|node| runs_on_server(node) && class_name(node) == "STU_57692020")
        .filter_map(|node| literal_topic(asset, node))
        .collect()
}

pub(crate) fn placement_graph(asset: &Asset) -> PlacementGraph {
    let view = View::plain(asset);
    let tracks_area = graph_objects(asset, "m_nodes").any(|node| {
        runs_on_server(node)
            && class_name(node) == "STUStatescriptStateTrackTargets"
            && view
                .object(node, "m_filter")
                .filter(|filter| class_name(filter) == "STUConfigVarFilter")
                .and_then(|filter| view.object(filter, "m_condition"))
                .is_some_and(|condition| class_name(condition) == "STU_73E1C5F0")
    });
    let mut effect_topics = BTreeSet::new();
    if graph_objects(asset, "m_nodes").any(is_networked_effect) {
        let mut view = view;
        view.nodes.extend(
            graph_objects(asset, "m_nodes")
                .enumerate()
                .map(|(index, node)| (address(node), index)),
        );
        for entry in graph_objects(asset, "m_entries")
            .filter(|node| class_name(node) == "STUStatescriptEntryGameMessage")
        {
            if let Some(topic) =
                literal_topic(asset, entry).filter(|_| reaches_networked_effect(&view, entry))
            {
                effect_topics.insert(topic);
            }
        }
    }
    PlacementGraph {
        tracks_area,
        effect_topics,
    }
}

fn reaches_networked_effect<'a>(view: &View<'a>, entry: &'a Object) -> bool {
    let Some(output_plug) = Types::get().class_named("STUStatescriptOutputPlug") else {
        return false;
    };
    let mut seen = HashSet::new();
    let mut pending = vec![entry];
    while let Some(node) = pending.pop() {
        let key = address(node);
        if !view.nodes.contains_key(&key) || !runs_on_server(node) || !seen.insert(key) {
            continue;
        }
        if is_networked_effect(node) {
            return true;
        }
        let mut plugs = Vec::new();
        view.plugs_in(node, "", &mut Vec::new(), &mut plugs);
        pending.extend(
            plugs
                .into_iter()
                .filter(|(_, plug)| plug.is_a(output_plug.hash))
                .flat_map(|(_, plug)| object_refs(plug, "m_links"))
                .filter_map(|link| view.resolve(link))
                .filter_map(|link| view.object(link, "m_inputPlug"))
                .filter_map(|input| view.object(input, "m_parentNode")),
        );
    }
    false
}

fn is_networked_effect(node: &Object) -> bool {
    runs_on_server(node)
        && node.u64("m_serverOnly").unwrap_or(0) == 0
        && class_name(node) == "STUStatescriptActionEffect"
        && node.i64("m_602E1F8F").is_some_and(|index| index >= 0)
}

fn literal_topic(asset: &Asset, node: &Object) -> Option<u64> {
    let message = asset.resolve(node.get("m_gameMessage")?)?;
    if class_name(message) != "STUConfigVarGameMessage"
        || message
            .get("m_resourceKey")
            .is_some_and(|key| !matches!(key, Value::Null | Value::Guid(0)))
    {
        return None;
    }
    let topic = message.guid("m_gameMessage");
    (topic != 0 && guid_type(topic) == GAME_MESSAGE).then_some(topic)
}

fn runs_on_server(node: &Object) -> bool {
    node.u64("m_clientOnly").unwrap_or(0) == 0
}

fn graph_objects<'a>(asset: &'a Asset, name: &str) -> impl Iterator<Item = &'a Object> + use<'a> {
    let values = asset.root().map_or(&[][..], |root| object_refs(root, name));
    values.iter().filter_map(move |value| asset.resolve(value))
}

fn object_refs<'a>(object: &'a Object, name: &str) -> &'a [Value] {
    match object.get(name) {
        Some(Value::Array(values)) => values,
        _ => &[],
    }
}
