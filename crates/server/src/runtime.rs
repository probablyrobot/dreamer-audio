//! The runtime directory: one lock and one information file per projects
//! repository, readable only by the user.

use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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

/// How long a backend goes on trying for its lock before it takes the
/// holder for another backend. A question holds the lock for as long as
/// one system call takes.
pub const ASKING: Duration = Duration::from_millis(500);

/// The runtime files of the backend for one projects repository.
#[derive(Debug, Clone)]
pub struct RuntimeFiles {
    info: PathBuf,
    lock: PathBuf,
    selected: PathBuf,
}

/// Held for as long as a backend runs. Dropping it lets the next one start.
#[derive(Debug)]
pub struct ServeLock {
    file: File,
}

impl Drop for ServeLock {
    /// Lets the lock go, and does not leave that to the file's closing.
    /// The lock is the open file's and not this process's descriptor's:
    /// a process this one is starting on another thread has the file
    /// open too until it becomes its program, and until then closing
    /// the file here frees nothing. A backend that had stopped was seen
    /// as running for that long.
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

impl RuntimeFiles {
    /// `projects` must be the canonical path of the projects repository.
    pub fn new(runtime_dir: &Path, projects: &Path) -> Self {
        let key = path_key(&projects.to_string_lossy());
        Self {
            info: runtime_dir.join(format!("{key}.json")),
            lock: runtime_dir.join(format!("{key}.lock")),
            selected: runtime_dir.join(format!("{key}.selected")),
        }
    }

    pub fn info_path(&self) -> &Path {
        &self.info
    }

    /// Takes the lock to serve with, or returns `None` when another
    /// backend holds it.
    ///
    /// Whoever asks whether a backend runs (`is_locked`) holds the lock
    /// shared for the moment of asking, and a backend that tried once at
    /// that moment would take a question for another backend and give
    /// up. One that serves holds the lock for as long as it runs, so the
    /// lock is tried for [`ASKING`]: longer than any question lasts, and
    /// short for a start that has to be refused.
    pub fn lock_to_serve(&self) -> io::Result<Option<ServeLock>> {
        let until = Instant::now() + ASKING;
        loop {
            if let Some(lock) = self.try_lock()? {
                return Ok(Some(lock));
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Takes the lock if nothing holds it this instant, a question
    /// included: see [`Self::lock_to_serve`].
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
            Ok(()) => Ok(Some(ServeLock { file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// Whether a backend holds the lock right now. Asked with a shared
    /// lock, which a backend's own lock refuses and another question's
    /// does not: two that ask at once do not see each other as a
    /// backend. Nothing is made by asking.
    pub fn is_locked(&self) -> io::Result<bool> {
        let file = match File::options().read(true).open(&self.lock) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        match file.try_lock_shared() {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(error),
        }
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

    /// The project that was selected when a backend for this projects
    /// repository last said, as it was written. Whoever reads it checks
    /// that it is still a project.
    pub fn read_selected(&self) -> Option<String> {
        let text = fs::read_to_string(&self.selected).ok()?;
        let line = text.lines().next()?.trim();
        (!line.is_empty()).then(|| line.to_owned())
    }

    /// Remembers which project is selected, or that none is, in one step.
    pub fn write_selected(&self, project: Option<&str>) -> io::Result<()> {
        let Some(project) = project else {
            return match fs::remove_file(&self.selected) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        };
        let temporary = self.selected.with_extension("selected.tmp");
        let _ = fs::remove_file(&temporary);
        let mut file = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(project.as_bytes())?;
        file.write_all(b"\n")?;
        fs::rename(&temporary, &self.selected)
    }

    pub fn remove_info(&self) {
        let _ = fs::remove_file(&self.info);
    }
}
