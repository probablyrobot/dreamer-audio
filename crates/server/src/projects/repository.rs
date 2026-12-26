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
