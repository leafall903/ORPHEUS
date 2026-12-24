use super::*;

impl WorldDelivery {
    /// Static spawn-room visuals. The scene prep already dropped rows that
    /// collide with objective barriers, so every remaining row owns its
    /// placeable: one placement per viewer team (visible or not, so team
    /// switches retract prior placements), then the visibility snapshot
    /// once the placement is confirmed and no view exists yet.
    pub(super) fn queue_spawn_room_visuals(
        &mut self,
        scene: &PreparedScene,
        team: u8,
    ) -> io::Result<()> {
        if !self.mode_ready() {
            return Ok(());
        }
        let Some((visuals, encoder)) = scene.simulation().spawn_room_visuals() else {
            return Ok(());
        };
        for visual in visuals {
            let visible = visual.hidden.get(usize::from(team)) == Some(&false);
            // Request the placement for both states: a team switch must
            // retract a placement the other team could see.
            if !self.queue_objective_placement(visual.placeable, visible) {
                continue;
            }
            if !visible {
                continue;
            }
            let entity = crate::room_primitives::MAP_ENTITY_BIT | visual.placeable;
            if self.objective_views.contains_key(&entity) {
                continue;
            }
            let snapshot =
                crate::pvp_mode::presentation::spawn_room_visual(encoder.graphs, visual)?;
            self.queue_objective(&encoder, snapshot, None)?;
        }
        Ok(())
    }

    pub(in crate::game_replication) fn queue_practice_presentation(
        &mut self,
        scene: &PreparedScene,
        team: u8,
        now: Duration,
    ) -> io::Result<()> {
        if !self.mode_ready() {
            return Ok(());
        }
        let Some((graphs, codecs)) = scene.practice_presentation() else {
            return Ok(());
        };
        let encoder = SnapshotEncoder::new(graphs, codecs);
        let barriers = scene.practice_barriers();
        if !barriers.is_empty() {
            self.queue_objective_rooms(
                &encoder,
                barriers,
                now.as_secs_f64(),
                team,
                |_entry, _previous| crate::room_primitives::DoorState {
                    pose: crate::room_primitives::DoorPose::Open,
                    states: std::collections::BTreeSet::new(),
                    starts_at: 0.0,
                    ends_at: 0.0,
                    timed: false,
                    debris_played: false,
                },
                |_entry| (true, None),
            )?;
        }
        self.practice_console_pos = (scene.map().placeables.len() > 4)
            .then(|| scene.map().hero_target_console.map(|c| c.position))
            .flatten();
        let near_console = self.near_practice_console(scene);
        if self.practice_target_picker_open && !near_console {
            self.practice_target_picker_open = false;
        }
        if scene.map().placeables.contains(&267)
            && self.identity_ready(crate::room_primitives::MAP_ENTITY_BIT | 267)
        {
            let picker_body = if self.practice_target_picker_open {
                self.body.map_or(0, |b| b.id.entity)
            } else {
                0
            };
            let near_console = self
                .practice_console_pos
                .zip(
                    scene
                        .simulation()
                        .player_body_by_owner(self.owner)
                        .map(|b| b.mover.pose().position),
                )
                .is_some_and(|(c, p)| (c[0] - p[0]).hypot(c[2] - p[2]).hypot(c[1] - p[1]) <= 3.5);
            self.queue_objective(
                &encoder,
                crate::pvp_mode::presentation::practice_target_console(
                    graphs,
                    267,
                    scene.simulation().practice_target_hero(),
                    picker_body,
                    near_console,
                )?,
                None,
            )?;
        }
        if scene.map().placeables.contains(&586)
            && self.identity_ready(crate::room_primitives::MAP_ENTITY_BIT | 586)
        {
            self.queue_objective(
                &encoder,
                crate::pvp_mode::presentation::practice_target_pedestal(graphs, 586)?,
                None,
            )?;
        }
        Ok(())
    }

    pub(in crate::game_replication) fn update_assembly_controller(
        &mut self,
        scene: &PreparedScene,
        tick: u32,
        team: u8,
        previous: Option<MatchPhase>,
        phase: MatchPhase,
    ) -> io::Result<()> {
        let phase_changed = previous != Some(phase);
        if phase_changed
            && team < 2
            && scene.has_objective_presenter()
            && self.controller.latest_data() != 0
            && self.team_controller_refresh.is_none()
        {
            if phase == MatchPhase::Assemble {
                self.queue_controller(scene, tick, true, self.assembly_controller_hero())?;
            } else if previous == Some(MatchPhase::Assemble) {
                self.assembly_selection_reset = false;
                let hero = self.assembly_choice.or(self.body.map(|body| body.hero));
                self.assembly_confirmed = false;
                let awaiting_body = self.body.is_none_or(|body| hero != Some(body.hero));
                self.queue_controller(scene, tick, awaiting_body, hero)?;
            }
        }
        Ok(())
    }

    pub(super) fn queue_placed_scripts(&mut self, scene: &PreparedScene) -> io::Result<()> {
        let Some((graphs, codecs)) = scene.simulation().script_graphs_and_codecs() else {
            return Ok(());
        };
        let encoder = SnapshotEncoder::new(graphs, codecs);
        let room = scene.simulation();
        let ordinary = room
            .placed_pickup_snapshots()
            .chain(room.route_gate_effect_snapshots())
            .map(|snapshot| (snapshot, None));
        let doors = room.route_gate_door_snapshots().map(|snapshot| {
            let placement = scene.payload_round().and_then(|round| {
                round
                    .barriers
                    .entries
                    .iter()
                    .find(|entry| entry.entity == snapshot.entity)
            });
            (snapshot, placement)
        });
        for (snapshot, placement) in ordinary.chain(doors) {
            if !self.identity_ready(snapshot.entity) {
                continue;
            }
            let projected = if let Some(view) = self.objective_views.get(&snapshot.entity) {
                if view.stream.data_in_flight() {
                    continue;
                }
                encoder.project_next(snapshot, &view.snapshot)
            } else {
                encoder.project(snapshot, View::Observer)
            }
            .map_err(invalid)?;
            let initial_pose = placement.and_then(presentation::door_initial_pose);
            self.queue_objective(&encoder, projected, initial_pose)?;
        }
        Ok(())
    }
}
