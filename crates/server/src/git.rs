//! Running git on the projects repository. Nothing else in the backend
//! runs it, and it is never run on the app's own repository.

use std::ffi::OsStr;
use std::fmt;
use std::path::Path;
use std::process::Command;

#[derive(Debug)]
pub enum GitError {
    /// git is not installed.
    Missing,
    /// git ran and failed: what was asked, and what it said.
    Failed { what: String, why: String },
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(
                f,
                "git was not found; `daudio doctor` says how to install it"
            ),
            Self::Failed { what, why } => write!(f, "`git {what}` failed: {why}"),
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

    /// Runs `git ARGUMENTS` in `directory` and returns what it printed.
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
        let output = Command::new("git")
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
