//! Single production StateScript `World` host (`RoomScriptWorld`) backed directly
//! by `(&mut bevy_ecs::world::World, bevy_ecs::entity::Entity)`.
//!
//! Every scripted actor and scene entity in a room attaches orthogonal `bevy_ecs`
//! components (`ScriptSubjectComponent`, `ScriptPoseComponent`, `ScriptVitalsComponent`,
//! `ScriptTagsAndModsComponent`, `ScriptMotionOutboxComponent`, `ScriptOwnerInputComponent`,
//! `ScriptAiControlComponent`, `ScriptRequestsOutboxComponent`, `ScriptGateComponent`,
//! `ScriptEncounterComponent`, `ScriptNpcPairComponent`) and runs through this single
//! non-enum host.

mod ai_and_director;
mod capabilities;
pub(crate) mod components;
mod context;
mod native_and_vars;
mod npc_pair;
mod npc_pair_queries;
mod owner_abilities;
mod owner_queries;
mod pose_and_motion;
mod spatial_targeting;
mod vitals_and_tags;
mod voice_and_messages;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use bevy_ecs::{entity::Entity, world::World as EcsWorld};

use self::components::*;
use crate::{
    game_combat::{RoomSpatialFrame, dynamic_definitions},
    script_graph::GraphStore,
    script_init::*,
    script_wire::Value,
};

/// Direct `bevy_ecs::World`-backed StateScript `World` host.
pub(crate) struct RoomScriptWorld<'w> {
    pub(crate) world: &'w mut EcsWorld,
    pub(crate) subject: Entity,
    healing_allowed: bool,
    synchronized_publication: Option<u64>,
    viewer_team: Option<i8>,
    placement_dispatches: Option<&'w mut Vec<PlacementDispatch>>,
    nested_graph_scopes: Option<&'w BTreeMap<u32, Arc<BTreeSet<u16>>>>,
}

pub(crate) struct PlacementDispatch {
    pub(crate) source: Site,
    pub(crate) target: Option<u32>,
    pub(crate) message: RoomMessage,
}

impl<'w> RoomScriptWorld<'w> {
    pub(super) fn publication_subject(&self) -> Option<&RoomPublicationSubject> {
        self.world.get::<RoomPublicationSubject>(self.subject)
    }

    pub(super) fn subject_comp(&self) -> Option<&ScriptSubjectComponent> {
        self.world.get::<ScriptSubjectComponent>(self.subject)
    }

    pub(super) fn subject_comp_mut(&mut self) -> Option<&mut ScriptSubjectComponent> {
        self.world
            .get_mut::<ScriptSubjectComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn pose(&self) -> Option<&ScriptPoseComponent> {
        self.world.get::<ScriptPoseComponent>(self.subject)
    }

    pub(super) fn pose_mut(&mut self) -> Option<&mut ScriptPoseComponent> {
        self.world
            .get_mut::<ScriptPoseComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn vitals_comp(&self) -> Option<&ScriptVitalsComponent> {
        self.world.get::<ScriptVitalsComponent>(self.subject)
    }

    pub(super) fn vitals_comp_mut(&mut self) -> Option<&mut ScriptVitalsComponent> {
        self.world
            .get_mut::<ScriptVitalsComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn tags_mods(&self) -> Option<&ScriptTagsAndModsComponent> {
        self.world.get::<ScriptTagsAndModsComponent>(self.subject)
    }

    pub(super) fn tags_mods_mut(&mut self) -> Option<&mut ScriptTagsAndModsComponent> {
        self.world
            .get_mut::<ScriptTagsAndModsComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn motion_outbox_mut(&mut self) -> Option<&mut ScriptMotionOutboxComponent> {
        self.world
            .get_mut::<ScriptMotionOutboxComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn owner_input(&self) -> Option<&ScriptOwnerInputComponent> {
        self.world.get::<ScriptOwnerInputComponent>(self.subject)
    }

    pub(super) fn owner_input_mut(&mut self) -> Option<&mut ScriptOwnerInputComponent> {
        self.world
            .get_mut::<ScriptOwnerInputComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn ai_control(&self) -> Option<&ScriptAiControlComponent> {
        self.world.get::<ScriptAiControlComponent>(self.subject)
    }

    pub(super) fn ai_control_mut(&mut self) -> Option<&mut ScriptAiControlComponent> {
        self.world
            .get_mut::<ScriptAiControlComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn requests_mut(&mut self) -> Option<&mut ScriptRequestsOutboxComponent> {
        self.world
            .get_mut::<ScriptRequestsOutboxComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn gate(&self) -> Option<&ScriptGateComponent> {
        self.world.get::<ScriptGateComponent>(self.subject)
    }

    pub(super) fn gate_mut(&mut self) -> Option<&mut ScriptGateComponent> {
        self.world
            .get_mut::<ScriptGateComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn encounter(&self) -> Option<&ScriptEncounterComponent> {
        self.world.get::<ScriptEncounterComponent>(self.subject)
    }

    pub(super) fn encounter_mut(&mut self) -> Option<&mut ScriptEncounterComponent> {
        self.world
            .get_mut::<ScriptEncounterComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }

    pub(super) fn npc_pair(&self) -> Option<&ScriptNpcPairComponent> {
        self.world.get::<ScriptNpcPairComponent>(self.subject)
    }

    pub(super) fn npc_pair_mut(&mut self) -> Option<&mut ScriptNpcPairComponent> {
        self.world
            .get_mut::<ScriptNpcPairComponent>(self.subject)
            .map(bevy_ecs::world::Mut::into_inner)
    }
}

impl World for RoomScriptWorld<'_> {
    fn entity_variable(&mut self, entity: u32, id: u32) -> Option<Value> {
        if dynamic_definitions::exists(self.world, entity).is_some() {
            return crate::game_combat::definition_messages::variable(self.world, entity, id);
        }
        self.ecs_entity_variable(entity, id)
    }

    fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
        self.ecs_position(entity)
    }

    fn combat(&self) -> Option<&dyn WorldCombat> {
        Some(self)
    }
    fn combat_mut(&mut self) -> Option<&mut dyn WorldCombat> {
        Some(self)
    }
    fn movement(&self) -> Option<&dyn WorldMovement> {
        Some(self)
    }
    fn movement_mut(&mut self) -> Option<&mut dyn WorldMovement> {
        Some(self)
    }
    fn spatial(&self) -> Option<&dyn WorldSpatial> {
        Some(self)
    }
    fn spatial_mut(&mut self) -> Option<&mut dyn WorldSpatial> {
        Some(self)
    }
    fn messaging(&self) -> Option<&dyn WorldMessaging> {
        Some(self)
    }
    fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
        Some(self)
    }
    fn entities(&self) -> Option<&dyn WorldEntities> {
        Some(self)
    }
    fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
        Some(self)
    }
    fn spawns_ai(&self) -> Option<&dyn WorldSpawnsAi> {
        Some(self)
    }
    fn spawns_ai_mut(&mut self) -> Option<&mut dyn WorldSpawnsAi> {
        Some(self)
    }
    fn presentation(&self) -> Option<&dyn WorldPresentation> {
        Some(self)
    }
    fn presentation_mut(&mut self) -> Option<&mut dyn WorldPresentation> {
        Some(self)
    }
}

#[cfg(test)]
mod capability_tests {
    use super::*;

    #[test]
    fn room_script_world_exposes_all_domain_capabilities() {
        let mut ecs = EcsWorld::new();
        let subject = ecs.spawn_empty().id();
        let mut host = RoomScriptWorld {
            world: &mut ecs,
            subject,
            healing_allowed: false,
            synchronized_publication: None,
            viewer_team: None,
            placement_dispatches: None,
            nested_graph_scopes: None,
        };
        assert!(host.combat().is_some());
        assert!(host.combat_mut().is_some());
        assert!(host.movement().is_some());
        assert!(host.movement_mut().is_some());
        assert!(host.spatial().is_some());
        assert!(host.spatial_mut().is_some());
        assert!(host.messaging().is_some());
        assert!(host.messaging_mut().is_some());
        assert!(host.entities().is_some());
        assert!(host.entities_mut().is_some());
        assert!(host.spawns_ai().is_some());
        assert!(host.spawns_ai_mut().is_some());
        assert!(host.presentation().is_some());
        assert!(host.presentation_mut().is_some());
    }

    #[test]
    #[ignore = "tier:t3a-runtime: requires prepared 104319 runtime"]
    fn biotic_field_attached_deployable_projects_zero_diagnostics() {
        let rt = crate::test_support::runtime::shared_runtime_104319();
        let graphs = rt.graphs();
        let codecs = rt.codecs();
        let mut sim = crate::game_combat::RoomSimulation::new(Vec::new()).expect("room");
        sim.config_mut().script_graphs = Some((
            Arc::clone(&graphs),
            crate::game_content::PRACTICE_RANGE_MODE,
        ));
        sim.config_mut().script_codecs = Some(Arc::clone(&codecs));
        let owner = crate::game_replication::BodyId {
            entity: 0xa000_0100,
            generation: 1,
        };
        let contact = Arc::new(
            orpheus_collision::contact_world::ContactWorld::new(Vec::new()).expect("contact"),
        );
        let mover = orpheus_physics::mover::Mover::new(
            orpheus_physics::mover_settings::MoverSettings::default(),
            contact,
            [0.0, 0.0, 0.0],
            0,
            0x08,
        )
        .expect("mover");
        sim.spawn_player_body(crate::game_combat::PlayerBodyState::new(
            owner,
            owner.entity,
            0,
            0,
            1,
            mover,
            None,
            100,
            None,
        ))
        .expect("spawn owner body");
        sim.prepare_spatial_frame(100).expect("spatial frame");
        let wire = sim
            .spawn_attached_deployable(
                owner.entity,
                0,
                crate::game_combat::BIOTIC_FIELD_ENTITY,
                0xa000_0101,
                0,
                [0.0, 1.0, 0.0],
                100,
            )
            .expect("spawn attached biotic field deployable");
        let dep = sim.deployable(wire).expect("deployable must exist in ECS");
        let comp = dep.component.as_ref().expect("deployable VM component");
        let snapshot = comp.snapshot().expect("deployable VM snapshot");
        let unexpected: Vec<_> = snapshot
            .diagnostics
            .iter()
            .filter(|d| !matches!(d.issue, Issue::UnsupportedMessageRegistration))
            .collect();
        assert!(
            unexpected.is_empty(),
            "attached biotic field deployable had unexpected diagnostics: {unexpected:?}"
        );
        assert!(
            !snapshot.instances.is_empty(),
            "attached biotic field deployable must have active VM instances"
        );
        assert_eq!(snapshot.entity, wire);
    }
}
