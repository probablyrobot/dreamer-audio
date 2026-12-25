//! The backend: the one long-running program every pane and the agent talk to.
//!
//! It listens on loopback only, on a port it chooses, and writes that port
//! and a token to a runtime file only the user can read. Requests go over
//! HTTP; events come back over one WebSocket.

mod api;
mod assets;
pub mod client;
pub mod git;
mod guard;
pub mod projects;
pub mod runtime;

use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use daudio_core::{Event, ServerInfo};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

pub use assets::WebSource;
use runtime::{RuntimeFiles, ServeLock};

/// The version of the backend, which is the version of the workspace.
pub fn version() -> &'static str {
    daudio_core::VERSION
}

/// What `serve` needs to know.
#[derive(Debug, Clone)]
pub struct Config {
    /// The projects repository. It must exist.
    pub projects: PathBuf,
    /// Where the lock and the information file go.
    pub runtime_dir: PathBuf,
    /// The port to listen on; `None` lets the backend choose.
    pub port: Option<u16>,
    pub web: WebSource,
}

#[derive(Debug)]
pub enum ServeError {
    /// The projects repository is not a directory.
    NoProjects(PathBuf),
    /// Another backend already serves this projects repository.
    AlreadyRunning {
        projects: PathBuf,
        first: Option<ServerInfo>,
    },
    Io(io::Error),
}

impl fmt::Display for ServeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoProjects(path) => write!(
                f,
                "the projects repository {} does not exist or is not a directory",
                path.display()
            ),
            Self::AlreadyRunning { projects, first } => {
                write!(f, "already serving {}", projects.display())?;
                match first {
                    Some(info) => write!(f, ": process {} on port {}", info.pid, info.port),
                    None => write!(f, ": another process holds its lock"),
                }
            }
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ServeError {}

impl From<io::Error> for ServeError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// What every request handler shares.
pub(crate) struct Shared {
    pub info: ServerInfo,
    pub projects: PathBuf,
    pub web: WebSource,
    pub events: broadcast::Sender<Event>,
    pub selected: Mutex<Option<String>>,
    pub stop: watch::Sender<bool>,
    /// How many WebSocket connections are open.
    pub connections: AtomicUsize,
}

impl Shared {
    /// Sends an event to every connection. Nobody listening is not an error.
    pub fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub fn selected(&self) -> Option<String> {
        self.selected.lock().expect("selection lock").clone()
    }
}

/// A running backend.
pub struct Server {
    info: ServerInfo,
    shared: Arc<Shared>,
    task: JoinHandle<io::Result<()>>,
    files: RuntimeFiles,
    _lock: ServeLock,
}

impl Server {
    /// Starts listening and writes the runtime file. Returns once the
    /// backend answers requests.
    pub async fn start(config: Config) -> Result<Self, ServeError> {
        let projects = canonical_projects(&config.projects)?;
        let files = RuntimeFiles::new(&config.runtime_dir, &projects);
        let Some(lock) = files.try_lock()? else {
            return Err(ServeError::AlreadyRunning {
                projects,
                first: files.read_info(),
            });
        };

        // The lock is ours, so an information file here is left over from a
        // backend that was killed. Its port is the first one to try: an open
        // window's pages still point at it.
        let previous = files.read_info().map(|info| info.port);
        let listener = bind(config.port, previous).await?;
        let port = listener.local_addr()?.port();

        let info = ServerInfo {
            pid: std::process::id(),
            port,
            token: new_token()?,
            projects: projects.to_string_lossy().into_owned(),
            version: version().to_owned(),
        };
        let (events, _) = broadcast::channel(256);
        let (stop, stopped) = watch::channel(false);
        let shared = Arc::new(Shared {
            info: info.clone(),
            projects,
            web: config.web,
            events,
            selected: Mutex::new(None),
            stop,
            connections: AtomicUsize::new(0),
        });

        files.write_info(&info)?;
        let app = api::router(shared.clone());
        let task = tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(wait_for_stop(stopped))
                .await
        });

        Ok(Self {
            info,
            shared,
            task,
            files,
            _lock: lock,
        })
    }

    pub fn info(&self) -> &ServerInfo {
        &self.info
    }

    /// Asks the backend to stop; `wait` returns once it has.
    pub fn stop(&self) {
        self.stopper().stop();
    }

    /// A handle that can stop the backend from another task.
    pub fn stopper(&self) -> Stopper {
        Stopper(self.shared.clone())
    }

    /// Runs until the backend is stopped, by `stop` or by a request, then
    /// removes the runtime file.
    pub async fn wait(self) -> io::Result<()> {
        let result = match self.task.await {
            Ok(result) => result,
            Err(error) => Err(io::Error::other(error)),
        };
        self.files.remove_info();
        result
    }

    /// Stops and waits.
    pub async fn shutdown(self) -> io::Result<()> {
        self.stop();
        self.wait().await
    }
}

/// Stops the backend it came from.
#[derive(Clone)]
pub struct Stopper(Arc<Shared>);

impl Stopper {
    pub fn stop(&self) {
        let _ = self.0.stop.send(true);
    }
}

fn canonical_projects(path: &Path) -> Result<PathBuf, ServeError> {
    match path.canonicalize() {
        Ok(canonical) if canonical.is_dir() => Ok(canonical),
        _ => Err(ServeError::NoProjects(path.to_owned())),
    }
}

/// Loopback only. An asked-for port must be free; a remembered one is only
/// a preference.
async fn bind(asked: Option<u16>, previous: Option<u16>) -> io::Result<TcpListener> {
    let loopback = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    if let Some(port) = asked {
        return TcpListener::bind(loopback(port)).await;
    }
    if let Some(port) = previous
        && let Ok(listener) = TcpListener::bind(loopback(port)).await
    {
        return Ok(listener);
    }
    TcpListener::bind(loopback(0)).await
}

fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(crate) async fn wait_for_stop(mut stopped: watch::Receiver<bool>) {
    while !*stopped.borrow_and_update() {
        if stopped.changed().await.is_err() {
            return;
        }
    }
}
