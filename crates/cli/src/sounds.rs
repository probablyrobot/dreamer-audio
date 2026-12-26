//! `daudio sounds`: the sound library every project can play from.
//!
//! Reading the library needs nothing running. Changing it goes through
//! the backend, which is the one that writes `bench.sqlite`. A sound
//! from the web is fetched here, in this command's own process, and
//! handed to the backend as a file.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use daudio_core::ProjectPath;
use daudio_core::circuit::Termination;
use daudio_core::sound::Sound;
use daudio_server::client;
use daudio_server::projects::Repository;
use daudio_server::sounds::{self, Added, FILE_LIMIT, Library, New};
use serde_json::json;

use crate::projects::{Backend, backend, without_status};

type Failure = Box<dyn std::error::Error>;

/// What the library is, for the command's help and the tools'.
pub(crate) const ABOUT: &str = "The library is shared by every project: its files are in the \
    projects repository's `sounds/` and their records in `bench.sqlite`. A record says what the \
    sound is (`--instrument`: guitar, bass, piano, keys, drums, voice, synth, mix, test), how \
    it was taken (`--capture`: `di` straight from the instrument, `line`, `microphone`, \
    `made`), what voltage a full-scale sample stands for (`--full-scale`, 1 V if not said) and \
    what source to model behind it (`--source`, a pickup for `di` and a line output for `line` \
    if not said): a guitar plugged straight in and a piano at line level are not the same thing \
    to a circuit. A sound is kept only under a licence that allows keeping it (`--licence`: \
    own, PD, CC0-1.0, CC-BY-4.0, CC-BY-SA-4.0, CC-BY-NC-4.0 and their kin, or permission), with \
    whoever made it named (`--by`) where the licence asks for that; without one it is refused. \
    WAV and FLAC are taken. A starter set comes with the app, synthesized and not recorded. \
    Play one through a circuit with a `signal` of `{\"kind\": \"sound\", \"name\": NAME}` in a \
    `tran` or a `render`.";

/// What a sound is, as its record needs it said.
#[derive(Args, Clone)]
pub struct About {
    /// What to call it: small letters, digits, `-` and `_` [default: the
    /// file's name]
    #[arg(long)]
    name: Option<String>,
    /// What plays: guitar, bass, piano, keys, drums, voice, synth, mix, test
    #[arg(long)]
    instrument: String,
    /// How it was taken: di, line, microphone, made
    #[arg(long)]
    capture: String,
    /// The licence it is kept under: own, PD, CC0-1.0, CC-BY-4.0, ...
    #[arg(long)]
    licence: String,
    /// Whoever made it, where the licence wants them named.
    #[arg(long)]
    by: Option<String>,
    /// The voltage a full-scale sample stands for [default: 1V]
    #[arg(long, value_name = "VOLTS")]
    full_scale: Option<String>,
    /// The source to model behind it, as JSON:
    /// '{"kind": "pickup", "resistance": "6k", "inductance": "2.5", "capacitance": "500p"}'
    #[arg(long, value_name = "JSON")]
    source: Option<String>,
    /// Anything else worth knowing of it.
    #[arg(long)]
    note: Option<String>,
}

#[derive(Subcommand)]
pub enum SoundsCommand {
    /// List the sounds, or those that answer some words. This is what
    /// `daudio sounds` alone does.
    List {
        /// Words to look for in a sound's name, instrument, source,
        /// origin, maker and note.
        text: Vec<String>,
        /// Only this instrument's.
        #[arg(long)]
        instrument: Option<String>,
    },
    /// Print everything known of a sound.
    Show { name: String },
    /// Add a sound from a WAV or FLAC file. Needs the backend.
    #[command(after_help = ABOUT)]
    Add {
        file: PathBuf,
        #[command(flatten)]
        about: About,
        /// The address it was fetched from, if it was.
        #[arg(long, value_name = "ADDRESS")]
        from: Option<String>,
    },
    /// Fetch a sound from an address and add it: over https, with
    /// nothing sent but the request. Needs the backend.
    #[command(after_help = ABOUT)]
    Fetch {
        /// Where the WAV or FLAC file is: https://...
        address: String,
        #[command(flatten)]
        about: About,
    },
    /// Put back the file of a sound whose file is not here: fetched
    /// again from the address its record has, or taken from `--file`.
    /// It is kept only if it is the same bytes, by its hash.
    Get {
        name: String,
        /// The file, if it is not to be fetched.
        #[arg(long, value_name = "FILE")]
        file: Option<PathBuf>,
    },
    /// Keep what the signal generator makes as a sound of the library.
    /// Needs the backend.
    Make {
        /// What to call it.
        name: String,
        /// The signal as JSON: '{"kind": "generator", "wave": "strum", "chord": "E"}'
        signal: String,
        /// How long, like `3s`.
        #[arg(long)]
        time: Option<String>,
    },
    /// Copy a sound into a project's `audio/`, as a clip of its own.
    Copy {
        name: String,
        /// The project [default: the selected one]
        #[arg(long, value_name = "PATH")]
        project: Option<ProjectPath>,
    },
    /// Take a sound out of the library: its record and its file go to
    /// the projects repository's trash. Needs the backend.
    Remove { name: String },
    /// Call a sound of the library something else: its record and its
    /// file. Needs the backend.
    Rename {
        name: String,
        /// The new name: small letters, digits, `-` and `_`.
        to: String,
    },
}

const NEEDS_BACKEND: &str = "the backend is not running, and it is the one that writes the \
    sound library; start it with `daudio up` or `daudio serve`";

fn repository(projects: &Path) -> Result<Repository, Failure> {
    Repository::open(projects)?.ok_or_else(|| {
        format!(
            "{0} is not a projects repository; make one with `daudio projects init {0}`",
            projects.display()
        )
        .into()
    })
}

/// The library as its files have it. Nothing needs to be running.
pub(crate) fn library(projects: &Path) -> Result<Library, Failure> {
    Ok(sounds::library_of(&repository(projects)?)?)
}

/// The list, as text: the sounds that answer, and what was left out.
pub(crate) fn listed(library: &Library, text: &str, instrument: Option<&str>) -> String {
    let found = library.search(text, instrument);
    let mut out = String::new();
    for sound in &found {
        out.push_str(&library.line(sound));
        out.push('\n');
    }
    if found.is_empty() {
        out.push_str("no sound answers that\n");
    }
    for unread in &library.unread {
        out.push_str(&format!("not a sound's record, and not used: {unread}\n"));
    }
    out
}

/// A sound to add, from what a command or a tool was given.
#[expect(
    clippy::too_many_arguments,
    reason = "a record has that many things in it"
)]
pub(crate) fn new(
    file: PathBuf,
    name: Option<&str>,
    instrument: &str,
    capture: &str,
    licence: &str,
    by: Option<&str>,
    full_scale: Option<&str>,
    source: Option<&str>,
    note: Option<&str>,
    from: Option<&str>,
) -> Result<New, Failure> {
    let source = source
        .map(|text| {
            serde_json::from_str::<Termination>(text).map_err(|error| {
                format!(
                    "`--source` is a source as JSON, like {{\"kind\": \"pickup\", \
                     \"resistance\": \"6k\", \"inductance\": \"2.5\", \"capacitance\": \
                     \"500p\"}}: {error}"
                )
            })
        })
        .transpose()?;
    Ok(New {
        file,
        name: name.map(str::to_owned),
        instrument: instrument.to_owned(),
        capture: capture.to_owned(),
        full_scale: full_scale.map(str::to_owned),
        source,
        licence: licence.to_owned(),
        by: by.unwrap_or_default().to_owned(),
        from: from.map(str::to_owned),
        note: note.unwrap_or_default().to_owned(),
    })
}

fn of(about: &About, file: PathBuf, from: Option<&str>) -> Result<New, Failure> {
    new(
        file,
        about.name.as_deref(),
        &about.instrument,
        &about.capture,
        &about.licence,
        about.by.as_deref(),
        about.full_scale.as_deref(),
        about.source.as_deref(),
        about.note.as_deref(),
        from,
    )
}

/// Adds a sound from a file, through the backend.
pub(crate) async fn add(projects: &Path, new: &New) -> Result<Added, Failure> {
    // Said before anything is asked of anyone.
    if let Some(problem) = daudio_core::sound::keeping_problem(&new.licence, &new.by) {
        return Err(format!("this sound is not kept: {problem}").into());
    }
    let Backend::Running(info) = backend(projects).await? else {
        return Err(NEEDS_BACKEND.into());
    };
    let mut new = new.clone();
    new.file = std::path::absolute(&new.file)?;
    let answer = client::post(&info, "/api/sounds/add", &json!(new))
        .await
        .map_err(without_status)?;
    Ok(serde_json::from_value(answer)?)
}

/// Where a fetched file is held until the backend has taken it.
fn holding(projects: &Path) -> Result<PathBuf, Failure> {
    let directory = repository(projects)?.cache_dir().join("fetched");
    std::fs::create_dir_all(&directory)?;
    Ok(directory.join(format!("{}", std::process::id())))
}

/// Fetches a sound from an address and adds it. The licence is asked
/// for before anything is fetched.
pub(crate) async fn fetch(projects: &Path, address: &str, new: &New) -> Result<Added, Failure> {
    if let Some(problem) = daudio_core::sound::keeping_problem(&new.licence, &new.by) {
        return Err(format!("this sound is not kept: {problem}").into());
    }
    let Backend::Running(_) = backend(projects).await? else {
        return Err(NEEDS_BACKEND.into());
    };
    let held = holding(projects)?;
    daudio_server::fetch::fetch(address, &held, FILE_LIMIT).await?;
    let mut new = new.clone();
    new.file.clone_from(&held);
    new.from = Some(address.to_owned());
    if new.name.is_none() {
        // The last part of the address, without what follows a `?`.
        let path = address.split(['?', '#']).next().unwrap_or(address);
        new.name = Some(sounds::name_from(path));
    }
    let added = add(projects, &new).await;
    let _ = std::fs::remove_file(&held);
    added
}

/// Puts back a sound's file: from `file`, or fetched from where its
/// record says it came from.
pub(crate) async fn get(
    projects: &Path,
    name: &str,
    file: Option<&Path>,
) -> Result<Sound, Failure> {
    let library = library(projects)?;
    let sound = library.find(name)?.clone();
    if library.present(&sound) {
        return Err(format!("the file of `{name}` is here already").into());
    }
    // Through the backend where there is one, so that the panes hear of
    // it; the file is checked against the record either way.
    let restore = async |file: &Path| -> Result<Sound, Failure> {
        match backend(projects).await? {
            Backend::Running(info) => {
                let answer = client::post(
                    &info,
                    "/api/sounds/restore",
                    &json!({ "name": name, "file": std::path::absolute(file)? }),
                )
                .await
                .map_err(without_status)?;
                Ok(serde_json::from_value(answer["restored"].clone())?)
            }
            Backend::None(_) => Ok(sounds::restore(&library, name, file)?),
        }
    };
    match file {
        Some(file) => restore(file).await,
        None => {
            if !sound.fetched() {
                return Err(format!(
                    "`{name}` was added from the file `{}`, not fetched: give that file with \
                     `--file`",
                    sound.from
                )
                .into());
            }
            let held = holding(projects)?;
            daudio_server::fetch::fetch(&sound.from, &held, FILE_LIMIT).await?;
            let restored = restore(&held).await;
            let _ = std::fs::remove_file(&held);
            restored
        }
    }
}

/// Keeps what the generator makes as a sound, through the backend.
pub(crate) async fn make(
    projects: &Path,
    name: &str,
    signal: &str,
    time: Option<&str>,
) -> Result<Added, Failure> {
    let settings = crate::audio::generator_of(signal)?;
    let seconds = time
        .map(|time| {
            daudio_core::circuit::parse_quantity(time, daudio_core::circuit::Unit::Second)
                .filter(|seconds| *seconds > 0.0)
                .ok_or_else(|| format!("`{time}` is not how long: write it like `3s`"))
        })
        .transpose()?;
    let Backend::Running(info) = backend(projects).await? else {
        return Err(NEEDS_BACKEND.into());
    };
    let answer = client::post(
        &info,
        "/api/sounds/make",
        &json!({ "name": name, "signal": settings, "time": seconds }),
    )
    .await
    .map_err(without_status)?;
    Ok(serde_json::from_value(answer)?)
}

/// Copies a sound into a project's `audio/`: the project and the clip's
/// file name.
pub(crate) async fn copy(
    projects: &Path,
    name: &str,
    project: Option<&ProjectPath>,
) -> Result<(ProjectPath, String), Failure> {
    let (store, project, _) = crate::circuit::on_disk(projects, project).await?;
    let file = sounds::copy(&library(projects)?, name, &store.directory(&project))?;
    Ok((project, file))
}

/// Takes a sound out, through the backend.
pub(crate) async fn remove(projects: &Path, name: &str) -> Result<Sound, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let answer = client::post(&info, "/api/sounds/remove", &json!({ "name": name }))
                .await
                .map_err(without_status)?;
            Ok(serde_json::from_value(answer["removed"].clone())?)
        }
        Backend::None(_) => {
            // Say that there is none, if there is none, before asking
            // for a backend to remove it.
            library(projects)?.find(name)?;
            Err(NEEDS_BACKEND.into())
        }
    }
}

pub(crate) async fn rename(projects: &Path, name: &str, to: &str) -> Result<Sound, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let answer = client::post(
                &info,
                "/api/sounds/rename",
                &json!({ "name": name, "to": to }),
            )
            .await
            .map_err(without_status)?;
            Ok(serde_json::from_value(answer["renamed"].clone())?)
        }
        Backend::None(_) => {
            library(projects)?.find(name)?;
            Err(NEEDS_BACKEND.into())
        }
    }
}

pub(crate) fn renamed_text(was: &str, sound: &Sound) -> String {
    format!("{was} is now {} (sounds/{})\n", sound.name, sound.file)
}

pub(crate) fn removed_text(sound: &Sound) -> String {
    format!(
        "removed {}; its record and its file are in the trash (.trash/sounds)\n",
        sound.name
    )
}

pub(crate) fn restored_text(sound: &Sound) -> String {
    format!(
        "{}: its file is back (sounds/{}), and is the one its record was made from\n",
        sound.name, sound.file
    )
}

pub async fn run(
    command: Option<SoundsCommand>,
    projects: std::io::Result<PathBuf>,
    as_json: bool,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    match command.unwrap_or(SoundsCommand::List {
        text: Vec::new(),
        instrument: None,
    }) {
        SoundsCommand::List { text, instrument } => {
            let library = library(&projects)?;
            let text = text.join(" ");
            if as_json {
                let found = library.search(&text, instrument.as_deref());
                println!("{:#}", json!({ "sounds": found, "unread": library.unread }));
            } else {
                print!("{}", listed(&library, &text, instrument.as_deref()));
            }
        }
        SoundsCommand::Show { name } => {
            let library = library(&projects)?;
            let sound = library.find(&name)?;
            if as_json {
                println!("{:#}", json!(sound));
            } else {
                print!("{}", sound.text());
                if !library.present(sound) {
                    println!("  its file is not here: `daudio sounds get {name}` puts it back");
                }
            }
        }
        SoundsCommand::Add { file, about, from } => {
            let added = add(&projects, &of(&about, file, from.as_deref())?).await?;
            if as_json {
                println!("{:#}", json!(added));
            } else {
                print!("{}", added.text());
            }
        }
        SoundsCommand::Fetch { address, about } => {
            let added = fetch(&projects, &address, &of(&about, PathBuf::new(), None)?).await?;
            if as_json {
                println!("{:#}", json!(added));
            } else {
                print!("{}", added.text());
            }
        }
        SoundsCommand::Get { name, file } => {
            let sound = get(&projects, &name, file.as_deref()).await?;
            print!("{}", restored_text(&sound));
        }
        SoundsCommand::Make { name, signal, time } => {
            let added = make(&projects, &name, &signal, time.as_deref()).await?;
            if as_json {
                println!("{:#}", json!(added));
            } else {
                print!("{}", added.text());
            }
        }
        SoundsCommand::Copy { name, project } => {
            let (project, file) = copy(&projects, &name, project.as_ref()).await?;
            println!("{project}: audio/{file}");
        }
        SoundsCommand::Remove { name } => {
            let sound = remove(&projects, &name).await?;
            print!("{}", removed_text(&sound));
        }
        SoundsCommand::Rename { name, to } => {
            let sound = rename(&projects, &name, &to).await?;
            print!("{}", renamed_text(&name, &sound));
        }
    }
    Ok(ExitCode::SUCCESS)
}
