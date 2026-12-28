//! The projects repository on disk: where things are in it, and making one.
//!
//! ```text
//! daudio.toml        marks the directory as a projects repository
//! projects/          <folder>/.../<project>/ with circuit.json, notes.md,
//!                    analysis.json, targets.json, board.json, audio/,
//!                    refs/
//! bench.sqlite       parts, references, the search index, measurements
//! refs/              what was fetched for the parts' references
//! sounds/            the sound library's files
//! .cache/            rendered audio and waveforms; not versioned
//! .trash/            deleted projects; not versioned
//! ```

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::git::{Git, GitError};

/// The layout this build writes and reads.
pub const FORMAT: u32 = 1;

const MARKER: &str = "daudio.toml";

/// The diff driver `.gitattributes` gives the database, and its command.
pub const DIFF_DRIVER: &str = "daudio-sqlite";
const TEXTCONV: &str = "daudio projects dump";

#[derive(Deserialize)]
struct Marker {
    format: u32,
}

/// The directories of a repository that are searched all the way down
/// for links: what is versioned beside the projects.
const SHARED: [&str; 2] = ["refs", "sounds"];

/// The symbolic links in a directory and below it, in order.
pub(super) fn links_in(directory: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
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

/// The directories no commit should hold, but a commit can: looked at
/// as deep as the directories the app writes through are.
const UNVERSIONED: [&str; 2] = [".trash", ".cache"];

/// What the app itself reads or writes at a repository's root, besides
/// its projects. A link of somebody's own beside these is never opened
/// by the app, and is left alone.
const OURS: [&str; 20] = [
    MARKER,
    "projects",
    "refs",
    "sounds",
    ".trash",
    ".cache",
    "bench.sqlite",
    "bench.sqlite-wal",
    "bench.sqlite-shm",
    "bench.sqlite-journal",
    "README.md",
    ".gitignore",
    ".gitattributes",
    super::AGENTS_FILE,
    super::CLAUDE_FILE,
    super::MCP_FILE,
    ".claude",
    ".claude/skills",
    ".claude/skills/circuit-design",
    super::SKILL_FILE,
];

/// The symbolic links among what a repository's projects share, as
/// paths from `root`: each of the app's own files and directories at the
/// root (the projects directory, the database, the trash and the cache
/// among them), and everything under `refs/` and `sounds/`.
fn shared_links(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for ours in OURS {
        let path = root.join(ours);
        let Ok(about) = path.symlink_metadata() else {
            continue;
        };
        if about.file_type().is_symlink() {
            found.push(PathBuf::from(ours));
        } else if about.is_dir() && UNVERSIONED.contains(&ours) {
            // The directories the app writes through here: a kind's
            // trash, and the cache's `ui`, `sim`, `runs` with what is in
            // them. What was deleted lies deeper in the trash and may be
            // anything, a link too: it is moved there and never opened.
            let deep = ours == ".cache";
            for entry in fs::read_dir(&path)? {
                let entry = entry?;
                let kind = entry.file_type()?;
                let name = PathBuf::from(ours).join(entry.file_name());
                if kind.is_symlink() {
                    found.push(name);
                } else if kind.is_dir() && deep {
                    for inner in fs::read_dir(entry.path())? {
                        let inner = inner?;
                        if inner.file_type()?.is_symlink() {
                            found.push(name.join(inner.file_name()));
                        }
                    }
                }
            }
        } else if about.is_dir() && SHARED.contains(&ours) {
            let mut inside = Vec::new();
            links_in(&path, &mut inside)?;
            found.extend(
                inside
                    .into_iter()
                    .map(|link| link.strip_prefix(root).map(Path::to_owned).unwrap_or(link)),
            );
        }
    }
    found.sort();
    Ok(found)
}

/// Every symbolic link of the repository at `root` that could be read,
/// written through or committed, as paths from `root`: those among what
/// its projects share, and every one under `projects/`.
pub fn links_under(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = shared_links(root)?;
    let projects = root.join("projects");
    if projects
        .symlink_metadata()
        .is_ok_and(|about| about.is_dir())
    {
        let mut inside = Vec::new();
        links_in(&projects, &mut inside)?;
        found.extend(
            inside
                .into_iter()
                .map(|link| link.strip_prefix(root).map(Path::to_owned).unwrap_or(link)),
        );
    }
    found.sort();
    Ok(found)
}

/// A projects repository, by its root directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    root: PathBuf,
}

#[derive(Debug)]
pub enum InitError {
    /// The directory has things in it and is not a projects repository.
    NotOurs(PathBuf),
    /// It was written by a newer version of the app.
    Newer {
        root: PathBuf,
        format: u32,
    },
    /// Something of the repository's own is a symbolic link: its place
    /// from the root. Nothing is read or written through one.
    Linked {
        root: PathBuf,
        link: PathBuf,
    },
    Git(GitError),
    Io(io::Error),
}

impl fmt::Display for InitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOurs(root) => write!(
                f,
                "{} is not empty and is not a projects repository; it is left as it is. \
                 Name an empty or new directory.",
                root.display()
            ),
            Self::Newer { root, format } => write!(
                f,
                "{} was made by a newer dreamer-audio (format {format}; this one reads \
                 {FORMAT}). Update dreamer-audio.",
                root.display()
            ),
            Self::Linked { root, link } => write!(
                f,
                "`{}` in {} is a symbolic link, and nothing in a projects repository is one: \
                 what it points at is outside the repository, and is not read, written or \
                 committed. Put the file or the directory itself there, or take the link \
                 away.",
                link.display(),
                root.display()
            ),
            Self::Git(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for InitError {}

impl From<io::Error> for InitError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<GitError> for InitError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}

/// What `init` found or did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Initialized {
    Created(Repository),
    /// It was a projects repository already; none of its files changed.
    AlreadyThere(Repository),
}

impl Repository {
    /// Opens the projects repository at `root`, if that is what it is.
    pub fn open(root: &Path) -> Result<Option<Self>, InitError> {
        let Ok(text) = fs::read_to_string(root.join(MARKER)) else {
            return Ok(None);
        };
        let marker: Marker = toml::from_str(&text).map_err(|error| {
            io::Error::other(format!("{}: {error}", root.join(MARKER).display()))
        })?;
        if marker.format > FORMAT {
            return Err(InitError::Newer {
                root: root.to_owned(),
                format: marker.format,
            });
        }
        // What every project shares is opened with the repository, so it
        // is here that a link in it is refused: nothing then reads a
        // reference or a sound, or writes one, the trash or the cache,
        // through one. A link in a project is that project's alone, and
        // refused when the project is asked for.
        if let Some(link) = shared_links(root)?.into_iter().next() {
            return Err(InitError::Linked {
                root: root.to_owned(),
                link,
            });
        }
        Ok(Some(Self {
            root: root.to_owned(),
        }))
    }

    /// Makes a projects repository at `root`: the directory, a git
    /// repository, the files every one starts with, and one commit.
    ///
    /// A directory that is one already is left alone, and so is a directory
    /// with anything else in it.
    pub fn init(root: &Path, git: &Git) -> Result<Initialized, InitError> {
        if let Some(repository) = Self::open(root)? {
            // A clone has the files but not the local git settings.
            repository.configure_diff(git)?;
            return Ok(Initialized::AlreadyThere(repository));
        }
        if root.exists() && (!root.is_dir() || fs::read_dir(root)?.next().is_some()) {
            return Err(InitError::NotOurs(root.to_owned()));
        }

        fs::create_dir_all(root)?;
        let repository = Self {
            root: root.to_owned(),
        };
        fs::create_dir(repository.projects_dir())?;
        for (name, text) in STARTING_FILES {
            fs::write(root.join(name), text)?;
        }
        repository.update_instructions()?;

        git.run(root, &["init", "--quiet", "--initial-branch=main"])?;
        repository.configure_diff(git)?;
        git.run(root, &["add", "--all"])?;
        git.commit(root, "Start the projects repository")?;
        Ok(Initialized::Created(repository))
    }

    /// Tells git, in this repository's own settings, how to show the
    /// database in a diff: as the text `daudio projects dump` prints.
    /// `.gitattributes` names the driver; a setting cannot be versioned,
    /// so each clone gets it here. Does nothing where it is set already,
    /// or where there is no git repository.
    pub fn configure_diff(&self, git: &Git) -> Result<(), GitError> {
        let key = format!("diff.{DIFF_DRIVER}.textconv");
        if !self.root.join(".git").exists()
            || git.succeeds(&self.root, &["config", "--local", "--get", &key])
        {
            return Ok(());
        }
        git.run(&self.root, &["config", "--local", &key, TEXTCONV])
            .map(drop)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where the project folders are.
    pub fn projects_dir(&self) -> PathBuf {
        self.root.join("projects")
    }

    /// The one database.
    pub fn database(&self) -> PathBuf {
        self.root.join("bench.sqlite")
    }

    /// Where deleted projects go. Not versioned: a deletion is committed as
    /// one, and what was deleted stays here until the user empties it.
    pub fn trash_dir(&self) -> PathBuf {
        self.root.join(".trash")
    }

    /// What can be made again: never versioned.
    pub fn cache_dir(&self) -> PathBuf {
        self.root.join(".cache")
    }
}

const STARTING_FILES: [(&str, &str); 5] = [
    (
        MARKER,
        "# A dreamer-audio projects repository. See README.md.\nformat = 1\n",
    ),
    (
        ".gitignore",
        "# What dreamer-audio can make again: rendered audio and waveforms.\n\
         /.cache/\n\
         # Deleted projects, kept until you remove them.\n\
         /.trash/\n\
         # SQLite's side files, which exist only while the database is open.\n\
         /bench.sqlite-wal\n\
         /bench.sqlite-shm\n\
         /bench.sqlite-journal\n\
         .DS_Store\n",
    ),
    (
        ".gitattributes",
        "# The database is shown as text in `git diff`, through its dump.\n\
         /bench.sqlite binary diff=daudio-sqlite\n\
         # Audio is never diffed or merged as text.\n\
         *.wav binary\n\
         *.flac binary\n\
         *.aif binary\n\
         *.aiff binary\n\
         *.mp3 binary\n\
         *.ogg binary\n",
    ),
    ("projects/.gitkeep", ""),
    ("README.md", include_str!("starting/README.md")),
];
