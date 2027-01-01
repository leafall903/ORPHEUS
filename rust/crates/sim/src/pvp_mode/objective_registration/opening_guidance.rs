use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

use super::{MODE_ROOT_INSTANCE, receiver_nodes, state_number};
use crate::{
    room_script_world::RoomScriptWorld,
    script_codecs::StatePayload,
    script_graph::{Graph, GraphStore, Node, graph_asset_index},
    script_init::{Component, Instance, Snapshot, StateKind},
    script_snapshot_wire::client_pulse_payload,
};

const GUIDANCE: u64 = 0x0240_0000_0000_0120;
pub(super) const BATTLE_OPENING: u64 = 0x0240_0000_0000_00d3;
const SUPPRESS_ANNOUNCER: u64 = 0x0240_0000_0000_0edf;

struct PointGuidance {
    switch: u16,
    wait: u16,
}

pub(super) struct OpeningGuidance {
    points: Option<PointGuidance>,
    receiver: u32,
    attachments: [u16; 2],
    pulses: Vec<u16>,
    scopes: BTreeMap<u32, Arc<BTreeSet<u16>>>,
}

pub(crate) struct OpeningGuidanceView {
    pub(crate) graph: u32,
    pub(crate) attachments: [u16; 2],
    pub(crate) pulses: Vec<(u16, StatePayload)>,
}

impl OpeningGuidance {
    pub(super) fn bind(
        graphs: &GraphStore,
        mode: &Graph,
        nodes: &mut BTreeSet<u16>,
        capture: bool,
        active_root: Option<u16>,
    ) -> io::Result<Option<Self>> {
        let battle = bind_battle_opening(mode, nodes, active_root)?;
        let entry_topic = if capture {
            GUIDANCE
        } else if battle {
            BATTLE_OPENING
        } else {
            return Ok(None);
        };
        let invalid = || io::Error::other("missing unique authored mode announcer path");

        let mut branches = mode.nodes.iter().filter_map(|outer| {
            let common = attached_graph(graphs, outer)?;
            let (inner, receiver, entry) = unique(common.nodes.iter().filter_map(|inner| {
                let receiver = attached_graph(graphs, inner)?;
                let entry = message_entry(receiver, entry_topic)?;
                Some((inner, receiver, entry))
            }))?;
            Some((outer, common, inner, receiver, entry))
        });
        let (outer, common, inner, receiver, entry) = unique(&mut branches).ok_or_else(invalid)?;
        nodes.extend([startup_for(mode, outer)?, outer.pos]);
        let common_nodes = BTreeSet::from([startup_for(common, inner)?, inner.pos]);
        let mut receiver_scope = receiver_nodes(receiver, entry);
        if battle && capture {
            let opening = message_entry(receiver, BATTLE_OPENING).ok_or_else(invalid)?;
            receiver_scope.extend(receiver_nodes(receiver, opening));
        }
        let points = capture
            .then(|| bind_point_guidance(mode, receiver, entry, nodes))
            .transpose()?;
        let pulses = receiver_scope
            .iter()
            .filter_map(|&pos| receiver.node(pos))
            .filter(|node| {
                node.class == crate::schema::classes::OPENING_GUIDANCE_STATE && node.is_networked()
            })
            .map(state_number)
            .collect::<io::Result<Vec<_>>>()?;
        if pulses.is_empty() {
            return Err(invalid());
        }
        if let Some(mute) = unique(receiver.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptStateGameMessageEntry"
                && node.literal_game_message_id() == Some(SUPPRESS_ANNOUNCER)
        })) {
            receiver_scope.insert(startup_for(receiver, mute)?);
            receiver_scope.extend(receiver_nodes(receiver, mute));
        }
        Ok(Some(Self {
            points,
            receiver: receiver.index,
            attachments: [state_number(outer)?, state_number(inner)?],
            pulses,
            scopes: BTreeMap::from([
                (common.index, Arc::new(common_nodes)),
                (receiver.index, Arc::new(receiver_scope)),
            ]),
        }))
    }

    pub(super) fn scopes(&self) -> &BTreeMap<u32, Arc<BTreeSet<u16>>> {
        &self.scopes
    }

    pub(super) fn select(
        &self,
        mode: &mut Component,
        world: &mut RoomScriptWorld<'_>,
    ) -> io::Result<()> {
        let Some(points) = &self.points else {
            return Ok(());
        };
        // The enclosing room still supplies the active section. Run the
        // authored objective dispatch again when the active section changes.
        mode.begin_state(MODE_ROOT_INSTANCE, points.switch, world)
            .map_err(io::Error::other)?;
        mode.set_host_state_active(MODE_ROOT_INSTANCE, points.switch, false, world)
            .map_err(io::Error::other)?;
        mode.run_now(world).map_err(io::Error::other)
    }

    pub(super) fn view(&self, snapshot: &Snapshot) -> io::Result<OpeningGuidanceView> {
        let voice = self
            .receiver(snapshot)
            .ok_or_else(|| io::Error::other("missing authored objective announcer instance"))?;
        let pulses = self
            .pulses
            .iter()
            .filter_map(|&raw| {
                let state = voice.states.get(&raw)?;
                let StateKind::ClientPulse { count, fresh_at } = state.kind else {
                    return None;
                };
                Some((raw, client_pulse_payload(count, fresh_at, snapshot.now_ms)))
            })
            .collect();
        Ok(OpeningGuidanceView {
            graph: self.receiver,
            attachments: self.attachments,
            pulses,
        })
    }

    pub(super) fn waiting(&self, snapshot: &Snapshot) -> bool {
        self.points
            .as_ref()
            .zip(self.receiver(snapshot))
            .and_then(|(points, instance)| instance.states.get(&points.wait))
            .is_some_and(|state| state.active)
    }

    fn receiver<'a>(&self, snapshot: &'a Snapshot) -> Option<&'a Instance> {
        let id =
            self.attachments
                .into_iter()
                .try_fold(MODE_ROOT_INSTANCE, |parent, attachment| {
                    snapshot.instances.iter().find_map(|(&id, instance)| {
                        (instance.parent == Some((parent, attachment))).then_some(id)
                    })
                })?;
        snapshot
            .instances
            .get(&id)
            .filter(|instance| instance.graph == self.receiver)
    }
}

fn bind_battle_opening(
    mode: &Graph,
    nodes: &mut BTreeSet<u16>,
    active_root: Option<u16>,
) -> io::Result<bool> {
    let mut sends = mode
        .nodes
        .iter()
        .filter(|node| is_send(node, BATTLE_OPENING));
    let Some(sender) = sends.next() else {
        return Ok(false);
    };
    let invalid = || io::Error::other("missing unique authored battle opening sender");
    let root = active_root
        .and_then(|state| mode.state(usize::from(state)))
        .ok_or_else(invalid)?;
    let publisher = unique(root.links("m_subgraphPlug").filter_map(|(pos, input)| {
        let child = mode.node(pos?)?;
        (input == "m_beginPlug"
            && child.runs_on_server()
            && child.class == crate::schema::classes::PRESENTER_BINDING_STATE
            && child
                .links("m_onBeginPlug")
                .any(|(pos, input)| pos == Some(sender.pos) && input == "m_inPlug"))
        .then_some(child)
    }))
    .ok_or_else(invalid)?;
    if sends.next().is_some() {
        return Err(invalid());
    }
    // The existing active-phase root owns the sender's lifetime.
    nodes.extend([publisher.pos, sender.pos]);
    Ok(true)
}

fn bind_point_guidance(
    mode: &Graph,
    receiver: &Graph,
    entry: &Node,
    nodes: &mut BTreeSet<u16>,
) -> io::Result<PointGuidance> {
    let invalid = || io::Error::other("missing unique authored capture guidance path");
    let sender =
        unique(mode.nodes.iter().filter(|node| is_send(node, GUIDANCE))).ok_or_else(invalid)?;
    let switch = unique(mode.nodes.iter().filter(|node| {
        node.runs_on_server()
            && node.class == crate::schema::classes::SOUND_EFFECT_CALLOUT
            && node.plugs().keys().any(|plug| {
                plug.starts_with(crate::schema::fields::OBJECTIVE_HEADING_ASSET)
                    && plug[crate::schema::fields::OBJECTIVE_HEADING_ASSET.len()..].starts_with('[')
                    && node.links(plug).any(|(pos, _)| pos == Some(sender.pos))
            })
    }))
    .ok_or_else(invalid)?;
    let wait = unique(
        entry
            .links("m_outPlug")
            .filter_map(|(pos, _)| receiver.node(pos?))
            .filter(|node| node.runs_on_server() && node.class == "STUStatescriptStateWait"),
    )
    .ok_or_else(invalid)?;
    nodes.extend([switch.pos, sender.pos]);
    Ok(PointGuidance {
        switch: state_number(switch)?,
        wait: state_number(wait)?,
    })
}

fn is_send(node: &Node, topic: u64) -> bool {
    node.runs_on_server()
        && node.class == crate::schema::classes::MESSAGE_DISPATCH_STATE
        && node.literal_game_message_id() == Some(topic)
}

fn message_entry(graph: &Graph, topic: u64) -> Option<&Node> {
    unique(graph.nodes.iter().filter(|node| {
        node.runs_on_server()
            && node.class == "STUStatescriptEntryGameMessage"
            && node.literal_game_message_id() == Some(topic)
    }))
}

fn unique<T>(mut candidates: impl Iterator<Item = T>) -> Option<T> {
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}

fn attached_graph<'a>(graphs: &'a GraphStore, node: &Node) -> Option<&'a Graph> {
    if node.class != crate::schema::classes::CHARGE_VOLLEY_STATE || !node.runs_on_server() {
        return None;
    }
    graphs.graph(graph_asset_index(node.subscript_graph_asset()?)?)
}

fn startup_for(graph: &Graph, state: &Node) -> io::Result<u16> {
    unique(graph.entries.iter().flatten().filter_map(|&pos| {
        let entry = graph.node(pos)?;
        (entry.class == "STUStatescriptEntry"
            && entry.runs_on_server()
            && entry
                .links("m_outPlug")
                .any(|(target, input)| target == Some(state.pos) && input == "m_beginPlug"))
        .then_some(pos)
    }))
    .ok_or_else(|| io::Error::other("missing authored announcer startup entry"))
}
