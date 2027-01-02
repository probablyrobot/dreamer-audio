//! The backend: the one long-running program every pane and the agent talk to.
//!
//! It listens on loopback only, on a port it chooses, and writes that port
//! and a token to a runtime file only the user can read. Requests go over
//! HTTP; events come back over one WebSocket.

mod api;
mod assets;
pub mod audio;
pub mod boards;
pub mod bom;
pub mod build;
pub mod buying;
pub mod circuits;
pub mod client;
pub mod db;
pub mod enclosure;
pub mod fetch;
pub mod generator;
pub mod git;
mod guard;
pub mod heat;
pub mod imagegen;
pub mod live;
pub(crate) mod live_native;
pub mod measure;
pub mod modelfetch;
pub mod modelfigures;
pub mod models;
pub mod parts;
pub mod playback;
pub mod projects;
pub mod reduce;
pub mod refs;
pub mod render;
pub mod runtime;
pub mod sim;
pub mod sounds;
pub mod spread;
pub mod starter;
mod tree_watch;
pub mod websearch;

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use daudio_core::{Event, ProjectPath, ServerInfo};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

pub use assets::WebSource;
use projects::{Effect, InitError, Repository, Store};
use runtime::{RuntimeFiles, ServeLock};

/// The version of the backend, which is the version of the workspace.
pub fn version() -> &'static str {
    daudio_core::VERSION
}

/// What `serve` needs to know.
#[derive(Debug, Clone)]
pub struct Config {
    /// The projects repository. It must be one: see `projects::Repository`.
    pub projects: PathBuf,
    /// Where the lock and the information file go.
    pub runtime_dir: PathBuf,
    /// The port to listen on; `None` lets the backend choose.
    pub port: Option<u16>,
    pub web: WebSource,
    /// How git is run on the projects repository.
    pub git: git::Git,
}

#[derive(Debug)]
pub enum ServeError {
    /// There is no projects repository there.
    NoProjects(PathBuf),
    /// There is one, but this build cannot use it.
    Projects(InitError),
    /// The database cannot be opened.
    Database(db::DbError),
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
            Self::Database(error) => write!(f, "bench.sqlite: {error}"),
            Self::NoProjects(path) => write!(
                f,
                "{0} is not a projects repository; make one with `daudio projects init {0}`",
                path.display()
            ),
            Self::Projects(error) => write!(f, "{error}"),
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

/// A lock that a panic under it does not break. A request that panics
/// while it holds the database would otherwise leave the lock poisoned,
/// and every request after it would panic on taking it: one fault would
/// end the backend for all its panes. What the lock holds is a connection
/// to SQLite, whose transactions are undone when they are dropped, so
/// what the next request finds is the database as it was before the one
/// that failed.
pub(crate) struct Kept<T>(Mutex<T>);

impl<T> Kept<T> {
    pub fn new(value: T) -> Self {
        Self(Mutex::new(value))
    }

    /// The lock, whatever happened under it before. It cannot fail: the
    /// answer is a `Result` so that it is taken as a `Mutex`'s is.
    pub fn lock(&self) -> Result<std::sync::MutexGuard<'_, T>, std::convert::Infallible> {
        Ok(self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

/// What every request handler shares.
pub(crate) struct Shared {
    pub info: ServerInfo,
    pub store: Store,
    /// `bench.sqlite`. The backend is its only writer.
    pub database: Kept<db::Database>,
    pub versions: projects::Versions,
    pub web: WebSource,
    pub events: broadcast::Sender<Event>,
    pub selected: Mutex<Option<ProjectPath>>,
    /// Held from a change to the tree until the selection has followed
    /// it, and while the watcher's notice of a change looks whether the
    /// selected project is still there: the notice of the backend's own
    /// rename comes while the rename is still being followed, and would
    /// find the old name gone and select nothing after the new one was
    /// selected.
    pub tree: Mutex<()>,
    /// Where the selection is remembered for the next backend: beside the
    /// lock, never in the projects repository.
    pub files: RuntimeFiles,
    /// What can be undone in each project's circuit, until the backend stops.
    pub history: Mutex<circuits::History>,
    /// The queue of simulations. Its results are kept in the cache.
    pub runner: sim::Runner,
    /// The analyses being worked out for a pane or a command that asked
    /// through the backend, each with its project and the way to tell
    /// it to give up. What an analysis does itself before and after
    /// ngspice (a sound brought to the simulation's rate, and back) is
    /// no job of the runner's, and a cancel reaches it here.
    pub working: Mutex<BTreeMap<u64, (ProjectPath, watch::Sender<bool>)>>,
    /// What the last runs of each project reported, newest last, and
    /// what the last one at rest found, until the backend stops. In
    /// memory only: the database stays quiet, and the cache has the runs
    /// themselves.
    pub reports: Mutex<BTreeMap<ProjectPath, Vec<sim::Kept>>>,
    /// How many reports have been kept, for numbering them.
    pub reported: std::sync::atomic::AtomicU64,
    pub at_rest: Mutex<BTreeMap<ProjectPath, sim::AtRest>>,
    /// The positions of controls that are being tried and are not
    /// stored: in memory only, and never in a project until kept.
    pub trial: Mutex<BTreeMap<ProjectPath, daudio_core::trial::Positions>>,
    /// The cuts a project's live model is played with: held to ngspice
    /// when they were asked for, kept here only and for as long as the
    /// circuit is the one they were made for.
    pub splits: Mutex<BTreeMap<ProjectPath, live::Accepted>>,
    /// How each project's solid enclosure was last asked to be looked
    /// at by a command, in memory only: a pane turns it as it likes.
    pub looks: Mutex<BTreeMap<ProjectPath, daudio_core::enclosure::shade::Look>>,
    /// The last circuit laid out as a single sheet for looking at, with
    /// the text of the circuit it was made from: laying a large one out
    /// takes a moment, and a pane asks again with every change of view.
    pub laid_single: Mutex<Option<(String, daudio_core::circuit::Circuit)>>,
    /// What is asked to be played, and what the pane that plays it last
    /// said. In memory only.
    pub playback: Mutex<Option<daudio_core::playback::Playback>>,
    /// What is asked to be played live, what the pane that plays it
    /// last said, and the samples that go in. In memory only.
    pub live: Mutex<Option<daudio_core::live::LiveState>>,
    pub live_input: Mutex<Option<(ProjectPath, Vec<u8>)>>,
    /// Whose live play was last ended by something other than a stop
    /// asked of it, and by what: said to whoever asks for its state, so
    /// that a pane whose play stopped can say why.
    pub live_ended: Mutex<Option<(ProjectPath, String)>>,
    /// The native live engine, while one runs.
    pub live_native: tokio::sync::Mutex<Option<live_native::Native>>,
    pub stop: watch::Sender<bool>,
    /// How many WebSocket connections are open.
    pub connections: AtomicUsize,
}

impl Shared {
    /// The models there are now: the app's and the ones brought in.
    pub fn library(&self) -> Result<daudio_core::models::Library, String> {
        let database = self.database.lock().expect("database lock");
        Ok(models::library(&database)?.0)
    }

    /// The sound library as it is now.
    pub fn sounds(&self) -> Result<sounds::Library, String> {
        let database = self.database.lock().expect("database lock");
        sounds::library(&database, self.store.repository()).map_err(|error| error.to_string())
    }

    /// A project's circuit as it is tried: with the trial positions of
    /// its controls in place of the stored ones. Whatever runs, or asks
    /// whether a run is of the circuit as it is, asks here.
    pub fn tried(
        &self,
        project: &ProjectPath,
        circuit: &daudio_core::circuit::Circuit,
    ) -> daudio_core::circuit::Circuit {
        let trial = self.trial.lock().expect("trial lock");
        match trial.get(project) {
            Some(positions) => daudio_core::trial::tried(circuit, positions),
            None => circuit.clone(),
        }
    }

    /// A circuit as it is drawn in an arrangement: see
    /// `Circuit::arranged`. One that keeps no single sheet is laid out
    /// for it here, once for each state of the circuit.
    pub fn arranged(
        &self,
        circuit: &daudio_core::circuit::Circuit,
        arrangement: daudio_core::circuit::Arrangement,
    ) -> daudio_core::circuit::Circuit {
        use daudio_core::circuit::Arrangement;
        if arrangement == Arrangement::Staged || circuit.single.is_some() {
            return circuit.arranged(arrangement);
        }
        let text = circuit.to_json();
        let mut laid = self.laid_single.lock().expect("layout lock");
        if let Some((of, drawn)) = laid.as_ref()
            && *of == text
        {
            return drawn.clone();
        }
        let drawn = circuit.arranged(arrangement);
        *laid = Some((text, drawn.clone()));
        drawn
    }

    /// Sends an event to every connection. Nobody listening is not an error.
    pub fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub fn selected(&self) -> Option<ProjectPath> {
        self.selected.lock().expect("selection lock").clone()
    }

    /// Selects a project, or none, and tells every page if that is a change.
    pub fn select(&self, project: Option<ProjectPath>) {
        let mut selected = self.selected.lock().expect("selection lock");
        if *selected != project {
            selected.clone_from(&project);
            drop(selected);
            // Not remembering costs the next start its selection and
            // nothing else.
            let name = project.as_ref().map(ToString::to_string);
            if let Err(error) = self.files.write_selected(name.as_deref()) {
                eprintln!("daudio: the selection was not remembered: {error}");
            }
            self.emit(Event::ProjectSelected { project });
        }
    }

    /// Makes one change to the tree, after which the selection follows
    /// what it pointed at and every page is told to read the tree
    /// again. Nothing else looks at the tree and the selection between
    /// the two.
    pub fn apply(
        &self,
        op: &daudio_core::ProjectOp,
    ) -> Result<daudio_core::ProjectOpResult, projects::ProjectError> {
        let _held = self.tree.lock().expect("tree lock");
        let (result, effect) = self.store.apply(op)?;
        self.tree_changed(&effect);
        Ok(result)
    }

    /// After the tree changed: the selection follows what it pointed at,
    /// and every page is told to read the tree again.
    fn tree_changed(&self, effect: &Effect) {
        let selected = self.selected();
        let follows = match (&selected, effect) {
            (Some(selected), Effect::Relocated(from, to)) => selected.rebased(from, to),
            (Some(selected), Effect::Removed(path)) if selected.starts_with(path) => None,
            _ => selected.clone(),
        };
        // What was measured of a project goes where the project went.
        if let Effect::Relocated(from, to) = effect {
            let mut database = self.database.lock().expect("database lock");
            if let Err(error) = database.move_measurements(from, to) {
                eprintln!("daudio: the measurements did not follow {from} to {to}: {error}");
            }
        }
        self.reindex();
        self.emit(Event::ProjectsChanged);
        self.select(follows);
    }

    /// Brings the search index in line with the project files. It writes
    /// only when something indexed changed. A failure costs the search its
    /// freshness and nothing else, so it is reported and not passed on.
    pub fn reindex(&self) {
        let result = self
            .store
            .search_sources()
            .map_err(|e| e.to_string())
            .and_then(|sources| {
                self.database
                    .lock()
                    .expect("database lock")
                    .refresh_search(&sources)
                    .map_err(|e| e.to_string())
            });
        if let Err(error) = result {
            eprintln!("daudio: the search index was not updated: {error}");
        }
    }

    /// After the tree changed behind the backend's back: a selected project
    /// that is no longer there is no longer selected.
    pub fn tree_changed_outside(&self) {
        // Not while a change of the backend's own is being followed:
        // what is gone is asked and acted on in one piece.
        let _held = self.tree.lock().expect("tree lock");
        let gone = self
            .selected()
            .is_some_and(|selected| self.store.must_be_project(&selected).is_err());
        self.reindex();
        self.emit(Event::ProjectsChanged);
        if gone {
            self.select(None);
        }
    }
}

/// A running backend.
pub struct Server {
    info: ServerInfo,
    shared: Arc<Shared>,
    task: JoinHandle<io::Result<()>>,
    files: RuntimeFiles,
    _lock: ServeLock,
    _watcher: tree_watch::Watcher,
}

impl Server {
    /// Starts listening and writes the runtime file. Returns once the
    /// backend answers requests.
    pub async fn start(config: Config) -> Result<Self, ServeError> {
        let projects = canonical_projects(&config.projects)?;
        let repository = match Repository::open(&projects) {
            Ok(Some(repository)) => repository,
            Ok(None) => return Err(ServeError::NoProjects(projects)),
            Err(error) => return Err(ServeError::Projects(error)),
        };
        let files = RuntimeFiles::new(&config.runtime_dir, &projects);
        let Some(lock) = files.lock_to_serve()? else {
            return Err(ServeError::AlreadyRunning {
                projects,
                first: files.read_info(),
            });
        };

        // The lock is ours, so an information file here is left over from a
        // backend that was killed. Its port is the first one to try: an open
        // window's pages still point at it.
        let previous = files.read_info().map(|info| info.port);
        // And it goes now, before anything that takes time: whoever asks
        // while this one starts must not be told of a process that is
        // gone, whose number may be another's by now.
        files.remove_info();
        let listener = bind(config.port, previous).await?;
        let port = listener.local_addr()?.port();

        let info = ServerInfo {
            pid: std::process::id(),
            port,
            token: new_token()?,
            projects: projects.to_string_lossy().into_owned(),
            version: version().to_owned(),
        };
        // The lock is held, so this is the database's one writer.
        let database = db::Database::open(&repository.database()).map_err(ServeError::Database)?;
        let (events, _) = broadcast::channel(256);
        let (stop, stopped) = watch::channel(false);
        let runner = {
            let events = events.clone();
            sim::Runner::new(repository.cache_dir().join("sim"), move |event| {
                let _ = events.send(event);
            })
        };
        let store = Store::new(repository.clone());
        // What was selected when a backend last ran here is selected
        // again, if it is still a project.
        let remembered = files
            .read_selected()
            .and_then(|name| ProjectPath::parse(&name).ok())
            .filter(|project| store.must_be_project(project).is_ok());
        let shared = Arc::new(Shared {
            info: info.clone(),
            versions: projects::Versions::new(repository.clone(), config.git),
            store,
            database: Kept::new(database),
            web: config.web,
            events,
            selected: Mutex::new(remembered),
            tree: Mutex::new(()),
            files: files.clone(),
            history: Mutex::new(circuits::History::default()),
            runner,
            reports: Mutex::new(BTreeMap::new()),
            trial: Mutex::new(BTreeMap::new()),
            working: Mutex::new(BTreeMap::new()),
            splits: Mutex::new(BTreeMap::new()),
            looks: Mutex::new(BTreeMap::new()),
            reported: std::sync::atomic::AtomicU64::new(0),
            at_rest: Mutex::new(BTreeMap::new()),
            laid_single: Mutex::new(None),
            playback: Mutex::new(None),
            live: Mutex::new(None),
            live_input: Mutex::new(None),
            live_ended: Mutex::new(None),
            live_native: tokio::sync::Mutex::new(None),
            stop,
            connections: AtomicUsize::new(0),
        });

        shared.reindex();
        live_native::watch(&shared);
        let watcher = tree_watch::start(shared.clone())?;
        files.write_info(&info)?;
        let app = api::router(shared.clone());
        let leaving = files.clone();
        let task = tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    wait_for_stop(stopped).await;
                    // The file goes before the port does: from here on
                    // this backend takes no request, and whoever reads
                    // the file and finds the port silent would call it
                    // a process that does not answer.
                    leaving.remove_info();
                })
                .await
        });

        Ok(Self {
            info,
            shared,
            task,
            files,
            _lock: lock,
            _watcher: watcher,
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

/// How long a remembered port that is taken is tried for before another
/// is taken in its place.
const REMEMBERED: std::time::Duration = std::time::Duration::from_millis(250);

/// Loopback only. An asked-for port must be free; a remembered one is only
/// a preference, tried for [`REMEMBERED`].
async fn bind(asked: Option<u16>, previous: Option<u16>) -> io::Result<TcpListener> {
    let loopback = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    if let Some(port) = asked {
        return TcpListener::bind(loopback(port)).await;
    }
    if let Some(port) = previous {
        // A backend that has only just stopped may not have let the
        // port go: a process it was starting as it stopped has its
        // listening socket too until it becomes its program. So the
        // port is tried for a moment before another is taken.
        let until = tokio::time::Instant::now() + REMEMBERED;
        loop {
            if let Ok(listener) = TcpListener::bind(loopback(port)).await {
                return Ok(listener);
            }
            if tokio::time::Instant::now() >= until {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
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

#[cfg(test)]
mod tests {
    use super::Kept;
    use std::sync::Arc;

    #[test]
    fn a_panic_under_the_lock_leaves_it_to_be_taken() {
        let kept = Arc::new(Kept::new(vec![1]));
        let other = Arc::clone(&kept);
        let panicked = std::thread::spawn(move || {
            let mut held = other.lock().expect("the lock");
            held.push(2);
            panic!("under the lock");
        })
        .join();
        assert!(panicked.is_err());
        // An ordinary lock would be poisoned from here on.
        let mut held = kept.lock().expect("the lock");
        held.push(3);
        assert_eq!(*held, [1, 2, 3]);
    }
}
