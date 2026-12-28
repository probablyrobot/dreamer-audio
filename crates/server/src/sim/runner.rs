//! Runs as jobs: queued, started when a processor is free, watched,
//! cancellable, stopped at their time limit, and their results kept under
//! the hash of what was run.
//!
//! Each run is one ngspice process in a directory of its own, with that
//! directory as its home and nothing of the user's environment but the
//! path, so nobody's `.spiceinit` is read.

use std::collections::BTreeMap;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use daudio_core::netlist::{Netlist, hash_of};
use daudio_core::{Event, ProjectPath};
use serde::Serialize;
use tokio::sync::{Semaphore, watch};

use super::ngspice::{Analysis, HELP, Ngspice, SimError, deck, troubles};
use super::raw::{self, Plot};

/// How many finished jobs are remembered.
const REMEMBERED: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Queued,
    Running,
    Finished,
    Failed,
    Cancelled,
}

/// A job as it is now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub id: u64,
    pub project: Option<ProjectPath>,
    /// The analysis's own name.
    pub name: String,
    pub state: State,
    /// From 0 to 1 while it runs, where the analysis has an end to
    /// measure against.
    pub progress: Option<f64>,
    pub error: Option<String>,
}

/// What to run.
#[derive(Debug, Clone)]
pub struct Request {
    pub project: Option<ProjectPath>,
    pub name: String,
    pub netlist: Netlist,
    pub analysis: Analysis,
    /// The run is stopped when it has taken this long.
    pub limit: Duration,
}

/// The results of a run.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub plots: Vec<Plot>,
    /// What a reader of the results should know: help that was needed to
    /// converge, an ngspice that is not the one this is measured against.
    pub notes: Vec<String>,
    /// Whether it was kept from an earlier run and nothing ran now.
    pub cached: bool,
    pub seconds: f64,
    /// All ngspice printed.
    pub log: String,
}

type Emit = Arc<dyn Fn(Event) + Send + Sync>;
type Ended = Option<Result<Arc<Outcome>, SimError>>;

struct Job {
    status: Status,
    cancel: watch::Sender<bool>,
    ended: watch::Receiver<Ended>,
}

struct Inner {
    ngspice: Result<Ngspice, SimError>,
    /// Where results are kept: one directory for each run.
    kept: PathBuf,
    emit: Emit,
    jobs: Mutex<BTreeMap<u64, Job>>,
    next: AtomicU64,
    slots: Semaphore,
}

/// The queue of runs. Cloning it gives another handle on the same queue.
#[derive(Clone)]
pub struct Runner {
    inner: Arc<Inner>,
}

/// How far a raw file that is being written has come: the newest value
/// of its first variable, read without reading the file.
fn newest(file: &Path) -> Option<f64> {
    let mut file = std::fs::File::open(file).ok()?;
    let length = file.metadata().ok()?.len();
    let mut head = vec![0; 16 * 1024];
    let read = file.read(&mut head).ok()?;
    head.truncate(read);
    let (data, row) = raw::layout(&head)?;
    let points = length.checked_sub(data)? / row;
    if points == 0 {
        return None;
    }
    file.seek(SeekFrom::Start(data + (points - 1) * row)).ok()?;
    let mut eight = [0; 8];
    file.read_exact(&mut eight).ok()?;
    Some(f64::from_le_bytes(eight))
}

/// How far a run that is a script has come: where it last stopped for
/// more of what its source follows, which it prints each time.
fn stopped_at(log: &Path) -> Option<f64> {
    let mut file = std::fs::File::open(log).ok()?;
    let length = file.metadata().ok()?.len();
    let from = length.saturating_sub(4096);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut tail = String::new();
    file.take(4096).read_to_string(&mut tail).ok()?;
    let said = "when time > ";
    let after = &tail[tail.rfind(said)? + said.len()..];
    // A line still being written has no end yet.
    let (number, _) = after.split_once('\n')?;
    number.trim().parse().ok()
}

/// What every attempt at one job shares.
#[derive(Clone, Copy)]
struct Run<'a> {
    id: u64,
    ngspice: &'a Ngspice,
    directory: &'a Path,
    /// Where the sweep ends, for saying how far it is.
    finish: Option<f64>,
    /// Whether the deck runs itself and writes its own results.
    scripted: bool,
    deadline: Instant,
    limit: Duration,
}

/// Ends when the job is cancelled, and never otherwise.
async fn cancelled(cancel: &mut watch::Receiver<bool>) {
    if cancel.wait_for(|cancelled| *cancelled).await.is_err() {
        std::future::pending::<()>().await;
    }
}

impl Inner {
    fn change(&self, id: u64, change: impl FnOnce(&mut Status)) {
        if let Some(job) = self.jobs.lock().expect("jobs lock").get_mut(&id) {
            change(&mut job.status);
        }
    }

    /// One ngspice process, to its end, its limit or its cancellation:
    /// the raw file and all it printed.
    async fn once(
        &self,
        run: &Run<'_>,
        text: &str,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<(Vec<u8>, String), SimError> {
        let Run {
            id,
            ngspice,
            directory,
            finish,
            scripted,
            deadline,
            limit,
        } = *run;
        let io = |error: std::io::Error| SimError::Io(format!("{}: {error}", directory.display()));
        std::fs::write(directory.join("deck.cir"), text).map_err(io)?;
        let _ = std::fs::remove_file(directory.join("out.raw"));
        let printed = std::fs::File::create(directory.join("log.txt")).map_err(io)?;
        let mut command = tokio::process::Command::new(&ngspice.program);
        command
            // A deck that is a script writes the raw file itself, and
            // ngspice asked for one too would leave none.
            .args(if scripted {
                &["-n", "-b", "deck.cir"][..]
            } else {
                &["-n", "-b", "-r", "out.raw", "deck.cir"][..]
            })
            .current_dir(directory)
            .env_clear()
            .env("HOME", directory)
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .kill_on_drop(true);
        let mut tried = 0;
        let mut child = loop {
            command
                .stdin(Stdio::null())
                .stdout(printed.try_clone().map_err(io)?)
                .stderr(printed.try_clone().map_err(io)?);
            match command.spawn() {
                Ok(child) => break child,
                // There, and open for writing somewhere for a moment.
                Err(error)
                    if super::ngspice::busy(&error) && tried < super::ngspice::BUSY_TRIES =>
                {
                    tried += 1;
                    tokio::time::sleep(super::ngspice::BUSY_WAIT).await;
                }
                Err(_) => return Err(SimError::Missing(ngspice.program.display().to_string())),
            }
        };
        drop(printed);
        let mut look = tokio::time::interval(Duration::from_millis(150));
        // The first reading is always said, however small.
        let mut shown = None;
        loop {
            tokio::select! {
                ended = child.wait() => {
                    ended.map_err(io)?;
                    break;
                }
                () = cancelled(cancel) => {
                    let _ = child.kill().await;
                    return Err(SimError::Cancelled);
                }
                () = tokio::time::sleep_until(deadline.into()) => {
                    let _ = child.kill().await;
                    return Err(SimError::TimedOut(limit));
                }
                _ = look.tick() => {
                    let Some(finish) = finish.filter(|finish| *finish > 0.0) else { continue };
                    let now = if scripted {
                        stopped_at(&directory.join("log.txt"))
                    } else {
                        newest(&directory.join("out.raw"))
                    };
                    let Some(now) = now else { continue };
                    let progress = (now / finish).clamp(0.0, 1.0);
                    self.change(id, |status| status.progress = Some(progress));
                    let thousandths = (progress * 1000.0) as u16;
                    if shown != Some(thousandths) {
                        shown = Some(thousandths);
                        (self.emit)(Event::RunProgress { id, thousandths });
                    }
                }
            }
        }
        let log = String::from_utf8_lossy(&std::fs::read(directory.join("log.txt")).map_err(io)?)
            .into_owned();
        let raw = std::fs::read(directory.join("out.raw")).unwrap_or_default();
        Ok((raw, log))
    }

    /// A run, with help where it does not converge.
    async fn run(
        &self,
        id: u64,
        request: &Request,
        directory: &Path,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Outcome, SimError> {
        let ngspice = self.ngspice.clone()?;
        let started = Instant::now();
        let deadline = started + request.limit;
        let mut notes: Vec<String> = ngspice.note().into_iter().collect();
        // As asked, then with each help that suits the analysis.
        let mut attempts: Vec<Option<usize>> = vec![None];
        attempts.extend(
            (0..HELP.len())
                .filter(|help| *help < 2 || request.analysis.tran.is_some())
                .map(Some),
        );
        let run = Run {
            id,
            ngspice: &ngspice,
            directory,
            finish: request.analysis.finish(),
            scripted: request.analysis.scripted(),
            deadline,
            limit: request.limit,
        };
        let mut last = None;
        for attempt in attempts {
            let (options, tighter): (&[&str], _) = match attempt {
                None => (&[], None),
                Some(help) => (HELP[help].1, (help == 2).then_some(8.0)),
            };
            let text = deck(&request.netlist.text, &request.analysis, options, tighter);
            let (bytes, log) = self.once(&run, &text, cancel).await?;
            let found = troubles(&log, &request.netlist.map);
            let plots = raw::parse(&bytes).unwrap_or_default();
            let empty = plots.iter().all(|plot| plot.points() == 0);
            if found.is_empty() && !empty {
                if let Some(help) = attempt {
                    notes.push(format!(
                        "the run did not converge as asked; it did with {}",
                        HELP[help].0
                    ));
                }
                if log.contains("Transient op finished successfully") {
                    notes.push(
                        "ngspice found the operating point by a transient run, after its other \
                         ways failed"
                            .to_owned(),
                    );
                }
                return Ok(Outcome {
                    plots,
                    notes,
                    cached: false,
                    seconds: started.elapsed().as_secs_f64(),
                    log,
                });
            }
            let curable = !found.is_empty() && found.iter().all(|trouble| trouble.convergence);
            last = Some(if found.is_empty() {
                SimError::Failed {
                    troubles: vec![super::Trouble {
                        message: "ngspice gave no results and no reason; see its log".to_owned(),
                        at: Vec::new(),
                        convergence: false,
                    }],
                    log,
                }
            } else {
                SimError::Failed {
                    troubles: found,
                    log,
                }
            });
            if !curable {
                break;
            }
        }
        Err(last.unwrap_or(SimError::Cancelled))
    }

    /// A job from the queue to its end.
    async fn work(
        &self,
        id: u64,
        request: Request,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<Arc<Outcome>, SimError> {
        let version = self
            .ngspice
            .as_ref()
            .map_or((0, 0), |ngspice| ngspice.version);
        let key = hash_of(&format!(
            "{}\n{}\nngspice {}.{}\n",
            request.netlist.hash(),
            request.analysis.key(),
            version.0,
            version.1
        ));
        let kept = self.kept.join(&key);
        if let Ok(bytes) = std::fs::read(kept.join("out.raw"))
            && let Ok(plots) = raw::parse(&bytes)
        {
            let read = |name: &str| std::fs::read_to_string(kept.join(name)).unwrap_or_default();
            return Ok(Arc::new(Outcome {
                plots,
                notes: read("notes.txt").lines().map(str::to_owned).collect(),
                cached: true,
                seconds: 0.0,
                log: read("log.txt"),
            }));
        }
        // Its turn, unless it is cancelled while it waits.
        let _slot = tokio::select! {
            slot = self.slots.acquire() => slot.map_err(|_| SimError::Cancelled)?,
            () = cancelled(&mut cancel) => return Err(SimError::Cancelled),
        };
        self.change(id, |status| status.state = State::Running);
        (self.emit)(Event::RunStarted {
            id,
            project: request.project.clone(),
            name: request.name.clone(),
        });
        let io = |error: std::io::Error| SimError::Io(format!("{}: {error}", self.kept.display()));
        let directory = self.kept.join(format!("run-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&directory).map_err(io)?;
        let result = self.run(id, &request, &directory, &mut cancel).await;
        let result = match result {
            Ok(outcome) => {
                // Kept as a whole or not at all: the directory is given
                // its name when everything is in it.
                let keep = || -> std::io::Result<()> {
                    std::fs::write(directory.join("notes.txt"), outcome.notes.join("\n"))?;
                    std::fs::write(directory.join("log.txt"), &outcome.log)?;
                    std::fs::remove_file(directory.join("deck.cir")).ok();
                    if kept.exists() {
                        return std::fs::remove_dir_all(&directory);
                    }
                    std::fs::rename(&directory, &kept)
                };
                keep().map_err(io)?;
                Ok(Arc::new(outcome))
            }
            Err(error) => Err(error),
        };
        let _ = std::fs::remove_dir_all(&directory);
        result
    }
}

impl Runner {
    /// A queue that keeps its results in `kept` (a directory that can be
    /// deleted at any time) and tells `emit` when runs start and end. It
    /// runs as many at once as there are processors.
    pub fn new(kept: PathBuf, emit: impl Fn(Event) + Send + Sync + 'static) -> Self {
        Self::with(Ngspice::find(), kept, emit)
    }

    /// The same, with this ngspice, or the reason there is none.
    pub fn with(
        ngspice: Result<Ngspice, SimError>,
        kept: PathBuf,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        let slots = std::thread::available_parallelism().map_or(2, usize::from);
        Self {
            inner: Arc::new(Inner {
                ngspice,
                kept,
                emit: Arc::new(emit),
                jobs: Mutex::new(BTreeMap::new()),
                next: AtomicU64::new(1),
                slots: Semaphore::new(slots),
            }),
        }
    }

    /// The ngspice runs are made with, or why there is none.
    pub fn ngspice(&self) -> Result<&Ngspice, &SimError> {
        self.inner.ngspice.as_ref()
    }

    /// Where results are kept.
    pub fn kept(&self) -> &Path {
        &self.inner.kept
    }

    /// Stops every run of a project that is queued or running, and says
    /// how many there were.
    pub fn cancel_of(&self, project: &ProjectPath) -> usize {
        let jobs = self.inner.jobs.lock().expect("jobs lock");
        jobs.values()
            .filter(|job| {
                job.status.project.as_ref() == Some(project)
                    && matches!(job.status.state, State::Queued | State::Running)
            })
            .filter(|job| job.cancel.send(true).is_ok())
            .count()
    }

    /// Puts a run in the queue and gives its number.
    pub fn submit(&self, request: Request) -> u64 {
        let id = self.inner.next.fetch_add(1, Ordering::Relaxed);
        let (cancel, cancelled) = watch::channel(false);
        let (end, ended) = watch::channel(None);
        {
            let mut jobs = self.inner.jobs.lock().expect("jobs lock");
            jobs.insert(
                id,
                Job {
                    status: Status {
                        id,
                        project: request.project.clone(),
                        name: request.name.clone(),
                        state: State::Queued,
                        progress: None,
                        error: None,
                    },
                    cancel,
                    ended,
                },
            );
            // The oldest that have ended make room.
            let over = jobs.len().saturating_sub(REMEMBERED);
            let old: Vec<u64> = jobs
                .iter()
                .filter(|(_, job)| !matches!(job.status.state, State::Queued | State::Running))
                .map(|(id, _)| *id)
                .take(over)
                .collect();
            for id in old {
                jobs.remove(&id);
            }
        }
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let (project, name) = (request.project.clone(), request.name.clone());
            let started = Instant::now();
            let result = inner.work(id, request, cancelled).await;
            let (state, error, cached) = match &result {
                Ok(outcome) => (State::Finished, None, outcome.cached),
                Err(SimError::Cancelled) => (
                    State::Cancelled,
                    Some(SimError::Cancelled.to_string()),
                    false,
                ),
                Err(error) => (State::Failed, Some(error.to_string()), false),
            };
            inner.change(id, |status| {
                status.state = state;
                status.error.clone_from(&error);
                if state == State::Finished {
                    status.progress = Some(1.0);
                }
            });
            (inner.emit)(Event::RunFinished {
                id,
                project,
                name,
                ok: result.is_ok(),
                cached,
                milliseconds: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                error,
            });
            let _ = end.send(Some(result));
        });
        id
    }

    /// Waits for a job's end: its results, or why there are none.
    pub async fn wait(&self, id: u64) -> Result<Arc<Outcome>, SimError> {
        let ended = self
            .inner
            .jobs
            .lock()
            .expect("jobs lock")
            .get(&id)
            .map(|job| job.ended.clone());
        let Some(mut ended) = ended else {
            return Err(SimError::Io(format!("there is no run {id}")));
        };
        let result = ended
            .wait_for(Option::is_some)
            .await
            .map_err(|_| SimError::Cancelled)?
            .clone();
        result.unwrap_or(Err(SimError::Cancelled))
    }

    /// Queues a run and waits for it.
    pub async fn run(&self, request: Request) -> Result<Arc<Outcome>, SimError> {
        let id = self.submit(request);
        self.wait(id).await
    }

    /// Stops a job that is queued or running. `false` if there is none
    /// such.
    pub fn cancel(&self, id: u64) -> bool {
        let jobs = self.inner.jobs.lock().expect("jobs lock");
        match jobs.get(&id) {
            Some(job) if matches!(job.status.state, State::Queued | State::Running) => {
                job.cancel.send(true).is_ok()
            }
            _ => false,
        }
    }

    pub fn status(&self, id: u64) -> Option<Status> {
        let jobs = self.inner.jobs.lock().expect("jobs lock");
        jobs.get(&id).map(|job| job.status.clone())
    }

    /// Every job that is remembered, oldest first.
    pub fn jobs(&self) -> Vec<Status> {
        let jobs = self.inner.jobs.lock().expect("jobs lock");
        jobs.values().map(|job| job.status.clone()).collect()
    }
}
