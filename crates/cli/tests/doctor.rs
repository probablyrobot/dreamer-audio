//! `daudio doctor` on machines made of stand-in programs: `PATH` holds only
//! a temporary directory of scripts, so nothing of the real machine is read.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

struct Machine {
    dir: TempDir,
}

impl Machine {
    /// A machine with everything, and a projects repository.
    fn complete() -> Self {
        let machine = Self {
            dir: TempDir::new().unwrap(),
        };
        fs::create_dir_all(machine.path("bin")).unwrap();
        fs::create_dir_all(machine.path("projects/.git")).unwrap();
        machine.program(
            "ngspice",
            "echo '******'; echo '** ngspice-47 : Circuit level simulation program'",
        );
        machine.program("dream", "echo 'dream 0.29.1'");
        machine.program("claude", "exit 0");
        machine.program(
            "git",
            r#"case "$1" in
  --version) echo 'git version 2.50.1' ;;
  -C) [ -d "$2/.git" ] ;;
esac"#,
        );
        machine.program(
            "rustup",
            "echo aarch64-apple-darwin; echo wasm32-unknown-unknown",
        );
        machine.program("wasm-bindgen", "echo 'wasm-bindgen 0.2.100'");
        machine
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn program(&self, name: &str, body: &str) {
        let path = self.path("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn remove(&self, name: &str) {
        fs::remove_file(self.path("bin").join(name)).unwrap();
    }

    fn doctor(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_daudio"))
            .arg("doctor")
            .args(arguments)
            .env_clear()
            .env("PATH", self.path("bin"))
            .env_remove("PARALLEL_API_KEY")
            .env_remove("EXA_API_KEY")
            .env_remove("OPENAI_API_KEY")
            .env_remove("BFL_API_KEY")
            .env("HOME", self.dir.path())
            .env("DAUDIO_CONFIG_DIR", self.path("config"))
            .env("DAUDIO_PROJECTS", self.path("projects"))
            .output()
            .unwrap()
    }

    fn json(&self) -> (bool, Value) {
        let output = self.doctor(&["--json"]);
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["ok"], output.status.success());
        (output.status.success(), report)
    }
}

fn check<'a>(report: &'a Value, name: &str) -> &'a Value {
    report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["name"] == name)
        .unwrap_or_else(|| panic!("no check named {name}"))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_complete_machine_passes() {
    let machine = Machine::complete();
    let output = machine.doctor(&[]);
    let printed = text(&output.stdout);
    assert!(output.status.success(), "{printed}");
    assert!(printed.contains("Nothing needed is missing."));
    assert!(!printed.contains("fix:"));

    let (ok, report) = machine.json();
    assert!(ok);
    let names: Vec<&str> = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|check| check["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "ngspice",
            "ngspice held",
            "dream",
            "harness",
            "git",
            "projects repository",
            "parts catalogue",
            "wasm32 target",
            "wasm-bindgen",
            "web search",
            "image models"
        ]
    );
    for check in report["checks"].as_array().unwrap() {
        assert_eq!(check["state"], "ok", "{check}");
        assert_eq!(check["fix"], Value::Null);
    }
    assert_eq!(check(&report, "ngspice")["found"], "47");
    assert_eq!(check(&report, "dream")["found"], "0.29.1");
    assert_eq!(check(&report, "git")["found"], "2.50.1");
}

#[test]
fn an_incomplete_machine_fails_with_a_list_and_the_same_as_data() {
    let machine = Machine::complete();
    machine.remove("ngspice");
    machine.remove("claude");
    machine.program("dream", "echo 'dream 0.17.0'");
    fs::remove_dir_all(machine.path("projects")).unwrap();

    let output = machine.doctor(&[]);
    assert_eq!(output.status.code(), Some(1));
    let printed = text(&output.stdout);
    assert!(
        printed.contains("4 needed thing(s) missing or too old."),
        "{printed}"
    );

    let (ok, report) = machine.json();
    assert!(!ok);
    let ngspice = check(&report, "ngspice");
    assert_eq!(ngspice["state"], "missing");
    let dream = check(&report, "dream");
    assert_eq!(dream["state"], "old");
    assert_eq!(dream["found"], "0.17.0");
    assert_eq!(dream["needs"], "0.18.2 or later");
    assert_eq!(dream["fix"], "dream update");
    let harness = check(&report, "harness");
    assert_eq!(harness["state"], "missing");
    let projects = check(&report, "projects repository");
    let wanted = machine.path("projects");
    assert_eq!(
        projects["fix"],
        format!("daudio projects init {}", wanted.display())
    );
    assert_eq!(check(&report, "git")["state"], "ok");

    // The text names every failed check with its fix; the data has the same.
    for name in ["ngspice", "dream", "harness", "projects repository"] {
        let fix = check(&report, name)["fix"].as_str().unwrap();
        assert!(printed.contains(name), "{printed}");
        assert!(printed.contains(&format!("fix: {fix}")), "{printed}");
    }
}

#[test]
fn a_projects_directory_inside_another_repository_is_not_one_of_its_own() {
    // The directory is in a work tree and has no `.git` itself: git, asked
    // there, answers for the repository that holds it.
    let machine = Machine::complete();
    fs::remove_dir(machine.path("projects/.git")).unwrap();
    fs::create_dir(machine.path(".git")).unwrap();
    machine.program(
        "git",
        r#"case "$1" in
  --version) echo 'git version 2.50.1' ;;
  *) exit 0 ;;
esac"#,
    );
    let (ok, report) = machine.json();
    assert!(!ok);
    let projects = check(&report, "projects repository");
    assert_eq!(projects["state"], "missing");
    assert!(
        projects["found"]
            .as_str()
            .unwrap()
            .contains("is not a git repository of its own"),
        "{projects}"
    );
    assert_eq!(
        projects["fix"],
        format!("git -C {} init", machine.path("projects").display())
    );
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_in_the_projects_is_reported() {
    let machine = Machine::complete();
    fs::create_dir_all(machine.path("projects/projects/amp")).unwrap();
    fs::write(machine.path("private.md"), "private\n").unwrap();
    std::os::unix::fs::symlink(
        machine.path("private.md"),
        machine.path("projects/projects/amp/notes.md"),
    )
    .unwrap();
    let (ok, report) = machine.json();
    assert!(!ok);
    let projects = check(&report, "projects repository");
    assert_eq!(projects["state"], "missing");
    assert!(
        projects["found"]
            .as_str()
            .unwrap()
            .contains("projects/amp/notes.md is a symbolic link"),
        "{projects}"
    );
    assert!(
        projects["fix"]
            .as_str()
            .unwrap()
            .contains("put the file itself where each link is")
    );
}

#[test]
fn an_old_ngspice_is_too_old() {
    let machine = Machine::complete();
    machine.program(
        "ngspice",
        "echo '** ngspice-42 : Circuit level simulation program'",
    );
    let (ok, report) = machine.json();
    assert!(!ok);
    let ngspice = check(&report, "ngspice");
    assert_eq!(ngspice["state"], "old");
    assert_eq!(ngspice["found"], "42");
    assert_eq!(ngspice["needs"], "47 or later");
    assert!(text(&machine.doctor(&[]).stdout).contains("too old: 42, needs 47 or later"));
}

#[test]
fn what_only_a_source_build_needs_does_not_fail_the_doctor() {
    let machine = Machine::complete();
    machine.remove("wasm-bindgen");
    machine.program("rustup", "echo aarch64-apple-darwin");
    let (ok, report) = machine.json();
    assert!(ok);
    for (name, fix) in [
        ("wasm32 target", "rustup target add wasm32-unknown-unknown"),
        ("wasm-bindgen", "cargo install wasm-bindgen-cli"),
    ] {
        let found = check(&report, name);
        assert_eq!(found["state"], "missing");
        assert_eq!(found["optional"], true);
        assert_eq!(found["fix"], fix);
    }
    let printed = text(&machine.doctor(&[]).stdout);
    assert!(printed.contains("missing (only to build from source)"));
    assert!(printed.contains("Nothing needed is missing."));
}

#[test]
fn a_projects_folder_that_is_not_a_repository_is_named() {
    let machine = Machine::complete();
    fs::remove_dir(machine.path("projects/.git")).unwrap();
    let (ok, report) = machine.json();
    assert!(!ok);
    let projects = check(&report, "projects repository");
    assert_eq!(projects["state"], "missing");
    assert_eq!(
        projects["fix"],
        format!("git -C {} init", machine.path("projects").display())
    );
}

#[test]
fn the_harness_checked_is_the_one_named() {
    let machine = Machine::complete();
    machine.remove("claude");
    machine.program("codex", "exit 0");
    let output = machine.doctor(&["--harness", "codex --full-auto", "--json"]);
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let harness = check(&report, "harness")["found"].as_str().unwrap();
    assert!(harness.starts_with("codex ("), "{harness}");
}
