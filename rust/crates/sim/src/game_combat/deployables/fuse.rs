use crate::script_graph::{GraphStore, ProjectileDefinition, asset_guid};

// Engine notifications consumed by retail projectile scripts. The script
// chooses its timer, eligible shooter, explosion effects and target damage.
pub(in crate::game_combat) const LANDED: u64 = 0x0240_0000_0000_05d4;
pub(super) const DAMAGED: u64 = 0x0240_0000_0000_00c8;

pub(super) struct Fuse {
    pub(super) shot: bool,
    #[cfg(test)]
    pub(super) landed: bool,
}

impl Fuse {
    pub(super) fn new(_graph: u32) -> Self {
        Self {
            shot: false,
            #[cfg(test)]
            landed: false,
        }
    }
}

pub(in crate::game_combat) fn script(
    graphs: &GraphStore,
    body: &ProjectileDefinition,
) -> Option<u32> {
    body.graphs
        .iter()
        .filter_map(|binding| graphs.graph(binding.graph?))
        .find_map(|graph| {
            let listens = |topic| {
                graph.nodes.iter().any(|node| {
                    node.class == "STUStatescriptEntryGameMessage"
                        && node
                            .field("m_gameMessage.m_gameMessage")
                            .and_then(asset_guid)
                            == Some(topic)
                })
            };
            let timer = graph.nodes.iter().any(|n| {
                n.class == "STUStatescriptStateChaseVar"
                    && n.links("m_onFinishedPlug")
                        .filter_map(|(pos, _)| graph.node(pos?))
                        .any(|next| next.class == "STUStatescriptStateWait")
            });
            (timer && listens(LANDED) && listens(DAMAGED)).then_some(graph.index)
        })
}

impl crate::game_combat::RoomSimulation {
    /// Tell a thrown pet's own script that its flight ended. Sonic Arrow's
    /// looping scan effect hangs from this message.
    pub(in crate::game_combat) fn announce_pet_landing(&mut self, wire: u32, tick: u32) {
        if let Some(mut pet) = self.pet_mut(wire) {
            let owner = pet.owner;
            if let Some(vm) = pet.component.as_mut() {
                if let Err(err) = vm.queue_frame_message_from(
                    tick.saturating_add(1),
                    owner,
                    LANDED,
                    crate::script_wire::Variables::new(),
                ) {
                    orpheus_core::log_warn!(
                        "sim",
                        "announce_pet_landing failed for pet={wire:#x} tick={tick}: {err:?}"
                    );
                }
            }
        }
    }
}
