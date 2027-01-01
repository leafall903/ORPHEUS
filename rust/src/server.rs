//! Native server for the verified retail Practice Range path. Listeners bind to
//! loopback unless `--host` opts into another concrete local interface.

use std::{
    collections::HashMap,
    fs, io,
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod custom_rooms;
pub mod handler;
#[cfg(feature = "inspector")]
mod host_console;
mod launcher;
mod login_flow;
mod queue_handlers;
mod router;
mod social;
mod social_handlers;
mod workshop_scripts;

use custom_rooms::{CustomRooms, RoomEvent, RoomPeer};
use orpheus_lobby::published_events::PublishedEvents;

use crate::{
    accounts::{Account, Accounts, load_or_create_profile},
    bnet_protocol::Protocol,
    bnet_rpc::Player,
    bnet_service::{self, BnetService},
    bnet_session_key::session_key,
    catalog::ItemDb,
    collection::Collection,
    game_content::MapCatalog,
    game_service::{AiPolicyStatus, AiReloadReport, GameService},
    jam_codec::{Fields, Schemas, Value},
    lobby_arcade::Arcade,
    lobby_celebrations::Celebrations,
    lobby_chat::{self, ChatRequest},
    lobby_login::SIGNED_IN_ELSEWHERE,
    lobby_lootbox::LootBoxEngine,
    lobby_menu::{MenuHero, extra_preload_themes},
    lobby_player_messages::{self as player},
    lobby_presence::{PRO_ACCOUNT_BITS, Presence},
    lobby_ranked::Ranked,
    lobby_session::{LobbySession, LoginContent, LoginRequest, PreparedLogin, SoloLoginParty},
    lobby_transport::{LobbyMessage, LobbyTransport},
    match_handoff::{
        LobbySeat, general_channel, join_chat_channel, leave_chat_channel, match_channel,
    },
    queue_catalog::QueueCatalog,
    retail_templates::RetailTemplates,
    runtime::{BNET_DESCRIPTORS, check_practice_runtime},
    scene_assets::{PreparedScene, SceneAssets},
    service_tcp::{PeerStream, PeerWorkers, accept},
};

#[cfg(feature = "inspector")]
use crate::debug_http::{ControlHandler, DebugHttp, HostConsoleHandler, InspectorOptions};
use crate::server::router::{Opcode, dump_lobby_message};

const MAX_LOBBY_PEERS: usize = 32;
const ACCEPT_POLL: Duration = Duration::from_millis(10);
const CHAT_QUEUE_LIMIT: usize = 64;
const CHAT_FEATURE_RETRIES: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(10)];

#[cfg(feature = "inspector")]
pub(crate) struct InspectorSceneGeometry(pub crate::debug_geometry::DebugGeometry);

#[cfg(feature = "inspector")]
impl orpheus_inspector::InspectorGeometry for InspectorSceneGeometry {
    fn initial_view_json(&self) -> io::Result<Vec<u8>> {
        self.0.initial_view_json()
    }

    fn region_view_json(&self, center: [f64; 3], half_extent: f64) -> Option<io::Result<Vec<u8>>> {
        self.0.region_view_json(center, half_extent)
    }

    fn collision_compare_json(
        &self,
        origin: [f64; 3],
        direction: [f64; 3],
        length: f64,
        mask: Option<u16>,
        radius: f32,
        top: f32,
    ) -> Option<io::Result<Vec<u8>>> {
        self.0
            .collision_compare_json(origin, direction, length, mask, radius, top)
    }
}

pub struct ServerConfig {
    pub runtime: PathBuf,
    pub data: PathBuf,
    /// Local private IPv4 or loopback address for lobby, game, stall and RPC.
    pub host: Ipv4Addr,
    /// Allow `0.0.0.0` (`Ipv4Addr::UNSPECIFIED`) bind (enabled for `orpheus host`).
    pub allow_wildcard_bind: bool,
    /// Optional public IPv4 or hostname advertised in `20600` game handoffs for non-LAN peers.
    pub game_host: Option<String>,
    pub account: Option<String>,
    pub second_account: Option<String>,
    pub lobby_port: u16,
    pub game_port: u16,
    pub stall_port: u16,
    pub rpc_port: u16,
    pub second_rpc_port: u16,
    pub debug_port: Option<u16>,
    pub debug_control: bool,
    pub gm_events: bool,
    pub junkenstein_validation: Option<PathBuf>,
    pub ai_script: Option<PathBuf>,
    pub workshop_script: Option<PathBuf>,
    pub mod_script: Option<PathBuf>,
    pub mod_scripts: Vec<PathBuf>,
}

impl ServerConfig {
    pub fn new(runtime: PathBuf, data: PathBuf) -> Self {
        Self {
            runtime,
            data,
            host: Ipv4Addr::LOCALHOST,
            allow_wildcard_bind: false,
            game_host: None,
            account: None,
            second_account: None,
            lobby_port: 3724,
            game_port: 3730,
            stall_port: bnet_service::STALL_PORT,
            rpc_port: bnet_service::RPC_PORT,
            second_rpc_port: bnet_service::SECOND_RPC_PORT,
            debug_port: None,
            debug_control: false,
            gm_events: false,
            junkenstein_validation: None,
            ai_script: None,
            workshop_script: None,
            mod_script: None,
            mod_scripts: Vec::new(),
        }
    }
}

pub struct Server {
    lobby_addr: SocketAddrV4,
    game_addr: SocketAddr,
    stop_lobby: mpsc::Sender<()>,
    lobby: Option<JoinHandle<io::Result<()>>>,
    bnet: BnetService,
    second_bnet: Option<BnetService>,
    game: Option<Arc<GameService>>,
    ai_script: Option<PathBuf>,
    #[cfg(feature = "lua-mods")]
    mod_host: Option<Arc<Mutex<crate::mod_script::ModHost>>>,
    #[cfg(feature = "inspector")]
    debug: Option<DebugHttp>,
}

impl Server {
    /// Validate the data before starting the configured-interface listeners.
    /// This entry point serves the base graph bundle and contains no client
    /// launcher.
    pub fn start(config: ServerConfig) -> io::Result<Self> {
        check_server_bind_host(config.host, config.allow_wildcard_bind)?;
        let public_game_host = match config.game_host.as_deref() {
            Some(raw) => validate_game_host(raw)?,
            None => String::new(),
        };
        #[cfg(not(feature = "lua-debug"))]
        if config.ai_script.is_some() {
            return Err(crate::game_service::lua_debug_required());
        }
        #[cfg(not(feature = "lua-mods"))]
        if config.mod_script.is_some() || !config.mod_scripts.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "--mod-script requires a build with --features lua-mods",
            ));
        }
        if config.debug_port.is_some() && !cfg!(feature = "inspector") {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "--debug-port requires a build with --features inspector",
            ));
        }
        if config.debug_control && !cfg!(feature = "inspector") {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "--debug-control requires a build with --features inspector",
            ));
        }
        if config.debug_control && config.debug_port.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "--debug-control requires --debug-port",
            ));
        }
        if config.gm_events && config.debug_port.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "--gm-events requires --debug-port",
            ));
        }
        check_practice_runtime(&config.runtime)?;
        let data = config.runtime.join("data");
        let signing_key = fs::read(data.join("lobby_state_blob.key"))?
            .try_into()
            .map_err(|_| invalid("lobby signing input must be 64 bytes"))?;
        let schemas = Schemas::load(data.join("schemas_174.json")).map_err(invalid)?;
        let game_schemas =
            Arc::new(Schemas::load(data.join("game_schemas_174.json")).map_err(invalid)?);
        let templates = RetailTemplates::load(data.join("retail_templates.json"))?;
        let items = Arc::new(ItemDb::load(&data)?);
        let collection = Collection::new(&templates, Arc::clone(&items))?;
        let presence = Presence::new(&templates)?;
        let ranked = Ranked::new(&templates)?;
        let arcade = Arcade::load(data.join("arcade_cards_174.json"), &templates)?;
        let queues = QueueCatalog::load(data.join("game_queues_174.json"))?;
        let modes_path = data.join("game_modes_174.json");
        let modes = if modes_path.is_file() {
            orpheus_content::game_modes::GameModeCatalog::load(modes_path)?
        } else {
            orpheus_core::log_warn!(
                "server",
                "missing {}; custom-room mode names will use hex GUIDs",
                modes_path.display()
            );
            orpheus_content::game_modes::GameModeCatalog::default()
        };
        let celebrations = Celebrations::load(&data, &templates)?;
        let published_events = Arc::new(PublishedEvents::load(&config.data)?);
        let lootbox = LootBoxEngine::new(&collection);
        let extra_skins = extra_preload_themes(&items).collect();
        let mut assets = SceneAssets::load(&config.runtime)?;
        if let Some(path) = &config.junkenstein_validation {
            assets.set_junkenstein_validation(
                crate::pve_encounter::validation::JunkensteinValidation::load(path)?,
            );
        }
        if config.debug_port.is_some() {
            assets.enable_contact_trace();
        }
        let maps = MapCatalog::load(data.join("game_maps_174.json"))?;
        let workshop_names = Arc::new(workshop_scripts::load_names(&data)?);
        let practice_map = maps.practice_launch_map();
        let scene = assets.prepare(practice_map)?;
        if !scene.movement_ready() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the native Practice Range requires the base graph bundle",
            ));
        }
        let protocol =
            Arc::new(Protocol::load(config.runtime.join(BNET_DESCRIPTORS)).map_err(invalid)?);
        let template = config.data.join("profile.json");
        let accounts = Arc::new(Accounts::new(config.data.join("profiles"), &template)?);
        let local = local_account(
            &accounts,
            &config.data,
            &template,
            config.account.as_deref(),
        )?;
        let second_account = config
            .second_account
            .as_deref()
            .map(|name| {
                session_key(name.trim())?;
                local_account(&accounts, &config.data, &template, Some(name))
            })
            .transpose()?;
        if let Some(second) = &second_account {
            session_key(&local.name)?;
            if second.account_lo == local.account_lo {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the two local clients must use different accounts",
                ));
            }
        }
        let listener = TcpListener::bind(addr(config.host, config.lobby_port))?;
        listener.set_nonblocking(true)?;
        let SocketAddr::V4(lobby_addr) = listener.local_addr()? else {
            unreachable!("IPv4 lobby bind")
        };
        #[cfg(feature = "inspector")]
        let game = Arc::new(GameService::bind_with_options(
            addr(config.host, config.game_port).into(),
            game_schemas,
            config.debug_port.is_some(),
            config.debug_control,
        )?);
        #[cfg(not(feature = "inspector"))]
        let game = Arc::new(GameService::bind_with_timing(
            addr(config.host, config.game_port).into(),
            game_schemas,
            config.debug_port.is_some(),
        )?);
        if let Some(path) = &config.ai_script {
            let report = game.reload_ai_script_file(path)?;
            orpheus_core::log_info!(
                "ai",
                "loaded {} (abi v{}, gen {}, sha256 {})",
                path.display(),
                report.abi_version,
                report.generation,
                report.digest
            );
        }
        let game_addr = game.local_addr();
        let career_accounts = Arc::clone(&accounts);
        game.set_career_recorder(Arc::new(move |player_name, record| {
            if let Ok(account) = career_accounts.get(player_name) {
                if let Err(error) = account.record_career_match(record) {
                    orpheus_core::log_warn!(
                        "career",
                        "failed to persist match for {player_name}: {error}"
                    );
                }
            }
        }))?;
        let bnet = BnetService::start(
            addr(config.host, config.stall_port),
            addr(config.host, config.rpc_port),
            lobby_addr,
            Arc::clone(&protocol),
            account_player(Arc::clone(&local)),
        )?;
        let second_bnet = second_account
            .map(|account| {
                BnetService::start_rpc(
                    addr(config.host, config.second_rpc_port),
                    lobby_addr,
                    protocol,
                    account_player(account),
                )
            })
            .transpose()?;
        if let Some(path) = &config.workshop_script {
            let program = workshop_scripts::read_script(path, &workshop_names)?;
            orpheus_core::log_info!(
                "workshop",
                "loaded {} ({} rules)",
                path.display(),
                program.rules.len()
            );
            if let Some(summary) = program.unknown_summary_line() {
                orpheus_core::log_warn!("workshop", "{summary}");
            }
            game.set_workshop_program(Arc::new(program))?;
        }
        #[cfg(feature = "lua-mods")]
        let mod_host = {
            let mut mod_paths = config.mod_scripts.clone();
            if let Some(single) = &config.mod_script {
                if !mod_paths.contains(single) {
                    mod_paths.insert(0, single.clone());
                }
            }
            if mod_paths.is_empty() {
                None
            } else {
                let host = crate::mod_script::ModHost::from_files(&mod_paths)?;
                let status = host.status(false);
                orpheus_core::log_info!(
                    "mod",
                    "loaded {} ({} script(s), abi v{}, gen {}, sha256 {})",
                    status.name,
                    host.len(),
                    status.abi_version,
                    status.generation,
                    status.digest
                );
                let host = Arc::new(Mutex::new(host));
                game.set_mod_host(Arc::clone(&host))?;
                Some(host)
            }
        };
        #[cfg(feature = "inspector")]
        let lobby_cell: Arc<std::sync::OnceLock<Arc<Lobby>>> = Arc::new(std::sync::OnceLock::new());
        #[cfg(feature = "inspector")]
        let debug = if let Some(port) = config.debug_port {
            const MAX_LINK_DIAGNOSTICS: usize = 16;
            for (index, link) in assets
                .graphs()
                .dangling_links()
                .take(MAX_LINK_DIAGNOSTICS + 1)
                .enumerate()
            {
                if index == MAX_LINK_DIAGNOSTICS {
                    orpheus_core::log_warn!("script", "additional dangling links omitted");
                    break;
                }
                let plug: String = link.plug.chars().take(128).collect();
                orpheus_core::log_warn!(
                    "script",
                    "graph {} node {} plug {:?} link {} points to absent node {}",
                    link.graph,
                    link.source,
                    plug,
                    link.link_index,
                    link.target
                );
            }
            let graphs = assets.graphs();
            let (client_only, plain_states) = graphs
                .graph_indexes()
                .filter_map(|index| graphs.graph(index))
                .flat_map(|graph| &graph.nodes)
                .fold((0, 0), |(client_only, plain_states), node| {
                    (
                        client_only + usize::from(node.client_only),
                        plain_states + usize::from(node.declares_plain_state()),
                    )
                });
            orpheus_core::log_info!("script", "{client_only} nodes declared client-only");
            orpheus_core::log_info!(
                "script",
                "{plain_states} nodes declared as authored plain states"
            );
            let geometry = InspectorSceneGeometry(scene.debug_geometry());
            let worker = Arc::clone(&game);
            let repro_worker = Arc::clone(&game);
            let mut options = InspectorOptions {
                dump_repro: Some(Box::new(move |note| repro_worker.debug_dump_repro(note))),
                ..InspectorOptions::default()
            };
            let hud_worker = Arc::clone(&game);
            options.workshop_hud = Some(Box::new(move || hud_worker.workshop_hud()));
            if config.gm_events {
                let publication = Arc::clone(&published_events);
                options.event_publication = Some(Box::new(move |event| match event {
                    Some(event) => publication.publish(event),
                    None => publication.status(),
                }));
            }
            if config.debug_control {
                let control_worker = Arc::clone(&game);
                let console_game = Arc::clone(&game);
                let console_workshop = config
                    .workshop_script
                    .clone()
                    .map(|path| (path, Arc::clone(&workshop_names)));
                #[cfg(feature = "lua-mods")]
                let console_mods = mod_host.clone();
                let control: ControlHandler =
                    Box::new(move |id, command| control_worker.debug_room_control(id, command));
                let console: HostConsoleHandler = host_console::build_handler(
                    Arc::clone(&lobby_cell),
                    console_game,
                    console_workshop,
                    #[cfg(feature = "lua-mods")]
                    console_mods,
                );
                options.room_control = Some(control);
                options.host_console = Some(console);
            }
            let actors_worker = Arc::clone(&worker);
            options.actors = Some(Box::new(move || {
                let snapshot = actors_worker.debug_actors_snapshot()?;
                serde_json::to_vec(&snapshot).map_err(io::Error::other)
            }));
            Some(DebugHttp::bind_with_options(
                port,
                geometry,
                move || worker.debug_snapshot(),
                options,
            )?)
        } else {
            None
        };
        let mut router: HashMap<Opcode, Vec<HandlerFn>> = HashMap::new();
        for entry in inventory::iter::<RouteEntry> {
            router.entry(entry.opcode).or_default().push(entry.handler);
        }
        #[cfg(debug_assertions)]
        println!("router size: {}", router.len());
        let shared = Arc::new(Lobby {
            signing_key,
            schemas,
            templates,
            collection,
            lootbox,
            presence,
            ranked,
            arcade,
            queues,
            modes,
            celebrations,
            published_events,
            extra_skins,
            assets,
            maps,
            workshop_names,
            first_scene: Mutex::new(Some(scene)),
            accounts,
            local,
            active: Mutex::new(HashMap::new()),
            social: Mutex::new(social::SocialHub::default()),
            custom_rooms: Mutex::new(CustomRooms::default()),
            game: Arc::clone(&game),
            public_game_host,
            #[cfg(feature = "lua-mods")]
            mod_host: mod_host.clone(),
            router,
        });
        {
            let lifecycle_lobby = Arc::downgrade(&shared);
            if game
                .set_seat_lifecycle_sink(Arc::new(move |event| {
                    if let Some(lobby) = lifecycle_lobby.upgrade() {
                        lobby
                            .social
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .record_lifecycle(event);
                    }
                }))
                .is_err()
            {
                // Sink installation best-effort during startup.
            }
        }
        #[cfg(feature = "inspector")]
        if lobby_cell.set(Arc::clone(&shared)).is_err() {
            // OnceLock already initialized.
        }
        let (stop_lobby, shutdown) = mpsc::channel();
        let lobby = thread::Builder::new()
            .name("orpheus-lobby".into())
            .spawn(move || serve(listener, shared, shutdown))?;
        Ok(Self {
            lobby_addr,
            game_addr,
            stop_lobby,
            lobby: Some(lobby),
            bnet,
            second_bnet,
            game: Some(game),
            ai_script: config.ai_script,
            #[cfg(feature = "lua-mods")]
            mod_host,
            #[cfg(feature = "inspector")]
            debug,
        })
    }

    pub fn lobby_addr(&self) -> SocketAddrV4 {
        self.lobby_addr
    }
    pub fn game_addr(&self) -> SocketAddr {
        self.game_addr
    }
    pub fn stall_addr(&self) -> SocketAddr {
        self.bnet.stall_addr()
    }
    pub fn rpc_addr(&self) -> SocketAddr {
        self.bnet.rpc_addr()
    }

    pub fn second_rpc_addr(&self) -> Option<SocketAddr> {
        self.second_bnet.as_ref().map(BnetService::rpc_addr)
    }

    pub fn debug_addr(&self) -> Option<SocketAddr> {
        #[cfg(feature = "inspector")]
        {
            self.debug.as_ref().map(DebugHttp::addr)
        }
        #[cfg(not(feature = "inspector"))]
        {
            None
        }
    }

    pub fn reload_ai_script(&self) -> io::Result<AiReloadReport> {
        let Some(path) = &self.ai_script else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "no AI script path configured (pass --ai-script <lua-file> or call reload_ai_script_file)",
            ));
        };
        self.reload_ai_script_file(path)
    }

    pub fn reload_ai_script_file(&self, path: &Path) -> io::Result<AiReloadReport> {
        let Some(game) = &self.game else {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "game service is not running",
            ));
        };
        game.reload_ai_script_file(path)
    }

    pub fn ai_policy_status(&self) -> io::Result<AiPolicyStatus> {
        let Some(game) = &self.game else {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "game service is not running",
            ));
        };
        game.ai_policy_status()
    }

    #[cfg(feature = "lua-mods")]
    pub fn mod_status(&self) -> Option<crate::mod_script::ModStatus> {
        self.mod_host
            .as_ref()
            .and_then(|host| host.lock().ok().map(|guard| guard.status(false)))
    }

    #[cfg(feature = "lua-mods")]
    pub fn reload_mod_script(&self) -> io::Result<Option<crate::mod_script::ModStatus>> {
        let Some(host) = &self.mod_host else {
            return Ok(None);
        };
        let mut guard = host
            .lock()
            .map_err(|_| io::Error::other("mod host mutex poisoned"))?;
        guard.reload_file().map(Some)
    }

    pub fn stop(&mut self) -> io::Result<()> {
        #[cfg(feature = "inspector")]
        let debug = self.debug.take().map_or(Ok(()), |mut debug| debug.stop());
        #[cfg(not(feature = "inspector"))]
        let debug = Ok(());
        let bnet = self.bnet.stop();
        let second_bnet = self
            .second_bnet
            .take()
            .map_or(Ok(()), |mut bnet| bnet.stop());
        let lobby = if let Some(worker) = self.lobby.take() {
            if let Err(err) = self.stop_lobby.send(()) {
                orpheus_core::log_warn!("lobby", "stop_lobby channel already closed: {err}");
            }
            worker
                .join()
                .map_err(|_| io::Error::other("lobby listener panicked"))
                .and_then(|result| result)
        } else {
            Ok(())
        };
        let game = self.game.take().map_or(Ok(()), |game| {
            Arc::try_unwrap(game)
                .map_err(|_| io::Error::other("game worker still in use"))?
                .stop()
        });
        debug.and(bnet).and(second_bnet).and(lobby).and(game)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Err(err) = self.stop() {
            orpheus_core::log_warn!("lobby", "server stop during drop failed: {err}");
        }
    }
}

fn account_player(account: Arc<Account>) -> impl Fn(SocketAddr) -> Player {
    move |_| {
        let id = u64::from(account.account_lo);
        Player {
            account: id,
            game_account: id ^ PRO_ACCOUNT_BITS,
            battle_tag: account.battle_tag(),
            name: account.name.clone(),
        }
    }
}

fn local_account(
    accounts: &Accounts,
    data: &Path,
    template: &Path,
    chosen: Option<&str>,
) -> io::Result<Arc<Account>> {
    if let Some(name) = chosen.map(str::trim) {
        if name.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty local account name",
            ));
        }
        return accounts.get(name);
    }
    let saved = accounts.all_saved()?;
    let default = match fs::read_to_string(data.join("default_account.txt")) {
        Ok(name) => name.trim().to_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    if let Some(name) = saved
        .iter()
        .find(|name| name.eq_ignore_ascii_case(&default))
        .or(saved.first())
    {
        return accounts.get(name);
    }
    accounts.get(&load_or_create_profile(template)?.player_name)
}

//cause there is not a context for the entire project.
//so, i let this struct house the lobby, lease, and so on.
pub struct LobbyCtx<'ctx, 'session> {
    lobby: &'ctx Lobby,
    lease: &'ctx mut LoginLease<'session>,
    session: &'ctx mut LobbySession<'session>,
    login: &'ctx PreparedLogin,
    wall_time: u64,
    events: &'ctx [String],
    browser_init: &'ctx mut bool,
}
pub type HandlerFn = fn(&mut LobbyCtx<'_, '_>, &LobbyMessage) -> Result<(), io::Error>;
pub struct RouteEntry {
    pub opcode: Opcode,
    pub handler: HandlerFn,
}
inventory::collect!(RouteEntry);

struct Lobby {
    signing_key: [u8; 64],
    schemas: Schemas,
    templates: RetailTemplates,
    collection: Collection,
    lootbox: LootBoxEngine,
    presence: Presence,
    ranked: Ranked,
    arcade: Arcade,
    queues: QueueCatalog,
    modes: orpheus_content::game_modes::GameModeCatalog,
    celebrations: Celebrations,
    published_events: Arc<PublishedEvents>,
    extra_skins: Vec<u64>,
    assets: SceneAssets,
    maps: MapCatalog,
    workshop_names: Arc<orpheus_workshop::ScriptNames>,
    first_scene: Mutex<Option<PreparedScene>>,
    accounts: Arc<Accounts>,
    local: Arc<Account>,
    active: Mutex<HashMap<u32, ActiveLobbyPeer>>,
    social: Mutex<social::SocialHub>,
    custom_rooms: Mutex<CustomRooms>,
    game: Arc<GameService>,
    public_game_host: String,
    #[cfg(feature = "lua-mods")]
    mod_host: Option<Arc<Mutex<crate::mod_script::ModHost>>>,
    router: HashMap<Opcode, Vec<HandlerFn>>,
}

impl Lobby {
    pub(super) fn game_host_for(&self, reached: Ipv4Addr, peer: Ipv4Addr) -> String {
        let reached_ip = if !reached.is_unspecified() {
            reached
        } else if let IpAddr::V4(ip) = self.game.local_addr().ip() {
            if !ip.is_unspecified() {
                ip
            } else {
                Ipv4Addr::LOCALHOST
            }
        } else {
            Ipv4Addr::LOCALHOST
        };
        crate::match_handoff::game_host(&self.public_game_host, reached_ip, peer)
    }
}

struct ActiveLobbyPeer {
    replaced: Arc<AtomicBool>,
    channel: Fields,
    member: Value,
    outgoing: mpsc::SyncSender<Arc<LobbyMessage>>,
    social_outgoing: mpsc::SyncSender<LobbyMessage>,
}

struct LoginLease<'a> {
    lobby: &'a Lobby,
    account: Arc<Account>,
    replaced: Arc<AtomicBool>,
    seat: Option<LobbySeat>,
    incoming: mpsc::Receiver<Arc<LobbyMessage>>,
    social_incoming: mpsc::Receiver<LobbyMessage>,
    next_seat_check: Instant,
    room_session: u64,
    room_incoming: mpsc::Receiver<RoomEvent>,
}

impl<'a> LoginLease<'a> {
    fn new(
        lobby: &'a Lobby,
        login: &PreparedLogin,
        wall_time: u64,
        reached_ip: Ipv4Addr,
        peer_ip: Ipv4Addr,
    ) -> Self {
        let replaced = Arc::new(AtomicBool::new(false));
        let account = &login.account;
        let identity = login.identity;
        let card = {
            let profile = account.profile();
            player::record(
                &profile,
                identity,
                lobby.collection.portrait_frame(&profile),
                wall_time,
            )
        };
        let (outgoing, incoming) = mpsc::sync_channel(CHAT_QUEUE_LIMIT);
        let (social_outgoing, social_incoming) = mpsc::sync_channel(CHAT_QUEUE_LIMIT * 2);
        let peer = ActiveLobbyPeer {
            replaced: Arc::clone(&replaced),
            channel: general_channel(),
            member: lobby_chat::member(card.clone()),
            outgoing,
            social_outgoing,
        };
        {
            let mut active = lobby.active.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(previous) = active.insert(account.account_lo, peer) {
                previous.replaced.store(true, Ordering::Release);
            }
            account.set_status(1);
        }
        let (room_outgoing, room_incoming) = mpsc::sync_channel(CHAT_QUEUE_LIMIT);
        lobby
            .custom_rooms
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .register(RoomPeer {
                login: PreparedLogin {
                    account: Arc::clone(account),
                    identity,
                    tournament: login.tournament,
                },
                card,
                can_transfer: false,
                reached_ip,
                peer_ip,
                outgoing: room_outgoing,
                replaced: Arc::clone(&replaced),
            });
        Self {
            lobby,
            account: Arc::clone(account),
            replaced,
            seat: None,
            incoming,
            social_incoming,
            next_seat_check: Instant::now(),
            room_session: identity.session[0],
            room_incoming,
        }
    }

    fn current(&self) -> bool {
        !self.replaced.load(Ordering::Acquire)
    }

    fn channel(&self) -> Fields {
        self.seat
            .as_ref()
            .map_or_else(general_channel, |seat| match_channel(seat.handoff.match_id))
    }

    fn set_seat(&mut self, seat: Option<LobbySeat>) {
        self.seat = seat;
        let mut active = self.lobby.active.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(peer) = active
            .get_mut(&self.account.account_lo)
            .filter(|peer| Arc::ptr_eq(&peer.replaced, &self.replaced))
        {
            peer.channel = self.channel();
        }
    }

    fn poll_chat(&mut self, transport: &mut LobbyTransport, now: Instant) -> io::Result<()> {
        let schemas = &self.lobby.schemas;
        if let Some(seat) = self.seat.as_ref().filter(|_| now >= self.next_seat_check) {
            self.next_seat_check = now + Duration::from_millis(100);
            if !self.lobby.game.seat_exists(&seat.handoff)? {
                let old_channel = self.channel();
                self.set_seat(None);
                transport.send_message(schemas, &leave_chat_channel(old_channel))?;
                transport.send_message(schemas, &join_chat_channel(general_channel()))?;
            }
        }
        let channel = Value::Struct(self.channel());
        #[cfg(feature = "lua-mods")]
        if self.lobby.mod_host.is_some() {
            if let Some(seat) = self.seat.as_ref() {
                if let Ok(replies) = self.lobby.game.drain_mod_chat(seat.handoff.match_id) {
                    if !replies.is_empty() {
                        let ch_fields = self.channel();
                        let active = self.lobby.active.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(sender) = active.get(&self.account.account_lo) {
                            let member = sender.member.clone();
                            for reply in replies {
                                let peers =
                                    active.values().filter(|peer| peer.channel == ch_fields);
                                queue_chat(
                                    peers,
                                    lobby_chat::post(ch_fields.clone(), member.clone(), &reply, 0),
                                );
                            }
                        }
                    }
                }
            }
        }
        for message in self.incoming.try_iter().take(CHAT_QUEUE_LIMIT) {
            if message.2.get(&0x78) == Some(&channel) {
                transport.send_message(schemas, &message)?;
            }
        }
        Ok(())
    }
}

impl LoginLease<'_> {
    fn poll_custom_room(&mut self, transport: &mut LobbyTransport, now: Instant) -> io::Result<()> {
        let can_transfer = transport.wire_for(crate::match_handoff::HANDOFF).is_some();
        let auto_join = self.seat.is_none()
            && can_transfer
            && std::env::var_os("ORPHEUS_AUTO_JOIN_CUSTOM").is_some();
        {
            let mut rooms = self
                .lobby
                .custom_rooms
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            rooms.poll(self.lobby, self.room_session, can_transfer, now)?;
            if auto_join && rooms.join_first_open(self.room_session, &self.lobby.game)? {
                orpheus_core::log_info!(
                    "lobby",
                    "ORPHEUS_AUTO_JOIN_CUSTOM joined open custom room for {}",
                    self.account.name
                );
            }
        }
        let schemas = &self.lobby.schemas;
        while let Ok(event) = self.room_incoming.try_recv() {
            match event {
                RoomEvent::Messages(messages) => {
                    for message in messages.iter() {
                        transport.send_message(schemas, message)?;
                    }
                }
                RoomEvent::Enter(seat, messages) => {
                    if self.seat.is_some() {
                        transport.send_message(schemas, &leave_chat_channel(self.channel()))?;
                    }
                    self.set_seat(Some(seat));
                    for message in messages.iter() {
                        if !transport.send_message(schemas, message)?
                            && message.0 == crate::match_handoff::HANDOFF
                        {
                            return Err(invalid(
                                "the client did not announce the game handoff protocol",
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl Drop for LoginLease<'_> {
    fn drop(&mut self) {
        self.lobby
            .custom_rooms
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unregister(self.room_session, &self.lobby.game);
        if let Some(seat) = self.seat.take() {
            if let Err(err) = self.lobby.game.release_seat(&seat.handoff) {
                orpheus_core::log_warn!("lobby", "failed to release seat: {err}");
            }
        }
        let mut active = self.lobby.active.lock().unwrap_or_else(|e| e.into_inner());
        if active
            .get(&self.account.account_lo)
            .is_some_and(|current| Arc::ptr_eq(&current.replaced, &self.replaced))
        {
            active.remove(&self.account.account_lo);
            self.account.set_status(0);
            drop(active);
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            social::notify_friends_of_account(self.lobby, self.account.account_lo, false, now);
        }
    }
}

impl Lobby {
    fn chat_request(
        &self,
        lease: &LoginLease<'_>,
        request: &LobbyMessage,
        session: &mut LobbySession<'_>,
    ) -> io::Result<bool> {
        let Some((channel, request)) = ChatRequest::read(request) else {
            return Ok(false);
        };
        if let ChatRequest::Post { text, flags } = request {
            let member = {
                let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
                active
                    .get(&lease.account.account_lo)
                    .filter(|peer| Arc::ptr_eq(&peer.replaced, &lease.replaced))
                    .map(|peer| peer.member.clone())
            };
            if let Some(member) = member {
                let msg = lobby_chat::post(channel.clone(), member, text, flags);
                if social::route_party_chat(self, lease.account.account_lo, channel, msg) {
                    return Ok(true);
                }
            }
        }
        let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        let Some(sender) = active.get(&lease.account.account_lo).filter(|peer| {
            Arc::ptr_eq(&peer.replaced, &lease.replaced) && &peer.channel == channel
        }) else {
            return Ok(true);
        };
        let peers = active.values().filter(|peer| &peer.channel == channel);
        match request {
            ChatRequest::Members => {
                let members: Vec<_> = peers.map(|peer| peer.member.clone()).collect();
                drop(active);
                session.send(&lobby_chat::members(channel.clone(), members))?;
            }
            ChatRequest::Post { text, flags } => {
                queue_chat(
                    peers,
                    lobby_chat::post(channel.clone(), sender.member.clone(), text, flags),
                );
                #[cfg(feature = "lua-mods")]
                if let Some(mod_host) = &self.mod_host {
                    let sender_name = lease.account.profile().player_name.clone();
                    let sender_member = sender.member.clone();
                    let replies: Vec<String> = if let Some(seat) = lease.seat.as_ref() {
                        let match_id = seat.handoff.match_id;
                        let conn = seat.handoff.conn;
                        drop(active);
                        let replies = self
                            .game
                            .dispatch_mod_chat(match_id, conn, sender_name, text.to_owned())
                            .unwrap_or_default();
                        if !replies.is_empty() {
                            let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
                            for reply in replies {
                                let channel_peers =
                                    active.values().filter(|peer| &peer.channel == channel);
                                queue_chat(
                                    channel_peers,
                                    lobby_chat::post(
                                        channel.clone(),
                                        sender_member.clone(),
                                        &reply,
                                        0,
                                    ),
                                );
                            }
                        }
                        return Ok(true);
                    } else {
                        let ctx = crate::mod_script::ModRoomContext {
                            player_count: active.len(),
                            ..Default::default()
                        };
                        match mod_host
                            .lock()
                            .ok()
                            .map(|guard| guard.script().on_chat(&ctx, &sender_name, text))
                        {
                            Some(Ok(actions)) => actions
                                .into_iter()
                                .filter_map(|action| match action {
                                    crate::mod_script::ModAction::BroadcastChat { text }
                                    | crate::mod_script::ModAction::SendChat { text, .. }
                                    | crate::mod_script::ModAction::Announce { text } => Some(text),
                                    _ => None,
                                })
                                .collect(),
                            Some(Err(error)) => {
                                orpheus_core::log_warn!("mod", "on_chat error: {error}");
                                Vec::new()
                            }
                            None => Vec::new(),
                        }
                    };
                    for reply in replies {
                        let channel_peers = active.values().filter(|peer| &peer.channel == channel);
                        queue_chat(
                            channel_peers,
                            lobby_chat::post(channel.clone(), sender_member.clone(), &reply, 0),
                        );
                    }
                }
            }
        }
        Ok(true)
    }

    fn serve_peer(&self, stream: PeerStream, id: u32) -> io::Result<()> {
        let Some(mut session) = LobbySession::accept_peer(
            stream,
            id,
            &self.signing_key,
            &self.accounts,
            &self.schemas,
        )?
        else {
            return Ok(());
        };
        let reached_ip = session.local_ipv4();
        let peer_ip = session.peer_ipv4();
        let login = match session.prepare_login(&self.accounts, || Ok(Arc::clone(&self.local)))? {
            LoginRequest::Prepared(login) => login,
            LoginRequest::Rejected { reason } => {
                session.send_disconnect(reason)?;
                return Ok(());
            }
            LoginRequest::Disconnected => return Ok(()),
        };
        let wall_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        let (menu, members_may_invite, events) = {
            let mut profile = login.account.profile();
            profile.last_online = wall_time as i64;
            let menu = MenuHero::default().select(
                &profile,
                self.collection.heroes(),
                self.collection.items(),
            )?;
            let members = profile
                .settings
                .get("+0x10D")
                .and_then(|settings| settings.get("+0x0"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true);
            let events = self.published_events.for_profile(&profile.events)?;
            (menu, members, events)
        };
        login.account.save()?;
        let mut lease = LoginLease::new(self, &login, wall_time, reached_ip, peer_ip);
        let me_profile = { login.account.profile().clone() };
        let leaderboard_places = login_flow::compute_leaderboard_places(
            &self.accounts,
            &me_profile,
            login.identity.account_lo,
        )?;
        let messages = login.available_messages(
            &self.schemas,
            &self.templates,
            &self.collection,
            &self.presence,
            &self.ranked,
            LoginContent {
                menu_hero: menu.menu_guid,
                extra_skins: &self.extra_skins,
                wall_time,
                arcade: &self.arcade,
                celebrations: Some(&self.celebrations),
                events: &events,
                leaderboard_places: &leaderboard_places,
                solo_party: Some(SoloLoginParty {
                    id: login.identity.party_id,
                    entity: login.identity.party_entity,
                    menu_hero: menu.party_hero,
                    members_may_invite,
                }),
            },
        )?;
        for message in messages {
            if !lease.current() {
                break;
            }
            session.send(&message)?;
        }
        if lease.current() {
            for message in login_flow::post_login_messages(self, &login, &events, wall_time)? {
                session.send(&message)?;
            }
            social::notify_friends_of_account(self, login.identity.account_lo, true, wall_time);
            session.send(&join_chat_channel(general_channel()))?;
            if std::env::var_os("ORPHEUS_AUTO_PRACTICE").is_some()
                && !self.seat_is_active(&lease)?
            {
                std::thread::sleep(Duration::from_secs(2));
                let seat = launcher::launch_solo_match(
                    self,
                    &login,
                    launcher::MatchLaunchSpec::PracticeRange,
                    session.local_ipv4(),
                    session.peer_ipv4(),
                    |message| session.send(message),
                )?;
                lease.set_seat(seat);
                orpheus_core::log_info!(
                    "lobby",
                    "ORPHEUS_AUTO_PRACTICE launched Practice Range for {}",
                    login.account.name
                );
            }
        }
        let menu_start = Instant::now();
        let mut retries = CHAT_FEATURE_RETRIES.into_iter().peekable();
        let mut browser_initialized = false;
        while let Some(request) = session.receive_message_until(|transport| {
            if !lease.current() {
                return Ok(false);
            }
            let now = Instant::now();
            // On a cold launch the client can drop the permissions sent during login.
            if retries
                .peek()
                .is_some_and(|delay| now.duration_since(menu_start) >= *delay)
            {
                transport.send_message(
                    &self.schemas,
                    &(player::PERMISSIONS, 55500, player::features()),
                )?;
                retries.next();
            }
            lease.poll_chat(transport, now)?;
            lease.poll_custom_room(transport, now)?;
            social::poll_social_tick(
                self,
                login.identity.account_lo,
                &lease.social_incoming,
                transport,
                now,
                wall_time,
            )?;
            Ok(lease.current())
        })? {
            dump_lobby_message(&request);
            let raw_opcode: u64 = ((request.0 as u64) << 32) | (request.1 as u64);
            let opcode = Opcode::from_value(raw_opcode).unwrap_or(Opcode::Unknown);

            if let Some(handlers) = self.router.get(&opcode) {
                {
                    let mut ctx = LobbyCtx {
                        lobby: self,
                        lease: &mut lease,
                        session: &mut session,
                        login: &login,
                        wall_time,
                        events: &events,
                        browser_init: &mut browser_initialized,
                    };
                    for handler in handlers {
                        if let Err(err) = handler(&mut ctx, &request) {
                            log::warn!(
                                "lobby handler failed for opcode {:?}: {}",
                                opcode.name(),
                                err
                            );
                        }
                    }
                }
            } else if let Some(fallbacks) = self.router.get(&Opcode::Unknown) {
                {
                    let mut ctx = LobbyCtx {
                        lobby: self,
                        lease: &mut lease,
                        session: &mut session,
                        login: &login,
                        wall_time,
                        events: &events,
                        browser_init: &mut browser_initialized,
                    };
                    //Unknown message
                    for handler in fallbacks {
                        if let Err(err) = handler(&mut ctx, &request) {
                            log::warn!(
                                "lobby handler failed for {} {}: {}",
                                request.0,
                                request.1,
                                err
                            );
                        }
                    }
                }
            } else {
                //Unknown message and no fallback handler
                continue;
            }
        }
        if !lease.current() {
            session.send_disconnect(SIGNED_IN_ELSEWHERE)?;
        }
        Ok(())
    }

    fn seat_is_active(&self, lease: &LoginLease<'_>) -> io::Result<bool> {
        let Some(old) = &lease.seat else {
            return Ok(false);
        };
        self.game.seat_exists(&old.handoff)
    }

    fn leave_custom_room_before_launch(
        &self,
        lease: &mut LoginLease<'_>,
        session: &mut LobbySession<'_>,
    ) -> io::Result<()> {
        self.custom_rooms
            .lock()
            .expect("custom rooms")
            .leave(lease.room_session, &self.game)?;
        lease.poll_custom_room(session.transport_mut(), Instant::now())
    }
}

fn queue_chat<'a>(peers: impl Iterator<Item = &'a ActiveLobbyPeer>, message: LobbyMessage) {
    let message = Arc::new(message);
    for peer in peers {
        if let Err(err) = peer.outgoing.try_send(Arc::clone(&message)) {
            orpheus_core::log_warn!("lobby", "failed to queue chat message: {err}");
        }
    }
}

fn serve(listener: TcpListener, lobby: Arc<Lobby>, shutdown: mpsc::Receiver<()>) -> io::Result<()> {
    let mut peers = PeerWorkers::default();
    let mut id = 0u32;
    while matches!(shutdown.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        peers.reap();
        if let Some((socket, _)) = accept(&listener)? {
            if peers.len() < MAX_LOBBY_PEERS {
                id = id.wrapping_add(1);
                let lobby = Arc::clone(&lobby);
                if let Err(err) = peers.spawn("orpheus-lobby-peer", socket, move |stream| {
                    if let Err(error) = lobby.serve_peer(stream, id) {
                        if !matches!(
                            error.kind(),
                            io::ErrorKind::UnexpectedEof
                                | io::ErrorKind::ConnectionReset
                                | io::ErrorKind::ConnectionAborted
                                | io::ErrorKind::BrokenPipe
                        ) {
                            orpheus_core::log_warn!("lobby", "peer {id} error: {error}");
                        }
                    }
                }) {
                    orpheus_core::log_warn!(
                        "lobby",
                        "failed to spawn lobby peer worker {id}: {err}"
                    );
                }
            }
        } else if !matches!(
            shutdown.recv_timeout(ACCEPT_POLL),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
    Ok(())
}

fn match_id() -> io::Result<[u64; 2]> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(std::array::from_fn(|i| {
        u64::from_le_bytes(
            random[i * 8..i * 8 + 8]
                .try_into()
                .expect("8-byte match_id slice"),
        ) >> 1
    }))
}

fn addr(host: Ipv4Addr, port: u16) -> SocketAddrV4 {
    SocketAddrV4::new(host, port)
}

/// Parse a private or loopback IPv4 address for `--host`.
///
/// # Errors
/// Rejects malformed addresses and addresses outside RFC 1918 or loopback.
/// The OS checks local assignment when the server binds.
pub fn bind_host(value: &str) -> io::Result<Ipv4Addr> {
    let host: Ipv4Addr = value.trim().parse().map_err(|_| invalid_bind_host(value))?;
    check_bind_host(host)?;
    Ok(host)
}

/// Parse a private, loopback, or wildcard (`0.0.0.0`) IPv4 address for `orpheus host --host`.
pub fn bind_host_or_wildcard(value: &str) -> io::Result<Ipv4Addr> {
    let host: Ipv4Addr = value.trim().parse().map_err(|_| invalid_bind_host(value))?;
    check_server_bind_host(host, true)?;
    Ok(host)
}

pub fn validate_game_host(value: &str) -> io::Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.len() > 63
        || !trimmed.is_ascii()
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("--game-host must be a non-empty ASCII host/IP (<= 63 chars), got {value:?}"),
        ));
    }
    Ok(trimmed.to_owned())
}

fn check_server_bind_host(host: Ipv4Addr, allow_wildcard: bool) -> io::Result<()> {
    if allow_wildcard && host.is_unspecified() {
        return Ok(());
    }
    check_bind_host(host)
}

fn check_bind_host(host: Ipv4Addr) -> io::Result<()> {
    if !host.is_private() && !host.is_loopback() {
        return Err(invalid_bind_host(&host.to_string()));
    }
    Ok(())
}

fn invalid_bind_host(value: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("--host must name a concrete private or loopback IPv4 address, got {value:?}"),
    )
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}
