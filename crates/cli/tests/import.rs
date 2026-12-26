//! `daudio import spice` and `import_spice`: a netlist becomes a
//! project's circuit through the same writers as everything else, the
//! file is kept beside it, and what the file defines goes into the
//! library. That last runs each model, which needs ngspice: it is skipped
//! with a note where there is none, except under
//! `DAUDIO_SIM_TESTS=required`.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

struct Home {
    dir: TempDir,
    /// The ngspice to run, if not the computer's.
    ngspice: Option<PathBuf>,
}

impl Home {
    /// A projects repository with empty projects of these names.
    fn with(projects: &[&str]) -> Self {
        let home = Self {
            dir: TempDir::new().unwrap(),
            ngspice: None,
        };
        home.run(&["projects", "init"]).unwrap();
        for project in projects {
            home.run(&["projects", "new", project]).unwrap();
        }
        home
    }

    fn project(&self, name: &str) -> PathBuf {
        self.dir
            .path()
            .join("Devel/dreamer-audio-projects/projects")
            .join(name)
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
            .env_remove("DAUDIO_NGSPICE")
            .env_remove("XDG_CONFIG_HOME");
        if let Some(ngspice) = &self.ngspice {
            command.env("DAUDIO_NGSPICE", ngspice);
        }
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

    /// Calls tools of `daudio mcp`, one after the other: what each said,
    /// or what it said when it failed.
    fn tools(&self, calls: &[(&str, Value)]) -> Vec<Result<String, String>> {
        let mut child = self
            .command()
            .arg("mcp")
            .current_dir(self.dir.path().join("Devel/dreamer-audio-projects"))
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

/// What a tool said, either way, to compare with text.
fn both(said: &Result<String, String>) -> Result<&str, &str> {
    said.as_ref().map(String::as_str).map_err(String::as_str)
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

fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn a_netlist_becomes_a_projects_circuit_and_is_kept_beside_it() {
    let home = Home::with(&["pedal", "other"]);
    let file = fixture("spice/overdrive.cir");
    let circuit = || fs::read_to_string(home.project("pedal").join("circuit.json")).unwrap();
    let empty = circuit();

    // Tried first: what would be made is said, and nothing is.
    let tried = home
        .run(&["import", "spice", &file, "--project", "pedal", "--dry-run"])
        .unwrap();
    assert!(
        tried.starts_with(
            "pedal: would read Overdrive pedal from overdrive.cir\n38 components, 5 stages, 3 \
             controls, 3 ports\ntaken:\n  RDRIVE is the potentiometer RV1, 500k: "
        ),
        "{tried}"
    );
    assert!(tried.ends_with("\nnothing was made"), "{tried}");
    assert_eq!(circuit(), empty);
    assert!(!home.project("pedal").join("refs").exists());

    let said = home
        .run(&["import", "spice", &file, "--project", "pedal"])
        .unwrap();
    assert!(
        said.starts_with(
            "pedal: read Overdrive pedal from overdrive.cir\n38 components, 5 stages, 3 \
             controls, 3 ports\n"
        ),
        "{said}"
    );
    assert!(
        said.contains("\ncalled here:\n  CB1 = C10, CS1 = C11, CLOAD = C12, RB1 = R14, "),
        "{said}"
    );
    assert!(said.contains("RTONEA RTONEB = RV2"), "{said}");
    assert!(
        said.ends_with("\nno problems; look at it with `daudio circuit lint` and a picture"),
        "{said}"
    );
    // The circuit is there, whole and drawn.
    assert_eq!(
        home.run(&["circuit", "check", "--project", "pedal"])
            .unwrap(),
        "pedal: ok"
    );
    assert_eq!(
        home.run(&["circuit", "lint", "--project", "pedal"])
            .unwrap(),
        "pedal: reads well"
    );
    let made: Value = serde_json::from_str(&circuit()).unwrap();
    assert_eq!(made["name"], "Overdrive pedal");
    assert_eq!(made["components"].as_array().unwrap().len(), 38);
    // The file is kept, byte for byte, as a reference of the project
    // that says it had no address.
    let kept = said
        .lines()
        .find_map(|line| line.strip_prefix("the file is kept as "))
        .unwrap();
    assert_eq!(
        fs::read(home.project("pedal").join(kept)).unwrap(),
        fs::read(&file).unwrap()
    );
    let listed = home.run(&["ref", "list", "--project", "pedal"]).unwrap();
    assert!(listed.contains("file:overdrive.cir"), "{listed}");
    assert!(listed.contains("Overdrive pedal"), "{listed}");

    // A project that has a circuit takes no other.
    assert_eq!(
        home.run(&["import", "spice", &file, "--project", "pedal"])
            .unwrap_err(),
        "daudio: `pedal` already has a circuit of 38 components: a file is brought into a \
         project that has none (`daudio projects new NAME`)"
    );
    // Where it came from is an address, or is not said.
    assert_eq!(
        home.run(&[
            "import",
            "spice",
            &file,
            "--project",
            "other",
            "--source",
            "a forum"
        ])
        .unwrap_err(),
        "daudio: `a forum` is not an address: where a file came from begins https:// and has \
         no spaces"
    );
    assert_eq!(
        home.run(&[
            "import",
            "spice",
            &file,
            "--project",
            "other",
            "--as",
            "TL072"
        ])
        .unwrap_err(),
        "daudio: `TL072` does not say a model's kind: write it as TL072=opamp"
    );
    // With its address it is recorded under it.
    let said = home
        .run(&[
            "import",
            "spice",
            &file,
            "--project",
            "other",
            "--source",
            "https://example.org/overdrive.cir",
            "--name",
            "Screamer",
            "--json",
        ])
        .unwrap();
    let answer: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(answer["name"], "Screamer");
    assert_eq!(answer["made"], true);
    assert_eq!(answer["problems"], json!([]));
    let listed = home.run(&["ref", "list", "--project", "other"]).unwrap();
    assert!(
        listed.contains("https://example.org/overdrive.cir"),
        "{listed}"
    );
}

#[test]
fn what_a_netlist_defines_goes_into_the_library_and_what_it_leaves_is_said() {
    let home = Home::with(&["amp", "second"]);
    let file = fixture("import/mixed.cir");

    // Without the backend the library cannot be written: the circuit is
    // made all the same, and what was not done is said. A circuit that is
    // left unfinished is a failure to a script that asks.
    let output = home
        .command()
        .args(["import", "spice", &file, "--project", "amp"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(
        said.starts_with(
            "amp: read A small amplifier, to try the reader from mixed.cir\n15 components, 1 \
             stage, 1 control, 4 ports\n"
        ),
        "{said}"
    );
    assert!(
        said.contains("\nleft out:\n  line 5: `.include \"models/vendor.lib\"` is not followed"),
        "{said}"
    );
    assert!(
        said.contains(
            "\nto find:\n  1N4148 is named and is neither in the file nor in the library"
        ),
        "{said}"
    );
    assert!(
        said.contains(
            "\nmodels:\n  DX was not brought into the library: the backend is not running"
        ),
        "{said}"
    );
    assert!(
        said.contains("\nproblem: nets.tap: only L1.2 is on it"),
        "{said}"
    );
    assert!(said.contains("\nthe file is kept as refs/"), "{said}");

    if !ngspice() {
        return;
    }
    // With it, each model the file defines is run and taken, with where
    // it came from; the tool does what the command does.
    home.with_backend(|| {
        let answers = home.tools(&[
            (
                "import_spice",
                json!({ "project": "second", "file": file, "kinds": { "BC999": "npn" },
                        "output": "c" }),
            ),
            ("models_list", json!({ "imported": true })),
            ("models_show", json!({ "name": "QX" })),
        ]);
        // Unfinished still (the coupled inductors hang), so it is an
        // error to the agent, with the whole of what was done.
        let said = both(&answers[0]).unwrap_err();
        assert!(said.starts_with("second: read A small amplifier"), "{said}");
        assert!(said.contains("\nmodels:\n"), "{said}");
        assert!(!said.contains("not brought into the library"), "{said}");
        let listed = both(&answers[1]).unwrap();
        assert!(listed.contains("DX") && listed.contains("QX"), "{listed}");
        let shown = both(&answers[2]).unwrap();
        assert!(shown.contains("the file mixed.cir"), "{shown}");
        assert!(shown.contains("BF=300"), "{shown}");
    });
}
