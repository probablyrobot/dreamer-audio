//! Who may talk to the backend.
//!
//! Every request must be addressed to the loopback by name (`localhost`,
//! `127.0.0.1` or `[::1]`), which stops a page on another site from
//! reaching the backend through a DNS name that resolves to loopback. The
//! port is not held to the backend's own: a forward of the port from
//! another machine (an SSH forward, or the one Dreamer makes for a host's
//! page) gives the page another port there. A request that carries an
//! `Origin` must come from the address it is itself sent to, so a page
//! served from another port is still refused. Everything except the pages themselves also needs
//! the token.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::Shared;

pub(crate) fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "error": { "code": code, "message": message } })),
    )
        .into_response()
}

/// For every route: the host and the origin.
pub(crate) async fn same_origin(
    State(_shared): State<Arc<Shared>>,
    request: Request,
    next: Next,
) -> Response {
    let headers = request.headers();

    let host = header_text(headers, header::HOST.as_str()).filter(|host| loopback(host));
    let Some(host) = host else {
        return refuse(
            StatusCode::FORBIDDEN,
            "wrong_host",
            "this backend answers only as localhost: the address must be http://localhost:PORT \
             (or 127.0.0.1), on this machine or through a forward of the port from another",
        );
    };
    if let Some(origin) = header_text(headers, header::ORIGIN.as_str()) {
        // The page that asks must be the one this request is addressed
        // to: the same name and the same port.
        if origin.strip_prefix("http://") != Some(host) {
            return refuse(
                StatusCode::FORBIDDEN,
                "wrong_origin",
                "requests from another origin are refused",
            );
        }
    }
    next.run(request).await
}

/// The subprotocol the pages' WebSocket speaks, and what its token comes
/// after in the one beside it.
pub(crate) const PROTOCOL: &str = "daudio";
const TOKEN_PROTOCOL: &str = "token.";

/// For the API and the WebSocket: the token, as `Authorization: Bearer`
/// or, where a browser cannot set that header (its `WebSocket`), as a
/// subprotocol it offers, `token.` and the token, in
/// `Sec-WebSocket-Protocol`. Always in a header: an address is written
/// into logs and shown in lists of what is running, so no token is taken
/// from one.
pub(crate) async fn token(
    State(shared): State<Arc<Shared>>,
    request: Request,
    next: Next,
) -> Response {
    let from_header = header_text(request.headers(), header::AUTHORIZATION.as_str())
        .and_then(|value| value.strip_prefix("Bearer "));
    let offered =
        header_text(request.headers(), header::SEC_WEBSOCKET_PROTOCOL.as_str()).and_then(|value| {
            value
                .split(',')
                .find_map(|protocol| protocol.trim().strip_prefix(TOKEN_PROTOCOL))
        });
    let given = from_header.or(offered);
    if !given.is_some_and(|given| same_bytes(given.as_bytes(), shared.info.token.as_bytes())) {
        return refuse(
            StatusCode::UNAUTHORIZED,
            "no_token",
            "the token is missing or wrong",
        );
    }
    next.run(request).await
}

/// Whether a `Host` is the loopback by name, with a port.
fn loopback(host: &str) -> bool {
    let Some((name, port)) = host.rsplit_once(':') else {
        return false;
    };
    matches!(name, "localhost" | "127.0.0.1" | "[::1]")
        && !port.is_empty()
        && port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// Compares without stopping at the first difference.
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
