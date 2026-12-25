//! The runtime directory: one lock and one information file per projects
//! repository, readable only by the user.

use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use daudio_core::{ServerInfo, path_key};

/// Where runtime files go when nothing says otherwise:
/// `$DAUDIO_RUNTIME_DIR`, else `$XDG_RUNTIME_DIR/daudio`, else `run` in the
/// state directory.
pub fn default_runtime_dir() -> io::Result<PathBuf> {
    if let Some(dir) = non_empty_env("DAUDIO_RUNTIME_DIR") {
        return Ok(PathBuf::from(dir));
    }
    if let Some(dir) = non_empty_env("XDG_RUNTIME_DIR") {
        return Ok(PathBuf::from(dir).join("daudio"));
    }
    Ok(default_state_dir()?.join("run"))
}

/// Where the backend's log goes: `$DAUDIO_STATE_DIR`, else
/// `$XDG_STATE_HOME/daudio`, else `~/.local/state/daudio`.
pub fn default_state_dir() -> io::Result<PathBuf> {
    if let Some(dir) = non_empty_env("DAUDIO_STATE_DIR") {
        return Ok(PathBuf::from(dir));
    }
    if let Some(dir) = non_empty_env("XDG_STATE_HOME") {
        return Ok(PathBuf::from(dir).join("daudio"));
    }
    let home = non_empty_env("HOME")
        .ok_or_else(|| io::Error::other("HOME is not set; set DAUDIO_STATE_DIR"))?;
    Ok(PathBuf::from(home).join(".local/state/daudio"))
}

fn non_empty_env(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

/// The runtime files of the backend for one projects repository.
#[derive(Debug, Clone)]
pub struct RuntimeFiles {
    info: PathBuf,
    lock: PathBuf,
}

/// Held for as long as a backend runs. Dropping it lets the next one start.
#[derive(Debug)]
pub struct ServeLock {
    _file: File,
}

impl RuntimeFiles {
    /// `projects` must be the canonical path of the projects repository.
    pub fn new(runtime_dir: &Path, projects: &Path) -> Self {
        let key = path_key(&projects.to_string_lossy());
        Self {
            info: runtime_dir.join(format!("{key}.json")),
            lock: runtime_dir.join(format!("{key}.lock")),
        }
    }

    pub fn info_path(&self) -> &Path {
        &self.info
    }

    /// Takes the lock, or returns `None` when another backend holds it.
    pub fn try_lock(&self) -> io::Result<Option<ServeLock>> {
        if let Some(dir) = self.lock.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(&self.lock)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(ServeLock { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// Whether a backend holds the lock right now.
    pub fn is_locked(&self) -> io::Result<bool> {
        if !self.lock.exists() {
            return Ok(false);
        }
        Ok(self.try_lock()?.is_none())
    }

    /// What the information file says, if there is one and it parses. It may
    /// be left over from a backend that was killed: check the lock.
    pub fn read_info(&self) -> Option<ServerInfo> {
        let text = fs::read_to_string(&self.info).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Writes the information file, mode 0600, in one step.
    pub fn write_info(&self, info: &ServerInfo) -> io::Result<()> {
        let temporary = self.info.with_extension("json.tmp");
        let _ = fs::remove_file(&temporary);
        let mut file = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(serde_json::to_string_pretty(info)?.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temporary, &self.info)
    }

    pub fn remove_info(&self) {
        let _ = fs::remove_file(&self.info);
    }
}
