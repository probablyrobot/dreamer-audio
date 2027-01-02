//! `daudio doctor`: what is missing on this machine, each with the command
//! that fixes it.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::dream;

/// The ngspice this is developed and measured against; see docs/ngspice.md.
const NGSPICE: (u32, u32) = (47, 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ok,
    Missing,
    /// There, but older than what is needed.
    Old,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub state: State,
    /// Needed only to build from source: never fails the doctor.
    pub optional: bool,
    /// What was found: a version, a path.
    pub found: Option<String>,
    /// What is needed, when that is more than being there.
    pub needs: Option<String>,
    /// The command, or the step, that fixes it. `None` when it is fine.
    pub fix: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    /// Nothing that is needed is missing or old.
    pub ok: bool,
    pub checks: Vec<Check>,
}

impl Check {
    fn ok(name: &'static str, found: impl Into<String>) -> Self {
        Self {
            name,
            state: State::Ok,
            optional: false,
            found: Some(found.into()),
            needs: None,
            fix: None,
        }
    }

    fn missing(name: &'static str, fix: impl Into<String>) -> Self {
        Self {
            name,
            state: State::Missing,
            optional: false,
            found: None,
            needs: None,
            fix: Some(fix.into()),
        }
    }

    fn old(
        name: &'static str,
        found: impl Into<String>,
        needs: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            name,
            state: State::Old,
            optional: false,
            found: Some(found.into()),
            needs: Some(needs.into()),
            fix: Some(fix.into()),
        }
    }

    fn optional(mut self) -> Self {
        self.optional = true;
        self
    }
}

/// Runs every check. `harness` is the command line `daudio up` would run.
pub fn examine(projects: &Path, harness: &str) -> Report {
    let git = git();
    let checks = vec![
        ngspice(),
        ngspice_held(),
        dreamer(),
        harness_on_path(harness),
        git.clone(),
        projects_repository(projects, git.state == State::Ok),
        parts_seed(projects),
        wasm_target(),
        wasm_bindgen(),
        web_search(),
        image_models(),
    ];
    Report {
        ok: checks
            .iter()
            .all(|check| check.optional || check.state == State::Ok),
        checks,
    }
}

impl Report {
    pub fn print(&self) {
        for check in &self.checks {
            let state = match (check.state, check.optional) {
                (State::Ok, _) => "ok",
                (State::Missing, false) => "missing",
                (State::Old, false) => "too old",
                (State::Missing, true) => "missing (only to build from source)",
                (State::Old, true) => "too old (only to build from source)",
            };
            let found = check.found.as_deref().unwrap_or_default();
            let needs = match &check.needs {
                Some(needs) => format!(", needs {needs}"),
                None => String::new(),
            };
            println!("{:<22} {state}{}{found}{needs}", check.name, sep(found));
            if let Some(fix) = &check.fix {
                println!("{:<22}   fix: {fix}", "");
            }
        }
        println!();
        if self.ok {
            println!("Nothing needed is missing.");
        } else {
            let count = self
                .checks
                .iter()
                .filter(|check| !check.optional && check.state != State::Ok)
                .count();
            println!("{count} needed thing(s) missing or too old.");
        }
    }
}

fn sep(found: &str) -> &'static str {
    if found.is_empty() { "" } else { ": " }
}

/// The first line a program prints for `--version` (or other arguments),
/// or why it could not be run.
fn first_line(program: &str, arguments: &[&str]) -> io::Result<String> {
    let output = Command::new(program).args(arguments).output()?;
    let text = if output.stdout.is_empty() {
        output.stderr
    } else {
        output.stdout
    };
    Ok(String::from_utf8_lossy(&text)
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .trim()
        .to_owned())
}

fn ngspice() -> Check {
    let install = if cfg!(target_os = "macos") {
        "brew install ngspice"
    } else {
        "install ngspice with your package manager (apt install ngspice), or build 47: see docs/ngspice.md"
    };
    let Ok(output) = Command::new("ngspice").arg("--version").output() else {
        return Check::missing("ngspice", install);
    };
    let text = String::from_utf8_lossy(&output.stdout);
    match ngspice_version(&text) {
        Some(version) if version >= NGSPICE => Check::ok("ngspice", shown(version)),
        Some(version) => Check::old(
            "ngspice",
            shown(version),
            format!("{} or later", NGSPICE.0),
            if cfg!(target_os = "macos") {
                "brew upgrade ngspice"
            } else {
                "build ngspice 47: see docs/ngspice.md"
            },
        ),
        None => Check::missing("ngspice", install),
    }
}

fn shown(version: (u32, u32)) -> String {
    match version {
        (major, 0) => major.to_string(),
        (major, minor) => format!("{major}.{minor}"),
    }
}

/// Whether ngspice is held to its run directory on this system, and by
/// what (`docs/ngspice.md`). Not being held never fails the doctor: the
/// runs are made all the same, and this says what then stands between
/// a model's text and the user's files.
fn ngspice_held() -> Check {
    let program =
        std::env::var_os("DAUDIO_NGSPICE").map_or_else(|| "ngspice".into(), PathBuf::from);
    let hold = daudio_server::sim::held::Hold::of(&program, &std::env::temp_dir());
    if hold.holds() {
        Check::ok("ngspice held", hold.said())
    } else {
        Check {
            found: Some(hold.said()),
            ..Check::missing(
                "ngspice held",
                "macOS's sandbox-exec, or a Linux kernel with Landlock (5.13 or later, with \
                 `landlock` among its security modules): see docs/ngspice.md",
            )
        }
        .optional()
    }
}

/// From `** ngspice-47 : Circuit level simulation program` or `ngspice-44.2`.
fn ngspice_version(text: &str) -> Option<(u32, u32)> {
    let rest = text.split("ngspice-").nth(1)?;
    let digits = |text: &str| -> String { text.chars().take_while(char::is_ascii_digit).collect() };
    let major = digits(rest);
    let minor = rest[major.len()..]
        .strip_prefix('.')
        .map(digits)
        .unwrap_or_default();
    Some((major.parse().ok()?, minor.parse().unwrap_or(0)))
}

fn dreamer() -> Check {
    let program = std::env::var("DAUDIO_DREAM").unwrap_or_else(|_| "dream".into());
    let install =
        "install Dreamer (https://github.com/probablyrobot/dreamer) and put `dream` on PATH";
    let Ok(line) = first_line(&program, &["version"]) else {
        return Check::missing("dream", install);
    };
    match dream::Version::parse(&line) {
        Some(version) if version >= dream::MINIMUM => Check::ok("dream", version.to_string()),
        Some(version) => Check::old(
            "dream",
            version.to_string(),
            format!("{} or later", dream::MINIMUM),
            "dream update",
        ),
        None => Check::missing("dream", install),
    }
}

fn harness_on_path(harness: &str) -> Check {
    let program = harness.split_whitespace().next().unwrap_or_default();
    match on_path(program) {
        Some(path) => Check::ok("harness", format!("{program} ({})", path.display())),
        None if program == "claude" => Check::missing(
            "harness",
            "install Claude Code (https://claude.com/claude-code), or name another harness \
             with --harness or DAUDIO_HARNESS",
        ),
        None => Check::missing(
            "harness",
            format!(
                "install `{program}`, or name another harness with --harness or DAUDIO_HARNESS"
            ),
        ),
    }
}

/// Where `PATH` has this program, as a shell would find it.
fn on_path(program: &str) -> Option<PathBuf> {
    if program.is_empty() {
        return None;
    }
    let executable = |path: &Path| {
        path.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        let path = PathBuf::from(program);
        return executable(&path).then_some(path);
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|directory| directory.join(program))
        .find(|path| executable(path))
}

fn git() -> Check {
    match first_line("git", &["--version"]) {
        Ok(line) if line.starts_with("git version") => {
            Check::ok("git", line.trim_start_matches("git version ").to_owned())
        }
        _ => Check::missing(
            "git",
            if cfg!(target_os = "macos") {
                "xcode-select --install"
            } else {
                "install git with your package manager (apt install git)"
            },
        ),
    }
}

fn projects_repository(projects: &Path, have_git: bool) -> Check {
    let name = "projects repository";
    let shown = projects.display();
    if !projects.is_dir() {
        return Check::missing(name, format!("daudio projects init {shown}"));
    }
    // A repository of its own: inside another work tree with no `.git`
    // here, git would act on the one that holds it.
    if !daudio_server::git::Git::owns(projects) {
        let found = if have_git {
            format!(
                "{shown} is not a git repository of its own; git would act on one that holds \
                 it, if one does"
            )
        } else {
            format!("{shown} is not a git repository")
        };
        return Check {
            found: Some(found),
            ..Check::missing(name, format!("git -C {shown} init"))
        };
    }
    // Nothing in it is a link: what one points at is outside it.
    match daudio_server::projects::links_under(projects) {
        Ok(links) if !links.is_empty() => {
            let first = links[0].display();
            let found = match links.len() {
                1 => format!("{shown}, where {first} is a symbolic link"),
                n => format!(
                    "{shown}, where {first} and {} more are symbolic links",
                    n - 1
                ),
            };
            Check {
                found: Some(found),
                ..Check::missing(
                    name,
                    "put the file itself where each link is, or take the link away: nothing \
                     in a projects repository is followed out of it",
                )
            }
        }
        _ => Check::ok(name, shown.to_string()),
    }
}

/// Whether the catalogue has what the seed of this build has. A
/// catalogue is given the seed once, when it is made, so one made by an
/// older build lacks what was added since: never fatal, and one command
/// away.
fn parts_seed(projects: &Path) -> Check {
    let name = "parts catalogue";
    let Ok(have) = crate::parts::all(projects) else {
        return Check::ok(name, "not read".to_owned());
    };
    let gain = daudio_core::parts::seed_gain(&have);
    let differs = daudio_core::parts::seed_differs(&have).len();
    if gain.is_empty() && differs > 0 {
        return Check::ok(
            name,
            format!(
                "{} parts, with all the seed has; {differs} of them say otherwise than the \
                 seed of this build: `daudio parts seed` says where",
                have.len()
            ),
        )
        .optional();
    }
    if gain.is_empty() {
        return Check::ok(name, format!("{} parts, with all the seed has", have.len()));
    }
    // Not a fault: the catalogue is its owner's, and takes this only when
    // asked.
    Check::ok(
        name,
        format!(
            "{} parts; the seed of this build has more for {} of them or beside them: `daudio \
             parts seed` says what, `daudio parts seed --add` gives it",
            have.len(),
            gain.len()
        ),
    )
    .optional()
}

/// Which search providers `daudio search` can ask: by whether a key is in
/// the environment, never by what it is. Nothing else needs one.
fn web_search() -> Check {
    let available = crate::search::available();
    if available.is_empty() {
        // Not something to fix: the agent has its own tools.
        return Check::ok(
            "web search",
            "no provider has a key, so `daudio search` is off; PARALLEL_API_KEY or EXA_API_KEY \
             turns it on",
        )
        .optional();
    }
    let found: Vec<String> = available
        .iter()
        .map(|provider| format!("{} ({} is set)", provider.name(), provider.variable()))
        .collect();
    Check::ok("web search", found.join(", ")).optional()
}

/// Which image models `daudio enclosure art generate` can ask: by
/// whether a key is in the environment, never by what it is.
fn image_models() -> Check {
    use daudio_core::imagegen::Provider;
    let available = crate::generate::available();
    if available.is_empty() {
        // Not something to fix: a box is drawn without a model.
        return Check::ok(
            "image models",
            "no provider has a key, so `daudio enclosure art generate` is off; OPENAI_API_KEY \
             or BFL_API_KEY turns it on",
        )
        .optional();
    }
    let found: Vec<String> = Provider::ALL
        .into_iter()
        .map(|provider| {
            if available.contains(&provider) {
                format!("{} ({} is set)", provider.name(), provider.variable())
            } else {
                format!(
                    "{} is not asked ({} is not set)",
                    provider.name(),
                    provider.variable()
                )
            }
        })
        .collect();
    Check::ok("image models", found.join(", ")).optional()
}

fn wasm_target() -> Check {
    let name = "wasm32 target";
    let fix = "rustup target add wasm32-unknown-unknown";
    let installed = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    match installed {
        Ok(list)
            if list
                .lines()
                .any(|line| line.trim() == "wasm32-unknown-unknown") =>
        {
            Check::ok(name, "wasm32-unknown-unknown").optional()
        }
        Ok(_) => Check::missing(name, fix).optional(),
        Err(_) => Check::missing(
            name,
            format!("install rustup (https://rustup.rs), then {fix}"),
        )
        .optional(),
    }
}

fn wasm_bindgen() -> Check {
    match first_line("wasm-bindgen", &["--version"]) {
        Ok(line) if !line.is_empty() => Check::ok(
            "wasm-bindgen",
            line.trim_start_matches("wasm-bindgen ").to_owned(),
        )
        .optional(),
        _ => Check::missing("wasm-bindgen", "cargo install wasm-bindgen-cli").optional(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ngspice_versions_parse() {
        let banner = "******\n** ngspice-47 : Circuit level simulation program\n";
        assert_eq!(ngspice_version(banner), Some((47, 0)));
        assert_eq!(ngspice_version("ngspice-44.2"), Some((44, 2)));
        assert_eq!(ngspice_version("ngspice-42+ds"), Some((42, 0)));
        assert_eq!(ngspice_version("something else"), None);
        assert!((44, 2) < NGSPICE);
    }
}
