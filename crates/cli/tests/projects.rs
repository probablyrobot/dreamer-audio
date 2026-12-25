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
    assert!(text(&again.stdout).contains("nothing in it was changed"));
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

impl Home {
    /// Runs `daudio projects ARGUMENTS` and returns what it printed, or
    /// what it said when it failed.
    fn projects(&self, arguments: &[&str]) -> Result<String, String> {
        let output = self
            .command()
            .arg("projects")
            .args(arguments)
            .output()
            .unwrap();
        if output.status.success() {
            Ok(text(&output.stdout).trim_end().to_owned())
        } else {
            Err(text(&output.stderr).trim_end().to_owned())
        }
    }
}

#[test]
fn the_commands_work_on_disk_when_no_backend_runs() {
    let home = Home::new();
    home.projects(&["init"]).unwrap();
    let root = home.path("Devel/dreamer-audio-projects");

    assert!(
        home.projects(&["list"])
            .unwrap()
            .contains("no projects yet")
    );
    assert_eq!(
        home.projects(&["new", "fuzz", "--folder", "pedals"])
            .unwrap(),
        "pedals/fuzz"
    );
    assert_eq!(home.projects(&["new", "amp"]).unwrap(), "amp");
    assert_eq!(home.projects(&["mkdir", "amps/tube"]).unwrap(), "amps/tube");
    assert_eq!(
        home.projects(&["move", "amp", "amps/tube/"]).unwrap(),
        "amps/tube/amp"
    );
    assert_eq!(
        home.projects(&["rename", "amps/tube/amp", "5F2-A"])
            .unwrap(),
        "amps/tube/5F2-A"
    );
    assert_eq!(
        home.projects(&["duplicate", "pedals/fuzz"]).unwrap(),
        "pedals/fuzz copy"
    );
    assert_eq!(
        home.projects(&["new", "octave", "--from", "pedals/fuzz", "--folder", "/"])
            .unwrap(),
        "octave"
    );
    assert_eq!(
        home.projects(&["move", "pedals/fuzz copy", "/"]).unwrap(),
        "fuzz copy"
    );
    assert_eq!(
        home.projects(&["list"]).unwrap(),
        "  amps/\n    tube/\n      5F2-A\n  pedals/\n    fuzz\n  fuzz copy\n  octave"
    );
    assert!(root.join("projects/amps/tube/5F2-A/circuit.json").is_file());

    let deleted = home.projects(&["delete", "fuzz copy"]).unwrap();
    let trash = deleted.strip_prefix("moved to ").unwrap();
    assert!(std::path::Path::new(trash).join("circuit.json").is_file());
    assert!(trash.starts_with(root.join(".trash").to_str().unwrap()));

    let listed: serde_json::Value =
        serde_json::from_str(&home.projects(&["list", "--json"]).unwrap()).unwrap();
    assert_eq!(
        listed["tree"][0]["children"][0]["children"][0]["path"],
        "amps/tube/5F2-A"
    );

    // Errors say what is wrong, in words.
    assert_eq!(
        home.projects(&["new", "fuzz", "--folder", "pedals"])
            .unwrap_err(),
        "daudio: `pedals/fuzz` already exists"
    );
    assert!(
        home.projects(&["new", "a/b"])
            .unwrap_err()
            .contains("cannot contain `/`")
    );
    assert!(
        home.projects(&["rename", "nope", "x"])
            .unwrap_err()
            .contains("nothing at `nope`")
    );
    assert!(home.projects(&["delete", "../outside"]).is_err());
    assert!(
        home.projects(&["new", "x", "--template", "nope"])
            .unwrap_err()
            .contains("no template named `nope`")
    );
    assert!(
        home.projects(&["select", "octave"])
            .unwrap_err()
            .contains("is not running")
    );
}

#[test]
fn the_commands_go_through_a_running_backend() {
    let home = Home::new();
    home.projects(&["init"]).unwrap();
    home.projects(&["new", "fuzz", "--folder", "pedals"])
        .unwrap();
    let mut serve = home
        .command()
        .arg("serve")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let ready = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        home.daudio(&["status"]).status.success()
    });
    let check = || -> Result<(), String> {
        assert!(ready, "the backend did not start");
        assert_eq!(
            home.projects(&["select", "pedals/fuzz"])?,
            "selected pedals/fuzz"
        );
        assert_eq!(home.projects(&["list"])?, "  pedals/\n*   fuzz");
        // The backend's selection follows a rename made from the command line.
        assert_eq!(
            home.projects(&["rename", "pedals", "stompboxes"])?,
            "stompboxes"
        );
        assert_eq!(home.projects(&["list"])?, "  stompboxes/\n*   fuzz");
        assert_eq!(
            home.projects(&["new", "fuzz", "--folder", "stompboxes"])
                .unwrap_err(),
            "daudio: `stompboxes/fuzz` already exists"
        );
        assert!(
            home.projects(&["select", "stompboxes"])
                .unwrap_err()
                .contains("is a folder")
        );
        // `show` points the canvas at a piece of the selected circuit.
        let run = |arguments: &[&str]| {
            let output = home.daudio(arguments);
            (
                output.status.success(),
                text(&output.stdout).trim().to_owned(),
                text(&output.stderr).trim().to_owned(),
            )
        };
        let booster = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/circuits/booster.json"
        );
        let circuit =
            home.path("Devel/dreamer-audio-projects/projects/stompboxes/fuzz/circuit.json");
        fs::copy(booster, circuit).unwrap();
        assert_eq!(run(&["show", "Q1"]).1, "showing component Q1");
        assert_eq!(run(&["show", "volume"]).1, "showing stage out");
        assert_eq!(run(&["show", "vcc"]).1, "showing net vcc");
        let (ok, _, error) = run(&["show", "Q9"]);
        assert!(!ok);
        assert_eq!(
            error,
            "daudio: there is no component, stage, net, port or probe `Q9` in `stompboxes/fuzz`"
        );
        let (ok, url, _) = run(&["url", "circuit"]);
        assert!(ok && url.starts_with("http://localhost:") && url.contains("/circuit#token="));

        assert_eq!(home.projects(&["select", "--none"])?, "selected nothing");
        assert_eq!(home.projects(&["list"])?, "  stompboxes/\n    fuzz");
        assert_eq!(run(&["show", "Q1"]).2, "daudio: no project is selected");
        Ok(())
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    home.daudio(&["stop"]);
    serve.wait().unwrap();
    result.unwrap().unwrap();
}

#[test]
fn the_commands_need_a_projects_repository() {
    let home = Home::new();
    let error = home.projects(&["list"]).unwrap_err();
    assert!(error.contains("is not a projects repository"), "{error}");
    assert!(error.contains("daudio projects init"), "{error}");
}

#[test]
fn status_commit_remote_and_sync_from_the_command_line() {
    let home = Home::new();
    home.projects(&["init"]).unwrap();
    let remote = home.path("remote.git");
    fs::create_dir(&remote).unwrap();
    let made = Command::new("git")
        .args(["init", "--quiet", "--bare", "--initial-branch=main"])
        .arg(&remote)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(made.success());

    assert_eq!(
        home.projects(&["status"]).unwrap(),
        "on main, no remote set\nnothing changed since the last commit"
    );
    assert!(
        home.projects(&["sync"])
            .unwrap_err()
            .contains("no remote is set")
    );
    assert!(
        home.projects(&["remote"])
            .unwrap()
            .contains("no remote set")
    );
    home.projects(&["remote", remote.to_str().unwrap()])
        .unwrap();
    assert_eq!(
        home.projects(&["remote"]).unwrap(),
        remote.to_str().unwrap()
    );
    assert_eq!(
        home.projects(&["sync"]).unwrap(),
        "gave 1 commit(s) to the remote"
    );

    home.projects(&["new", "fuzz", "--folder", "pedals"])
        .unwrap();
    home.projects(&["new", "amp"]).unwrap();
    let status = home.projects(&["status"]).unwrap();
    assert!(
        status.starts_with("on main, 0 ahead and 0 behind"),
        "{status}"
    );
    assert!(
        status.contains("amp: new\n  new      analysis.json"),
        "{status}"
    );
    assert!(status.contains("pedals/fuzz: new"), "{status}");

    let committed = home.projects(&["commit", "pedals/fuzz"]).unwrap();
    assert!(committed.ends_with(" Add pedals/fuzz"), "{committed}");
    let committed = home.projects(&["commit", "-m", "The amp"]).unwrap();
    assert!(committed.ends_with(" The amp"), "{committed}");
    assert_eq!(home.projects(&["commit"]).unwrap(), "nothing to commit");
    assert_eq!(
        home.projects(&["sync"]).unwrap(),
        "gave 2 commit(s) to the remote"
    );
    assert_eq!(
        home.projects(&["sync"]).unwrap(),
        "already in step with the remote"
    );

    let status: serde_json::Value =
        serde_json::from_str(&home.projects(&["status", "--json"]).unwrap()).unwrap();
    assert_eq!(
        status["distance"],
        serde_json::json!({ "ahead": 0, "behind": 0 })
    );
    assert_eq!(status["changes"], serde_json::json!([]));
}

impl Home {
    /// Runs git in the default projects repository, with `daudio` on its
    /// path as it is for a user who installed it.
    fn git(&self, arguments: &[&str]) -> String {
        let bin = std::path::Path::new(env!("CARGO_BIN_EXE_daudio"))
            .parent()
            .unwrap();
        let path = std::env::join_paths(
            std::iter::once(bin.to_owned())
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let output = Command::new("git")
            .args(arguments)
            .current_dir(self.path("Devel/dreamer-audio-projects"))
            .env("PATH", path)
            .env("HOME", self.dir.path())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output.stderr));
        text(&output.stdout)
    }

    /// Runs `work` with the backend serving the default repository.
    fn while_serving(&self, work: impl FnOnce()) {
        let mut serve = self
            .command()
            .arg("serve")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let ready = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            self.daudio(&["status"]).status.success()
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        self.daudio(&["stop"]);
        serve.wait().unwrap();
        assert!(ready, "the backend did not start");
        result.unwrap();
    }
}

#[test]
fn git_diff_shows_the_database_as_text() {
    let home = Home::new();
    home.projects(&["init"]).unwrap();
    assert_eq!(
        home.git(&["config", "--local", "diff.daudio-sqlite.textconv"])
            .trim(),
        "daudio projects dump"
    );
    assert!(
        home.git(&["check-attr", "diff", "bench.sqlite"])
            .contains("diff: daudio-sqlite")
    );

    home.projects(&["new", "fuzz", "--folder", "pedals"])
        .unwrap();
    home.while_serving(|| {
        let found = home.projects(&["search", "fuz"]).unwrap();
        assert!(found.starts_with("pedals/fuzz\n"), "{found}");
        assert_eq!(
            home.projects(&["search", "nothing", "here"]).unwrap(),
            "nothing found"
        );
    });
    let root = home.path("Devel/dreamer-audio-projects");
    assert!(root.join("bench.sqlite").is_file());
    assert!(!root.join("bench.sqlite-journal").exists());
    home.projects(&["commit"]).unwrap();
    assert_eq!(home.git(&["status", "--porcelain"]), "");

    // A second run changes nothing, so git sees nothing.
    home.while_serving(|| {});
    assert_eq!(home.git(&["status", "--porcelain"]), "");

    // A changed row is shown as a changed line of text.
    home.while_serving(|| {
        home.projects(&["rename", "pedals/fuzz", "octave"]).unwrap();
    });
    let diff = home.git(&["diff", "--", "bench.sqlite"]);
    assert!(!diff.contains("Binary files"), "{diff}");
    assert!(
        diff.contains("\n-INSERT INTO \"search\" VALUES('pedals/fuzz', 'fuzz', "),
        "{diff}"
    );
    assert!(
        diff.contains("\n+INSERT INTO \"search\" VALUES('pedals/octave', 'octave', "),
        "{diff}"
    );

    // The dump is also there to read, and reading changes nothing.
    let before = fs::read(root.join("bench.sqlite")).unwrap();
    let dump = home.projects(&["dump"]).unwrap();
    assert!(
        dump.starts_with(&format!(
            "-- dreamer-audio database, schema {}\n",
            daudio_server::db::Database::SCHEMA
        )),
        "{dump}"
    );
    assert_eq!(fs::read(root.join("bench.sqlite")).unwrap(), before);
    assert!(
        home.projects(&["search", "x"])
            .unwrap_err()
            .contains("is not running")
    );
}

#[test]
fn init_on_a_clone_sets_the_diff_for_it() {
    let home = Home::new();
    home.projects(&["init"]).unwrap();
    home.git(&["clone", "--quiet", ".", "../clone"]);
    let clone = home.path("Devel/clone");
    let out = home.projects(&["init", clone.to_str().unwrap()]).unwrap();
    assert!(out.contains("is a projects repository already"), "{out}");
    let config = fs::read_to_string(clone.join(".git/config")).unwrap();
    assert!(
        config.contains("textconv = daudio projects dump"),
        "{config}"
    );
}
