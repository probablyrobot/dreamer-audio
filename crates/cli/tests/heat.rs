//! `daudio heat`: what a project keeps about heat is changed, and the
//! heat of its parts is said, from the command line and through the
//! tools. Everything is in a temporary home, and nothing here needs a
//! backend.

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
    /// A projects repository with one project, holding a reference
    /// circuit.
    fn with(circuit: &str) -> Self {
        let home = Self {
            dir: TempDir::new().unwrap(),
            ngspice: None,
        };
        home.run(&["projects", "init"]).unwrap();
        home.run(&["projects", "new", circuit]).unwrap();
        let fixture = format!(
            "{}/../../fixtures/circuits/{circuit}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        fs::copy(fixture, home.project(circuit).join("circuit.json")).unwrap();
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

    /// Runs a command on the home's one project: no backend is running
    /// to say which is selected.
    fn on(&self, arguments: &[&str]) -> Result<String, String> {
        let project = fs::read_dir(
            self.dir
                .path()
                .join("Devel/dreamer-audio-projects/projects"),
        )
        .unwrap()
        .filter_map(Result::ok)
        .find(|entry| entry.path().join("circuit.json").exists())
        .unwrap()
        .file_name()
        .into_string()
        .unwrap();
        let mut all = arguments.to_vec();
        all.extend(["--project", &project]);
        self.run(&all)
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

#[test]
fn what_is_kept_about_heat_is_changed_by_commands_and_tools() {
    let home = Home::with("power-amp");
    let file = home.project("power-amp").join("heat.json");
    assert_eq!(
        home.on(&["heat", "ambient", "40"]).unwrap(),
        "power-amp: the air is at 40 °C"
    );
    assert_eq!(
        home.on(&["heat", "signal", "3.5", "--levels", "1,0.64"])
            .unwrap(),
        "power-amp: dissipation is found under that signal, and at rest"
    );
    assert_eq!(
        home.on(&["heat", "sink", "main", "Q28", "Q29", "--part", "hs-0.6"])
            .unwrap(),
        "power-amp: the heatsink main holds Q28, Q29"
    );
    assert_eq!(
        home.on(&[
            "heat",
            "sink",
            "drivers",
            "Q24",
            "Q25",
            "--rth",
            "12",
            "--interface",
            "1"
        ])
        .unwrap(),
        "power-amp: the heatsink drivers holds Q24, Q25"
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        r#"{
  "format": 1,
  "ambient": 40.0,
  "signal": {
    "kind": "sine",
    "frequency": "1kHz",
    "amplitude": "3.5"
  },
  "levels": [
    1.0,
    0.64
  ],
  "sinks": [
    {
      "name": "drivers",
      "devices": [
        "Q24",
        "Q25"
      ],
      "rth": 12.0,
      "interface": 1.0
    },
    {
      "name": "main",
      "devices": [
        "Q28",
        "Q29"
      ],
      "part": "HS-0.6"
    }
  ]
}
"#
    );
    // What cannot be is refused, and nothing is written.
    let before = fs::read_to_string(&file).unwrap();
    for (arguments, said) in [
        (
            &["heat", "sink", "main", "Q99"][..],
            "daudio: there is no Q99 in the circuit",
        ),
        (
            &["heat", "sink", "main", "Q28", "--part", "2N3904"],
            "daudio: 2N3904 is a npn, not a heatsink",
        ),
        (
            &["heat", "ambient", "300"],
            "daudio: the ambient temperature is from -40 to 100 degrees Celsius",
        ),
        (
            &["heat", "unsink", "none"],
            "daudio: there is no heatsink `none`",
        ),
    ] {
        assert_eq!(home.on(arguments).unwrap_err(), said);
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), before);

    // The tools make the same changes, all of a list or none.
    let said = home.tools(&[
        (
            "heat_edit",
            json!({ "project": "power-amp", "ops": [
                { "op": "unsink", "name": "drivers" },
                { "op": "sink", "name": "main", "devices": ["Q99"] },
            ] }),
        ),
        (
            "heat_edit",
            json!({ "project": "power-amp", "ops": [
                { "op": "unsink", "name": "drivers" },
                { "op": "unsink", "name": "main" },
                { "op": "signal" },
                { "op": "ambient" },
            ] }),
        ),
    ]);
    assert_eq!(
        both(&said[0]),
        Err("change 2: there is no Q99 in the circuit; nothing was changed")
    );
    assert_eq!(
        both(&said[1]),
        Ok(
            "power-amp: the heatsink drivers is gone; the heatsink main is gone; dissipation is \
            found at rest only; the air is at the usual 25 °C\n"
        )
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"format\": 1\n}\n"
    );
}

/// With ngspice, the command runs the circuit itself when no backend is
/// running, and says the heat of its parts; a change is tried without
/// being kept.
#[test]
fn the_heat_of_the_parts_is_said_and_a_change_is_tried() {
    let found = Command::new("ngspice").arg("--version").output().is_ok();
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
        return;
    }
    let home = Home::with("power-amp");
    home.on(&["circuit", "set", "Q24", "part", "MJE15032"])
        .unwrap();
    // A driver of 2.3 W on no heatsink is too hot: that is the answer,
    // and the command ends with 1.
    let output = home
        .command()
        .args(["heat", "--project", "power-amp"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let shown = String::from_utf8(output.stdout).unwrap();
    assert!(shown.starts_with("power-amp:\n"), "{shown}");
    let line = shown
        .lines()
        .find(|line| line.contains(" Q24 "))
        .unwrap_or_else(|| panic!("{shown}"));
    assert!(
        line.starts_with("over    Q24 dissipates 2.")
            && line.contains(" W at rest; in free air: its junction at about 1")
            && line.contains(" °C of 150 °C: too hot; it needs a heatsink of ")
            && line.ends_with(
                " K/W or less: HS-20 (20 K/W), HS-10 (10 K/W), HS-5 (5 K/W), HS-2.5 (2.5 K/W)"
            ),
        "{line}"
    );
    // What it does not know is said.
    assert!(
        shown.contains(
            "unknown Q25 dissipates 2.30 W at rest; no part is chosen for it, so there is no \
             rating to hold it to\n"
        ),
        "{shown}"
    );
    // And what it rests on.
    assert!(
        shown.contains("resting on:\n  the air about the parts is at 25 °C\n")
            && shown.contains("  only the circuit at rest was looked at: "),
        "{shown}"
    );

    // On a heatsink of 10 K/W it is fine: tried, and not kept.
    let tried = r#"{"op": "sink", "name": "drivers", "devices": ["Q24"], "rth": 10}"#;
    let shown = home.on(&["heat", "show", "--try", tried]).unwrap();
    assert!(
        shown.starts_with("power-amp:\ntried, not kept: the heatsink drivers holds Q24\n"),
        "{shown}"
    );
    let line = shown.lines().find(|line| line.contains(" Q24 ")).unwrap();
    assert!(
        line.starts_with("fine    Q24 dissipates 2.")
            && line.contains(" W at rest; on drivers: its case at about 4")
            && line.ends_with(" °C of 150 °C"),
        "{line}"
    );
    assert!(
        shown.contains("\nfine    heatsink drivers holds Q24 and takes 2."),
        "{shown}"
    );
    assert!(!home.project("power-amp").join("heat.json").exists());
    // The tool says what the command says.
    let said = home.tools(&[(
        "heat_show",
        json!({ "project": "power-amp", "try": [serde_json::from_str::<Value>(tried).unwrap()] }),
    )]);
    assert_eq!(both(&said[0]).unwrap().trim_end(), shown);
    // Under a signal the output stage is looked at where it is warmest.
    home.on(&["heat", "signal", "3.5", "--levels", "1,0.64"])
        .unwrap();
    home.on(&["circuit", "set", "Q28", "part", "MJL3281A"])
        .unwrap();
    home.on(&["heat", "sink", "main", "Q28", "--part", "HS-5"])
        .unwrap();
    let output = home
        .command()
        .args(["heat", "--project", "power-amp", "--json"])
        .output()
        .unwrap();
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    let q28 = answer["heat"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part["ref"] == "Q28")
        .unwrap();
    assert_eq!(q28["under"]["level"], 0.64, "{q28}");
    assert_eq!(q28["sink"], "main");
    assert_eq!(answer["heat"]["under_signal"], true);
}
