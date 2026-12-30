//! The native live engine, started and watched by the backend.
//!
//! `daudio live engine` is a process of this program that plays a
//! compiled circuit in this computer's audio callback
//! (`crates/cli/src/live_engine.rs`). The backend starts one when live
//! play is asked for with the `native` engine, gives it the circuit and
//! the signal, passes on every knob that is turned, and keeps what it
//! says of its blocks as what is heard of the playing. It is stopped
//! with the playing, and goes when the backend goes: its input ends.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use daudio_core::Event;
use daudio_core::ProjectPath;
use daudio_core::live::Heard;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::Shared;
use crate::live::{Live, Source};

/// How long the engine has to say it is ready, or that it took a
/// circuit.
const ANSWER: Duration = Duration::from_secs(10);

/// The engine that is running.
pub struct Native {
    pub project: ProjectPath,
    pub serial: u64,
    /// Samples a second of the sound output: what the circuit is
    /// compiled for.
    pub rate: f64,
    shape: String,
    /// How many times a sample the model that plays steps, and what it
    /// is made of apart from where its controls stand.
    over: usize,
    still: Option<String>,
    /// What the engine answers to `record` and `keep`.
    answered: tokio::sync::mpsc::UnboundedReceiver<Value>,
    child: Child,
    stdin: ChildStdin,
}

/// A started engine that plays nothing yet.
pub struct Started {
    pub rate: f64,
    pub device: String,
    child: Child,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
}

/// The program that is the engine: what `DAUDIO_LIVE_ENGINE` names, or
/// this program if it is `daudio`.
fn program() -> Result<PathBuf, String> {
    if let Some(named) = std::env::var_os("DAUDIO_LIVE_ENGINE") {
        return Ok(PathBuf::from(named));
    }
    let own = std::env::current_exe().map_err(|error| error.to_string())?;
    if own.file_stem().and_then(|name| name.to_str()) == Some("daudio") {
        Ok(own)
    } else {
        Err("this backend was not started by `daudio`, and has no native engine".to_owned())
    }
}

async fn answer(lines: &mut Lines<BufReader<ChildStdout>>, key: &str) -> Result<Value, String> {
    loop {
        let line = tokio::time::timeout(ANSWER, lines.next_line())
            .await
            .map_err(|_| "the native engine did not answer".to_owned())?
            .map_err(|error| format!("the native engine cannot be read: {error}"))?
            .ok_or("the native engine stopped before it answered")?;
        let Ok(said) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(problem) = said["failed"].as_str() {
            return Err(problem.to_owned());
        }
        if said[key] == Value::Bool(true) {
            return Ok(said);
        }
    }
}

/// Starts the engine and hears what it plays into.
pub async fn start() -> Result<Started, String> {
    let mut child = Command::new(program()?)
        .args(["live", "engine"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("the native engine did not start: {error}"))?;
    let stdin = child.stdin.take().ok_or("the native engine has no input")?;
    let stdout = child
        .stdout
        .take()
        .ok_or("the native engine has no output")?;
    let mut lines = BufReader::new(stdout).lines();
    let ready = answer(&mut lines, "ready").await?;
    Ok(Started {
        rate: ready["rate"].as_f64().unwrap_or(0.0),
        device: ready["device"].as_str().unwrap_or_default().to_owned(),
        child,
        stdin,
        lines,
    })
}

fn positions(live: &Live) -> String {
    live.controls
        .iter()
        .map(|control| format!(" {}", control.at))
        .collect()
}

impl Started {
    /// Gives it the circuit and the signal, has it play, and keeps it
    /// as the engine of this asking: what it says from here on is what
    /// is heard of the playing.
    pub async fn play(
        mut self,
        shared: &Arc<Shared>,
        project: &ProjectPath,
        serial: u64,
        live: &Live,
        source: &Source,
        still: Option<String>,
    ) -> Result<(), String> {
        let model = live.model.to_bytes();
        let signal: Vec<u8> = source
            .volts
            .iter()
            .flat_map(|volt| {
                #[allow(clippy::cast_possible_truncation)]
                (*volt as f32).to_le_bytes()
            })
            .collect();
        let gone = |error: std::io::Error| format!("the native engine went: {error}");
        let head = format!(
            "load {} {} {} {} {}{}\n",
            source.rate,
            source.scale,
            source.into,
            model.len(),
            signal.len(),
            positions(live)
        );
        self.stdin.write_all(head.as_bytes()).await.map_err(gone)?;
        self.stdin.write_all(&model).await.map_err(gone)?;
        self.stdin.write_all(&signal).await.map_err(gone)?;
        self.stdin.flush().await.map_err(gone)?;
        answer(&mut self.lines, "loaded").await?;
        // A sound input in the signal's place: it is opened before
        // anything is said to play, so that one that cannot be is a
        // refusal.
        let mut input = None;
        if let Some(listen) = &source.listen {
            let line = format!(
                "listen {} {} {}\n",
                listen.full_scale,
                listen.channel,
                listen.device.as_deref().unwrap_or_default()
            );
            self.stdin.write_all(line.as_bytes()).await.map_err(gone)?;
            self.stdin.flush().await.map_err(gone)?;
            let heard = answer(&mut self.lines, "listening").await?;
            input = heard["input"].as_str().map(str::to_owned);
        }
        self.stdin.write_all(b"play\n").await.map_err(gone)?;
        self.stdin.flush().await.map_err(gone)?;

        let rate = self.rate;
        let device = self.device.clone();
        let mut lines = self.lines;
        let listening = Arc::clone(shared);
        let (answers, answered) = tokio::sync::mpsc::unbounded_channel::<Value>();
        tokio::spawn(async move {
            // The round trip that was last timed stays said until
            // another is.
            let mut trip: Option<daudio_core::live::Trip> = None;
            let hear = |state: &str,
                        said: &Value,
                        problem: Option<String>,
                        trip: &Option<daudio_core::live::Trip>| {
                let mut held = listening.live.lock().expect("live lock");
                if let Some(now) = held.as_mut() {
                    let listens = said["listening"] == Value::Bool(true);
                    now.hear(Heard {
                        input: input.clone().filter(|_| listens),
                        in_peak: said["in_peak"].as_f64().filter(|_| listens),
                        out_peak: said["out_peak"].as_f64(),
                        in_clipped: said["in_clipped"].as_u64().unwrap_or(0),
                        slips: said["slips"].as_u64().unwrap_or(0),
                        #[allow(clippy::cast_possible_truncation)]
                        delay: said["delay"].as_u64().unwrap_or(0) as u32,
                        trip: trip.clone(),
                        claimed: None,
                        #[allow(clippy::cast_precision_loss)]
                        recorded: said["recorded"]
                            .as_u64()
                            .map(|frames| frames as f64 / rate.max(1.0)),
                        serial,
                        state: state.to_owned(),
                        engine: "native".to_owned(),
                        device: Some(device.clone()),
                        rate,
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        block: said["block"].as_u64().unwrap_or(0) as u32,
                        mean: said["mean"].as_f64().unwrap_or(0.0),
                        worst: said["worst"].as_f64().unwrap_or(0.0),
                        overruns: said["overruns"].as_u64().unwrap_or(0),
                        ahead: said["ahead"].as_f64(),
                        gaps: said["gaps"].as_u64().unwrap_or(0),
                        round: serde_json::from_value(said["round"].clone()).ok(),
                        clipped: said["clipped"].as_u64().unwrap_or(0),
                        before: said["before"].as_f64(),
                        coarse: false,
                        #[allow(clippy::cast_possible_truncation)]
                        over: said["over"].as_u64().unwrap_or(0) as u32,
                        solver: said["solver"].as_f64(),
                        #[allow(clippy::cast_possible_truncation)]
                        most: said["most"].as_u64().unwrap_or(0) as u32,
                        held: said["held"].as_u64().unwrap_or(0),
                        said: problem,
                    });
                }
            };
            let mut last = Value::Null;
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(said) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                // In the engine's word: playing, catching up, or that it
                // cannot keep up.
                let state = |said: &Value| said["state"].as_str().unwrap_or("playing").to_owned();
                if said["state"].is_string() {
                    hear(&state(&said), &said, None, &trip);
                    last = said;
                } else if said["trip"].is_object() {
                    trip = serde_json::from_value(said["trip"].clone()).ok();
                    hear(&state(&last), &last, None, &trip);
                } else if let Some(problem) = said["failed"].as_str() {
                    hear(&state(&last), &last, Some(problem.to_owned()), &trip);
                } else if said["kept"] == Value::Bool(true)
                    || said["recording"] == Value::Bool(true)
                {
                    // Answers to what was asked of it: whoever asked
                    // is told by the watch below.
                    let _ = answers.send(said);
                }
            }
            // It went. If that was not asked for, it is said.
            hear(
                "failed",
                &last,
                Some("the native engine stopped".to_owned()),
                &trip,
            );
        });
        let old = shared.live_native.lock().await.replace(Native {
            project: project.clone(),
            serial,
            rate,
            shape: live.shape.clone(),
            over: live.model.over,
            still,
            answered,
            child: self.child,
            stdin: self.stdin,
        });
        if let Some(old) = old {
            old.end().await;
        }
        Ok(())
    }
}

impl Native {
    async fn end(mut self) {
        let _ = self.stdin.write_all(b"quit\n").await;
        let _ = self.stdin.flush().await;
        drop(self.stdin);
        if tokio::time::timeout(Duration::from_secs(2), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
    }
}

/// Stops the engine, if one is running for this project (or any, with
/// none named).
pub async fn stop(shared: &Shared, project: Option<&ProjectPath>) {
    let taken = {
        let mut native = shared.live_native.lock().await;
        match native.as_ref() {
            Some(one) if project.is_none_or(|project| *project == one.project) => native.take(),
            _ => None,
        }
    };
    if let Some(native) = taken {
        native.end().await;
    }
}

/// Samples a second of the engine that plays a project's circuit; 48
/// kHz where none does.
pub fn rate(shared: &Shared, project: &ProjectPath) -> f64 {
    shared
        .live_native
        .try_lock()
        .ok()
        .and_then(|native| {
            native
                .as_ref()
                .filter(|one| one.project == *project)
                .map(|one| one.rate)
        })
        .unwrap_or(48_000.0)
}

/// Tells the engine that plays a project's circuit something, and
/// where it answers, waits for that. Nothing if no engine plays it.
pub async fn tell(
    shared: &Shared,
    project: &ProjectPath,
    line: &str,
    answer: Option<&str>,
) -> Option<Result<Value, String>> {
    let mut native = shared.live_native.lock().await;
    let engine = native.as_mut().filter(|one| one.project == *project)?;
    // What was answered to nobody is not this one's answer.
    while engine.answered.try_recv().is_ok() {}
    let sent = async {
        engine.stdin.write_all(line.as_bytes()).await?;
        engine.stdin.write_all(b"\n").await?;
        engine.stdin.flush().await
    };
    if let Err(error) = sent.await {
        return Some(Err(format!("the native engine went: {error}")));
    }
    let Some(key) = answer else {
        return Some(Ok(Value::Null));
    };
    Some(
        match tokio::time::timeout(ANSWER, async {
            while let Some(said) = engine.answered.recv().await {
                if said[key] == Value::Bool(true) {
                    return Some(said);
                }
            }
            None
        })
        .await
        {
            Ok(Some(said)) => Ok(said),
            Ok(None) => Err("the native engine stopped".to_owned()),
            Err(_) => Err("the native engine did not answer".to_owned()),
        },
    )
}

/// A knob was turned or the circuit changed: the engine's knobs are
/// turned to where the circuit's stand, or the changed circuit is put
/// in the place of the one that plays.
async fn follow(shared: &Arc<Shared>, project: &ProjectPath) {
    let mut native = shared.live_native.lock().await;
    let Some(engine) = native.as_mut().filter(|one| one.project == *project) else {
        return;
    };
    let asked = shared
        .live
        .lock()
        .expect("live lock")
        .as_ref()
        .filter(|state| state.serial == engine.serial && state.playing)
        .and_then(|state| state.asked.clone());
    let Some(asked) = asked else {
        return;
    };
    let file = shared.store.directory(project).join("circuit.json");
    let set = |controls: &[crate::live::Turned]| -> String {
        controls
            .iter()
            .enumerate()
            .map(|(control, at)| format!("set {control} {}\n", at.at))
            .collect()
    };
    let stand = crate::live::stands(shared, project, &file, &asked, engine.rate, true);
    // A model that steps eight times a sample steps as often as any is
    // advised to, and one whose stepping was asked for is not advised:
    // made of the same, it is this circuit's model with the knobs
    // turned, whatever making the model again will say of its
    // stepping. So the knobs are turned at once, and the model is made
    // after, for what else it says.
    if let Some(stand) = &stand
        && (engine.over == 8 || asked.over.is_some())
        && engine.still.as_deref() == Some(stand.still.as_str())
    {
        let lines = set(&stand.controls);
        if engine.stdin.write_all(lines.as_bytes()).await.is_err()
            || engine.stdin.flush().await.is_err()
        {
            return;
        }
    }
    // Making a model plays sines through it, which for a large circuit
    // takes a second: not on a thread that answers requests.
    let made = {
        let (shared, project, file, asked, rate) = (
            Arc::clone(shared),
            project.clone(),
            file.clone(),
            asked.clone(),
            engine.rate,
        );
        tokio::task::spawn_blocking(move || {
            crate::live::made(&shared, &project, &file, &asked, rate, true)
        })
        .await
    };
    let Ok(Ok((live, _))) = made else {
        // A circuit that cannot be played now goes on as it was: the
        // pane and the status say what is wrong with it.
        return;
    };
    let shape = live.shape.clone();
    let sent = if shape == engine.shape {
        let lines = set(&live.controls);
        engine.stdin.write_all(lines.as_bytes()).await
    } else {
        let model = live.model.to_bytes();
        let head = format!("swap {}{}\n", model.len(), positions(&live));
        match engine.stdin.write_all(head.as_bytes()).await {
            Ok(()) => engine.stdin.write_all(&model).await,
            Err(error) => Err(error),
        }
    };
    if sent.is_ok() && engine.stdin.flush().await.is_ok() {
        engine.shape = shape;
        engine.over = live.model.over;
        engine.still = stand.map(|stand| stand.still);
    }
}

/// Follows the backend's events for as long as it runs.
pub fn watch(shared: &Arc<Shared>) {
    let mut events = shared.events.subscribe();
    let shared = Arc::clone(shared);
    tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(Event::ControlsChanged { project } | Event::CircuitChanged { project }) => {
                    follow(&shared, &project).await;
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            }
        }
    });
}
