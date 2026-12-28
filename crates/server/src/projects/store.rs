//! Projects on disk: the tree, and every way to change it.
//!
//! A project is a directory with a `circuit.json`; every other directory
//! below `projects/` is a folder. Nothing here is ever unlinked: deleting
//! moves to `.trash/` in the repository.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use daudio_core::circuit::Circuit;
use daudio_core::{NameError, Node, NodeKind, ProjectOp, ProjectOpResult, ProjectPath};

use super::Repository;
use crate::db::SearchSource;

/// The file that makes a directory a project.
pub const CIRCUIT_FILE: &str = "circuit.json";

/// What a new project starts from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Start {
    /// A circuit with nothing in it.
    #[default]
    Empty,
    /// One of the built-in templates, by name.
    Template(String),
    /// A copy of another project.
    Project(ProjectPath),
}

/// A circuit a new project can start from.
struct Template {
    name: &'static str,
    /// What it is, in a line.
    about: &'static str,
    /// The text of its circuit file; none for the empty one, which is
    /// made with the project's name.
    circuit: &'static str,
}

/// The built-in templates. The circuits are the reference circuits of
/// `fixtures/circuits/`: written for this repository, each in the style
/// of a kind of circuit and a copy of nobody's drawing, so they are free
/// to give out and to change.
const TEMPLATES: [Template; 5] = [
    Template {
        name: "empty",
        about: "a circuit with nothing in it but a ground",
        circuit: "",
    },
    Template {
        name: "booster",
        about: "one transistor, a volume control and a bright switch: the smallest thing to \
                start a pedal from",
        circuit: include_str!("../../../../fixtures/circuits/booster.json"),
    },
    Template {
        name: "overdrive",
        about: "an op-amp overdrive pedal on 9 V: buffer, clipping amplifier with diodes in \
                its feedback, tone, volume, buffer",
        circuit: include_str!("../../../../fixtures/circuits/overdrive.json"),
    },
    Template {
        name: "tube-amp",
        about: "a 50 W tube guitar amplifier: three twin triodes, a tone stack, a push-pull \
                pair of power pentodes and an output transformer",
        circuit: include_str!("../../../../fixtures/circuits/tube-amp.json"),
    },
    Template {
        name: "power-amp",
        about: "a fully complementary hi-fi power amplifier on +/-80 V, with 55 transistors",
        circuit: include_str!("../../../../fixtures/circuits/power-amp.json"),
    },
];

const NO_ANALYSES: &str = "{\n  \"format\": 1,\n  \"analyses\": []\n}\n";

/// The names of the built-in templates.
pub fn templates() -> Vec<&'static str> {
    TEMPLATES.iter().map(|template| template.name).collect()
}

/// The built-in templates, each with what it is.
pub fn templates_about() -> Vec<(&'static str, &'static str)> {
    TEMPLATES
        .iter()
        .map(|template| (template.name, template.about))
        .collect()
}

#[derive(Debug)]
pub enum ProjectError {
    Name(NameError),
    /// Nothing is at this path.
    NotFound(ProjectPath),
    /// Something is, but it is a folder where a project was meant.
    NotAProject(ProjectPath),
    /// A project where a folder was meant: projects do not nest.
    NotAFolder(ProjectPath),
    /// The name is taken in that folder.
    Exists(ProjectPath),
    /// A folder cannot be moved into itself.
    IntoItself(ProjectPath),
    /// The projects directory itself cannot be renamed, moved or deleted.
    Root,
    NoTemplate(String),
    /// A new project starts from a template or from a project, not both.
    TwoStarts,
    /// A symbolic link in a project: its place from the repository's
    /// root. Nothing in a projects repository is one.
    Linked(PathBuf),
    Io(io::Error),
}

impl ProjectError {
    /// A short, stable name for the kind of error.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Name(_) => "bad_name",
            Self::NotFound(_) => "not_found",
            Self::NotAProject(_) => "not_a_project",
            Self::NotAFolder(_) => "not_a_folder",
            Self::Exists(_) => "exists",
            Self::IntoItself(_) => "into_itself",
            Self::Root => "root",
            Self::NoTemplate(_) => "no_template",
            Self::TwoStarts => "two_starts",
            Self::Linked(_) => "linked",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(error) => write!(f, "{error}"),
            Self::NotFound(path) => write!(f, "there is nothing at `{path}`"),
            Self::NotAProject(path) => write!(f, "`{path}` is a folder, not a project"),
            Self::NotAFolder(path) => {
                write!(f, "`{path}` is a project, and projects do not hold others")
            }
            Self::Exists(path) => write!(f, "`{path}` already exists"),
            Self::IntoItself(path) => write!(f, "`{path}` cannot be moved into itself"),
            Self::Root => write!(f, "the projects directory itself cannot be changed"),
            Self::NoTemplate(name) => write!(
                f,
                "there is no template named `{name}`; there are: {}",
                templates().join(", ")
            ),
            Self::TwoStarts => write!(
                f,
                "a new project starts from a template or from another project, not both"
            ),
            Self::Linked(link) => write!(
                f,
                "`{}` is a symbolic link, and nothing in a projects repository is one: what \
                 it points at is not read, copied or committed. Put the file itself there, \
                 or take the link away.",
                link.display()
            ),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ProjectError {}

impl From<io::Error> for ProjectError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<NameError> for ProjectError {
    fn from(error: NameError) -> Self {
        Self::Name(error)
    }
}

/// What an operation did to what was there before, for whoever holds a
/// path to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Something new; nothing that existed changed.
    Added,
    /// What was at the first path, and everything below it, is at the second.
    Relocated(ProjectPath, ProjectPath),
    /// What was at this path, and everything below it, is gone.
    Removed(ProjectPath),
}

/// The projects of one repository.
#[derive(Debug, Clone)]
pub struct Store {
    repository: Repository,
}

/// Whether this is a directory itself, and not a link to one. Nothing in
/// a projects repository is followed out of it.
fn real_dir(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|found| found.is_dir())
}

/// Whether this is a file itself, and not a link to one.
fn real_file(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|found| found.is_file())
}

/// The symbolic links in a directory and below it, in order.
fn links_in(directory: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(directory)?.collect::<io::Result<_>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            found.push(entry.path());
        } else if kind.is_dir() {
            links_in(&entry.path(), found)?;
        }
    }
    Ok(())
}

/// Every symbolic link under the `projects/` of the repository at `root`,
/// that directory itself among them, as paths from `root`.
pub fn links_under(root: &Path) -> io::Result<Vec<PathBuf>> {
    let directory = root.join("projects");
    if directory.is_symlink() {
        return Ok(vec![PathBuf::from("projects")]);
    }
    let mut found = Vec::new();
    if directory.is_dir() {
        links_in(&directory, &mut found)?;
    }
    Ok(found
        .into_iter()
        .map(|link| link.strip_prefix(root).map(Path::to_owned).unwrap_or(link))
        .collect())
}

impl Store {
    pub fn new(repository: Repository) -> Self {
        Self { repository }
    }

    pub fn repository(&self) -> &Repository {
        &self.repository
    }

    /// The directory of a project or folder.
    pub fn directory(&self, path: &ProjectPath) -> PathBuf {
        let mut directory = self.repository.projects_dir();
        directory.extend(path.steps());
        directory
    }

    /// What is at `path`, if anything. The root is a folder.
    pub fn kind(&self, path: &ProjectPath) -> Option<NodeKind> {
        // A step that is a project hides whatever is inside it.
        // And one that is a link is nothing: what is behind it is not
        // in the repository.
        let mut step = ProjectPath::root();
        for name in path.steps() {
            let directory = self.directory(&step);
            if !real_dir(&directory) || real_file(&directory.join(CIRCUIT_FILE)) {
                return None;
            }
            step = step.child(name).ok()?;
        }
        let directory = self.directory(path);
        if !real_dir(&directory) {
            None
        } else if real_file(&directory.join(CIRCUIT_FILE)) {
            Some(NodeKind::Project)
        } else {
            Some(NodeKind::Folder)
        }
    }

    /// Everything, as a tree: folders first, then projects, each by name.
    pub fn tree(&self) -> io::Result<Vec<Node>> {
        if !real_dir(&self.repository.projects_dir()) {
            return Ok(Vec::new());
        }
        self.children(&ProjectPath::root())
    }

    fn children(&self, folder: &ProjectPath) -> io::Result<Vec<Node>> {
        let mut nodes = Vec::new();
        for entry in fs::read_dir(self.directory(folder))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            // Names that could not have been made here are not shown: a
            // hidden directory, or one whose name is not valid.
            let Ok(path) = folder.child(&name) else {
                continue;
            };
            // A link to a directory is not one of the repository's.
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let project = real_file(&entry.path().join(CIRCUIT_FILE));
            nodes.push(Node {
                name,
                children: if project {
                    Vec::new()
                } else {
                    self.children(&path)?
                },
                kind: if project {
                    NodeKind::Project
                } else {
                    NodeKind::Folder
                },
                path,
            });
        }
        nodes.sort_by(|a, b| {
            let key = |node: &Node| (node.kind == NodeKind::Project, node.name.to_lowercase());
            key(a).cmp(&key(b)).then_with(|| a.name.cmp(&b.name))
        });
        Ok(nodes)
    }

    /// Does one operation, and says what it did.
    pub fn apply(&self, op: &ProjectOp) -> Result<(ProjectOpResult, Effect), ProjectError> {
        let at = |path: ProjectPath| ProjectOpResult {
            path: Some(path),
            trash: None,
        };
        Ok(match op {
            ProjectOp::Create {
                name,
                folder,
                template,
                from,
            } => {
                let start = match (template, from) {
                    (Some(_), Some(_)) => return Err(ProjectError::TwoStarts),
                    (Some(template), None) => Start::Template(template.clone()),
                    (None, Some(from)) => Start::Project(from.clone()),
                    (None, None) => Start::Empty,
                };
                (at(self.create(folder, name, &start)?), Effect::Added)
            }
            ProjectOp::CreateFolder { path } => {
                self.create_folder(path)?;
                (at(path.clone()), Effect::Added)
            }
            ProjectOp::Rename { path, name } => {
                let place = self.rename(path, name)?;
                (at(place.clone()), Effect::Relocated(path.clone(), place))
            }
            ProjectOp::Move { path, folder } => {
                let place = self.move_to(path, folder)?;
                (at(place.clone()), Effect::Relocated(path.clone(), place))
            }
            ProjectOp::Duplicate { path, folder, name } => {
                let place = self.duplicate(path, folder.as_ref(), name.as_deref())?;
                (at(place), Effect::Added)
            }
            ProjectOp::Delete { path } => {
                let trash = self.delete(path)?;
                let result = ProjectOpResult {
                    path: None,
                    trash: Some(trash.to_string_lossy().into_owned()),
                };
                (result, Effect::Removed(path.clone()))
            }
        })
    }

    /// Checks that `folder` can take a new entry called `name`, and returns
    /// where that entry would be.
    fn free_place(&self, folder: &ProjectPath, name: &str) -> Result<ProjectPath, ProjectError> {
        match self.kind(folder) {
            Some(NodeKind::Folder) => {}
            Some(NodeKind::Project) => return Err(ProjectError::NotAFolder(folder.clone())),
            None => {
                // Inside a project, or not there at all.
                let mut above = folder.clone();
                while let Some(parent) = above.parent() {
                    if real_file(&self.directory(&parent).join(CIRCUIT_FILE)) {
                        return Err(ProjectError::NotAFolder(parent));
                    }
                    above = parent;
                }
                return Err(ProjectError::NotFound(folder.clone()));
            }
        }
        let place = folder.child(name)?;
        // Anything in the way counts, whatever it is: names are unique in
        // their folder, and on a file system that ignores case, in any case.
        if self.directory(&place).symlink_metadata().is_ok() {
            return Err(ProjectError::Exists(place));
        }
        Ok(place)
    }

    /// Makes the projects directory where there is none. One that is a
    /// link is not written through.
    fn projects_dir(&self) -> Result<(), ProjectError> {
        let directory = self.repository.projects_dir();
        if directory.is_symlink() {
            return Err(ProjectError::Linked(PathBuf::from("projects")));
        }
        if !directory.is_dir() {
            fs::create_dir_all(directory)?;
        }
        Ok(())
    }

    /// The first symbolic link in a project, as a path from the
    /// repository's root.
    pub fn link_in(&self, path: &ProjectPath) -> io::Result<Option<PathBuf>> {
        let mut found = Vec::new();
        links_in(&self.directory(path), &mut found)?;
        Ok(found.into_iter().next().map(|link| {
            link.strip_prefix(self.repository.root())
                .map(Path::to_owned)
                .unwrap_or(link)
        }))
    }

    /// Every symbolic link under `projects/`, as paths from the
    /// repository's root. A commit or a sync would publish what such a
    /// link says, and a copy what it points at.
    pub fn links(&self) -> io::Result<Vec<PathBuf>> {
        links_under(self.repository.root())
    }

    /// Copies a project to a place that is free. It is made beside its
    /// place under a name the tree does not show and moved there whole,
    /// so a copy that fails leaves no half of a project: what was made
    /// goes to the trash, since nothing here is unlinked.
    fn copy(&self, source: &ProjectPath, place: &ProjectPath) -> Result<(), ProjectError> {
        let to = self.directory(place);
        let name = place.name().ok_or(ProjectError::Root)?;
        let parent = to.parent().ok_or(ProjectError::Root)?;
        let mut making = parent.join(format!(".copying {name}"));
        let mut number = 2;
        while making.symlink_metadata().is_ok() {
            making = parent.join(format!(".copying {name} {number}"));
            number += 1;
        }
        let copied = copy_directory(&self.directory(source), &making)
            .and_then(|()| fs::rename(&making, &to));
        if let Err(error) = copied {
            if making.symlink_metadata().is_ok() {
                let trash = self.repository.trash_dir();
                fs::create_dir_all(&trash)?;
                fs::rename(
                    &making,
                    self.free_in_trash(&format!("{name} (a copy that failed)")),
                )?;
            }
            return Err(error.into());
        }
        Ok(())
    }

    /// A place in the trash for something of this name, stamped with now.
    fn free_in_trash(&self, name: &str) -> PathBuf {
        let trash = self.repository.trash_dir();
        let stamp = timestamp(SystemTime::now());
        let mut place = trash.join(format!("{stamp} {name}"));
        let mut number = 2;
        while place.symlink_metadata().is_ok() {
            place = trash.join(format!("{stamp} {name} {number}"));
            number += 1;
        }
        place
    }

    /// Makes a folder, and any folders above it that are missing.
    pub fn create_folder(&self, path: &ProjectPath) -> Result<(), ProjectError> {
        let (Some(parent), Some(name)) = (path.parent(), path.name()) else {
            return Err(ProjectError::Root);
        };
        if self.kind(&parent).is_none() && !parent.is_root() {
            self.create_folder(&parent)?;
        }
        self.projects_dir()?;
        let place = self.free_place(&parent, name)?;
        fs::create_dir(self.directory(&place))?;
        Ok(())
    }

    /// Makes a project called `name` in `folder`.
    pub fn create(
        &self,
        folder: &ProjectPath,
        name: &str,
        start: &Start,
    ) -> Result<ProjectPath, ProjectError> {
        if !folder.is_root() && self.kind(folder).is_none() {
            self.create_folder(folder)?;
        }
        self.projects_dir()?;
        let place = self.free_place(folder, name)?;
        match start {
            Start::Project(source) => {
                self.must_be_project(source)?;
                self.copy(source, &place)?;
            }
            Start::Empty => self.write_template("empty", &place, name)?,
            Start::Template(template) => self.write_template(template, &place, name)?,
        }
        Ok(place)
    }

    fn write_template(
        &self,
        template: &str,
        place: &ProjectPath,
        name: &str,
    ) -> Result<(), ProjectError> {
        let template = TEMPLATES
            .iter()
            .find(|known| known.name == template)
            .ok_or_else(|| ProjectError::NoTemplate(template.to_owned()))?;
        let directory = self.directory(place);
        fs::create_dir(&directory)?;
        let (circuit, notes) = if template.circuit.is_empty() {
            (Circuit::empty(name).to_json(), format!("# {name}\n"))
        } else {
            (
                template.circuit.to_owned(),
                format!(
                    "# {name}\n\nStarted from the template `{}` that comes with dreamer-audio: \
                     {}. It was written for dreamer-audio in the style of a kind of circuit, \
                     and is a copy of nobody's drawing: it is yours to change.\n",
                    template.name, template.about
                ),
            )
        };
        fs::write(directory.join(CIRCUIT_FILE), circuit)?;
        fs::write(directory.join("notes.md"), notes)?;
        fs::write(directory.join("analysis.json"), NO_ANALYSES)?;
        Ok(())
    }

    fn must_exist(&self, path: &ProjectPath) -> Result<NodeKind, ProjectError> {
        if path.is_root() {
            return Err(ProjectError::Root);
        }
        self.kind(path)
            .ok_or_else(|| ProjectError::NotFound(path.clone()))
    }

    /// Errors unless `path` is a project.
    /// What the search index is built from: every project's notes and the
    /// words of its parts.
    pub fn search_sources(&self) -> io::Result<Vec<SearchSource>> {
        let tree = self.tree()?;
        Ok(tree
            .iter()
            .flat_map(Node::projects)
            .map(|path| {
                let directory = self.directory(path);
                // A file itself, never what a link points at: the index
                // is in the versioned database.
                let read = |name: &str| {
                    let file = directory.join(name);
                    real_file(&file)
                        .then(|| fs::read_to_string(file).ok())
                        .flatten()
                };
                let notes = read("notes.md").unwrap_or_default();
                let parts = read(CIRCUIT_FILE)
                    .map(|text| part_words(&text))
                    .unwrap_or_default();
                SearchSource {
                    path: path.clone(),
                    notes,
                    parts,
                }
            })
            .collect())
    }

    pub fn must_be_project(&self, path: &ProjectPath) -> Result<(), ProjectError> {
        match self.kind(path) {
            Some(NodeKind::Project) => match self.link_in(path)? {
                Some(link) => Err(ProjectError::Linked(link)),
                None => Ok(()),
            },
            Some(NodeKind::Folder) => Err(ProjectError::NotAProject(path.clone())),
            None => Err(ProjectError::NotFound(path.clone())),
        }
    }

    /// Gives a project or folder another name, in the folder it is in.
    pub fn rename(&self, path: &ProjectPath, name: &str) -> Result<ProjectPath, ProjectError> {
        self.must_exist(path)?;
        let folder = path.parent().ok_or(ProjectError::Root)?;
        self.relocate(path, &folder, name)
    }

    /// Moves a project or folder into another folder, keeping its name.
    pub fn move_to(
        &self,
        path: &ProjectPath,
        folder: &ProjectPath,
    ) -> Result<ProjectPath, ProjectError> {
        self.must_exist(path)?;
        if folder.starts_with(path) {
            return Err(ProjectError::IntoItself(path.clone()));
        }
        let name = path.name().ok_or(ProjectError::Root)?.to_owned();
        self.relocate(path, folder, &name)
    }

    fn relocate(
        &self,
        path: &ProjectPath,
        folder: &ProjectPath,
        name: &str,
    ) -> Result<ProjectPath, ProjectError> {
        let from = self.directory(path);
        let unchanged = path.parent().as_ref() == Some(folder);
        // A change of case only is a rename of the same entry on a file
        // system that ignores case, so the name is not "taken" by itself.
        let same_entry = unchanged
            && path
                .name()
                .is_some_and(|old| old != name && old.to_lowercase() == name.to_lowercase());
        let place = if same_entry {
            let place = folder.child(name)?;
            // Where case tells names apart, the other spelling may be
            // another entry, and a rename onto an empty folder would
            // replace it. The folder's own list says: it has the new
            // name only if something else is called that.
            let taken = fs::read_dir(self.directory(folder))?
                .filter_map(Result::ok)
                .any(|entry| entry.file_name().to_str() == Some(name));
            if taken {
                return Err(ProjectError::Exists(place));
            }
            place
        } else {
            self.free_place(folder, name)?
        };
        fs::rename(from, self.directory(&place))?;
        Ok(place)
    }

    /// Copies a project, into `folder` (default: beside it) as `name`
    /// (default: its name with "copy", numbered if that is taken).
    pub fn duplicate(
        &self,
        path: &ProjectPath,
        folder: Option<&ProjectPath>,
        name: Option<&str>,
    ) -> Result<ProjectPath, ProjectError> {
        self.must_be_project(path)?;
        let beside = path.parent().ok_or(ProjectError::Root)?;
        let folder = folder.unwrap_or(&beside);
        let place = match name {
            Some(name) => self.free_place(folder, name)?,
            None => {
                let base = path.name().ok_or(ProjectError::Root)?;
                let mut number = 1;
                loop {
                    let candidate = match number {
                        1 => format!("{base} copy"),
                        n => format!("{base} copy {n}"),
                    };
                    match self.free_place(folder, &candidate) {
                        Ok(place) => break place,
                        Err(ProjectError::Exists(_)) => number += 1,
                        Err(error) => return Err(error),
                    }
                }
            }
        };
        self.copy(path, &place)?;
        Ok(place)
    }

    /// Moves a project or folder to `.trash/` in the repository and returns
    /// where it went. Nothing is unlinked.
    pub fn delete(&self, path: &ProjectPath) -> Result<PathBuf, ProjectError> {
        self.must_exist(path)?;
        let name = path.name().ok_or(ProjectError::Root)?;
        fs::create_dir_all(self.repository.trash_dir())?;
        let place = self.free_in_trash(name);
        fs::rename(self.directory(path), &place)?;
        Ok(place)
    }
}

/// Copies a directory and everything in it. `to` must not exist. A
/// symbolic link is not followed: a copy with one in it fails.
fn copy_directory(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(io::Error::other(format!(
                "{} is a symbolic link, which is not copied",
                entry.path().display()
            )));
        } else if kind.is_dir() {
            copy_directory(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// `20261225-104512`, in UTC.
fn timestamp(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days since 1970-01-01 to a date, after Howard Hinnant's
    // `civil_from_days`.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// The words of a circuit's components: each one's reference, value,
/// model and part. A circuit that cannot be read has none.
fn part_words(circuit: &str) -> String {
    let Ok(circuit) = Circuit::from_json(circuit) else {
        return String::new();
    };
    let words: Vec<&str> = circuit
        .components
        .iter()
        .flat_map(|component| {
            [
                Some(component.reference.as_str()),
                component.value.as_deref(),
                component.model.as_deref(),
                component.part.as_deref(),
            ]
        })
        .flatten()
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamps_are_dates() {
        let at = |seconds| timestamp(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(at(0), "19700101-000000");
        assert_eq!(at(951_782_400), "20000229-000000");
        assert_eq!(at(1_798_195_512), "20261225-104512");
    }
}
