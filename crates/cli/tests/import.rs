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

#[test]
fn a_schematic_becomes_a_projects_circuit_where_the_file_has_its_parts() {
    let home = Home::with(&["clip", "rest"]);
    let file = fixture("import/ltspice/clipper.asc");
    let circuit =
        |project: &str| fs::read_to_string(home.project(project).join("circuit.json")).unwrap();
    let empty = circuit("clip");

    let tried = home
        .run(&["import", "ltspice", &file, "--project", "clip", "--dry-run"])
        .unwrap();
    assert!(
        tried.starts_with(
            "clip: would read clipper from clipper.asc\n14 components, 0 stages, 1 control, 4 \
             ports\ntaken:\n"
        ),
        "{tried}"
    );
    assert!(tried.ends_with("\nnothing was made"), "{tried}");
    assert_eq!(circuit("clip"), empty);

    let said = home
        .run(&["import", "ltspice", &file, "--project", "clip"])
        .unwrap();
    assert!(
        said.contains(
            "\n  the parts are where the file has them, on this grid, and the wires are drawn \
             again; no stages are cut, since the file has none: make them as you come to know \
             the circuit\n"
        ),
        "{said}"
    );
    assert!(
        said.contains("\ncalled here:\n  Rvol_a Rvol_b = RV1\n"),
        "{said}"
    );
    assert!(
        said.ends_with("\nno problems; look at it with `daudio circuit lint` and a picture"),
        "{said}"
    );
    assert_eq!(
        home.run(&["circuit", "check", "--project", "clip"])
            .unwrap(),
        "clip: ok"
    );
    assert_eq!(
        home.run(&["circuit", "lint", "--project", "clip"]).unwrap(),
        "clip: reads well"
    );
    let made: Value = serde_json::from_str(&circuit("clip")).unwrap();
    let u1 = made["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part["ref"] == "U1")
        .unwrap();
    assert!(u1["at"].is_array(), "{u1}");

    // The file is kept, byte for byte, as a reference of the project.
    let refs: Value =
        serde_json::from_str(&fs::read_to_string(home.project("clip").join("refs.json")).unwrap())
            .unwrap();
    let kept = &refs["references"][0];
    assert_eq!(kept["address"], "file:clipper.asc");
    assert_eq!(kept["taken"], "the circuit, read from this schematic");
    assert_eq!(
        fs::read(
            home.project("clip")
                .join("refs")
                .join(kept["file"].as_str().unwrap())
        )
        .unwrap(),
        fs::read(&file).unwrap()
    );
    // A second one is refused: a project that has a circuit takes none.
    let again = home
        .run(&["import", "ltspice", &file, "--project", "clip"])
        .unwrap_err();
    assert!(
        again.contains("already has a circuit of 14 components"),
        "{again}"
    );

    // What is left out is said, and the command says so by how it ends;
    // with the symbol's file the box is read.
    let leftovers = fixture("import/ltspice/leftovers.asc");
    let symbol = fixture("import/ltspice/fuzz.asy");
    let without = home
        .run(&[
            "import",
            "ltspice",
            &leftovers,
            "--project",
            "rest",
            "--dry-run",
        ])
        .unwrap();
    assert!(
        without.contains(
            "\nleft out:\n  U9 is drawn with the symbol Pedals\\fuzz, whose pins are not known \
             here: give its symbol file, fuzz.asy; it is left out\n"
        ),
        "{without}"
    );
    let with = home
        .run(&[
            "import",
            "ltspice",
            &leftovers,
            "--symbol",
            &symbol,
            "--project",
            "rest",
            "--as",
            "FUZZ=opamp",
            "--dry-run",
        ])
        .unwrap();
    assert!(!with.contains("whose pins are not known"), "{with}");
    assert!(
        with.contains("XU9 (at 400,0) is on 3 nodes, and a model of opamp has 5 pins"),
        "{with}"
    );

    // The tool is the command.
    let answers = home.tools(&[
        (
            "import_ltspice",
            json!({ "project": "rest", "file": leftovers, "symbols": [symbol], "dry_run": true }),
        ),
        (
            "import_ltspice",
            json!({ "project": "rest", "file": leftovers }),
        ),
        (
            "import_ltspice",
            json!({ "project": "rest", "file": leftovers, "symbols": "fuzz.asy" }),
        ),
    ]);
    assert!(
        both(&answers[0]).is_ok_and(|said| said.starts_with("rest: would read leftovers from")),
        "{:?}",
        answers[0]
    );
    assert!(
        both(&answers[1])
            .is_ok_and(|said| said.contains("\n  B1 (at 256,0) is a behavioural source")),
        "{:?}",
        answers[1]
    );
    assert_eq!(
        both(&answers[2]),
        Err("`symbols` is the paths of symbol files")
    );
}

#[test]
fn a_kicad_schematic_becomes_a_projects_circuit_with_its_sheets_and_its_parts() {
    let home = Home::with(&["boost", "again", "pre"]);
    let booster = fixture("import/kicad/booster.kicad_sch");
    let preamp = fixture("import/kicad/preamp.kicad_sch");
    let circuit = |project: &str| -> Value {
        serde_json::from_str(
            &fs::read_to_string(home.project(project).join("circuit.json")).unwrap(),
        )
        .unwrap()
    };

    let tried = home
        .run(&[
            "import",
            "kicad",
            &booster,
            "--project",
            "boost",
            "--dry-run",
        ])
        .unwrap();
    assert!(
        tried.starts_with(
            "boost: would read booster from booster.kicad_sch\n9 components, 0 stages, 0 \
             controls, 3 ports\ntaken:\n"
        ),
        "{tried}"
    );
    assert!(
        tried.contains("\nparts:\n  R3 is Acme Resistor AR-025-10K\n"),
        "{tried}"
    );
    assert!(tried.ends_with("\nnothing was made"), "{tried}");

    // Without the backend the catalogue cannot be written: the circuit
    // is made, and the part is said not to have been added.
    let said = home
        .run(&["import", "kicad", &booster, "--project", "boost"])
        .unwrap();
    assert!(
        said.contains(
            "\nparts:\n  R3 is Acme Resistor AR-025-10K, which was not added to the catalogue: \
             the backend is not running"
        ),
        "{said}"
    );
    assert!(said.contains("\nthe file is kept as refs/"), "{said}");
    let made = circuit("boost");
    assert_eq!(made["components"].as_array().unwrap().len(), 9);
    let r3 = |made: &Value| {
        made["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|part| part["ref"] == "R3")
            .cloned()
            .unwrap()
    };
    assert_eq!(r3(&made).get("part"), None);

    // With it the part is a record of the catalogue, with where it came
    // from, and the component is that part. The tool is the command.
    home.with_backend(|| {
        let answers = home.tools(&[
            (
                "import_kicad",
                json!({ "project": "again", "file": booster }),
            ),
            ("parts_show", json!({ "id": "AR-025-10K" })),
        ]);
        let said = both(&answers[0]).unwrap();
        assert!(
            said.contains("\nparts:\n  R3 is AR-025-10K, added to the catalogue\n"),
            "{said}"
        );
        let shown = both(&answers[1]).unwrap();
        assert!(shown.contains("Acme Resistor"), "{shown}");
        assert!(shown.contains("the file booster.kicad_sch"), "{shown}");
    });
    assert_eq!(r3(&circuit("again"))["part"], "AR-025-10K");

    // The sheets inside a schematic are read from beside it, and kept
    // with it.
    let said = home
        .run(&["import", "kicad", &preamp, "--project", "pre"])
        .unwrap();
    assert!(
        said.starts_with(
            "pre: read preamp from preamp.kicad_sch\n13 components, 2 stages, 1 control, 3 \
             ports\n"
        ),
        "{said}"
    );
    let refs: Value =
        serde_json::from_str(&fs::read_to_string(home.project("pre").join("refs.json")).unwrap())
            .unwrap();
    let kept: Vec<&str> = refs["references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["address"].as_str().unwrap())
        .collect();
    assert_eq!(
        kept,
        ["file:preamp.kicad_sch", "file:preamp-gain.kicad_sch"]
    );
    // A project that has a circuit is not read into.
    let again = home
        .run(&["import", "kicad", &booster, "--project", "pre"])
        .unwrap_err();
    assert!(again.contains("has a circuit"), "{again}");
}

#[test]
fn a_pulled_circuit_says_where_it_came_from_and_a_transcription_is_unverified_until_checked() {
    let home = Home::with(&["file", "drawn"]);
    let circuit = |project: &str| -> Value {
        serde_json::from_str(
            &fs::read_to_string(home.project(project).join("circuit.json")).unwrap(),
        )
        .unwrap()
    };
    // An import records the origin itself: the address, or the file.
    let booster = fixture("import/kicad/booster.kicad_sch");
    home.run(&[
        "import",
        "kicad",
        &booster,
        "--project",
        "file",
        "--source",
        "https://example.org/booster.kicad_sch",
    ])
    .unwrap();
    assert_eq!(
        circuit("file")["origin"],
        json!({ "source": "https://example.org/booster.kicad_sch", "how": "file" })
    );
    let read = home.run(&["circuit", "read", "--project", "file"]).unwrap();
    assert_eq!(
        read.lines().nth(1),
        Some("read from a file of https://example.org/booster.kicad_sch")
    );

    // A transcription says so at the head of the circuit until what was
    // checked is said.
    let nothing = home
        .run(&["circuit", "checked", "the collector", "--project", "drawn"])
        .unwrap_err();
    assert!(
        nothing.contains("has no origin to be checked against"),
        "{nothing}"
    );
    let said = home
        .run(&[
            "circuit",
            "origin",
            "https://example.org/fuzz.png",
            "--transcribed",
            "--project",
            "drawn",
        ])
        .unwrap();
    assert!(
        said.contains(
            "unverified: transcribed from https://example.org/fuzz.png, and not yet checked \
             against it"
        ),
        "{said}"
    );
    let read = home
        .run(&["circuit", "read", "--project", "drawn"])
        .unwrap();
    assert!(
        read.lines()
            .nth(1)
            .is_some_and(|line| line.starts_with("unverified: ")),
        "{read}"
    );
    // The tool is the command.
    let answers = home.tools(&[(
        "circuit_edit",
        json!({ "project": "drawn", "ops": [
            { "op": "checked", "what": "Q2's collector at 4.7 V against mid-supply" }
        ] }),
    )]);
    let said = both(&answers[0]).unwrap();
    assert!(
        said.contains("checked: Q2's collector at 4.7 V against mid-supply"),
        "{said}"
    );
    assert_eq!(
        circuit("drawn")["origin"],
        json!({
            "source": "https://example.org/fuzz.png",
            "how": "transcribed",
            "checked": "Q2's collector at 4.7 V against mid-supply"
        })
    );

    // What a new project can start from, and one started from it.
    let listed = home.run(&["projects", "templates"]).unwrap();
    let names: Vec<&str> = listed
        .lines()
        .filter_map(|line| line.split(':').next())
        .collect();
    assert_eq!(
        names,
        ["empty", "booster", "overdrive", "tube-amp", "power-amp"]
    );
    home.run(&["projects", "new", "mine", "--template", "overdrive"])
        .unwrap();
    let mine = circuit("mine");
    assert_eq!(mine["components"].as_array().unwrap().len(), 36);
    assert_eq!(mine.get("origin"), None);
    assert!(
        fs::read_to_string(home.project("mine").join("notes.md"))
            .unwrap()
            .contains("Started from the template `overdrive`")
    );
}
