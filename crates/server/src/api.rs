//! The routes.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use daudio_core::circuit::{Arrangement, Circuit, CircuitOp};
use daudio_core::scene::{self, Scene};
use daudio_core::{Event, ProjectOp, ProjectOpResult, ProjectPath};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;

use crate::circuits::{self, EditError};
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
        .route("/api/circuit", get(circuit))
        .route("/api/circuit/show", post(show))
        .route("/api/circuit/highlight", post(highlight))
        .route("/api/bom", get(bom_of))
        .route("/api/bom/export", get(bom_export))
        .route("/api/bom/edit", post(bom_edit))
        .route("/api/build", get(build_of))
        .route("/api/build/edit", post(build_edit))
        .route("/api/build/units", get(build_units))
        .route("/api/build/unit", post(build_unit))
        .route("/api/buying", get(buying_of))
        .route("/api/buying/basket", get(buying_basket))
        .route("/api/buying/shelf", get(buying_shelf))
        .route("/api/buying/offer", post(buying_offer))
        .route("/api/buying/offer/remove", post(buying_offer_remove))
        .route("/api/buying/seller", post(buying_seller))
        .route("/api/buying/seller/remove", post(buying_seller_remove))
        .route("/api/buying/sellers/seed", post(buying_sellers_seed))
        .route("/api/buying/place", post(buying_place))
        .route("/api/circuit/edit", post(edit_circuit))
        .route("/api/circuit/undo", post(undo_circuit))
        .route("/api/circuit/redo", post(redo_circuit))
        .route("/api/circuit/summary", get(circuit_summary))
        .route("/api/board", get(board_view))
        .route("/api/enclosure", get(enclosure_view))
        .route("/api/board/start", post(board_start))
        .route("/api/board/edit", post(board_edit))
        .route("/api/board/footprints", get(board_footprints))
        .route("/api/controls", get(controls).post(controls_change))
        .route("/api/enclosure/solid", get(enclosure_solid))
        .route("/api/enclosure/look", post(enclosure_look))
        .route("/api/enclosure/candidate", get(enclosure_candidate))
        .route("/api/enclosure/edit", post(enclosure_edit))
        .route("/api/chassis", get(chassis_view))
        .route("/api/sim/run", post(sim_run))
        .route("/api/sim/cancel", post(sim_cancel))
        .route("/api/sim/generator", get(sim_generator))
        .route("/api/sim/signal", post(sim_signal))
        .route("/api/sim/runs", get(sim_runs))
        .route("/api/play", get(play_state).post(play_change))
        .route("/api/play/heard", post(play_heard))
        .route("/api/play/sound", get(play_sound))
        .route("/api/live", get(live_state).post(live_change))
        .route("/api/live/model", get(live_model))
        .route("/api/live/stand", get(live_stand))
        .route("/api/live/made", get(live_made_of))
        .route("/api/live/input", get(live_input))
        .route("/api/live/heard", post(live_heard))
        .route(
            "/api/live/kept",
            post(live_kept).layer(axum::extract::DefaultBodyLimit::max(KEPT_LIMIT)),
        )
        .route("/api/live/check", get(live_check))
        .route("/api/live/spread", post(live_spread))
        .route("/api/sim/report", get(sim_report))
        .route("/api/models", get(models_list))
        .route("/api/models/import", post(models_import))
        .route("/api/models/remove", post(models_remove))
        .route("/api/parts", get(parts_list))
        .route("/api/parts/search", post(parts_search))
        .route("/api/parts/add", post(parts_add))
        .route("/api/parts/seed", post(parts_seed))
        .route("/api/parts/edit", post(parts_edit))
        .route("/api/parts/remove", post(parts_remove))
        .route("/api/parts/live", post(parts_live))
        .route("/api/refs", get(refs_linked))
        .route("/api/refs/add", post(refs_add))
        .route("/api/refs/remove", post(refs_remove))
        .route("/api/measure", post(measure_run))
        .route("/api/measure/history", get(measure_history))
        .route("/api/sounds", get(sounds_list))
        .route("/api/sounds/picture", get(sounds_picture))
        .route("/api/sounds/add", post(sounds_add))
        .route(
            "/api/sounds/drop",
            post(sounds_drop).layer(axum::extract::DefaultBodyLimit::max(DROP_LIMIT)),
        )
        .route("/api/sounds/make", post(sounds_make))
        .route("/api/sounds/restore", post(sounds_restore))
        .route("/api/sounds/copy", post(sounds_copy))
        .route("/api/sounds/remove", post(sounds_remove))
        .route("/api/sounds/rename", post(sounds_rename))
        .route("/api/audio", get(audio_list))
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
    let result = shared.apply(&op).map_err(|error| project_error(&error))?;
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

#[derive(Deserialize)]
struct OfSheet {
    /// The project; without one, the selected project.
    project: Option<ProjectPath>,
    /// The arrangement of the drawing: `staged`, which none given is,
    /// or `single`.
    sheet: Option<String>,
}

#[derive(Deserialize)]
struct OfProject {
    /// The project; without one, the selected project.
    project: Option<ProjectPath>,
}

/// Reads a project's circuit file: the project, and the circuit or why it
/// cannot be read.
fn read_circuit(
    shared: &Shared,
    project: Option<ProjectPath>,
) -> Result<(ProjectPath, Result<Circuit, String>), Response> {
    let Some(project) = project.or_else(|| shared.selected()) else {
        return Err(refuse(
            StatusCode::NOT_FOUND,
            "no_project",
            "no project is selected",
        ));
    };
    shared
        .store
        .must_be_project(&project)
        .map_err(|error| project_error(&error))?;
    let file = shared
        .store
        .directory(&project)
        .join(projects::CIRCUIT_FILE);
    let circuit = std::fs::read_to_string(file)
        .map_err(|error| error.to_string())
        .and_then(|text| Circuit::from_json(&text).map_err(|error| error.to_string()));
    Ok((project, circuit))
}

/// A project's circuit: the file's content, what is wrong with it, and its
/// drawing as keyed pieces of SVG. A file that cannot be read gives
/// `error` and no drawing.
///
/// With `sheet=single` the drawing, what is found of it and what is laid
/// over it are the single sheet's; the circuit is the file's either way.
async fn circuit(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfSheet>,
) -> Result<Json<Value>, Response> {
    let arrangement = Arrangement::named(of.sheet.as_deref())
        .map_err(|problem| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", &problem))?;
    let (project, circuit) = read_circuit(&shared, of.project)?;
    Ok(Json(match circuit {
        Ok(circuit) => {
            let drawn = shared.arranged(&circuit, arrangement);
            json!({
            "project": project,
            "error": null,
            "sheet": sheet(&shared, &project, &circuit),
            "arrangement": arrangement.name(),
            "kept": arrangement == Arrangement::Staged || circuit.single.is_some(),
            "circuit": circuit,
            "problems": circuit.problems(),
            "lint": daudio_core::layout::lint(&drawn),
            "scene": Scene::of(&drawn),
            "style": scene::STYLE,
            "results": results(&shared, &project, &drawn, &Over::Schematic),
            "results_style": scene::OVERLAY_STYLE,
            "classes_style": scene::CLASSES_STYLE,
            })
        }
        Err(error) => json!({ "project": project, "error": error }),
    }))
}

/// What the drawing's sheet says in its corner: the same title block a
/// picture file of the circuit carries.
fn sheet(shared: &Shared, project: &ProjectPath, circuit: &Circuit) -> Value {
    let block = crate::render::title_block(
        shared.versions.runner(),
        &shared.store,
        project,
        circuit,
        None,
    );
    json!({
        "title": block.title,
        "lines": block.lines,
    })
}

/// The view the results are laid over: each has pieces of its own.
enum Over<'a> {
    Schematic,
    Board(
        &'a daudio_core::board::Board,
        daudio_core::board::scene::Seen<'a>,
    ),
    Enclosure(
        &'a daudio_core::enclosure::Enclosure,
        daudio_core::enclosure::scene::Seen,
    ),
}

/// What the last run at rest found of a project's circuit, laid over a
/// view of the circuit as it is now, or null when none has run. `stale`
/// when the circuit is no longer the one that was measured.
fn results(shared: &Shared, project: &ProjectPath, circuit: &Circuit, over: &Over<'_>) -> Value {
    let Some(found) = last_rest(shared, project) else {
        return Value::Null;
    };
    // The heat of its parts, from the same run, where the catalogue and
    // what the project keeps about heat can be read; and on its board
    // and in its box, where it has either.
    let directory = shared.store.directory(project);
    let catalogue = {
        let database = shared.database.lock().expect("database lock");
        crate::parts::all(&database).ok()
    };
    let kept = crate::heat::kept(&directory).ok();
    let heat = catalogue
        .as_ref()
        .zip(kept.as_ref())
        .map(|(catalogue, kept)| {
            daudio_core::heat::derive(circuit, catalogue, kept, &found.point, found.under.as_ref())
        });
    let thermal = match (&catalogue, &kept, &heat) {
        (Some(catalogue), Some(kept), Some(heat)) => {
            crate::heat::thermal(&directory, circuit, catalogue, kept, heat)
        }
        _ => None,
    };
    let thermal_said = thermal.as_ref().map(daudio_core::thermal::Thermal::text);
    let stale =
        stamp(shared, &shared.tried(project, circuit)).as_deref() != Some(found.stamp.as_str());
    // How the heat is marked, the same in every view.
    let marks = heat
        .as_ref()
        .zip(kept.as_ref())
        .map(|(heat, kept)| daudio_core::mark::marks(circuit, heat, thermal.as_ref(), kept, stale));
    let mut items = Vec::new();
    match over {
        Over::Schematic => {
            items = scene::overlay(circuit, &found.point, &found.warnings);
            if let Some(marks) = &marks {
                items.extend(scene::heat(circuit, marks));
            }
        }
        Over::Board(board, seen) => {
            if let Some(catalogue) = &catalogue {
                items = daudio_core::board::scene::readings(
                    board,
                    circuit,
                    catalogue,
                    &found.point,
                    *seen,
                );
                if let Some(marks) = &marks {
                    items.extend(daudio_core::board::scene::heat(
                        board, circuit, catalogue, marks, *seen,
                    ));
                }
            }
        }
        Over::Enclosure(enclosure, seen) => {
            if let (Some(thermal), Some(marks)) = (&thermal, &marks) {
                let board = crate::enclosure::board(&directory);
                items = daudio_core::enclosure::scene::heat(
                    enclosure,
                    board.as_ref(),
                    thermal,
                    marks,
                    *seen,
                );
            }
        }
    }
    json!({
        "name": found.name,
        "with": found.with,
        "at": found.at,
        "stale": stale,
        "nets": found.point.nets,
        "components": found.point.components,
        "warnings": found.warnings,
        "heat": heat,
        "thermal": thermal,
        "thermal_said": thermal_said,
        "marks": marks,
        "items": items,
    })
}

/// What the last run at rest found of a project's circuit: what is held
/// since it ran, or, in a backend started since, what the newest kept
/// report of one says. The analysis pane shows the kept reports, and a
/// drawing is not to say there was no run while it does. Whether the
/// circuit is still the one it ran on is for whoever asks.
fn last_rest(shared: &Shared, project: &ProjectPath) -> Option<crate::sim::AtRest> {
    if let Some(found) = shared.at_rest.lock().expect("results lock").get(project) {
        return Some(found.clone());
    }
    let found = {
        let reports = kept(shared, project);
        let had = reports.get(project)?;
        let (one, point, stamp) = had
            .iter()
            .rev()
            .find_map(|one| Some((one, one.report.at_rest()?, one.stamp.clone()?)))?;
        // What a later run found under signal on the same circuit.
        let under = had
            .iter()
            .rev()
            .filter(|other| other.stamp.as_ref() == Some(&stamp))
            .find_map(|other| crate::heat::under(&other.report));
        // And how far it took each net from where it rests.
        let mut point = point;
        point.swing = had
            .iter()
            .rev()
            .filter(|other| other.stamp.as_ref() == Some(&stamp))
            .map(|other| crate::heat::swings(&other.report))
            .find(|swing| !swing.is_empty())
            .unwrap_or_default();
        crate::sim::AtRest {
            name: one.report.name.clone(),
            with: one
                .settings
                .iter()
                .flat_map(|analysis| &analysis.controls)
                .map(|(control, setting)| format!("{control} at {setting}"))
                .collect(),
            at: one.at,
            stamp,
            point,
            warnings: one.report.warnings.clone(),
            under,
        }
    };
    Some(
        shared
            .at_rest
            .lock()
            .expect("results lock")
            .entry(project.clone())
            .or_insert(found)
            .clone(),
    )
}

/// What says whether a circuit is still the one a run measured: the hash
/// of its netlist. None for a circuit that has none.
fn stamp(shared: &Shared, circuit: &Circuit) -> Option<String> {
    use daudio_core::netlist::{Options, netlist};
    let library = shared.library().ok()?;
    Some(netlist(circuit, &library, Options::default()).ok()?.hash())
}

#[derive(Deserialize)]
struct Show {
    /// A component's reference, a stage's id or name, a net's, a port's or
    /// a probe's name.
    #[serde(default)]
    target: Option<String>,
    /// The view to change to: one of `daudio_core::view::VIEWS`.
    #[serde(default)]
    view: Option<String>,
    /// The arrangement of the schematic to change to: `staged` or
    /// `single`.
    #[serde(default)]
    sheet: Option<String>,
}

/// Points every canvas at a piece of the selected project's circuit, or
/// changes the view it is looked at as, or both.
async fn show(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Show>,
) -> Result<Json<Value>, Response> {
    let (project, circuit) = read_circuit(&shared, None)?;
    let circuit = circuit.map_err(|error| refuse(StatusCode::CONFLICT, "unreadable", &error))?;
    if let Some(problem) = body
        .view
        .as_deref()
        .and_then(daudio_core::view::view_problem)
    {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            &problem,
        ));
    }
    if let Err(problem) = Arrangement::named(body.sheet.as_deref()) {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            &problem,
        ));
    }
    let key = match body.target.as_deref().map(str::trim) {
        None => None,
        Some(target) => {
            let stage = circuit
                .stages
                .iter()
                .find(|stage| stage.id == target || stage.name.eq_ignore_ascii_case(target));
            let candidates = [
                format!("component:{target}"),
                stage
                    .map(|stage| format!("stage:{}", stage.id))
                    .unwrap_or_default(),
                format!("net:{target}"),
                format!("port:{target}"),
                format!("probe:{target}"),
            ];
            let scene = Scene::of(&circuit);
            let Some(key) = candidates.iter().find(|key| scene.item(key).is_some()) else {
                return Err(refuse(
                    StatusCode::NOT_FOUND,
                    "not_found",
                    &format!(
                        "there is no component, stage, net, port or probe `{}` in `{project}`",
                        target.replace(|c: char| c.is_control(), " ")
                    ),
                ));
            };
            Some(key.clone())
        }
    };
    if key.is_none() && body.view.is_none() && body.sheet.is_none() {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            "say what to show: a `target`, a `view`, a `sheet`, or several",
        ));
    }
    shared.emit(Event::Show {
        key: key.clone(),
        view: body.view.clone(),
        sheet: body.sheet.clone(),
    });
    Ok(Json(json!({
        "project": project,
        "key": key,
        "view": body.view,
        "sheet": body.sheet,
    })))
}

#[derive(Deserialize)]
struct Highlight {
    project: Option<ProjectPath>,
    /// References of components or of devices: `R1`, `V1a`, `V1`. None
    /// lets go of whatever was picked out.
    #[serde(default)]
    refs: Vec<String>,
    /// A net of the circuit, picked out in place of components.
    #[serde(default)]
    net: Option<String>,
    /// The pane that picked them: `bom`, `circuit`.
    from: String,
}

/// Tells every pane which components of a project's circuit are picked
/// out. A section picks out its whole device: that is what is bought.
async fn highlight(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Highlight>,
) -> Result<Json<Value>, Response> {
    use daudio_core::circuit::split_reference;
    let (project, circuit) = read_circuit(&shared, body.project)?;
    let circuit = circuit.map_err(|error| refuse(StatusCode::CONFLICT, "unreadable", &error))?;
    if body.from.len() > 20 || !body.from.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            "`from` is the pane's name: bom, circuit",
        ));
    }
    let device_of = |reference: &str| {
        split_reference(reference)
            .map_or(reference, |(device, _)| device)
            .to_owned()
    };
    let mut devices = Vec::new();
    for reference in &body.refs {
        let device = device_of(reference.trim());
        if !circuit
            .components
            .iter()
            .any(|component| device_of(&component.reference) == device)
        {
            return Err(refuse(
                StatusCode::NOT_FOUND,
                "not_found",
                &format!(
                    "there is no component `{}` in `{project}`",
                    reference.replace(|c: char| c.is_control(), " ")
                ),
            ));
        }
        if !devices.contains(&device) {
            devices.push(device);
        }
    }
    let mut keys: Vec<String> = circuit
        .components
        .iter()
        .filter(|component| devices.contains(&device_of(&component.reference)))
        .map(|component| format!("component:{}", component.reference))
        .collect();
    let net = body.net.map(|net| net.trim().to_owned());
    if let Some(net) = &net {
        let known = circuit.nets.iter().any(|known| &known.name == net)
            || circuit.ports.iter().any(|port| &port.net == net)
            || circuit
                .components
                .iter()
                .any(|component| component.pins.values().any(|on| on.as_ref() == Some(net)));
        if !known || !devices.is_empty() {
            return Err(refuse(
                StatusCode::NOT_FOUND,
                "not_found",
                &if known {
                    "a net is picked out alone, without components".to_owned()
                } else {
                    format!(
                        "there is no net `{}` in `{project}`",
                        net.replace(|c: char| c.is_control(), " ")
                    )
                },
            ));
        }
        keys.push(format!("net:{net}"));
    }
    shared.emit(Event::Highlight {
        project: project.clone(),
        devices: devices.clone(),
        keys: keys.clone(),
        net: net.clone(),
        from: body.from,
    });
    Ok(Json(
        json!({ "project": project, "devices": devices, "keys": keys, "net": net }),
    ))
}

fn bom_error(error: &crate::bom::BomError) -> Response {
    use crate::bom::BomError;
    let status = match error {
        BomError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        BomError::Refused(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    refuse(status, error.code(), &error.to_string())
}

/// A project's bill of materials, derived now, with what the last run at
/// rest found if the circuit is still the one it measured. Nothing is
/// run here: `ran` says whether there was such a run, and `stale` that
/// there was one of a circuit that has changed since.
fn bom_now(
    shared: &Shared,
    project: Option<ProjectPath>,
) -> Result<(ProjectPath, daudio_core::bom::Bom, bool), Response> {
    let (project, circuit) = read_circuit(shared, project)?;
    let circuit = circuit.map_err(|error| refuse(StatusCode::CONFLICT, "unreadable", &error))?;
    let catalogue = {
        let database = shared.database.lock().expect("database lock");
        crate::parts::all(&database).map_err(|error| part_error(&error))?
    };
    let found = shared
        .at_rest
        .lock()
        .expect("results lock")
        .get(&project)
        .cloned();
    let fresh = found
        .as_ref()
        .filter(|found| stamp(shared, &circuit).as_deref() == Some(found.stamp.as_str()));
    let mut bom = crate::bom::of(
        &shared.store.directory(&project),
        &circuit,
        &catalogue,
        fresh.map(|found| &found.point),
    )
    .map_err(|error| bom_error(&error))?;
    let stale = found.is_some() && fresh.is_none();
    if stale {
        bom.notes
            .push("the circuit has changed since it was last run at rest: run it again".to_owned());
    }
    if let Some(found) = fresh
        && !found.with.is_empty()
    {
        bom.notes
            .push(format!("measured with {}", found.with.join(", ")));
    }
    Ok((project, bom, stale))
}

async fn bom_of(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, bom, stale) = bom_now(&shared, of.project)?;
    Ok(Json(
        json!({ "project": project, "bom": bom, "stale": stale }),
    ))
}

#[derive(Deserialize)]
struct Export {
    project: Option<ProjectPath>,
    /// `csv` or `table`.
    format: String,
}

/// The bill of materials as a file's text: the same the command gives.
async fn bom_export(
    State(shared): State<Arc<Shared>>,
    Query(export): Query<Export>,
) -> Result<Json<Value>, Response> {
    let (project, bom, _) = bom_now(&shared, export.project)?;
    let (text, name) = match export.format.as_str() {
        "csv" => (bom.csv(), "bom.csv"),
        "table" => (bom.table(), "bom.md"),
        _ => {
            return Err(refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                "refused",
                "a bill of materials is exported as `csv` or as `table`",
            ));
        }
    };
    Ok(Json(
        json!({ "project": project, "format": export.format, "name": name, "text": text }),
    ))
}

#[derive(Deserialize)]
struct BomEdit {
    project: Option<ProjectPath>,
    ops: Vec<daudio_core::bom::BomOp>,
}

/// Changes what a project keeps for its bill of materials, all of the
/// changes or none. The tree's watcher says that the file changed.
async fn bom_edit(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<BomEdit>,
) -> Result<Json<Value>, Response> {
    let (project, circuit) = read_circuit(&shared, body.project)?;
    let circuit = circuit.map_err(|error| refuse(StatusCode::CONFLICT, "unreadable", &error))?;
    let catalogue = {
        let database = shared.database.lock().expect("database lock");
        crate::parts::all(&database).map_err(|error| part_error(&error))?
    };
    let said = crate::bom::edit(
        &shared.store.directory(&project),
        &circuit,
        &catalogue,
        &body.ops,
    )
    .map_err(|error| bom_error(&error))?;
    Ok(Json(json!({ "project": project, "result": said })))
}

/// A project's production plan, gathered now: of the circuit as it is
/// stored, with the newest run at rest if it is of that circuit.
fn build_now(
    shared: &Shared,
    project: Option<ProjectPath>,
) -> Result<
    (
        ProjectPath,
        Circuit,
        Vec<daudio_core::parts::Part>,
        crate::build::Planned,
    ),
    Response,
> {
    let unreadable = |problem: String| refuse(StatusCode::CONFLICT, "unreadable", &problem);
    let (project, circuit) = read_circuit(shared, project)?;
    let circuit = circuit.map_err(|error| refuse(StatusCode::CONFLICT, "unreadable", &error))?;
    let (catalogue, shelf) = {
        let database = shared.database.lock().expect("database lock");
        (
            crate::parts::all(&database).map_err(|error| part_error(&error))?,
            crate::buying::shelf(&database).map_err(|error| buy_error(&error))?,
        )
    };
    let now = stamp(shared, &circuit);
    let rest = {
        let reports = kept(shared, &project);
        reports.get(&project).and_then(|list| {
            list.iter()
                .rev()
                .filter(|kept| kept.stamp.is_some() && kept.stamp == now)
                .find_map(|kept| crate::build::rest_of(&kept.report))
        })
    };
    let refs = crate::refs::library_of(shared.store.repository())
        .map(|(_, problems)| problems)
        .unwrap_or_default();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let directory = shared.store.directory(&project);
    let planned = crate::build::planned(&crate::build::Given {
        directory: &directory,
        name: project.name().unwrap_or("project"),
        circuit: &circuit,
        catalogue: &catalogue,
        shelf: &shelf,
        rest: rest.as_ref(),
        verdicts: None,
        refs: &refs,
        today: &today,
    })
    .map_err(unreadable)?;
    Ok((project, circuit, catalogue, planned))
}

/// The plan, its document as text, and its pictures in the pane's
/// colours.
async fn build_of(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, circuit, catalogue, planned) = build_now(&shared, of.project)?;
    let pictures: std::collections::BTreeMap<String, String> =
        crate::build::pictures(&planned, &circuit, &catalogue, &daudio_core::scene::DARK)
            .into_iter()
            .map(|(name, picture)| (name, picture.svg))
            .collect();
    let units = {
        let database = shared.database.lock().expect("database lock");
        database
            .units(&project.to_string())
            .map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &error.to_string()))?
    };
    Ok(Json(json!({
        "project": project,
        "plan": planned.plan,
        "markdown": planned.plan.markdown(),
        "pictures": pictures,
        "units": units,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BuildEdit {
    project: Option<ProjectPath>,
    ops: Vec<daudio_core::build::BuildOp>,
}

/// Changes what a project keeps for building, all or none.
async fn build_edit(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<BuildEdit>,
) -> Result<Json<Value>, Response> {
    let (project, _) = circuit_file(&shared, body.project)?;
    let said = crate::build::edit(&shared.store.directory(&project), &body.ops)
        .map_err(|problem| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", &problem))?;
    Ok(Json(json!({ "project": project, "result": said })))
}

/// The units built of a project.
async fn build_units(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, _) = circuit_file(&shared, of.project)?;
    let units = {
        let database = shared.database.lock().expect("database lock");
        database
            .units(&project.to_string())
            .map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &error.to_string()))?
    };
    Ok(Json(json!({ "project": project, "units": units })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BuildUnit {
    project: Option<ProjectPath>,
    unit: daudio_core::build::Unit,
}

/// Logs a built unit, in place of the record of its serial number, and
/// says which of its readings are outside what the plan's test sheet
/// allows. The record says what the plan is made from now, unless it
/// says another.
async fn build_unit(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<BuildUnit>,
) -> Result<Json<Value>, Response> {
    let (project, _, _, planned) = build_now(&shared, body.project)?;
    let mut unit = body.unit;
    if let Some(problem) = unit.problems().first() {
        return Err(refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", problem));
    }
    if unit.of.is_empty() {
        unit.of.clone_from(&planned.plan.of);
    }
    let outside = unit.outside(&planned.plan.tests);
    let changed = {
        let mut database = shared.database.lock().expect("database lock");
        database
            .put_unit(&project.to_string(), &unit)
            .map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &error.to_string()))?
    };
    if changed {
        shared.emit(Event::BuildChanged {
            project: project.clone(),
        });
    }
    Ok(Json(json!({
        "project": project,
        "unit": unit,
        "outside": outside,
        "changed": changed,
    })))
}

/// The project a request means, which must be one, and its circuit file.
fn circuit_file(
    shared: &Shared,
    project: Option<ProjectPath>,
) -> Result<(ProjectPath, std::path::PathBuf), Response> {
    let Some(project) = project.or_else(|| shared.selected()) else {
        return Err(refuse(
            StatusCode::NOT_FOUND,
            "no_project",
            "no project is selected",
        ));
    };
    shared
        .store
        .must_be_project(&project)
        .map_err(|error| project_error(&error))?;
    let file = shared
        .store
        .directory(&project)
        .join(projects::CIRCUIT_FILE);
    Ok((project, file))
}

#[derive(Deserialize)]
struct SimRun {
    #[serde(default)]
    project: Option<ProjectPath>,
    /// One of the project's analyses, by name.
    #[serde(default)]
    name: Option<String>,
    /// Or settings to run as they are, without keeping them.
    #[serde(default)]
    settings: Option<daudio_core::analysis::Analysis>,
    /// Or a kept run's number, to make that run again as it was made:
    /// on the circuit as it is now, at the positions that are tried.
    #[serde(default)]
    again: Option<u64>,
    /// The temperature to run it at, in degrees Celsius, in place of
    /// the analysis's own.
    #[serde(default)]
    temperature: Option<f64>,
}

/// Runs an analysis on a project's circuit and answers with its report.
async fn sim_run(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<SimRun>,
) -> Result<Json<Value>, Response> {
    use crate::sim::{RunError, analyses};
    let refused = |error: &RunError| {
        let status = match error {
            RunError::Unknown(_) => StatusCode::NOT_FOUND,
            RunError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
        refuse(status, error.code(), &error.to_string())
    };
    let (project, file) = circuit_file(&shared, body.project)?;
    let directory = file.parent().unwrap_or(&file).to_owned();
    let before = body.again.map(|id| {
        kept(&shared, &project)
            .get(&project)
            .and_then(|kept| kept.iter().find(|kept| kept.id == id))
            .and_then(|kept| kept.settings.clone())
            .ok_or_else(|| {
                refuse(
                    StatusCode::NOT_FOUND,
                    "no_run",
                    &format!("there is no kept run {id} to make again"),
                )
            })
    });
    let mut analysis = match (before.transpose()?.or(body.settings), body.name) {
        (Some(settings), _) => settings,
        (None, Some(name)) => analyses::named(&directory, &name).map_err(|e| refused(&e))?,
        (None, None) => {
            return Err(refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                "settings",
                "give the `name` of an analysis, or `settings` to run",
            ));
        }
    };
    if body.temperature.is_some() {
        analysis.temperature = body.temperature;
    }
    let library = shared
        .library()
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    let (_, circuit) = circuits::read(&file).map_err(|error| {
        refused(&RunError::Io(format!(
            "the circuit cannot be read: {error}"
        )))
    })?;
    // As it is tried: a knob turned in a pane is where it stands.
    let circuit = shared.tried(&project, &circuit);
    let stamp = stamp(&shared, &circuit);
    let sounds = shared
        .sounds()
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    // An analysis does work of its own before and after ngspice: a
    // sound of some seconds is brought to the simulation's rate and
    // back, which takes seconds each way. So it is worked out on a
    // thread of its own and not on one that answers other requests,
    // and it is listed while it is, so that a cancel of the project
    // ends it whether ngspice runs for it just then or not.
    let cancelled = || refused(&RunError::Sim(crate::sim::SimError::Cancelled));
    let (give_up, mut given_up) = watch::channel(false);
    let working = Working::listed(&shared, &project, give_up);
    let work = {
        let (shared, directory, project, analysis) = (
            Arc::clone(&shared),
            directory.clone(),
            project.clone(),
            analysis.clone(),
        );
        let given_up = given_up.clone();
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            runtime.block_on(analyses::run_on_until(
                &shared.runner,
                &library,
                &sounds,
                circuit,
                &directory,
                &project,
                &analysis,
                &given_up,
            ))
        })
    };
    let report = tokio::select! {
        done = work => match done {
            Ok(report) => report.map_err(|error| refused(&error))?,
            Err(error) => {
                return Err(refused(&RunError::Io(format!(
                    "the analysis was not worked out: {error}"
                ))));
            }
        },
        // Answered at once: the thread ends by itself, at the next
        // thing it would have started.
        _ = given_up.wait_for(|given_up| *given_up) => return Err(cancelled()),
    };
    drop(working);
    // What it found at rest goes on the drawing, until another does.
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0));
    if let (Some(point), Some(stamp)) = (report.at_rest(), stamp.clone()) {
        use crate::sim::AtRest;
        let found = AtRest {
            name: report.name.clone(),
            with: analysis
                .controls
                .iter()
                .map(|(control, setting)| format!("{control} at {setting}"))
                .collect(),
            at,
            stamp,
            point,
            warnings: report.warnings.clone(),
            under: None,
        };
        let mut at_rest = shared.at_rest.lock().expect("results lock");
        // What was found under signal stays while the circuit is the
        // one it was found on.
        let had = at_rest.get(&project).filter(|had| had.stamp == found.stamp);
        let under = had.and_then(|had| had.under.clone());
        let swing = had.map(|had| had.point.swing.clone()).unwrap_or_default();
        let point = daudio_core::results::OperatingPoint {
            swing,
            ..found.point.clone()
        };
        at_rest.insert(
            project.clone(),
            AtRest {
                under,
                point,
                ..found
            },
        );
    }
    if let (Some(under), Some(stamp)) = (crate::heat::under(&report), stamp.as_ref())
        && let Some(found) = shared
            .at_rest
            .lock()
            .expect("results lock")
            .get_mut(&project)
            .filter(|found| &found.stamp == stamp)
    {
        found.under = Some(under);
        found.point.swing = crate::heat::swings(&report);
    }
    let (one, still) = {
        let mut reports = kept(&shared, &project);
        let kept = reports.entry(project.clone()).or_default();
        let one = crate::sim::Kept {
            id: shared.reported.fetch_add(1, Ordering::Relaxed) + 1,
            at,
            stamp,
            sine: sine_of(&analysis),
            settings: Some(analysis.clone()),
            report: report.clone(),
        };
        kept.push(one.clone());
        if kept.len() > crate::sim::KEPT {
            kept.remove(0);
        }
        (one, kept.iter().map(|kept| kept.id).collect::<Vec<_>>())
    };
    // Into the cache, so that the next backend has it to show.
    crate::sim::keep(
        &shared.store.repository().cache_dir(),
        &project,
        &one,
        &still,
    );
    shared.emit(Event::ResultsChanged { project });
    Ok(Json(json!(report)))
}

/// A project's controls: each with its stored position and where it
/// stands now, and whether anything is tried.
async fn controls(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, file) = circuit_file(&shared, of.project)?;
    let (_, circuit) = circuits::read(&file).map_err(|error| edit_error(&error))?;
    let mut answer = controls_of(&shared, &project, &circuit);
    // The top of the project's box, if it has one: where a page that
    // shows the build's face puts each knob.
    answer["face"] = json!(
        file.parent()
            .and_then(|directory| crate::enclosure::kept(directory).ok())
            .and_then(|enclosure| enclosure.face())
    );
    Ok(Json(answer))
}

fn controls_of(shared: &Shared, project: &ProjectPath, circuit: &Circuit) -> Value {
    // With what the catalogue's parts state of their tracks, as a run
    // of the circuit has them. Only a potentiometer that names a part
    // asks the catalogue, and it is read before the trial is held: a
    // knob's answer waits for nothing else while it holds that. Parts
    // that cannot be read leave the knobs as their values say.
    let named = circuit.components.iter().any(|component| {
        component.part.is_some() && matches!(component.kind.as_str(), "potentiometer" | "trimmer")
    });
    let library = if named {
        let database = shared.database.lock().expect("database lock");
        crate::parts::all(&database).map_or_else(
            |_| daudio_core::models::Library::default(),
            |parts| daudio_core::models::Library::default().with_parts(&parts),
        )
    } else {
        daudio_core::models::Library::default()
    };
    let trial = shared.trial.lock().expect("trial lock");
    let none = daudio_core::trial::Positions::new();
    let knobs =
        daudio_core::trial::knobs_with(circuit, trial.get(project).unwrap_or(&none), &library);
    json!({
        "project": project,
        "tried": knobs.iter().any(|knob| knob.tried),
        "text": daudio_core::trial::text(&knobs),
        "controls": knobs,
    })
}

/// Tries a control at a position, goes back to what is stored, or
/// stores what is tried. Only keeping writes the circuit's file, and it
/// does so as any other change to the circuit: one step that can be
/// undone.
async fn controls_change(
    State(shared): State<Arc<Shared>>,
    Json(mut body): Json<Value>,
) -> Result<Json<Value>, Response> {
    use daudio_core::trial::{self, TrialOp};
    // The operation as it is written, with the project beside it.
    let refused = |problem: &str| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", problem);
    let chosen = match body.as_object_mut().and_then(|body| body.remove("project")) {
        None | Some(Value::Null) => None,
        Some(project) => Some(
            serde_json::from_value::<ProjectPath>(project)
                .map_err(|error| refused(&format!("`project` is not a project: {error}")))?,
        ),
    };
    let op: TrialOp = serde_json::from_value(body).map_err(|error| {
        refused(&format!(
            "not a change of trial positions (`set` with `ref` and `setting`, `back`, `keep`): {error}"
        ))
    })?;
    let (project, file) = circuit_file(&shared, chosen)?;
    let (_, circuit) = circuits::read(&file).map_err(|error| edit_error(&error))?;
    let was = shared
        .trial
        .lock()
        .expect("trial lock")
        .get(&project)
        .cloned()
        .unwrap_or_default();
    let next = trial::changed(&circuit, &was, &op).map_err(|problem| refused(&problem))?;
    let mut circuit = circuit;
    let mut kept = false;
    if op == TrialOp::Keep {
        let ops = trial::keeping(&circuit, &was);
        if !ops.is_empty() {
            let mut history = shared.history.lock().expect("history lock");
            let made = circuits::edit(&file, &ops, false).map_err(|error| edit_error(&error))?;
            history.made(&project, &made);
            circuit = circuits::read(&file).map_err(|error| edit_error(&error))?.1;
            kept = true;
        }
    }
    {
        let mut trial = shared.trial.lock().expect("trial lock");
        if next.is_empty() {
            trial.remove(&project);
        } else {
            trial.insert(project.clone(), next.clone());
        }
    }
    // The tree's watcher says that the circuit changed, when it did.
    shared.emit(Event::ControlsChanged {
        project: project.clone(),
    });
    let mut answer = controls_of(&shared, &project, &circuit);
    answer["kept"] = json!(kept);
    Ok(Json(answer))
}

/// The kept reports, with this project's read from the cache if this
/// backend has not looked at it yet: what an earlier backend kept is
/// there to show, and new ones are numbered after them.
fn kept<'a>(
    shared: &'a Shared,
    project: &ProjectPath,
) -> std::sync::MutexGuard<'a, std::collections::BTreeMap<ProjectPath, Vec<crate::sim::Kept>>> {
    let mut reports = shared.reports.lock().expect("reports lock");
    if !reports.contains_key(project) {
        let had = crate::sim::kept_of(&shared.store.repository().cache_dir(), project);
        if let Some(last) = had.last() {
            shared.reported.fetch_max(last.id, Ordering::Relaxed);
        }
        reports.insert(project.clone(), had);
    }
    reports
}

/// The sine a transient run drives the circuit with, when it is one and
/// is not swept: the pane marks its harmonics.
fn sine_of(analysis: &daudio_core::analysis::Analysis) -> Option<(f64, f64)> {
    use daudio_core::analysis::{Kind, Signal};
    use daudio_core::circuit::{Unit, parse_quantity};
    if analysis.kind != Kind::Tran {
        return None;
    }
    let swept = analysis
        .sweep
        .as_ref()
        .is_some_and(|sweep| matches!(sweep.control.as_str(), "amplitude" | "frequency"));
    match &analysis.signal {
        _ if swept => None,
        // What a `tran` drives with when it is not told.
        None => Some((1000.0, 0.1)),
        Some(Signal::Sine {
            frequency,
            amplitude,
        }) => Some((
            parse_quantity(&frequency.0, Unit::Hertz)?,
            parse_quantity(&amplitude.0, Unit::Volt)?,
        )),
        Some(_) => None,
    }
}

/// The reports kept of a project's runs, newest first, without their
/// tables: which analysis, when, and whether the circuit has changed
/// since.
/// What the signal generator can be set to.
async fn sim_generator() -> Json<Value> {
    Json(crate::generator::listing())
}

/// What the signal generator makes at some settings: a stretch of it to
/// draw, with its levels. Nothing is run and nothing kept.
async fn sim_signal(
    Json(settings): Json<daudio_core::generator::Generated>,
) -> Result<Json<Value>, Response> {
    let picture = crate::generator::picture(&settings).map_err(|problems| {
        refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            &problems.join("\n"),
        )
    })?;
    Ok(Json(json!(picture)))
}

/// Stops a project's runs that are going or waiting, and the analyses
/// that are being worked out for it. How many it says is how many runs
/// of ngspice there were to stop, or else how many analyses.
async fn sim_cancel(
    State(shared): State<Arc<Shared>>,
    Json(of): Json<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, _) = circuit_file(&shared, of.project)?;
    let runs = shared.runner.cancel_of(&project);
    let analyses = shared
        .working
        .lock()
        .expect("working lock")
        .values()
        .filter(|(of, _)| *of == project)
        .filter(|(_, give_up)| give_up.send(true).is_ok())
        .count();
    Ok(Json(
        json!({ "project": project, "cancelled": if runs > 0 { runs } else { analyses } }),
    ))
}

/// An analysis that is being worked out, in the list a cancel looks in
/// for as long as this is kept. Let go of, it is off the list and told
/// to give up: nobody waits for it any more.
struct Working {
    shared: Arc<Shared>,
    id: u64,
}

impl Working {
    fn listed(shared: &Arc<Shared>, project: &ProjectPath, give_up: watch::Sender<bool>) -> Self {
        let mut working = shared.working.lock().expect("working lock");
        let id = working.keys().next_back().map_or(0, |last| last + 1);
        working.insert(id, (project.clone(), give_up));
        Self {
            shared: Arc::clone(shared),
            id,
        }
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        if let Some((_, give_up)) = self
            .shared
            .working
            .lock()
            .expect("working lock")
            .remove(&self.id)
        {
            let _ = give_up.send(true);
        }
    }
}

async fn sim_runs(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, circuit) = read_circuit(&shared, of.project)?;
    let now = circuit
        .ok()
        .and_then(|circuit| stamp(&shared, &shared.tried(&project, &circuit)));
    let reports = kept(&shared, &project);
    let runs: Vec<Value> = reports
        .get(&project)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .rev()
        .map(|kept| {
            json!({
                "id": kept.id,
                "name": kept.report.name,
                "kind": kept.report.kind,
                "again": kept.settings.is_some(),
                "swept": kept.settings.as_ref().is_some_and(|settings| settings.sweep.is_some()),
                "at": kept.at,
                "stale": kept.stamp.is_none() || kept.stamp != now,
                "says": kept.report.summary.first(),
                "tables": kept.report.tables.iter().map(|table| &table.name).collect::<Vec<_>>(),
                "audio": kept.report.audio.len(),
            })
        })
        .collect();
    Ok(Json(json!({ "project": project, "runs": runs })))
}

/// The sounds of a project's kept renders, with where each file is.
fn sounds_of(
    shared: &Shared,
    project: Option<ProjectPath>,
) -> Result<(ProjectPath, Vec<crate::playback::Listed>), Response> {
    let (project, circuit) = read_circuit(shared, project)?;
    let now = circuit
        .ok()
        .and_then(|circuit| stamp(shared, &shared.tried(&project, &circuit)));
    // The files are read without the lock held.
    let kept = kept(shared, &project)
        .get(&project)
        .map(|kept| {
            kept.iter()
                .filter(|kept| !kept.report.audio.is_empty())
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let listed = crate::playback::sounds(&kept, now.as_deref());
    Ok((project, listed))
}

/// What is played, with what there is to say of what was asked in words
/// (`says`), so that a pane says it as the command does. What the pane
/// is doing, the pane knows.
fn said(playback: &daudio_core::playback::Playback) -> Value {
    let mut value = json!(playback);
    value["says"] = json!(playback.asked_said());
    value
}

/// What there is to hear in a project and what is asked to be played.
async fn play_state(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, listed) = sounds_of(&shared, of.project)?;
    let playback = shared
        .playback
        .lock()
        .expect("playback lock")
        .clone()
        .filter(|playback| playback.project == project);
    let sounds: Vec<_> = listed.iter().map(|one| &one.sound).collect();
    Ok(Json(json!({
        "project": project,
        "sounds": sounds,
        "playback": playback.as_ref().map(said),
    })))
}

#[derive(Deserialize)]
struct PlayChange {
    project: Option<ProjectPath>,
    #[serde(flatten)]
    op: daudio_core::playback::PlayOp,
}

/// Starts, stops or changes what is played. The analysis pane plays it.
async fn play_change(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<PlayChange>,
) -> Result<Json<Value>, Response> {
    let (project, mut listed) = sounds_of(&shared, body.project)?;
    if let daudio_core::playback::PlayOp::Start(asked) = &body.op {
        for id in [&asked.a, &asked.b].into_iter().flatten() {
            if let Some(one) = other_sound(&shared, &project, id)? {
                listed.push(one);
            }
        }
    }
    let next = {
        let mut playback = shared.playback.lock().expect("playback lock");
        let next = crate::playback::changed(&project, playback.as_ref(), &listed, &body.op)
            .map_err(|problem| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", &problem))?;
        *playback = Some(next.clone());
        next
    };
    // One thing sounds at a time: what was played live stops.
    if next.playing {
        let stopped = {
            let mut live = shared.live.lock().expect("live lock");
            match live.as_ref() {
                Some(one) if one.project == project && one.playing => {
                    *live = Some(daudio_core::live::LiveState::changed_by(
                        &project,
                        Some(one),
                        &daudio_core::live::LiveOp::Stop,
                    ));
                    true
                }
                _ => false,
            }
        };
        if stopped {
            *shared.live_ended.lock().expect("live lock") = Some((
                project.clone(),
                "a sound that was made beforehand was played, and one thing sounds at a time"
                    .to_owned(),
            ));
            crate::live_native::stop(&shared, Some(&project)).await;
            shared.emit(Event::LiveChanged {
                project: project.clone(),
            });
        }
    }
    shared.emit(Event::PlaybackChanged { project });
    Ok(Json(said(&next)))
}

/// What is asked to be played live through a project's circuit.
async fn live_state(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, _) = circuit_file(&shared, of.project)?;
    let state = shared
        .live
        .lock()
        .expect("live lock")
        .clone()
        .filter(|state| state.project == project);
    // Why it does not play, where something other than a stop asked of
    // it ended it.
    let ended = shared
        .live_ended
        .lock()
        .expect("live lock")
        .as_ref()
        .filter(|(of, _)| *of == project && !state.as_ref().is_some_and(|state| state.playing))
        .map(|(_, why)| why.clone());
    Ok(Json(json!({
        "project": project,
        "live": state,
        "ended": ended,
        "told": state.as_ref().and_then(|state| state.heard.as_ref()).map(daudio_core::live::Heard::told),
        "ends": state.as_ref().and_then(|state| state.heard.as_ref()).map(live_ends),
    })))
}

#[derive(Deserialize)]
struct LiveChange {
    project: Option<ProjectPath>,
    #[serde(flatten)]
    op: daudio_core::live::LiveOp,
}

/// Starts or stops live play: the circuit is compiled first, so that a
/// start that cannot be is refused here and not found out by the pane.
async fn live_change(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<LiveChange>,
) -> Result<Json<Value>, Response> {
    let (project, file) = circuit_file(&shared, body.project)?;
    {
        let live = shared.live.lock().expect("live lock");
        let before = live.as_ref().filter(|state| state.project == project);
        if let Some(problem) = body.op.problem(before) {
            return Err(refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                "refused",
                &problem,
            ));
        }
    }
    if let daudio_core::live::LiveOp::Start(asked) = &body.op {
        live_made(&shared, &project, &file, asked, crate::live::RATES[1])?;
    }
    if !matches!(
        body.op,
        daudio_core::live::LiveOp::Start(_) | daudio_core::live::LiveOp::Stop
    ) {
        return live_more(&shared, &project, &file, &body.op).await;
    }
    // The native engine is started before anything is said to be
    // playing: one that cannot start is a refusal, and nothing changed.
    let refused = |problem: String| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", &problem);
    let native = match &body.op {
        daudio_core::live::LiveOp::Start(asked) if asked.native() => {
            crate::live_native::stop(&shared, None).await;
            let engine = crate::live_native::start().await.map_err(refused)?;
            let made = crate::live::made(&shared, &project, &file, asked, engine.rate, true)
                .map_err(|unmade| refused(unmade.problems.join("\n")))?;
            let still = crate::live::stands(&shared, &project, &file, asked, engine.rate, true)
                .map(|stand| stand.still);
            Some((engine, made, still))
        }
        _ => {
            crate::live_native::stop(&shared, None).await;
            None
        }
    };
    // One thing is played live at a time, whichever project asks:
    // another's that was playing ends here, and is told why.
    let (next, other) = {
        let mut live = shared.live.lock().expect("live lock");
        let other = live
            .as_ref()
            .filter(|state| state.project != project && state.playing)
            .map(|state| state.project.clone());
        let before = live.as_ref().filter(|state| state.project == project);
        let next = daudio_core::live::LiveState::changed_by(&project, before, &body.op);
        *live = Some(next.clone());
        (next, other)
    };
    {
        let mut ended = shared.live_ended.lock().expect("live lock");
        if ended.as_ref().is_some_and(|(of, _)| *of == project) {
            *ended = None;
        }
        if let Some(other) = &other {
            let did = if next.playing { "started" } else { "stopped" };
            *ended = Some((
                other.clone(),
                format!(
                    "live play was {did} for another project ({project}) on this backend, \
                     which plays one thing live at a time"
                ),
            ));
        }
    }
    if let Some(other) = other {
        shared.emit(Event::LiveChanged { project: other });
    }
    if let Some((engine, (made, source), still)) = native
        && let Err(problem) = engine
            .play(&shared, &project, next.serial, &made, &source, still)
            .await
    {
        let mut live = shared.live.lock().expect("live lock");
        *live = Some(daudio_core::live::LiveState::changed_by(
            &project,
            Some(&next),
            &daudio_core::live::LiveOp::Stop,
        ));
        return Err(refused(problem));
    }
    // One thing sounds at a time: what was playing made beforehand stops.
    if next.playing {
        let stopped = {
            let mut playback = shared.playback.lock().expect("playback lock");
            match playback.as_mut() {
                Some(one) if one.project == project && one.playing => {
                    one.playing = false;
                    one.serial += 1;
                    true
                }
                _ => false,
            }
        };
        if stopped {
            shared.emit(Event::PlaybackChanged {
                project: project.clone(),
            });
        }
    }
    shared.emit(Event::LiveChanged {
        project: project.clone(),
    });
    Ok(Json(json!({ "project": project, "live": next })))
}

/// The most a pane may send of what it recorded: two minutes at
/// 96 kHz, which is one at 192 kHz.
const KEPT_LIMIT: usize = 96_000 * 120 * 8 + 1024;

/// What is done to a playing that goes on: a round trip timed, a
/// recording started, a recording kept. Whoever plays does it: the
/// native engine is told here, and a pane sees the state change.
async fn live_more(
    shared: &Arc<Shared>,
    project: &ProjectPath,
    file: &std::path::Path,
    op: &daudio_core::live::LiveOp,
) -> Result<Json<Value>, Response> {
    use daudio_core::live::{Kept, LiveOp, LiveState};
    let refused = |problem: String| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", &problem);
    let next = {
        let mut live = shared.live.lock().expect("live lock");
        let before = live.as_ref().filter(|state| state.project == *project);
        let next = LiveState::changed_by(project, before, op);
        *live = Some(next.clone());
        next
    };
    let native = next
        .asked
        .as_ref()
        .is_some_and(daudio_core::live::Asked::native);
    let mut next = next;
    if native {
        let told = match op {
            LiveOp::Latency => {
                crate::live_native::tell(
                    shared,
                    project,
                    &format!("latency {}", next.latency),
                    None,
                )
                .await
            }
            LiveOp::Record => {
                crate::live_native::tell(shared, project, "record", Some("recording")).await
            }
            LiveOp::Keep { name } => {
                let directory = shared.store.repository().cache_dir().join("live");
                std::fs::create_dir_all(&directory)
                    .map_err(|error| refused(format!("{}: {error}", directory.display())))?;
                let tape = directory.join(format!("tape-{}", std::process::id()));
                let answer = crate::live_native::tell(
                    shared,
                    project,
                    &format!("keep {}", tape.display()),
                    Some("kept"),
                )
                .await;
                let kept = match &answer {
                    Some(Ok(_)) => std::fs::read(&tape)
                        .map_err(|error| format!("what was recorded cannot be read: {error}"))
                        .and_then(|bytes| {
                            let rate = crate::live_native::rate(shared, project);
                            live_keep(shared, project, file, &next, name.as_deref(), &bytes, rate)
                        }),
                    Some(Err(problem)) => Err(problem.clone()),
                    None => Err("the native engine is not playing".to_owned()),
                };
                let _ = std::fs::remove_file(&tape);
                let kept = match kept {
                    Ok((files, said)) => Kept {
                        of: next.keep,
                        files,
                        said,
                    },
                    Err(problem) => Kept {
                        of: next.keep,
                        files: Vec::new(),
                        said: format!("nothing was kept: {problem}"),
                    },
                };
                let mut live = shared.live.lock().expect("live lock");
                if let Some(state) = live.as_mut().filter(|state| state.project == *project) {
                    state.kept = Some(kept.clone());
                }
                next.kept = Some(kept);
                answer.map(|answer| answer.map(|_| Value::Null))
            }
            _ => None,
        };
        if let Some(Err(problem)) = told
            && !matches!(op, LiveOp::Keep { .. })
        {
            return Err(refused(problem));
        }
    }
    shared.emit(Event::LiveChanged {
        project: project.clone(),
    });
    Ok(Json(json!({ "project": project, "live": next })))
}

/// Writes a recording as the project's clips, with what full scale is
/// of each: the circuit is made again as it was asked, for its scales.
fn live_keep(
    shared: &Shared,
    project: &ProjectPath,
    file: &std::path::Path,
    state: &daudio_core::live::LiveState,
    name: Option<&str>,
    bytes: &[u8],
    rate: f64,
) -> Result<(Vec<String>, String), String> {
    let asked = state
        .asked
        .as_ref()
        .ok_or("nothing was asked to be played")?;
    let native = asked.native();
    let (_, source) = crate::live::made(shared, project, file, asked, rate, native)
        .map_err(|unmade| unmade.problems.join("\n"))?;
    let went = source
        .listen
        .as_ref()
        .map_or(source.into, |listen| listen.full_scale);
    let directory = file.parent().unwrap_or(file);
    crate::live::keep(directory, name, bytes, source.rate, (went, source.scale))
}

#[derive(Deserialize)]
struct LiveKept {
    project: Option<ProjectPath>,
    /// Which asking to keep it is of.
    of: u64,
    /// Samples a second of what was recorded.
    rate: f64,
    /// Why there is nothing, where the pane has nothing to send.
    said: Option<String>,
}

/// What a pane recorded, its bytes the body: frames of two numbers of
/// 32 bits, what went in and what came out, of full scale.
async fn live_kept(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<LiveKept>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, Response> {
    use daudio_core::live::Kept;
    let (project, file) = circuit_file(&shared, of.project)?;
    let state = shared
        .live
        .lock()
        .expect("live lock")
        .clone()
        .filter(|state| state.project == project && state.keep == of.of && state.kept.is_none());
    let Some(state) = state else {
        return Err(refuse(
            StatusCode::CONFLICT,
            "stale",
            "That recording was not asked to be kept, or was kept already.",
        ));
    };
    let kept = match &of.said {
        Some(why) => Err(why.clone()),
        None => live_keep(
            &shared,
            &project,
            &file,
            &state,
            state.keep_as.as_deref(),
            &body,
            of.rate,
        ),
    };
    let kept = match kept {
        Ok((files, said)) => Kept {
            of: state.keep,
            files,
            said,
        },
        Err(problem) => Kept {
            of: state.keep,
            files: Vec::new(),
            said: format!(
                "nothing was kept: {}",
                problem.chars().take(300).collect::<String>()
            ),
        },
    };
    {
        let mut live = shared.live.lock().expect("live lock");
        if let Some(now) = live
            .as_mut()
            .filter(|now| now.project == project && now.keep == state.keep)
        {
            now.kept = Some(kept.clone());
        }
    }
    shared.emit(Event::LiveChanged {
        project: project.clone(),
    });
    Ok(Json(json!({ "project": project, "kept": kept })))
}

/// A project's circuit as it is tried, compiled for what is asked.
fn live_made(
    shared: &Shared,
    project: &ProjectPath,
    file: &std::path::Path,
    asked: &daudio_core::live::Asked,
    rate: f64,
) -> Result<(crate::live::Live, crate::live::Source), Response> {
    crate::live::made(shared, project, file, asked, rate, false).map_err(|unmade| {
        refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            // Said apart: a pane plays ngspice's render where the circuit
            // has no live model, and not where something else is wrong.
            if unmade.no_model {
                "no_live_model"
            } else {
                "refused"
            },
            &unmade.problems.join("\n"),
        )
    })
}

#[derive(Deserialize)]
struct LiveModel {
    project: Option<ProjectPath>,
    /// Samples a second, for a signal that has no rate of its own.
    rate: Option<f64>,
    /// How many times a sample the model steps, for a check: what is
    /// advised if not given.
    over: Option<usize>,
    /// For a check: `true` to look for cuts first and hold the split
    /// model, `false` to forget a split and hold the whole. Not given,
    /// what is held is what is played: the split there is, or the whole.
    split: Option<bool>,
    /// For a check: the sine's frequency in hertz, its three peak
    /// voltages with commas between (`5mV,50mV,500mV`), how many
    /// decibels below the fundamental a harmonic is still compared, and
    /// how many seconds a run of ngspice may take. Each is the usual
    /// where it is not given (`live::Asked`).
    tone: Option<f64>,
    levels: Option<String>,
    floor: Option<f64>,
    within: Option<f64>,
}

impl LiveModel {
    /// What a check is asked otherwise than as usual.
    fn asked(&self) -> Result<crate::live::Asked, String> {
        use daudio_core::circuit::{Unit, parse_quantity};
        let levels = match &self.levels {
            None => None,
            Some(written) => {
                let volts: Vec<f64> = written
                    .split(',')
                    .map(|one| {
                        parse_quantity(one.trim(), Unit::Volt).ok_or_else(|| {
                            format!(
                                "`{}` is not a voltage: the levels are three peak voltages \
                                 with commas between, like 5mV,50mV,500mV",
                                one.trim()
                            )
                        })
                    })
                    .collect::<Result<_, _>>()?;
                Some(<[f64; 3]>::try_from(volts).map_err(|volts| {
                    format!(
                        "a model is held at three levels, and {} {} given",
                        volts.len(),
                        if volts.len() == 1 { "is" } else { "are" }
                    )
                })?)
            }
        };
        let asked = crate::live::Asked {
            tone: self.tone,
            levels,
            floor: self.floor.map(|below| -below.abs()),
            within: self.within,
        };
        match asked.problem() {
            Some(problem) => Err(problem),
            None => Ok(asked),
        }
    }
}

/// The model of what is asked, compiled now from the circuit as it is
/// tried, as bytes written in hexadecimal; what it was taken from and
/// leaves out; and how to read the samples that go in.
async fn live_model(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<LiveModel>,
) -> Result<Json<Value>, Response> {
    let (project, file) = circuit_file(&shared, of.project)?;
    let state = shared
        .live
        .lock()
        .expect("live lock")
        .clone()
        .filter(|state| state.project == project);
    let Some((state, asked)) = state.and_then(|state| Some((state.clone(), state.asked?))) else {
        return Err(refuse(
            StatusCode::NOT_FOUND,
            "nothing",
            "Nothing is asked to be played live.",
        ));
    };
    let rate = live_rate(of.rate)?;
    // Making a model plays sines through it, which for a large circuit
    // takes a second: not on a thread that answers other requests.
    let (live, source, stand) = {
        let (shared, project, asked) = (Arc::clone(&shared), project.clone(), asked.clone());
        tokio::task::spawn_blocking(move || {
            let made = live_made(&shared, &project, &file, &asked, rate)?;
            let stand = crate::live::stands(&shared, &project, &file, &asked, rate, false);
            Ok::<_, Response>((made.0, made.1, stand))
        })
        .await
        .map_err(|error| {
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "io",
                &format!("the model was not made: {error}"),
            )
        })??
    };
    let bytes: Vec<u8> = source
        .volts
        .iter()
        .flat_map(|volt| {
            #[allow(clippy::cast_possible_truncation)]
            (*volt as f32).to_le_bytes()
        })
        .collect();
    *shared.live_input.lock().expect("live lock") = Some((project.clone(), bytes));
    let model: String = live
        .model
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(Json(json!({
        "project": project,
        "serial": state.serial,
        "rate": source.rate,
        "model": model,
        "netlist": live.netlist,
        "input": live.input,
        "output": live.output,
        "frames": source.volts.len(),
        "scale": source.scale,
        "into": source.into,
        "said": source.said,
        "listen": source.listen.as_ref().map(|listen| json!({
            "full_scale": listen.full_scale,
            "assumed": listen.assumed,
            "channel": listen.channel,
        })),
        "controls": live.controls,
        "taken": live.taken,
        "left_out": live.left_out.iter().map(|(kind, what)| json!({ "kind": kind, "what": what })).collect::<Vec<_>>(),
        "cut": live.cut,
        "split": (!live.cut.is_empty()).then_some(crate::live::SPLIT_SAID),
        "states": live.model.states,
        "devices": live.model.devices.len(),
        "over": live.model.over,
        "advised": live.advised,
        "advice": live.advice,
        "levels": live.levels,
        "levels_said": live.levels_said,
        // How long a holding to ngspice is given unless it is asked
        // longer: whoever asks for one waits as long.
        "held_within": crate::live::HELD_WITHIN,
        "shape": live.shape.clone(),
        // What it is made of apart from where its controls stand, as
        // `/api/live/stand` says it without making a model.
        "still": stand.map(|stand| stand.still),
    })))
}

/// Where the controls of what is asked stand as its live model counts
/// them, and what the model is made of apart from that: no model is
/// made, so it is answered in the time a netlist takes to write. A
/// model that plays, made of the same and stepping as often, is this
/// circuit's with its controls turned to these.
async fn live_stand(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<LiveModel>,
) -> Result<Json<Value>, Response> {
    let (project, file) = circuit_file(&shared, of.project)?;
    let state = shared
        .live
        .lock()
        .expect("live lock")
        .clone()
        .filter(|state| state.project == project);
    let Some((state, asked)) = state.and_then(|state| Some((state.clone(), state.asked?))) else {
        return Err(refuse(
            StatusCode::NOT_FOUND,
            "nothing",
            "Nothing is asked to be played live.",
        ));
    };
    let rate = live_rate(of.rate)?;
    let Some(stand) = crate::live::stands(&shared, &project, &file, &asked, rate, false) else {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            "The circuit cannot be played live as it is.",
        ));
    };
    Ok(Json(json!({
        "project": project,
        "serial": state.serial,
        "still": stand.still,
        "controls": stand.controls,
    })))
}

/// What the model of what is asked is made of: what each part is taken
/// from, and what is left out of each kind. Nothing is kept.
async fn live_made_of(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, file) = circuit_file(&shared, of.project)?;
    let asked = shared
        .live
        .lock()
        .expect("live lock")
        .clone()
        .filter(|state| state.project == project)
        .and_then(|state| state.asked);
    let Some(asked) = asked else {
        return Err(refuse(
            StatusCode::NOT_FOUND,
            "nothing",
            "Nothing is asked to be played live.",
        ));
    };
    let (live, source) = live_made(&shared, &project, &file, &asked, crate::live::RATES[1])?;
    Ok(Json(json!({
        "project": project,
        "rate": source.rate,
        "input": live.input,
        "output": live.output,
        "said": source.said,
        "controls": live.controls,
        "taken": live.taken,
        "left_out": live.left_out.iter().map(|(kind, what)| json!({ "kind": kind, "what": what })).collect::<Vec<_>>(),
        "cut": live.cut,
        "split": (!live.cut.is_empty()).then_some(crate::live::SPLIT_SAID),
        "states": live.model.states,
        "devices": live.model.devices.len(),
        "over": live.model.over,
        "advised": live.advised,
        "advice": live.advice,
    })))
}

/// The samples that go in, as the model asked for last has them: volts,
/// 32 bits each, the low byte first.
async fn live_input(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Response, Response> {
    let (project, _) = circuit_file(&shared, of.project)?;
    let kept = shared.live_input.lock().expect("live lock").clone();
    match kept {
        Some((of, bytes)) if of == project => Ok(Response::builder()
            .header(axum::http::header::CONTENT_TYPE, "application/octet-stream")
            .header(axum::http::header::CACHE_CONTROL, "no-store")
            .body(axum::body::Body::from(bytes))
            .expect("a response")),
        _ => Err(refuse(
            StatusCode::NOT_FOUND,
            "nothing",
            "No live model was asked for: ask for the model first.",
        )),
    }
}

/// What a pane says of what it plays live. Kept, and told to nobody.
async fn live_heard(
    State(shared): State<Arc<Shared>>,
    Json(said): Json<daudio_core::live::Heard>,
) -> Json<Value> {
    let told = said.told();
    let ends = live_ends(&said);
    let mut live = shared.live.lock().expect("live lock");
    let kept = live.as_mut().is_some_and(|state| state.hear(said));
    Json(json!({ "kept": kept, "told": told, "ends": ends }))
}

/// What is said of the two ends of a playing, a piece at a time: the
/// levels, the round trip, what a browser says of its delays.
fn live_ends(heard: &daudio_core::live::Heard) -> Value {
    json!({
        "levels": heard.levels(),
        "trip": heard.round_trip(),
        "claims": heard.claims(),
        "clipped": heard.in_clipped > 0,
    })
}

/// The rate a live model is asked for at: the usual one where none is
/// said, and a refusal for one that is not offered. A model made at
/// another rate than the one asked for would be held and said as if it
/// were that one.
fn live_rate(asked: Option<f64>) -> Result<f64, Response> {
    match asked {
        None => Ok(crate::live::RATES[1]),
        Some(rate) => match crate::live::rate_problem(rate) {
            None => Ok(rate),
            Some(problem) => Err(refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                "refused",
                &problem,
            )),
        },
    }
}

/// A project's live model held to ngspice: what it does to a small
/// signal at five positions of each of its knobs, and to a sine at
/// three levels and with each knob at its ends.
async fn live_check(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<LiveModel>,
) -> Result<Json<Value>, Response> {
    // Holding a model to ngspice makes models and plays tones through
    // them between ngspice's runs, a second and more at a stretch: on
    // a thread of its own, not on one that answers other requests.
    // Whoever asked going away ends it as before: `asking` is let go
    // of with this answer, and what is made there is then dropped.
    let (asking, gone) = tokio::sync::oneshot::channel::<()>();
    let runtime = tokio::runtime::Handle::current();
    let held = tokio::task::spawn_blocking(move || {
        runtime.block_on(async {
            tokio::select! {
                held = live_checked(shared, of) => Some(held),
                _ = gone => None,
            }
        })
    })
    .await;
    drop(asking);
    match held {
        Ok(Some(held)) => held,
        Ok(None) => Err(refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "io",
            "the check was given up: nobody waits for it",
        )),
        Err(error) => Err(refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "io",
            &format!("the model was not held to ngspice: {error}"),
        )),
    }
}

/// What [`live_check`] answers, worked out where it is called.
async fn live_checked(shared: Arc<Shared>, mut of: LiveModel) -> Result<Json<Value>, Response> {
    let (project, file) = circuit_file(&shared, of.project.take())?;
    let io = |problem: String| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem);
    let library = shared.library().map_err(io)?;
    let sounds = shared.sounds().map_err(io)?;
    let (_, circuit) = circuits::read(&file)
        .map_err(|error| io(format!("the circuit cannot be read: {error}")))?;
    let rate = live_rate(of.rate)?;
    let refused = |problems: Vec<String>| {
        refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            &problems.join("\n"),
        )
    };
    if let Some(over) = of.over
        && !daudio_core::live::OVER.contains(&over)
    {
        return Err(refused(vec![format!(
            "a model steps 1, 2, 4, 8 or 16 times a sample, not {over}"
        )]));
    }
    let asked = of.asked().map_err(|problem| refused(vec![problem]))?;
    let directory = file.parent().unwrap_or(&file);
    // The circuit as the catalogue makes it ready: ngspice runs each
    // part's whole model, the live engine a fitted card where one stands
    // in for a model it cannot play.
    let parts = {
        let database = shared.database.lock().expect("database lock");
        crate::parts::all(&database).map_err(|error| io(error.to_string()))?
    };
    let ready = crate::live::ready(&circuit, &library, &parts);
    let circuit = ready.circuit.clone();
    let live =
        crate::live::compile_stepping(&circuit, &ready.playing, rate, of.over).map_err(refused)?;
    // Asked to split, cuts are looked for and it is the split model
    // that is held; ngspice runs the circuit whole either way.
    let split = if of.split == Some(true) {
        Some(
            crate::live::proposed(&circuit, &ready.playing, rate, live.model.over)
                .map_err(refused)?,
        )
    } else {
        None
    };
    // Not asked either way, the split that is played is what is held.
    let playing = shared
        .splits
        .lock()
        .expect("splits lock")
        .get(&project)
        .filter(|accepted| {
            of.split.is_none() && accepted.shape == live.shape && accepted.over == live.model.over
        })
        .map(|accepted| accepted.cuts.clone());
    let cuts = match (&split, &playing) {
        (Some((_, found)), _) => found.cuts.clone(),
        (None, Some(cuts)) => cuts.clone(),
        (None, None) => Vec::new(),
    };
    let library = crate::live::Both {
        whole: &library,
        playing: &ready.playing,
        cuts: &cuts,
    };
    let held = crate::live::check_with(
        &shared.runner,
        library,
        &sounds,
        &circuit,
        directory,
        &project,
        rate,
        of.over,
        asked,
    )
    .await
    .map_err(refused)?;
    // What a circuit with nothing that bends does to a sine is what it
    // does to a small signal, which is held already.
    let bent = if live.model.devices.is_empty() {
        Vec::new()
    } else {
        crate::live::bent_with(
            &shared.runner,
            library,
            &sounds,
            &circuit,
            directory,
            &project,
            rate,
            of.over,
            asked,
        )
        .await
        .map_err(refused)?
    };
    let tone = asked.tone.unwrap_or(crate::live::TONE);
    let mut said = format!(
        "Stepping {} a sample. {}",
        crate::live::times(live.model.over),
        crate::live::held_said(&held, rate)
    );
    if !bent.is_empty() {
        said.push(' ');
        said.push_str(&crate::live::bent_said(&bent, tone, live.model.over));
        // Why it is held at these levels where nobody asked for them,
        // or that they were asked for.
        said.push(' ');
        if asked.levels.is_none() {
            said.push_str(&live.levels_said);
        } else {
            said.push_str("The levels are the ones asked for with this check.");
        }
    }
    let meets = held.iter().all(|one| one.meets) && bent.iter().all(|one| one.meets);
    // Cuts that met the limits are what the circuit is played with
    // from now on; any other check forgets the ones there were.
    let accepted = !cuts.is_empty() && meets;
    let forgotten = {
        let mut splits = shared.splits.lock().expect("splits lock");
        if playing.is_some() {
            false
        } else if accepted {
            splits.insert(
                project.clone(),
                crate::live::Accepted {
                    shape: live.shape.clone(),
                    over: live.model.over,
                    cuts: cuts.clone(),
                },
            );
            false
        } else {
            splits.remove(&project).is_some()
        }
    };
    let groups = |groups: &[usize]| {
        groups
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    if let Some((cut, found)) = &split {
        said = if found.cuts.is_empty() {
            format!(
                "No cut makes it cheaper to solve and keeps what it does to a small signal \
                 within {} dB of the whole model's: {} were tried one at a time, and {} of \
                 them kept within that. The whole model: {said}",
                crate::live::SPLIT_WITHIN,
                found.tried,
                found.kept
            )
        } else {
            format!(
                "Split by {} ({}): its devices are solved in groups of {} voltages where \
                 the whole model has {}, which is {:.0} % of the solving, and what the split \
                 model does to a small signal is within {:.3} dB of the whole model's. The \
                 split model against ngspice, which runs the circuit whole: {said} {}",
                if cut.cut.len() == 1 {
                    "1 cut".to_owned()
                } else {
                    format!("{} cuts", cut.cut.len())
                },
                cut.cut.join("; "),
                groups(&found.after),
                groups(&found.before),
                100.0 * found.share(),
                found.differs,
                if accepted {
                    "So it is played split from now on, until the circuit is another or a \
                     check of the whole is asked: what is heard then is the split model, \
                     and is said to be."
                } else {
                    "So it is not played split."
                }
            )
        };
    } else if forgotten {
        said.push_str(" The split it was played with is forgotten: it is played whole.");
    } else if playing.is_some() {
        said = format!(
            "The split model that is played, against ngspice, which runs the circuit whole: \
             {said}"
        );
    }
    Ok(Json(json!({
        "split": split.as_ref().map(|(cut, found)| json!({
            "cuts": cut.cut,
            "before": found.before,
            "after": found.after,
            "share": found.share(),
            "differs": found.differs,
            "within": crate::live::SPLIT_WITHIN,
            "tried": found.tried,
            "kept": found.kept,
            "accepted": accepted,
        })),
        "project": project,
        "rate": rate,
        "over": live.model.over,
        "advised": live.advised,
        "limit": crate::live::LIMIT,
        "held": held,
        "bent_limit": crate::live::BENT_LIMIT,
        "floor": asked.floor.unwrap_or(crate::live::FLOOR),
        "tone": tone,
        "judged_to": crate::live::JUDGED_TO,
        "reltol": [crate::live::HELD_AT, crate::live::ASKED_AGAIN_AT],
        "agrees": crate::live::AGREES,
        "levels": asked.levels.unwrap_or(live.levels),
        // In a line, the sines no stepping there is brings within the
        // limit; nothing where there is none.
        "outside": crate::live::bent_outside(&bent, live.model.over),
        // And in brief, for the pane: the furthest and how many more.
        "outside_short": crate::live::bent_outside_short(&bent, live.model.over),
        "bent": bent,
        "meets": meets,
        "said": said,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LiveSpread {
    #[serde(default)]
    project: Option<ProjectPath>,
    #[serde(flatten)]
    asked: crate::spread::Asked,
}

/// Plays the stored circuit with its parts' values drawn within their
/// tolerances, and says how far what it does moves.
async fn live_spread(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, Response> {
    let refused = |problems: Vec<String>| {
        refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            &problems.join("\n"),
        )
    };
    let body: LiveSpread = serde_json::from_value(body).map_err(|error| {
        refused(vec![format!(
            "what is asked of a spread does not read: {error}"
        )])
    })?;
    let (project, file) = circuit_file(&shared, body.project)?;
    let io = |problem: String| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem);
    let library = shared.library().map_err(io)?;
    let sounds = shared.sounds().map_err(io)?;
    let (_, circuit) = circuits::read(&file)
        .map_err(|error| io(format!("the circuit cannot be read: {error}")))?;
    let parts = {
        let database = shared.database.lock().expect("database lock");
        crate::parts::all(&database).map_err(|error| io(error.to_string()))?
    };
    let ready = crate::live::ready(&circuit, &library, &parts);
    let directory = file.parent().unwrap_or(&file);
    let spread = crate::spread::spread(
        &shared.runner,
        crate::live::Both {
            whole: &library,
            playing: &ready.playing,
            cuts: &[],
        },
        &sounds,
        &ready.circuit,
        &parts,
        directory,
        &project,
        &body.asked,
    )
    .await
    .map_err(refused)?;
    let mut answer = json!(spread);
    answer["project"] = json!(project);
    Ok(Json(answer))
}

/// What a pane says of what it plays. Kept, and told to nobody: a pane
/// says this several times a second.
async fn play_heard(
    State(shared): State<Arc<Shared>>,
    Json(said): Json<daudio_core::playback::Heard>,
) -> Json<Value> {
    let mut playback = shared.playback.lock().expect("playback lock");
    let kept = crate::playback::heard(&mut playback, said);
    Json(json!({ "kept": kept }))
}

/// A sound of the library or a clip of the project, named to be heard
/// as it is; none for a render's sound.
fn other_sound(
    shared: &Shared,
    project: &ProjectPath,
    id: &str,
) -> Result<Option<crate::playback::Listed>, Response> {
    use crate::playback::{OF_LIBRARY, OF_PROJECT};
    if !(id.starts_with(OF_LIBRARY) || id.starts_with(OF_PROJECT)) {
        return Ok(None);
    }
    let library = shared
        .sounds()
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    crate::playback::other(
        id,
        &library,
        &shared.store.directory(project),
        &shared.store.repository().cache_dir(),
    )
    .transpose()
    .map_err(|problem| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", &problem))
}

#[derive(Deserialize)]
struct OfSound {
    project: Option<ProjectPath>,
    id: String,
}

/// One sound's file, as the render wrote it.
async fn play_sound(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfSound>,
) -> Result<Response, Response> {
    let (project, mut listed) = sounds_of(&shared, of.project)?;
    let wanted = match other_sound(&shared, &project, &of.id)? {
        Some(one) => {
            listed.push(one);
            of.id.clone()
        }
        None => of
            .id
            .parse::<daudio_core::playback::SoundId>()
            .map_err(|problem| refuse(StatusCode::BAD_REQUEST, "refused", &problem))?
            .to_string(),
    };
    let Some(one) = listed.iter().find(|one| one.sound.id == wanted) else {
        return Err(refuse(
            StatusCode::NOT_FOUND,
            "no_sound",
            &format!("there is no sound `{wanted}`"),
        ));
    };
    let bytes = std::fs::read(&one.file).map_err(|error| {
        refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "unreadable",
            &error.to_string(),
        )
    })?;
    Ok(Response::builder()
        .header("Content-Type", "audio/wav")
        .header("Cache-Control", "no-store")
        .body(bytes.into())
        .expect("a response"))
}

#[derive(Deserialize)]
struct OfRun {
    project: Option<ProjectPath>,
    /// The report's number; without one, the newest.
    id: Option<u64>,
}

/// One kept report in full, or null when there is none.
async fn sim_report(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfRun>,
) -> Result<Json<Value>, Response> {
    let (project, circuit) = read_circuit(&shared, of.project)?;
    let now = circuit
        .ok()
        .and_then(|circuit| stamp(&shared, &shared.tried(&project, &circuit)));
    let reports = kept(&shared, &project);
    let kept = reports.get(&project).and_then(|kept| match of.id {
        Some(id) => kept.iter().find(|kept| kept.id == id),
        None => kept.last(),
    });
    Ok(Json(match kept {
        Some(kept) => json!({
            "project": project,
            "id": kept.id,
            "at": kept.at,
            "stale": kept.stamp.is_none() || kept.stamp != now,
            "sine": kept.sine.map(|(frequency, amplitude)| {
                json!({ "frequency": frequency, "amplitude": amplitude })
            }),
            "report": kept.report,
        }),
        None => json!({ "project": project, "report": null }),
    }))
}

fn import_error(error: &crate::models::ImportError) -> Response {
    use crate::models::ImportError;
    let status = match error {
        ImportError::Io(_) | ImportError::Sim(_) => StatusCode::INTERNAL_SERVER_ERROR,
        ImportError::Refused(_) | ImportError::Failed(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    refuse(status, error.code(), &error.to_string())
}

/// Every model there is: the app's and the ones brought in.
async fn models_list(State(shared): State<Arc<Shared>>) -> Result<Json<Value>, Response> {
    let database = shared.database.lock().expect("database lock");
    let (library, notes) = crate::models::library(&database)
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    let models: Vec<crate::models::Listed> = library
        .models()
        .map(|model| crate::models::Listed::of(model, true))
        .collect();
    Ok(Json(json!({ "models": models, "notes": notes })))
}

/// Brings models in: each is run in the test circuit of its kind, and all
/// are written or none.
async fn models_import(
    State(shared): State<Arc<Shared>>,
    Json(import): Json<crate::models::Import>,
) -> Result<Json<Value>, Response> {
    let library = shared
        .library()
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let (models, imported) = crate::models::prepare(&shared.runner, &library, &import, &today)
        .await
        .map_err(|error| import_error(&error))?;
    shared
        .database
        .lock()
        .expect("database lock")
        .put_models(&models)
        .map_err(|error| {
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database",
                &error.to_string(),
            )
        })?;
    Ok(Json(json!(imported)))
}

#[derive(Deserialize)]
struct ModelName {
    name: String,
}

/// Takes an imported model out; its text goes to the trash.
async fn models_remove(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<ModelName>,
) -> Result<Json<Value>, Response> {
    let mut database = shared.database.lock().expect("database lock");
    let removed = crate::models::remove(&mut database, shared.store.repository(), &body.name)
        .map_err(|error| import_error(&error))?;
    Ok(Json(json!({ "removed": removed })))
}

fn ref_error(error: &crate::refs::RefError) -> Response {
    use crate::refs::RefError;
    let status = match error {
        RefError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        RefError::Refused(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    refuse(status, error.code(), &error.to_string())
}

/// What there is to read about a project: its own references, and for
/// each component with a part, the part's datasheet and references.
async fn refs_linked(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, circuit) = read_circuit(&shared, of.project)?;
    let own = crate::refs::of_project(&shared.store.directory(&project))
        .map_err(|error| ref_error(&error))?;
    let (catalogue, library, notes) = {
        let database = shared.database.lock().expect("database lock");
        let catalogue = crate::parts::all(&database).map_err(|error| part_error(&error))?;
        let (library, notes) =
            crate::refs::library(&database).map_err(|error| ref_error(&error))?;
        (catalogue, library, notes)
    };
    let linked = match &circuit {
        Ok(circuit) => crate::refs::linked(&catalogue, &library, &own, circuit),
        Err(_) => crate::refs::Linked {
            project: own.references,
            ..crate::refs::Linked::default()
        },
    };
    Ok(Json(json!({
        "project": project,
        "references": linked.project,
        "components": linked.components,
        "notes": notes,
    })))
}

/// Records a reference about a part. A project's own are written in its
/// folder by whoever records them, and the tree's watcher says so.
async fn refs_add(
    State(shared): State<Arc<Shared>>,
    Json(new): Json<crate::refs::New>,
) -> Result<Json<Value>, Response> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let added = {
        let mut database = shared.database.lock().expect("database lock");
        crate::refs::add_to_library(&mut database, shared.store.repository(), &new, &today)
            .map_err(|error| ref_error(&error))?
    };
    shared.emit(Event::RefsChanged { project: None });
    shared.emit(Event::PartsChanged);
    Ok(Json(json!(added)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RefId {
    id: String,
    #[serde(default)]
    part: Option<String>,
}

/// Takes a reference about a part out; its record goes to the trash.
async fn refs_remove(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<RefId>,
) -> Result<Json<Value>, Response> {
    let removed = {
        let mut database = shared.database.lock().expect("database lock");
        crate::refs::remove_from_library(
            &mut database,
            shared.store.repository(),
            &body.id,
            body.part.as_deref(),
        )
        .map_err(|error| ref_error(&error))?
    };
    shared.emit(Event::RefsChanged { project: None });
    Ok(Json(json!({ "removed": removed })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MeasureRun {
    #[serde(default)]
    project: Option<ProjectPath>,
    #[serde(default)]
    conditions: daudio_core::measure::Conditions,
    /// The quantities wanted; every one if none is named.
    #[serde(default)]
    quantities: Vec<String>,
    /// The circuit as a commit of the projects repository has it, in
    /// place of the one that is there now.
    #[serde(default)]
    commit: Option<String>,
}

/// Measures a project's circuit and keeps what was measured, with the
/// circuit's hash and the commit it stands at.
async fn measure_run(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<MeasureRun>,
) -> Result<Json<Value>, Response> {
    use crate::sim::RunError;
    let refused = |error: &RunError| {
        let status = match error {
            RunError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
        refuse(status, error.code(), &error.to_string())
    };
    let unprocessable =
        |problem: &str| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", problem);
    let (project, circuit) = read_circuit(&shared, body.project)?;
    let git = shared.versions.runner();
    let repository = shared.store.repository();
    let (circuit, revision, changed) = match &body.commit {
        Some(commit) => {
            let (hash, circuit) = crate::measure::circuit_at(git, repository, &project, commit)
                .map_err(|problem| unprocessable(&problem))?;
            (circuit, hash, false)
        }
        None => {
            let circuit = circuit.map_err(|problem| {
                refused(&RunError::Io(format!(
                    "the circuit cannot be read: {problem}"
                )))
            })?;
            let (revision, changed) = crate::measure::revision(git, repository, &project);
            (circuit, revision, changed)
        }
    };
    let library = shared
        .library()
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    let hash = crate::measure::circuit_hash(&circuit, &library).map_err(|error| refused(&error))?;
    let directory = shared.store.directory(&project);
    let found = crate::measure::measure(
        &shared.runner,
        &library,
        &circuit,
        &directory,
        &project,
        &body.conditions,
        &body.quantities,
    )
    .await
    .map_err(|error| refused(&error))?;
    let mut measurement = daudio_core::measure::Measurement {
        project,
        serial: None,
        circuit: hash,
        revision,
        changed,
        day: today(),
        conditions: body.conditions,
        values: found.values,
        missing: found.missing,
    };
    let kept = {
        let mut database = shared.database.lock().expect("database lock");
        let serial = crate::measure::record(&mut database, &measurement)
            .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
        // As it is kept: the day and the commit are those of the first
        // time, where it was measured before.
        crate::measure::history(&database, &measurement.project)
            .ok()
            .and_then(|all| all.into_iter().find(|kept| kept.serial == Some(serial)))
    };
    if let Some(kept) = kept {
        measurement.serial = kept.serial;
        measurement.day = kept.day;
        measurement.revision = kept.revision;
        measurement.changed = kept.changed;
    }
    Ok(Json(json!(measurement)))
}

/// What was measured of a project, the oldest first.
async fn measure_history(
    State(shared): State<Arc<Shared>>,
    Query(wanted): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, _) = read_circuit(&shared, wanted.project)?;
    let database = shared.database.lock().expect("database lock");
    let measurements = crate::measure::history(&database, &project)
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    Ok(Json(
        json!({ "project": project, "measurements": measurements }),
    ))
}

/// The largest file dropped on a pane that is taken: 256 MB.
const DROP_LIMIT: usize = 256 * 1024 * 1024;

fn sound_error(error: &crate::sounds::SoundError) -> Response {
    use crate::sounds::SoundError;
    let status = match error {
        SoundError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        SoundError::NotFound(_) => StatusCode::NOT_FOUND,
        SoundError::Missing(_) => StatusCode::CONFLICT,
        SoundError::Refused(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    refuse(status, error.code(), &error.to_string())
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[derive(Deserialize)]
struct SoundsWanted {
    #[serde(default)]
    text: String,
    instrument: Option<String>,
}

/// The sounds of the library that answer a search, with what a record
/// can say: the instruments, the ways of capture and the licences.
async fn sounds_list(
    State(shared): State<Arc<Shared>>,
    Query(wanted): Query<SoundsWanted>,
) -> Result<Json<Value>, Response> {
    use daudio_core::sound::{CAPTURES, INSTRUMENTS, LICENCES};
    let library = shared
        .sounds()
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    let instrument = wanted.instrument.as_deref().filter(|name| !name.is_empty());
    let sounds: Vec<Value> = library
        .search(&wanted.text, instrument)
        .into_iter()
        .map(|sound| {
            let mut value = json!(sound);
            value["present"] = json!(library.present(sound));
            value["line"] = json!(library.line(sound));
            value["text"] = json!(sound.text());
            value
        })
        .collect();
    let named = |pairs: &[(&str, &str)]| -> Vec<Value> {
        pairs
            .iter()
            .map(|(name, about)| json!({ "name": name, "about": about }))
            .collect()
    };
    Ok(Json(json!({
        "sounds": sounds,
        "unread": library.unread,
        "instruments": named(&INSTRUMENTS),
        "captures": named(&CAPTURES),
        "licences": LICENCES
            .iter()
            .map(|licence| json!({ "id": licence.id, "name": licence.name, "credit": licence.credit }))
            .collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
struct PictureWanted {
    name: String,
    columns: Option<usize>,
}

/// A sound to look at: its envelope and its levels.
async fn sounds_picture(
    State(shared): State<Arc<Shared>>,
    Query(wanted): Query<PictureWanted>,
) -> Result<Json<Value>, Response> {
    let library = shared
        .sounds()
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    let columns = wanted.columns.unwrap_or(600).clamp(16, 4000);
    let picture = crate::sounds::picture(&library, &wanted.name, columns)
        .map_err(|error| sound_error(&error))?;
    Ok(Json(json!(picture)))
}

/// Adds a sound from a file on this computer.
async fn sounds_add(
    State(shared): State<Arc<Shared>>,
    Json(new): Json<crate::sounds::New>,
) -> Result<Json<Value>, Response> {
    let added = {
        let mut database = shared.database.lock().expect("database lock");
        crate::sounds::add(&mut database, shared.store.repository(), &new, &today())
            .map_err(|error| sound_error(&error))?
    };
    shared.emit(Event::SoundsChanged);
    Ok(Json(json!(added)))
}

/// What a file dropped on a pane is: everything of a `New` but the file,
/// which is the request's body, and the name the file had.
#[derive(Deserialize)]
struct Dropped {
    file: String,
    name: Option<String>,
    instrument: String,
    capture: String,
    full_scale: Option<String>,
    licence: String,
    #[serde(default)]
    by: String,
    #[serde(default)]
    note: String,
}

/// Adds a sound from a file dropped on a pane: its bytes are the body.
async fn sounds_drop(
    State(shared): State<Arc<Shared>>,
    Query(dropped): Query<Dropped>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, Response> {
    // Refused before the bytes are written anywhere.
    if let Some(problem) = daudio_core::sound::keeping_problem(&dropped.licence, &dropped.by) {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            &format!("this sound is not kept: {problem}"),
        ));
    }
    let io =
        |error: std::io::Error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &error.to_string());
    // Under a name of ours: the dropped file's own name is only said.
    let directory = shared.store.repository().cache_dir().join("dropped");
    std::fs::create_dir_all(&directory).map_err(io)?;
    let held = {
        use sha2::Digest as _;
        let hash = sha2::Sha256::digest(&body);
        let name: String = hash.iter().take(8).map(|b| format!("{b:02x}")).collect();
        directory.join(name)
    };
    std::fs::write(&held, &body).map_err(io)?;
    let name = dropped
        .name
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| crate::sounds::name_from(&dropped.file));
    let new = crate::sounds::New {
        file: held.clone(),
        name: Some(name),
        instrument: dropped.instrument,
        capture: dropped.capture,
        full_scale: dropped.full_scale.filter(|scale| !scale.is_empty()),
        source: None,
        licence: dropped.licence,
        by: dropped.by,
        // Where it came from is the name the file had, and nothing of
        // where it was.
        from: Some(
            dropped
                .file
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect(),
        ),
        note: dropped.note,
    };
    let added = {
        let mut database = shared.database.lock().expect("database lock");
        crate::sounds::add(&mut database, shared.store.repository(), &new, &today())
    };
    let _ = std::fs::remove_file(&held);
    let added = added.map_err(|error| sound_error(&error))?;
    shared.emit(Event::SoundsChanged);
    Ok(Json(json!(added)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SoundMade {
    name: String,
    signal: daudio_core::generator::Generated,
    /// Seconds.
    time: Option<f64>,
}

/// Keeps what the signal generator makes as a sound of the library.
async fn sounds_make(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<SoundMade>,
) -> Result<Json<Value>, Response> {
    let added = {
        let mut database = shared.database.lock().expect("database lock");
        crate::sounds::make(
            &mut database,
            shared.store.repository(),
            &body.name,
            &body.signal,
            body.time,
            &today(),
        )
        .map_err(|error| sound_error(&error))?
    };
    shared.emit(Event::SoundsChanged);
    Ok(Json(json!(added)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SoundRestored {
    name: String,
    /// The file that was fetched or found again, on this computer.
    file: std::path::PathBuf,
}

/// Puts back the file of a sound whose file is absent, if it is the
/// same bytes.
async fn sounds_restore(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<SoundRestored>,
) -> Result<Json<Value>, Response> {
    let library = shared
        .sounds()
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    let sound = crate::sounds::restore(&library, &body.name, &body.file)
        .map_err(|error| sound_error(&error))?;
    shared.emit(Event::SoundsChanged);
    Ok(Json(json!({ "restored": sound })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SoundNamed {
    name: String,
    #[serde(default)]
    project: Option<ProjectPath>,
}

/// Copies a sound of the library into a project's `audio/`, as a clip.
async fn sounds_copy(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<SoundNamed>,
) -> Result<Json<Value>, Response> {
    let (project, _) = read_circuit(&shared, body.project)?;
    let library = shared
        .sounds()
        .map_err(|problem| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem))?;
    let file = crate::sounds::copy(&library, &body.name, &shared.store.directory(&project))
        .map_err(|error| sound_error(&error))?;
    Ok(Json(json!({ "project": project, "file": file })))
}

/// Takes a sound out of the library; its record and its file go to the
/// trash.
async fn sounds_remove(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<SoundNamed>,
) -> Result<Json<Value>, Response> {
    let removed = {
        let mut database = shared.database.lock().expect("database lock");
        crate::sounds::remove(&mut database, shared.store.repository(), &body.name)
            .map_err(|error| sound_error(&error))?
    };
    shared.emit(Event::SoundsChanged);
    Ok(Json(json!({ "removed": removed })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SoundRenamed {
    name: String,
    to: String,
}

/// Calls a sound of the library something else.
async fn sounds_rename(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<SoundRenamed>,
) -> Result<Json<Value>, Response> {
    let renamed = {
        let mut database = shared.database.lock().expect("database lock");
        crate::sounds::rename(
            &mut database,
            shared.store.repository(),
            &body.name,
            &body.to,
        )
        .map_err(|error| sound_error(&error))?
    };
    shared.emit(Event::SoundsChanged);
    Ok(Json(json!({ "renamed": renamed })))
}

/// The clips in a project's `audio/`, as `daudio audio list` has them:
/// each with its line, and whether it can be played.
async fn audio_list(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfProject>,
) -> Result<Json<Value>, Response> {
    let (project, _) = circuit_file(&shared, of.project)?;
    let clips = crate::audio::clips(&shared.store.directory(&project))
        .map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &error.to_string()))?;
    let clips: Vec<Value> = clips
        .iter()
        .map(|clip| {
            json!({
                "file": clip.file,
                "line": clip.line(),
                "plays": clip.sound.is_ok(),
                "seconds": clip.sound.as_ref().ok().map(|found| found.0),
            })
        })
        .collect();
    Ok(Json(json!({ "project": project, "clips": clips })))
}

fn part_error(error: &crate::parts::PartError) -> Response {
    use crate::parts::PartError;
    let status = match error {
        PartError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        PartError::Refused(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    refuse(status, error.code(), &error.to_string())
}

/// Every part of the catalogue.
async fn parts_list(State(shared): State<Arc<Shared>>) -> Result<Json<Value>, Response> {
    let database = shared.database.lock().expect("database lock");
    let parts = crate::parts::all(&database).map_err(|error| part_error(&error))?;
    Ok(Json(json!({ "parts": parts })))
}

/// The parts a search finds.
async fn parts_search(
    State(shared): State<Arc<Shared>>,
    Json(query): Json<daudio_core::parts::Query>,
) -> Result<Json<Value>, Response> {
    let database = shared.database.lock().expect("database lock");
    let parts = crate::parts::all(&database).map_err(|error| part_error(&error))?;
    let found = crate::parts::search(&parts, &query).map_err(|error| part_error(&error))?;
    Ok(Json(json!({ "parts": found })))
}

/// Adds a part to the catalogue.
async fn parts_add(
    State(shared): State<Arc<Shared>>,
    Json(part): Json<daudio_core::parts::Part>,
) -> Result<Json<Value>, Response> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let added = {
        let mut database = shared.database.lock().expect("database lock");
        crate::parts::add(&mut database, part, &today).map_err(|error| part_error(&error))?
    };
    shared.emit(Event::PartsChanged);
    Ok(Json(json!({ "part": added })))
}

/// Gives the catalogue what the seed has gained since it was made.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct SeedAsk {
    /// One part to give the seed's values where its record says
    /// otherwise.
    #[serde(default)]
    take: Option<String>,
    /// Which of them, by name; all that differ with none.
    #[serde(default)]
    figures: Vec<String>,
}

/// Gives the catalogue what the seed has and it lacks; or, with `take`,
/// gives one part the seed's values where its own differ.
async fn parts_seed(
    State(shared): State<Arc<Shared>>,
    Json(ask): Json<SeedAsk>,
) -> Result<Json<Value>, Response> {
    if let Some(id) = &ask.take {
        let (part, taken) = {
            let mut database = shared.database.lock().expect("database lock");
            crate::parts::take_seed_of(&mut database, id, &ask.figures)
                .map_err(|error| part_error(&error))?
        };
        shared.emit(Event::PartsChanged);
        return Ok(Json(json!({ "part": part, "taken": taken })));
    }
    if !ask.figures.is_empty() {
        return Err(part_error(&crate::parts::PartError::Refused(vec![
            "`figures` are those of the one part named by `take`".to_owned(),
        ])));
    }
    let gained = {
        let mut database = shared.database.lock().expect("database lock");
        crate::parts::take_seed(&mut database).map_err(|error| part_error(&error))?
    };
    if !gained.is_empty() {
        shared.emit(Event::PartsChanged);
    }
    Ok(Json(json!({ "gained": gained })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartEdit {
    id: String,
    #[serde(default)]
    change: daudio_core::parts::Change,
}

/// Changes a part of the catalogue.
async fn parts_edit(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<PartEdit>,
) -> Result<Json<Value>, Response> {
    // A figure said to be somebody's with no day is of today.
    let mut change = body.change.clone();
    for from in change.from.values_mut() {
        if from.day.trim().is_empty() {
            from.day = today();
        }
    }
    let (part, changed) = {
        let mut database = shared.database.lock().expect("database lock");
        crate::parts::edit(&mut database, &body.id, &change).map_err(|error| part_error(&error))?
    };
    if changed {
        shared.emit(Event::PartsChanged);
    }
    Ok(Json(json!({ "part": part, "changed": changed })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartId {
    id: String,
}

/// Gets, takes, keeps or forgets a part's live figures.
async fn parts_live(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, Response> {
    let id = body["id"].as_str().unwrap_or_default().to_owned();
    let mut asked = body;
    if let Some(fields) = asked.as_object_mut() {
        fields.remove("id");
    }
    let asked: crate::reduce::Asked = serde_json::from_value(asked).map_err(|error| {
        refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            &format!("what is asked of a part's live figures does not read: {error}"),
        )
    })?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let done = crate::reduce::change(&shared, &id, asked, &today)
        .await
        .map_err(|error| part_error(&error))?;
    if done.changed {
        shared.emit(Event::PartsChanged);
    }
    Ok(Json(json!(done)))
}

/// Takes a part out of the catalogue; its record goes to the trash.
async fn parts_remove(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<PartId>,
) -> Result<Json<Value>, Response> {
    let removed = {
        let mut database = shared.database.lock().expect("database lock");
        crate::parts::remove(&mut database, shared.store.repository(), &body.id)
            .map_err(|error| part_error(&error))?
    };
    shared.emit(Event::PartsChanged);
    Ok(Json(json!({ "removed": removed })))
}

fn edit_error(error: &EditError) -> Response {
    let status = match error {
        EditError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        EditError::Unreadable(_) | EditError::History(_) => StatusCode::CONFLICT,
        EditError::Refused(_) | EditError::Problems(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    refuse(status, error.code(), &error.to_string())
}

fn edited(project: &ProjectPath, edited: &circuits::Edited) -> Json<Value> {
    Json(json!({
        "project": project,
        "changes": edited.changes,
        "problems": edited.problems,
        "changed": edited.before != edited.after,
    }))
}

#[derive(Deserialize)]
struct Edit {
    #[serde(default)]
    project: Option<ProjectPath>,
    ops: Vec<CircuitOp>,
    /// Refuse a change that adds a problem.
    #[serde(default)]
    strict: bool,
}

fn board_error(error: &crate::boards::BoardError) -> Response {
    use crate::boards::BoardError;
    let status = match error {
        BoardError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        BoardError::Missing => StatusCode::NOT_FOUND,
        BoardError::Unreadable(_) | BoardError::Circuit(_) | BoardError::Exists => {
            StatusCode::CONFLICT
        }
        BoardError::Refused(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    refuse(status, error.code(), &error.to_string())
}

/// The project a board's route is about, its directory, and the parts
/// catalogue its footprints are chosen from.
fn board_of(
    shared: &Shared,
    project: Option<ProjectPath>,
) -> Result<
    (
        ProjectPath,
        std::path::PathBuf,
        Vec<daudio_core::parts::Part>,
    ),
    Response,
> {
    let (project, file) = circuit_file(shared, project)?;
    let directory = file.parent().expect("a file is in a directory").to_owned();
    let catalogue = {
        let database = shared.database.lock().expect("database lock");
        crate::parts::all(&database).map_err(|error| part_error(&error))?
    };
    Ok((project, directory, catalogue))
}

/// A project's board, what is left to do on it, and where its pads and
/// unmade connections are. `exists` is false, and nothing else is
/// there, for a project that has no board yet.
async fn board_view(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfBoard>,
) -> Result<Json<Value>, Response> {
    use daudio_core::board::scene::{STYLE, Seen, drawing};
    let back = match of.side.as_deref() {
        None | Some("front") => false,
        Some("back") => true,
        Some(_) => {
            return Err(refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                "refused",
                "`side` is front or back",
            ));
        }
    };
    let (project, directory, catalogue) = board_of(&shared, of.project)?;
    match crate::boards::view(&directory, &catalogue) {
        Ok(view) => {
            let circuit =
                crate::boards::circuit(&directory).map_err(|error| board_error(&error))?;
            let seen = Seen { back, layers: None };
            let mut answer = serde_json::to_value(&view).expect("a view is plain data");
            answer["project"] = json!(project);
            answer["exists"] = json!(true);
            answer["scene"] = json!(drawing(&view.board, &circuit, &catalogue, seen));
            answer["style"] = json!(STYLE);
            answer["classes_style"] = json!(daudio_core::board::scene::classes_style(&circuit));
            answer["results"] =
                results(&shared, &project, &circuit, &Over::Board(&view.board, seen));
            Ok(Json(answer))
        }
        Err(crate::boards::BoardError::Missing) => {
            Ok(Json(json!({ "project": project, "exists": false })))
        }
        Err(error) => Err(board_error(&error)),
    }
}

#[derive(Deserialize)]
struct OfEnclosure {
    project: Option<ProjectPath>,
    /// `flat` unless `solid`: the box, and not its panels side by side.
    look: Option<String>,
    /// How far the box is turned, in degrees.
    turn: Option<i32>,
}

/// A project's enclosure as the pane draws it, with what is left to do
/// and wrong with it. `exists` is false, and nothing else is there, for
/// a project that has no box of a known size yet.
async fn enclosure_view(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfEnclosure>,
) -> Result<Json<Value>, Response> {
    use daudio_core::enclosure::scene::{STYLE, Seen, drawing};
    let solid = match of.look.as_deref() {
        None | Some("flat") => false,
        Some("solid") => true,
        Some(_) => {
            return Err(refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                "refused",
                "`look` is flat or solid",
            ));
        }
    };
    let turn = of.turn.unwrap_or(0);
    if !(-3600..=3600).contains(&turn) {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "refused",
            "`turn` is degrees, a whole number",
        ));
    }
    let (project, directory, catalogue) = board_of(&shared, of.project)?;
    let unreadable = |error: &dyn std::fmt::Display| {
        refuse(StatusCode::CONFLICT, "unreadable", &error.to_string())
    };
    let enclosure = crate::enclosure::kept(&directory).map_err(|error| unreadable(&error))?;
    if enclosure
        .shape
        .as_ref()
        .and_then(daudio_core::enclosure::Shape::size)
        .is_none()
    {
        return Ok(Json(json!({ "project": project, "exists": false })));
    }
    let circuit = crate::boards::circuit(&directory).map_err(|error| board_error(&error))?;
    let seen = Seen { solid, turn };
    let check = crate::enclosure::check(&directory, &enclosure, &circuit, &catalogue);
    Ok(Json(json!({
        "project": project,
        "exists": true,
        "enclosure": enclosure,
        "check": check,
        "said": enclosure.text(&check),
        "scene": drawing(&enclosure, &circuit, &catalogue, seen),
        "style": STYLE,
        "results": results(&shared, &project, &circuit, &Over::Enclosure(&enclosure, seen)),
    })))
}

#[derive(Deserialize)]
struct OfChassis {
    project: Option<ProjectPath>,
}

/// A project's chassis as its pane shows it: the box's look and each
/// thing on it in words, the panels side by side as pieces, what is
/// left to do and wrong, and the names there are to choose among. With
/// no box of a known size yet, `exists` is false and only the choices
/// are there.
async fn chassis_view(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfChassis>,
) -> Result<Json<Value>, Response> {
    use daudio_core::enclosure::scene::{STYLE, Seen, drawing};
    let (project, directory, catalogue) = board_of(&shared, of.project)?;
    let unreadable = |error: &dyn std::fmt::Display| {
        refuse(StatusCode::CONFLICT, "unreadable", &error.to_string())
    };
    let enclosure = crate::enclosure::kept(&directory).map_err(|error| unreadable(&error))?;
    let circuit = crate::boards::circuit(&directory).map_err(|error| board_error(&error))?;
    let materials: Vec<&str> = catalogue
        .iter()
        .filter(|part| part.kind == daudio_core::enclosure::MATERIAL)
        .map(|part| part.id.as_str())
        .collect();
    let choices = daudio_core::enclosure::chassis::choices();
    let Some(chassis) = enclosure.chassis(&circuit) else {
        return Ok(Json(json!({
            "project": project,
            "exists": false,
            "choices": choices,
            "materials": materials,
        })));
    };
    let check = crate::enclosure::check(&directory, &enclosure, &circuit, &catalogue);
    let seen = Seen {
        solid: false,
        turn: 0,
    };
    // A candidate's picture is of the box as it is: its key is another
    // whenever anything of the box is.
    let as_it_is = {
        use sha2::Digest as _;
        let hash = sha2::Sha256::digest(
            serde_json::to_vec(&enclosure).expect("an enclosure is plain data"),
        );
        hash.iter()
            .take(8)
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let candidates: Vec<Value> = enclosure
        .candidates
        .iter()
        .map(|candidate| {
            json!({
                "id": candidate.id,
                "of": candidate.of(),
                "by": candidate.by,
                "model": candidate.model,
                "made": candidate.made,
                "said": enclosure.candidate_said(candidate),
                "chosen": enclosure.is_chosen(candidate),
                "look": format!("{}-{as_it_is}", candidate.id),
            })
        })
        .collect();
    Ok(Json(json!({
        "project": project,
        "exists": true,
        "chassis": chassis,
        "candidates": candidates,
        "check": check,
        "scene": drawing(&enclosure, &circuit, &catalogue, seen),
        "style": STYLE,
        "choices": choices,
        "materials": materials,
    })))
}

#[derive(Deserialize)]
struct EnclosureEdit {
    #[serde(default)]
    project: Option<ProjectPath>,
    ops: Vec<daudio_core::enclosure::EnclosureOp>,
}

/// Changes a project's enclosure: see `EnclosureOp`. All of the
/// operations or none; the answer says what each did and what is now
/// left to do and wrong.
async fn enclosure_edit(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<EnclosureEdit>,
) -> Result<Json<Value>, Response> {
    let (project, directory, catalogue) = board_of(&shared, body.project)?;
    let circuit = crate::boards::circuit(&directory).map_err(|error| board_error(&error))?;
    // One change at a time: the lock is held from the read to the write.
    let _one = shared.history.lock().expect("history lock");
    let said =
        crate::enclosure::edit(&directory, &circuit, &catalogue, &body.ops).map_err(|error| {
            refuse(
                match error {
                    crate::enclosure::EnclosureError::Refused(_) => {
                        StatusCode::UNPROCESSABLE_ENTITY
                    }
                    crate::enclosure::EnclosureError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
                },
                error.code(),
                &error.to_string(),
            )
        })?;
    let enclosure = crate::enclosure::kept(&directory)
        .map_err(|error| refuse(StatusCode::CONFLICT, "unreadable", &error.to_string()))?;
    let check = crate::enclosure::check(&directory, &enclosure, &circuit, &catalogue);
    shared.emit(Event::EnclosureChanged {
        project: project.clone(),
    });
    Ok(Json(
        json!({ "project": project, "result": said, "check": check }),
    ))
}

#[derive(Deserialize)]
struct OfSolid {
    project: Option<ProjectPath>,
    /// How far the lid is lifted off, in micrometres.
    apart: Option<i32>,
}

/// A project's enclosure as solids for a page to shade and turn, with
/// the look a command last asked for.
async fn enclosure_solid(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfSolid>,
) -> Result<Json<Value>, Response> {
    let (project, directory, _) = board_of(&shared, of.project)?;
    let enclosure = crate::enclosure::kept(&directory)
        .map_err(|error| refuse(StatusCode::CONFLICT, "unreadable", &error.to_string()))?;
    let look = shared
        .looks
        .lock()
        .expect("looks lock")
        .get(&project)
        .copied()
        .unwrap_or_default();
    let apart = of.apart.unwrap_or(look.apart).clamp(0, 500_000);
    let board = crate::enclosure::board(&directory);
    let Some(model) = enclosure.model(board.as_ref(), apart) else {
        return Ok(Json(json!({ "project": project, "exists": false })));
    };
    Ok(Json(json!({
        "project": project,
        "exists": true,
        "model": model.json(enclosure.finish.as_deref()),
        "look": look,
        "looks": daudio_core::enclosure::shade::LOOKS
            .map(|(name, orbit)| json!({ "name": name, "orbit": orbit })),
    })))
}

#[derive(Deserialize)]
struct OfCandidate {
    project: Option<ProjectPath>,
    id: String,
    /// The picture's side in pixels; 360 unless said.
    size: Option<u32>,
    /// The ground it stands on, as six hex figures.
    ground: Option<String>,
}

/// A candidate for a project's artwork on the box as it would stand, as
/// a PNG: the box shaded with the candidate's picture on its panel and
/// the real things over it. Nothing is kept, and nobody is asked.
async fn enclosure_candidate(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfCandidate>,
) -> Result<Response, Response> {
    let refused = |problem: &str| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", problem);
    let (_, directory, _) = board_of(&shared, of.project)?;
    let size = of.size.unwrap_or(360);
    if !(64..=1024).contains(&size) {
        return Err(refused("a candidate is shown 64 to 1024 pixels a side"));
    }
    let ground = match of.ground.as_deref() {
        None => [0x16, 0x18, 0x1b],
        Some(text) => match (text.len(), u32::from_str_radix(text, 16)) {
            (6, Ok(colour)) => {
                let [_, red, green, blue] = colour.to_be_bytes();
                [red, green, blue]
            }
            _ => return Err(refused("`ground` is a colour as six hex figures")),
        },
    };
    let enclosure = crate::enclosure::kept(&directory)
        .map_err(|error| refuse(StatusCode::CONFLICT, "unreadable", &error.to_string()))?;
    // Shading is work: off the threads that answer.
    let picture = tokio::task::spawn_blocking(move || {
        crate::enclosure::candidate_look(&directory, &enclosure, &of.id, [size, size], ground)
    })
    .await
    .map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &error.to_string()))?
    .map_err(|error| match error {
        crate::enclosure::EnclosureError::Refused(problem) => refused(&problem),
        crate::enclosure::EnclosureError::Io(problem) => {
            refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &problem)
        }
    })?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "image/png"),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        picture.bytes,
    )
        .into_response())
}

/// How a project's solid enclosure is to be looked at: the pane that
/// shows it is told.
async fn enclosure_look(
    State(shared): State<Arc<Shared>>,
    Json(mut body): Json<Value>,
) -> Result<Json<Value>, Response> {
    use daudio_core::enclosure::shade::Look;
    let refused = |problem: &str| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", problem);
    let chosen = match body.as_object_mut().and_then(|body| body.remove("project")) {
        None | Some(Value::Null) => None,
        Some(project) => Some(
            serde_json::from_value::<ProjectPath>(project)
                .map_err(|error| refused(&format!("`project` is not a project: {error}")))?,
        ),
    };
    let look: Look = serde_json::from_value(body).map_err(|error| {
        refused(&format!(
            "not a look (`orbit`, `apart`, `section`, `ghost`): {error}"
        ))
    })?;
    if let Some(problem) = look.problem() {
        return Err(refused(&problem));
    }
    let (project, _, _) = board_of(&shared, chosen)?;
    shared
        .looks
        .lock()
        .expect("looks lock")
        .insert(project.clone(), look);
    shared.emit(Event::EnclosureLook {
        project: project.clone(),
    });
    Ok(Json(
        json!({ "project": project, "look": look, "said": look.said() }),
    ))
}

#[derive(Deserialize)]
struct OfBoard {
    project: Option<ProjectPath>,
    /// The side it is seen from: `front` unless `back`.
    side: Option<String>,
}

/// The last run at rest of a project's circuit, if the circuit is still
/// the one it measured; why there is none to go by where it is not.
fn fresh_rest(shared: &Shared, project: &ProjectPath) -> Result<crate::sim::AtRest, String> {
    let found = shared
        .at_rest
        .lock()
        .expect("results lock")
        .get(project)
        .cloned()
        .ok_or("it has not been run at rest since the backend started")?;
    let circuit = read_circuit(shared, Some(project.clone()))
        .ok()
        .and_then(|(_, circuit)| circuit.ok())
        .ok_or("its circuit cannot be read")?;
    if stamp(shared, &circuit).as_deref() == Some(found.stamp.as_str()) {
        Ok(found)
    } else {
        Err("it has changed since it was last run at rest".to_owned())
    }
}

fn board_edited(project: &ProjectPath, edited: &crate::boards::Edited) -> Json<Value> {
    let mut answer = serde_json::to_value(edited).expect("an edit is plain data");
    answer["project"] = json!(project);
    Json(answer)
}

#[derive(Deserialize)]
struct BoardStart {
    #[serde(default)]
    project: Option<ProjectPath>,
    /// Across and down, in micrometres, for a rectangle as its edge.
    #[serde(default)]
    size: Option<daudio_core::board::Point>,
}

/// Starts a project's board from its circuit.
async fn board_start(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<BoardStart>,
) -> Result<Json<Value>, Response> {
    let (project, directory, catalogue) = board_of(&shared, body.project)?;
    // One change at a time, to a circuit or its board.
    let rest = fresh_rest(&shared, &project);
    let _one = shared.history.lock().expect("history lock");
    let mut made = crate::boards::start_at(
        &directory,
        &catalogue,
        body.size,
        rest.as_ref().ok().map(|found| &found.point),
    )
    .map_err(|error| board_error(&error))?;
    if let Err(why) = &rest {
        made.changes.push(crate::boards::without_a_run(why));
    }
    Ok(board_edited(&project, &made))
}

#[derive(Deserialize)]
struct BoardEdit {
    #[serde(default)]
    project: Option<ProjectPath>,
    ops: Vec<daudio_core::board::BoardOp>,
}

/// Changes a project's board: see `BoardOp`. All of the operations or
/// none; the answer says what each did and what is now left to do.
async fn board_edit(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<BoardEdit>,
) -> Result<Json<Value>, Response> {
    let (project, directory, catalogue) = board_of(&shared, body.project)?;
    // Nothing is run here: what a part is sized by and what the router
    // keeps follow the last run at rest, if the circuit is still the one
    // it measured.
    let rest =
        daudio_core::board::Board::takes_the_run(&body.ops).then(|| fresh_rest(&shared, &project));
    let _one = shared.history.lock().expect("history lock");
    let mut made = crate::boards::edit_at(
        &directory,
        &catalogue,
        &body.ops,
        rest.as_ref()
            .and_then(|rest| rest.as_ref().ok())
            .map(|found| &found.point),
    )
    .map_err(|error| board_error(&error))?;
    if let Some(Err(why)) = &rest {
        made.changes.push(crate::boards::without_a_run(why));
    }
    Ok(board_edited(&project, &made))
}

/// The footprints that come with the app.
async fn board_footprints() -> Json<Value> {
    Json(json!({ "footprints": daudio_core::board::shipped() }))
}

/// Changes a project's circuit: see `CircuitOp`. All of the operations or
/// none; the answer says what each did and what the checks now find.
async fn edit_circuit(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Edit>,
) -> Result<Json<Value>, Response> {
    let (project, file) = circuit_file(&shared, body.project)?;
    // One change at a time: the lock is held from the read to the write.
    let mut history = shared.history.lock().expect("history lock");
    let made = circuits::edit(&file, &body.ops, body.strict).map_err(|error| edit_error(&error))?;
    history.made(&project, &made);
    Ok(edited(&project, &made))
}

#[derive(Deserialize)]
struct Step {
    #[serde(default)]
    project: Option<ProjectPath>,
}

fn step(shared: &Shared, body: Step, again: bool) -> Result<Json<Value>, Response> {
    let (project, file) = circuit_file(shared, body.project)?;
    let made = shared
        .history
        .lock()
        .expect("history lock")
        .step(&project, &file, again)
        .map_err(|error| edit_error(&error))?;
    Ok(edited(&project, &made))
}

/// Takes back the last change made to a project's circuit through here.
async fn undo_circuit(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Step>,
) -> Result<Json<Value>, Response> {
    step(&shared, body, false)
}

async fn redo_circuit(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Step>,
) -> Result<Json<Value>, Response> {
    step(&shared, body, true)
}

#[derive(Deserialize)]
struct Summary {
    project: Option<ProjectPath>,
    /// A component or a net, for that in full.
    item: Option<String>,
}

/// A project's circuit as text: the whole briefly, or one item in full.
async fn circuit_summary(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<Summary>,
) -> Result<Json<Value>, Response> {
    let (project, file) = circuit_file(&shared, of.project)?;
    let (_, circuit) = circuits::read(&file).map_err(|error| edit_error(&error))?;
    let text = match &of.item {
        None => circuit.summary(),
        Some(item) => circuit.detail(item).ok_or_else(|| {
            refuse(
                StatusCode::NOT_FOUND,
                "not_found",
                &format!("there is no component or net `{item}` in `{project}`"),
            )
        })?,
    };
    Ok(Json(json!({ "project": project, "text": text })))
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
        // Each write under a name of its own, so that two at once to one
        // key do not write the same file: the later move is the value.
        static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let write = WRITES.fetch_add(1, Ordering::Relaxed);
        let partial = file.with_extension(format!("json.{write}.partial"));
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
    // A page offers this subprotocol beside the one that is its token; a
    // browser closes a connection that is answered with none of them.
    let upgrade = upgrade.protocols([crate::guard::PROTOCOL]);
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

fn buy_error(error: &crate::buying::BuyError) -> Response {
    use crate::buying::BuyError;
    let status = match error {
        BuyError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        BuyError::Refused(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    refuse(status, error.code(), &error.to_string())
}

/// What is asked of a buying plan: the project, and what the pane or a
/// command chose for this once.
#[derive(Deserialize)]
struct OfBuying {
    project: Option<ProjectPath>,
    /// A region for this once, in place of the project's.
    region: Option<String>,
    currency: Option<String>,
    /// `lowest` or `fewest`.
    prefer: Option<String>,
    builds: Option<u32>,
    /// Sellers, with commas between: only these.
    sellers: Option<String>,
    /// The seller a basket is for.
    seller: Option<String>,
}

/// The plan a request asks for, with what it was made from: the project,
/// where it is bought for and who says so, the plan or why there is
/// none, and the sellers.
fn buying_now(
    shared: &Shared,
    of: &OfBuying,
) -> Result<
    (
        Value,
        Option<daudio_core::buying::Buying>,
        crate::buying::Shelf,
    ),
    Response,
> {
    use daudio_core::buying::{Asked, Place, plan};
    let (project, bom, stale) = bom_now(shared, of.project.clone())?;
    let (catalogue, shelf) = {
        let database = shared.database.lock().expect("database lock");
        (
            crate::parts::all(&database).map_err(|error| part_error(&error))?,
            crate::buying::shelf(&database).map_err(|error| buy_error(&error))?,
        )
    };
    let kept =
        crate::bom::kept(&shared.store.directory(&project)).map_err(|error| bom_error(&error))?;
    let (place, from) = match &of.region {
        Some(region) if !region.is_empty() => (
            Place {
                region: region.clone(),
                currency: of.currency.clone().unwrap_or_default(),
            },
            "asked",
        ),
        _ if !kept.place.region.is_empty() => (kept.place.clone(), "project"),
        _ if !shelf.place.region.is_empty() => (kept.place.or(&shelf.place), "repository"),
        _ => (Place::default(), ""),
    };
    let only: Vec<String> = of
        .sellers
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let asked = Asked {
        place: &place,
        builds: of.builds.unwrap_or(1),
        prefer: of.prefer.as_deref().unwrap_or("lowest"),
        only: &only,
        today: &today,
    };
    let (buying, why) = match plan(&bom, &catalogue, &shelf.sellers, &shelf.offers, &asked) {
        Ok(buying) => (Some(buying), String::new()),
        Err(why) => (None, why),
    };
    let answer = json!({
        "project": project,
        "stale": stale,
        "place": { "region": place.region, "currency": place.pays_in(), "from": from },
        "repository": shelf.place,
        "needs": bom.needs,
        "buying": buying,
        "why": why,
        "builds": daudio_core::buying::BUILDS,
        "sellers": shelf.sellers,
    });
    Ok((answer, buying, shelf))
}

/// What to buy where for a project: the plan the core makes of the bill,
/// the sellers and the offers kept. Nothing is looked up here.
async fn buying_of(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfBuying>,
) -> Result<Json<Value>, Response> {
    Ok(Json(buying_now(&shared, &of)?.0))
}

/// What is bought from one seller, as a file's text to give to it.
async fn buying_basket(
    State(shared): State<Arc<Shared>>,
    Query(of): Query<OfBuying>,
) -> Result<Json<Value>, Response> {
    let (answer, buying, shelf) = buying_now(&shared, &of)?;
    let refused = |why: &str| refuse(StatusCode::UNPROCESSABLE_ENTITY, "refused", why);
    let Some(buying) = buying else {
        return Err(refused(
            answer["why"].as_str().unwrap_or("there is no plan"),
        ));
    };
    let name = of.seller.as_deref().unwrap_or("");
    let Some(seller) = shelf.sellers.iter().find(|seller| seller.id == name) else {
        return Err(refused(
            "say which seller the basket is for: one of the plan's",
        ));
    };
    let (file, text) = buying.basket(seller).map_err(|why| refused(&why))?;
    Ok(Json(json!({
        "project": answer["project"],
        "seller": seller.id,
        "name": file,
        "text": text,
        "order": seller.order,
    })))
}

/// The sellers and every offer kept, and where the repository says its
/// user is.
async fn buying_shelf(State(shared): State<Arc<Shared>>) -> Result<Json<Value>, Response> {
    let database = shared.database.lock().expect("database lock");
    let shelf = crate::buying::shelf(&database).map_err(|error| buy_error(&error))?;
    Ok(Json(json!({
        "sellers": shelf.sellers,
        "offers": shelf.offers,
        "place": shelf.place,
    })))
}

/// Keeps an offer: what a page said of a part.
async fn buying_offer(
    State(shared): State<Arc<Shared>>,
    Json(offer): Json<daudio_core::buying::Offer>,
) -> Result<Json<Value>, Response> {
    let changed = {
        let mut database = shared.database.lock().expect("database lock");
        let catalogue = crate::parts::all(&database).map_err(|error| part_error(&error))?;
        crate::buying::keep_offer(&mut database, &catalogue, offer)
            .map_err(|error| buy_error(&error))?
    };
    if changed {
        shared.emit(Event::PartsChanged);
    }
    Ok(Json(json!({ "changed": changed })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfferNamed {
    part: String,
    seller: String,
}

/// Forgets what a seller offered a part for.
async fn buying_offer_remove(
    State(shared): State<Arc<Shared>>,
    Json(named): Json<OfferNamed>,
) -> Result<Json<Value>, Response> {
    let removed = {
        let mut database = shared.database.lock().expect("database lock");
        database
            .remove_offers(&named.part, &named.seller)
            .map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, "io", &error.to_string()))?
    };
    if removed > 0 {
        shared.emit(Event::PartsChanged);
    }
    Ok(Json(json!({ "removed": removed })))
}

/// Adds a seller, or writes over the one of its id.
async fn buying_seller(
    State(shared): State<Arc<Shared>>,
    Json(seller): Json<daudio_core::buying::Seller>,
) -> Result<Json<Value>, Response> {
    {
        let mut database = shared.database.lock().expect("database lock");
        crate::buying::put_seller(&mut database, &seller).map_err(|error| buy_error(&error))?;
    }
    shared.emit(Event::PartsChanged);
    Ok(Json(json!({ "seller": seller })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SellerNamed {
    id: String,
}

async fn buying_seller_remove(
    State(shared): State<Arc<Shared>>,
    Json(named): Json<SellerNamed>,
) -> Result<Json<Value>, Response> {
    {
        let mut database = shared.database.lock().expect("database lock");
        crate::buying::remove_seller(&mut database, &named.id)
            .map_err(|error| buy_error(&error))?;
    }
    shared.emit(Event::PartsChanged);
    Ok(Json(json!({ "removed": named.id })))
}

/// Gives the database the sellers this build comes with and it has not.
async fn buying_sellers_seed(State(shared): State<Arc<Shared>>) -> Result<Json<Value>, Response> {
    let added = {
        let mut database = shared.database.lock().expect("database lock");
        crate::buying::take_seed(&mut database).map_err(|error| buy_error(&error))?
    };
    if !added.is_empty() {
        shared.emit(Event::PartsChanged);
    }
    Ok(Json(json!({ "added": added })))
}

/// Sets where the repository's user is.
async fn buying_place(
    State(shared): State<Arc<Shared>>,
    Json(place): Json<daudio_core::buying::Place>,
) -> Result<Json<Value>, Response> {
    let changed = {
        let mut database = shared.database.lock().expect("database lock");
        crate::buying::set_place(&mut database, &place).map_err(|error| buy_error(&error))?
    };
    if changed {
        shared.emit(Event::PartsChanged);
    }
    Ok(Json(json!({ "place": place, "changed": changed })))
}
