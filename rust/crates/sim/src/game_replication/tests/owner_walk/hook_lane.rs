use super::*;

pub(super) struct HookLane {
    pub(super) scene: PreparedScene,
    pub(super) delivery: WorldDelivery,
    pub(super) id: BodyId,
    pub(super) now: u32,
    pub(super) card: PlayerCard,
}

/// One projected graph-90 state of the lane, flattened to the facts the
/// scenarios observe: liveness, kind, and the activation counter (a fresh
/// launch must change it).
#[derive(Debug)]
pub(super) struct LaneState {
    pub(super) raw: u16,
    pub(super) active: bool,
    pub(super) trace: bool,
    pub(super) move_to: bool,
    pub(super) activation: u16,
}

impl HookLane {
    pub(super) fn flavors(isolate: bool, wall_z: f64) -> Self {
        Self::flavors_cache(isolate, panel_cache(wall_z))
    }

    pub(super) fn flavors_cache(isolate: bool, cache: CollisionCache) -> Self {
        Self::flavors_from(isolate, cache, 0.0, [0.0; 3])
    }

    pub(super) fn flavors_from(
        isolate: bool,
        cache: CollisionCache,
        gravity_scale: f64,
        start: [f64; 3],
    ) -> Self {
        // The authored hook graph alone, under the production policy: the
        // press runs the real listener into the wait, the wait finishes and
        // begins the static trace through the room's collision scene, and
        // the hit branch requests the authored movement on the owner's own
        // mover. The launch needs no state-group routing here: the wait's
        // onEnd edge is extracted with plain source-side links; the group
        // boxes stay tag-only because this build's `.01B` export carries no
        // transition-plug edges for them at all (pinned by the runtime
        // state-group tests; the composer's serializer restores edges only
        // where the export has them).
        let (store, _trace_group) = prepared_store(isolate);
        let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
        let hero = prepared_widowmaker_hero();
        let factory = PlayerBodyFactory::from_body(store, codecs, 0, &hero, None, false).unwrap();
        let id = avatar(1, 1);
        let frame = 100;
        let mover = Mover::new(
            MoverSettings {
                gravity_scale,
                eye_height_override: Some(1.55),
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            start,
            0,
            0x18,
        )
        .unwrap();
        let runtime = factory
            .start(OwnerBodySpawn {
                controller: OWNER,
                entity: id.entity,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                slot: 0,
                frame,
                pose: mover.pose(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            })
            .unwrap();
        let body = Body {
            id,
            hero: hero.guid,
            skin: SkinTheme::default(),
        };
        let mut delivery = WorldDelivery::new(OWNER);
        delivery.started = Some(frame);
        delivery.input.processed = Some(frame);
        delivery.body = Some(body);
        delivery
            .bodies
            .insert(id.entity, (id.generation, Lifetime::Live));
        delivery.body_script = Some(BodyScript::new(body, frame, Some(frame), &runtime).unwrap());
        let mut scene = PreparedScene::fixture_for_bots(vec![]);
        let room = scene.simulation_mut();
        use crate::collision_scene::CollisionScene;
        room.enable_spatial_queries(
            false,
            Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).unwrap()),
            crate::script_graph::RoomSpatialNeeds::Queries,
        );
        room.spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            hero.guid,
            mover,
            Some(Box::new(runtime)),
            frame,
            None,
        ))
        .unwrap();
        Self {
            scene,
            delivery,
            id,
            now: frame,
            card: PlayerCard::default(),
        }
    }

    pub(super) fn step(&mut self, buttons: u32) {
        self.step_aim(buttons, 0, 0);
    }

    /// One commanded frame with an explicit aim: the trace reads the
    /// owner's facing through the body pose, so the lane aims exactly where
    /// the reference fixture's click pointed.
    pub(super) fn step_aim(&mut self, buttons: u32, yaw: i32, pitch: i32) {
        self.now += 1;
        self.scene
            .simulation_mut()
            .prepare_movement_frame(self.now)
            .unwrap();
        self.scene
            .simulation_mut()
            .prepare_spatial_frame(self.now)
            .unwrap();
        self.delivery.queue_commands(
            self.now,
            &[Command {
                frame: self.now,
                buttons,
                yaw,
                pitch,
                ..Command::default()
            }],
        );
        let viewer = PlayerAppearance {
            entity: OWNER,
            slot: 0,
            team: 0,
            card: &self.card,
        };
        self.delivery
            .advance_input(&mut self.scene, &viewer, RETAIL_QUANTA, 128)
            .unwrap();
        assert!(
            self.delivery.owner_script_fault.is_none(),
            "the authored hook chain must run without a fault: {:?}",
            self.delivery
                .owner_script_fault
                .as_ref()
                .map(|fault| fault.error.to_string())
        );
    }

    pub(super) fn new(wall_z: f64) -> Self {
        Self::flavors(true, wall_z)
    }

    /// The unspliced prepared kit (every authored graph of her body) with a
    /// collision panel at `wall_z`, driven frame by frame under the
    /// reference production policy.
    pub(super) fn full_kit(wall_z: f64) -> Self {
        Self::flavors(false, wall_z)
    }

    /// The T13f rim geometry turned into the z-forward lane, with the face
    /// at z=14 to keep the lip within the unmodified kit's 20 m trace.
    pub(super) fn full_kit_rim() -> Self {
        Self::flavors_cache(false, rim_cache(&[]))
    }

    /// The same rim with the reference's fin occluder: an unrelated block
    /// standing on the eye-to-anchor line before the lip.
    pub(super) fn full_kit_rim_fin() -> Self {
        Self::flavors_cache(false, rim_cache(&[(11.2, 11.8, 4.7, 6.8)]))
    }

    pub(super) fn states(&self) -> Vec<LaneState> {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        runtime
            .snapshot()
            .unwrap()
            .instances
            .iter()
            .filter(|(_, script)| script.graph == 90)
            .flat_map(|(_, script)| script.states.iter())
            .map(|(&raw, state)| LaneState {
                raw,
                active: state.active,
                trace: matches!(state.kind, StateKind::StaticTrace { .. }),
                move_to: matches!(state.kind, StateKind::MoveTo { .. }),
                activation: state.activation,
            })
            .collect()
    }

    /// The body-own instance id of the hook graph (90), when projected.
    pub(super) fn states_with_instance(&self) -> Option<u16> {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        runtime
            .snapshot()
            .unwrap()
            .instances
            .iter()
            .find(|(_, script)| script.graph == 90)
            .map(|(id, _)| *id)
    }

    pub(super) fn begin_listener(&mut self, instance: u16, raw: u16) {
        let runtime = self
            .scene
            .simulation_mut()
            .player_body_mut(self.id)
            .unwrap()
            .runtime
            .as_mut()
            .unwrap();
        runtime.begin_state(instance, raw).unwrap();
    }

    /// The projected (linked) value of a hook-graph variable: the effective
    /// binding first (what the HUD-facing encoder writes for slot-0 links),
    /// then the raw instance variable, then the entity table.
    pub(super) fn hook_cooldown(&self, instance: u16) -> crate::script_init::AbilityCooldown {
        self.scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .snapshot()
            .expect("the owner stream projects")
            .instances[&instance]
            .states[&36]
            .ability_cooldown
            .expect("the hook ability's cooldown payload")
    }

    pub(super) fn projection_var(&self, id: u32) -> Option<Value> {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        let snapshot = runtime.snapshot()?;
        snapshot
            .resolved_bindings
            .iter()
            .find(|((_, variable), _)| *variable == id)
            .map(|(_, value)| value.clone())
            .or_else(|| {
                snapshot
                    .instances
                    .values()
                    .filter(|instance| instance.graph == 90)
                    .find_map(|instance| instance.variables.get(&id).cloned())
            })
            .or_else(|| snapshot.variables.get(&id).cloned())
    }

    /// The activation counter of the authored trace state (slot 0), when it
    /// exists: a second trace begins only after the ability admits a press.
    pub(super) fn trace_activation(&self) -> Option<u16> {
        self.states()
            .into_iter()
            .find(|state| state.trace)
            .map(|state| state.activation)
    }

    pub(super) fn seat_on_test_floor(&mut self) {
        use crate::{collision_cache::CollisionCache, collision_scene::CollisionScene};
        let cache = CollisionCache {
            header: serde_json::from_str(
                r#"{"meshes":[[3,1]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
            )
            .unwrap(),
            meshes: vec![Mesh {
                vertices: vec![[-40.0, 0.0, -20.0], [0.0, 0.0, 60.0], [40.0, 0.0, -20.0]],
                triangles: vec![Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: 0x18,
                    surface: 0,
                }],
            }],
            hulls: vec![],
            models: vec![],
            placements: vec![],
        };
        let ground = Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).unwrap());
        self.scene.fixture_set_movement_probe(Arc::clone(&ground));
        let room = self.scene.simulation_mut();
        room.enable_spatial_queries(
            false,
            ground,
            crate::script_graph::RoomSpatialNeeds::Queries,
        );
        room.player_body_mut(self.id).unwrap().mover = Mover::new(
            MoverSettings {
                eye_height_override: Some(1.55),
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            [0.0; 3],
            0,
            0x18,
        )
        .unwrap();
        self.step(0);
    }

    pub(super) fn position(&self) -> [f64; 3] {
        self.scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .mover
            .pose()
            .position
    }

    pub(super) fn complete(&self) {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .expect("the normal policy keeps the owner stream");
        let snapshot = runtime.snapshot().expect("the owner stream projects");
        assert!(
            snapshot.initialization_complete(),
            "the authored chain leaves no report: {:?}",
            snapshot.diagnostics
        );
    }
}

pub(super) const HOOK_PRESS: u32 = 0x040 | 0x008;

/// One closed axis-aligned solid, twelve outward-wound triangles ? the
/// reference fixture's `box()` (test_grapple_ledge_anchor.py) verbatim in
/// the z-forward lane orientation.
#[allow(clippy::too_many_arguments)]
pub(super) fn box_mesh(
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    z0: f32,
    z1: f32,
    vertices: &mut Vec<[f32; 3]>,
    triangles: &mut Vec<Triangle>,
) {
    let base = vertices.len();
    vertices.extend_from_slice(&[
        [x0, y0, z0],
        [x1, y0, z1],
        [x1, y0, z0],
        [x0, y0, z1],
        [x0, y1, z0],
        [x1, y1, z0],
        [x1, y1, z1],
        [x0, y1, z1],
    ]);
    for corners in [
        [0, 1, 2],
        [0, 3, 1],
        [4, 5, 6],
        [4, 6, 7],
        [0, 2, 5],
        [0, 5, 4],
        [1, 2, 5],
        [1, 5, 6],
        [3, 7, 4],
        [3, 4, 0],
        [7, 6, 1],
        [7, 1, 3],
    ] {
        triangles.push(Triangle {
            corners: corners.map(|corner| (base + corner) as i32),
            wings: [-1; 3],
            mask: 0x18,
            surface: 0,
        });
    }
}

/// The panel scene every earlier kit test pinned: one vertical quad at
/// `wall_z`, no floor (the raw pull's feet target sits at y=0 by design).
pub(super) fn panel_cache(wall_z: f64) -> CollisionCache {
    use crate::collision_cache::CollisionCache;
    CollisionCache {
        header: serde_json::from_str(
            r#"{"meshes":[[4,2]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
        )
        .unwrap(),
        meshes: vec![Mesh {
            vertices: vec![
                [-2.0, 0.0, wall_z as f32],
                [-2.0, 4.0, wall_z as f32],
                [2.0, 0.0, wall_z as f32],
                [2.0, 4.0, wall_z as f32],
            ],
            triangles: [[0, 1, 2], [2, 1, 3]]
                .map(|corners| Triangle {
                    corners,
                    wings: [-1; 3],
                    mask: 0x18,
                    surface: 0,
                })
                .to_vec(),
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    }
}

/// The T13f synthetic rim scene, scaled to the kit's authored 20 m rope: a
/// walkable floor slab and a 6 m wall whose walkable top stands 14 m in
/// front of the lane's spawn (the reference fixture with x and z exchanged
/// for the z-forward lane). Each fin is (z0, z1, y0, y1), a box spanning
/// x -1.1..1.1 and z z0..z1.
pub(super) fn rim_cache(fins: &[(f32, f32, f32, f32)]) -> CollisionCache {
    use crate::collision_cache::CollisionCache;
    let mut vertices = vec![];
    let mut triangles = vec![];
    box_mesh(
        -30.0,
        30.0,
        -1.0,
        0.0,
        -20.0,
        14.0,
        &mut vertices,
        &mut triangles,
    );
    box_mesh(
        -30.0,
        30.0,
        0.0,
        6.0,
        14.0,
        18.0,
        &mut vertices,
        &mut triangles,
    );
    for &(z0, z1, y0, y1) in fins {
        box_mesh(-1.1, 1.1, y0, y1, z0, z1, &mut vertices, &mut triangles);
    }
    let header = format!(
        r#"{{"meshes":[[{},{}]],"hulls":0,"models":0,"placements":0,"identifiers":[]}}"#,
        vertices.len(),
        triangles.len()
    );
    CollisionCache {
        header: serde_json::from_str(&header).unwrap(),
        meshes: vec![Mesh {
            vertices,
            triangles,
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    }
}

/// The kit graph 90 instance's current variables and the destination of
/// the first live MoveTo, read through the same snapshot the projection
/// encoder consumes.
pub(super) fn kit_hook_view(lane: &HookLane) -> (indexmap::IndexMap<u32, Value>, Option<[f64; 3]>) {
    let snapshot = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .unwrap()
        .runtime
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap();
    let (_, instance) = snapshot
        .instances
        .iter()
        .find(|(_, instance)| instance.graph == 90)
        .expect("the hook graph");
    let destination = instance.states.values().find_map(|state| match state.kind {
        StateKind::MoveTo {
            movement: Some((destination, _)),
        } => Some(destination),
        _ => None,
    });
    (instance.variables.clone(), destination)
}

pub(super) fn pinned_vector(variables: &indexmap::IndexMap<u32, Value>, id: u32) -> [f64; 3] {
    match variables.get(&id) {
        Some(Value::Vector(point)) => *point,
        other => panic!("variable {id} must carry a vector, got {other:?}"),
    }
}

pub(super) fn assert_close(got: [f64; 3], want: [f64; 3], tolerance: f64, what: &str) {
    for axis in 0..3 {
        assert!(
            (got[axis] - want[axis]).abs() <= tolerance,
            "{what}: got {got:?}, want {want:?} +-{tolerance}"
        );
    }
}

/// The launch that meets the face 0.31 m under the 6 m lip at the 14 m
/// plane: the reference case-1 aim, rescaled to the kit rope (0.31 m under
/// the rim is inside the one-radius window the reference pins).
pub(super) const LIP_AIM_PITCH: i32 = -3000;
/// The T13f case 2 aim: the raw belly hit 1.9 m under the lip, outside the
/// one-radius window.
pub(super) const MID_WALL_AIM_PITCH: i32 = -1877;

/// Elevation of a lane pitch: Command pitch counts the same 65536 turns,
/// downward negative, so the upward aim is its negation.
pub(super) fn aim_elevation(pitch: i32) -> f64 {
    f64::from(-pitch) * std::f64::consts::TAU / 65_536.0
}

pub(super) fn direct_target(pitch: i32, plane_z: f64, eye_y: f64) -> [f64; 3] {
    [0.0, eye_y + plane_z * aim_elevation(pitch).tan(), plane_z]
}

/// Cross product magnitude of the tip's offset from the origin against the
/// segment direction: zero exactly while the tip lies on the line.
pub(super) fn off_segment(origin: [f64; 3], anchor: [f64; 3], tip: [f64; 3]) -> f64 {
    let a: [f64; 3] = std::array::from_fn(|i| anchor[i] - origin[i]);
    let b: [f64; 3] = std::array::from_fn(|i| tip[i] - origin[i]);
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let norm = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let len = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    len / norm
}

/// Progress of the tip along the segment, 0 at the origin, 1 at the anchor.
pub(super) fn along_segment(origin: [f64; 3], anchor: [f64; 3], tip: [f64; 3]) -> f64 {
    let a: [f64; 3] = std::array::from_fn(|i| anchor[i] - origin[i]);
    let b: [f64; 3] = std::array::from_fn(|i| tip[i] - origin[i]);
    (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / (a[0] * a[0] + a[1] * a[1] + a[2] * a[2])
}

// ????????????????????????????????????????????????????????????????
// Prepared VenomMine lane: her full kit, one commanded E press, and
// the production room-tick block (game_service's exact order:
// step_mines, sync_mines, take_projectile_launches, advance_projectiles,
// finish_projectiles) settling the throw against a panel wall. The mine
// flies past the bot (actor pass-through), deploys on the wall, arms for
// the authored second, detonates on the authored scan, and the window
// settles through the same combat pipeline.
// ????????????????????????????????????????????????????????????????

/// The authored VenomMine contract of the prepared kit (1.74): health,
/// arming and the two scans from the deployed actor graph, the window and
/// total from the detonation graph one PlayScript hop away.
pub(super) const PREPARED_MINE: crate::game_combat::impact_mine::MineContract =
    crate::game_combat::impact_mine::MineContract {
        deploy_definition: 0x0400_0000_0000_00AE,
        deploy_script: 0x0057,
        health: 1.0,
        end_states: [
            crate::game_combat::mine_room::MineEndState {
                variable: 2016,
                kind: crate::game_combat::mine_room::MineEndKind::Triggered,
            },
            crate::game_combat::mine_room::MineEndState {
                variable: 478,
                kind: crate::game_combat::mine_room::MineEndKind::Destroyed,
            },
        ],
        solid_wall: true,
        arm: 1.0,
        trigger_radius: 3.0,
        poison_radius: 4.0,
        total: 75.0,
        duration: 5.0,
        tags: crate::game_hitscan::DamageTags::EMPTY,
        loadout: Some(0x0B90_0000_0000_0023),
    };

/// Venom Mine's authored logical button (36) is command bit 0x010.
pub(super) const MINE_PRESS: u32 = 0x010;

impl HookLane {
    pub(super) fn position_vel(&self) -> ([f64; 3], [f64; 3]) {
        let pose = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .mover
            .pose();
        (pose.position, pose.velocity)
    }
}
