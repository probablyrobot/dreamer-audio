//! The backend, started on temporary directories: nothing here touches the
//! user's projects repository or runtime directory.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

mod common;

use common::{Bench, events_of, next_event, path};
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

    let url = events_of(&info);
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
    let url = events_of(&info);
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backend_starts_while_others_ask_whether_one_runs() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    let bench = Bench::new();
    let projects = bench.projects.path().canonicalize().unwrap();
    let files = RuntimeFiles::new(bench.runtime.path(), &projects);
    // Asking makes nothing.
    assert!(!files.is_locked().unwrap());
    assert_eq!(fs::read_dir(bench.runtime.path()).unwrap().count(), 0);

    // With no backend the answer is no, however many ask at once: a
    // question does not look like a backend to another question.
    let first = bench.start().await;
    let before = first.info().clone();
    // Other threads start processes all the while, as a backend's own
    // runs of git and ngspice do: a process being started has every
    // open file of this one until it becomes its program, the lock's
    // too, and the lock must not last as long as that.
    let starting = Arc::new(AtomicBool::new(true));
    let starters: Vec<_> = (0..4)
        .map(|_| {
            let starting = Arc::clone(&starting);
            std::thread::spawn(move || {
                while starting.load(Ordering::Relaxed) {
                    let _ = std::process::Command::new("true").status();
                }
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(100));
    first.shutdown().await.unwrap();
    starting.store(false, Ordering::Relaxed);
    let saw = Arc::new(AtomicU64::new(0));
    let asking: Vec<_> = (0..8)
        .map(|_| {
            let (files, saw) = (files.clone(), Arc::clone(&saw));
            std::thread::spawn(move || {
                for _ in 0..5_000 {
                    if files.is_locked().unwrap() {
                        saw.fetch_add(1, Ordering::Relaxed);
                    }
                }
            })
        })
        .collect();
    for thread in asking {
        thread.join().unwrap();
    }
    for thread in starters {
        thread.join().unwrap();
    }
    assert_eq!(
        saw.load(Ordering::Relaxed),
        0,
        "a question was taken for a backend"
    );

    // A backend starts while its status is asked for without pause, as
    // `daudio up` and any `daudio status` beside it ask: every time, also
    // over the file of one that was killed.
    let stop = Arc::new(AtomicBool::new(false));
    let running = Arc::new(AtomicU64::new(0));
    let asking: Vec<_> = (0..8)
        .map(|_| {
            let (stop, running) = (Arc::clone(&stop), Arc::clone(&running));
            let (runtime, projects) = (bench.runtime.path().to_owned(), projects.clone());
            tokio::spawn(async move {
                while !stop.load(Ordering::Relaxed) {
                    match client::status(&runtime, &projects).await.unwrap() {
                        Status::Running(_) => {
                            running.fetch_add(1, Ordering::Relaxed);
                        }
                        Status::NotRunning | Status::NotAnswering(_) => {}
                    }
                    tokio::task::yield_now().await;
                }
            })
        })
        .collect();
    for round in 0..30 {
        if round % 3 == 0 {
            files.write_info(&before).unwrap();
        }
        let server = match Server::start(bench.config()).await {
            Ok(server) => server,
            Err(error) => panic!("round {round}: {error}"),
        };
        assert!(files.is_locked().unwrap());
        // And is seen to run by those that ask.
        let seen = running.load(Ordering::Relaxed);
        let waited = std::time::Instant::now();
        while running.load(Ordering::Relaxed) == seen {
            assert!(waited.elapsed() < Duration::from_secs(10), "round {round}");
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        server.shutdown().await.unwrap();
    }
    stop.store(true, Ordering::Relaxed);
    for task in asking {
        task.await.unwrap();
    }
}

#[tokio::test]
async fn a_dead_backends_file_goes_as_soon_as_its_lock_is_held() {
    let bench = Bench::new();
    let first = bench.start().await;
    let before = first.info().clone();
    let projects = bench.projects.path().canonicalize().unwrap();
    let files = RuntimeFiles::new(bench.runtime.path(), &projects);
    first.shutdown().await.unwrap();
    // As a kill leaves it: the file of a process that is gone.
    files.write_info(&before).unwrap();
    assert_eq!(
        client::status(bench.runtime.path(), bench.projects.path())
            .await
            .unwrap(),
        Status::NotRunning
    );

    // A start that gets the lock and then fails, here on a port that is
    // taken: the file is gone all the same, so nobody is told to end a
    // process by a number that may be another's by now.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut config = bench.config();
    config.port = Some(taken.local_addr().unwrap().port());
    assert!(Server::start(config).await.is_err());
    assert_eq!(files.read_info(), None);

    // While one is starting, with the lock and no file yet, none runs.
    let starting = files.try_lock().unwrap().unwrap();
    assert!(files.is_locked().unwrap());
    assert_eq!(
        client::status(bench.runtime.path(), bench.projects.path())
            .await
            .unwrap(),
        Status::NotRunning
    );
    drop(starting);
}

#[tokio::test]
async fn a_backend_that_is_stopping_is_never_one_that_does_not_answer() {
    let bench = Bench::new();
    let projects = bench.projects.path().canonicalize().unwrap();
    let files = RuntimeFiles::new(bench.runtime.path(), &projects);
    for _ in 0..10 {
        let server = bench.start().await;
        let info = server.info().clone();
        // A connection that is open keeps the backend ending for a
        // moment after its port has gone.
        let (_socket, _) = tokio_tungstenite::connect_async(events_of(&info))
            .await
            .unwrap();
        server.stop();
        // From the moment the port is silent the file is gone: the lock
        // is still held, by a backend that has only not finished ending.
        while client::get(&info, "/api/health").await.is_ok() {
            tokio::task::yield_now().await;
        }
        assert_eq!(files.read_info(), None);
        assert_eq!(
            client::status(bench.runtime.path(), bench.projects.path())
                .await
                .unwrap(),
            Status::NotRunning
        );
        server.wait().await.unwrap();
    }
}

/// Starts a backend on a port that nothing is given unasked: one below
/// the range the system hands out to whoever asks for any free port.
/// The tests beside this one start their backends that way, and a port
/// from that range, once let go, may be theirs the next moment.
async fn started_on_a_port_of_its_own(bench: &Bench) -> Server {
    let from = 20_000 + u16::try_from(std::process::id() % 9_000).unwrap();
    for port in from..from + 500 {
        let mut config = bench.config();
        config.port = Some(port);
        match Server::start(config).await {
            Ok(server) => return server,
            Err(ServeError::Io(_)) => {}
            Err(error) => panic!("{error}"),
        }
    }
    panic!("no port from {from} on is free");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restart_keeps_the_port_and_changes_the_token() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    // Others ask for any free port all the while, as the tests beside
    // this one do when they start a backend, and keep what they get for
    // a moment.
    let asking = Arc::new(AtomicBool::new(true));
    let askers: Vec<_> = (0..4)
        .map(|_| {
            let asking = Arc::clone(&asking);
            std::thread::spawn(move || {
                let mut held = std::collections::VecDeque::new();
                while asking.load(Ordering::Relaxed) {
                    held.push_back(std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap());
                    if held.len() > 64 {
                        held.pop_front();
                    }
                }
            })
        })
        .collect();

    let bench = Bench::new();
    let first = started_on_a_port_of_its_own(&bench).await;
    let projects = bench.projects.path().canonicalize().unwrap();
    let files = RuntimeFiles::new(bench.runtime.path(), &projects);
    let mut before = first.info().clone();
    let mut running = first;
    for round in 0..20 {
        // Stop it as a kill would: the information file stays behind.
        running.shutdown().await.unwrap();
        files.write_info(&before).unwrap();

        // Started with no port asked for, it takes the one it had.
        let next = bench.start().await;
        assert_eq!(next.info().port, before.port, "round {round}");
        assert_ne!(next.info().token, before.token, "round {round}");
        before = next.info().clone();
        running = next;
    }
    running.shutdown().await.unwrap();
    asking.store(false, Ordering::Relaxed);
    for thread in askers {
        thread.join().unwrap();
    }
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

    // Through a forward of the port from another machine the pages have
    // another port there, and ask from it.
    let forwarded = http
        .get(format!("{base}/api/state"))
        .bearer_auth(&info.token)
        .header("Host", "localhost:49731")
        .header("Origin", "http://localhost:49731")
        .send()
        .await
        .unwrap();
    assert_eq!(forwarded.status(), 200);
    let page = http
        .get(format!("{base}/analysis"))
        .header("Host", "127.0.0.1:49731")
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), 200);
    // A page from another port than the one it asks at is still refused,
    // and so is a name that only begins like the loopback's.
    let beside = http
        .get(format!("{base}/api/state"))
        .bearer_auth(&info.token)
        .header("Host", "localhost:49731")
        .header("Origin", "http://localhost:49732")
        .send()
        .await
        .unwrap();
    assert_eq!(beside.status(), 403);
    for host in [
        "localhost.evil.example:80",
        "localhost",
        "localhost:",
        "localhost:80x",
    ] {
        let named = http
            .get(format!("{base}/api/state"))
            .bearer_auth(&info.token)
            .header("Host", host)
            .send()
            .await
            .unwrap();
        assert_eq!(named.status(), 403, "{host}");
    }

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
    let mut foreign = events_of(&info);
    foreign
        .headers_mut()
        .insert("Origin", "https://example.com".parse().unwrap());
    assert!(tokio_tungstenite::connect_async(foreign).await.is_err());

    // The token is taken from a header only. In the address, where it
    // would be written into logs, it is not one.
    let in_address = format!("ws://localhost:{}/ws?token={}", info.port, info.token);
    assert!(tokio_tungstenite::connect_async(in_address).await.is_err());
    let asked = http
        .get(format!("{base}/api/state?token={}", info.token))
        .send()
        .await
        .unwrap();
    assert_eq!(asked.status(), 401);
    // A page's WebSocket can set one header, the subprotocols it offers:
    // the token is one of them, and the answer names the other.
    let offering = |token: &str| {
        let mut request = format!("ws://localhost:{}/ws", info.port)
            .into_client_request()
            .unwrap();
        request.headers_mut().insert(
            "Sec-WebSocket-Protocol",
            format!("daudio, token.{token}").parse().unwrap(),
        );
        request
    };
    let (mut socket, answer) = tokio_tungstenite::connect_async(offering(&info.token))
        .await
        .unwrap();
    assert_eq!(answer.headers()["Sec-WebSocket-Protocol"], "daudio");
    assert!(matches!(next_event(&mut socket).await, Event::Hello { .. }));
    assert!(
        tokio_tungstenite::connect_async(offering("0000"))
            .await
            .is_err()
    );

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
    let url = events_of(&info);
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
