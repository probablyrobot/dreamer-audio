//! `daudio up` against a stand-in for Dreamer's `dream`: a script that
//! records how it was called. Nothing here runs the real `dream`, and the
//! backend it starts uses temporary directories.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

struct Bench {
    dir: TempDir,
}

impl Bench {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let bench = Self { dir };
        fs::create_dir_all(bench.path("config")).unwrap();
        bench.write("version", "0.29.1");
        bench.write(
            "topology",
            &json!({ "sessions": [], "panes": [] }).to_string(),
        );
        bench.write("after-up", &topology(&[]).to_string());
        let fake = bench.path("");
        let script = format!(
            r#"#!/bin/sh
FAKE='{fake}'
printf '%s\n' "$*" >> "$FAKE/calls"
case "$1" in
  version) echo "dream $(cat "$FAKE/version")" ;;
  config-dir) echo "$FAKE/config" ;;
  ls) cat "$FAKE/topology" ;;
  workspace)
    cp "$FAKE/after-up" "$FAKE/topology"
    if [ -e "$FAKE/fail-up" ]; then
      echo "dream: $(cat "$FAKE/fail-up")" >&2
      exit 1
    fi ;;
  rpc)
    while read -r line; do
      printf 'rpc %s\n' "$line" >> "$FAKE/calls"
      if [ -e "$FAKE/not-yet" ]; then
        rm "$FAKE/not-yet"
        echo '{{"jsonrpc":"2.0","id":1,"error":{{"code":-32001,"message":"no pane %21"}}}}'
      else
        echo '{{"jsonrpc":"2.0","id":1,"result":{{"pane":0}}}}'
      fi
    done ;;
esac
"#,
            fake = fake.display()
        );
        bench.write("dream", &script);
        fs::set_permissions(bench.path("dream"), fs::Permissions::from_mode(0o755)).unwrap();
        let made = bench.daudio(&["projects", "init"]);
        assert!(made.status.success(), "{}", text(&made.stderr));
        bench
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.path(name), text).unwrap();
    }

    fn daudio(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_daudio"))
            .args(arguments)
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

    fn up(&self) -> Output {
        self.daudio(&["up"])
    }

    /// How `dream` was called since the last time this was asked, without
    /// the calls that only read.
    fn calls(&self) -> Vec<String> {
        let text = fs::read_to_string(self.path("calls")).unwrap_or_default();
        let _ = fs::remove_file(self.path("calls"));
        text.lines()
            .filter(|line| !matches!(*line, "version" | "config-dir" | "ls --json"))
            .map(str::to_owned)
            .collect()
    }

    fn status(&self) -> Value {
        let output = self.daudio(&["status", "--json"]);
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn workspace(&self) -> String {
        fs::read_to_string(self.path("config/workspaces/audio.yaml")).unwrap()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Whatever the test did, its backend does not outlive it.
        self.daudio(&["stop"]);
    }
}

/// The topology once the workspace is up: window 4, with these web panes.
fn topology(pages: &[(u64, String)]) -> Value {
    let mut panes = vec![json!({ "id": 20, "window": 4 })];
    for (id, url) in pages {
        panes.push(json!({ "id": id, "window": 4, "web": url }));
    }
    json!({
        "sessions": [
            { "id": 0, "name": "mine", "windows": [0], "active_window": 0 },
            { "id": 1, "name": "audio", "windows": [4], "active_window": 4 },
        ],
        "panes": panes,
    })
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The page addresses in a workspace file, in file order.
fn addresses(workspace: &str) -> Vec<String> {
    workspace
        .lines()
        .filter_map(|line| line.trim().strip_prefix("web: "))
        .map(|quoted| quoted.trim_matches('"').to_owned())
        .collect()
}

#[test]
fn up_opens_the_window_then_selects_it_then_follows_a_restart() {
    let bench = Bench::new();
    assert_eq!(bench.status()["running"], false);

    // The first time: the backend starts and the workspace comes up.
    let first = bench.up();
    assert!(first.status.success(), "{}", text(&first.stderr));
    assert!(text(&first.stdout).starts_with("opened the workbench"));
    assert_eq!(bench.calls(), ["workspace up audio", "act select @4"]);

    let status = bench.status();
    assert_eq!(status["running"], true);
    let port = status["port"].as_u64().unwrap();
    let workspace = bench.workspace();
    let mode = fs::metadata(bench.path("config/workspaces/audio.yaml"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(workspace.contains("run: \"claude\""));
    let root = bench.path("projects").canonicalize().unwrap();
    assert!(workspace.contains(&format!("root: \"{}\"", root.display())));
    let pages = addresses(&workspace);
    assert_eq!(pages.len(), 5);
    for (page, name) in pages
        .iter()
        .zip(["projects", "bom", "circuit", "chassis", "analysis"])
    {
        assert!(page.starts_with(&format!("http://localhost:{port}/{name}#token=")));
    }

    // The addresses work: the page is served, and the token is the backend's.
    let token = pages[0].split_once("#token=").unwrap().1;
    let state = Command::new("curl")
        .args(["-s", "-H", &format!("Authorization: Bearer {token}")])
        .arg(format!("http://localhost:{port}/api/state"))
        .output()
        .unwrap();
    let state: Value = serde_json::from_slice(&state.stdout).unwrap();
    assert_eq!(state["projects_root"], root.to_string_lossy().as_ref());

    // Again, with the window open and its pages current: only selected.
    let open: Vec<(u64, String)> = (21..).zip(pages.clone()).collect();
    bench.write("topology", &topology(&open).to_string());
    let second = bench.up();
    assert!(second.status.success(), "{}", text(&second.stderr));
    assert_eq!(
        text(&second.stdout).trim(),
        "the workbench is open; selected it"
    );
    assert_eq!(bench.calls(), ["act select @4"]);
    assert_eq!(bench.workspace(), workspace);

    // The backend restarts while the window stays open: `up` starts it
    // again and loads the new addresses into the open panes.
    assert!(bench.daudio(&["stop"]).status.success());
    let third = bench.up();
    assert!(third.status.success(), "{}", text(&third.stderr));
    assert_eq!(
        text(&third.stdout).trim(),
        "the workbench is open; selected it and reloaded 5 pages"
    );
    let renewed = addresses(&bench.workspace());
    assert_ne!(renewed, pages);
    let mut expected: Vec<String> = (21..)
        .zip(&renewed)
        .map(|(pane, url)| format!("browser {url} --pane %{pane}"))
        .collect();
    expected.push("act select @4".into());
    assert_eq!(bench.calls(), expected);

    // A window opened before the chassis pane was there has none: `up`
    // says so, and how to get one.
    let without: Vec<(u64, String)> = (21..)
        .zip(
            renewed
                .iter()
                .filter(|url| !url.contains("/chassis#"))
                .cloned(),
        )
        .collect();
    bench.write("topology", &topology(&without).to_string());
    let fourth = bench.up();
    assert!(fourth.status.success(), "{}", text(&fourth.stderr));
    let said = text(&fourth.stdout);
    assert!(
        said.contains("this window has no Chassis pane") && said.contains("`daudio url chassis`"),
        "{said}"
    );
    assert_eq!(said.matches("this window has no").count(), 1, "{said}");
}

/// Dreamer 0.29.1: `dream workspace up` makes the session, then fails on
/// its first web pane because the daemon has not seen the pane yet.
#[test]
fn up_places_the_pages_itself_when_dream_fails_after_making_the_session() {
    let bench = Bench::new();
    let shells = json!({
        "sessions": [{ "id": 1, "name": "audio", "windows": [4], "active_window": 4 }],
        "panes": [
            { "id": 21, "window": 4, "title": "Projects" },
            { "id": 22, "window": 4, "title": "Harness" },
            { "id": 23, "window": 4, "title": "Bill of materials" },
            { "id": 24, "window": 4, "title": "Circuit" },
            { "id": 25, "window": 4, "title": "Chassis" },
            { "id": 26, "window": 4, "title": "Analysis" },
            { "id": 27, "window": 4, "title": "a pinned pane" },
        ],
    });
    bench.write("after-up", &shells.to_string());
    bench.write(
        "fail-up",
        "http://localhost:1/analysis: no pane %25 (code -32001)",
    );
    bench.write("not-yet", "");

    let output = bench.up();
    assert!(output.status.success(), "{}", text(&output.stderr));
    let pages = addresses(&bench.workspace());
    let calls = bench.calls();
    let opened: Vec<(u64, String)> = calls
        .iter()
        .filter_map(|call| call.strip_prefix("rpc "))
        .map(|request| {
            let request: Value = serde_json::from_str(request).unwrap();
            assert_eq!(request["method"], "web.open");
            (
                request["params"]["into"].as_u64().unwrap(),
                request["params"]["url"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    // The first answer was "no pane": asked again, then the others.
    let expected: Vec<(u64, String)> = [21, 21, 23, 24, 25, 26]
        .into_iter()
        .zip([0, 0, 1, 2, 3, 4].map(|page| pages[page].clone()))
        .collect();
    assert_eq!(opened, expected);
    assert_eq!(calls.first().unwrap(), "workspace up audio");
    assert_eq!(calls.last().unwrap(), "act select @4");
}

#[test]
fn up_reports_a_failure_of_dream_that_made_no_session() {
    let bench = Bench::new();
    bench.write(
        "after-up",
        &json!({ "sessions": [], "panes": [] }).to_string(),
    );
    bench.write("fail-up", "the daemon is not running");
    let output = bench.up();
    assert!(!output.status.success());
    let message = text(&output.stderr);
    assert!(message.contains("`dream workspace up` failed"), "{message}");
    assert!(message.contains("the daemon is not running"), "{message}");
}

#[test]
fn up_takes_the_harness_it_is_given() {
    let bench = Bench::new();
    let output = bench.daudio(&["up", "--harness", "codex --full-auto"]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(bench.workspace().contains("run: \"codex --full-auto\""));
}

#[test]
fn up_says_what_to_do_when_dream_is_missing() {
    let bench = Bench::new();
    fs::remove_file(bench.path("dream")).unwrap();
    let output = bench.up();
    assert!(!output.status.success());
    let message = text(&output.stderr);
    assert!(message.contains("was not found"), "{message}");
    assert!(message.contains("Install Dreamer"), "{message}");
    // Nothing was started or written.
    assert_eq!(bench.status()["running"], false);
    assert!(!bench.path("config/workspaces").exists());
}

#[test]
fn up_says_what_to_do_when_dream_is_too_old() {
    let bench = Bench::new();
    bench.write("version", "0.17.9");
    let output = bench.up();
    assert!(!output.status.success());
    let message = text(&output.stderr);
    assert!(message.contains("dream 0.17.9 is too old"), "{message}");
    assert!(message.contains("dream update"), "{message}");
    assert_eq!(bench.status()["running"], false);
    assert!(bench.calls().is_empty());
}

#[test]
fn up_leaves_a_workspace_file_it_did_not_write() {
    let bench = Bench::new();
    fs::create_dir_all(bench.path("config/workspaces")).unwrap();
    bench.write("config/workspaces/audio.yaml", "version: 1\nname: audio\n");
    let output = bench.up();
    assert!(!output.status.success());
    assert!(text(&output.stderr).contains("was not written by `daudio up`"));
    assert_eq!(bench.workspace(), "version: 1\nname: audio\n");
    assert!(bench.calls().is_empty());
}

#[test]
fn up_never_touches_dreamer_yaml() {
    let bench = Bench::new();
    bench.write("config/dreamer.yaml", "theme: mine\n");
    assert!(bench.up().status.success());
    let settings = fs::read_to_string(bench.path("config/dreamer.yaml")).unwrap();
    assert_eq!(settings, "theme: mine\n");
    let mut written: Vec<_> = fs::read_dir(bench.path("config"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    written.sort();
    assert_eq!(written, ["dreamer.yaml", "workspaces"]);
}

#[test]
fn up_needs_a_projects_repository() {
    let bench = Bench::new();
    fs::remove_dir_all(bench.path("projects")).unwrap();
    let output = bench.up();
    assert!(!output.status.success());
    assert!(text(&output.stderr).contains("is not a projects repository"));
    assert!(bench.calls().is_empty());

    // A directory that is there, but is something else.
    fs::create_dir_all(bench.path("projects/thesis")).unwrap();
    let output = bench.up();
    assert!(!output.status.success());
    assert!(text(&output.stderr).contains("daudio projects init"));
    assert_eq!(bench.status()["running"], false);
}
