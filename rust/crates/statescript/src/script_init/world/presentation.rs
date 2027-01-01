//! `WorldPresentation` capability sub-trait for StateScript hosts.

use crate::{script_expr, script_graph::Node, script_voice::IntroCue, script_wire::Value};

use super::super::world_types::Site;

pub trait WorldPresentation {
    fn outline_context_available(&self, _site: Site) -> Option<bool> {
        None
    }

    /// None is unavailable; false explicitly declares an absent voice context/manager.
    fn voice_context(&mut self, _site: Site) -> Option<bool> {
        None
    }

    fn voice_manager(&mut self, _site: Site) -> Option<bool> {
        None
    }

    fn voice_clock(&mut self, _site: Site, _now_ms: u64) -> Option<f64> {
        None
    }

    fn voice_stimulus(
        &mut self,
        _site: Site,
        _guid: u64,
    ) -> Option<Option<crate::script_voice::Stimulus>> {
        None
    }

    fn voice_allow(
        &mut self,
        _site: Site,
        _stimulus: crate::script_voice::Stimulus,
    ) -> Option<bool> {
        None
    }

    fn voice_actor_required(&self, _site: Site, _stimulus: crate::script_voice::Stimulus) -> bool {
        false
    }

    fn voice_submit(
        &mut self,
        _site: Site,
        _stimulus: crate::script_voice::Stimulus,
        _targets: &[u32],
        _actor: Option<&Value>,
    ) -> Result<Option<u32>, &'static str> {
        Ok(None)
    }

    fn voice_duration(
        &mut self,
        _site: Site,
        _handle: u32,
        _guid: u64,
        _mode: bool,
    ) -> Option<f64> {
        None
    }

    fn voice_part(&mut self, _site: Site, _number: u16) -> Option<f64> {
        None
    }

    fn boss_intro_cue(&self, _node: &Node) -> Option<IntroCue> {
        None
    }

    fn play_boss_intro_voice(&mut self, _site: Site, _cue: IntroCue) -> Option<u64> {
        None
    }

    fn is_victory_voice(&self, _node: &Node) -> bool {
        false
    }

    fn play_victory_voice(&mut self, _site: Site, _actor: &Value) -> Option<u64> {
        None
    }

    fn gate_voice_cue(&self, _node: &Node) -> Option<u64> {
        None
    }

    fn play_gate_voice(
        &mut self,
        _site: Site,
        _stimulus: u64,
        _attacker: Option<u32>,
    ) -> Option<u64> {
        None
    }

    /// Whether the native voice-category service is available to this VM.
    fn voice_category_service_available(&self, _site: Site) -> Option<bool> {
        None
    }

    /// Whether the bound controller exposes a player stats record to this VM.
    /// A missing service also rules out its own record.
    fn player_stats_available(&self, site: Site) -> Option<bool> {
        self.player_stats_service_available(site)
            .filter(|&available| !available)
    }

    /// Whether any player stats are exposed to this VM's bound controller.
    /// None means the host cannot resolve this binding or its service.
    fn player_stats_service_available(&self, _site: Site) -> Option<bool> {
        None
    }

    /// Whether this host implements `record_player_stat` for `STU_CEBDAF17` / `STU_441B50E4`.
    fn player_stats_sink_ready(&self, _site: Site) -> bool {
        false
    }

    /// Record an authored `STU_CEBDAF17` stat increment on `target`.
    #[must_use]
    fn record_player_stat(&mut self, _site: Site, _target: u32, _stat: u64, _amount: f64) -> bool;

    fn equipped_cosmetic(
        &self,
        _entity: u32,
        _slot: usize,
        _cosmetic: script_expr::EquippedCosmetic,
    ) -> Option<u64> {
        None
    }

    /// Whether this actor has a room-backed voice catalog.
    #[must_use]
    fn queue_equipped_voice(
        &mut self,
        _site: Site,
        _slot: usize,
        _choose: &mut dyn FnMut(usize) -> usize,
    ) -> bool {
        false
    }

    fn actor_voice_available(&self, _site: Site) -> bool {
        false
    }

    /// opt in a persistent model host to native animation state lifecycle (`m_2DEAE6A9` hold)
    fn native_model_animation_lifecycle(&self, _site: Site) -> bool {
        false
    }

    /// Resolve an animation duration in seconds when `m_playOverDuration` is omitted.
    fn animation_duration(
        &mut self,
        _site: Site,
        _blend_tree: u64,
        _alias: u64,
        _category: u64,
    ) -> Option<f64> {
        None
    }

    /// Resolve a criterion to a cue for the actor and its audience.
    fn queue_actor_voice(
        &mut self,
        _site: Site,
        _criterion: u64,
        _choose: &mut dyn FnMut(usize) -> usize,
    ) {
    }

    /// Resolve the speaker specified by the graph independently of the script owner.
    fn queue_actor_voice_with_audience(
        &mut self,
        site: Site,
        criterion: u64,
        speaker: u32,
        _subject: Option<u32>,
        _audience: Option<&[u32]>,
        choose: &mut dyn FnMut(usize) -> usize,
    ) {
        if speaker == site.entity {
            self.queue_actor_voice(site, criterion, choose);
        }
    }

    /// An owner death continuation may speak on its own still-current body generation.
    fn queue_owner_death_voice(
        &mut self,
        site: Site,
        criterion: u64,
        subject: Option<u32>,
        audience: Option<&[u32]>,
        choose: &mut dyn FnMut(usize) -> usize,
    ) {
        if self.actor_voice_available(site) {
            self.queue_actor_voice_with_audience(
                site,
                criterion,
                site.entity,
                subject,
                audience,
                choose,
            );
        }
    }
}
