//! The backend, started on temporary directories: nothing here touches the
//! user's projects repository or runtime directory.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

mod common;

use common::{Bench, next_event, path};
use daudio_core::Event;
use daudio_server::client::{self, Status};
use daudio_server::runtime::RuntimeFiles;
use daudio_server::{ServeError, Server, WebSource};
use futures_util::StreamExt;
use serde_json::json;
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

fn plain() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

#[tokio::test]
async fn a_request_is_seen_as_an_event_on_the_websocket() {
    let bench = Bench::new();
    let server = bench.start().await;
    let info = server.info().clone();

    let url = format!("ws://localhost:{}/ws?token={}", info.port, info.token);
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    assert_eq!(
        next_event(&mut socket).await,
        Event::Hello {
            version: daudio_server::version().into(),
            project: None
        }
    );

    let select = json!({ "project": "pedals/fuzz" });
    let answer = client::post(&info, "/api/project/select", &select)
        .await
        .unwrap();
    assert_eq!(answer, select);
    assert_eq!(
        next_event(&mut socket).await,
        Event::ProjectSelected {
            project: Some(path("pedals/fuzz"))
        }
    );

    let state = client::get(&info, "/api/state").await.unwrap();
    assert_eq!(state["project"], "pedals/fuzz");

    // A connection made later starts from what is true now.
    let url = format!("ws://localhost:{}/ws?token={}", info.port, info.token);
    let (mut late, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    assert!(matches!(
        next_event(&mut late).await,
        Event::Hello { project: Some(name), .. } if name == path("pedals/fuzz")
    ));

    let missing = client::post(&info, "/api/project/select", &json!({ "project": "nope" })).await;
    assert!(
        missing
            .unwrap_err()
            .to_string()
            .contains("nothing at `nope`")
    );

    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_runtime_file_is_private_and_goes_away() {
    let bench = Bench::new();
    let server = bench.start().await;
    let info = server.info().clone();

    let projects = bench.projects.path().canonicalize().unwrap();
    let files = RuntimeFiles::new(bench.runtime.path(), &projects);
    assert_eq!(files.read_info().as_ref(), Some(&info));
    let mode = std::fs::metadata(files.info_path())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(info.token.len(), 64);
    assert_eq!(info.projects, projects.to_string_lossy());

    assert_eq!(
        client::status(bench.runtime.path(), bench.projects.path())
            .await
            .unwrap(),
        Status::Running(info)
    );

    server.shutdown().await.unwrap();
    assert!(!files.info_path().exists());
    assert_eq!(
        client::status(bench.runtime.path(), bench.projects.path())
            .await
            .unwrap(),
        Status::NotRunning
    );
}

#[tokio::test]
async fn a_second_serve_for_the_same_projects_names_the_first() {
    let bench = Bench::new();
    let first = bench.start().await;

    let Err(error) = Server::start(bench.config()).await else {
        panic!("a second serve started");
    };
    let ServeError::AlreadyRunning {
        first: Some(named), ..
    } = &error
    else {
        panic!("unexpected error: {error}");
    };
    assert_eq!(named, first.info());
    let message = error.to_string();
    assert!(message.contains(&format!("process {}", first.info().pid)));
    assert!(message.contains(&format!("port {}", first.info().port)));

    // Another projects repository is another backend.
    let other = Bench::new();
    let mut config = other.config();
    config.runtime_dir = bench.runtime.path().to_owned();
    let second = Server::start(config).await.unwrap();
    assert_ne!(second.info().port, first.info().port);

    second.shutdown().await.unwrap();
    first.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_restart_keeps_the_port_and_changes_the_token() {
    let bench = Bench::new();
    let first = bench.start().await;
    let before = first.info().clone();
    // Stop it as a kill would: the information file stays behind.
    let projects = bench.projects.path().canonicalize().unwrap();
    let files = RuntimeFiles::new(bench.runtime.path(), &projects);
    first.shutdown().await.unwrap();
    files.write_info(&before).unwrap();

    let second = bench.start().await;
    assert_eq!(second.info().port, before.port);
    assert_ne!(second.info().token, before.token);
    second.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_selected_project_is_remembered_across_a_restart() {
    use daudio_core::ProjectPath;
    use daudio_server::projects::Start;
    let bench = Bench::new();
    let store = bench.store();
    for name in ["booster", "fuzz"] {
        store
            .create(&ProjectPath::root(), name, &Start::Empty)
            .unwrap();
    }
    let selected = |server: &Server| {
        let info = server.info().clone();
        async move { client::get(&info, "/api/state").await.unwrap()["project"].clone() }
    };
    let select = |server: &Server, project: serde_json::Value| {
        let info = server.info().clone();
        async move {
            client::post(&info, "/api/project/select", &json!({ "project": project }))
                .await
                .unwrap();
        }
    };

    // Nothing is selected in a backend that never had a selection.
    let first = bench.start().await;
    assert_eq!(selected(&first).await, json!(null));
    select(&first, json!("fuzz")).await;
    first.shutdown().await.unwrap();

    // The next one has what the last one had, and says so in its hello.
    let second = bench.start().await;
    assert_eq!(selected(&second).await, "fuzz");
    let mut socket = common::connect_raw(&second).await;
    assert!(matches!(
        next_event(&mut socket).await,
        Event::Hello { project: Some(project), .. } if project == path("fuzz")
    ));
    drop(socket);
    // It is kept beside the lock, readable only by the user, and nothing
    // of it is in the projects repository.
    let kept: Vec<_> = std::fs::read_dir(bench.runtime.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "selected"))
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(std::fs::read_to_string(kept[0].path()).unwrap(), "fuzz\n");
    assert_eq!(
        kept[0].metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    second.shutdown().await.unwrap();

    // The project is removed while no backend runs: none is selected,
    // and nothing fails.
    std::fs::remove_dir_all(store.directory(&path("fuzz"))).unwrap();
    let third = bench.start().await;
    assert_eq!(selected(&third).await, json!(null));
    // Selecting none is remembered too.
    select(&third, json!("booster")).await;
    select(&third, json!(null)).await;
    third.shutdown().await.unwrap();
    assert!(!kept[0].path().exists());
    let fourth = bench.start().await;
    assert_eq!(selected(&fourth).await, json!(null));
    fourth.shutdown().await.unwrap();

    // A file that names no project, or something that is not a path of
    // one, selects nothing.
    for text in ["../../etc\n", "\n", "no such project\n"] {
        std::fs::write(kept[0].path(), text).unwrap();
        let server = bench.start().await;
        assert_eq!(selected(&server).await, json!(null), "{text:?}");
        server.shutdown().await.unwrap();
    }
}

/// The selection follows a rename however the watcher's notice of an
/// earlier change falls: the backend sees its own change on disk too,
/// some time after, and that notice must not find the selected project
/// gone between a rename and the selection following it. Renames at
/// every interval about the watcher's quiet time, in a backend on
/// several threads as the real one is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_selection_follows_a_rename_while_the_watcher_is_reporting_the_last() {
    use daudio_core::ProjectPath;
    use daudio_server::projects::Start;
    let bench = Bench::new();
    let store = bench.store();
    store
        .create(&ProjectPath::root(), "a0", &Start::Empty)
        .unwrap();
    let server = bench.start().await;
    let info = server.info().clone();
    client::post(&info, "/api/project/select", &json!({ "project": "a0" }))
        .await
        .unwrap();
    for turn in 1..=12_u64 {
        let (from, to) = (format!("a{}", turn - 1), format!("a{turn}"));
        client::post(
            &info,
            "/api/projects/op",
            &json!({ "op": "rename", "path": from, "name": to }),
        )
        .await
        .unwrap();
        let selected = client::get(&info, "/api/state").await.unwrap()["project"].clone();
        assert_eq!(selected, json!(to), "after rename {turn}");
        // The next rename comes while the notice of this one is due.
        tokio::time::sleep(Duration::from_millis(140 + turn % 20)).await;
        let selected = client::get(&info, "/api/state").await.unwrap()["project"].clone();
        assert_eq!(selected, json!(to), "a while after rename {turn}");
    }
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn requests_without_the_token_or_from_elsewhere_are_refused() {
    let bench = Bench::new();
    let server = bench.start().await;
    let info = server.info().clone();
    let base = info.base_url();
    let http = plain();

    // No token, and a wrong one.
    let bare = http.get(format!("{base}/api/state")).send().await.unwrap();
    assert_eq!(bare.status(), 401);
    let wrong = http
        .get(format!("{base}/api/state"))
        .bearer_auth("0".repeat(64))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), 401);

    // The right token from another origin.
    let foreign = http
        .post(format!("{base}/api/project/select"))
        .bearer_auth(&info.token)
        .header("Origin", "https://example.com")
        .json(&json!({ "project": "amp" }))
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), 403);
    let other_port = http
        .get(format!("{base}/api/state"))
        .bearer_auth(&info.token)
        .header("Origin", "http://localhost:1")
        .send()
        .await
        .unwrap();
    assert_eq!(other_port.status(), 403);

    // A name that merely resolves to loopback.
    let rebound = http
        .get(format!("{base}/api/state"))
        .bearer_auth(&info.token)
        .header("Host", format!("evil.example:{}", info.port))
        .send()
        .await
        .unwrap();
    assert_eq!(rebound.status(), 403);

    // Its own pages may ask.
    let own = http
        .get(format!("{base}/api/state"))
        .bearer_auth(&info.token)
        .header("Origin", &base)
        .send()
        .await
        .unwrap();
    assert_eq!(own.status(), 200);
    assert_eq!(
        client::get(&info, "/api/state").await.unwrap()["project"],
        json!(null)
    );

    // The WebSocket is guarded the same way.
    let no_token = format!("ws://localhost:{}/ws", info.port);
    assert!(tokio_tungstenite::connect_async(no_token).await.is_err());
    let mut foreign = format!("ws://localhost:{}/ws?token={}", info.port, info.token)
        .into_client_request()
        .unwrap();
    foreign
        .headers_mut()
        .insert("Origin", "https://example.com".parse().unwrap());
    assert!(tokio_tungstenite::connect_async(foreign).await.is_err());

    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn pages_are_served_built_in_and_from_a_directory() {
    let bench = Bench::new();
    let server = bench.start().await;
    let base = server.info().base_url();
    let http = plain();

    let index = http.get(format!("{base}/")).send().await.unwrap();
    assert_eq!(index.status(), 200);
    assert_eq!(index.headers()["content-type"], "text/html; charset=utf-8");
    assert!(index.text().await.unwrap().contains("dreamer-audio"));
    let script = http
        .get(format!("{base}/lib/bench.js"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        script.headers()["content-type"],
        "text/javascript; charset=utf-8"
    );
    let missing = http.get(format!("{base}/nothing")).send().await.unwrap();
    assert_eq!(missing.status(), 404);
    let unknown = http
        .get(format!("{base}/api/nothing"))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 404);
    server.shutdown().await.unwrap();

    // Development: a directory, read on every request.
    let web = TempDir::new().unwrap();
    write(web.path(), "bench.html", "<p>first</p>");
    let other = Bench::new();
    let mut config = other.config();
    config.web = WebSource::Directory(web.path().to_owned());
    let server = Server::start(config).await.unwrap();
    let base = server.info().base_url();
    let page = |http: reqwest::Client, base: String| async move {
        let response = http.get(format!("{base}/bench")).send().await.unwrap();
        response.text().await.unwrap()
    };
    assert_eq!(page(http.clone(), base.clone()).await, "<p>first</p>");
    write(web.path(), "bench.html", "<p>second</p>");
    assert_eq!(page(http.clone(), base.clone()).await, "<p>second</p>");
    let outside = http
        .get(format!("{base}/%2e%2e/Cargo.toml"))
        .send()
        .await
        .unwrap();
    assert_eq!(outside.status(), 404);
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_shutdown_request_stops_the_backend_and_closes_connections() {
    let bench = Bench::new();
    let server = bench.start().await;
    let info = server.info().clone();
    let url = format!("ws://localhost:{}/ws?token={}", info.port, info.token);
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    next_event(&mut socket).await;

    client::post(&info, "/api/shutdown", &json!({}))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), server.wait())
        .await
        .expect("the backend stops")
        .unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), socket.next()).await;
    assert!(matches!(closed, Ok(Some(Ok(Message::Close(_))) | None)));
}

#[tokio::test]
async fn serve_needs_a_projects_repository() {
    let bench = Bench::new();
    for directory in [
        bench.projects.path().join("missing"),
        // A directory that is there but is not a projects repository.
        bench.runtime.path().to_owned(),
    ] {
        let mut config = bench.config();
        config.projects = directory;
        let Err(error) = Server::start(config).await else {
            panic!("served a directory that is not a projects repository");
        };
        assert!(matches!(error, ServeError::NoProjects(_)), "{error}");
        assert!(error.to_string().contains("daudio projects init"));
    }
}

fn write(directory: &Path, name: &str, text: &str) {
    std::fs::write(directory.join(name), text).unwrap();
}
