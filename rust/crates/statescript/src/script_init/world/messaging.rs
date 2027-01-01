//! `WorldMessaging` capability sub-trait for StateScript hosts.

use std::{collections::BTreeSet, sync::Arc};

use crate::script_wire::Variables;

use super::super::world_types::{PlayScript, RoomCue, RoomMessage, Site};

pub trait WorldMessaging {
    /// Explicit native engine-role policy, independent of authored client/server flags.
    fn persistent_message_policy(
        &self,
        _site: Site,
    ) -> Option<crate::script_init::message_state::PersistentMessagePolicy> {
        None
    }

    /// Namespace generation for message lifetimes; may include non-combat entities.
    fn persistent_message_identity(&self, _entity: u32) -> Option<u64> {
        None
    }

    /// Enqueue an authenticated intent. Startup/probe callers may discard requests.
    #[must_use]
    fn publish_persistent_message(
        &mut self,
        _site: Site,
        _sender: crate::script_init::message_state::PersistentMessageSender,
    ) -> bool {
        false
    }

    #[must_use]
    fn clear_persistent_message(
        &mut self,
        _site: Site,
        _token: crate::script_init::message_state::PersistentMessageToken,
    ) -> bool {
        false
    }

    /// Read the immutable room sample, never the mutable request queue.
    fn persistent_message_candidates(
        &self,
        _site: Site,
        _topic: u32,
        _flags: u32,
    ) -> Option<Vec<crate::script_init::message_state::PersistentMessageSender>> {
        None
    }

    /// Nonzero priority resources require the native resolved float and ordering flag.
    fn persistent_message_priority(
        &self,
        _site: Site,
        _resource: u64,
    ) -> Option<crate::script_init::message_state::PersistentMessagePriority> {
        None
    }

    /// None means the native source-to-subject query is unavailable.
    fn persistent_message_subject(&self, _site: Site, _source: u32) -> Option<u32> {
        None
    }

    /// Restrict which parts of an authored nested graph run under a partial host.
    fn nested_graph_scope(&self, _graph: u32) -> Option<Arc<BTreeSet<u16>>> {
        None
    }

    #[must_use]
    fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool;

    /// After observation, let another component on this entity take the send.
    /// Return true only when the host owns delivery instead of the local queue.
    #[must_use]
    fn route_local_game_message(&mut self, _site: Site, _topic: u64, _params: &Variables) -> bool {
        false
    }

    fn for_code_transport(&self, _site: Site) -> Option<bool> {
        None
    }

    #[must_use]
    fn code_changed(&mut self, _entity: u32, _token: u64) -> bool {
        false
    }

    /// Deliver an authored message whose recipients are chosen by the scene.
    #[must_use]
    fn route_game_message(&mut self, _site: Site, _message: u64, _parameters: &Variables) -> bool;

    #[must_use]
    fn queue_mode_action(&mut self, _site: Site) -> bool {
        false
    }

    #[must_use]
    fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool;

    /// Admit an authored message for a different body. Delivery happens later.
    #[must_use]
    fn queue_room_message(&mut self, _site: Site, _target: u32, _message: RoomMessage) -> bool {
        false
    }

    /// Admit a cue for a bounded set of listeners. Delivery happens later.
    #[must_use]
    fn queue_room_cue(&mut self, _site: Site, _targets: &[u32], _cue: RoomCue) -> bool {
        false
    }

    /// The world owns delivery outside the current body.
    #[must_use]
    fn send_message(
        &mut self,
        _source: Site,
        _target: u32,
        _message: u64,
        _parameters: &Variables,
    ) -> bool {
        false
    }

    /// Whether this host supports state-managed recipient-set game messages.
    fn supports_recipient_set_messages(&self, _site: Site) -> bool {
        false
    }

    /// Whether a state-managed self-targeted `STU_38EE1100` registration for `topic`
    /// has only client-side receivers and should be projected as `ProjectedSelfSend`.
    fn accepts_client_self_message(&self, _site: Site, _topic: u64) -> bool {
        false
    }

    /// Whether this host samples and routes active persistent room publications.
    fn samples_room_publications(&self) -> bool {
        false
    }

    /// Admit a synchronized channel-one registration without a local notify flag
    /// when the room has an authored server-side receiver for the topic.
    fn samples_synchronized_room_publication(&self, _topic: u64) -> bool {
        false
    }
}
