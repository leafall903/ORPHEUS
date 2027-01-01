//! Optional, loopback-only Web 3D Scene Viewer HTTP server and Host Console API.

#![forbid(unsafe_code)]

use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener},
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use orpheus_core::service_tcp::{PeerStream, PeerWorkers, accept};
use serde::{Deserialize, Serialize};

const ACCEPT_POLL: Duration = Duration::from_millis(1);
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_PEERS: usize = 8;
pub const MAX_REQUEST_BYTES: usize = 8192;
pub const MAX_REGION_QUERY_BYTES: usize = 128;
const MAX_COMPARE_QUERY_BYTES: usize = 256;
pub const MAX_CONTROL_BODY_BYTES: usize = 256;
pub use orpheus_core::{MAX_DEBUG_STEP_BUDGET, RoomControlCommand, RoomControlStatus};
const HTML: &str = include_str!("../assets/index.html");
const CSS: &str = include_str!("../assets/debug.css");
const SCRIPT: &str = include_str!("../assets/debug.js");

pub use control::{HostConsoleAction, HostConsoleHandler, HostConsoleReply};
pub use event_publication::EventPublicationHandler;

/// Geometry sampling and dual-collision comparison provider supplied by the
/// host server so `orpheus-inspector` stays decoupled from simulation internals.
pub trait InspectorGeometry: Send + Sync + 'static {
    fn initial_view_json(&self) -> io::Result<Vec<u8>>;
    fn region_view_json(&self, center: [f64; 3], half_extent: f64) -> Option<io::Result<Vec<u8>>>;
    fn collision_compare_json(
        &self,
        origin: [f64; 3],
        direction: [f64; 3],
        length: f64,
        mask: Option<u16>,
        radius: f32,
        top: f32,
    ) -> Option<io::Result<Vec<u8>>>;
}

type StateHandler = Box<dyn Fn() -> io::Result<Vec<u8>> + Send + Sync>;
pub type ActorsHandler = Box<dyn Fn() -> io::Result<Vec<u8>> + Send + Sync>;
pub type DumpReproHandler = Box<dyn Fn(Option<&str>) -> io::Result<Vec<u8>> + Send + Sync>;
pub type ControlHandler =
    Box<dyn Fn([u64; 2], RoomControlCommand) -> io::Result<RoomControlStatus> + Send + Sync>;
/// Supplies a compact Workshop HUD response without building inspector state.
pub type WorkshopHudHandler = Box<dyn Fn() -> io::Result<Vec<u8>> + Send + Sync>;

#[derive(Default)]
pub struct InspectorOptions {
    pub room_control: Option<ControlHandler>,
    pub host_console: Option<HostConsoleHandler>,
    pub event_publication: Option<EventPublicationHandler>,
    pub dump_repro: Option<DumpReproHandler>,
    pub actors: Option<ActorsHandler>,
    pub workshop_hud: Option<WorkshopHudHandler>,
}

pub struct DebugHttp {
    addr: SocketAddr,
    stop: mpsc::Sender<()>,
    worker: Option<JoinHandle<io::Result<()>>>,
}

impl DebugHttp {
    pub fn bind<G, S>(
        port: u16,
        geometry: G,
        state: impl Fn() -> io::Result<S> + Send + Sync + 'static,
    ) -> io::Result<Self>
    where
        G: InspectorGeometry,
        S: Serialize + 'static,
    {
        Self::bind_with_options(port, geometry, state, InspectorOptions::default())
    }

    pub fn bind_with_control<G, S>(
        port: u16,
        geometry: G,
        state: impl Fn() -> io::Result<S> + Send + Sync + 'static,
        control: impl Fn([u64; 2], RoomControlCommand) -> io::Result<RoomControlStatus>
        + Send
        + Sync
        + 'static,
    ) -> io::Result<Self>
    where
        G: InspectorGeometry,
        S: Serialize + 'static,
    {
        Self::bind_with_options(
            port,
            geometry,
            state,
            InspectorOptions {
                room_control: Some(Box::new(control)),
                ..InspectorOptions::default()
            },
        )
    }

    pub fn bind_with_host_console<G, S>(
        port: u16,
        geometry: G,
        state: impl Fn() -> io::Result<S> + Send + Sync + 'static,
        control: impl Fn([u64; 2], RoomControlCommand) -> io::Result<RoomControlStatus>
        + Send
        + Sync
        + 'static,
        host_console: impl Fn(HostConsoleAction) -> io::Result<HostConsoleReply> + Send + Sync + 'static,
    ) -> io::Result<Self>
    where
        G: InspectorGeometry,
        S: Serialize + 'static,
    {
        Self::bind_with_options(
            port,
            geometry,
            state,
            InspectorOptions {
                room_control: Some(Box::new(control)),
                host_console: Some(Box::new(host_console)),
                ..InspectorOptions::default()
            },
        )
    }

    pub fn bind_with_options<G, S>(
        port: u16,
        geometry: G,
        state: impl Fn() -> io::Result<S> + Send + Sync + 'static,
        options: InspectorOptions,
    ) -> io::Result<Self>
    where
        G: InspectorGeometry,
        S: Serialize + 'static,
    {
        let initial_geometry = geometry.initial_view_json()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let host = addr.to_string();
        let endpoint = Arc::new(Endpoint {
            origin: format!("http://{host}"),
            host,
            geometry: Box::new(geometry),
            initial_geometry,
            state: Box::new(move || serde_json::to_vec(&state()?).map_err(io::Error::other)),
            control: options.room_control,
            host_console: options.host_console,
            event_publication: options.event_publication,
            dump_repro: options.dump_repro,
            actors: options.actors,
            workshop_hud: options.workshop_hud,
        });
        let (stop, shutdown) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("debug-http".into())
            .spawn(move || serve(listener, endpoint, shutdown))?;
        Ok(Self {
            addr,
            stop,
            worker: Some(worker),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn stop(&mut self) -> io::Result<()> {
        if let Some(worker) = self.worker.take() {
            if self.stop.send(()).is_err() {
                // Worker thread already exited; join below will return its status.
            }
            worker
                .join()
                .map_err(|_| io::Error::other("debug HTTP listener thread panicked"))??;
        }
        Ok(())
    }
}

impl Drop for DebugHttp {
    fn drop(&mut self) {
        drop(self.stop());
    }
}

struct Endpoint {
    host: String,
    origin: String,
    geometry: Box<dyn InspectorGeometry>,
    initial_geometry: Vec<u8>,
    state: StateHandler,
    control: Option<ControlHandler>,
    host_console: Option<HostConsoleHandler>,
    event_publication: Option<EventPublicationHandler>,
    dump_repro: Option<DumpReproHandler>,
    actors: Option<ActorsHandler>,
    workshop_hud: Option<WorkshopHudHandler>,
}

struct ParsedHeaders {
    origin_seen: bool,
    cross_site_fetch: bool,
    content_length: Option<usize>,
    content_type_seen: bool,
    content_type_json: bool,
    keep_alive: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlRequest {
    action: String,
    steps: Option<u32>,
}

enum RoomControlRoute {
    Valid([u64; 2]),
    InvalidId,
    Other,
}

fn serve(
    listener: TcpListener,
    endpoint: Arc<Endpoint>,
    shutdown: mpsc::Receiver<()>,
) -> io::Result<()> {
    let mut peers = PeerWorkers::default();
    while matches!(shutdown.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        peers.reap();
        if peers.len() < MAX_PEERS {
            if let Some((socket, _)) = accept(&listener)? {
                let endpoint = Arc::clone(&endpoint);
                if let Err(err) = peers.spawn("debug-http-peer", socket, move |socket| {
                    if let Err(err) = serve_peer(socket, &endpoint) {
                        eprintln!("[inspector] debug-http-peer error: {err}");
                    }
                }) {
                    eprintln!("[inspector] failed to spawn debug-http-peer: {err}");
                }
                continue;
            }
        }
        if !matches!(
            shutdown.recv_timeout(ACCEPT_POLL),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
    Ok(())
}

fn serve_peer(mut socket: PeerStream, endpoint: &Endpoint) -> io::Result<()> {
    loop {
        socket.set_deadline(Some(Instant::now() + REQUEST_TIMEOUT));
        let mut buffer = [0; MAX_REQUEST_BYTES];
        let mut filled = 0_usize;
        loop {
            let read = match socket.read(&mut buffer[filled..]) {
                Ok(n) => n,
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::TimedOut
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::ConnectionAborted
                    ) =>
                {
                    return Ok(());
                }
                Err(err) => return Err(err),
            };
            if read == 0 {
                return Ok(());
            }
            let scan_start = filled.saturating_sub(3);
            filled += read;
            if buffer[scan_start..filled]
                .windows(4)
                .any(|bytes| bytes == b"\r\n\r\n")
            {
                break;
            }
            if filled == buffer.len() {
                return error_response(&mut socket, "431 Request Header Fields Too Large");
            }
        }

        let mut raw_headers = [httparse::EMPTY_HEADER; 32];
        let mut request = httparse::Request::new(&mut raw_headers);
        let body_start = match request.parse(&buffer[..filled]) {
            Ok(httparse::Status::Complete(end)) => end,
            Err(httparse::Error::TooManyHeaders) => {
                return error_response(&mut socket, "431 Request Header Fields Too Large");
            }
            _ => return error_response(&mut socket, "400 Bad Request"),
        };

        let Some(headers) = parse_headers(request.headers, endpoint) else {
            return error_response(&mut socket, "400 Bad Request");
        };
        let path = request.path.unwrap_or_default();
        let (route, query) = path
            .split_once('?')
            .map_or((path, None), |(route, query)| (route, Some(query)));

        if request.method == Some("GET")
            && route == "/api/debug/v1/actors"
            && query.is_none()
            && headers.keep_alive
            && headers.content_length.unwrap_or(0) == 0
            && body_start == filled
        {
            let Some(actors) = &endpoint.actors else {
                return error_response(&mut socket, "404 Not Found");
            };
            let Ok(body) = actors() else {
                return error_response(&mut socket, "503 Service Unavailable");
            };
            respond_keep_alive(&mut socket, "200 OK", "application/json", &body)?;
            continue;
        }

        return serve_single_request(
            &mut socket,
            endpoint,
            request.method,
            route,
            query,
            &headers,
            &buffer[body_start..filled],
        );
    }
}

fn serve_single_request(
    socket: &mut PeerStream,
    endpoint: &Endpoint,
    method: Option<&str>,
    route: &str,
    query: Option<&str>,
    headers: &ParsedHeaders,
    initial_body: &[u8],
) -> io::Result<()> {
    if event_publication::is_route(route) {
        let Some(handler) = endpoint
            .event_publication
            .as_deref()
            .filter(|_| query.is_none())
        else {
            return error_response(socket, "404 Not Found");
        };
        return event_publication::serve(socket, handler, method, route, headers, initial_body);
    }

    match method {
        Some("GET") => {
            if headers.content_length.unwrap_or(0) != 0 || !initial_body.is_empty() {
                return error_response(socket, "400 Bad Request");
            }
            if is_room_control_path(route) && query.is_none() {
                if endpoint.control.is_some() {
                    return error_response_allow(socket, "405 Method Not Allowed", Some("POST"));
                }
                return error_response(socket, "404 Not Found");
            }
            match (route, query) {
                ("/", None) => respond(
                    socket,
                    "200 OK",
                    "text/html; charset=utf-8",
                    HTML.as_bytes(),
                ),
                ("/debug.css", None) => {
                    respond(socket, "200 OK", "text/css; charset=utf-8", CSS.as_bytes())
                }
                ("/debug.js", None) => respond(
                    socket,
                    "200 OK",
                    "text/javascript; charset=utf-8",
                    SCRIPT.as_bytes(),
                ),
                ("/api/debug/v1/geometry", None) => respond(
                    socket,
                    "200 OK",
                    "application/json",
                    &endpoint.initial_geometry,
                ),
                ("/api/debug/v1/geometry", Some(query)) => {
                    let Some((center, half_extent)) = parse_geometry_region(query) else {
                        return error_response(socket, "400 Bad Request");
                    };
                    let Some(body_res) = endpoint.geometry.region_view_json(center, half_extent)
                    else {
                        return error_response(socket, "400 Bad Request");
                    };
                    let body = body_res?;
                    respond(socket, "200 OK", "application/json", &body)
                }
                ("/api/debug/v1/collision-compare", Some(query)) => {
                    let Some((origin, direction, length, mask, radius, top)) =
                        parse_collision_compare(query)
                    else {
                        return error_response(socket, "400 Bad Request");
                    };
                    let Some(body_res) = endpoint
                        .geometry
                        .collision_compare_json(origin, direction, length, mask, radius, top)
                    else {
                        return error_response(socket, "400 Bad Request");
                    };
                    let body = body_res?;
                    respond(socket, "200 OK", "application/json", &body)
                }
                ("/api/debug/v1/collision-compare", None) => {
                    error_response(socket, "400 Bad Request")
                }
                ("/api/debug/v1/state", None) => {
                    let Ok(body) = (endpoint.state)() else {
                        return error_response(socket, "503 Service Unavailable");
                    };
                    respond(socket, "200 OK", "application/json", &body)
                }
                ("/api/debug/v1/actors", None) => {
                    let Some(actors) = &endpoint.actors else {
                        return error_response(socket, "404 Not Found");
                    };
                    let Ok(body) = actors() else {
                        return error_response(socket, "503 Service Unavailable");
                    };
                    respond(socket, "200 OK", "application/json", &body)
                }
                ("/api/debug/v1/dump-repro", None) => {
                    let Some(dump_repro) = &endpoint.dump_repro else {
                        return error_response(socket, "404 Not Found");
                    };
                    let Ok(body) = dump_repro(None) else {
                        return error_response(socket, "503 Service Unavailable");
                    };
                    respond(socket, "200 OK", "application/json", &body)
                }
                ("/workshop/hud", None) => {
                    let body = match &endpoint.workshop_hud {
                        Some(handler) => match handler() {
                            Ok(body) => body,
                            Err(_) => {
                                return error_response(socket, "503 Service Unavailable");
                            }
                        },
                        None => br#"{"room":"","texts":[]}"#.to_vec(),
                    };
                    respond(socket, "200 OK", "application/json", &body)
                }
                _ => error_response(socket, "404 Not Found"),
            }
        }
        Some("POST") => {
            if route == "/debug/dump-repro" && query.is_none() {
                if headers.cross_site_fetch {
                    return error_response(socket, "403 Forbidden");
                }
                let Some(dump_repro) = &endpoint.dump_repro else {
                    return error_response(socket, "404 Not Found");
                };
                let note = if headers.content_length.unwrap_or(0) > 0 {
                    let Some(body) = read_json_post::<513>(socket, headers, initial_body)? else {
                        return Ok(());
                    };
                    let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&body) else {
                        return error_response(socket, "400 Bad Request");
                    };
                    parsed
                        .get("note")
                        .and_then(serde_json::Value::as_str)
                        .map(|s| s.chars().take(160).collect::<String>())
                } else {
                    None
                };
                let Ok(body) = dump_repro(note.as_deref()) else {
                    return error_response(socket, "503 Service Unavailable");
                };
                return respond(socket, "200 OK", "application/json", &body);
            }
            if let Some(kind) = control::parse_host_console_route(route, query) {
                let Some(console) = &endpoint.host_console else {
                    return error_response(socket, "403 Forbidden");
                };
                let Some(body) = read_json_post::<{ control::MAX_HOST_CONSOLE_BODY_BYTES + 1 }>(
                    socket,
                    headers,
                    initial_body,
                )?
                else {
                    return Ok(());
                };
                let Some(action) = control::parse_host_console_action(kind, &body) else {
                    return error_response(socket, "400 Bad Request");
                };
                return match console(action) {
                    Ok(reply) => {
                        let body = serde_json::to_vec(&reply).map_err(io::Error::other)?;
                        respond(socket, "200 OK", "application/json", &body)
                    }
                    Err(error) => {
                        let status = match error.kind() {
                            io::ErrorKind::NotFound => "404 Not Found",
                            io::ErrorKind::InvalidInput => "400 Bad Request",
                            io::ErrorKind::PermissionDenied => "403 Forbidden",
                            _ => "503 Service Unavailable",
                        };
                        error_response(socket, status)
                    }
                };
            }
            let Some(control) = &endpoint.control else {
                return error_response_allow(socket, "405 Method Not Allowed", Some("GET"));
            };
            if headers.cross_site_fetch {
                return error_response(socket, "403 Forbidden");
            }
            if is_read_only_get_route(route) {
                return error_response_allow(socket, "405 Method Not Allowed", Some("GET"));
            }
            let room_id = match parse_room_control_route(route, query) {
                RoomControlRoute::Valid(id) => id,
                RoomControlRoute::InvalidId => {
                    return error_response(socket, "400 Bad Request");
                }
                RoomControlRoute::Other => return error_response(socket, "404 Not Found"),
            };
            let Some(body) =
                read_json_post::<{ MAX_CONTROL_BODY_BYTES + 1 }>(socket, headers, initial_body)?
            else {
                return Ok(());
            };
            let Some(command) = parse_control_command(&body) else {
                return error_response(socket, "400 Bad Request");
            };
            match control(room_id, command) {
                Ok(status) => {
                    let body = serde_json::to_vec(&status).map_err(io::Error::other)?;
                    respond(socket, "200 OK", "application/json", &body)
                }
                Err(error) => {
                    let status = match error.kind() {
                        io::ErrorKind::NotFound => "404 Not Found",
                        io::ErrorKind::InvalidInput => "400 Bad Request",
                        io::ErrorKind::PermissionDenied => "403 Forbidden",
                        io::ErrorKind::WouldBlock => "429 Too Many Requests",
                        _ => "503 Service Unavailable",
                    };
                    error_response(socket, status)
                }
            }
        }
        _ => {
            if (endpoint.control.is_some() && is_room_control_path(route) && query.is_none())
                || (endpoint.host_console.is_some()
                    && control::is_host_console_path(route)
                    && query.is_none())
            {
                error_response_allow(socket, "405 Method Not Allowed", Some("POST"))
            } else {
                error_response_allow(socket, "405 Method Not Allowed", Some("GET"))
            }
        }
    }
}

/// Validate a same-origin JSON write and read its bounded body. When the
/// request is invalid, send the HTTP error and leave the handler untouched.
fn read_json_post<const N: usize>(
    socket: &mut PeerStream,
    headers: &ParsedHeaders,
    initial_body: &[u8],
) -> io::Result<Option<Vec<u8>>> {
    let bad_request = "400 Bad Request";
    let status = if headers.cross_site_fetch {
        "403 Forbidden"
    } else if !headers.origin_seen {
        bad_request
    } else if !headers.content_type_seen || !headers.content_type_json {
        "415 Unsupported Media Type"
    } else {
        match headers.content_length {
            None | Some(0) => bad_request,
            Some(length) if length >= N => "413 Payload Too Large",
            Some(length) if initial_body.len() > length => bad_request,
            Some(length) => {
                let mut body = Vec::with_capacity(length);
                body.extend_from_slice(initial_body);
                let mut chunk = [0_u8; N];
                while body.len() < length {
                    let remaining = length - body.len();
                    let read = socket.read(&mut chunk[..remaining + 1])?;
                    if read == 0 || read > remaining {
                        error_response(socket, bad_request)?;
                        return Ok(None);
                    }
                    body.extend_from_slice(&chunk[..read]);
                }
                return Ok(Some(body));
            }
        }
    };
    error_response(socket, status)?;
    Ok(None)
}

fn is_read_only_get_route(route: &str) -> bool {
    matches!(
        route,
        "/" | "/debug.css"
            | "/debug.js"
            | "/api/debug/v1/geometry"
            | "/api/debug/v1/collision-compare"
            | "/api/debug/v1/state"
            | "/api/debug/v1/actors"
    )
}

fn is_room_control_path(route: &str) -> bool {
    route
        .strip_prefix("/api/debug/v1/rooms/")
        .and_then(|rest| rest.strip_suffix("/control"))
        .is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

fn parse_room_control_route(route: &str, query: Option<&str>) -> RoomControlRoute {
    let Some(rest) = route.strip_prefix("/api/debug/v1/rooms/") else {
        return RoomControlRoute::Other;
    };
    let Some(raw) = rest.strip_suffix("/control") else {
        return RoomControlRoute::Other;
    };
    if raw.is_empty() || raw.contains('/') {
        return RoomControlRoute::Other;
    }
    if query.is_some() || raw.len() != 32 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return RoomControlRoute::InvalidId;
    }
    let Ok(hi) = u64::from_str_radix(&raw[..16], 16) else {
        return RoomControlRoute::InvalidId;
    };
    let Ok(lo) = u64::from_str_radix(&raw[16..], 16) else {
        return RoomControlRoute::InvalidId;
    };
    RoomControlRoute::Valid([hi, lo])
}

fn parse_control_command(body: &[u8]) -> Option<RoomControlCommand> {
    let parsed: ControlRequest = serde_json::from_slice(body).ok()?;
    match (parsed.action.as_str(), parsed.steps) {
        ("pause", None) => Some(RoomControlCommand::Pause),
        ("resume", None) => Some(RoomControlCommand::Resume),
        ("step", None) => Some(RoomControlCommand::Step(1)),
        ("step", Some(steps)) if (1..=MAX_DEBUG_STEP_BUDGET).contains(&steps) => {
            Some(RoomControlCommand::Step(steps))
        }
        _ => None,
    }
}

fn parse_geometry_region(query: &str) -> Option<([f64; 3], f64)> {
    if query.len() > MAX_REGION_QUERY_BYTES {
        return None;
    }
    let (mut center, mut half_extent) = (None, None);
    for parameter in query.split('&') {
        match parameter.split_once('=')? {
            ("center", value) if center.is_none() => center = Some(value),
            ("half_extent", value) if half_extent.is_none() => {
                half_extent = Some(value.parse().ok()?)
            }
            _ => return None,
        }
    }
    let mut axes = center?.split(',');
    let center = [
        axes.next()?.parse().ok()?,
        axes.next()?.parse().ok()?,
        axes.next()?.parse().ok()?,
    ];
    if axes.next().is_some() {
        return None;
    }
    Some((center, half_extent?))
}

fn parse_vec3_param(value: &str) -> Option<[f64; 3]> {
    let mut axes = value.split(',');
    let vec = [
        axes.next()?.parse().ok()?,
        axes.next()?.parse().ok()?,
        axes.next()?.parse().ok()?,
    ];
    axes.next().is_none().then_some(vec)
}

fn parse_mask_param(value: &str) -> Option<u16> {
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        u16::from_str_radix(hex, 16).ok()
    } else {
        value.parse().ok()
    }
}

type ParsedCompareQuery = ([f64; 3], [f64; 3], f64, Option<u16>, f32, f32);

fn parse_collision_compare(query: &str) -> Option<ParsedCompareQuery> {
    if query.len() > MAX_COMPARE_QUERY_BYTES {
        return None;
    }
    let (mut origin, mut direction, mut length, mut mask, mut radius, mut top) =
        (None, None, None, None, None, None);
    for parameter in query.split('&') {
        match parameter.split_once('=')? {
            ("origin", value) if origin.is_none() => origin = Some(parse_vec3_param(value)?),
            ("direction", value) if direction.is_none() => {
                direction = Some(parse_vec3_param(value)?)
            }
            ("length", value) if length.is_none() => length = Some(value.parse().ok()?),
            ("mask", value) if mask.is_none() => mask = Some(parse_mask_param(value)?),
            ("radius", value) if radius.is_none() => radius = Some(value.parse().ok()?),
            ("top", value) if top.is_none() => top = Some(value.parse().ok()?),
            _ => return None,
        }
    }
    Some((origin?, direction?, length?, mask, radius?, top?))
}

fn parse_headers(headers: &[httparse::Header<'_>], endpoint: &Endpoint) -> Option<ParsedHeaders> {
    let mut host_seen = false;
    let mut origin_seen = false;
    let mut cross_site_fetch = false;
    let mut content_length = None;
    let mut content_type_seen = false;
    let mut content_type_json = false;
    let mut keep_alive = false;
    for header in headers {
        if header.name.eq_ignore_ascii_case("host") {
            if host_seen || header.value != endpoint.host.as_bytes() {
                return None;
            }
            host_seen = true;
        } else if header.name.eq_ignore_ascii_case("origin") {
            if origin_seen || header.value != endpoint.origin.as_bytes() {
                return None;
            }
            origin_seen = true;
        } else if header.name.eq_ignore_ascii_case("sec-fetch-site") {
            let val = std::str::from_utf8(header.value).ok()?.trim();
            if !val.eq_ignore_ascii_case("same-origin") && !val.eq_ignore_ascii_case("none") {
                cross_site_fetch = true;
            }
        } else if header.name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return None;
            }
            let raw = std::str::from_utf8(header.value).ok()?;
            if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            content_length = Some(raw.parse::<usize>().ok()?);
        } else if header.name.eq_ignore_ascii_case("content-type") {
            if content_type_seen {
                return None;
            }
            content_type_seen = true;
            if let Ok(raw) = std::str::from_utf8(header.value) {
                let normalized = raw.trim().to_ascii_lowercase();
                content_type_json = matches!(
                    normalized.as_str(),
                    "application/json"
                        | "application/json; charset=utf-8"
                        | "application/json;charset=utf-8"
                );
            }
        } else if header.name.eq_ignore_ascii_case("connection") {
            if let Ok(raw) = std::str::from_utf8(header.value) {
                keep_alive = raw
                    .split(',')
                    .any(|token| token.trim().eq_ignore_ascii_case("keep-alive"));
            }
        } else if header.name.eq_ignore_ascii_case("transfer-encoding") {
            return None;
        }
    }
    if !host_seen {
        return None;
    }
    Some(ParsedHeaders {
        origin_seen,
        cross_site_fetch,
        content_length,
        content_type_seen,
        content_type_json,
        keep_alive,
    })
}

fn error_response(socket: &mut PeerStream, status: &str) -> io::Result<()> {
    let allow = if status == "405 Method Not Allowed" {
        Some("GET")
    } else {
        None
    };
    error_response_allow(socket, status, allow)
}

fn error_response_allow(
    socket: &mut PeerStream,
    status: &str,
    allow: Option<&str>,
) -> io::Result<()> {
    respond_with_allow(
        socket,
        status,
        "text/plain; charset=utf-8",
        status.as_bytes(),
        allow,
    )
}

fn respond(
    socket: &mut PeerStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    respond_with_allow(socket, status, content_type, body, None)
}

fn respond_keep_alive(
    socket: &mut PeerStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    respond_inner(socket, status, content_type, body, None, true)
}

fn respond_with_allow(
    socket: &mut PeerStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    allow: Option<&str>,
) -> io::Result<()> {
    respond_inner(socket, status, content_type, body, allow, false)
}

fn respond_inner(
    socket: &mut PeerStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    allow: Option<&str>,
    keep_alive: bool,
) -> io::Result<()> {
    let allow = match allow {
        Some("POST") => "Allow: POST\r\n",
        Some("GET") => "Allow: GET\r\n",
        Some("GET, POST") => "Allow: GET, POST\r\n",
        _ => "",
    };
    let connection = if keep_alive { "keep-alive" } else { "close" };
    let mut response = Vec::with_capacity(512 + body.len());
    write!(
        response,
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\n\
         Referrer-Policy: no-referrer\r\n\
         {allow}\
         Connection: {connection}\r\n\r\n",
        body.len(),
    )?;
    response.extend_from_slice(body);
    socket.write_all(&response)
}

mod control;
mod event_publication;

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    struct StubGeometry;
    impl InspectorGeometry for StubGeometry {
        fn initial_view_json(&self) -> io::Result<Vec<u8>> {
            Ok(br#"{"ok":true}"#.to_vec())
        }
        fn region_view_json(
            &self,
            _center: [f64; 3],
            _half_extent: f64,
        ) -> Option<io::Result<Vec<u8>>> {
            Some(Ok(br#"{"region":true}"#.to_vec()))
        }
        fn collision_compare_json(
            &self,
            _origin: [f64; 3],
            _direction: [f64; 3],
            _length: f64,
            _mask: Option<u16>,
            _radius: f32,
            _top: f32,
        ) -> Option<io::Result<Vec<u8>>> {
            Some(Ok(br#"{"compare":true}"#.to_vec()))
        }
    }

    #[test]
    fn standalone_inspector_serves_loopback_assets_and_state() {
        let mut http = DebugHttp::bind(0, StubGeometry, || Ok(serde_json::json!({"tick": 1})))
            .expect("bind inspector");
        let addr = http.addr();
        let mut stream = TcpStream::connect(addr).expect("connect");
        write!(
            stream,
            "GET /api/debug/v1/state HTTP/1.1\r\nHost: {addr}\r\n\r\n"
        )
        .expect("write");
        let mut resp = String::new();
        stream.read_to_string(&mut resp).expect("read");
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
        assert!(resp.contains(r#"{"tick":1}"#), "{resp}");
        http.stop().expect("stop");
    }

    #[test]
    fn post_debug_dump_repro_passes_note_and_enforces_5kb_budget() {
        let mut http = DebugHttp::bind_with_options(
            0,
            StubGeometry,
            || Ok(serde_json::json!({"tick": 7})),
            InspectorOptions {
                dump_repro: Some(Box::new(|note| {
                    serde_json::to_vec(&serde_json::json!({
                        "schema_version": 1,
                        "tick": 7,
                        "note": note,
                    }))
                    .map_err(io::Error::other)
                })),
                ..InspectorOptions::default()
            },
        )
        .expect("bind inspector");
        let addr = http.addr();
        let req_body = r#"{"note":"railing-test"}"#;
        let mut stream = TcpStream::connect(addr).expect("connect");
        write!(
            stream,
            "POST /debug/dump-repro HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{req_body}",
            req_body.len()
        )
        .expect("write");
        let mut resp = String::new();
        stream.read_to_string(&mut resp).expect("read");
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
        let (_, json_body) = resp.split_once("\r\n\r\n").expect("http body");
        assert!(
            json_body.len() <= 5120,
            "dump-repro exceeded 5KB budget: {}",
            json_body.len()
        );
        let parsed: serde_json::Value = serde_json::from_str(json_body).expect("valid json");
        assert_eq!(parsed["note"], "railing-test");
        http.stop().expect("stop");
    }

    #[test]
    fn get_actors_responds_in_single_fast_roundtrip() {
        let mut http = DebugHttp::bind_with_options(
            0,
            StubGeometry,
            || Ok(serde_json::json!({"tick": 1})),
            InspectorOptions {
                actors: Some(Box::new(|| {
                    Ok(br#"{"tick":1,"rooms":[],"truncated":false}"#.to_vec())
                })),
                ..InspectorOptions::default()
            },
        )
        .expect("bind inspector");
        let addr = http.addr();
        let mut samples_ms = Vec::new();
        for _ in 0..5 {
            let t0 = Instant::now();
            let mut stream = TcpStream::connect(addr).expect("connect");
            stream.set_nodelay(true).expect("nodelay");
            write!(
                stream,
                "GET /api/debug/v1/actors HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
            )
            .expect("write");
            let mut resp = String::new();
            stream.read_to_string(&mut resp).expect("read");
            samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
            assert!(resp.contains(r#""rooms":[]"#), "{resp}");
        }
        let min_ms = samples_ms.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(
            min_ms < 25.0,
            "single-write TCP_NODELAY /api/debug/v1/actors took too long (min={min_ms:.1}ms, all={samples_ms:?})"
        );
        http.stop().expect("stop");
    }

    #[test]
    fn get_actors_keep_alive_reuses_connection_under_5ms() {
        let mut http = DebugHttp::bind_with_options(
            0,
            StubGeometry,
            || Ok(serde_json::json!({"tick": 1})),
            InspectorOptions {
                actors: Some(Box::new(|| {
                    Ok(br#"{"tick":1,"rooms":[],"truncated":false}"#.to_vec())
                })),
                ..InspectorOptions::default()
            },
        )
        .expect("bind inspector");
        let addr = http.addr();
        let mut stream = TcpStream::connect(addr).expect("connect");
        stream.set_nodelay(true).expect("nodelay");
        let req = format!(
            "GET /api/debug/v1/actors HTTP/1.1\r\nHost: {addr}\r\nConnection: keep-alive\r\n\r\n"
        );
        let read_one = |s: &mut TcpStream| -> String {
            let mut buf = Vec::with_capacity(1024);
            let mut chunk = [0u8; 512];
            let head_end = loop {
                let n = s.read(&mut chunk).expect("read head");
                assert!(n > 0, "unexpected eof");
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let head = std::str::from_utf8(&buf[..head_end]).expect("utf8 head");
            let content_len = head
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().expect("len"))
                })
                .expect("content-length header");
            while buf.len() < head_end + content_len {
                let n = s.read(&mut chunk).expect("read body");
                assert!(n > 0, "unexpected body eof");
                buf.extend_from_slice(&chunk[..n]);
            }
            String::from_utf8(buf[head_end..head_end + content_len].to_vec()).expect("utf8 body")
        };
        // Warm up the peer thread once.
        stream.write_all(req.as_bytes()).expect("write warmup");
        let warmup = read_one(&mut stream);
        assert!(warmup.contains(r#""rooms":[]"#), "{warmup}");
        let start = Instant::now();
        for _ in 0..10 {
            stream.write_all(req.as_bytes()).expect("write");
            let body = read_one(&mut stream);
            assert!(body.contains(r#""rooms":[]"#), "{body}");
        }
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        assert!(
            elapsed_ms < 25.0,
            "10 keep-alive /api/debug/v1/actors requests took {elapsed_ms:.2}ms"
        );
        drop(stream);
        http.stop().expect("stop");
    }
}
