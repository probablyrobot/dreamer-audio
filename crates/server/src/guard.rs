//! Who may talk to the backend.
//!
//! Every request must name this backend as its host, which stops a page on
//! another site from reaching it through a DNS name that resolves to
//! loopback. A request that carries an `Origin` must come from one of the
//! backend's own pages. Everything except the pages themselves also needs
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
    State(shared): State<Arc<Shared>>,
    request: Request,
    next: Next,
) -> Response {
    let port = shared.info.port;
    let hosts = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    let headers = request.headers();

    let host = header_text(headers, header::HOST.as_str());
    if !host.is_some_and(|host| hosts.iter().any(|ours| ours == host)) {
        return refuse(
            StatusCode::FORBIDDEN,
            "wrong_host",
            "this backend answers only as localhost",
        );
    }
    if let Some(origin) = header_text(headers, header::ORIGIN.as_str()) {
        let ours = origin
            .strip_prefix("http://")
            .is_some_and(|rest| hosts.iter().any(|host| host == rest));
        if !ours {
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

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// Compares without stopping at the first difference.
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
