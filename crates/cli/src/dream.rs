//! Dreamer's `dream` program, as `daudio` uses it. Nothing else in this
//! repository runs it.

use std::ffi::OsString;
use std::io;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

/// The oldest Dreamer whose workspaces can hold web panes.
pub const MINIMUM: Version = Version(0, 18, 2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl Version {
    /// From the first line of `dream version`: `dream 0.29.1`.
    pub fn parse(output: &str) -> Option<Self> {
        let word = output.lines().next()?.split_whitespace().nth(1)?;
        let mut parts = word.split(['.', '-', '+']).map(str::parse::<u32>);
        Some(Self(
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
        ))
    }
}

#[derive(Debug)]
pub enum DreamError {
    Missing(OsString),
    TooOld(Version),
    Failed { what: String, why: String },
}

impl std::fmt::Display for DreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(program) => write!(
                f,
                "Dreamer's `{}` program was not found. Install Dreamer \
                 (https://github.com/probablyrobot/dreamer), make sure `dream` is on PATH, \
                 and run this again.",
                program.to_string_lossy()
            ),
            Self::TooOld(version) => write!(
                f,
                "dream {version} is too old: a workspace with web panes needs {MINIMUM} or \
                 later. Run `dream update`, then this again."
            ),
            Self::Failed { what, why } => write!(f, "`dream {what}` failed: {why}"),
        }
    }
}

impl std::error::Error for DreamError {}

/// A pane of the workbench's session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pane {
    pub id: u64,
    pub title: String,
    /// The address of the page it shows, when it is a web pane.
    pub web: Option<String>,
}

/// The workbench's session, when it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// The window to select: the session's active one.
    pub window: Option<u64>,
    pub panes: Vec<Pane>,
}

pub struct Dream {
    program: OsString,
}

impl Dream {
    /// `dream` on `PATH`, or the program `DAUDIO_DREAM` names. Fails when it
    /// is missing or too old.
    pub fn find() -> Result<Self, DreamError> {
        let program = std::env::var_os("DAUDIO_DREAM")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "dream".into());
        let dream = Self { program };
        let text = dream.run(&["version"])?;
        let version = Version::parse(&text).ok_or_else(|| DreamError::Failed {
            what: "version".into(),
            why: format!("no version in {text:?}"),
        })?;
        if version < MINIMUM {
            return Err(DreamError::TooOld(version));
        }
        Ok(dream)
    }

    /// Dreamer's configuration directory. One that is not said, or not
    /// from the root, is an error: the workspace file holds the token
    /// and is written nowhere that was not named.
    pub fn config_dir(&self) -> Result<PathBuf, DreamError> {
        let said = self.run(&["config-dir"])?;
        let directory = PathBuf::from(said.trim());
        if !directory.is_absolute() {
            return Err(DreamError::Failed {
                what: "config-dir".into(),
                why: format!(
                    "it answered {:?}, which is not a directory's whole path",
                    said.trim()
                ),
            });
        }
        Ok(directory)
    }

    /// The session with this name, if it is open. A daemon that is not
    /// running has no sessions.
    pub fn session(&self, name: &str) -> Option<Session> {
        let text = self.run(&["ls", "--json"]).ok()?;
        session_in(&serde_json::from_str(&text).ok()?, name)
    }

    pub fn workspace_up(&self, name: &str) -> Result<(), DreamError> {
        self.run(&["workspace", "up", name]).map(drop)
    }

    pub fn select_window(&self, window: u64) -> Result<(), DreamError> {
        self.run(&["act", "select", &format!("@{window}")])
            .map(drop)
    }

    /// Loads another address in a web pane that is already open, through
    /// the daemon's JSON-RPC (`web.navigate`). The address holds the
    /// token, so it is never an argument of a command: what a program
    /// was started with can be read by everybody on the computer.
    pub fn load(&self, pane: u64, url: &str) -> Result<(), DreamError> {
        let reply = self.rpc("web.navigate", json!({ "pane": pane, "url": url }))?;
        match reply["error"]["message"].as_str() {
            None => Ok(()),
            Some(message) => Err(DreamError::Failed {
                what: "rpc".into(),
                why: message.to_owned(),
            }),
        }
    }

    /// Turns a pane into a web pane showing `url`, through the daemon's
    /// JSON-RPC (`web.open` with `into`), which `dream` has no command for.
    /// `Ok(false)` when the daemon does not know the pane yet.
    pub fn open_into(&self, pane: u64, url: &str) -> Result<bool, DreamError> {
        let reply = self.rpc(
            "web.open",
            json!({ "url": url, "into": pane, "wait_ms": 0 }),
        )?;
        match reply["error"]["message"].as_str() {
            None => Ok(true),
            Some(message) if message.starts_with("no pane") => Ok(false),
            Some(message) => Err(DreamError::Failed {
                what: "rpc".into(),
                why: message.to_owned(),
            }),
        }
    }

    /// One request to the daemon, written to `dream rpc`'s input, and its
    /// answer. Nothing of the request is on a command line.
    fn rpc(&self, method: &str, params: Value) -> Result<Value, DreamError> {
        let failed = |why: String| DreamError::Failed {
            what: "rpc".into(),
            why,
        };
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params,
        });
        let mut child = Command::new(&self.program)
            .arg("rpc")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| failed(error.to_string()))?;
        let mut reply = String::new();
        let exchange = (|| {
            let mut input = child.stdin.take().expect("piped");
            writeln!(input, "{request}")?;
            input.flush()?;
            // Read the answer before the input closes: `dream rpc` lingers
            // for late replies once it does.
            BufReader::new(child.stdout.take().expect("piped")).read_line(&mut reply)
        })();
        let _ = child.kill();
        let _ = child.wait();
        exchange.map_err(|error| failed(error.to_string()))?;

        serde_json::from_str(&reply)
            .map_err(|_| failed(format!("no answer to {method}, got {reply:?}")))
    }

    fn run(&self, arguments: &[&str]) -> Result<String, DreamError> {
        let output: io::Result<Output> = Command::new(&self.program).args(arguments).output();
        let what = arguments
            .iter()
            .take(2)
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        match output {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(DreamError::Missing(self.program.clone()))
            }
            Err(error) => Err(DreamError::Failed {
                what,
                why: error.to_string(),
            }),
            Ok(output) if !output.status.success() => Err(DreamError::Failed {
                what,
                why: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            }),
            Ok(output) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        }
    }
}

/// Reads a session out of the topology `dream ls --json` prints.
fn session_in(topology: &Value, name: &str) -> Option<Session> {
    let session = topology["sessions"]
        .as_array()?
        .iter()
        .find(|session| session["name"] == name)?;
    let windows: Vec<u64> = session["windows"]
        .as_array()
        .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default();
    let panes = topology["panes"]
        .as_array()
        .map(|panes| {
            panes
                .iter()
                .filter(|pane| {
                    pane["window"]
                        .as_u64()
                        .is_some_and(|w| windows.contains(&w))
                })
                .filter_map(|pane| {
                    Some(Pane {
                        id: pane["id"].as_u64()?,
                        title: pane["title"].as_str().unwrap_or_default().to_owned(),
                        web: pane["web"].as_str().map(str::to_owned),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let window = session["active_window"]
        .as_u64()
        .filter(|active| windows.contains(active))
        .or_else(|| windows.first().copied());
    Some(Session { window, panes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse_and_compare() {
        let text = "dream 0.29.1\nbuild family ghostty\n";
        assert_eq!(Version::parse(text), Some(Version(0, 29, 1)));
        assert_eq!(Version::parse("dream 1.0.0-rc.1"), Some(Version(1, 0, 0)));
        assert_eq!(Version::parse("nonsense"), None);
        assert!(Version(0, 9, 12) < MINIMUM);
        assert!(Version(0, 18, 2) >= MINIMUM);
    }

    #[test]
    fn a_session_is_its_windows_panes() {
        let topology = json!({
            "sessions": [
                { "id": 0, "name": "work", "windows": [0], "active_window": 0 },
                { "id": 1, "name": "audio", "windows": [4], "active_window": 4 },
            ],
            "panes": [
                { "id": 0, "window": 0 },
                { "id": 9, "window": 4, "title": "Circuit", "web": "http://localhost:1/circuit#token=x" },
                { "id": 10, "window": 4 },
            ],
        });
        assert_eq!(
            session_in(&topology, "audio"),
            Some(Session {
                window: Some(4),
                panes: vec![
                    Pane {
                        id: 9,
                        title: "Circuit".into(),
                        web: Some("http://localhost:1/circuit#token=x".into())
                    },
                    Pane {
                        id: 10,
                        title: String::new(),
                        web: None
                    },
                ],
            })
        );
        assert_eq!(session_in(&topology, "other"), None);
    }
}
