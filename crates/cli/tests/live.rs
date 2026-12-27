//! `daudio live` with a backend the test starts, in a temporary home.
//! The native engine plays into nothing (`DAUDIO_LIVE_DEVICE=none`): no
//! sound is made, and the time its blocks take is real.

use std::fs;
use std::process::{Command, Stdio};
use std::time::Duration;

use tempfile::TempDir;

struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        let home = Self {
            dir: TempDir::new().unwrap(),
        };
        home.run(&["projects", "init"]).unwrap();
        for (project, circuit) in [
            ("tone", "live/tone-stack.json"),
            ("booster", "circuits/booster.json"),
        ] {
            home.run(&["projects", "new", project]).unwrap();
            let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
            fs::copy(
                format!("{fixtures}{circuit}"),
                home.dir.path().join(format!(
                    "Devel/dreamer-audio-projects/projects/{project}/circuit.json"
                )),
            )
            .unwrap();
        }
        home
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_daudio"));
        command
            .env("HOME", self.dir.path())
            .env("DAUDIO_CONFIG_DIR", self.dir.path().join("config"))
            .env("DAUDIO_RUNTIME_DIR", self.dir.path().join("run"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // No sound from a test: the engine keeps time for nothing.
            .env("DAUDIO_LIVE_DEVICE", "none")
            .env_remove("DAUDIO_LIVE_ENGINE")
            .env_remove("DAUDIO_PROJECTS")
            .env_remove("XDG_CONFIG_HOME");
        command
    }

    fn run(&self, arguments: &[&str]) -> Result<String, String> {
        let output = self.command().args(arguments).output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
        if output.status.success() {
            Ok(text(&output.stdout))
        } else {
            Err(text(&output.stderr))
        }
    }

    fn with_backend(&self, check: impl FnOnce()) {
        let mut serve = self
            .command()
            .arg("serve")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let ready = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            self.run(&["status"]).is_ok()
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert!(ready, "the backend did not start");
            check();
        }));
        let _ = self.run(&["stop"]);
        serve.wait().unwrap();
        result.unwrap();
    }

    /// The status, once it has what is waited for.
    fn status_with(&self, project: &str, wanted: &str) -> String {
        let mut last = String::new();
        for _ in 0..100 {
            last = self.run(&["live", "status", "--project", project]).unwrap();
            if last.contains(wanted) {
                return last;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the status never said `{wanted}`:\n{last}");
    }
}

fn ngspice() -> bool {
    let found = Command::new("ngspice")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
    }
    found
}

/// The tone stack is played by the native engine: started by the
/// command, heard to be playing with the time its blocks take, its knob
/// turned as it plays, stopped; and its process goes with the playing.
#[test]
fn the_native_engine_plays_the_tone_stack_and_says_how_long_a_block_takes() {
    let home = Home::new();
    home.with_backend(|| {
        assert_eq!(
            home.run(&["live", "--project", "tone"]).unwrap(),
            "tone: nothing has been asked to play live"
        );
        let started = home
            .run(&["live", "start", "--native", "--project", "tone"])
            .unwrap();
        assert!(
            started.starts_with("tone: asked to play sine 1kHz -10dBV by the native engine live"),
            "{started}"
        );
        let said = home.status_with("tone", "a block of 128 samples takes");
        assert!(
            said.contains("playing at 48000 Hz by native into nothing: no sound is made"),
            "{said}"
        );
        assert!(said.contains("us before it started"), "{said}");
        assert!(said.contains("no overruns"), "{said}");
        eprintln!("the native engine on this computer:\n{said}");
        // What the model is made of is said with it: a part with none
        // chosen is said to use its value as written.
        assert!(said.contains("  RV1, "), "{said}");
        assert!(said.contains("left out of every capacitor: "), "{said}");

        // A knob turned while it plays is a trial position, and the
        // engine goes on playing.
        let turned = home
            .run(&["live", "set", "RV1", "1", "--project", "tone"])
            .unwrap();
        assert!(turned.contains("RV1"), "{turned}");
        std::thread::sleep(Duration::from_millis(700));
        let after = home.status_with("tone", "a block of 128 samples takes");
        assert!(!after.contains("the native engine stopped"), "{after}");

        // A generator's own settings, and a signal that is none.
        let other = home
            .run(&[
                "live",
                "start",
                r#"{"wave": "sine", "frequency": "440Hz"}"#,
                "--native",
                "--project",
                "tone",
            ])
            .unwrap();
        assert!(other.contains("asked to play sine 440Hz"), "{other}");
        home.status_with("tone", "a block of 128 samples takes");
        let refused = home
            .run(&["live", "start", "loud", "--project", "tone"])
            .unwrap_err();
        assert!(refused.contains("`loud` is no signal"), "{refused}");

        let stopped = home.run(&["live", "stop", "--project", "tone"]).unwrap();
        assert!(
            stopped.starts_with("tone: stopped; it was sine 440Hz"),
            "{stopped}"
        );

        // Asked for in the pane instead, with no pane open: nothing
        // plays it, and that is said.
        home.run(&["live", "start", "--project", "tone"]).unwrap();
        let waiting = home.run(&["live", "status", "--project", "tone"]).unwrap();
        assert!(
            waiting.contains("no pane has said it plays it"),
            "{waiting}"
        );
        home.run(&["live", "stop", "--project", "tone"]).unwrap();

        // A circuit with a transistor is refused by its name.
        let transistor = home
            .run(&["live", "start", "--native", "--project", "booster"])
            .unwrap_err();
        assert!(
            transistor.contains("Q1 is a bipolar transistor"),
            "{transistor}"
        );

        if ngspice() {
            let held = home.run(&["live", "check", "--project", "tone"]).unwrap();
            assert!(
                held.contains("It meets the limit of 0.5 dB to 10 kHz everywhere."),
                "{held}"
            );
            assert_eq!(held.lines().count(), 16, "{held}");
        }
    });
}
