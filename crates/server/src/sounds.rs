//! The sound library: the sounds every project can play through its
//! circuit.
//!
//! A sound's audio is a file of `sounds/` in the projects repository and
//! its record a row of `bench.sqlite`; the starter set that comes with
//! the app has neither, and is made when it is wanted
//! (`crate::starter`). Only this module writes into `sounds/`, and a
//! record's file is named by the sound and nothing else.
//!
//! A sound is kept only under a licence that allows keeping it, and its
//! record says where it came from and holds a hash of its file. So the
//! files can be left out of git: a sound whose file is absent keeps its
//! record, and its file is taken again only if it is the same bytes.

use std::fmt;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use daudio_core::circuit::Termination;
use daudio_core::generator::Generated;
use daudio_core::sound::{DIRECTORY, Sound, licence, name_problem};
use daudio_dsp::level::level;
use daudio_dsp::wav::{self, Format, Wav};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::db::Database;
use crate::models::trash_file;
use crate::projects::Repository;
use crate::starter::{STARTER, starter};

/// The largest file a sound is kept from: 512 MB.
pub const FILE_LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Debug)]
pub enum SoundError {
    /// It cannot be done, and why.
    Refused(String),
    /// There is no such sound.
    NotFound(String),
    /// Its file is not there.
    Missing(String),
    Io(String),
}

impl SoundError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::NotFound(_) => "not_found",
            Self::Missing(_) => "missing",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for SoundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(text) | Self::NotFound(text) | Self::Missing(text) | Self::Io(text) => {
                f.write_str(text)
            }
        }
    }
}

impl std::error::Error for SoundError {}

fn refused(text: impl Into<String>) -> SoundError {
    SoundError::Refused(text.into())
}

fn io(what: &Path, error: &std::io::Error) -> SoundError {
    SoundError::Io(format!("{}: {error}", what.display()))
}

fn db(error: impl fmt::Display) -> SoundError {
    SoundError::Io(format!("bench.sqlite: {error}"))
}

/// The sounds there are: the library's own, then the starter set.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub sounds: Vec<Sound>,
    /// Rows that are not records of a sound, and why: they are not used.
    pub unread: Vec<String>,
    /// The library's folder.
    directory: PathBuf,
}

impl Library {
    /// A library with only the starter set: for a circuit that is in no
    /// projects repository.
    pub fn starter_only() -> Self {
        Self {
            sounds: STARTER
                .iter()
                .map(crate::starter::Starter::record)
                .collect(),
            unread: Vec::new(),
            directory: PathBuf::new(),
        }
    }

    pub fn find(&self, name: &str) -> Result<&Sound, SoundError> {
        self.sounds
            .iter()
            .find(|sound| sound.name == name)
            .ok_or_else(|| {
                let near: Vec<&str> = self
                    .sounds
                    .iter()
                    .map(|sound| sound.name.as_str())
                    .filter(|other| other.contains(name) || name.contains(other))
                    .take(4)
                    .collect();
                SoundError::NotFound(if near.is_empty() {
                    format!("there is no sound `{name}` in the library; `daudio sounds` lists them")
                } else {
                    format!(
                        "there is no sound `{name}` in the library; there is {}",
                        near.join(", ")
                    )
                })
            })
    }

    /// Where a sound's file is, whether or not it is there. None for a
    /// sound the app makes.
    pub fn file(&self, sound: &Sound) -> Option<PathBuf> {
        (!sound.file.is_empty()).then(|| self.directory.join(&sound.file))
    }

    /// Whether a sound can be played now: the app makes it, or its file
    /// is there.
    pub fn present(&self, sound: &Sound) -> bool {
        self.file(sound).is_none_or(|file| file.is_file())
    }

    /// The sounds that answer a search, in the library's order.
    pub fn search(&self, text: &str, instrument: Option<&str>) -> Vec<&Sound> {
        self.sounds
            .iter()
            .filter(|sound| sound.matches(text, instrument))
            .collect()
    }

    /// A sound's audio: its file read, or the app's sound made.
    pub fn audio(&self, sound: &Sound) -> Result<Wav, SoundError> {
        let Some(file) = self.file(sound) else {
            return starter(&sound.name)
                .map(crate::starter::Starter::sound)
                .ok_or_else(|| SoundError::NotFound(format!("`{}` has no file", sound.name)));
        };
        if !file.is_file() {
            return Err(SoundError::Missing(format!(
                "the file of `{}` is not here ({DIRECTORY}/{}): {}",
                sound.name,
                sound.file,
                if sound.fetched() {
                    format!("`daudio sounds get {}` fetches it again", sound.name)
                } else {
                    format!(
                        "it was added from `{}`; put that file back with `daudio sounds get {} \
                         --file PATH`",
                        sound.from, sound.name
                    )
                }
            )));
        }
        let bytes = fs::read(&file).map_err(|error| io(&file, &error))?;
        decoded(&sound.file, &bytes).map_err(refused)
    }

    /// A line of a list, saying too when a sound's file is absent.
    pub fn line(&self, sound: &Sound) -> String {
        let mut line = sound.line();
        if !self.present(sound) {
            line.push_str("; its file is not here");
        }
        line
    }
}

/// Sound from a file's bytes, by what the name says it is.
fn decoded(name: &str, bytes: &[u8]) -> Result<Wav, String> {
    if name.to_ascii_lowercase().ends_with(".flac") {
        flac(bytes)
    } else {
        wav::read(bytes)
    }
}

/// A FLAC file's bytes as sound.
fn flac(bytes: &[u8]) -> Result<Wav, String> {
    let wrong = |error: claxon::Error| format!("it is not a FLAC file that can be read: {error}");
    let mut reader = claxon::FlacReader::new(bytes).map_err(wrong)?;
    let info = reader.streaminfo();
    let count = info.channels as usize;
    if count == 0 || info.sample_rate == 0 {
        return Err("it holds no sound".to_owned());
    }
    let full = f64::from(1u32 << (info.bits_per_sample - 1));
    let mut channels = vec![Vec::new(); count];
    for (n, sample) in reader.samples().enumerate() {
        channels[n % count].push((f64::from(sample.map_err(wrong)?) / full) as f32);
    }
    let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
    for channel in &mut channels {
        channel.truncate(frames);
    }
    Ok(Wav {
        rate: info.sample_rate,
        channels,
    })
}

/// `wav` or `flac`, by what the bytes start with.
fn kind_of(bytes: &[u8]) -> Result<&'static str, String> {
    match bytes.get(..4) {
        Some(b"RIFF") => Ok("wav"),
        Some(b"fLaC") => Ok("flac"),
        _ => Err("it is neither a WAV nor a FLAC file".to_owned()),
    }
}

/// The records of the database that are sounds, and the starter set
/// after them. A row that is not a record of a sound is named and left
/// out.
pub fn library(database: &Database, repository: &Repository) -> Result<Library, SoundError> {
    let mut sounds = Vec::new();
    let mut unread = Vec::new();
    for sound in database.sounds().map_err(db)? {
        let mut problems = sound.problems();
        if sound.file.is_empty() || starter(&sound.name).is_some() {
            problems.push("it has no file of its own".to_owned());
        }
        if problems.is_empty() {
            sounds.push(sound);
        } else {
            unread.push(format!("{}: {}", sound.name, problems.join("; ")));
        }
    }
    sounds.extend(STARTER.iter().map(crate::starter::Starter::record));
    Ok(Library {
        sounds,
        unread,
        directory: repository.root().join(DIRECTORY),
    })
}

/// The library of a projects repository, read without the backend.
pub fn library_of(repository: &Repository) -> Result<Library, SoundError> {
    let file = repository.database();
    if !file.is_file() {
        return Ok(Library {
            directory: repository.root().join(DIRECTORY),
            ..Library::starter_only()
        });
    }
    let database = Database::open_read_only(&file).map_err(db)?;
    library(&database, repository)
}

/// A sound to add.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    /// The file, on this computer, by its whole path.
    pub file: PathBuf,
    /// What to call it; the file's own name, made a sound's, if not said.
    #[serde(default)]
    pub name: Option<String>,
    pub instrument: String,
    pub capture: String,
    /// What full scale stands for; `1V` if not said.
    #[serde(default)]
    pub full_scale: Option<String>,
    /// The source to model; a pickup for `di` and a line output for
    /// `line` if not said.
    #[serde(default)]
    pub source: Option<Termination>,
    pub licence: String,
    #[serde(default)]
    pub by: String,
    /// The address it was fetched from, when it was.
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub note: String,
}

/// What adding a sound did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Added {
    pub sound: Sound,
    /// What else is worth saying.
    pub notes: Vec<String>,
}

impl Added {
    pub fn text(&self) -> String {
        let mut text = format!("added {}\n", self.sound.line());
        for note in &self.notes {
            text.push_str(&format!("note: {note}\n"));
        }
        text
    }
}

/// A name for a sound from a file's: small letters and digits, the rest
/// as `-`.
pub fn name_from(file: &str) -> String {
    let stem = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let stem = stem.rsplit_once('.').map_or(stem, |(stem, _)| stem);
    let mut name = String::new();
    for c in stem.chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c.to_ascii_lowercase());
        } else if !name.ends_with('-') && !name.is_empty() {
            name.push('-');
        }
    }
    name.trim_end_matches('-').chars().take(64).collect()
}

/// A file's bytes and their hash, if it is not too large to be a sound.
fn read(file: &Path) -> Result<(Vec<u8>, String), SoundError> {
    let about = fs::metadata(file).map_err(|error| io(file, &error))?;
    if !about.is_file() {
        return Err(refused(format!("{} is not a file", file.display())));
    }
    if about.len() > FILE_LIMIT {
        return Err(refused(format!(
            "{} is {} MB, and a sound is kept from at most {} MB",
            file.display(),
            about.len() / (1024 * 1024),
            FILE_LIMIT / (1024 * 1024)
        )));
    }
    let mut bytes = Vec::new();
    fs::File::open(file)
        .and_then(|mut from| from.read_to_end(&mut bytes))
        .map_err(|error| io(file, &error))?;
    let hash = hex(&Sha256::digest(&bytes));
    Ok((bytes, hash))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Writes a file of the library in one step.
fn put(directory: &Path, name: &str, bytes: &[u8]) -> Result<(), SoundError> {
    fs::create_dir_all(directory).map_err(|error| io(directory, &error))?;
    let file = directory.join(name);
    let beside = directory.join(format!(".{name}.part"));
    fs::write(&beside, bytes).map_err(|error| io(&beside, &error))?;
    fs::rename(&beside, &file).map_err(|error| io(&file, &error))
}

/// The record of some sound to keep, checked, with what is worth saying
/// about it.
#[expect(
    clippy::too_many_arguments,
    reason = "a record has that many things in it"
)]
fn record(
    had: &Library,
    name: String,
    new: &New,
    sound: &Wav,
    extension: &str,
    hash: String,
    size: u64,
    today: &str,
) -> Result<Added, SoundError> {
    if let Some(problem) = name_problem(&name) {
        return Err(refused(problem));
    }
    if starter(&name).is_some() {
        return Err(refused(format!(
            "`{name}` is a sound that comes with the app: give this one another name"
        )));
    }
    if let Ok(there) = had.find(&name) {
        return Err(refused(if there.hash == hash {
            format!("`{name}` is in the library already, and is this same file")
        } else {
            format!(
                "there is a sound `{name}` in the library already, and it is another file: \
                 give this one another name, or remove that one first"
            )
        }));
    }
    let found = licence(&new.licence)
        .map_err(|problem| refused(format!("this sound is not kept: {problem}")))?;
    let frames = sound.channels.first().map_or(0, Vec::len);
    if frames < 2 {
        return Err(refused("it holds no sound"));
    }
    let mut notes = Vec::new();
    let source = match (&new.source, new.capture.as_str()) {
        (Some(source), _) => Some(source.clone()),
        (None, "di") => {
            notes.push(
                "the source behind it is a pickup with the usual values (6k, 2.5 H, 500 pF \
                 with its cable): say its own if you know them"
                    .to_owned(),
            );
            Some(Termination {
                kind: "pickup".to_owned(),
                resistance: Some("6k".to_owned()),
                inductance: Some("2.5".to_owned()),
                capacitance: Some("500p".to_owned()),
                ..Termination::default()
            })
        }
        (None, "line") => Some(Termination {
            kind: "line".to_owned(),
            resistance: Some("100".to_owned()),
            inductance: None,
            capacitance: None,
            ..Termination::default()
        }),
        (None, _) => None,
    };
    let record = Sound {
        name: name.clone(),
        instrument: new.instrument.clone(),
        capture: new.capture.clone(),
        full_scale: new.full_scale.clone().unwrap_or_else(|| "1V".to_owned()),
        source,
        seconds: sound.seconds(),
        rate: sound.rate,
        channels: sound.channels.len() as u32,
        from: new.from.clone().unwrap_or_else(|| {
            new.file
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        }),
        licence: found.id.to_owned(),
        by: new.by.trim().to_owned(),
        added: today.to_owned(),
        hash,
        size,
        file: format!("{name}.{extension}"),
        note: new.note.trim().to_owned(),
    };
    let problems = record.problems();
    if !problems.is_empty() {
        return Err(refused(problems.join("\n")));
    }
    if new.full_scale.is_none() {
        notes.push(
            "full scale is taken to stand for 1 V: say `full_scale` if the recording's level \
             is known"
                .to_owned(),
        );
    }
    let samples: Vec<f64> = sound.mono().iter().map(|&s| f64::from(s)).collect();
    if level(&samples).peak() >= 0.999 {
        notes.push(
            "it reaches full scale: it may have been clipped when it was recorded".to_owned(),
        );
    }
    if sound.channels.len() > 1 {
        notes.push(format!(
            "it has {} channels: they are mixed to one when it is played through a circuit",
            sound.channels.len()
        ));
    }
    Ok(Added {
        sound: record,
        notes,
    })
}

/// Adds a sound from a file: its bytes go into `sounds/` as they are,
/// and its record into the database. Refused without a licence that
/// allows keeping it, and before anything is written.
pub fn add(
    database: &mut Database,
    repository: &Repository,
    new: &New,
    today: &str,
) -> Result<Added, SoundError> {
    let had = library(database, repository)?;
    // The licence first: a sound that may not be kept is not even read.
    if let Some(problem) = daudio_core::sound::keeping_problem(&new.licence, &new.by) {
        return Err(refused(format!("this sound is not kept: {problem}")));
    }
    let (bytes, hash) = read(&new.file)?;
    let wrong = |problem: String| refused(format!("{}: {problem}", new.file.display()));
    let extension = kind_of(&bytes).map_err(wrong)?;
    let sound = decoded(&format!("x.{extension}"), &bytes).map_err(wrong)?;
    let name = match &new.name {
        Some(name) => name.clone(),
        None => name_from(&new.file.to_string_lossy()),
    };
    let added = record(
        &had,
        name,
        new,
        &sound,
        extension,
        hash,
        bytes.len() as u64,
        today,
    )?;
    put(&had.directory, &added.sound.file, &bytes)?;
    database.put_sound(&added.sound).map_err(db)?;
    Ok(added)
}

/// Keeps what the signal generator makes as a sound of the library:
/// 32-bit floating point, a full-scale sample standing for the
/// generator's `full_scale`.
pub fn make(
    database: &mut Database,
    repository: &Repository,
    name: &str,
    settings: &Generated,
    seconds: Option<f64>,
    today: &str,
) -> Result<Added, SoundError> {
    let had = library(database, repository)?;
    let scratch = repository.cache_dir().join("sounds");
    let file = crate::audio::make(&scratch, name, settings, seconds, None).map_err(refused)?;
    let made = scratch.join("audio").join(&file);
    let (bytes, hash) = read(&made)?;
    let _ = fs::remove_file(&made);
    let sound = wav::read(&bytes).map_err(refused)?;
    let scale = settings
        .full_scale
        .as_ref()
        .map_or_else(|| "1V".to_owned(), |amount| amount.0.clone());
    let new = New {
        file: PathBuf::from(format!("{name}.wav")),
        instrument: "test".to_owned(),
        capture: "made".to_owned(),
        full_scale: Some(scale),
        licence: "made".to_owned(),
        from: Some(format!("the signal generator: {}", settings.said())),
        ..New::default()
    };
    let added = record(
        &had,
        name.to_owned(),
        &new,
        &sound,
        "wav",
        hash,
        bytes.len() as u64,
        today,
    )?;
    put(&had.directory, &added.sound.file, &bytes)?;
    database.put_sound(&added.sound).map_err(db)?;
    Ok(added)
}

/// Takes a sound out of the library: its record and its file go to the
/// trash.
pub fn remove(
    database: &mut Database,
    repository: &Repository,
    name: &str,
) -> Result<Sound, SoundError> {
    let had = library(database, repository)?;
    let sound = had.find(name)?.clone();
    let Some(file) = had.file(&sound) else {
        return Err(refused(format!(
            "`{name}` comes with the app and is not kept in the library: there is nothing to \
             remove"
        )));
    };
    let trash = repository.trash_dir().join(DIRECTORY);
    let kept = trash_file(&trash, name, "sound", "json").map_err(SoundError::Io)?;
    let mut written = serde_json::to_string_pretty(&sound).map_err(db)?;
    written.push('\n');
    fs::write(&kept, written).map_err(|error| io(&kept, &error))?;
    if file.is_file() {
        let extension = sound
            .file
            .rsplit_once('.')
            .map_or("wav", |(_, extension)| extension);
        let kept = trash_file(&trash, name, "sound", extension).map_err(SoundError::Io)?;
        fs::rename(&file, &kept).map_err(|error| io(&file, &error))?;
    }
    database.remove_sound(name).map_err(db)?;
    Ok(sound)
}

/// Calls a sound of the library something else: its record's name and
/// its file's, which is the name with the file's ending. Nothing else
/// of the record changes. Refused for a sound that comes with the app,
/// for a name that is not one, and for one that is taken.
pub fn rename(
    database: &mut Database,
    repository: &Repository,
    name: &str,
    to: &str,
) -> Result<Sound, SoundError> {
    let had = library(database, repository)?;
    let sound = had.find(name)?.clone();
    let Some(file) = had.file(&sound) else {
        return Err(refused(format!(
            "`{name}` comes with the app and is not kept in the library: it keeps its name"
        )));
    };
    if let Some(problem) = daudio_core::sound::name_problem(to) {
        return Err(refused(problem));
    }
    if to == name {
        return Ok(sound);
    }
    if had.sounds.iter().any(|other| other.name == to) {
        return Err(refused(format!(
            "there is a sound `{to}` already; choose another name"
        )));
    }
    let extension = sound
        .file
        .rsplit_once('.')
        .map_or("wav", |(_, extension)| extension);
    let mut renamed = sound.clone();
    to.clone_into(&mut renamed.name);
    renamed.file = format!("{to}.{extension}");
    let moved = had.directory.join(&renamed.file);
    if moved.exists() {
        return Err(refused(format!(
            "there is a file {DIRECTORY}/{} already that is no sound's; move it away first",
            renamed.file
        )));
    }
    if file.is_file() {
        fs::rename(&file, &moved).map_err(|error| io(&file, &error))?;
    }
    database.remove_sound(name).map_err(db)?;
    database.put_sound(&renamed).map_err(db)?;
    Ok(renamed)
}

/// Puts back the file of a sound whose file is absent, from a file that
/// was fetched or found again. Refused unless it is the same bytes the
/// record was made from. No record changes.
pub fn restore(library: &Library, name: &str, from: &Path) -> Result<Sound, SoundError> {
    let sound = library.find(name)?.clone();
    let Some(file) = library.file(&sound) else {
        return Err(refused(format!(
            "`{name}` comes with the app: it has no file to put back"
        )));
    };
    if file.is_file() {
        return Err(refused(format!("the file of `{name}` is here already")));
    }
    let (bytes, hash) = read(from)?;
    if hash != sound.hash {
        return Err(refused(format!(
            "what was found for `{name}` is not the file its record was made from: its \
             SHA-256 is {hash}, and the record's is {}. Nothing was kept",
            sound.hash
        )));
    }
    put(&library.directory, &sound.file, &bytes)?;
    Ok(sound)
}

/// Copies a sound of the library into a project's `audio/` as a clip,
/// `NAME.wav`: 32-bit floating point, its channels mixed to one. Gives
/// the clip's file name.
pub fn copy(library: &Library, name: &str, project: &Path) -> Result<String, SoundError> {
    let sound = library.find(name)?;
    let audio = library.audio(sound)?;
    let mono = Wav {
        rate: audio.rate,
        channels: vec![audio.mono()],
    };
    crate::audio::put_clip(
        project,
        format!("{name}.wav"),
        &wav::write(&mono, Format::Float32),
    )
    .map_err(refused)
}

/// A sound to look at: the lowest and highest of each of some stretches
/// of it, in volts, and how large it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub name: String,
    pub seconds: f64,
    /// Where each stretch starts, in seconds.
    pub time: Vec<f64>,
    pub low: Vec<f64>,
    pub high: Vec<f64>,
    /// In volts.
    pub peak: f64,
    pub rms: f64,
    /// `peaks at 200 mV, 31.6 mV rms`.
    pub text: String,
}

/// The picture of a sound in at most `columns` stretches.
pub fn picture(library: &Library, name: &str, columns: usize) -> Result<Picture, SoundError> {
    let sound = library.find(name)?;
    let audio = library.audio(sound)?;
    let scale = sound.volts().unwrap_or(1.0);
    let samples: Vec<f64> = audio.mono().iter().map(|&s| f64::from(s) * scale).collect();
    let step = samples.len().div_ceil(columns.max(1)).max(1);
    let rate = f64::from(audio.rate.max(1));
    let mut picture = Picture {
        name: name.to_owned(),
        seconds: audio.seconds(),
        time: Vec::new(),
        low: Vec::new(),
        high: Vec::new(),
        peak: 0.0,
        rms: 0.0,
        text: String::new(),
    };
    for (n, stretch) in samples.chunks(step).enumerate() {
        picture.time.push((n * step) as f64 / rate);
        picture
            .low
            .push(stretch.iter().copied().fold(f64::INFINITY, f64::min));
        picture
            .high
            .push(stretch.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    }
    let found = level(&samples);
    picture.peak = found.peak();
    picture.rms = found.rms;
    picture.text = format!(
        "peaks at {}, {} rms, with full scale at {}",
        daudio_core::results::eng(found.peak(), "V"),
        daudio_core::results::eng(found.rms, "V"),
        sound.full_scale
    );
    Ok(picture)
}
