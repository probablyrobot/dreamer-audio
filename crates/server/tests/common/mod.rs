//! What the backend's tests share: a projects repository and a backend on
//! temporary directories, with git kept away from the user's configuration.
#![allow(dead_code)]

pub mod browser;
pub mod made;

use std::time::Duration;

use daudio_core::{Event, ProjectPath};
use daudio_server::git::Git;
use daudio_server::projects::{Initialized, Repository, Start, Store};
use daudio_server::{Config, Server, WebSource};
use futures_util::StreamExt;
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::Message;

pub type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

pub fn git() -> Git {
    Git::with_env(&[
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ])
}

pub fn path(text: &str) -> ProjectPath {
    ProjectPath::parse(text).unwrap()
}

pub struct Bench {
    pub projects: TempDir,
    pub runtime: TempDir,
}

impl Bench {
    /// A projects repository with two projects, `amp` and `pedals/fuzz`.
    pub fn new() -> Self {
        let bench = Self::empty();
        let store = bench.store();
        store
            .create(&ProjectPath::root(), "amp", &Start::Empty)
            .unwrap();
        store
            .create(&path("pedals"), "fuzz", &Start::Empty)
            .unwrap();
        bench
    }

    /// A projects repository with no projects.
    pub fn empty() -> Self {
        let projects = TempDir::new().unwrap();
        let made = Repository::init(projects.path(), &git()).unwrap();
        assert!(matches!(made, Initialized::Created(_)));
        Self {
            projects,
            runtime: TempDir::new().unwrap(),
        }
    }

    pub fn store(&self) -> Store {
        Store::new(Repository::open(self.projects.path()).unwrap().unwrap())
    }

    pub fn config(&self) -> Config {
        Config {
            projects: self.projects.path().to_owned(),
            runtime_dir: self.runtime.path().to_owned(),
            port: None,
            web: WebSource::Embedded,
            git: git(),
        }
    }

    /// The backend serving the pages from the source tree as they are now.
    pub async fn start_with_pages(&self) -> Server {
        let web = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web");
        let config = Config {
            web: WebSource::Directory(web.into()),
            ..self.config()
        };
        Server::start(config).await.unwrap()
    }

    /// The same, on a port that is asked for: a backend started again
    /// where the last one was.
    #[allow(dead_code)]
    pub async fn start_with_pages_on(&self, port: u16) -> Server {
        let web = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web");
        let config = Config {
            web: WebSource::Directory(web.into()),
            port: Some(port),
            ..self.config()
        };
        Server::start(config).await.unwrap()
    }

    pub async fn start(&self) -> Server {
        Server::start(self.config()).await.unwrap()
    }
}

pub async fn connect(server: &Server) -> Socket {
    let mut socket = connect_raw(server).await;
    assert!(matches!(next_event(&mut socket).await, Event::Hello { .. }));
    socket
}

/// A connection whose first event, the hello, is still to be read.
pub async fn connect_raw(server: &Server) -> Socket {
    let (socket, _) = tokio_tungstenite::connect_async(events_of(server.info()))
        .await
        .unwrap();
    socket
}

/// A request for the backend's events, with its token where a token
/// goes: in a header, never in the address.
#[allow(dead_code)]
pub fn events_of(
    info: &daudio_core::ServerInfo,
) -> tokio_tungstenite::tungstenite::handshake::client::Request {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut request = format!("ws://localhost:{}/ws", info.port)
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        "Authorization",
        format!("Bearer {}", info.token).parse().unwrap(),
    );
    request
}

pub async fn next_event(socket: &mut Socket) -> Event {
    let wait = tokio::time::timeout(Duration::from_secs(10), socket.next());
    match wait.await.expect("an event in time") {
        Some(Ok(Message::Text(text))) => serde_json::from_str(&text).unwrap(),
        other => panic!("expected an event, got {other:?}"),
    }
}

/// Reads events until one matches, and returns it.
pub async fn event_where(socket: &mut Socket, wanted: impl Fn(&Event) -> bool) -> Event {
    // What came instead is said when the one waited for never does: an
    // event of another thing than was meant is how a test's own mistake
    // in time shows, and "no event in time" hides it.
    let mut others = Vec::new();
    loop {
        let wait = tokio::time::timeout(Duration::from_secs(10), socket.next());
        let event: Event = match wait.await {
            Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str(&text).unwrap(),
            Ok(other) => panic!("expected an event, got {other:?}"),
            Err(_) => {
                panic!("the event waited for did not come in 10 s; these came instead: {others:#?}")
            }
        };
        if wanted(&event) {
            return event;
        }
        others.push(event);
    }
}
