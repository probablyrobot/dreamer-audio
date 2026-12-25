//! The routes.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use daudio_core::{Event, ProjectOp, ProjectOpResult, ProjectPath};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use crate::guard::{self, refuse};
use crate::projects::{self, ProjectError};
use crate::{Shared, wait_for_stop};

pub(crate) fn router(shared: Arc<Shared>) -> Router {
    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/state", get(state))
        .route("/api/projects", get(projects))
        .route("/api/projects/op", post(project_op))
        .route("/api/project/select", post(select_project))
        .route("/api/search", get(search))
        .route("/api/symbols", get(symbols))
        .route("/api/ui/{key}", get(ui_state).post(set_ui_state))
        .route("/api/versions", get(versions))
        .route("/api/versions/refresh", post(versions_refresh))
        .route("/api/shutdown", post(shutdown))
        .route("/ws", get(events))
        .route_layer(middleware::from_fn_with_state(shared.clone(), guard::token));

    Router::new()
        .merge(api)
        .fallback(page)
        .layer(middleware::from_fn_with_state(
            shared.clone(),
            guard::same_origin,
        ))
        .with_state(shared)
}

async fn page(State(shared): State<Arc<Shared>>, request: Request) -> Response {
    if request.uri().path().starts_with("/api/") {
        return refuse(StatusCode::NOT_FOUND, "not_found", "no such request");
    }
    shared.web.respond(request.uri().path()).await
}

async fn health(State(shared): State<Arc<Shared>>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "version": shared.info.version,
        "pid": shared.info.pid,
        "projects": shared.info.projects,
        "connections": shared.connections.load(Ordering::Relaxed),
    }))
}

async fn state(State(shared): State<Arc<Shared>>) -> Json<Value> {
    Json(json!({
        "version": shared.info.version,
        "projects_root": shared.info.projects,
        "project": shared.selected(),
    }))
}

/// The projects as a tree, the selected one, and the templates a new one
/// can start from.
async fn projects(State(shared): State<Arc<Shared>>) -> Result<Json<Value>, Response> {
    let tree = shared.store.tree().map_err(|error| {
        refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "io",
            &format!("cannot read the projects: {error}"),
        )
    })?;
    Ok(Json(json!({
        "tree": tree,
        "selected": shared.selected(),
        "templates": projects::templates(),
    })))
}

fn project_error(error: &ProjectError) -> Response {
    let status = match error {
        ProjectError::NotFound(_) => StatusCode::NOT_FOUND,
        ProjectError::Exists(_) => StatusCode::CONFLICT,
        ProjectError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    };
    refuse(status, error.code(), &error.to_string())
}

/// One change to the tree: see `ProjectOp`.
async fn project_op(
    State(shared): State<Arc<Shared>>,
    Json(op): Json<ProjectOp>,
) -> Result<Json<ProjectOpResult>, Response> {
    let (result, effect) = shared
        .store
        .apply(&op)
        .map_err(|error| project_error(&error))?;
    shared.tree_changed(&effect);
    Ok(Json(result))
}

#[derive(Deserialize)]
struct Select {
    /// The project to select, or `null` for none.
    project: Option<ProjectPath>,
}

async fn select_project(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Select>,
) -> Result<Json<Value>, Response> {
    if let Some(path) = &body.project {
        shared
            .store
            .must_be_project(path)
            .map_err(|error| project_error(&error))?;
    }
    shared.select(body.project.clone());
    Ok(Json(json!({ "project": body.project })))
}

/// The symbol library, with the sizes everything is drawn at.
async fn symbols() -> Json<Value> {
    use daudio_core::symbol;
    Json(json!({
        "stroke": symbol::STROKE,
        "reference_text": symbol::REFERENCE_TEXT,
        "value_text": symbol::VALUE_TEXT,
        "rotations": symbol::ROTATIONS,
        "symbols": symbol::library(),
    }))
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
}

/// Projects whose name, notes or parts have every word of `q`, best first.
async fn search(
    State(shared): State<Arc<Shared>>,
    Query(search): Query<Search>,
) -> Result<Json<Value>, Response> {
    let hits = shared
        .database
        .lock()
        .expect("database lock")
        .search(&search.q, 50)
        .map_err(|error| {
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database",
                &error.to_string(),
            )
        })?;
    Ok(Json(json!({ "hits": hits })))
}

/// What a pane remembers between runs, such as which folders are closed:
/// one small JSON value per key, in the repository's `.cache/`, which is
/// not versioned. Nothing depends on it being there.
fn ui_file(shared: &Shared, key: &str) -> Result<std::path::PathBuf, Response> {
    let plain = !key.is_empty()
        && key.len() <= 40
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !plain {
        return Err(refuse(
            StatusCode::BAD_REQUEST,
            "bad_key",
            "a key is lower-case letters, digits and `-`",
        ));
    }
    let directory = shared.store.repository().cache_dir().join("ui");
    Ok(directory.join(format!("{key}.json")))
}

async fn ui_state(
    State(shared): State<Arc<Shared>>,
    Path(key): Path<String>,
) -> Result<Json<Value>, Response> {
    let file = ui_file(&shared, &key)?;
    let value = std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null);
    Ok(Json(json!({ "value": value })))
}

async fn set_ui_state(
    State(shared): State<Arc<Shared>>,
    Path(key): Path<String>,
    Json(value): Json<Value>,
) -> Result<Json<Value>, Response> {
    let file = ui_file(&shared, &key)?;
    let text = value.to_string();
    if text.len() > 64 * 1024 {
        return Err(refuse(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "a pane remembers at most 64 KiB",
        ));
    }
    let write = || -> std::io::Result<()> {
        let directory = file.parent().expect("in a directory");
        std::fs::create_dir_all(directory)?;
        // Whole or not at all: written beside it, then moved over it.
        let partial = file.with_extension("json.partial");
        std::fs::write(&partial, &text)?;
        std::fs::rename(&partial, &file)
    };
    write().map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &error.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

/// The branch, the remote and how far apart they are, and what changed
/// since the last commit, by project.
async fn versions(State(shared): State<Arc<Shared>>) -> Result<Json<Value>, Response> {
    let versions = shared.versions.clone();
    let status = tokio::task::spawn_blocking(move || versions.status())
        .await
        .map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &error.to_string()))?
        .map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "git", &error.to_string()))?;
    Ok(Json(json!(status)))
}

/// Something outside the backend made a commit or exchanged commits: the
/// command line does, the backend itself never.
async fn versions_refresh(State(shared): State<Arc<Shared>>) -> Json<Value> {
    shared.emit(Event::VersionsChanged);
    Json(json!({ "ok": true }))
}

async fn shutdown(State(shared): State<Arc<Shared>>) -> Json<Value> {
    let _ = shared.stop.send(true);
    Json(json!({ "ok": true }))
}

async fn events(State(shared): State<Arc<Shared>>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| async move {
        shared.connections.fetch_add(1, Ordering::Relaxed);
        event_stream(socket, &shared).await;
        shared.connections.fetch_sub(1, Ordering::Relaxed);
    })
}

/// One connection: `hello` with what is true now, then every event as it
/// happens, until either side goes away.
async fn event_stream(mut socket: WebSocket, shared: &Shared) {
    // Subscribe before reading the state, so nothing falls between them.
    let mut events = shared.events.subscribe();
    let hello = Event::Hello {
        version: shared.info.version.clone(),
        project: shared.selected(),
    };
    if send(&mut socket, &hello).await.is_err() {
        return;
    }
    let stop = wait_for_stop(shared.stop.subscribe());
    tokio::pin!(stop);
    loop {
        tokio::select! {
            () = &mut stop => break,
            event = events.recv() => match event {
                Ok(event) => {
                    if send(&mut socket, &event).await.is_err() {
                        break;
                    }
                }
                // A connection too slow to keep up is closed; the page
                // reconnects and starts again from `hello`.
                Err(RecvError::Lagged(_) | RecvError::Closed) => break,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
        }
    }
    let _ = socket.send(Message::Close(None)).await;
}

async fn send(socket: &mut WebSocket, event: &Event) -> Result<(), axum::Error> {
    let text = serde_json::to_string(event).expect("events serialize");
    socket.send(Message::Text(text.into())).await
}
