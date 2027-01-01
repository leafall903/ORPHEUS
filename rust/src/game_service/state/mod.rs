//! Shared routing and scheduling. All mutable gameplay belongs to a room.

use super::*;
#[cfg(feature = "lua-debug")]
use crate::ai_script::AiScriptError;
use crate::{game_egress::SendError, patrol_script};
#[cfg(feature = "lua-debug")]
use sha2::{Digest, Sha256};

const MAX_RECENT_FAULTS: usize = 64;

pub(super) struct State {
    pub(super) schemas: Arc<Schemas>,
    pub(super) preloaded_patrol: Option<PatrolScript>,
    #[cfg(feature = "lua-debug")]
    pub(super) active_patrol_source: Option<Arc<str>>,
    pub(super) patrol_policy_digest: [u8; 32],
    pub(super) patrol_reload_generation: u64,
    pub(super) clock: GameClock,
    pub(super) timing: Option<WorkerTiming>,
    pub(super) links: GameConnections,
    pub(super) rooms: HashMap<MatchId, Room>,
    pub(super) routes: HashMap<u32, MatchId>,
    pub(super) order: IndexMap<u32, ()>,
    pub(super) next_connection: u32,
    pub(super) next_input_peer: Option<u32>,
    pub(super) recent_faults: VecDeque<FaultRecord>,
    pub(super) career_recorder: Option<CareerRecorder>,
    pub(super) workshop_program: Option<Arc<orpheus_workshop::WorkshopProgram>>,
    #[cfg(feature = "lua-mods")]
    pub(super) mod_host: Option<Arc<std::sync::Mutex<crate::mod_script::ModHost>>>,
    #[cfg(any(test, feature = "inspector"))]
    pub(super) debug_control_enabled: bool,
}

#[cfg(any(test, feature = "inspector"))]
type TickPlans = HashMap<MatchId, room::RoomTickPlan>;
#[cfg(not(any(test, feature = "inspector")))]
type TickPlans = ();

fn room_tick_plan(
    plans: &TickPlans,
    id: MatchId,
    tick: u32,
    now: Duration,
    drain: bool,
    send_frames: bool,
) -> (bool, u32, Duration, bool) {
    if drain {
        return (false, tick, now, false);
    }
    #[cfg(any(test, feature = "inspector"))]
    {
        if let Some(plan) = plans.get(&id) {
            return (plan.simulate, plan.tick, plan.now, plan.send_world);
        }
    }
    #[cfg(not(any(test, feature = "inspector")))]
    let _ = (plans, id);
    (true, tick, now, send_frames)
}

impl State {
    pub(super) fn new(schemas: Arc<Schemas>, patrol: PatrolScript) -> Self {
        let patrol_policy_digest = patrol.digest();
        Self {
            schemas,
            preloaded_patrol: Some(patrol),
            #[cfg(feature = "lua-debug")]
            active_patrol_source: None,
            patrol_policy_digest,
            patrol_reload_generation: 0,
            clock: GameClock::default(),
            timing: None,
            links: GameConnections::default(),
            rooms: HashMap::new(),
            routes: HashMap::new(),
            order: IndexMap::new(),
            next_connection: 1,
            next_input_peer: None,
            recent_faults: VecDeque::new(),
            career_recorder: None,
            workshop_program: None,
            #[cfg(feature = "lua-mods")]
            mod_host: None,
            #[cfg(any(test, feature = "inspector"))]
            debug_control_enabled: false,
        }
    }

    pub(super) fn open_match(
        &mut self,
        id: MatchId,
        map: GameMap,
        players: Vec<MatchPlayer>,
        world: Option<WorldStart>,
        now: Duration,
    ) -> io::Result<Vec<Handoff>> {
        if self.clock.draining() {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "game clock is draining",
            ));
        }
        if self.rooms.contains_key(&id) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "match already exists",
            ));
        }
        let count = players.len();
        if count == 0 || count > usize::from(u8::MAX) {
            return Err(invalid("invalid match roster size"));
        }
        if world
            .as_ref()
            .is_some_and(|start| start.cards.len() != count || start.slots.len() != count)
        {
            return Err(invalid("prepared match roster and world players disagree"));
        }
        let mut room = Room {
            map,
            players: players
                .into_iter()
                .enumerate()
                .map(|(slot, info)| Player {
                    info,
                    entity: player_entity(slot),
                    gone: false,
                    room_slot: world.as_ref().and_then(|start| start.slots[slot]),
                })
                .collect(),
            members: IndexMap::new(),
            world: None,
            #[cfg(any(test, feature = "inspector"))]
            debug_control: room::RoomDebugControl::new(self.clock.frame(), now),
            #[cfg(test)]
            injection: None,
        };
        let preloaded = world.as_ref().and_then(|_| self.preloaded_patrol.take());
        #[cfg(feature = "lua-debug")]
        let active_source = self.active_patrol_source.clone();
        #[cfg(any(test, feature = "inspector", feature = "lua-debug"))]
        let patrol_generation = self.patrol_reload_generation;
        let workshop_program = self.workshop_program.clone();
        #[cfg(feature = "lua-mods")]
        let mod_host = self.mod_host.clone();
        let schemas = Arc::clone(&self.schemas);
        let prepared = guard_room(&mut room, RoomStage::Admission, |room| {
            if let Some(WorldStart {
                mut scene, cards, ..
            }) = world
            {
                let patrol = preloaded.map_or_else(
                    || {
                        #[cfg(feature = "lua-debug")]
                        if let Some(source) = &active_source {
                            return PatrolScript::from_source_checked(source)
                                .map_err(io::Error::from);
                        }
                        PatrolScript::load()
                    },
                    Ok,
                )?;
                scene
                    .simulation_mut()
                    .set_team_member_counts(room.team_member_counts());
                scene.simulation_mut().set_player_names(
                    room.players
                        .iter()
                        .map(|p| (p.entity, p.info.name.clone()))
                        .collect(),
                );
                scene
                    .simulation_mut()
                    .seat_bots(&room.map, room.players.len());
                let workshop_heroes = scene.heroes_arc();
                scene.simulation_mut().set_workshop_heroes(workshop_heroes);
                let workshop_rays = scene.combat_rays_arc();
                scene.simulation_mut().set_workshop_rays(workshop_rays);
                // An imported room mode wins over the server-wide script.
                if !scene.simulation().has_workshop_program() {
                    if let Some(program) = workshop_program {
                        scene
                            .simulation_mut()
                            .attach_workshop_program(program.as_ref().clone());
                    }
                }
                #[cfg(feature = "lua-mods")]
                {
                    let heroes = scene.heroes_arc();
                    let rays = scene.combat_rays_arc();
                    scene.simulation_mut().set_mod_world_assets(heroes, rays);
                    if let Some(host) = mod_host {
                        scene.simulation_mut().attach_mod_host(
                            host,
                            room.map.map_guid,
                            room.map.mode_guid,
                        );
                    }
                }
                room.world = Some(RoomWorld {
                    scene,
                    cards,
                    patrol,
                    #[cfg(any(test, feature = "inspector", feature = "lua-debug"))]
                    patrol_generation,
                });
            }
            for initial in std::iter::once(true).chain(room.world.is_some().then_some(false)) {
                let roster = room.message(0, initial, &schemas)?;
                let bytes = encode(&schemas, roster.id, &roster.fields)?;
                let payload = frame(u32::MAX, u32::MAX, &[(0, bytes)], &[], &[])?;
                if payload.len() > MAX_PAYLOAD {
                    return Err(invalid("match roster exceeds the game datagram budget").into());
                }
            }
            Ok(())
        });
        if let Err(error) = prepared {
            return Err(io::Error::other(error));
        }
        // Prepare all fallible ticket work before publishing any route.
        let mut next = self.next_connection;
        let mut tickets = Vec::with_capacity(count);
        for _ in 0..count {
            let connection = next;
            next = next % MAX_CONNECTION_ID + 1;
            if self.routes.contains_key(&connection) || self.order.contains_key(&connection) {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "game seat ID is still in use",
                ));
            }
            tickets.push(Handoff::new(connection, id)?);
        }
        // A failed reservation rolls back only this attempt's new reservations;
        // an existing colliding link is never revoked.
        for (index, ticket) in tickets.iter().enumerate() {
            if !self
                .links
                .reserve_handoff(ticket, u64::from(ticket.conn), now)
            {
                for reserved in &tickets[..index] {
                    self.links.revoke(reserved.conn);
                }
                return Err(io::Error::other(WorkerError::Routing(
                    "seat and connection tables disagree during admission",
                )));
            }
        }
        for (slot, ticket) in tickets.iter().enumerate() {
            room.members
                .insert(ticket.conn, RoomMember { slot, peer: None });
            self.routes.insert(ticket.conn, id);
        }
        self.next_connection = next;
        self.rooms.insert(id, room);
        Ok(tickets)
    }

    fn remove_order(&mut self, connection: u32) {
        if self.next_input_peer == Some(connection) {
            self.next_input_peer = self.order.get_index_of(&connection).and_then(|index| {
                (1..self.order.len()).find_map(|offset| {
                    self.order
                        .get_index((index + offset) % self.order.len())
                        .map(|(&id, _)| id)
                })
            });
        }
        self.order.shift_remove(&connection);
    }

    /// Remove a failed ownership unit, even after a route/member has vanished.
    /// Conflicting ownership is global damage and cannot be repaired by guessing.
    pub(super) fn retire_room(&mut self, id: MatchId) -> Result<(), WorkerError> {
        let mut connections = self
            .rooms
            .get(&id)
            .map(|room| room.members.keys().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        connections.extend(
            self.routes
                .iter()
                .filter_map(|(&connection, &owner)| (owner == id).then_some(connection)),
        );
        connections.sort_unstable();
        connections.dedup();
        for &connection in &connections {
            if self
                .routes
                .get(&connection)
                .is_some_and(|owner| *owner != id)
                || self
                    .rooms
                    .iter()
                    .any(|(&other, room)| other != id && room.members.contains_key(&connection))
            {
                return Err(WorkerError::Routing(
                    "connection belongs to conflicting rooms",
                ));
            }
        }
        // Detach first. Cleanup never calls back into the damaged simulation.
        let retired = self.rooms.remove(&id);
        for connection in connections {
            self.links.revoke(connection);
            self.routes.remove(&connection);
            self.remove_order(connection);
        }
        drop(retired);
        Ok(())
    }

    pub(super) fn finish<T>(
        &mut self,
        id: MatchId,
        stage: RoomStage,
        connection: Option<u32>,
        result: Result<T, RoomError>,
    ) -> Result<Option<T>, WorkerError> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(RoomError::Transport(error)) => Err(WorkerError::Transport(error)),
            Err(error) => {
                let record = FaultRecord {
                    id,
                    stage,
                    connection,
                    tick: self.clock.frame(),
                    reason: error.category(),
                };
                orpheus_core::log_warn!(
                    "game_service",
                    "Room {:016x}{:016x} retired at {} frame {} connection {:?}: {} ({error})",
                    record.id[0],
                    record.id[1],
                    record.stage.name(),
                    record.tick,
                    record.connection,
                    record.reason
                );
                if self.recent_faults.len() == MAX_RECENT_FAULTS {
                    self.recent_faults.pop_front();
                }
                self.recent_faults.push_back(record);
                self.retire_room(id)?;
                Ok(None)
            }
        }
    }

    fn room_work<T>(
        &mut self,
        id: MatchId,
        stage: RoomStage,
        connection: Option<u32>,
        operation: impl FnOnce(&mut Room) -> Result<T, RoomError>,
    ) -> Result<Option<T>, WorkerError> {
        let Some(room) = self.rooms.get_mut(&id) else {
            return Ok(None);
        };
        let result = guard_room(room, stage, operation);
        self.finish(id, stage, connection, result)
    }

    fn resolve(&mut self, connection: u32) -> Result<Option<MatchId>, WorkerError> {
        if let Some(&id) = self.routes.get(&connection) {
            if self
                .rooms
                .get(&id)
                .is_some_and(|room| room.members.contains_key(&connection))
            {
                return Ok(Some(id));
            }
            self.finish::<()>(
                id,
                RoomStage::Routing,
                Some(connection),
                Err(RoomError::Invariant("route has no room member")),
            )?;
            return Ok(None);
        }
        // This slow path runs only for a broken index, not ordinary datagrams.
        let owners: Vec<_> = self
            .rooms
            .iter()
            .filter_map(|(&id, room)| room.members.contains_key(&connection).then_some(id))
            .collect();
        match owners.as_slice() {
            [id] => {
                self.finish::<()>(
                    *id,
                    RoomStage::Routing,
                    Some(connection),
                    Err(RoomError::Invariant("member has no route")),
                )?;
                Ok(None)
            }
            _ => Err(WorkerError::Routing(
                "active connection has no unambiguous room",
            )),
        }
    }

    #[cfg(any(test, feature = "inspector"))]
    pub(super) fn handle_debug_control(
        &mut self,
        id: MatchId,
        command: game_debug::RoomControlCommand,
    ) -> io::Result<game_debug::RoomControlStatus> {
        if !self.debug_control_enabled {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "room debug control is disabled",
            ));
        }
        if self.clock.draining() {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "game clock is draining",
            ));
        }
        let Some(room) = self.rooms.get_mut(&id).filter(|room| room.world.is_some()) else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "active room not found",
            ));
        };
        room.debug_control.apply(command)
    }

    #[cfg(any(test, feature = "inspector"))]
    pub(super) fn debug_snapshot(&mut self) -> Result<game_debug::Snapshot, WorkerError> {
        let control_enabled = self.debug_control_enabled;
        let ids: Vec<_> = self.rooms.keys().copied().collect();
        let mut rooms = BTreeMap::new();
        let mut truncated = false;
        for id in ids {
            if rooms.len() == MAX_DEBUG_ROOMS {
                truncated = true;
                break;
            }
            let result = self.room_work(id, RoomStage::Debug, None, |room| {
                let Some(world) = &room.world else {
                    return Ok(None);
                };
                let bots = world.scene.bot_actors()?;
                let truncated = bots.len() > MAX_DEBUG_ACTORS;
                let mut actors: Vec<_> = bots.take(MAX_DEBUG_ACTORS).collect();
                actors.sort_unstable_by_key(|actor| actor.entity);
                let simulation = world.scene.simulation();
                let physics = simulation.debug_physics()?;
                let navigation = simulation.debug_navigation()?;
                let (scripts, scripts_truncated) = simulation.debug_scripts()?;
                let workshop = simulation.workshop_status();
                #[cfg(feature = "lua-mods")]
                let lua_mods = simulation.mod_stack_status();
                #[cfg(not(feature = "lua-mods"))]
                let lua_mods = Vec::new();
                Ok(Some((
                    game_debug::Room {
                        id: format!("{:016X}{:016X}", id[0], id[1]),
                        map: format!("{:016X}", room.map.map_guid),
                        name: room.map.name.clone(),
                        actors,
                        encounter: simulation.encounter_debug(),
                        ai_generation: Some(world.patrol_generation),
                        control: control_enabled.then(|| room.debug_control.status()),
                        physics,
                        navigation,
                        scripts,
                        scripts_truncated,
                        workshop,
                        lua_mods,
                        pets: simulation.debug_pets(),
                        barriers: simulation.debug_barriers(),
                        recent_explosions: simulation.debug_explosions(),
                        recent_defense_events: simulation.debug_defense_events(),
                    },
                    truncated,
                )))
            })?;
            if let Some(Some((room, clipped))) = result {
                rooms.insert(id, room);
                truncated |= clipped;
            }
        }
        let faults = self
            .recent_faults
            .iter()
            .map(|fault| game_debug::RoomFault {
                room: format!("{:016X}{:016X}", fault.id[0], fault.id[1]),
                stage: fault.stage.name(),
                connection: fault.connection,
                tick: fault.tick,
                reason: fault.reason,
            })
            .collect();
        Ok(game_debug::Snapshot {
            tick: self.clock.frame(),
            rooms: rooms.into_values().collect(),
            truncated,
            control_enabled,
            timing: self.timing.clone(),
            ai_policy: Some(game_debug::AiPolicy {
                generation: self.patrol_reload_generation,
                abi_version: self.patrol_policy_abi(),
                digest: patrol_script::format_digest(&self.patrol_policy_digest),
            }),
            faults,
        })
    }

    fn patrol_policy_abi(&self) -> u32 {
        #[cfg(feature = "lua-debug")]
        if self.active_patrol_source.is_some() {
            return crate::ai_script::AI_ABI_VERSION;
        }
        patrol_script::STATESCRIPT_ABI
    }

    #[cfg(feature = "lua-debug")]
    pub(super) fn reload_patrol(&mut self, source: &str) -> io::Result<AiReloadReport> {
        self.reload_patrol_with(source, |_, candidate| {
            PatrolScript::from_source_checked(candidate)
        })
    }

    #[cfg(feature = "lua-debug")]
    pub(super) fn reload_patrol_with(
        &mut self,
        source: &str,
        mut compile: impl FnMut(usize, &str) -> Result<PatrolScript, AiScriptError>,
    ) -> io::Result<AiReloadReport> {
        // Phase 1: pre-flight source checks, digest calculation, and idempotency.
        crate::ai_script::validate_ai_source_bounds(source).map_err(io::Error::from)?;
        let digest: [u8; 32] = Sha256::digest(source.as_bytes()).into();
        let mut active_ids: Vec<MatchId> = self
            .rooms
            .iter()
            .filter_map(|(&id, room)| room.world.as_ref().map(|_| id))
            .collect();
        active_ids.sort_unstable();
        if digest == self.patrol_policy_digest {
            return Ok(AiReloadReport {
                generation: self.patrol_reload_generation,
                abi_version: crate::ai_script::AI_ABI_VERSION,
                digest: patrol_script::format_digest(&digest),
                active_rooms: active_ids.len(),
                changed: false,
            });
        }

        // Phase 2: disposable VM smoke validation (keeps staged VMs at initial Lua state).
        let smoke = PatrolScript::from_source_checked(source).map_err(io::Error::from)?;
        smoke.smoke_check().map_err(io::Error::from)?;
        drop(smoke);

        // Phase 3: stage preloaded + fresh per-room VMs before touching any live state.
        let next_preloaded = compile(0, source).map_err(io::Error::from)?;
        let mut staged = Vec::with_capacity(active_ids.len());
        for (offset, &id) in active_ids.iter().enumerate() {
            let script = compile(offset + 1, source).map_err(io::Error::from)?;
            staged.push((id, script));
        }

        // Phase 4: infallible atomic swap.
        let active_source: Arc<str> = Arc::from(source);
        let next_generation = self.patrol_reload_generation + 1;
        self.active_patrol_source = Some(active_source);
        self.preloaded_patrol = Some(next_preloaded);
        self.patrol_policy_digest = digest;
        self.patrol_reload_generation = next_generation;
        let mut swapped = 0usize;
        for (id, script) in staged {
            if let Some(world) = self.rooms.get_mut(&id).and_then(|room| room.world.as_mut()) {
                world.patrol = script;
                world.patrol_generation = next_generation;
                swapped += 1;
            }
        }
        Ok(AiReloadReport {
            generation: next_generation,
            abi_version: crate::ai_script::AI_ABI_VERSION,
            digest: patrol_script::format_digest(&digest),
            active_rooms: swapped,
            changed: true,
        })
    }
}

mod runtime;
