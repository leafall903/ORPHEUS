//! Graph-level structural validation helpers (dangling links and graph references).

use std::collections::BTreeSet;

use super::{DanglingLink, Graph, collect_graphs, collect_item_refs, decode_link, raw_plug_links};

impl Graph {
    /// Unresolved plug links and broken state-group item references.
    /// Unresolved null links and links to declared containers are valid and
    /// do not appear in this report; a `{"item":N}` reference with no declared
    /// container at that item position is a broken bundle (the reference
    /// extractor emits the form only for entries it recorded as containers).
    pub(super) fn dangling_links(&self) -> impl Iterator<Item = DanglingLink> + '_ {
        let plug_links = self.nodes.iter().flat_map(move |node| {
            node.plugs().into_iter().flat_map(move |(path, plug)| {
                raw_plug_links(plug)
                    .enumerate()
                    .filter_map(move |(link_index, link)| {
                        let (target, _) = decode_link(link)?;
                        let target = target?;
                        if self.node(target).is_some() || self.containers.contains_key(&target) {
                            return None;
                        }
                        Some(DanglingLink {
                            graph: self.index,
                            source: node.pos,
                            plug: path.clone(),
                            link_index,
                            target,
                        })
                    })
            })
        });
        let item_refs = self.nodes.iter().flat_map(move |node| {
            let mut found = Vec::new();
            collect_item_refs(&node.fields, "", &mut found);
            found.into_iter().filter_map(move |(path, target)| {
                if self.containers.contains_key(&target) {
                    return None;
                }
                Some(DanglingLink {
                    graph: self.index,
                    source: node.pos,
                    plug: path,
                    link_index: 0,
                    target,
                })
            })
        });
        plug_links.chain(item_refs)
    }

    pub fn graph_refs(&self) -> BTreeSet<u64> {
        let mut found = BTreeSet::new();
        collect_graphs(&self.fields, &mut found);
        for node in &self.nodes {
            collect_graphs(&node.fields, &mut found);
        }
        found
    }
}
