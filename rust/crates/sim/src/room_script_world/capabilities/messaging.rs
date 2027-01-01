//! `WorldMessaging` implementation for `RoomScriptWorld`.

use std::{collections::BTreeSet, sync::Arc};

use super::super::RoomScriptWorld;
use crate::{script_init::*, script_wire::Variables};

impl WorldMessaging for RoomScriptWorld<'_> {
    fn observe_local_game_message(&mut self, site: Site, message: u64) -> bool {
        self.ecs_observe_local_game_message(site, message)
    }

    fn for_code_transport(&self, site: Site) -> Option<bool> {
        self.ecs_for_code_transport(site)
    }

    fn route_game_message(&mut self, site: Site, message: u64, parameters: &Variables) -> bool {
        self.ecs_route_game_message(site, message, parameters)
    }

    fn queue_mode_action(&mut self, site: Site) -> bool {
        self.ecs_queue_mode_action(site)
    }

    fn play_script(&mut self, site: Site, target: u32, request: PlayScript) -> bool {
        self.ecs_play_script(site, target, request)
    }

    fn persistent_message_policy(
        &self,
        site: Site,
    ) -> Option<crate::script_init::PersistentMessagePolicy> {
        self.ecs_persistent_message_policy(site)
    }

    fn persistent_message_identity(&self, entity: u32) -> Option<u64> {
        self.ecs_persistent_message_identity(entity)
    }

    fn publish_persistent_message(
        &mut self,
        site: Site,
        sender: crate::script_init::PersistentMessageSender,
    ) -> bool {
        self.ecs_publish_persistent_message(site, sender)
    }

    fn clear_persistent_message(
        &mut self,
        site: Site,
        token: crate::script_init::PersistentMessageToken,
    ) -> bool {
        self.ecs_clear_persistent_message(site, token)
    }

    fn persistent_message_candidates(
        &self,
        site: Site,
        topic: u32,
        flags: u32,
    ) -> Option<Vec<crate::script_init::PersistentMessageSender>> {
        self.ecs_persistent_message_candidates(site, topic, flags)
    }

    fn queue_room_message(&mut self, site: Site, target: u32, message: RoomMessage) -> bool {
        self.ecs_queue_room_message(site, target, message)
    }

    fn queue_room_cue(&mut self, site: Site, targets: &[u32], cue: RoomCue) -> bool {
        self.ecs_queue_room_cue(site, targets, cue)
    }

    fn send_message(
        &mut self,
        source: Site,
        target: u32,
        message: u64,
        parameters: &Variables,
    ) -> bool {
        self.ecs_send_message(source, target, message, parameters)
    }

    fn samples_room_publications(&self) -> bool {
        self.publication_subject().is_some()
    }

    fn samples_synchronized_room_publication(&self, topic: u64) -> bool {
        self.synchronized_publication == Some(topic)
    }

    fn nested_graph_scope(&self, graph: u32) -> Option<Arc<BTreeSet<u16>>> {
        self.nested_graph_scopes?.get(&graph).cloned()
    }

    fn supports_recipient_set_messages(&self, site: Site) -> bool {
        self.publication_subject().is_some()
            || self.subject_comp().is_some_and(|s| site.entity == s.entity)
    }

    fn accepts_client_self_message(&self, site: Site, topic: u64) -> bool {
        self.ecs_accepts_client_self_message(site, topic)
    }
}
