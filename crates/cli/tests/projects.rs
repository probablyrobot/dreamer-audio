//! `daudio projects` in temporary directories: the home directory, the
//! settings and git's configuration are all the test's own.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use tempfile::TempDir;

struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        Self {
            dir: TempDir::new().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_daudio"));
        command
            .env("HOME", self.dir.path())
            .env("DAUDIO_CONFIG_DIR", self.path("config"))
            .env("DAUDIO_RUNTIME_DIR", self.path("run"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("DAUDIO_PROJECTS")
            .env_remove("XDG_CONFIG_HOME");
        command
    }

    fn daudio(&self, arguments: &[&str]) -> Output {
        self.command().args(arguments).output().unwrap()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn init_with_no_directory_makes_the_default_one() {
    let home = Home::new();
    let output = home.daudio(&["projects", "init"]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let root = home.path("Devel/dreamer-audio-projects");
    assert!(root.join("daudio.toml").is_file());
    assert!(root.join(".git").is_dir());
    assert!(text(&output.stdout).contains("made the projects repository"));
    // The default needs no settings file to be found again.
    assert!(!home.path("config").exists());

    let again = home.daudio(&["projects", "init"]);
    assert!(again.status.success());
    assert!(text(&again.stdout).contains("nothing was changed"));
}

#[test]
fn init_somewhere_else_is_recorded_and_then_found() {
    let home = Home::new();
    let root = home.path("circuits");
    let output = home.daudio(&["projects", "init", root.to_str().unwrap()]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let settings = fs::read_to_string(home.path("config/settings.toml")).unwrap();
    assert_eq!(settings, format!("projects = \"{}\"\n", root.display()));

    // Every command now means that repository.
    let status = home.daudio(&["status"]);
    assert!(text(&status.stdout).contains(&format!("not running for {}", root.display())));
    // The environment still wins over the file.
    let other = home
        .command()
        .args(["status"])
        .env("DAUDIO_PROJECTS", home.path("other"))
        .output()
        .unwrap();
    assert!(text(&other.stdout).contains("/other"));
}

#[test]
fn init_leaves_an_existing_settings_file_alone() {
    let home = Home::new();
    fs::create_dir_all(home.path("config")).unwrap();
    fs::write(home.path("config/settings.toml"), "projects = \"~/mine\"\n").unwrap();
    let root = home.path("circuits");
    let output = home.daudio(&["projects", "init", root.to_str().unwrap()]);
    assert!(output.status.success());
    assert!(text(&output.stdout).contains("to use it, set `projects`"));
    assert_eq!(
        fs::read_to_string(home.path("config/settings.toml")).unwrap(),
        "projects = \"~/mine\"\n"
    );
    // `~` in the settings file is the home directory.
    let status = home.daudio(&["status"]);
    let expected = format!("not running for {}", home.path("mine").display());
    assert!(
        text(&status.stdout).contains(&expected),
        "{}",
        text(&status.stdout)
    );
}

#[test]
fn init_refuses_a_directory_that_is_something_else() {
    let home = Home::new();
    fs::create_dir_all(home.path("thesis")).unwrap();
    fs::write(home.path("thesis/chapter.tex"), "x").unwrap();
    let output = home.daudio(&["projects", "init", home.path("thesis").to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(text(&output.stderr).contains("is left as it is"));
    assert!(!home.path("thesis/.git").exists());
    assert!(!home.path("config").exists());
}

#[test]
fn a_settings_file_with_a_typo_is_an_error_that_names_it() {
    let home = Home::new();
    fs::create_dir_all(home.path("config")).unwrap();
    fs::write(home.path("config/settings.toml"), "project = \"~/mine\"\n").unwrap();
    let output = home.daudio(&["status"]);
    assert!(!output.status.success());
    let message = text(&output.stderr);
    assert!(message.contains("settings.toml"), "{message}");
    assert!(message.contains("unknown field `project`"), "{message}");
}
