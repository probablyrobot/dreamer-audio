//! `daudio measure`: numbers about a circuit, kept by the backend, held
//! against the project's targets, and laid side by side.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

struct Home {
    dir: TempDir,
}

impl Home {
    /// A projects repository with one project, the overdrive.
    fn new() -> Self {
        let home = Self {
            dir: TempDir::new().unwrap(),
        };
        home.run(&["projects", "init"]).unwrap();
        home.run(&["projects", "new", "overdrive"]).unwrap();
        let fixture = format!(
            "{}/../../fixtures/circuits/overdrive.json",
            env!("CARGO_MANIFEST_DIR")
        );
        fs::copy(
            fixture,
            home.repository().join("projects/overdrive/circuit.json"),
        )
        .unwrap();
        home
    }

    fn repository(&self) -> PathBuf {
        self.dir.path().join("Devel/dreamer-audio-projects")
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_daudio"));
        command
            .env("HOME", self.dir.path())
            .env("DAUDIO_CONFIG_DIR", self.dir.path().join("config"))
            .env("DAUDIO_RUNTIME_DIR", self.dir.path().join("run"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("DAUDIO_PROJECTS")
            .env_remove("XDG_CONFIG_HOME");
        command
    }

    /// Whether it ended well, and what it printed.
    fn ran(&self, arguments: &[&str]) -> (bool, String, String) {
        let output = self.command().args(arguments).output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
        (
            output.status.success(),
            text(&output.stdout),
            text(&output.stderr),
        )
    }

    fn run(&self, arguments: &[&str]) -> Result<String, String> {
        let (fine, out, error) = self.ran(arguments);
        if fine { Ok(out) } else { Err(error) }
    }

    /// `daudio measure ...` on the overdrive.
    fn measure(&self, arguments: &[&str]) -> Result<String, String> {
        self.run(&[&["measure", "--project", "overdrive"], arguments].concat())
    }

    /// Runs `check` with a backend running, and stops it whatever happens.
    fn with_backend(&self, check: impl FnOnce()) {
        let mut serve = self
            .command()
            .arg("serve")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let ready = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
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

    /// Calls tools of `daudio mcp`, one after the other.
    fn tools(&self, calls: &[(&str, Value)]) -> Vec<Result<String, String>> {
        let mut child = self
            .command()
            .arg("mcp")
            .current_dir(self.repository())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut request = |id: usize, method: &str, params: Value| -> Value {
            writeln!(
                stdin,
                "{}",
                json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
            )
            .unwrap();
            stdin.flush().unwrap();
            let mut line = String::new();
            stdout.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line}"))
        };
        request(
            0,
            "initialize",
            json!({ "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": { "name": "test", "version": "0" } }),
        );
        let answers = calls
            .iter()
            .enumerate()
            .map(|(id, (name, arguments))| {
                let answer = request(
                    id + 1,
                    "tools/call",
                    json!({ "name": name, "arguments": arguments }),
                );
                let result = &answer["result"];
                let text = result["content"][0]["text"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{answer}"))
                    .to_owned();
                if result["isError"] == true {
                    Err(text)
                } else {
                    Ok(text)
                }
            })
            .collect();
        drop(stdin);
        assert!(child.wait().unwrap().success());
        answers
    }
}

/// Whether there is an ngspice to run.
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

/// The number a line of a measurement gives: `  gain: 27.3 dB` is 27.3.
fn number(text: &str, quantity: &str) -> f64 {
    let start = format!("  {quantity}: ");
    text.lines()
        .find_map(|line| line.strip_prefix(&start))
        .and_then(|rest| rest.split(' ').next())
        .and_then(|number| number.parse().ok())
        .unwrap_or_else(|| panic!("no {quantity} in:\n{text}"))
}

#[test]
fn what_can_be_measured_is_listed_and_what_cannot_be_asked_is_said() {
    let home = Home::new();
    let listed = home.run(&["measure", "what"]).unwrap();
    assert!(
        listed.starts_with("gain (dB): the gain from the input to the output"),
        "{listed}"
    );
    assert!(listed.contains("\ndissipation.NAME (W): "), "{listed}");
    assert_eq!(
        home.measure(&["history"]).unwrap(),
        "overdrive: nothing has been measured and kept yet: `daudio measure` with the backend \
         running"
    );
    assert_eq!(
        home.measure(&["targets"]).unwrap(),
        "overdrive: no targets yet: `daudio measure target gain gain --is 20dB --within 1dB`"
    );
    for (arguments, said) in [
        (
            &["run", "loudness"][..],
            "`loudness` is not something that is measured",
        ),
        (&["run", "--frequency", "fast"], "`frequency` is `fast`"),
        (&["run", "--control", "RV1"], "is not a control's setting"),
        (&["run", "--load", "8"], "`--load` is JSON"),
        (&["target", "x", "gain"], "say what it should be"),
        (
            &["target", "x", "gain", "--is", "20dB"],
            "`is` needs `within`",
        ),
        (
            &["target", "x", "dissipation", "--under", "1W"],
            "say which, like `dissipation.Q1`",
        ),
        (&["untarget", "x"], "there is no target `x`"),
        (&["compare"], "say what to compare"),
        (&["compare", "#1", "now"], "overdrive has no entry #1"),
    ] {
        let refused = home.measure(arguments).unwrap_err();
        assert!(refused.contains(said), "{arguments:?}: {refused}");
    }
    assert!(
        !home
            .repository()
            .join("projects/overdrive/targets.json")
            .exists()
    );
}

#[test]
fn a_circuit_is_measured_kept_changed_compared_and_held_to_its_targets() {
    if !ngspice() {
        return;
    }
    let home = Home::new();

    // Without the backend it is measured all the same, and not kept.
    let alone = home.measure(&["run", "gain", "thd"]).unwrap();
    let lines: Vec<&str> = alone.lines().collect();
    assert!(lines[0].starts_with("overdrive: circuit "), "{alone}");
    assert!(
        lines[0].ends_with(" and changed since: 1.00 kHz, 100 mV peak"),
        "{alone}"
    );
    assert!(
        lines[1].starts_with("  gain: ") && lines[2].starts_with("  thd: "),
        "{alone}"
    );
    // What went in was left to the circuit, so it is said, and whose
    // figure it is: the overdrive's input states no level.
    assert_eq!(
        lines[3],
        "  input_level: 100 mV (ours, about what a guitar's pickup gives: neither the circuit's \
         input nor the conditions state a level)",
        "{alone}"
    );
    assert!(
        lines[4].starts_with("not kept: the backend is not running"),
        "{alone}"
    );
    let gain = number(&alone, "gain");
    assert!(
        home.measure(&["history"])
            .unwrap()
            .contains("nothing has been measured")
    );

    home.with_backend(|| {
        // Kept, as the first entry; the numbers are the same.
        let kept = home.measure(&["run", "gain", "thd", "clipping"]).unwrap();
        assert!(kept.starts_with("overdrive: #1 circuit "), "{kept}");
        assert!(!kept.contains("not kept"), "{kept}");
        assert_eq!(number(&kept, "gain"), gain);
        // Again is the same entry.
        assert_eq!(
            home.measure(&["run", "gain", "thd", "clipping"]).unwrap(),
            kept
        );

        // Targets: what the circuit should be.
        assert_eq!(
            home.measure(&[
                "target",
                "gain",
                "gain",
                "--is",
                &format!("{gain}dB"),
                "--within",
                "1dB"
            ])
            .unwrap(),
            format!("overdrive: gain is gain {gain:.1} dB ± 1.0 dB")
        );
        home.measure(&["target", "drive", "thd", "--over", "1%"])
            .unwrap();
        home.measure(&["target", "quiet", "noise", "--under", "1mV"])
            .unwrap();
        // At a power it cannot give: said, and neither met nor missed.
        home.measure(&[
            "target",
            "clean at 1 W",
            "thd",
            "--under",
            "0.1%",
            "--power",
            "1W",
        ])
        .unwrap();
        let listed = home.measure(&["targets"]).unwrap();
        assert_eq!(
            listed.lines().nth(4).unwrap(),
            "  clean at 1 W: thd under 0.100 %, 1.00 kHz, 1.00 W into the load"
        );
        let (fine, checked, _) = home.ran(&["measure", "--project", "overdrive", "check"]);
        let lines: Vec<&str> = checked.lines().collect();
        assert!(fine, "{checked}");
        assert_eq!(lines[0], "overdrive:");
        assert!(lines[1].starts_with("  pass  gain: "), "{checked}");
        assert!(lines[2].starts_with("  pass  drive: "), "{checked}");
        assert!(lines[3].starts_with("  pass  quiet: "), "{checked}");
        assert!(
            lines[4].starts_with(
                "  not measured  clean at 1 W: the circuit does not give 1.00 W into its load of "
            ),
            "{checked}"
        );
        assert_eq!(lines[5], "3 of 4 met, 1 not measured");
        home.measure(&["untarget", "clean at 1 W"]).unwrap();
        // The tool says what the command says.
        let said = home.tools(&[
            ("measure_check", json!({ "project": "overdrive" })),
            ("measure_targets", json!({ "project": "overdrive" })),
            (
                "measure",
                json!({ "project": "overdrive", "quantities": ["gain", "thd", "clipping"] }),
            ),
            (
                "measure",
                json!({ "project": "overdrive", "conditions": { "level": "1V", "power": "1W" } }),
            ),
        ]);
        let (_, checked, _) = home.ran(&["measure", "--project", "overdrive", "check"]);
        assert_eq!(said[0].as_deref().unwrap().trim_end(), checked);
        assert_eq!(
            said[1].as_deref().unwrap().trim_end(),
            home.measure(&["targets"]).unwrap()
        );
        assert_eq!(said[2].as_deref().unwrap().trim_end(), kept);
        assert!(
            said[3].as_ref().unwrap_err().contains("give one of them"),
            "{:?}",
            said[3]
        );

        // Committed, then changed: the gain control's resistor.
        home.run(&["projects", "commit", "overdrive"]).unwrap();
        let turned = home
            .measure(&["compare", "--against", "RV1=0.2", "--only", "gain"])
            .unwrap();
        let lines: Vec<&str> = turned.lines().collect();
        assert!(
            lines[1].starts_with("A: #1 circuit ") && !lines[1].contains("changed since"),
            "{turned}"
        );
        assert!(
            lines[2].ends_with("1.00 kHz, 100 mV peak, RV1 at 0.2"),
            "{turned}"
        );
        assert!(
            lines[4].starts_with("gain  ") && lines[4].ends_with(" dB"),
            "{turned}"
        );
        assert_eq!(lines.len(), 5, "{turned}");

        home.run(&[
            "circuit",
            "--project",
            "overdrive",
            "set",
            "R4",
            "value",
            "22k",
        ])
        .unwrap();
        let (fine, checked, _) = home.ran(&["measure", "--project", "overdrive", "check"]);
        let changed = number(&home.measure(&["run", "gain"]).unwrap(), "gain");
        assert!((changed - gain).abs() > 0.2, "{changed} against {gain}");
        // Still within a decibel of what was wanted, so still met.
        assert!(fine && checked.ends_with("3 of 3 met"), "{checked}");

        // Before against after: the commit against the circuit now.
        let compared = home
            .measure(&["compare", "HEAD", "now", "--only", "gain"])
            .unwrap();
        let lines: Vec<&str> = compared.lines().collect();
        assert!(lines[1].starts_with("A: #1 circuit "), "{compared}");
        assert!(lines[2].contains(" and changed since, "), "{compared}");
        let cells: Vec<&str> = lines[4].split_whitespace().collect();
        assert_eq!(cells[0], "gain");
        assert_eq!(
            cells[1].parse::<f64>().unwrap(),
            (gain * 10.0).round() / 10.0
        );
        assert_eq!(
            cells[3].parse::<f64>().unwrap(),
            (changed * 10.0).round() / 10.0
        );
        assert_eq!(cells.last(), Some(&"dB"));
        // The same by their places in the history, from the tool.
        let said = home.tools(&[
            (
                "measure_history",
                json!({ "project": "overdrive", "quantities": ["gain"] }),
            ),
            (
                "measure_compare",
                json!({ "project": "overdrive", "a": "HEAD", "quantities": ["gain"] }),
            ),
        ]);
        let history = said[0].as_deref().unwrap();
        assert_eq!(
            history.trim_end(),
            home.measure(&["history", "gain"]).unwrap()
        );
        let entries: Vec<&str> = history
            .lines()
            .filter(|line| line.starts_with('#'))
            .collect();
        assert_eq!(entries.len(), 3, "{history}");
        assert!(
            entries[0].starts_with("#1 ") && entries[2].contains("changed since"),
            "{history}"
        );
        assert_eq!(said[1].as_deref().unwrap().trim_end(), compared);

        // A target the change broke fails the check, and the command.
        home.measure(&[
            "target",
            "gain",
            "gain",
            "--is",
            &format!("{gain}dB"),
            "--within",
            "0.1dB",
        ])
        .unwrap();
        let (fine, checked, _) = home.ran(&["measure", "--project", "overdrive", "check"]);
        assert!(!fine, "{checked}");
        assert!(checked.contains("  FAIL  gain: "), "{checked}");
        assert!(checked.ends_with("2 of 3 met"), "{checked}");
    });

    // The history is read without the backend, and the targets are a
    // file of the project.
    let history = home.measure(&["history", "gain"]).unwrap();
    assert_eq!(
        history.lines().filter(|line| line.starts_with('#')).count(),
        3,
        "{history}"
    );
    let targets: Value = serde_json::from_str(
        &fs::read_to_string(home.repository().join("projects/overdrive/targets.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(targets["version"], 1);
    assert_eq!(targets["targets"].as_array().unwrap().len(), 3);
    assert_eq!(targets["targets"][0]["within"], "0.1dB");
}
