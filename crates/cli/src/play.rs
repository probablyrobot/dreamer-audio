//! `daudio play`: start and stop playing rendered sound, and say what is
//! played.
//!
//! The backend holds what is wanted and the analysis pane plays it, so
//! all of this needs the running window. Nothing here can hear: what is
//! said of the sound comes from measurements, and what is said of the
//! playing is what the pane says.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use daudio_core::ProjectPath;
use daudio_core::playback::{Asked, PlayOp, Playback, Side, Sound, region};
use daudio_server::client;
use serde_json::{Value, json};

use crate::circuit;
use crate::projects::{Backend, backend, url_encoded, without_status};

type Failure = Box<dyn std::error::Error>;

/// What playing is, for the command's help and the tools'.
pub(crate) const ABOUT: &str = "The sounds there are come from the analyses of kind `render` \
    whose reports are kept (the last sixteen of a project, an earlier window's too): each gives what came out (`7:out`), what went in (`7:in`) \
    and, with a cabinet, what came out before it (`7:dry`); a render made over a sweep gives \
    them for each setting (`7.2:out`). `daudio play list` names them with their levels. A sound \
    of the library is heard as it is, through nothing, by `sound:NAME`, and a clip of the \
    project by `clip:FILE`. One \
    sound is played, or two in time with each other to switch between (A and B): the input \
    against the output, two settings of a control, or the same render before and after a \
    change to the circuit. `--match` brings the louder of the two down to the other's root \
    mean square, so that the difference heard is not just loudness. It goes round, the whole \
    sound or a stretch of it, until it is stopped. The analysis pane makes the sound, so the \
    window must be open, and a page may not make sound until someone has clicked in it: \
    `daudio play status` says whether the pane is playing or waiting for that click.";

#[derive(Subcommand)]
pub enum PlayCommand {
    /// The sounds there are to play, with how long and how loud each is.
    /// This is what `daudio play` alone does.
    List,
    /// Play a sound, or two to switch between, round and round until
    /// stopped. With no sound named: what the newest render gave.
    Start {
        /// The sound to play (A), as the list names it: `7:out`; or
        /// `sound:NAME`, `clip:FILE` for one as it is.
        sound: Option<String>,
        /// A second sound (B), played in time with the first.
        #[arg(long, value_name = "SOUND")]
        against: Option<String>,
        /// Which of the two is heard: `a` or `b`.
        #[arg(long, value_name = "SIDE", default_value = "a")]
        hear: Side,
        /// Bring the louder of the two down to the quieter's level.
        #[arg(long = "match")]
        matched: bool,
        /// Go round a stretch only, in seconds: `0.5..1.2`.
        #[arg(long = "loop", value_name = "FROM..TO")]
        region: Option<String>,
    },
    /// Switch to the other of the two sounds, where the playing is.
    Hear {
        /// `a` or `b`.
        side: Side,
    },
    /// Stop playing.
    Stop,
    /// What is asked to be played, and what the pane says it is doing.
    Status,
}

async fn window(projects: &Path) -> Result<daudio_core::ServerInfo, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => Ok(info),
        Backend::None(_) => {
            Err("playing needs the window, which is not running; start it with `daudio up`".into())
        }
    }
}

/// The sounds of a project and what is played, as the backend has them.
pub(crate) async fn state(
    projects: &Path,
    project: Option<&ProjectPath>,
) -> Result<(ProjectPath, Vec<Sound>, Option<Playback>), Failure> {
    let info = window(projects).await?;
    let query = project
        .map(|project| format!("?project={}", url_encoded(&project.to_string())))
        .unwrap_or_default();
    let answer = client::get(&info, &format!("/api/play{query}"))
        .await
        .map_err(without_status)?;
    Ok((
        serde_json::from_value(answer["project"].clone())?,
        serde_json::from_value(answer["sounds"].clone())?,
        serde_json::from_value(answer["playback"].clone())?,
    ))
}

/// The list, as text.
pub(crate) fn listed(sounds: &[Sound]) -> String {
    if sounds.is_empty() {
        return "no sound yet: run an analysis of kind `render`, with the window running\n"
            .to_owned();
    }
    sounds.iter().map(|sound| sound.said() + "\n").collect()
}

/// What is played, as text.
pub(crate) fn said(playback: Option<&Playback>) -> String {
    match playback {
        Some(playback) => playback.said().join("\n") + "\n",
        None => "nothing has been asked to play\n".to_owned(),
    }
}

/// Changes what is played; what is played after it.
pub(crate) async fn change(
    projects: &Path,
    project: Option<&ProjectPath>,
    op: &PlayOp,
) -> Result<Playback, Failure> {
    let info = window(projects).await?;
    let mut body = json!(op);
    if let (Some(project), Value::Object(body)) = (project, &mut body) {
        body.insert("project".to_owned(), json!(project));
    }
    let answer = client::post(&info, "/api/play", &body)
        .await
        .map_err(without_status)?;
    Ok(serde_json::from_value(answer)?)
}

/// What to start from the words of a command or a tool.
pub(crate) fn asked(
    sound: Option<&str>,
    against: Option<&str>,
    hear: Side,
    matched: bool,
    stretch: Option<&str>,
) -> Result<Asked, Failure> {
    Ok(Asked {
        a: sound.map(str::to_owned),
        b: against.map(str::to_owned),
        hear,
        matched,
        region: stretch.map(region).transpose()?,
    })
}

pub async fn run(
    command: Option<PlayCommand>,
    target: circuit::Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    let project = target.project();
    let op = match command.unwrap_or(PlayCommand::List) {
        PlayCommand::List => {
            let (project, sounds, _) = state(&projects, project).await?;
            if target.json() {
                println!("{:#}", json!({ "project": project, "sounds": sounds }));
            } else {
                print!("{project}:\n{}", listed(&sounds));
            }
            return Ok(ExitCode::SUCCESS);
        }
        PlayCommand::Status => {
            let (project, _, playback) = state(&projects, project).await?;
            if target.json() {
                println!("{:#}", json!({ "project": project, "playback": playback }));
            } else {
                print!("{project}: {}", said(playback.as_ref()));
            }
            return Ok(ExitCode::SUCCESS);
        }
        PlayCommand::Start {
            sound,
            against,
            hear,
            matched,
            region,
        } => PlayOp::Start(asked(
            sound.as_deref(),
            against.as_deref(),
            hear,
            matched,
            region.as_deref(),
        )?),
        PlayCommand::Hear { side } => PlayOp::Hear { side },
        PlayCommand::Stop => PlayOp::Stop,
    };
    let playback = change(&projects, project, &op).await?;
    if target.json() {
        println!("{:#}", json!(playback));
    } else {
        print!("{}: {}", playback.project, said(Some(&playback)));
    }
    Ok(ExitCode::SUCCESS)
}
