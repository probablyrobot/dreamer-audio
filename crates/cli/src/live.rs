//! `daudio live`: play a signal through the circuit's live model as it
//! goes, turn its knobs while it sounds, and say how it is doing.
//!
//! The backend holds what is asked and the analysis pane (or, with
//! `--native`, a process of the backend's) plays it, so all of this
//! needs the running window. Nothing here can hear: what is said of the
//! playing is what whoever plays it says.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use daudio_core::ProjectPath;
use daudio_core::analysis::{Amount, Signal};
use daudio_core::generator::PRESETS;
use daudio_core::live::{Asked, LiveOp, LiveState};
use daudio_core::trial::TrialOp;
use daudio_server::client;
use serde_json::{Value, json};

use crate::circuit;
use crate::projects::{Backend, backend, url_encoded, without_status};

type Failure = Box<dyn std::error::Error>;

/// What live play is, for the command's help and the tools'.
pub(crate) const ABOUT: &str = "Live play puts a signal through the circuit's live model as it \
    sounds, round and round, so that a knob turned is heard at once: nothing is rendered. The \
    live model is compiled from the circuit's netlist and is not ngspice: so far it plays \
    circuits of resistors, capacitors, inductors, potentiometers, switches and op-amps taken \
    as ideal, and refuses one with a diode, a transistor or a valve by naming the part. Each \
    part's values are the netlist's, which are the chosen part's where one is chosen; what it \
    leaves out of each kind is listed in `daudio live status`. `daudio live check` holds it \
    to ngspice at five positions of each knob and says the largest difference, and whether \
    the circuit meets the limit. The signal is the generator's (a preset's name, or its \
    settings as JSON), a sound of the library (`sound:NAME`) or a clip of the project \
    (`clip:FILE`). A knob is turned as ever, by a trial position: `daudio live set RV1 0.7` \
    is `daudio circuit control RV1 0.7 --try`. The analysis pane makes the sound, so the \
    window must be open, and a page may not make sound until someone has clicked in it; with \
    `--native` a process of the backend's plays it through this computer's sound output \
    instead, which is the path with the shorter delay. `daudio live status` says how long a \
    block takes against how long it lasts, and how many came late.";

#[derive(Subcommand)]
pub enum LiveCommand {
    /// Play a signal through the circuit's live model until stopped.
    Start {
        /// What goes in: a generator preset's name (`1 kHz at -10 dBV`),
        /// the generator's settings as JSON, `sound:NAME` or `clip:FILE`.
        /// The first preset if not given.
        signal: Option<String>,
        /// How much of it is gone round, like `2s`.
        #[arg(long, value_name = "TIME")]
        time: Option<String>,
        /// Play it through this computer's sound output by a process of
        /// the backend's, and not in the analysis pane.
        #[arg(long)]
        native: bool,
    },
    /// Stop it.
    Stop,
    /// What is asked to be played live, what plays it says of its
    /// blocks, what the model is made of and leaves out. This is what
    /// `daudio live` alone does.
    Status,
    /// Turn a knob or set a switch while it plays: a trial position.
    Set {
        /// The control: `RV1`.
        control: String,
        /// A turn from 0 to 1, or a switch's position.
        position: String,
    },
    /// The native engine itself, for the backend to start: it is told
    /// what to play on its standard input.
    #[command(hide = true)]
    Engine {
        /// `default`, `silent` or `none`; what `DAUDIO_LIVE_DEVICE`
        /// says if not given, and `default` without that.
        #[arg(long)]
        device: Option<String>,
    },
    /// Hold the live model to ngspice at five positions of each knob.
    Check {
        /// Samples a second: 44100, 48000, 88200 or 96000.
        #[arg(long, value_name = "HZ", default_value_t = 48_000.0)]
        rate: f64,
    },
}

async fn window(projects: &Path) -> Result<daudio_core::ServerInfo, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => Ok(info),
        Backend::None(_) => Err(
            "live play needs the window, which is not running; start it with `daudio up`".into(),
        ),
    }
}

fn query(project: Option<&ProjectPath>) -> String {
    project
        .map(|project| format!("?project={}", url_encoded(&project.to_string())))
        .unwrap_or_default()
}

/// The signal a command's or a tool's words name.
pub(crate) fn signal(text: Option<&str>) -> Result<Signal, Failure> {
    let text = text.map_or(PRESETS[0].0, str::trim);
    if let Some(name) = text.strip_prefix("sound:") {
        return Ok(Signal::Sound {
            name: name.to_owned(),
            full_scale: None,
        });
    }
    if let Some(file) = text.strip_prefix("clip:") {
        return Ok(Signal::Clip {
            file: file.to_owned(),
            full_scale: None,
        });
    }
    let written = if text.starts_with('{') {
        let mut settings: Value = serde_json::from_str(text)
            .map_err(|error| format!("the generator's settings are not JSON: {error}"))?;
        if settings.get("kind").is_none() {
            settings["kind"] = json!("generator");
        }
        settings
    } else {
        let preset = PRESETS
            .iter()
            .find(|(name, ..)| name.eq_ignore_ascii_case(text))
            .ok_or_else(|| {
                format!(
                    "`{text}` is no signal: give `sound:NAME`, `clip:FILE`, the generator's \
                     settings as JSON, or a preset: {}",
                    PRESETS.map(|(name, ..)| name).join(", ")
                )
            })?;
        serde_json::from_str(preset.2)?
    };
    match serde_json::from_value(written)? {
        signal @ Signal::Generator(_) => Ok(signal),
        _ => Err("live play takes the generator, a sound of the library or a clip".into()),
    }
}

/// What to start from the words of a command or a tool.
pub(crate) fn asked(
    said: Option<&str>,
    time: Option<&str>,
    native: bool,
) -> Result<Asked, Failure> {
    Ok(Asked {
        signal: signal(said)?,
        time: time.map(|time| Amount(time.to_owned())),
        engine: native.then(|| "native".to_owned()),
    })
}

/// Starts or stops; what the backend answers.
pub(crate) async fn change(
    projects: &Path,
    project: Option<&ProjectPath>,
    op: &LiveOp,
) -> Result<Value, Failure> {
    let info = window(projects).await?;
    let mut body = json!(op);
    if let (Some(project), Value::Object(body)) = (project, &mut body) {
        body.insert("project".to_owned(), json!(project));
    }
    Ok(client::post(&info, "/api/live", &body)
        .await
        .map_err(without_status)?)
}

/// What is asked and what is said of it, and what the model is made of.
pub(crate) async fn status(
    projects: &Path,
    project: Option<&ProjectPath>,
) -> Result<Value, Failure> {
    let info = window(projects).await?;
    let mut answer = client::get(&info, &format!("/api/live{}", query(project)))
        .await
        .map_err(without_status)?;
    // What the model is made of is asked for only while something is
    // asked: without a signal there is none.
    if answer["live"]["asked"].is_object()
        && let Ok(made) = client::get(&info, &format!("/api/live/made{}", query(project))).await
    {
        answer["made"] = made;
    }
    Ok(answer)
}

/// A state in words.
pub(crate) fn said(answer: &Value) -> String {
    let project = answer["project"].as_str().unwrap_or_default();
    let Ok(Some(state)) = serde_json::from_value::<Option<LiveState>>(answer["live"].clone())
    else {
        return format!("{project}: nothing has been asked to play live\n");
    };
    let signal = state.asked.as_ref().map(Asked::said).unwrap_or_default();
    let mut text = if state.playing {
        format!("{project}: asked to play {signal} live\n")
    } else {
        format!("{project}: stopped; it was {signal}\n")
    };
    if state.playing {
        match &state.heard {
            Some(heard) => text.push_str(&format!("{}\n", heard.told())),
            None if state.asked.as_ref().is_some_and(Asked::native) => {
                text.push_str("the backend's process has said nothing of it yet\n");
            }
            None => text.push_str(
                "no pane has said it plays it: the analysis pane must be open, and clicked \
                 in once\n",
            ),
        }
    }
    if let Some(taken) = answer["made"]["taken"].as_array() {
        for one in taken {
            text.push_str(&format!(
                "  {}, {}: {}\n",
                one["ref"].as_str().unwrap_or_default(),
                one["is"].as_str().unwrap_or_default(),
                one["from"].as_str().unwrap_or_default()
            ));
        }
    }
    if let Some(left) = answer["made"]["left_out"].as_array() {
        for one in left {
            text.push_str(&format!(
                "  left out of every {}: {}\n",
                one["kind"].as_str().unwrap_or_default(),
                one["what"].as_str().unwrap_or_default()
            ));
        }
    }
    text
}

/// The live model held to ngspice; what the backend answers.
pub(crate) async fn check(
    projects: &Path,
    project: Option<&ProjectPath>,
    rate: f64,
) -> Result<Value, Failure> {
    let info = window(projects).await?;
    let ask = match project {
        Some(_) => format!("{}&rate={rate}", query(project)),
        None => format!("?rate={rate}"),
    };
    Ok(client::get(&info, &format!("/api/live/check{ask}"))
        .await
        .map_err(without_status)?)
}

/// A check in words: the sentence, and a line for each position.
pub(crate) fn check_said(answer: &Value) -> String {
    let mut text = format!(
        "{}: {}\n",
        answer["project"].as_str().unwrap_or_default(),
        answer["said"].as_str().unwrap_or_default()
    );
    for one in answer["held"].as_array().into_iter().flatten() {
        let control = one["control"].as_str().unwrap_or_default();
        let place = if control.is_empty() {
            "as it stands".to_owned()
        } else {
            format!("{control} at {}", one["position"])
        };
        text.push_str(&format!(
            "  {place}: {:.3} dB to 10 kHz, {:.3} dB to 20 kHz{}\n",
            one["to_10k"].as_f64().unwrap_or(f64::NAN),
            one["to_20k"].as_f64().unwrap_or(f64::NAN),
            if one["meets"] == json!(true) {
                ""
            } else {
                ", over the limit"
            }
        ));
    }
    text
}

pub async fn run(
    command: Option<LiveCommand>,
    target: circuit::Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    if let Some(LiveCommand::Engine { device }) = &command {
        let device = device
            .clone()
            .or_else(|| std::env::var("DAUDIO_LIVE_DEVICE").ok())
            .unwrap_or_else(|| "default".to_owned());
        // It reads its input for as long as it lives: on a thread of
        // its own.
        return Ok(tokio::task::spawn_blocking(move || crate::live_engine::run(&device)).await?);
    }
    let projects = projects?;
    let project = target.project();
    let op = match command.unwrap_or(LiveCommand::Status) {
        LiveCommand::Engine { .. } => unreachable!("handled above"),
        LiveCommand::Status => {
            let answer = status(&projects, project).await?;
            if target.json() {
                println!("{answer:#}");
            } else {
                print!("{}", said(&answer));
            }
            return Ok(ExitCode::SUCCESS);
        }
        LiveCommand::Set { control, position } => {
            let op = TrialOp::Set {
                reference: control,
                setting: circuit::setting_of(position),
            };
            let answer = circuit::controls(&projects, project, Some(&op)).await?;
            if target.json() {
                println!("{answer:#}");
            } else {
                print!("{}", circuit::controls_text(&answer));
            }
            return Ok(ExitCode::SUCCESS);
        }
        LiveCommand::Check { rate } => {
            let answer = check(&projects, project, rate).await?;
            if target.json() {
                println!("{answer:#}");
            } else {
                print!("{}", check_said(&answer));
            }
            return Ok(ExitCode::SUCCESS);
        }
        LiveCommand::Start {
            signal,
            time,
            native,
        } => LiveOp::Start(asked(signal.as_deref(), time.as_deref(), native)?),
        LiveCommand::Stop => LiveOp::Stop,
    };
    let answer = change(&projects, project, &op).await?;
    if target.json() {
        println!("{answer:#}");
    } else {
        print!("{}", said(&answer));
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_is_a_preset_a_sound_a_clip_or_the_generators_settings() {
        assert!(matches!(signal(None).unwrap(), Signal::Generator(_)));
        assert!(matches!(
            signal(Some("1 khz at -10 dbv")).unwrap(),
            Signal::Generator(_)
        ));
        assert!(matches!(
            signal(Some(r#"{"wave": "sine", "frequency": "440Hz"}"#)).unwrap(),
            Signal::Generator(_)
        ));
        assert_eq!(
            signal(Some("sound:test-tone")).unwrap(),
            Signal::Sound {
                name: "test-tone".to_owned(),
                full_scale: None
            }
        );
        assert_eq!(
            signal(Some("clip:riff.wav")).unwrap(),
            Signal::Clip {
                file: "riff.wav".to_owned(),
                full_scale: None
            }
        );
        let refused = signal(Some("loud")).unwrap_err().to_string();
        assert!(refused.starts_with("`loud` is no signal"), "{refused}");
        let other = signal(Some(
            r#"{"kind": "sine", "frequency": "1kHz", "amplitude": "1V"}"#,
        ))
        .unwrap_err()
        .to_string();
        assert_eq!(
            other,
            "live play takes the generator, a sound of the library or a clip"
        );
    }
}
