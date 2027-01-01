use super::*;

impl<'w> RoomScriptWorld<'w> {
    pub(crate) fn new(world: &'w mut EcsWorld, subject: Entity) -> Self {
        Self {
            world,
            subject,
            healing_allowed: true,
            synchronized_publication: None,
            viewer_team: None,
            placement_dispatches: None,
            nested_graph_scopes: None,
        }
    }

    pub(crate) fn with_nested_graph_scopes(
        mut self,
        scopes: Option<&'w BTreeMap<u32, Arc<BTreeSet<u16>>>>,
    ) -> Self {
        self.nested_graph_scopes = scopes;
        self
    }

    pub(crate) fn with_placement_dispatches(
        mut self,
        dispatches: &'w mut Vec<PlacementDispatch>,
    ) -> Self {
        self.placement_dispatches = Some(dispatches);
        self
    }

    pub(crate) fn with_healing_allowed(mut self, allowed: bool) -> Self {
        self.healing_allowed = allowed;
        self
    }

    pub(crate) fn with_synchronized_publication(mut self, topic: u64) -> Self {
        self.synchronized_publication = Some(topic);
        self
    }

    pub(crate) fn with_viewer_team(mut self, team: i8) -> Self {
        self.viewer_team = Some(team);
        self
    }

    pub(super) fn env(&self) -> &ScriptEnvResource {
        self.world.resource::<ScriptEnvResource>()
    }

    pub(super) fn graphs(&self) -> &GraphStore {
        &self.env().graphs
    }

    pub(super) fn mode(&self) -> u64 {
        self.env().mode
    }

    pub(super) fn spatial_frame(&self) -> Option<&RoomSpatialFrame> {
        self.world
            .get::<components::RoomPublicationSample>(self.subject)
            .map(|sample| sample.spatial.as_ref())
            .or_else(|| self.env().spatial_frame.as_deref())
    }
}
