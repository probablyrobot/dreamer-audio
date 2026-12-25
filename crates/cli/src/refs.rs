//! `daudio ref`: recording where a part's ratings, a model or a circuit
//! came from, and finding it again. Nothing here fetches anything.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand, ValueEnum};
use daudio_core::ProjectPath;
use daudio_core::reference::{Kept, Reference, What};
use daudio_server::client;
use daudio_server::parts;
use daudio_server::projects::Repository;
use daudio_server::refs::{self, Added, New};
use serde_json::json;

use crate::circuit;
use crate::projects::{Backend, backend, without_status};

type Failure = Box<dyn std::error::Error>;

/// What a reference is and how one is recorded, for the command's help
/// and the tools'.
pub(crate) const ABOUT: &str = "A reference is an address on the web with what it is \
    (datasheet, model, schematic, article), its title, the day it was fetched, a hash of what \
    was fetched and what was taken from it. The workbench fetches nothing: fetch the page or \
    the file with your own tools, then record it, giving the file so that its hash is kept. A \
    little text is kept in the database, a larger file (a PDF) in `refs/`, and of one above 16 \
    MB only the address and the hash. With `part` the reference is the part's, in the \
    catalogue, for every project that uses the part, and a datasheet's address becomes the \
    part's datasheet if it has none; that needs the backend. Without `part` it is the \
    project's own, kept in its folder: the schematic or the article a circuit was drawn from. \
    The same address recorded again takes the place of the first, and says so if what was \
    fetched has changed.";

#[derive(Clone, Copy, ValueEnum)]
pub enum WhatName {
    Datasheet,
    Model,
    Schematic,
    Article,
}

impl From<WhatName> for What {
    fn from(name: WhatName) -> Self {
        match name {
            WhatName::Datasheet => Self::Datasheet,
            WhatName::Model => Self::Model,
            WhatName::Schematic => Self::Schematic,
            WhatName::Article => Self::Article,
        }
    }
}

/// Whose a reference is.
#[derive(Args)]
pub struct Whose {
    /// The part it is about: it is then the catalogue's.
    #[arg(long, global = true, value_name = "ID")]
    part: Option<String>,
    /// The project whose own it is [default: the selected one]
    #[arg(long, global = true, value_name = "PATH", conflicts_with = "part")]
    project: Option<ProjectPath>,
    /// Print the answer as JSON.
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
pub enum RefCommand {
    /// Record a reference: for a part with `--part` (needs the backend),
    /// or else for the project.
    #[command(after_help = ABOUT)]
    Add {
        /// Where it was fetched from: https://...
        address: String,
        /// What it is.
        #[arg(long, value_enum)]
        what: WhatName,
        /// What the page or the file calls itself.
        #[arg(long)]
        title: String,
        /// What was taken from it: "ratings and pinout".
        #[arg(long)]
        taken: Option<String>,
        /// The file that was fetched, to hash and to keep.
        #[arg(long, value_name = "FILE")]
        file: Option<PathBuf>,
        /// The day it was fetched, if not today: 2027-01-31
        #[arg(long, value_name = "DAY")]
        fetched: Option<String>,
    },
    /// List the references: a part's with `--part`, or else the
    /// project's own and those of the parts its circuit uses.
    List,
    /// Print everything known of a reference, with its text if that is
    /// kept in the database, or where its file is.
    Show { id: String },
    /// Take a reference out. Its record, and its file if nothing else
    /// keeps it, go to the projects repository's trash.
    Remove { id: String },
}

fn repository(projects: &Path) -> Result<Repository, Failure> {
    Repository::open(projects)?.ok_or_else(|| {
        format!(
            "{0} is not a projects repository; make one with `daudio projects init {0}`",
            projects.display()
        )
        .into()
    })
}

const NEEDS_BACKEND: &str = "the backend is not running, and it is the one that writes the \
    catalogue and its references; start it with `daudio up` or `daudio serve`";

/// Records a reference: a part's through the backend, a project's own
/// here. Answers with the project it is of, if it is one's.
pub(crate) async fn add(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    new: &New,
) -> Result<(Option<ProjectPath>, Added), Failure> {
    if new.part.is_some() {
        return match backend(projects).await? {
            Backend::Running(info) => {
                let answer = client::post(&info, "/api/refs/add", &serde_json::to_value(new)?)
                    .await
                    .map_err(without_status)?;
                Ok((None, serde_json::from_value(answer)?))
            }
            Backend::None(_) => Err(NEEDS_BACKEND.into()),
        };
    }
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let added = refs::add_to_project(&store.directory(&project), new, &today)?;
    Ok((Some(project), added))
}

/// What a list holds.
pub(crate) struct Listed {
    /// The project, when the list is one's.
    pub project: Option<ProjectPath>,
    pub own: Vec<Reference>,
    /// The parts' references, and for a project the components that use
    /// each part.
    pub of_parts: Vec<(Reference, Vec<String>)>,
    pub notes: Vec<String>,
}

impl Listed {
    pub(crate) fn text(&self) -> String {
        let mut text = String::new();
        for reference in &self.own {
            writeln!(text, "{}", reference.line()).ok();
        }
        for (reference, components) in &self.of_parts {
            if components.is_empty() {
                writeln!(text, "{}", reference.line()).ok();
            } else {
                writeln!(text, "{} ({})", reference.line(), components.join(", ")).ok();
            }
        }
        if text.is_empty() {
            text.push_str(match &self.project {
                Some(_) => {
                    "no reference is recorded for the project or for the parts its circuit uses\n"
                }
                None => "no reference is recorded for the part\n",
            });
        }
        for note in &self.notes {
            writeln!(text, "note: {note}").ok();
        }
        text
    }

    fn json(&self) -> serde_json::Value {
        json!({
            "project": self.project,
            "references": self.own,
            "of_parts": self.of_parts.iter().map(|(reference, components)| {
                json!({ "reference": reference, "components": components })
            }).collect::<Vec<_>>(),
            "notes": self.notes,
        })
    }
}

/// A part's references, or a project's own with those of its parts.
pub(crate) async fn listed(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    part: Option<&str>,
) -> Result<Listed, Failure> {
    let repository = repository(projects)?;
    let (library, notes) = refs::library_of(&repository)?;
    let catalogue = parts::all_of(&repository)?;
    if let Some(part) = part {
        let part = parts::find(&catalogue, part)?;
        return Ok(Listed {
            project: None,
            own: Vec::new(),
            of_parts: library
                .into_iter()
                .filter(|reference| reference.part.eq_ignore_ascii_case(&part.id))
                .map(|reference| (reference, Vec::new()))
                .collect(),
            notes,
        });
    }
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let own = refs::of_project(&store.directory(&project))?;
    let linked = refs::linked(&catalogue, &library, &own, &circuit);
    let of_parts = linked
        .of_parts()
        .into_iter()
        .map(|reference| {
            let components: Vec<String> = linked
                .components
                .iter()
                .filter(|(_, of)| of.references.contains(reference))
                .map(|(component, _)| component.clone())
                .collect();
            (reference.clone(), components)
        })
        .collect();
    Ok(Listed {
        project: Some(project),
        own: linked.project.clone(),
        of_parts,
        notes,
    })
}

/// A reference, with its text or where its file is.
pub(crate) struct Shown {
    pub project: Option<ProjectPath>,
    pub reference: Reference,
    pub text: Option<String>,
    pub file: Option<PathBuf>,
}

impl Shown {
    pub(crate) fn text(&self) -> String {
        let mut text = self.reference.text();
        if let Some(file) = &self.file {
            writeln!(text, "  file: {}", file.display()).ok();
        } else if self.reference.kept == Kept::File {
            text.push_str("  file: it is not there any more\n");
        }
        if let Some(kept) = &self.text {
            text.push('\n');
            text.push_str(kept);
            if !kept.ends_with('\n') {
                text.push('\n');
            }
        }
        text
    }
}

/// Finds a reference by its id: a part's if `part` is given, else the
/// project's own, else any part's.
pub(crate) async fn shown(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    part: Option<&str>,
    id: &str,
) -> Result<Shown, Failure> {
    let repository = repository(projects)?;
    if part.is_none()
        && let Ok((store, project, _)) = circuit::on_disk(projects, chosen).await
    {
        let directory = store.directory(&project);
        if let Some(reference) = refs::of_project(&directory)?.get(id) {
            return Ok(Shown {
                file: refs::file_of(&directory, reference),
                project: Some(project),
                reference: reference.clone(),
                text: None,
            });
        }
    }
    let (library, _) = refs::library_of(&repository)?;
    let found: Vec<&Reference> = library
        .iter()
        .filter(|reference| reference.id == id)
        .filter(|reference| part.is_none_or(|part| reference.part.eq_ignore_ascii_case(part)))
        .collect();
    let Some(reference) = found.first() else {
        return Err(format!("there is no reference {id}; see `daudio ref list`").into());
    };
    let text = if reference.kept == Kept::Database {
        let database = daudio_server::db::Database::open_read_only(&repository.database())?;
        database.reference_text(&reference.id, &reference.part)?
    } else {
        None
    };
    Ok(Shown {
        project: None,
        file: refs::file_of(repository.root(), reference),
        reference: (*reference).clone(),
        text,
    })
}

/// Takes a reference out: a part's through the backend, a project's own
/// here. With no part said, the project's own is looked for first.
pub(crate) async fn remove(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    part: Option<&str>,
    id: &str,
) -> Result<(Option<ProjectPath>, Reference), Failure> {
    if part.is_none()
        && let Ok((store, project, _)) = circuit::on_disk(projects, chosen).await
    {
        let directory = store.directory(&project);
        if refs::of_project(&directory)?.get(id).is_some() {
            let removed = refs::remove_from_project(store.repository(), &directory, id)?;
            return Ok((Some(project), removed));
        }
    }
    match backend(projects).await? {
        Backend::Running(info) => {
            let answer = client::post(
                &info,
                "/api/refs/remove",
                &json!({ "id": id, "part": part }),
            )
            .await
            .map_err(without_status)?;
            Ok((None, serde_json::from_value(answer["removed"].clone())?))
        }
        Backend::None(_) => {
            // Say that there is none, if there is none, before asking
            // for a backend to remove it.
            let (library, _) = refs::library_of(&repository(projects)?)?;
            if library.iter().any(|reference| reference.id == id) {
                Err(NEEDS_BACKEND.into())
            } else {
                Err(format!("there is no reference {id}; see `daudio ref list`").into())
            }
        }
    }
}

/// What `remove` says.
pub(crate) fn removed_text(reference: &Reference) -> String {
    format!(
        "removed the reference to {}; its record is in the trash (.trash/refs)\n",
        reference.address
    )
}

/// Begins an answer with the project it is about, if it is about one.
pub(crate) fn headed(project: Option<&ProjectPath>, text: &str) -> String {
    match project {
        Some(project) => format!("{project}: {text}"),
        None => text.to_owned(),
    }
}

pub async fn run(
    command: RefCommand,
    whose: Whose,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    let (chosen, part) = (whose.project.as_ref(), whose.part.as_deref());
    match command {
        RefCommand::Add {
            address,
            what,
            title,
            taken,
            file,
            fetched,
        } => {
            let new = New {
                address,
                what: what.into(),
                title,
                taken: taken.unwrap_or_default(),
                part: whose.part.clone(),
                fetched,
                // The backend reads it, and is somewhere else.
                file: file.map(std::path::absolute).transpose()?,
            };
            let (project, added) = add(&projects, chosen, &new).await?;
            if whose.json {
                println!("{:#}", json!({ "project": project, "added": added }));
            } else {
                print!("{}", headed(project.as_ref(), &added.text()));
            }
        }
        RefCommand::List => {
            let listed = listed(&projects, chosen, part).await?;
            if whose.json {
                println!("{:#}", listed.json());
            } else {
                print!("{}", listed.text());
            }
        }
        RefCommand::Show { id } => {
            let shown = shown(&projects, chosen, part, &id).await?;
            if whose.json {
                println!(
                    "{:#}",
                    json!({ "project": shown.project, "reference": shown.reference,
                            "text": shown.text, "file": shown.file })
                );
            } else {
                print!("{}", shown.text());
            }
        }
        RefCommand::Remove { id } => {
            let (project, removed) = remove(&projects, chosen, part, &id).await?;
            if whose.json {
                println!("{:#}", json!({ "project": project, "removed": removed }));
            } else {
                print!("{}", headed(project.as_ref(), &removed_text(&removed)));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
