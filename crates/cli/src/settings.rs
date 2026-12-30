//! The app's settings file, and where the projects repository is.
//!
//! The file is `settings.toml` in `$DAUDIO_CONFIG_DIR`, else
//! `$XDG_CONFIG_HOME/daudio`, else `~/.config/daudio`:
//!
//! ```toml
//! projects = "~/Music/circuits"
//!
//! [images]                        # who makes pictures for a box
//! provider = "bfl"                # openai, bfl or both
//! openai_model = "gpt-image-2.6-sunburst"
//! bfl_model = "flux-3-image"
//! bfl_region = "eu"               # global, eu or us
//! ```
//!
//! No key is ever in it: a provider's key is read from the environment.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The projects repository.
    pub projects: Option<String>,
    /// Who is asked for a picture, and with which model.
    #[serde(default)]
    pub images: Images,
}

/// Who makes pictures for a box (`daudio enclosure art generate`).
/// Each is as the command has it where nothing is said: the first
/// provider that has a key, and each provider's usual model.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Images {
    /// `openai`, `bfl` or `both`.
    pub provider: Option<String>,
    pub openai_model: Option<String>,
    pub bfl_model: Option<String>,
    /// Where Black Forest Labs is asked: `global`, `eu` or `us`.
    pub bfl_region: Option<String>,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn home() -> io::Result<PathBuf> {
    env_path("HOME").ok_or_else(|| io::Error::other("HOME is not set"))
}

pub fn file() -> io::Result<PathBuf> {
    let directory = match (env_path("DAUDIO_CONFIG_DIR"), env_path("XDG_CONFIG_HOME")) {
        (Some(directory), _) => directory,
        (None, Some(config)) => config.join("daudio"),
        (None, None) => home()?.join(".config/daudio"),
    };
    Ok(directory.join("settings.toml"))
}

/// The settings, or the defaults when there is no file. A file that does
/// not parse is an error naming it: a typo never silently does nothing.
pub fn load() -> io::Result<Settings> {
    let path = file()?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(error) => return Err(error),
    };
    toml::from_str(&text).map_err(|error| io::Error::other(format!("{}: {error}", path.display())))
}

/// Where the projects repository is when nothing says otherwise.
pub fn default_projects() -> io::Result<PathBuf> {
    Ok(home()?.join("Devel/dreamer-audio-projects"))
}

/// The projects repository: `given` (the option or `DAUDIO_PROJECTS`), else
/// the settings file, else the default.
pub fn projects(given: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(path) = given {
        return Ok(path.to_owned());
    }
    match load()?.projects {
        Some(path) => expand(&path),
        None => default_projects(),
    }
}

/// `~/x` is in the home directory.
fn expand(path: &str) -> io::Result<PathBuf> {
    match path.strip_prefix("~/") {
        Some(rest) => Ok(home()?.join(rest)),
        None if path == "~" => home(),
        None => Ok(PathBuf::from(path)),
    }
}

/// Records `projects` in a settings file that does not exist yet. Returns
/// whether it was written; an existing file is the user's and is left alone.
pub fn remember_projects(projects: &Path) -> io::Result<bool> {
    let path = file()?;
    if path.exists() {
        return Ok(false);
    }
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    let value = toml::Value::String(projects.to_string_lossy().into_owned());
    fs::write(&path, format!("projects = {value}\n"))?;
    Ok(true)
}
