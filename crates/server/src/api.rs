//! The routes.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use daudio_core::Event;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use crate::guard::{self, refuse};
use crate::{Shared, wait_for_stop};

pub(crate) fn router(shared: Arc<Shared>) -> Router {
    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/state", get(state))
        .route("/api/projects", get(projects))
        .route("/api/project/select", post(select_project))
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

/// The projects: for now, the folders of the projects repository.
async fn projects(State(shared): State<Arc<Shared>>) -> Result<Json<Value>, Response> {
    let names = project_names(&shared).map_err(|error| {
        refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "unreadable",
            &format!("cannot read the projects repository: {error}"),
        )
    })?;
    Ok(Json(json!({
        "projects": names.iter().map(|name| json!({ "name": name })).collect::<Vec<_>>(),
        "selected": shared.selected(),
    })))
}

fn project_names(shared: &Shared) -> std::io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&shared.projects)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() && !name.starts_with('.') {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

#[derive(Deserialize)]
struct Select {
    /// The project to select, or `null` for none.
    project: Option<String>,
}

async fn select_project(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Select>,
) -> Result<Json<Value>, Response> {
    if let Some(name) = &body.project {
        let known = project_names(&shared).is_ok_and(|names| names.contains(name));
        if !known {
            return Err(refuse(
                StatusCode::NOT_FOUND,
                "no_such_project",
                &format!("there is no project named {name:?}"),
            ));
        }
    }
    *shared.selected.lock().expect("selection lock") = body.project.clone();
    shared.emit(Event::ProjectSelected {
        project: body.project.clone(),
    });
    Ok(Json(json!({ "project": body.project })))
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
