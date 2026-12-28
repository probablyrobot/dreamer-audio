//! The projects repository's versions: what changed, committing it, and
//! exchanging it with a remote. All of it only when the user asks; the
//! backend never commits or pushes by itself.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fmt;

use daudio_core::ProjectPath;
use serde::Serialize;

use super::{CIRCUIT_FILE, Repository, Store};
use crate::git::{Git, GitError};

/// The one remote the commands use.
pub const REMOTE: &str = "origin";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Added,
    Modified,
    Deleted,
}

/// One changed file, as a path from the repository's root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChange {
    pub path: String,
    pub change: Change,
}

/// The changed files of one project, or, with no project, of everything
/// that is not in one: the database, the README.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Changes {
    pub project: Option<ProjectPath>,
    /// What happened to the project as a whole.
    pub change: Change,
    pub files: Vec<FileChange>,
}

/// How far this repository and its remote are apart, as of the last fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Distance {
    /// Commits here that the remote does not have.
    pub ahead: u32,
    /// Commits on the remote that are not here.
    pub behind: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub branch: String,
    /// The remote's address, when one is set.
    pub remote: Option<String>,
    /// `None` without a remote, or before the branch is on it.
    pub distance: Option<Distance>,
    pub changes: Vec<Changes>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Committed {
    Nothing,
    Commit { id: String, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Synced {
    /// Commits taken from the remote.
    pub pulled: u32,
    /// Commits given to it.
    pub pushed: u32,
}

#[derive(Debug)]
pub enum VersionError {
    NoRemote,
    /// Both sides have commits the other lacks. Nothing was changed.
    Diverged(Distance),
    /// There is nothing at this path, now or in the last commit.
    NoSuchProject(ProjectPath),
    /// The repository is on no branch, so there is none to exchange.
    Detached,
    /// What was given as the remote's address is not one.
    BadRemote(String),
    /// Symbolic links in the repository, from its root.
    /// Nothing was committed or exchanged.
    Linked(Vec<std::path::PathBuf>),
    /// The remote's commits hold symbolic links, at these places. They
    /// were fetched and not taken: nothing here changed.
    Brings(Vec<std::path::PathBuf>),
    Git(GitError),
}

impl fmt::Display for VersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRemote => write!(
                f,
                "no remote is set; set one with `daudio projects remote URL`"
            ),
            Self::Diverged(distance) => write!(
                f,
                "this repository and its remote have diverged: {} commit(s) here are not \
                 there, and {} there are not here. Nothing was changed. Bring them together \
                 with git yourself (`git pull --rebase`, or `git merge`), then sync again. \
                 Nothing is merged or overwritten automatically.",
                distance.ahead, distance.behind
            ),
            Self::NoSuchProject(path) => {
                write!(f, "there is no project or folder at `{path}` to commit")
            }
            Self::Detached => write!(
                f,
                "this repository is on no branch (a detached HEAD), so there is none to \
                 exchange with the remote. Nothing was changed. Go to one with \
                 `git switch main`, or make one of where you are with `git switch -c NAME`, \
                 then sync again."
            ),
            Self::BadRemote(why) => write!(
                f,
                "that is not an address for a remote: {why}. Give a URL or a path, such as \
                 git@example.org:me/projects.git"
            ),
            Self::Brings(links) => {
                let shown: Vec<String> = links
                    .iter()
                    .take(5)
                    .map(|link| format!("`{}`", shown_path(link)))
                    .collect();
                let more = match links.len().saturating_sub(shown.len()) {
                    0 => String::new(),
                    n => format!(" and {n} more"),
                };
                write!(
                    f,
                    "what the remote has holds {}{more} as a symbolic link, and nothing in a \
                     projects repository is one: a link leads out of the repository. Nothing \
                     was taken and nothing here changed. Whoever committed it has to put the \
                     file itself there.",
                    shown.join(", ")
                )
            }
            Self::Linked(links) => {
                let shown: Vec<String> = links
                    .iter()
                    .take(5)
                    .map(|link| format!("`{}`", shown_path(link)))
                    .collect();
                let more = match links.len().saturating_sub(shown.len()) {
                    0 => String::new(),
                    n => format!(" and {n} more"),
                };
                write!(
                    f,
                    "{}{more} {} a symbolic link, and nothing in a projects repository is \
                     one: a commit would publish where it points. Nothing was changed. Put \
                     the file itself there, or take the link away.",
                    shown.join(", "),
                    if links.len() == 1 { "is" } else { "are" }
                )
            }
            Self::Git(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for VersionError {}

impl From<GitError> for VersionError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}

/// The versions of one projects repository.
#[derive(Debug, Clone)]
pub struct Versions {
    repository: Repository,
    git: Git,
}

impl Versions {
    pub fn new(repository: Repository, git: Git) -> Self {
        Self { repository, git }
    }

    /// How git is run on this repository.
    pub fn runner(&self) -> &Git {
        &self.git
    }

    fn git<const N: usize>(&self, arguments: [&str; N]) -> Result<String, GitError> {
        self.git.run(self.repository.root(), &arguments)
    }

    fn branch(&self) -> Result<String, GitError> {
        Ok(self.git(["branch", "--show-current"])?.trim().to_owned())
    }

    pub fn remote(&self) -> Option<String> {
        self.git(["remote", "get-url", REMOTE])
            .ok()
            .map(|url| url.trim().to_owned())
    }

    /// Fails while anything of the repository is a symbolic link.
    fn unlinked(&self) -> Result<(), VersionError> {
        let links = Store::new(self.repository.clone())
            .links()
            .map_err(|error| {
                VersionError::Git(GitError::Failed {
                    what: "status".to_owned(),
                    why: error.to_string(),
                })
            })?;
        if links.is_empty() {
            Ok(())
        } else {
            Err(VersionError::Linked(links))
        }
    }

    /// The symbolic links in a commit's tree, from the repository's root.
    fn links_at(&self, revision: &str) -> Result<Vec<std::path::PathBuf>, VersionError> {
        let listed = self.git(["ls-tree", "-r", "-z", revision])?;
        Ok(listed
            .split('\0')
            .filter_map(|entry| entry.split_once('\t'))
            // Mode 120000 is git's for a symbolic link.
            .filter(|(about, _)| about.starts_with("120000 "))
            .map(|(_, path)| std::path::PathBuf::from(path))
            .collect())
    }

    /// Sets the remote's address, adding the remote if there is none.
    pub fn set_remote(&self, url: &str) -> Result<(), VersionError> {
        // An address is given to git as one: never as an option, and
        // never over a line.
        if url.is_empty() {
            return Err(VersionError::BadRemote("it is empty".to_owned()));
        }
        if url.starts_with('-') {
            return Err(VersionError::BadRemote(
                "it begins with `-`, as an option does".to_owned(),
            ));
        }
        if url.chars().any(char::is_control) {
            return Err(VersionError::BadRemote(
                "it holds a control character".to_owned(),
            ));
        }
        let verb = if self.remote().is_some() {
            "set-url"
        } else {
            "add"
        };
        self.git(["remote", verb, REMOTE, url])?;
        Ok(())
    }

    /// How far `HEAD` and the remote's branch are apart, by what was last
    /// fetched.
    fn distance(&self, branch: &str) -> Option<Distance> {
        let theirs = format!("refs/remotes/{REMOTE}/{branch}");
        let counts = self
            .git([
                "rev-list",
                "--left-right",
                "--count",
                &format!("HEAD...{theirs}"),
            ])
            .ok()?;
        let mut counts = counts.split_whitespace().map(str::parse::<u32>);
        Some(Distance {
            ahead: counts.next()?.ok()?,
            behind: counts.next()?.ok()?,
        })
    }

    pub fn status(&self) -> Result<Status, VersionError> {
        let branch = self.branch()?;
        Ok(Status {
            distance: self.distance(&branch),
            remote: self.remote(),
            changes: self.changes()?,
            branch,
        })
    }

    /// Every changed file, grouped by project.
    fn changes(&self) -> Result<Vec<Changes>, VersionError> {
        let listing = self.git([
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
        ])?;
        let before = self.projects_in_head();
        let now: BTreeSet<ProjectPath> = Store::new(self.repository.clone())
            .tree()
            .map(|tree| {
                tree.iter()
                    .flat_map(|node| node.projects())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        let mut groups: BTreeMap<Option<ProjectPath>, Vec<FileChange>> = BTreeMap::new();
        for entry in listing.split('\0').filter(|entry| entry.len() > 3) {
            let (state, path) = entry.split_at(3);
            let change = match state.trim() {
                "??" | "A" | "AM" => Change::Added,
                code if code.contains('D') => Change::Deleted,
                _ => Change::Modified,
            };
            let project = project_of(path, &now).or_else(|| project_of(path, &before));
            groups.entry(project).or_default().push(FileChange {
                path: path.to_owned(),
                change,
            });
        }
        Ok(groups
            .into_iter()
            .map(|(project, mut files)| {
                files.sort_by(|a, b| a.path.cmp(&b.path));
                (project, files)
            })
            .map(|(project, files)| Changes {
                change: match &project {
                    Some(project) if !before.contains(project) => Change::Added,
                    Some(project) if !now.contains(project) => Change::Deleted,
                    _ => Change::Modified,
                },
                project,
                files,
            })
            .collect())
    }

    /// The projects of the last commit: the directories with a circuit file.
    fn projects_in_head(&self) -> BTreeSet<ProjectPath> {
        let Ok(files) = self.git(["ls-tree", "-r", "-z", "--name-only", "HEAD"]) else {
            return BTreeSet::new();
        };
        files
            .split('\0')
            .filter_map(|file| {
                let inside = file.strip_prefix("projects/")?;
                let directory = inside.strip_suffix(CIRCUIT_FILE)?.strip_suffix('/')?;
                ProjectPath::parse(directory).ok()
            })
            .collect()
    }

    /// Commits the changes of one project or folder together with the
    /// database, or with no path, everything. Without a message, one is
    /// written from what changed.
    pub fn commit(
        &self,
        only: Option<&ProjectPath>,
        message: Option<&str>,
    ) -> Result<Committed, VersionError> {
        self.unlinked()?;
        let all = self.changes()?;
        let chosen: Vec<Changes> = match only {
            None => all,
            Some(path) => {
                let chosen: Vec<Changes> = all
                    .into_iter()
                    .filter(|group| match &group.project {
                        Some(project) => project.starts_with(path),
                        // The database is committed with whatever uses it.
                        None => group.files.iter().any(|file| file.path == "bench.sqlite"),
                    })
                    .map(|mut group| {
                        if group.project.is_none() {
                            group.files.retain(|file| file.path == "bench.sqlite");
                        }
                        group
                    })
                    .collect();
                let known = Store::new(self.repository.clone()).kind(path).is_some()
                    || self
                        .projects_in_head()
                        .iter()
                        .any(|project| project.starts_with(path));
                if !known {
                    return Err(VersionError::NoSuchProject(path.clone()));
                }
                chosen
            }
        };
        let files: Vec<&str> = chosen
            .iter()
            .flat_map(|group| group.files.iter().map(|file| file.path.as_str()))
            .collect();
        if files.is_empty() {
            return Ok(Committed::Nothing);
        }

        let message = match message {
            Some(message) => message.to_owned(),
            None => describe(&chosen),
        };
        let root = self.repository.root();
        // Exactly these files, whatever else is staged or changed.
        let mut add = vec!["add", "--all", "--"];
        add.extend(&files);
        self.git.run(root, &add)?;
        let mut pathspec = vec!["--"];
        pathspec.extend(&files);
        self.git.commit_paths(root, &message, &pathspec)?;
        Ok(Committed::Commit {
            id: self
                .git(["rev-parse", "--short", "HEAD"])?
                .trim()
                .to_owned(),
            message,
        })
    }

    /// Fetches, then fast-forwards or pushes. When both sides have new
    /// commits it stops and changes nothing.
    pub fn sync(&self) -> Result<Synced, VersionError> {
        if self.remote().is_none() {
            return Err(VersionError::NoRemote);
        }
        self.unlinked()?;
        let branch = self.branch()?;
        if branch.is_empty() {
            return Err(VersionError::Detached);
        }
        self.git(["fetch", "--quiet", REMOTE])?;
        let Some(distance) = self.distance(&branch) else {
            // The remote does not have the branch yet: this is the first push.
            let commits = self.git(["rev-list", "--count", "HEAD"])?;
            self.git(["push", "--quiet", "--set-upstream", REMOTE, &branch])?;
            return Ok(Synced {
                pulled: 0,
                pushed: commits.trim().parse().unwrap_or(0),
            });
        };
        match distance {
            Distance {
                ahead: 0,
                behind: 0,
            } => {}
            Distance { ahead: 0, .. } => {
                // What is about to be put into the work tree, perhaps
                // under a running backend, is looked at first: a link in
                // it would be one in the repository the moment it is
                // taken. The commit is named once, by its hash, so what
                // is looked at is what is taken, whatever the remote's
                // name stands for a moment later.
                let named = format!("refs/remotes/{REMOTE}/{branch}^{{commit}}");
                let theirs = self
                    .git(["rev-parse", "--verify", "--quiet", &named])?
                    .trim()
                    .to_owned();
                let brought = self.links_at(&theirs)?;
                if !brought.is_empty() {
                    return Err(VersionError::Brings(brought));
                }
                self.git(["merge", "--quiet", "--ff-only", &theirs])?;
            }
            Distance { behind: 0, .. } => {
                self.git(["push", "--quiet", "--set-upstream", REMOTE, &branch])?;
            }
            diverged => return Err(VersionError::Diverged(diverged)),
        }
        Ok(Synced {
            pulled: distance.behind,
            pushed: distance.ahead,
        })
    }
}

/// A path as it is said to somebody: a name from a remote's commit may
/// hold anything, and what would move a terminal's cursor or colour its
/// text is written out as what it is.
fn shown_path(path: &std::path::Path) -> String {
    path.to_string_lossy()
        .chars()
        .flat_map(|c| {
            let plain = !c.is_control() && c != '`';
            plain
                .then_some(c)
                .into_iter()
                .chain((!plain).then(|| c.escape_unicode()).into_iter().flatten())
        })
        .collect()
}

/// The project a file belongs to: the longest of `projects` its path is in.
fn project_of(file: &str, projects: &BTreeSet<ProjectPath>) -> Option<ProjectPath> {
    let inside = file.strip_prefix("projects/")?;
    let mut steps: Vec<&str> = inside.split('/').collect();
    steps.pop()?;
    while !steps.is_empty() {
        if let Ok(path) = ProjectPath::parse(&steps.join("/"))
            && projects.contains(&path)
        {
            return Some(path);
        }
        steps.pop();
    }
    None
}

/// A commit message for these changes, as a person would write it.
pub fn describe(changes: &[Changes]) -> String {
    let lines: Vec<String> = changes.iter().map(describe_one).collect();
    match lines.as_slice() {
        [] => "Update".to_owned(),
        [one] => one.clone(),
        many => {
            let projects = changes
                .iter()
                .filter(|group| group.project.is_some())
                .count();
            let subject = match projects {
                0 => "Update the repository".to_owned(),
                1 => {
                    let group = changes.iter().find(|group| group.project.is_some());
                    describe_one(group.expect("counted"))
                }
                n => format!("Change {n} projects"),
            };
            // The subject is the project's line without its list of files.
            let subject = subject.split(':').next().unwrap_or_default().to_owned();
            let body: Vec<String> = many.iter().map(|line| format!("- {line}")).collect();
            format!("{subject}\n\n{}", body.join("\n"))
        }
    }
}

fn describe_one(group: &Changes) -> String {
    let Some(project) = &group.project else {
        let names: Vec<&str> = group
            .files
            .iter()
            .map(|file| match file.path.as_str() {
                "bench.sqlite" => "the database",
                path => path,
            })
            .collect();
        return format!("Update {}", list(&names));
    };
    match group.change {
        Change::Added => format!("Add {project}"),
        Change::Deleted => format!("Delete {project}"),
        Change::Modified => {
            let prefix = format!("projects/{project}/");
            let parts: Vec<&str> = group
                .files
                .iter()
                .map(
                    |file| match file.path.strip_prefix(&prefix).unwrap_or(&file.path) {
                        "circuit.json" => "circuit",
                        "notes.md" => "notes",
                        "analysis.json" => "analysis settings",
                        "refs.json" => "references",
                        "bom.json" => "bill of materials",
                        other => other,
                    },
                )
                .collect();
            format!("Change {project}: {}", list(&parts))
        }
    }
}

/// `a`, `a and b`, `a, b and c`; long lists are cut short.
fn list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first, second] => format!("{first} and {second}"),
        [first, second, third] => format!("{first}, {second} and {third}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} more", rest.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(project: Option<&str>, change: Change, files: &[(&str, Change)]) -> Changes {
        Changes {
            project: project.map(|path| ProjectPath::parse(path).unwrap()),
            change,
            files: files
                .iter()
                .map(|(path, change)| FileChange {
                    path: (*path).to_owned(),
                    change: *change,
                })
                .collect(),
        }
    }

    #[test]
    fn messages_say_what_changed() {
        let added = group(
            Some("pedals/fuzz"),
            Change::Added,
            &[("projects/pedals/fuzz/circuit.json", Change::Added)],
        );
        assert_eq!(describe(std::slice::from_ref(&added)), "Add pedals/fuzz");

        let changed = group(
            Some("amp"),
            Change::Modified,
            &[
                ("projects/amp/circuit.json", Change::Modified),
                ("projects/amp/notes.md", Change::Modified),
                ("projects/amp/audio/riff.wav", Change::Added),
            ],
        );
        assert_eq!(
            describe(std::slice::from_ref(&changed)),
            "Change amp: circuit, notes and audio/riff.wav"
        );

        let deleted = group(Some("old"), Change::Deleted, &[]);
        assert_eq!(describe(std::slice::from_ref(&deleted)), "Delete old");

        let database = group(
            None,
            Change::Modified,
            &[("bench.sqlite", Change::Modified)],
        );
        assert_eq!(
            describe(std::slice::from_ref(&database)),
            "Update the database"
        );
        assert_eq!(
            describe(&[database.clone(), changed.clone()]),
            "Change amp\n\n- Update the database\n\
             - Change amp: circuit, notes and audio/riff.wav"
        );
        assert_eq!(
            describe(&[added, changed, deleted]),
            "Change 3 projects\n\n- Add pedals/fuzz\n\
             - Change amp: circuit, notes and audio/riff.wav\n- Delete old"
        );
    }

    #[test]
    fn a_file_belongs_to_the_project_it_is_in() {
        let projects: BTreeSet<ProjectPath> = ["pedals/fuzz", "amp"]
            .iter()
            .map(|path| ProjectPath::parse(path).unwrap())
            .collect();
        let of = |file| project_of(file, &projects).map(|path| path.to_string());
        assert_eq!(
            of("projects/pedals/fuzz/audio/riff.wav").as_deref(),
            Some("pedals/fuzz")
        );
        assert_eq!(of("projects/amp/circuit.json").as_deref(), Some("amp"));
        assert_eq!(of("projects/pedals/readme.txt"), None);
        assert_eq!(of("bench.sqlite"), None);
    }
}
