//! The Dreamer app in `dreamer-app/`: the way into the workbench.
//!
//! The app runs `daudio` and shows what it says, so it is held here to
//! what `daudio` says, against a stand-in for Dreamer's `dream` as in
//! `up.rs`. The package itself is checked by Dreamer's own `dream app
//! check` and `dream app test` where a `dream` is found: on a copy, with
//! the environment cleared and a home and a temporary directory of its
//! own, so that it reaches no daemon and no session of anybody's. Where
//! there is none, the test says that it was skipped.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::json;
use tempfile::TempDir;

/// The package, in the repository.
fn package() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dreamer-app")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The value of a line `key = "value"` of the manifest.
fn said(manifest: &str, key: &str) -> String {
    manifest
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{key} = ")))
        .unwrap_or_else(|| panic!("app.toml has no `{key}`"))
        .trim_matches('"')
        .to_owned()
}

/// Every run of `daudio` in the app's program: the arguments it is given.
fn runs(program: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    let mut rest = program;
    while let Some(at) = rest.find(", [\"") {
        let list = &rest[at + 2..];
        let end = list.find(']').expect("a list of arguments ends");
        if rest[..at].ends_with("pane") || rest[..at].ends_with("here()") {
            found.push(
                list[1..end]
                    .split(',')
                    .map(|word| word.trim().trim_matches('"').to_owned())
                    .collect(),
            );
        }
        rest = &list[end..];
    }
    found
}

struct Bench {
    dir: TempDir,
}

impl Bench {
    /// A projects repository and a stand-in `dream` that has a session
    /// named `audio` once a workspace was brought up.
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let bench = Self { dir };
        fs::create_dir_all(bench.path("config")).unwrap();
        let none = json!({ "sessions": [], "panes": [] });
        let up = json!({
            "sessions": [{ "id": 1, "name": "audio", "windows": [4], "active_window": 4 }],
            "panes": [{ "id": 20, "window": 4 }],
        });
        fs::write(bench.path("topology"), none.to_string()).unwrap();
        fs::write(bench.path("after-up"), up.to_string()).unwrap();
        let script = format!(
            r#"#!/bin/sh
FAKE='{fake}'
case "$1" in
  version) echo "dream 0.30.0" ;;
  config-dir) echo "$FAKE/config" ;;
  ls) cat "$FAKE/topology" ;;
  workspace) cp "$FAKE/after-up" "$FAKE/topology" ;;
  rpc) while read -r line; do echo '{{"jsonrpc":"2.0","id":1,"result":{{"pane":0}}}}'; done ;;
esac
"#,
            fake = bench.path("").display()
        );
        fs::write(bench.path("dream"), script).unwrap();
        fs::set_permissions(bench.path("dream"), fs::Permissions::from_mode(0o755)).unwrap();
        bench
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn daudio(&self, arguments: &[String]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_daudio"))
            .args(arguments)
            .env("HOME", self.path("home"))
            .env("DAUDIO_PROJECTS", self.path("projects"))
            .env("DAUDIO_RUNTIME_DIR", self.path("run"))
            .env("DAUDIO_STATE_DIR", self.path("state"))
            .env("DAUDIO_DREAM", self.path("dream"))
            .env("DAUDIO_CONFIG_DIR", self.path("settings"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("DAUDIO_HARNESS")
            .env_remove("DAUDIO_WEB_DIR")
            .output()
            .unwrap()
    }

    fn run(&self, arguments: &[&str]) -> Output {
        let arguments: Vec<String> = arguments.iter().map(|word| (*word).to_owned()).collect();
        self.daudio(&arguments)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Whatever the test did, its backend does not outlive it.
        self.run(&["stop"]);
    }
}

#[test]
fn the_app_is_this_version_asks_for_the_least_and_holds_no_token() {
    let manifest = fs::read_to_string(package().join("app.toml")).unwrap();
    assert_eq!(said(&manifest, "id"), "probablyrobot.audio");
    assert_eq!(
        said(&manifest, "version"),
        env!("CARGO_PKG_VERSION"),
        "dreamer-app/app.toml has the workspace's version: raise them together"
    );
    assert_eq!(said(&manifest, "license"), "Apache-2.0");
    // Two methods, its own pane, no network and no variable of the
    // environment: more than this is a decision, made here too.
    assert_eq!(
        said(&manifest, "capabilities"),
        r#"["terminal.run", "grants.current"]"#
    );
    for more in ["all_panes", "[net]", "[process]", "env =", "[web]"] {
        assert!(!manifest.contains(more), "app.toml has `{more}`");
    }

    // Nothing of a page's address is in the package: no token, and no
    // address but the sample status line's.
    let mut files = vec![package().join("app.toml"), package().join("app.ts")];
    for entry in fs::read_dir(package().join("fixtures")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            files.push(path);
        }
    }
    for entry in fs::read_dir(package().join("fixtures/expect")).unwrap() {
        files.push(entry.unwrap().path());
    }
    for file in files {
        let content = fs::read_to_string(&file).unwrap();
        assert!(!content.contains("#token"), "{}", file.display());
        assert!(!content.contains("Bearer"), "{}", file.display());
        assert!(!content.contains("/api/"), "{}", file.display());
    }
}

#[test]
fn what_the_app_runs_is_what_daudio_has_and_says_what_the_app_reads() {
    let program = fs::read_to_string(package().join("app.ts")).unwrap();
    assert!(program.contains(r#"const PROGRAM = "daudio";"#));
    // The app runs these and nothing else: none takes a word from the
    // screen, a file or the network.
    let mut runs = runs(&program);
    runs.sort();
    assert_eq!(
        runs,
        [
            vec!["--version"],
            vec!["projects", "list"],
            vec!["status"],
            vec!["up"]
        ]
    );
    let runs = [&runs[0], &runs[2], &runs[1], &runs[3]];

    let bench = Bench::new();
    let version = bench.daudio(runs[0]);
    assert!(version.status.success());
    assert_eq!(
        text(&version.stdout).trim(),
        concat!("daudio ", env!("CARGO_PKG_VERSION"))
    );

    // Before there is a projects repository: status says so with 1, and
    // the list says what to do. The app shows both as they are.
    let status = bench.daudio(runs[1]);
    assert_eq!(status.status.code(), Some(1));
    assert!(text(&status.stdout).starts_with("not running for /"));
    let list = bench.daudio(runs[2]);
    assert!(!list.status.success());
    assert!(text(&list.stderr).contains("daudio projects init"));

    let made = bench.run(&["projects", "init"]);
    assert!(made.status.success(), "{}", text(&made.stderr));
    let made = bench.run(&["projects", "new", "fuzz face", "--folder", "pedals"]);
    assert!(made.status.success(), "{}", text(&made.stderr));

    // Open the workbench: the last line it says is the app's status line.
    let up = bench.daudio(runs[3]);
    assert!(up.status.success(), "{}", text(&up.stderr));
    assert!(text(&up.stdout).starts_with("opened the workbench"));

    // Running: 0, and the line the app breaks into its parts, with the
    // address of the backend but never its token.
    let status = bench.daudio(runs[1]);
    assert!(status.status.success());
    let line = text(&status.stdout);
    assert!(line.starts_with("running: http://"), "{line}");
    for part in [" for /", " (process "] {
        assert!(line.contains(part), "{line}");
        assert!(program.contains(part), "the app breaks a line at `{part}`");
    }
    assert!(!line.contains("token"), "{line}");
    let sample = fs::read_to_string(package().join("fixtures/load.json")).unwrap();
    assert!(sample.contains("running: http://") && sample.contains(" (process "));

    // The list, with the selected project marked as the app's title says.
    let selected = bench.run(&["projects", "select", "pedals/fuzz face"]);
    assert!(selected.status.success(), "{}", text(&selected.stderr));
    let list = bench.daudio(runs[2]);
    assert!(list.status.success());
    let list = text(&list.stdout);
    assert!(
        list.lines()
            .any(|line| line.starts_with('*') && line.ends_with("fuzz face")),
        "{list}"
    );
    assert!(program.contains("* is selected"));

    // Run again, it selects the open window and says so.
    let again = bench.daudio(runs[3]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert!(!text(&again.stdout).trim().is_empty());
}

/// Copy a package's own files, without what a build leaves in it.
fn copied(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if matches!(name.to_str(), Some("build" | "types" | "tsconfig.json")) {
            continue;
        }
        if entry.path().is_dir() {
            copied(&entry.path(), &to.join(&name));
        } else {
            fs::copy(entry.path(), to.join(&name)).unwrap();
        }
    }
}

#[test]
fn dreamer_checks_and_tests_the_package_and_draws_each_state() {
    let found = Command::new("dream").arg("--version").output();
    let Ok(version) = found.as_ref().map(|output| text(&output.stdout)) else {
        if std::env::var("DAUDIO_APP_TESTS").as_deref() == Ok("required") {
            panic!("DAUDIO_APP_TESTS=required, and no `dream` was found");
        }
        eprintln!("skipped: no `dream` was found, so Dreamer's check of dreamer-app/ was not run");
        return;
    };
    let dir = TempDir::new().unwrap();
    let app = dir.path().join("app");
    copied(&package(), &app);
    // `dream app` reads the package and draws it from its fixtures. It is
    // given nothing of the environment but a path, and a home and a
    // temporary directory of its own: there is no daemon it could find.
    let dream = |arguments: &[&str], app: &Path| {
        let mut command = Command::new("dream");
        command.arg("app").args(arguments).arg(app).env_clear();
        if arguments[0] == "preview" {
            command.args(["--text", "--size", "80x24"]);
        }
        command
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", dir.path().join("home"))
            .env("TMPDIR", dir.path().join("tmp"))
            .env("XDG_CONFIG_HOME", dir.path().join("home/config"))
            .env("XDG_STATE_HOME", dir.path().join("home/state"))
            .env("XDG_RUNTIME_DIR", dir.path().join("tmp"))
            .output()
            .unwrap()
    };
    fs::create_dir_all(dir.path().join("tmp")).unwrap();

    let checked = dream(&["check"], &app);
    assert!(
        checked.status.success(),
        "{version}: {}{}",
        text(&checked.stdout),
        text(&checked.stderr)
    );
    assert!(
        text(&checked.stdout).contains("needs terminal.run, grants.current on no panes"),
        "{}",
        text(&checked.stdout)
    );
    let tested = dream(&["test"], &app);
    assert!(
        tested.status.success(),
        "{version}: {}{}",
        text(&tested.stdout),
        text(&tested.stderr)
    );

    // The states the one sample does not show, each drawn from data of
    // its own: a machine without `daudio`, one where nothing was asked
    // yet, and one whose backend is not running and has no projects.
    let states = [
        (
            json!({ "found": false, "status": [], "projects": [] }),
            vec![
                "daudio not installed",
                "cargo install --locked --path crates/cli",
                "r ask again",
            ],
            vec!["Open Workbench", "o open workbench"],
        ),
        (
            json!({ "status": [], "projects": [] }),
            vec!["asking daudio", "Asking daudio for its version"],
            vec!["Open Workbench"],
        ),
        (
            json!({
                "found": true, "version": "daudio 0.2.0", "running": false,
                "status": ["not running for /home/you/Devel/dreamer-audio-projects"],
                "listed": true, "projects": [],
            }),
            vec![
                "backend not running",
                "not running",
                "for /home/you/Devel/dreamer-audio-projects",
                "No projects yet",
                "Open Workbench",
            ],
            vec![],
        ),
    ];
    for (data, shown, absent) in states {
        fs::write(app.join("fixtures/load.json"), data.to_string()).unwrap();
        let drawn = dream(&["preview"], &app);
        assert!(drawn.status.success(), "{}", text(&drawn.stderr));
        let screen = text(&drawn.stdout);
        for words in shown {
            assert!(screen.contains(words), "no `{words}` in:\n{screen}");
        }
        for words in absent {
            assert!(!screen.contains(words), "`{words}` in:\n{screen}");
        }
    }
}
