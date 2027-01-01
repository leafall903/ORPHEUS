//! Optional loopback UI and JSON endpoint for server-wide lobby publishing.

use std::io;

use serde::{Deserialize, Serialize};

use super::{
    ParsedHeaders, PeerStream, error_response, error_response_allow, read_json_post, respond,
};

const PAGE: &str = "/gm";
const SCRIPT: &str = "/gm.js";
const EVENTS: &str = "/api/gm/v1/events";
const MAX_BODY_BYTES: usize = 256;

pub type EventPublicationHandler =
    Box<dyn Fn(Option<&str>) -> io::Result<Vec<&'static str>> + Send + Sync>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishRequest {
    event: String,
}

#[derive(Serialize)]
struct Publication {
    events: Vec<&'static str>,
}

pub(super) fn is_route(route: &str) -> bool {
    matches!(route, PAGE | SCRIPT | EVENTS)
}

pub(super) fn serve(
    socket: &mut PeerStream,
    handler: &dyn Fn(Option<&str>) -> io::Result<Vec<&'static str>>,
    method: Option<&str>,
    route: &str,
    headers: &ParsedHeaders,
    initial_body: &[u8],
) -> io::Result<()> {
    let event = match (method, route) {
        (Some("GET"), _)
            if headers.content_length.unwrap_or(0) != 0 || !initial_body.is_empty() =>
        {
            return error_response(socket, "400 Bad Request");
        }
        (Some("GET"), PAGE) => {
            return respond(
                socket,
                "200 OK",
                "text/html; charset=utf-8",
                include_bytes!("../assets/gm.html"),
            );
        }
        (Some("GET"), SCRIPT) => {
            return respond(
                socket,
                "200 OK",
                "text/javascript; charset=utf-8",
                include_bytes!("../assets/gm.js"),
            );
        }
        (Some("GET"), EVENTS) => None,
        (Some("POST"), EVENTS) => {
            let Some(body) =
                read_json_post::<{ MAX_BODY_BYTES + 1 }>(socket, headers, initial_body)?
            else {
                return Ok(());
            };
            let Ok(command) = serde_json::from_slice::<PublishRequest>(&body) else {
                return error_response(socket, "400 Bad Request");
            };
            Some(command.event)
        }
        (_, EVENTS) => {
            return error_response_allow(socket, "405 Method Not Allowed", Some("GET, POST"));
        }
        _ => return error_response_allow(socket, "405 Method Not Allowed", Some("GET")),
    };
    match handler(event.as_deref()) {
        Ok(events) => {
            let body = serde_json::to_vec(&Publication { events }).map_err(io::Error::other)?;
            respond(socket, "200 OK", "application/json", &body)
        }
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
            error_response(socket, "400 Bad Request")
        }
        Err(_) => error_response(socket, "503 Service Unavailable"),
    }
}
