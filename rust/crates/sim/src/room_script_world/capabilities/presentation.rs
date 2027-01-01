//! `WorldPresentation` implementation for `RoomScriptWorld`.

use super::super::RoomScriptWorld;
use crate::{
    script_expr::EquippedCosmetic,
    script_graph::Node,
    script_init::*,
    script_voice::{IntroCue, Stimulus},
    script_wire::Value,
};

impl WorldPresentation for RoomScriptWorld<'_> {
    fn outline_context_available(&self, site: Site) -> Option<bool> {
        self.ecs_outline_context_available(site)
    }

    fn voice_context(&mut self, site: Site) -> Option<bool> {
        self.ecs_voice_context(site)
    }

    fn voice_manager(&mut self, site: Site) -> Option<bool> {
        self.ecs_voice_manager(site)
    }

    fn voice_clock(&mut self, site: Site, now_ms: u64) -> Option<f64> {
        self.ecs_voice_clock(site, now_ms)
    }

    fn voice_stimulus(&mut self, site: Site, guid: u64) -> Option<Option<Stimulus>> {
        self.ecs_voice_stimulus(site, guid)
    }

    fn voice_allow(&mut self, site: Site, stimulus: Stimulus) -> Option<bool> {
        self.ecs_voice_allow(site, stimulus)
    }

    fn voice_actor_required(&self, site: Site, stimulus: Stimulus) -> bool {
        self.ecs_voice_actor_required(site, stimulus)
    }

    fn voice_submit(
        &mut self,
        site: Site,
        stimulus: Stimulus,
        targets: &[u32],
        actor: Option<&Value>,
    ) -> Result<Option<u32>, &'static str> {
        self.ecs_voice_submit(site, stimulus, targets, actor)
    }

    fn voice_duration(&mut self, site: Site, handle: u32, guid: u64, mode: bool) -> Option<f64> {
        self.ecs_voice_duration(site, handle, guid, mode)
    }

    fn voice_part(&mut self, site: Site, number: u16) -> Option<f64> {
        self.ecs_voice_part(site, number)
    }

    fn boss_intro_cue(&self, node: &Node) -> Option<IntroCue> {
        self.ecs_boss_intro_cue(node)
    }

    fn play_boss_intro_voice(&mut self, site: Site, cue: IntroCue) -> Option<u64> {
        self.ecs_play_boss_intro_voice(site, cue)
    }

    fn is_victory_voice(&self, node: &Node) -> bool {
        self.ecs_is_victory_voice(node)
    }

    fn play_victory_voice(&mut self, site: Site, actor: &Value) -> Option<u64> {
        self.ecs_play_victory_voice(site, actor)
    }

    fn gate_voice_cue(&self, node: &Node) -> Option<u64> {
        self.ecs_gate_voice_cue(node)
    }

    fn play_gate_voice(&mut self, site: Site, stimulus: u64, attacker: Option<u32>) -> Option<u64> {
        self.ecs_play_gate_voice(site, stimulus, attacker)
    }

    fn voice_category_service_available(&self, site: Site) -> Option<bool> {
        self.ecs_voice_category_service_available(site)
    }

    fn player_stats_available(&self, site: Site) -> Option<bool> {
        self.ecs_player_stats_available(site)
    }

    fn player_stats_service_available(&self, site: Site) -> Option<bool> {
        self.ecs_player_stats_service_available(site)
    }

    fn player_stats_sink_ready(&self, site: Site) -> bool {
        self.ecs_player_stats_sink_ready(site)
    }

    fn record_player_stat(&mut self, site: Site, target: u32, stat: u64, amount: f64) -> bool {
        self.ecs_record_player_stat(site, target, stat, amount)
    }

    fn equipped_cosmetic(
        &self,
        entity: u32,
        slot: usize,
        cosmetic: EquippedCosmetic,
    ) -> Option<u64> {
        self.ecs_equipped_cosmetic(entity, slot, cosmetic)
    }

    fn queue_equipped_voice(
        &mut self,
        site: Site,
        slot: usize,
        choose: &mut dyn FnMut(usize) -> usize,
    ) -> bool {
        self.ecs_queue_equipped_voice(site, slot, choose)
    }

    fn actor_voice_available(&self, site: Site) -> bool {
        self.ecs_actor_voice_available(site)
    }

    fn native_model_animation_lifecycle(&self, site: Site) -> bool {
        self.ecs_native_model_animation_lifecycle(site)
    }

    fn animation_duration(
        &mut self,
        site: Site,
        blend_tree: u64,
        alias: u64,
        category: u64,
    ) -> Option<f64> {
        self.ecs_animation_duration(site, blend_tree, alias, category)
    }

    fn queue_actor_voice(
        &mut self,
        site: Site,
        criterion: u64,
        choose: &mut dyn FnMut(usize) -> usize,
    ) {
        self.ecs_queue_actor_voice(site, criterion, choose)
    }

    fn queue_actor_voice_with_audience(
        &mut self,
        site: Site,
        criterion: u64,
        speaker: u32,
        subject: Option<u32>,
        audience: Option<&[u32]>,
        choose: &mut dyn FnMut(usize) -> usize,
    ) {
        self.ecs_queue_actor_voice_with_audience(
            site, criterion, speaker, subject, audience, choose,
        )
    }

    fn queue_owner_death_voice(
        &mut self,
        site: Site,
        criterion: u64,
        subject: Option<u32>,
        audience: Option<&[u32]>,
        choose: &mut dyn FnMut(usize) -> usize,
    ) {
        self.ecs_queue_owner_death_voice(site, criterion, subject, audience, choose)
    }
}
