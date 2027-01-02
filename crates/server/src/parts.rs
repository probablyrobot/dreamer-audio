//! The parts catalogue of a projects repository: what can be bought, what
//! it withstands and which model simulates it.
//!
//! The records are rows of `bench.sqlite`, which the backend alone
//! writes. A new database is given the seed that comes with the app
//! (`daudio_core::parts::seed`); after that the parts are the user's. A
//! part taken out goes to the trash as a file.

use std::fmt;
use std::fs;

use daudio_core::parts::{Change, Part, Query, key, seed};

use crate::db::Database;
use crate::models::trash_file;
use crate::projects::Repository;

/// Why the catalogue was not changed, or not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartError {
    /// What was asked cannot be done, for each of these reasons.
    Refused(Vec<String>),
    Io(String),
}

impl PartError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for PartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(problems) => write!(f, "{}", problems.join("; ")),
            Self::Io(problem) => write!(f, "{problem}"),
        }
    }
}

impl std::error::Error for PartError {}

fn refused(problem: impl Into<String>) -> PartError {
    PartError::Refused(vec![problem.into()])
}

fn io(error: &dyn fmt::Display) -> PartError {
    PartError::Io(format!("the parts cannot be read or written: {error}"))
}

/// Every part of the catalogue, by id.
pub fn all(database: &Database) -> Result<Vec<Part>, PartError> {
    // A database from before there were parts holds, once the backend
    // has opened it, the seed: so that is what it is read as until then.
    Ok(database
        .parts()
        .map_err(|error| io(&error))?
        .unwrap_or_else(seed))
}

/// The same for a database nobody has open to write: it is only read, and
/// one that is not there yet gives the seed it will be made with.
pub fn all_of(repository: &Repository) -> Result<Vec<Part>, PartError> {
    let file = repository.database();
    if !file.exists() {
        return Ok(seed());
    }
    let database = Database::open_read_only(&file).map_err(|error| io(&error))?;
    all(&database)
}

/// The part of this id, whatever its case, or what to say when there is
/// none: with the parts whose id or number holds what was asked for.
pub fn find<'a>(parts: &'a [Part], id: &str) -> Result<&'a Part, PartError> {
    if let Some(part) = parts.iter().find(|part| key(&part.id) == key(id)) {
        return Ok(part);
    }
    let asked = id.to_lowercase();
    let near: Vec<&str> = parts
        .iter()
        .filter(|part| {
            !asked.is_empty()
                && (part.id.to_lowercase().contains(&asked)
                    || part.number.to_lowercase().contains(&asked)
                    || asked.contains(&part.id.to_lowercase()))
        })
        .map(|part| part.id.as_str())
        .take(5)
        .collect();
    let shown = id.replace(|c: char| c.is_control(), " ");
    Err(refused(if near.is_empty() {
        format!("there is no part with the id {shown}; see `daudio parts search`")
    } else {
        format!(
            "there is no part with the id {shown}; there is {}",
            near.join(", ")
        )
    }))
}

/// The parts a search finds, by id.
pub fn search(parts: &[Part], query: &Query) -> Result<Vec<Part>, PartError> {
    let problems = query.problems();
    if !problems.is_empty() {
        return Err(PartError::Refused(problems));
    }
    Ok(parts
        .iter()
        .filter(|part| query.finds(part))
        .cloned()
        .collect())
}

/// What stands against keeping this record among these parts, beyond
/// what the record says of itself: a model there is none of, an
/// alternate that is no part. Its alternates are given back under the
/// ids the catalogue keeps them by.
fn fitted(database: &Database, parts: &[Part], mut part: Part) -> Result<Part, PartError> {
    let mut problems = part.problems();
    if !part.model.is_empty() && daudio_core::models::name_problem(&part.model).is_none() {
        let (library, _) = crate::models::library(database).map_err(PartError::Io)?;
        match library.get(&part.model) {
            Some(model) => part.model.clone_from(&model.name),
            None => problems.push(format!(
                "there is no model named {}; see `daudio models list --for {}`, or import the \
                 part's own first",
                part.model, part.kind
            )),
        }
    }
    for other in &mut part.alternates {
        if key(other) == key(&part.id) {
            continue;
        }
        match parts.iter().find(|have| key(&have.id) == key(other)) {
            Some(have) => other.clone_from(&have.id),
            None if daudio_core::parts::id_problem(other).is_none() => problems.push(format!(
                "{other} is given as an alternate, and there is no part with that id: add it \
                 first"
            )),
            None => {}
        }
    }
    if !problems.is_empty() {
        return Err(PartError::Refused(problems));
    }
    part.alternates.sort_by_key(|id| key(id));
    Ok(part)
}

/// Adds a part, on this day. It is refused if its record cannot be kept,
/// if a part has its id already, or if its model or an alternate is not
/// there. Where it came from is `added by hand` unless it says.
pub fn add(database: &mut Database, mut part: Part, today: &str) -> Result<Part, PartError> {
    let parts = all(database)?;
    if let Some(have) = parts.iter().find(|have| key(&have.id) == key(&part.id)) {
        return Err(refused(format!(
            "there is a part with the id {} already; change it with `daudio parts edit`",
            have.id
        )));
    }
    for text in [
        &mut part.manufacturer,
        &mut part.number,
        &mut part.notes,
        &mut part.source,
        &mut part.datasheet,
        &mut part.model,
    ] {
        *text = text.trim().to_owned();
    }
    for value in part.params.values_mut() {
        *value = value.trim().to_owned();
    }
    if part.source.is_empty() {
        "added by hand".clone_into(&mut part.source);
    }
    today.clone_into(&mut part.added);
    let part = fitted(database, &parts, part)?;
    database.put_part(&part).map_err(|error| io(&error))?;
    Ok(part)
}

/// Gives the catalogue what the seed of this build has and it has not:
/// the records it lacks and, for a record it has, the parameters it
/// lacks. Nothing that is there is changed. Only when somebody asks:
/// never when a database is opened.
pub fn take_seed(database: &mut Database) -> Result<Vec<daudio_core::parts::Gain>, PartError> {
    let gain = daudio_core::parts::seed_gain(&all(database)?);
    // The whole records first, so that one that names another as its
    // alternate finds it there.
    for one in &gain {
        if let Some(part) = &one.record {
            let mut alone = part.clone();
            alone.alternates.clear();
            database.put_part(&alone).map_err(|error| io(&error))?;
        }
    }
    for one in &gain {
        match &one.record {
            Some(part) => {
                let parts = all(database)?;
                let mut part = part.clone();
                part.alternates
                    .retain(|other| parts.iter().any(|have| key(&have.id) == key(other)));
                database.put_part(&part).map_err(|error| io(&error))?;
            }
            None => {
                let parts = all(database)?;
                let mut part = find(&parts, &one.id)?.clone();
                part.params.extend(one.params.clone());
                part.from.extend(one.from.clone());
                database.put_part(&part).map_err(|error| io(&error))?;
            }
        }
    }
    Ok(gain)
}

/// Gives one part of the catalogue the seed's value for each named
/// thing its record says otherwise (a parameter, or its maker, model,
/// datasheet or notes), or for all of them with no name, and says what
/// was changed. Only what is asked for, and only for the one part.
pub fn take_seed_of(
    database: &mut Database,
    id: &str,
    names: &[String],
) -> Result<(Part, Vec<daudio_core::parts::Differing>), PartError> {
    let parts = all(database)?;
    let had = find(&parts, id)?;
    let (part, taken) = daudio_core::parts::seed_taken(had, names).map_err(PartError::Refused)?;
    let part = fitted(database, &parts, part)?;
    database.put_part(&part).map_err(|error| io(&error))?;
    Ok((part, taken))
}

/// Changes a part, and says whether anything was different.
pub fn edit(database: &mut Database, id: &str, change: &Change) -> Result<(Part, bool), PartError> {
    let parts = all(database)?;
    let had = find(&parts, id)?;
    let mut problems = Vec::new();
    for name in &change.unset {
        if !had.params.contains_key(name) && !change.set.contains_key(name) {
            problems.push(format!("{} has no {name} to take away", had.id));
        }
    }
    for other in &change.no_alternates {
        if !had.alternates.iter().any(|have| key(have) == key(other)) {
            problems.push(format!("{other} is not an alternate of {}", had.id));
        }
    }
    if !problems.is_empty() {
        return Err(PartError::Refused(problems));
    }
    let mut now = had.changed(change);
    for text in [
        &mut now.manufacturer,
        &mut now.number,
        &mut now.notes,
        &mut now.source,
        &mut now.datasheet,
        &mut now.model,
    ] {
        *text = text.trim().to_owned();
    }
    let now = fitted(database, &parts, now)?;
    let changed = &now != had;
    if changed {
        database.put_part(&now).map_err(|error| io(&error))?;
    }
    Ok((now, changed))
}

/// Takes a part out. Its record goes to the trash first, as a file that
/// `daudio parts add --from` would take.
pub fn remove(
    database: &mut Database,
    repository: &Repository,
    id: &str,
) -> Result<Part, PartError> {
    let parts = all(database)?;
    let part = find(&parts, id)?.clone();
    let file = trash_file(
        &repository.trash_dir().join("parts"),
        &part.id,
        "part",
        "json",
    )
    .map_err(|problem| PartError::Io(format!("the part cannot be kept: {problem}")))?;
    let mut text = serde_json::to_string_pretty(&part).map_err(|error| io(&error))?;
    text.push('\n');
    fs::write(&file, text).map_err(|error| io(&error))?;
    database.remove_part(&part.id).map_err(|error| io(&error))?;
    Ok(part)
}
