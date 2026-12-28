//! Running git on the projects repository. Nothing else in the backend
//! runs it, and it is never run on the app's own repository.

use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug)]
pub enum GitError {
    /// git is not installed.
    Missing,
    /// git ran and failed: what was asked, and what it said.
    Failed { what: String, why: String },
    /// The directory is not a git repository of its own, so git would
    /// act on whichever one holds it. Nothing was run.
    NotItsOwn(PathBuf),
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(
                f,
                "git was not found; `daudio doctor` says how to install it"
            ),
            Self::Failed { what, why } => write!(f, "`git {what}` failed: {why}"),
            Self::NotItsOwn(directory) => write!(
                f,
                "{0} is not a git repository of its own, and git is never run on one that \
                 holds it: nothing was done. Make it one with `git init --initial-branch=main` \
                 in {0}.",
                directory.display()
            ),
        }
    }
}

impl std::error::Error for GitError {}

/// How git is run. Tests add environment so the user's own git
/// configuration is never read.
#[derive(Debug, Clone, Default)]
pub struct Git {
    env: Vec<(String, String)>,
}

impl Git {
    pub fn new() -> Self {
        Self::default()
    }

    /// With these variables set for every git process.
    pub fn with_env(env: &[(&str, &str)]) -> Self {
        Self {
            env: env
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
        }
    }

    /// Whether `directory` is a git repository itself: git looks upward
    /// from where it is run, and inside another work tree would find
    /// that one.
    pub fn owns(directory: &Path) -> bool {
        directory.join(".git").symlink_metadata().is_ok()
    }

    /// Runs `git ARGUMENTS` in `directory` and returns what it printed.
    ///
    /// Only on a directory that is a repository itself, but for `init`
    /// and `clone`, which make one; and git is told to look no higher, so that a
    /// `.git` it cannot use is an error and not a way up. A path is a
    /// path: no argument is read as a pattern.
    pub fn run<S: AsRef<OsStr>>(
        &self,
        directory: &Path,
        arguments: &[S],
    ) -> Result<String, GitError> {
        let what = arguments
            .iter()
            .map(|argument| argument.as_ref().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ");
        let starting = arguments.first().is_some_and(|first| {
            first.as_ref() == OsStr::new("init") || first.as_ref() == OsStr::new("clone")
        });
        if !starting && !Self::owns(directory) {
            return Err(GitError::NotItsOwn(directory.to_owned()));
        }
        let mut command = Command::new("git");
        // As git names the directory, links resolved, which is how it
        // compares it with where it is.
        if let Some(above) = directory
            .canonicalize()
            .ok()
            .and_then(|directory| directory.parent().map(Path::to_owned))
        {
            command.env("GIT_CEILING_DIRECTORIES", above);
        }
        let output = command
            .arg("--literal-pathspecs")
            .arg("-C")
            .arg(directory)
            .args(arguments)
            .envs(self.env.iter().map(|(key, value)| (key, value)))
            .output()
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => GitError::Missing,
                _ => GitError::Failed {
                    what: what.clone(),
                    why: error.to_string(),
                },
            })?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let said = if output.stderr.is_empty() {
                &output.stdout
            } else {
                &output.stderr
            };
            Err(GitError::Failed {
                what,
                why: String::from_utf8_lossy(said).trim().to_owned(),
            })
        }
    }

    /// Whether `git ARGUMENTS` succeeds.
    pub fn succeeds<S: AsRef<OsStr>>(&self, directory: &Path, arguments: &[S]) -> bool {
        self.run(directory, arguments).is_ok()
    }

    /// Commits what is staged. Uses the user's identity; where git has
    /// none, the commit is made as `daudio` instead of failing.
    pub fn commit(&self, directory: &Path, message: &str) -> Result<(), GitError> {
        self.commit_paths(directory, message, &[])
    }

    /// Commits `paths` (`--`, then files) as they are in the working tree,
    /// or with no paths, what is staged.
    pub fn commit_paths(
        &self,
        directory: &Path,
        message: &str,
        paths: &[&str],
    ) -> Result<(), GitError> {
        let has = |key: &str| self.succeeds(directory, &["config", "--get", key]);
        let mut arguments: Vec<&str> = Vec::new();
        if !has("user.name") {
            arguments.extend(["-c", "user.name=daudio"]);
        }
        if !has("user.email") {
            arguments.extend(["-c", "user.email=daudio@localhost"]);
        }
        arguments.extend(["commit", "--quiet", "--message", message]);
        arguments.extend(paths);
        self.run(directory, &arguments).map(drop)
    }
}
