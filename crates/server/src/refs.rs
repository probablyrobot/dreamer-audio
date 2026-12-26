//! References: where a part's ratings, a model or a circuit came from.
//!
//! Nothing here fetches anything. Whoever read a page records its
//! address, what it is and what was taken from it, and may give the file
//! that was fetched: its hash is kept, and the file itself if it is not
//! too large.
//!
//! A reference about a part is a row of `bench.sqlite`, which the backend
//! alone writes; what was fetched is in the row if it is a little text,
//! and in `refs/` at the root of the projects repository otherwise. A
//! project's own references are `refs.json` in its folder, with what was
//! fetched in `refs/` beside it, so that they go where the project goes.
//! Only this module writes either.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use daudio_core::circuit::Circuit;
use daudio_core::parts::{Change, Part, key};
use daudio_core::reference::{DIRECTORY, FILE, Kept, Reference, References, What, id_of, is_day};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::circuits::write_whole;
use crate::db::Database;
use crate::models::trash_file;
use crate::parts;
use crate::projects::Repository;

/// The most text that is kept in the database, in bytes.
pub const TEXT_LIMIT: u64 = 64 * 1024;
/// The largest file that is kept at all, in bytes. Of a larger one only
/// the address and the hash are.
pub const FILE_LIMIT: u64 = 16 * 1024 * 1024;

/// Why a reference was not recorded, or not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefError {
    Refused(Vec<String>),
    Io(String),
}

impl RefError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for RefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(problems) => write!(f, "{}", problems.join("; ")),
            Self::Io(problem) => write!(f, "{problem}"),
        }
    }
}

impl std::error::Error for RefError {}

impl From<parts::PartError> for RefError {
    fn from(error: parts::PartError) -> Self {
        match error {
            parts::PartError::Refused(problems) => Self::Refused(problems),
            parts::PartError::Io(problem) => Self::Io(problem),
        }
    }
}

fn refused(problem: impl Into<String>) -> RefError {
    RefError::Refused(vec![problem.into()])
}

fn io(what: &Path, error: &dyn fmt::Display) -> RefError {
    RefError::Io(format!("{}: {error}", what.display()))
}

/// A reference to record.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    /// Where it was fetched from.
    pub address: String,
    #[serde(default)]
    pub what: What,
    /// What the page or the file calls itself.
    pub title: String,
    /// What was taken from it.
    #[serde(default)]
    pub taken: String,
    /// The part it is about; without one it is a project's.
    #[serde(default)]
    pub part: Option<String>,
    /// The day it was fetched, if not today.
    #[serde(default)]
    pub fetched: Option<String>,
    /// The file that was fetched, on this computer, by its whole path.
    #[serde(default)]
    pub file: Option<PathBuf>,
}

/// What recording a reference did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub reference: Reference,
    /// Whether one with the same address was there before.
    pub replaced: bool,
    /// What else is worth saying.
    pub notes: Vec<String>,
}

impl Added {
    pub fn text(&self) -> String {
        let mut text = format!(
            "{} {}",
            if self.replaced {
                "recorded again:"
            } else {
                "recorded"
            },
            self.reference.text()
        );
        for note in &self.notes {
            text.push_str(&format!("note: {note}\n"));
        }
        text
    }
}

/// What was fetched, as far as it is read.
struct Fetched {
    hash: String,
    size: u64,
    /// All of it, unless it is above [`FILE_LIMIT`].
    bytes: Option<Vec<u8>>,
    /// What its name ends in, if that is plain: `pdf`, `lib`.
    extension: String,
}

fn fetched(file: &Path) -> Result<Fetched, RefError> {
    if !file.is_absolute() {
        return Err(refused(format!(
            "{} is not a whole path: give the file that was fetched from the root down",
            file.display()
        )));
    }
    let about = fs::metadata(file).map_err(|error| io(file, &error))?;
    if !about.is_file() {
        return Err(refused(format!("{} is not a file", file.display())));
    }
    let mut from = fs::File::open(file).map_err(|error| io(file, &error))?;
    let mut hash = Sha256::new();
    let mut bytes = (about.len() <= FILE_LIMIT).then(Vec::new);
    let mut size = 0_u64;
    let mut piece = vec![0_u8; 64 * 1024];
    loop {
        let read = from.read(&mut piece).map_err(|error| io(file, &error))?;
        if read == 0 {
            break;
        }
        size += read as u64;
        hash.update(&piece[..read]);
        // It may have grown since it was measured.
        if size > FILE_LIMIT {
            bytes = None;
        }
        if let Some(bytes) = &mut bytes {
            bytes.extend_from_slice(&piece[..read]);
        }
    }
    if size == 0 {
        return Err(refused(format!(
            "{} is empty: nothing was fetched into it",
            file.display()
        )));
    }
    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|extension| {
            (1..=12).contains(&extension.len())
                && extension
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .unwrap_or_else(|| "bin".to_owned());
    Ok(Fetched {
        hash: hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        size,
        bytes,
        extension,
    })
}

/// The bytes as text, if they are text a database row can hold.
fn as_text(bytes: &[u8]) -> Option<&str> {
    if bytes.len() as u64 > TEXT_LIMIT {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    text.chars()
        .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .then_some(text)
}

/// Megabytes, to one place.
fn megabytes(size: u64) -> String {
    #[expect(clippy::cast_precision_loss, reason = "a size, to say roughly")]
    let megabytes = size as f64 / (1024.0 * 1024.0);
    format!("{megabytes:.1} MB")
}

/// The record of a new reference, before what was fetched is looked at.
fn record(new: &New, today: &str) -> Result<Reference, RefError> {
    let address = new.address.trim();
    let fetched = new.fetched.as_deref().unwrap_or(today).trim();
    if !is_day(fetched) {
        return Err(refused(format!(
            "the day it was fetched is written as 2027-01-31, and `{fetched}` is not one"
        )));
    }
    if fetched > today {
        return Err(refused(format!(
            "{fetched} is not yet: a reference is fetched before it is recorded"
        )));
    }
    Ok(Reference {
        id: id_of(address),
        what: new.what,
        address: address.to_owned(),
        title: new.title.trim().to_owned(),
        fetched: fetched.to_owned(),
        taken: new.taken.trim().to_owned(),
        ..Reference::default()
    })
}

/// Writes a file in one step, making its directory.
fn write_bytes(file: &Path, bytes: &[u8]) -> Result<(), RefError> {
    let directory = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(directory).map_err(|error| io(directory, &error))?;
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let beside = file.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let written = (|| {
        let mut new = fs::File::create(&beside)?;
        new.write_all(bytes)?;
        new.sync_all()?;
        fs::rename(&beside, file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&beside);
    }
    written.map_err(|error| io(file, &error))
}

/// Moves a file of `refs/` to the trash, if it is there.
fn to_trash(repository: &Repository, file: &Path) -> Result<(), RefError> {
    if !file.exists() {
        return Ok(());
    }
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, "bin"));
    let kept = trash_file(
        &repository.trash_dir().join(DIRECTORY),
        stem,
        "reference",
        extension,
    )
    .map_err(RefError::Io)?;
    fs::rename(file, &kept).map_err(|error| io(file, &error))
}

/// Says that what is at an address is not what it was.
fn differs(old: Option<&Reference>, new: &Reference, notes: &mut Vec<String>) {
    if let Some(old) = old
        && !old.hash.is_empty()
        && !new.hash.is_empty()
        && old.hash != new.hash
    {
        notes.push(format!(
            "what is at the address is not what was fetched on {}: its hash differs. What was \
             taken from it then may no longer be what it says",
            old.fetched
        ));
    }
}

/// The references about parts, and a line for each row that is not one:
/// a database may be someone else's writing, and a row's file name is
/// joined to a path.
pub fn library(database: &Database) -> Result<(Vec<Reference>, Vec<String>), RefError> {
    let rows = database
        .references()
        .map_err(|error| RefError::Io(format!("the references cannot be read: {error}")))?;
    let mut sound = Vec::new();
    let mut notes = Vec::new();
    for row in rows {
        let mut problems = row.problems();
        if row.part.is_empty() {
            problems.push("it is about no part".to_owned());
        }
        if problems.is_empty() {
            sound.push(row);
        } else {
            notes.push(format!(
                "a reference in the database is left out: {}",
                problems.join("; ")
            ));
        }
    }
    Ok((sound, notes))
}

/// The same for a database nobody has open to write.
pub fn library_of(repository: &Repository) -> Result<(Vec<Reference>, Vec<String>), RefError> {
    let file = repository.database();
    if !file.exists() {
        return Ok((Vec::new(), Vec::new()));
    }
    let database = Database::open_read_only(&file)
        .map_err(|error| RefError::Io(format!("the database cannot be read: {error}")))?;
    library(&database)
}

/// A project's own references, from its folder. No file is none.
pub fn of_project(directory: &Path) -> Result<References, RefError> {
    let file = directory.join(FILE);
    match fs::read_to_string(&file) {
        Ok(text) => References::from_json(&text)
            .map_err(|problem| RefError::Io(format!("{}: {problem}", file.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(References::default()),
        Err(error) => Err(io(&file, &error)),
    }
}

/// Records a reference about a part. The part must be in the catalogue.
/// If it is a datasheet and the part has no datasheet's address, the
/// part is given this one.
pub fn add_to_library(
    database: &mut Database,
    repository: &Repository,
    new: &New,
    today: &str,
) -> Result<Added, RefError> {
    let Some(part) = new.part.as_deref() else {
        return Err(refused("say which part the reference is about"));
    };
    let all = parts::all(database)?;
    let part = parts::find(&all, part)?.clone();
    let mut reference = record(new, today)?;
    if daudio_core::reference::is_local(&reference.address) {
        return Err(refused(
            "a part's reference is an address on the web, for every project: a file with no \
             address is one project's",
        ));
    }
    reference.part.clone_from(&part.id);
    let mut notes = Vec::new();
    let mut text = String::new();
    let mut file = None;
    if let Some(given) = &new.file {
        let fetched = fetched(given)?;
        reference.hash.clone_from(&fetched.hash);
        reference.size = fetched.size;
        match &fetched.bytes {
            Some(bytes) => {
                if let Some(read) = as_text(bytes) {
                    reference.kept = Kept::Database;
                    read.clone_into(&mut text);
                } else {
                    reference.kept = Kept::File;
                    reference.file = format!("{}.{}", reference.id, fetched.extension);
                    file = Some(bytes.clone());
                }
            }
            None => notes.push(format!(
                "it is {}, above the {} that are kept: only its address and hash are",
                megabytes(fetched.size),
                megabytes(FILE_LIMIT)
            )),
        }
    }
    let problems = reference.problems();
    if !problems.is_empty() {
        return Err(RefError::Refused(problems));
    }
    let (had, _) = library(database)?;
    let old = had
        .iter()
        .find(|old| old.id == reference.id && key(&old.part) == key(&part.id));
    differs(old, &reference, &mut notes);

    let directory = repository.root().join(DIRECTORY);
    if let Some(bytes) = &file {
        write_bytes(&directory.join(&reference.file), bytes)?;
    }
    database
        .put_reference(&reference, &text)
        .map_err(|error| RefError::Io(format!("the reference cannot be written: {error}")))?;
    // A file the old record kept and nothing keeps now.
    if let Some(old) = old
        && old.kept == Kept::File
        && old.file != reference.file
        && !had.iter().any(|other| {
            other.file == old.file && !(other.id == old.id && key(&other.part) == key(&old.part))
        })
    {
        to_trash(repository, &directory.join(&old.file))?;
    }
    if reference.what == What::Datasheet && part.datasheet.is_empty() {
        let change = Change {
            datasheet: Some(reference.address.clone()),
            ..Change::default()
        };
        parts::edit(database, &part.id, &change)?;
        notes.push(format!("{}'s datasheet is now this address", part.id));
    }
    Ok(Added {
        replaced: old.is_some(),
        reference,
        notes,
    })
}

/// Records a reference of a project's own, in its folder.
pub fn add_to_project(directory: &Path, new: &New, today: &str) -> Result<Added, RefError> {
    if new.part.is_some() {
        return Err(refused(
            "a reference about a part is the catalogue's, for every project, and not one \
             project's",
        ));
    }
    let mut reference = record(new, today)?;
    let mut notes = Vec::new();
    let mut file = None;
    if let Some(given) = &new.file {
        let fetched = fetched(given)?;
        reference.hash.clone_from(&fetched.hash);
        reference.size = fetched.size;
        match fetched.bytes {
            Some(bytes) => {
                reference.kept = Kept::File;
                reference.file = format!("{}.{}", reference.id, fetched.extension);
                file = Some(bytes);
            }
            None => notes.push(format!(
                "it is {}, above the {} that are kept: only its address and hash are",
                megabytes(fetched.size),
                megabytes(FILE_LIMIT)
            )),
        }
    }
    let problems = reference.problems();
    if !problems.is_empty() {
        return Err(RefError::Refused(problems));
    }
    let mut all = of_project(directory)?;
    let kept = directory.join(DIRECTORY);
    if let Some(bytes) = &file {
        write_bytes(&kept.join(&reference.file), bytes)?;
    }
    let old = all.put(reference.clone());
    differs(old.as_ref(), &reference, &mut notes);
    let list = directory.join(FILE);
    write_whole(&list, &all.to_json()).map_err(|error| io(&list, &error))?;
    // A file the old record kept and this one does not: it is the
    // project's, and is removed as everything of a project is, by hand
    // or with the project. Here it is only said.
    if let Some(old) = &old
        && old.kept == Kept::File
        && old.file != reference.file
    {
        notes.push(format!(
            "{DIRECTORY}/{} was kept for it before and is no longer its file",
            old.file
        ));
    }
    Ok(Added {
        replaced: old.is_some(),
        reference,
        notes,
    })
}

/// Takes a reference about a part out. Its record goes to the trash, and
/// so does its file if no other reference keeps it. `part` says which
/// when the address is recorded for several.
pub fn remove_from_library(
    database: &mut Database,
    repository: &Repository,
    id: &str,
    part: Option<&str>,
) -> Result<Reference, RefError> {
    let (had, _) = library(database)?;
    let of: Vec<&Reference> = had
        .iter()
        .filter(|reference| reference.id == id)
        .filter(|reference| part.is_none_or(|part| key(part) == key(&reference.part)))
        .collect();
    let reference = match of.as_slice() {
        [] => return Err(refused(format!("there is no reference {id}"))),
        [one] => (*one).clone(),
        several => {
            let parts: Vec<&str> = several.iter().map(|one| one.part.as_str()).collect();
            return Err(refused(format!(
                "{id} is recorded for {}: say which part's to remove",
                parts.join(" and ")
            )));
        }
    };
    let text = database
        .reference_text(&reference.id, &reference.part)
        .map_err(|error| RefError::Io(error.to_string()))?;
    keep_record(repository, &reference, text.as_deref())?;
    database
        .remove_reference(&reference.id, &reference.part)
        .map_err(|error| RefError::Io(error.to_string()))?;
    let shared = had.iter().any(|other| {
        other.file == reference.file
            && !(other.id == reference.id && key(&other.part) == key(&reference.part))
    });
    if reference.kept == Kept::File && !shared {
        to_trash(
            repository,
            &repository.root().join(DIRECTORY).join(&reference.file),
        )?;
    }
    Ok(reference)
}

/// Takes a reference of a project's own out, to the trash with its file.
pub fn remove_from_project(
    repository: &Repository,
    directory: &Path,
    id: &str,
) -> Result<Reference, RefError> {
    let mut all = of_project(directory)?;
    let Some(reference) = all.take(id) else {
        return Err(refused(format!(
            "there is no reference {id} in the project"
        )));
    };
    keep_record(repository, &reference, None)?;
    let list = directory.join(FILE);
    write_whole(&list, &all.to_json()).map_err(|error| io(&list, &error))?;
    if reference.kept == Kept::File {
        to_trash(repository, &directory.join(DIRECTORY).join(&reference.file))?;
    }
    Ok(reference)
}

/// Writes a removed reference's record to the trash, with its text.
fn keep_record(
    repository: &Repository,
    reference: &Reference,
    text: Option<&str>,
) -> Result<(), RefError> {
    let trash = repository.trash_dir().join(DIRECTORY);
    let file = trash_file(&trash, &reference.id, "reference", "json").map_err(RefError::Io)?;
    let mut record =
        serde_json::to_value(reference).map_err(|error| RefError::Io(error.to_string()))?;
    if let (Some(text), Some(fields)) = (text, record.as_object_mut()) {
        fields.insert("text".to_owned(), text.into());
    }
    let mut written =
        serde_json::to_string_pretty(&record).map_err(|error| RefError::Io(error.to_string()))?;
    written.push('\n');
    fs::write(&file, written).map_err(|error| io(&file, &error))
}

/// Where a reference's file is, if it keeps one that is there.
pub fn file_of(root: &Path, reference: &Reference) -> Option<PathBuf> {
    (reference.kept == Kept::File && reference.problems().is_empty())
        .then(|| root.join(DIRECTORY).join(&reference.file))
        .filter(|file| file.is_file())
}

/// What a component's part gives to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfComponent {
    /// The part as the circuit names it.
    pub part: String,
    /// Whether the catalogue has it.
    pub known: bool,
    /// The address of its datasheet: the part's own, or its first
    /// datasheet among the references. Empty if there is none.
    pub datasheet: String,
    pub references: Vec<Reference>,
}

/// What there is to read about a project: its own references, and those
/// of the parts its circuit uses, by component.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Linked {
    pub project: Vec<Reference>,
    pub components: BTreeMap<String, OfComponent>,
}

impl Linked {
    /// The references of the parts, each once, by part and id.
    pub fn of_parts(&self) -> Vec<&Reference> {
        let mut all: Vec<&Reference> = self
            .components
            .values()
            .flat_map(|component| &component.references)
            .collect();
        all.sort_by_key(|reference| (key(&reference.part), reference.id.clone()));
        all.dedup();
        all
    }
}

/// Finds what there is to read about a circuit.
pub fn linked(
    catalogue: &[Part],
    library: &[Reference],
    project: &References,
    circuit: &Circuit,
) -> Linked {
    let mut components = BTreeMap::new();
    for component in &circuit.components {
        let Some(named) = component
            .part
            .as_deref()
            .filter(|part| !part.trim().is_empty())
        else {
            continue;
        };
        let part = catalogue
            .iter()
            .find(|part| key(&part.id) == key(named.trim()));
        let references: Vec<Reference> = library
            .iter()
            .filter(|reference| part.is_some_and(|part| key(&part.id) == key(&reference.part)))
            .cloned()
            .collect();
        let datasheet = part
            .map(|part| part.datasheet.clone())
            .filter(|address| !address.is_empty())
            .or_else(|| {
                references
                    .iter()
                    .find(|reference| reference.what == What::Datasheet)
                    .map(|reference| reference.address.clone())
            })
            .unwrap_or_default();
        components.insert(
            component.reference.clone(),
            OfComponent {
                part: named.to_owned(),
                known: part.is_some(),
                datasheet,
                references,
            },
        );
    }
    Linked {
        project: project.references.clone(),
        components,
    }
}
