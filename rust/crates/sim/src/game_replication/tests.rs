use super::{body::*, delivery::*, *};
use crate::{
    bits::BitReader,
    collision_index::TriangleIndex,
    contact_world::ContactWorld,
    game_clock::FIRST_TICK,
    game_content::GameMap,
    game_heroes::{CASSIDY, SOLDIER},
    game_instance::RETAIL_QUANTA,
    game_parameters::{CLIENT_GAME_MESSAGE, PICK_HERO},
    jam_codec::{Fields, Value},
    match_scene::PlayerCard,
    mover_settings::MoverSettings,
    scene_assets::SceneAssets,
    script_codecs::CodecTable,
    script_graph::GraphStore,
    script_init::{Component, EmptyWorld, MAX_INIT_WORK, Root},
    script_runtime::FRAME_MS,
    world::{MAX_ENTITY_RECORDS, Movement},
};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

mod capture;
mod capture_credit;
mod control;
mod health_pack_placements;
mod hybrid_handoff_feedback;
mod npc_chunk_delivery;
mod overtime;
pub(crate) mod owner_effects;
mod owner_fault_shields;
mod owner_model;
mod owner_reselection;
mod owner_startup_health;
mod owner_swept_motion;
mod owner_synchronous_fault;
mod owner_walk;
mod payload;
mod payload_activation;
mod payload_checkpoint_feedback;
mod payload_finish_warning;
mod payload_retreat;
mod payload_unlock_effects;
mod player_respawn;
pub(crate) mod practice_observation;
mod route_gate_doors;
mod route_gate_effects;
mod scene_placement_pose;
mod spawn_rooms;
mod timed_body_opening_voice;
mod timed_body_phase;
mod timed_final_music;
mod timed_point_guidance;
mod timed_respawn_candidates;
mod wheel_input;

fn pick_hero(entity: u32, hero: u64) -> Message {
    let mut parameters = vec![0, 0, 0, 0, 1, 0xc1, 0x5d, 0x40, 0x0a, 0x0c, 1, 0xff, 4];
    parameters.extend_from_slice(&hero.to_le_bytes());
    parameters.extend_from_slice(&[0; 8]);
    Message {
        id: CLIENT_GAME_MESSAGE,
        fields: Fields::from([
            (
                0x78,
                Value::Struct(Fields::from([(0, Value::Unsigned(u64::from(entity)))])),
            ),
            (0x80, Value::Blob(parameters)),
            (0xa8, Value::Unsigned(PICK_HERO)),
            (0xb0, Value::Signed(3)),
        ]),
    }
}

fn forward(frame: u32) -> Command {
    Command {
        frame,
        forward: 127,
        ..Command::default()
    }
}

/// Encode the presentation baseline an observer receives for an actor entity,
/// carrying `actions` idle networked callouts.
fn pack_baseline(
    encoder: &SnapshotEncoder<'_>,
    entity: u32,
    actions: usize,
) -> crate::script_snapshot_wire::StaticSceneBaseline {
    use crate::script_snapshot_wire::ProjectedSnapshot;
    use crate::script_wire::{Value as ScriptValue, Variables};
    let mut snapshot =
        ProjectedSnapshot::scene(entity, Variables::from([(41, ScriptValue::Entity(entity))]));
    for serial in 1..=actions {
        snapshot = snapshot.with_callout(crate::script_init::FrameCallout {
            serial: serial as u32,
            instance: 1,
            position: 14,
        });
    }
    let payload = encoder.full(&snapshot).unwrap();
    crate::script_snapshot_wire::StaticSceneBaseline { snapshot, payload }
}

/// One actor seen by exactly one viewer, driven through the terminal matrix
/// of `deployable_terminal_contract_fixture_drives_the_delivery_matrix`.
struct TerminalPair {
    simulation: RoomSimulation,
    delivery: WorldDelivery,
    actor: crate::game_combat::mine_room::DeployedMine,
    wire: u32,
    records: Vec<EntityUpdate>,
    initial_chunks: usize,
    withheld_passes: usize,
    terminal_to_destroy_ms: Option<u64>,
    park_projection: Option<crate::script_snapshot_wire::ProjectedSnapshot>,
    parked_callouts: usize,
    parked_destroyed_flag: bool,
    parked_latch_cleared: bool,
    park_release_ms: u64,
    destroyed_seen: bool,
    /// When set, this is the release the test asserts instead of the
    ///matrix's default grid-ceiling expectation (diagnostic).
    expect_release_ms: Option<u64>,
    /// Room clock (milliseconds) the terminal was submitted at; post-settle
    /// advances are measured from it.
    base_ms: u64,
}

impl TerminalPair {
    fn open(owner_view: bool) -> Self {
        Self::open_with_hosts(owner_view, &[])
    }

    /// The synthetic store declares exactly `hosts` notice-host candidates
    /// (model-free scriptable pets with the attachment policy pair). Zero
    /// or several candidates exercise the fallback; exactly one enables
    /// the notice-host lifecycle.
    fn open_with_hosts(owner_view: bool, hosts: &[u64]) -> Self {
        use crate::script_snapshot_wire::StaticSceneBaseline;
        use crate::script_wire::{Value as ScriptValue, Variables};

        let id = avatar(1, 1);
        let mut simulation = RoomSimulation::new(Vec::new()).unwrap();
        simulation
            .spawn_player_body(PlayerBodyState::new(
                id,
                OWNER,
                0,
                0,
                1,
                empty_mover(),
                None,
                100,
                None,
            ))
            .unwrap();
        simulation.fixture_deploy_mine(id, [0.0; 3], 100);
        let actor = simulation.live_mines()[0];
        let entities: Vec<String> = hosts
            .iter()
            .map(|host| {
                format!(
                    "\"0x{host:016X}\":{{\"name\":\"notice host\",\"graphs\":[],\
                     \"weapons\":[],\"components\":[\"STUEffectComponent\",\
                     \"STUPetComponent\",\"STUStatescriptComponent\",\"STU_50BA775C\"]}}"
                )
            })
            .collect();
        let store_json = format!(
            "{{\"version\":1,\"bodies\":{{}},\"missing\":[],\"graphs\":[],\
             \"entities\":{{{}}}}}",
            entities.join(",")
        );
        let graphs = GraphStore::from_json(store_json.as_bytes()).unwrap();
        let codecs = CodecTable::from_json(r#"{"classes":{}}"#).unwrap();
        simulation.config_mut().script_graphs = Some((std::sync::Arc::new(graphs), 0));
        simulation.set_script_codecs(std::sync::Arc::new(codecs));
        let (graphs, codecs) = simulation.script_graphs_and_codecs_owned().unwrap();
        let encoder = SnapshotEncoder::new(&graphs, &codecs);
        let wire = 0xa000_0303;
        let snapshot = ProjectedSnapshot::scene(
            actor.entity,
            Variables::from([(41, ScriptValue::Entity(1))]),
        );
        let baseline = StaticSceneBaseline {
            payload: encoder.full(&snapshot).unwrap(),
            snapshot,
        };
        let mut delivery = WorldDelivery::new(OWNER);
        delivery.started = Some(FIRST_TICK);
        delivery.created.insert(OWNER);
        delivery.set_controller_data(100);
        delivery.created.insert(wire);
        let view = MineView {
            actor: actor.entity,
            generation: actor.generation,
            wire,
            create_sent: true,
            records_in_flight: 0,
            owner_view,
            terminal_pending: false,
            terminal_acked: false,
            terminal_submitted_at: None,
            terminal_noack_at: 0,
            notice_position_bits: [0; 3],
            notice_team: 0,
            notice_definition: 0,
        };
        show_fixture_mine(&mut simulation, actor.entity, baseline.clone());
        delivery.mine_seen.insert(actor.entity, view);
        delivery
            .present_mine_baseline(view, &baseline, &encoder)
            .unwrap();
        let mut pair = Self {
            simulation,
            delivery,
            actor,
            wire,
            records: Vec::new(),
            initial_chunks: 0,
            withheld_passes: 0,
            terminal_to_destroy_ms: None,
            park_projection: None,
            parked_callouts: 0,
            parked_destroyed_flag: false,
            parked_latch_cleared: false,
            park_release_ms: u64::MAX,
            destroyed_seen: false,
            expect_release_ms: None,
            base_ms: 0,
        };
        pair.collect(true);
        pair.initial_chunks = pair.chunks().len();
        pair
    }

    fn collect(&mut self, arrived: bool) {
        // `sent` indexes the raw queue; report each ready record through its
        // own queue index, like production does.
        let ready = self.delivery.ready();
        let indexes: Vec<_> = ready.iter().map(|item| item.index).collect();
        let records: Vec<_> = ready.iter().map(Ready::tracked).collect();
        self.delivery.sent(&indexes);
        for record in records {
            self.records.push(record.update.clone());
            self.delivery
                .acknowledge(outcome(record, arrived), Duration::ZERO);
        }
        self.destroyed_seen |= self.records.iter().any(|update| {
            update.entity == self.wire && matches!(update.operation, Some(Operation::Destroy))
        });
    }

    fn kill(&mut self) {
        self.simulation.damage_barrier_or_deployable(
            self.actor.entity,
            false,
            50.0,
            0xa000_0201,
            120,
            Duration::ZERO,
        );
    }

    /// Deploy a second mine on the same owner and give it the same shared
    /// baseline and owner-view presentation, so several retirement lanes
    /// can share one delivery (overlap rules). Returns its identity for
    /// `kill_second`.
    fn deploy_second(&mut self, wire: u32) -> crate::game_combat::mine_room::DeployedMine {
        use crate::script_snapshot_wire::SnapshotEncoder;
        use crate::script_snapshot_wire::StaticSceneBaseline;
        use crate::script_wire::{Value as ScriptValue, Variables};

        self.simulation
            .fixture_deploy_mine(avatar(1, 1), [1.0, 0.0, 0.0], 100);
        let actor = *self
            .simulation
            .live_mines()
            .iter()
            .find(|mine| mine.entity != self.actor.entity)
            .expect("the second deployed mine is live");
        let (graphs, codecs) = self.simulation.script_graphs_and_codecs_owned().unwrap();
        let encoder = SnapshotEncoder::new(&graphs, &codecs);
        let snapshot = ProjectedSnapshot::scene(
            actor.entity,
            Variables::from([(41, ScriptValue::Entity(1))]),
        );
        let baseline = StaticSceneBaseline {
            payload: encoder.full(&snapshot).unwrap(),
            snapshot,
        };
        self.delivery.created.insert(wire);
        let view = MineView {
            actor: actor.entity,
            generation: actor.generation,
            wire,
            create_sent: true,
            records_in_flight: 0,
            owner_view: true,
            terminal_pending: false,
            terminal_acked: false,
            terminal_submitted_at: None,
            terminal_noack_at: 0,
            notice_position_bits: [0; 3],
            notice_team: 0,
            notice_definition: 0,
        };
        show_fixture_mine(&mut self.simulation, actor.entity, baseline.clone());
        self.delivery.mine_seen.insert(actor.entity, view);
        self.delivery
            .present_mine_baseline(view, &baseline, &encoder)
            .unwrap();
        self.collect(true);
        actor
    }

    fn kill_mine(&mut self, actor: crate::game_combat::mine_room::DeployedMine) {
        self.simulation.damage_barrier_or_deployable(
            actor.entity,
            false,
            50.0,
            0xa000_0201,
            120,
            Duration::ZERO,
        );
    }

    fn destroyed_seen_for(&self, wire: u32) -> bool {
        self.records.iter().any(|update| {
            update.entity == wire && matches!(&update.operation, Some(Operation::Destroy))
        })
    }

    /// Drive the terminal retirement on the room clock: pass 1 submits (and
    /// acknowledges unless `lost`), then one pass per room frame until the
    /// withheld `Destroy` releases. The measured submit-to-destroy span is
    /// recorded; it must land on the first frame-grid tick at or past the
    /// bound the lane obeys (display hold when acknowledged, no-ack bound
    /// otherwise).
    /// Returns `None` for observer lanes (the projection and the `Destroy`
    /// ride out in one pass, nothing is withheld), `Some(span)` for owner
    /// lanes measured from the submission clock.
    fn settle(
        &mut self,
        lost: bool,
        display_ms: u64,
        noack_ms: u64,
        end_variable: u32,
    ) -> Option<u64> {
        self.delivery.sync_mines(&mut self.simulation).unwrap();
        let submitted = self
            .delivery
            .mine_retiring
            .get(&self.wire)
            .and_then(|view| view.terminal_submitted_at);
        self.collect(!lost); // pass 1: the projection arrives or is lost
        let Some(submitted) = submitted else {
            // Observer lane: the terminal delta rode beside the immediate
            // `Destroy`; the view is fully retired already.
            assert!(
                self.destroyed_seen,
                "the observer lane gets the projection and the Destroy in one pass"
            );
            return None;
        };
        assert!(
            !self.destroyed_seen,
            "an owner lane must not see the Destroy on the submission pass"
        );
        // The matrix lane inspects the parked terminal projection (callout
        // log and presence read-back) before it rides out, so the release
        // pass is pinned to the contract bound rather than racing the first
        // loop tick.
        self.park_projection = self.delivery.mine_end_projection.get(&self.wire).cloned();
        if let Some(parked) = &self.park_projection {
            self.parked_callouts = parked.callout_log().len();
            // The synthetic lane's snapshot carries its variables in the
            // entity table and declares none via graph sync_vars: the flag
            //write is gated away and the latch clear is a
            // documented no-op on a latch-less baseline, so both presence
            // reads are absence here. The pack lanes (owner_walk) prove the
            // declared paths end-to-end against the real graph.
            self.parked_destroyed_flag = parked.variables.values.get(&end_variable)
                == Some(&crate::script_wire::Value::Bool(true));
            self.parked_latch_cleared =
                parked.variables.values.get(&1859) == Some(&crate::script_wire::Value::Bool(false));
        }
        let bound = if lost { noack_ms } else { display_ms };
        self.park_release_ms = bound.div_ceil(16) * 16;
        let mut release_ms = None;
        for elapsed in (16..bound + 32).step_by(16) {
            crate::game_combat::mine_room::fixture_clock(
                &mut self.simulation.world,
                (submitted + elapsed) as u32,
            );
            self.delivery.expire_mine_notices(submitted + elapsed);
            if elapsed >= self.park_release_ms {
                self.park_projection = None;
            }
            self.delivery.sync_mines(&mut self.simulation).unwrap();
            self.collect(!lost);
            if self.destroyed_seen {
                release_ms = Some(elapsed);
                break;
            }
            self.withheld_passes += 1;
        }
        let release_ms =
            release_ms.expect("the withheld Destroy releases on the frame grid at the bound");
        let want = self
            .expect_release_ms
            .unwrap_or_else(|| bound.max(16).div_ceil(16) * 16);
        assert_eq!(
            release_ms, want,
            "the terminal-to-destroy span must be the first room-frame tick at or \
             past the bound (bound 0 = release on the next frame): got {release_ms} ms, \
             bound {bound} ms"
        );
        self.terminal_to_destroy_ms = Some(release_ms);
        Some(release_ms)
    }

    fn replace(&mut self) {
        let id = avatar(1, 1);
        self.simulation
            .fixture_deploy_mine(id, [1.0, 0.0, 0.0], 121);
        self.delivery.sync_mines(&mut self.simulation).unwrap();
        self.collect(true);
    }

    fn chunks(&self) -> Vec<&EntityUpdate> {
        self.records
            .iter()
            .filter(|update| update.entity == self.wire && update.chunk.is_some())
            .collect()
    }

    fn chunk_before_destroy(&self) -> bool {
        let chunk = self.records.iter().position(|update| {
            update.entity == self.wire && update.operation.is_none() && update.chunk.is_some()
        });
        let destroy = self.records.iter().rposition(|update| {
            update.entity == self.wire && matches!(update.operation, Some(Operation::Destroy))
        });
        chunk.is_some() && destroy.is_some() && chunk.unwrap() < destroy.unwrap()
    }

    /// Both the spawn framing and the terminal projection reached the stream
    /// strictly before the actor's `Destroy` (a single pre-`Destroy` chunk
    /// would only prove the baseline framing).
    fn two_chunks_before_destroy(&self) -> bool {
        let destroy = self.records.iter().rposition(|update| {
            update.entity == self.wire && matches!(update.operation, Some(Operation::Destroy))
        });
        let Some(destroy) = destroy else {
            return false;
        };
        self.records[..destroy]
            .iter()
            .filter(|update| {
                update.entity == self.wire && update.operation.is_none() && update.chunk.is_some()
            })
            .count()
            >= 2
    }

    fn destroyed_without_chunk(&self) -> bool {
        self.records.iter().any(|update| {
            update.entity == self.wire
                && update.chunk.is_none()
                && matches!(update.operation, Some(Operation::Destroy))
        }) || self.chunk_before_destroy()
    }

    fn destroyed(&self) -> bool {
        self.destroyed_seen
    }

    fn baseline_unpatched(&self) -> bool {
        // No `WithBool` style end flag may appear in the spawn-time framing:
        // the only chunk so far must equal the encoder's plain baseline.
        self.chunks().len() == 1
    }

    /// Push the room clock to `elapsed_ms` past submission (the helper's
    /// bounded release window) and run the same sync/collect passes the
    /// room uses.
    fn advance(&mut self, elapsed_ms: u64, arrived: bool) {
        let clock = self.base_ms + elapsed_ms;
        crate::game_combat::mine_room::fixture_clock(&mut self.simulation.world, clock as u32);
        self.delivery.expire_mine_notices(clock);
        self.delivery.sync_mines(&mut self.simulation).unwrap();
        self.collect(arrived);
    }
}

/// Give a fixture actor (deployed without a presentation host) the shared
/// frozen baseline the delivery pass requires, straight on its component.
fn show_fixture_mine(
    simulation: &mut RoomSimulation,
    actor: u32,
    baseline: crate::script_snapshot_wire::StaticSceneBaseline,
) {
    let entity = crate::game_combat::mine_room::mine_ecs_entity(&simulation.world, actor)
        .expect("the fixture actor lives in the world");
    simulation
        .world
        .get_mut::<crate::game_combat::mine_room::DeployedMineComponent>(entity)
        .expect("the deployed component")
        .baseline = Some(std::sync::Arc::new(baseline));
}

use crate::game_egress::PacketDelivery;

const OWNER: u32 = 0xa000_0100;

fn avatar(suffix: u32, generation: u64) -> BodyId {
    BodyId {
        entity: OWNER | suffix,
        generation,
    }
}

fn body(id: BodyId) -> Body {
    Body {
        id,
        hero: 7,
        skin: SkinTheme::default(),
    }
}

fn record(entity: u32, delivery: Delivery) -> Record {
    let operation = match delivery {
        Delivery::CreateBody(_) => {
            Operation::Create(Box::new(crate::world::Create::new(1, Vec::new())))
        }
        Delivery::DestroyBody(_) => Operation::Destroy,
        _ => Operation::Update(Vec::new()),
    };
    Record {
        update: EntityUpdate {
            entity,
            operation: Some(operation),
            ..EntityUpdate::default()
        },
        delivery,
    }
}

fn outcome(record: Arc<Record>, arrived: bool) -> DeliveryReport<Arc<Record>> {
    DeliveryReport {
        requeued_reliable: 0,
        owner_correction: None,
        packets: vec![PacketDelivery {
            sequence: 0,
            arrived,
            records: vec![record],
        }],
    }
}

fn eligible(world: &WorldDelivery) -> Vec<usize> {
    world.ready().iter().map(|ready| ready.index).collect()
}

struct SyntheticOwner {
    component: Component,
    snapshot_override: Option<Snapshot>,
    graphs: Arc<GraphStore>,
    codecs: CodecTable,
    modifiers: Option<BTreeMap<ModifierKey, Modifier>>,
    failed: Arc<AtomicBool>,
    health_update: Arc<Mutex<Option<WorldComponent>>>,
    vitals: Option<crate::vitals::Vitals>,
    authored_health_change: Option<(u32, f64)>,
    authored_room_message: Option<(u32, crate::script_init::RoomMessage)>,
    received_room_messages: Arc<Mutex<Vec<(u32, crate::script_init::RoomMessage)>>>,
    script_requests: crate::game_combat::RoomScriptRequests,
    authored_facing: Arc<Mutex<Option<[i32; 2]>>>,
    move_request: Option<([f64; 3], f64)>,
    mover_override: Option<MoverSettings>,
    queued_hitscan: Option<PosedHitscan>,
    hitscan_fault: Option<(u32, PosedHitscan)>,
    eligibility: Arc<AtomicBool>,
    server_motion_window: Arc<AtomicBool>,
}

impl OwnerBodyRuntime for SyntheticOwner {
    fn begin_state(
        &mut self,
        _instance: u16,
        _raw: u16,
    ) -> Result<(), crate::script_init::InitFault> {
        // This probe runtime carries no state table; a lifecycle begin is
        // a loud error rather than a silent no-op.
        Err(crate::script_init::InitFault::InvalidRoot(_instance))
    }

    fn receive_applied_damage(&mut self, _: crate::game_combat::AppliedDamage) -> io::Result<()> {
        Ok(())
    }

    fn receive_host_event(
        &mut self,
        _: crate::script_init::HostEvent,
        _: crate::script_init::HostHealthContext,
    ) -> Result<usize, InitFault> {
        Ok(0)
    }

    fn receive_authored_hit_feedback(
        &mut self,
        _: crate::script_init::HostEvent,
        _: &crate::script_init::HostHealthContext,
        _: f32,
    ) -> Result<usize, InitFault> {
        Ok(0)
    }

    fn receive_authored_elimination_feedback(
        &mut self,
        _: Arc<crate::script_init::HealthTargetFacts>,
    ) -> Result<usize, InitFault> {
        Ok(0)
    }

    fn authored_facing(&self) -> Option<[i32; 2]> {
        *self.authored_facing.lock().unwrap()
    }

    fn move_request(&self) -> Option<([f64; 3], f64)> {
        self.move_request
    }

    fn mover_override(&self) -> Option<MoverSettings> {
        self.mover_override
    }

    fn is_ball_roll_active(&self) -> bool {
        false
    }

    fn set_spatial_frame(&mut self, frame: Arc<crate::game_combat::RoomSpatialFrame>) {
        if let Some((target, delta)) = self.authored_health_change.take() {
            assert!(self.script_requests.queue_health(&frame, target, delta));
        }
        if let Some((target, message)) = self.authored_room_message.take() {
            assert!(self.script_requests.queue_message(&frame, target, message));
        }
    }

    fn receive_room_message(
        &mut self,
        sender: u32,
        message: crate::script_init::RoomMessage,
    ) -> Result<usize, crate::script_init::InitFault> {
        self.received_room_messages
            .lock()
            .unwrap()
            .push((sender, message));
        Ok(1)
    }

    fn queue_wheel_selection(
        &mut self,
        action: ClientWheelAction,
        _command_frame: Option<u32>,
    ) -> Result<usize, InitFault> {
        self.receive_room_message(
            self.component.snapshot().unwrap().entity,
            action.into_local_message(),
        )
    }

    fn wheel_actions_available(&self) -> bool {
        true
    }

    fn take_script_requests(&mut self) -> Vec<crate::game_combat::RoomScriptRequest> {
        self.script_requests.take()
    }

    fn snapshot(&self) -> Option<&Snapshot> {
        (!self.failed.load(Ordering::Relaxed))
            .then(|| {
                self.snapshot_override
                    .as_ref()
                    .or_else(|| self.component.snapshot())
            })
            .flatten()
    }

    fn encoder(&self) -> SnapshotEncoder<'_> {
        SnapshotEncoder::new(&self.graphs, &self.codecs)
    }

    fn advance(&mut self, command: Command, _mover: &Mover, _step: BodyStep) -> io::Result<()> {
        if let Some((_, shot)) = self
            .hitscan_fault
            .as_ref()
            .filter(|(frame, _)| *frame == command.frame)
            .cloned()
        {
            self.queued_hitscan = Some(shot);
            return Err(io::Error::other("fixture owner input fault"));
        }
        self.component
            .advance_command(command, &mut EmptyWorld)
            .map_err(invalid)
    }

    fn frame_ms(&self) -> u32 {
        FRAME_MS as u32
    }

    fn vitals(&self) -> Option<&crate::vitals::Vitals> {
        self.vitals.as_ref()
    }

    fn take_vitals(&mut self) -> Option<crate::vitals::Vitals> {
        self.vitals.take()
    }

    fn heal(&mut self, amount: f64) -> f64 {
        self.vitals
            .as_mut()
            .map_or(0.0, |vitals| vitals.heal(amount))
    }

    fn receive_damage(
        &mut self,
        amount: f64,
        source: crate::vitals::Death,
        _tags: &crate::script_init::HitTags,
    ) -> crate::vitals::Damage {
        self.vitals
            .as_mut()
            .map_or_else(crate::vitals::Damage::default, |vitals| {
                vitals.damage(amount, source)
            })
    }

    fn take_health_update(&mut self) -> Option<WorldComponent> {
        if let Some(update) = self.health_update.lock().unwrap().take() {
            return Some(update);
        }
        let vitals = self.vitals.as_mut()?;
        let component = vitals.changed_component()?;
        vitals.clear_changed();
        Some(component)
    }

    fn movement_modifiers(&self) -> Option<&BTreeMap<ModifierKey, Modifier>> {
        self.modifiers.as_ref()
    }

    fn continuous_corrections(&self) -> bool {
        self.modifiers.is_some() && self.eligibility.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn requires_server_motion_window(&self) -> bool {
        self.server_motion_window
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    fn take_shots(&mut self, command: Option<Command>, _mover: &Mover) -> Vec<PosedShot> {
        let Some(command) = command.filter(|command| command.buttons & crate::commands::FIRE != 0)
        else {
            return Vec::new();
        };
        self.queued_hitscan
            .take()
            .map(|shot| {
                PosedShot::Hitscan(Box::new(PosedHitscan {
                    command,
                    shot_frame: command.frame,
                    ..shot
                }))
            })
            .into_iter()
            .collect()
    }
}

fn synthetic_owner_with_vitals(
    entity: u32,
    frame: u32,
    failed: Arc<AtomicBool>,
    vitals: Option<crate::vitals::Vitals>,
) -> SyntheticOwner {
    let graphs = Arc::new(
        GraphStore::from_json(
            br#"{"version":1,"bodies":{},"missing":[],"graphs":[{
            "index":42,"items":0,"nodes":[],"states":[],"entries":[],"remote":[],
            "sync_vars":[],"containers":{},"unknown_nodes":[],"fields":{},
            "header":{"m_nodesBitCount":4,"m_statesBitCount":4,
                "m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}
        }]}"#,
        )
        .unwrap(),
    );
    let component = Component::start(
        Arc::clone(&graphs),
        entity,
        Default::default(),
        vec![Root::new(1, 42)],
        frame,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    SyntheticOwner {
        component,
        snapshot_override: None,
        graphs,
        codecs: CodecTable::from_json(r#"{"classes":{}}"#).unwrap(),
        modifiers: Some(BTreeMap::new()),
        failed,
        health_update: Arc::default(),
        vitals,
        authored_health_change: None,
        authored_room_message: None,
        received_room_messages: Arc::default(),
        script_requests: Default::default(),
        authored_facing: Arc::default(),
        move_request: None,
        mover_override: None,
        queued_hitscan: None,
        hitscan_fault: None,
        eligibility: Arc::new(AtomicBool::new(true)),
        server_motion_window: Arc::new(AtomicBool::new(false)),
    }
}

fn synthetic_owner(entity: u32, frame: u32, failed: Arc<AtomicBool>) -> SyntheticOwner {
    synthetic_owner_with_vitals(entity, frame, failed, None)
}

fn mover_at(position: [f64; 3]) -> Mover {
    Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        position,
        0,
        0x18,
    )
    .unwrap()
}

fn empty_mover() -> Mover {
    mover_at([0.0; 3])
}

fn activate_script(
    world: &mut WorldDelivery,
    simulation: &mut RoomSimulation,
    id: BodyId,
    hero: u64,
    failed: Arc<AtomicBool>,
) {
    let runtime = synthetic_owner(id.entity, world.input.processed.unwrap_or(100), failed);
    activate_synthetic_runtime(world, simulation, id, hero, runtime);
}

fn activate_script_without_movement_projection(
    world: &mut WorldDelivery,
    simulation: &mut RoomSimulation,
    id: BodyId,
    hero: u64,
    failed: Arc<AtomicBool>,
) {
    let mut runtime = synthetic_owner(id.entity, world.input.processed.unwrap_or(100), failed);
    runtime.modifiers = None;
    activate_synthetic_runtime(world, simulation, id, hero, runtime);
}

fn activate_synthetic_runtime(
    world: &mut WorldDelivery,
    simulation: &mut RoomSimulation,
    id: BodyId,
    hero: u64,
    runtime: SyntheticOwner,
) {
    let body = Body { hero, ..body(id) };
    world.body = Some(body);
    world.bound = None;
    world
        .bodies
        .insert(id.entity, (id.generation, Lifetime::Live));
    world.created.remove(&id.entity);
    let frame = world.input.processed.unwrap_or(100);
    world.body_script =
        Some(BodyScript::new(body, frame, world.input.processed, &runtime).unwrap());
    let state = PlayerBodyState::new(
        id,
        world.owner,
        0,
        0,
        hero,
        empty_mover(),
        Some(Box::new(runtime)),
        frame,
        None,
    );
    simulation.spawn_player_body(state).unwrap();
}

fn step_player(
    world: &mut WorldDelivery,
    simulation: &mut RoomSimulation,
    rays: &TriangleIndex,
    id: BodyId,
    command: Command,
) {
    let state = simulation.player_body_mut(id).unwrap();
    let PlayerBodyState {
        mover,
        runtime,
        frame,
        fields,
        launches,
        hitscan,
        ..
    } = state;
    let script = world.body_script.as_mut().unwrap();
    let mut buffers = StepBuffers {
        frame,
        fields,
        launches,
        hitscan,
    };
    mover
        .step(rays, command, 0.016, |mover, command| {
            script
                .advance_step(
                    runtime.as_deref_mut().unwrap(),
                    mover,
                    &mut buffers,
                    command,
                    BodyStep::Posed,
                    16_000,
                    None,
                    &[],
                )
                .unwrap();
        })
        .unwrap();
}

fn transmit(
    world: &mut WorldDelivery,
    simulation: Option<&mut RoomSimulation>,
    egress: &mut GameEgress<Arc<Record>>,
    tick: u32,
    sequence: u32,
) -> (Vec<u8>, SentFrame) {
    let mut bytes = Vec::new();
    let sent = world
        .send_frame(tick, Vec::new(), false, simulation, egress, |payload| {
            bytes = payload;
            Ok::<_, ()>(sequence)
        })
        .unwrap();
    (bytes, sent)
}

fn transport_outcome(
    world: &mut WorldDelivery,
    egress: &mut GameEgress<Arc<Record>>,
    sequence: u32,
    arrived: bool,
) {
    world.acknowledge(
        egress.acknowledge(sequence + 1, u64::from(arrived)),
        Duration::ZERO,
    );
}

fn read_ack(payload: &[u8]) -> u32 {
    let mut bits = BitReader::new(payload);
    bits.var_a().unwrap();
    assert!(!bits.bit().unwrap());
    bits.var_a().unwrap()
}

fn fixture_ground() -> crate::collision_scene::CollisionScene {
    use crate::{
        collision_cache::{CollisionCache, Mesh, Triangle},
        collision_scene::CollisionScene,
    };

    let cache = CollisionCache {
        header: serde_json::from_str(
            r#"{"meshes":[[3,1]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
        )
        .unwrap(),
        meshes: vec![Mesh {
            vertices: vec![[-1.0, 0.0, 0.0], [-1.0, 2.0, 0.0], [-1.0, 0.0, 1.0]],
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
    CollisionScene::movement_probe(&cache, &Default::default()).unwrap()
}

fn fixture_player_state(
    id: BodyId,
    owner: u32,
    slot: u8,
    team: u8,
    position: [f64; 3],
    health: f64,
    with_observer_create: bool,
) -> PlayerBodyState {
    use crate::vitals::Vitals;

    let runtime = synthetic_owner_with_vitals(
        id.entity,
        100,
        Arc::default(),
        Some(Vitals::new(health, 0.0, 0.0)),
    );
    let observer_create = with_observer_create.then(|| EntityUpdate {
        entity: id.entity,
        operation: Some(Operation::Create(Box::new(crate::world::Create::new(
            1,
            Vec::new(),
        )))),
        ..EntityUpdate::default()
    });
    PlayerBodyState::new(
        id,
        owner,
        slot,
        team,
        SOLDIER,
        mover_at(position),
        Some(Box::new(runtime)),
        100,
        observer_create,
    )
}

fn fixture_projectile_flight(
    owner: BodyId,
    tick: u32,
    speed: f64,
    damage: Option<f64>,
) -> AdmittedFlight {
    use crate::{
        game_combat::{AdmittedFlight, PosedProjectile},
        game_hitscan::{DamageTags, HitDefinition},
        projectile_flight::{ProjectileBallistics, ProjectileFlight},
        script_init::ShotEvent,
    };

    let definition = 0x0400_0000_0000_072c;
    let leases = ProjectileLeases::new(0, tick, [definition]).unwrap();
    let token = OwnerProjectiles::new(owner.entity, leases)
        .admit(
            ShotEvent {
                entity: owner.entity,
                instance: 1,
                graph: 42,
                raw_state: 0,
                frame: tick,
                time_ms: 0,
                activation: 1,
                activation_ms: 0,
                ordinal: 0,
            },
            definition,
            3,
        )
        .unwrap();
    let posed = PosedProjectile {
        expiry_volley: None,
        stun: None,
        hit_effect: None,
        gravity: None,
        predicted: true,
        shot: ShotEvent {
            entity: owner.entity,
            instance: 1,
            graph: 42,
            raw_state: 0,
            frame: tick,
            time_ms: 0,
            activation: 1,
            activation_ms: 0,
            ordinal: 0,
        },
        ballistics: ProjectileBallistics {
            speed,
            lifetime: 1.0,
            max_distance: None,
            sticks_on_impact: false,
            terrain_rebound: None,
            terrain_radius: 0.0,
            radius: 0.0,
            definition: Some(definition),
            direct: damage.map(|amount| HitDefinition {
                tags: DamageTags::EMPTY,
                amount,
                loadout: None,
                critical: 1.0,
                falloff: None,
            }),
            blast: None,
        },
        origin: [0.0, 1.0, 0.0],
        direction: [1.0, 0.0, 0.0],
        target_policy: Default::default(),
        piercing: false,
        impact_spawn: None,
        mine: None,
        post_bounce_fuse: None,
        sticky_delay: None,
        direct_effect: None,
        blast_effect: None,
        direct_knockback: None,
        presentation: None,
    };
    let flight =
        ProjectileFlight::new(posed.ballistics, posed.origin, posed.direction, None).unwrap();
    AdmittedFlight {
        expiry_volley: None,
        token,
        launch_frame: posed.shot.frame,
        flight,
        stun: None,
        hit_effect: None,
        impact_spawn: None,
        mine: None,
        presentation: None,
    }
}

mod elimination_and_score;
mod hero_selection;
mod match_flow;
mod objective_replication;
mod observer_frames;
mod owner_ack_and_delta;

mod owner_teleport;
