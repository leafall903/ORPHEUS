//! Role-evidence resolution for the presentation-only notice host.
//!
//! The catalog can declare one definition that carries the pet, effect and
//! statescript components with the attachment policy pair
//! (`STU_50BA775C`), no model (neither the model component, model flags nor
//! hardpoints), no gameplay components (health, mover, ray receiver, target
//! tag), no script roots bound, and no gameplay create policy (mover,
//! contact set, skin override). The candidate scan runs once per loaded
//! catalog; absent or ambiguous evidence yields `None`, so callers keep
//! their previous held presentation.

use super::{Body, GraphStore};

impl GraphStore {
    /// The one catalog definition that can serve as a presentation-only
    /// notice host for a retiring deployable actor, resolved from role
    /// evidence and never from a hardcoded identity. The deployed actor's
    /// own definition is excluded.
    pub fn notice_host_definition(&self, deployed_definition: u64) -> Option<u64> {
        let candidates = self.notice_hosts.get_or_init(|| {
            self.entities
                .iter()
                .filter(|(_, body)| notice_host_evidence(body))
                .map(|(guid, _)| *guid)
                .collect()
        });
        let mut picks = candidates
            .iter()
            .copied()
            .filter(|guid| *guid != deployed_definition);
        let only = picks.next()?;
        picks.next().is_none().then_some(only)
    }
}

fn notice_host_evidence(body: &Body) -> bool {
    const REQUIRED: [&str; 4] = [
        "STUPetComponent",
        "STUEffectComponent",
        "STUStatescriptComponent",
        crate::schema::classes::GRAPH_CLASS_50BA775C,
    ];
    const FORBIDDEN: [&str; 6] = [
        "STUModelComponent",
        "STUHealthComponent",
        "STUCharacterMoverComponent",
        "STURayCastReceiverComponent",
        "STUTargetTagComponent",
        "STUContactSetComponent",
    ];
    REQUIRED.iter().all(|name| body.components.contains(*name))
        && !FORBIDDEN.iter().any(|name| body.components.contains(*name))
        && body.graphs.is_empty()
        && body.server_graphs.is_empty()
        && body.model_flags == 0
        && !body.has_model_hardpoints()
        && !body.skin_override_supported
        && body.mover_capsule.is_none()
        && body.raycast_receiver.is_none()
        && body.rigid_sphere.is_none()
}
