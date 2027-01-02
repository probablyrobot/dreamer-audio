//! `daudio models`: the models are listed and shown without a backend,
//! and brought in, used and taken out with one, from the command line and
//! through the tools. Everything is in a temporary home.
//!
//! Bringing a model in runs it, which needs ngspice: that part is skipped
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
    format!(
        "{}/../../fixtures/models/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn the_models_are_listed_and_shown_without_a_backend() {
    let home = Home::with("booster");
    let all = home.run(&["models", "list"]).unwrap();
    assert!(all.lines().count() >= 40, "{all}");
    assert!(
        all.contains(
            "QN_SMALL (generic) for npn: small-signal NPN, high gain, low noise; like 2N5088, \
             2N5089, BC549C, BC550C, MPSA18"
        ),
        "{all}"
    );
    let opamps = home.run(&["models", "list", "--for", "opamp"]).unwrap();
    let names: Vec<&str> = opamps
        .lines()
        .map(|line| line.split(' ').next().unwrap())
        .collect();
    assert_eq!(
        names,
        ["OPAMP_AUDIO", "OPAMP_IDEAL", "OPAMP_JFET", "OPAMP_LOWNOISE"]
    );
    assert_eq!(home.run(&["models", "list", "--imported"]).unwrap(), "none");
    assert_eq!(
        home.run(&["models", "list", "--for", "valve"]).unwrap_err(),
        "daudio: valve is not a kind of component that has a model"
    );

    let shown = home.run(&["models", "show", "triode_12ax7"]).unwrap();
    assert!(
        shown.starts_with("TRIODE_12AX7 (generic) for triode: high-mu twin triode, one half; like 12AX7, ECC83, 7025\nsource: equations and parameters of Norman Koren,"),
        "{shown}"
    );
    assert!(
        shown.contains("\nits pins: p g k\nuses: D_GRID\n\n.subckt TRIODE_12AX7 p g k\n"),
        "{shown}"
    );
    let shown = home.run(&["models", "show", "QN_SMALL", "--json"]).unwrap();
    let shown: Value = serde_json::from_str(&shown).unwrap();
    assert_eq!(shown["for"], json!(["npn"]));
    assert_eq!(shown["spice"], "NPN");
    assert_eq!(shown["trust"], "generic");
    assert_eq!(shown["shipped"], true);
    assert_eq!(shown["license"], "Apache-2.0");
    assert!(
        shown["text"]
            .as_str()
            .unwrap()
            .starts_with(".model QN_SMALL NPN(")
    );

    // A part is not a model, and the answer says which model is its class.
    assert_eq!(
        home.run(&["models", "show", "TL072"]).unwrap_err(),
        "daudio: there is no model named TL072; OPAMP_JFET is a generic model of its class, or \
         import the part's own"
    );
    assert_eq!(
        home.run(&["models", "show", "XYZ"]).unwrap_err(),
        "daudio: there is no model named XYZ; see `daudio models list`"
    );
    // So does a circuit that names the part as its model.
    let file = home.project("booster").join("circuit.json");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("\"QN_SMALL\"", "\"2N5088\"")).unwrap();
    let refused = home
        .run(&["sim", "netlist", "--project", "booster"])
        .unwrap_err();
    assert!(
        refused.contains(
            "the model 2N5088 of Q1 is not in the model library; QN_SMALL is a generic model \
             of its class, or import the part's own"
        ),
        "{refused}"
    );

    // Only the backend writes the library.
    let needs = "daudio: the backend is not running, and it is the one that writes the model \
        library; start it with `daudio up` or `daudio serve`";
    assert_eq!(
        home.run(&[
            "models",
            "import",
            &fixture("2n5088-class.lib"),
            "--trust",
            "generic"
        ])
        .unwrap_err(),
        needs
    );
    assert_eq!(home.run(&["models", "remove", "X"]).unwrap_err(), needs);
    let tools = home.tools(&[
        ("models_list", json!({ "for": "pentode" })),
        ("models_show", json!({ "name": "12AX7" })),
        ("models_import", json!({ "trust": "vendor" })),
    ]);
    assert_eq!(
        both(&tools[0]),
        Ok(
            "PENTODE_6L6 (generic) for pentode: beam power tetrode, 30 W; like 6L6GC, 5881, KT66\n\
            PENTODE_EL34 (generic) for pentode: power pentode, 25 W; like EL34, 6CA7\n"
        )
    );
    assert_eq!(
        both(&tools[1]),
        Err(
            "there is no model named 12AX7; TRIODE_12AX7 is a generic model of its class, or \
             import the part's own"
        )
    );
    assert_eq!(
        both(&tools[2]),
        Err("give the model as `text`, or a `file` to read it from")
    );
}

/// A tool's `file` is named from the projects repository or whole. A
/// path that is neither, one that climbs out of the repository with
/// `..` or through a link, is not read: `a relative path is from the
/// projects repository` is what the tool says of it.
#[cfg(unix)]
#[test]
fn a_tools_file_named_from_the_repository_stays_in_it() {
    let home = Home::with("overdrive");
    let repository = home.dir.path().join("Devel/dreamer-audio-projects");
    // A file beside the repository, which no relative name reaches.
    let secret = "a line of somebody's own, which is no model";
    fs::write(repository.join("../beside.lib"), secret).unwrap();
    std::os::unix::fs::symlink(
        repository.join("../beside.lib"),
        repository.join("projects/overdrive/linked.lib"),
    )
    .unwrap();
    fs::copy(
        fixture("2n5088-class.lib"),
        repository.join("projects/overdrive/own.lib"),
    )
    .unwrap();
    let import = |file: &str| {
        (
            "models_import",
            json!({ "file": file, "trust": "generic", "license": "Apache-2.0" }),
        )
    };
    let tools = home.tools(&[
        import("../beside.lib"),
        import("projects/../../beside.lib"),
        import("projects/overdrive/linked.lib"),
        import("projects/overdrive/absent.lib"),
        import("projects/overdrive/own.lib"),
    ]);
    for (said, name) in tools[..3].iter().zip([
        "../beside.lib",
        "projects/../../beside.lib",
        "projects/overdrive/linked.lib",
    ]) {
        let said = said.as_ref().unwrap_err();
        assert!(
            said.contains(name) && said.contains("is not in the projects repository"),
            "{said}"
        );
        // Nothing of the file is in the answer.
        assert!(!said.contains("somebody"), "{said}");
    }
    // One that is not there is said as that, and one that is, is read:
    // without ngspice it gets as far as being run.
    let absent = tools[3].as_ref().unwrap_err();
    assert!(
        absent.contains("absent.lib") && !absent.contains("is not in the projects"),
        "{absent}"
    );
    match &tools[4] {
        Ok(said) => assert!(said.starts_with("imported Q2N5088_CLASS"), "{said}"),
        Err(said) => assert!(
            !said.contains("is not in the projects repository"),
            "{said}"
        ),
    }
}

#[test]
fn a_model_is_brought_in_used_and_taken_out() {
    if !ngspice() {
        return;
    }
    let home = Home::with("overdrive");
    let repository = home.dir.path().join("Devel/dreamer-audio-projects");
    home.with_backend(|| {
        // A subcircuit whose pins are in another order: refused as they
        // come, taken with the order said.
        let file = fixture("tl072-class.lib");
        let wrong = home
            .run(&["models", "import", &file, "--for", "opamp", "--trust", "vendor"])
            .unwrap_err();
        assert!(
            wrong.starts_with("daudio: TL072_CLASS does not do what a opamp does in its test circuit: ")
                && wrong.contains("its pins are in another order than was said"),
            "{wrong}"
        );
        assert_eq!(home.run(&["models", "list", "--imported"]).unwrap(), "none");
        let said = home
            .run(&[
                "models", "import", &file, "--for", "opamp", "--pins", "out - + v- v+",
                "--trust", "vendor", "--what", "JFET-input op-amp", "--like", "TL072,TL072CP",
                "--source", "https://example.com/tl072.lib",
            ])
            .unwrap();
        assert_eq!(
            said,
            "imported TL072_CLASS (vendor, imported) for opamp: JFET-input op-amp; like TL072, \
             TL072CP\n\
             imported TL072_CLASS_CLAMP (vendor, imported) for diode, led, zener\n\
             checked: TL072_CLASS as opamp: as a follower on +-15 V it gives 1.00 V for 1.00 V in\n\
             checked: TL072_CLASS_CLAMP as diode: 44.5 mV across it at 8.96 mA; blocks 100 V the \
             other way\n\
             note: no license was given: a vendor's model stays in the projects repository, and \
             whether that may be shared is for you to find out"
        );
        // Again is refused, unless it is to take the place of the first.
        let again = home
            .run(&["models", "import", &file, "--for", "opamp", "--pins", "out,-,+,v-,v+", "--trust", "vendor"])
            .unwrap_err();
        assert_eq!(
            again,
            "daudio: a model named TL072_CLASS was imported before; say to replace it, or remove \
             it first\n\
             a model named TL072_CLASS_CLAMP was imported before; say to replace it, or remove \
             it first"
        );

        let shown = home.run(&["models", "show", "tl072_class"]).unwrap();
        assert!(
            shown.contains("\nsource: https://example.com/tl072.lib\nimported: 20")
                && shown.contains("\nits pins: out inn inp vn vp\nours on them: out - + v- v+\nuses: TL072_CLASS_CLAMP\n"),
            "{shown}"
        );
        // The part's name now finds its model.
        let shown = home.run(&["models", "show", "TL072"]).unwrap_err();
        assert!(shown.contains("OPAMP_JFET or TL072_CLASS is a generic model"), "{shown}");

        // A circuit uses it: each pin of ours lands on the model's.
        let circuit = home.project("overdrive").join("circuit.json");
        let text = fs::read_to_string(&circuit).unwrap();
        fs::write(&circuit, text.replace("\"OPAMP_AUDIO\"", "\"TL072_CLASS\"")).unwrap();
        let netlist = home.run(&["sim", "netlist", "--project", "overdrive"]).unwrap();
        assert!(
            netlist.contains(".subckt TL072_CLASS out inn inp vn vp\n")
                && netlist.contains(".model TL072_CLASS_CLAMP D(")
                && !netlist.contains("OPAMP_AUDIO"),
            "{netlist}"
        );
        let before = text.replace("\"TL072_CLASS\"", "\"OPAMP_AUDIO\"");
        let instance = |netlist: &str, model: &str| -> Vec<String> {
            netlist
                .lines()
                .find(|line| line.starts_with("X_U1a ") && line.ends_with(model))
                .unwrap_or_else(|| panic!("no X_U1a of {model}:\n{netlist}"))
                .split(' ')
                .map(str::to_owned)
                .collect()
        };
        let with = instance(&netlist, "TL072_CLASS");
        fs::write(&circuit, &before).unwrap();
        let ours = instance(
            &home.run(&["sim", "netlist", "--project", "overdrive"]).unwrap(),
            "OPAMP_AUDIO",
        );
        // Ours: + - v+ v- out. The model's: out - + v- v+.
        assert_eq!(with[1..6], [&ours[5], &ours[2], &ours[1], &ours[4], &ours[3]].map(String::clone));
        fs::write(&circuit, text.replace("\"OPAMP_AUDIO\"", "\"TL072_CLASS\"")).unwrap();
        let op = home.run(&["sim", "run", "op", "--project", "overdrive"]).unwrap();
        // The imported op-amp takes its 1.4 mA, which the generic one does not.
        assert!(op.contains("supplies: 9V at 9.00 V gives 3.92 mA") && op.contains("U1a 12.6 mW"), "{op}");

        // The tools do the same: a transistor from text, a measured JFET.
        let bjt = fs::read_to_string(fixture("2n5088-class.lib")).unwrap();
        let tools = home.tools(&[
            (
                "models_import",
                json!({ "text": bjt, "trust": "measured", "like": ["2N5088"],
                        "source": "the drawer", "license": "Apache-2.0" }),
            ),
            (
                "models_import",
                json!({ "file": fixture("12ax7-class.lib"), "for": "triode",
                        "pins": ["k", "g", "p"], "trust": "generic", "license": "Apache-2.0" }),
            ),
            ("models_jfet", json!({ "name": "J201_A", "vp": "-0.62", "idss": "0.31m" })),
            ("models_list", json!({ "imported": true })),
            ("models_remove", json!({ "name": "J201_A" })),
            ("models_remove", json!({ "name": "J201_A" })),
            ("models_jfet", json!({ "name": "J1", "vp": "-0.62", "idss": "much" })),
        ]);
        let said = tools[0].as_ref().unwrap();
        assert!(
            said.starts_with("imported Q2N5088_CLASS (measured, imported) for npn; like 2N5088\nchecked: Q2N5088_CLASS as npn: a current gain of ")
                && !said.contains("note:"),
            "{said}"
        );
        let said = tools[1].as_ref().unwrap();
        assert!(
            said.contains("checked: TRIODE_12AX7_CLASS as triode: from 250 V through 100k")
                // The file it was read from stands as its source: the
                // one note is whether the live engine plays the tube.
                && said.matches("note:").count() == 1
                && said.contains(
                    "note: TRIODE_12AX7_CLASS is played live as it is written"
                ),
            "{said}"
        );
        let said = tools[2].as_ref().unwrap();
        assert!(
            said.starts_with("imported J201_A (measured, imported) for jfet_n: N-channel JFET as measured: pinch-off -620 mV, saturation current 310 µA\nchecked: J201_A as jfet_n: a saturation current of 3")
                && !said.contains("note:"),
            "{said}"
        );
        let shown = home.run(&["models", "show", "TRIODE_12AX7_CLASS"]).unwrap();
        assert!(shown.contains("\nsource: the file 12ax7-class.lib\n"), "{shown}");
        let names: Vec<&str> = tools[3]
            .as_ref()
            .unwrap()
            .lines()
            .map(|line| line.split(' ').next().unwrap())
            .collect();
        assert_eq!(
            names,
            ["J201_A", "Q2N5088_CLASS", "TL072_CLASS", "TL072_CLASS_CLAMP", "TRIODE_12AX7_CLASS"]
        );
        assert_eq!(
            both(&tools[4]),
            Ok("removed J201_A; its text is in the trash (.trash/models)\n")
        );
        assert_eq!(both(&tools[5]), Err("there is no imported model named J201_A"));
        assert_eq!(both(&tools[6]), Err("`much` is not a current, such as 2.4m"));
        let kept = fs::read_to_string(repository.join(".trash/models/J201_A.lib")).unwrap();
        assert!(kept.contains("* trust: measured\n") && kept.contains(".model J201_A NJF("), "{kept}");
    });

    // They are in the database, which is what is versioned; the diff of
    // it is text.
    let dump = home.run(&["projects", "dump"]).unwrap();
    assert!(
        dump.contains("INSERT INTO \"model\" VALUES('Q2N5088_CLASS', 'npn', '', 'measured', '', '2N5088', 'the drawer', 'Apache-2.0', '20"),
        "{dump}"
    );
    assert!(!dump.contains("J201_A"), "{dump}");
    // And read without a backend.
    let listed = home
        .run(&["models", "list", "--imported", "--for", "triode"])
        .unwrap();
    assert!(
        listed.starts_with("TRIODE_12AX7_CLASS (generic, imported) for triode"),
        "{listed}"
    );
    let op = home
        .run(&["sim", "run", "op", "--project", "overdrive"])
        .unwrap();
    assert!(op.contains("supplies: 9V at 9.00 V gives 3.92 mA"), "{op}");
}

#[test]
fn a_models_figures_are_held_against_the_records_of_its_parts() {
    if !ngspice() {
        return;
    }
    let home = Home::with("overdrive");
    // Without a backend, and for a model that comes with the app: every
    // part that names it, each against its own record.
    let said = home.run(&["models", "verify", "QN_SMALL"]).unwrap();
    assert!(
        said.starts_with(
            "QN_SMALL beside the record of 2N5088:\n  current gain 279 at 101 µA with 5.61 V \
             from collector to emitter: DIFFERS from the record's 300 to 900\n  current gain 351 \
             at 1.00 mA with 5.67 V from collector to emitter: agrees with the record's 300 to \
             900\n"
        ),
        "{said}"
    );
    assert!(
        said.contains("\nQN_SMALL beside the record of BC550C:\n"),
        "{said}"
    );
    assert!(
        said.ends_with(
            "A single figure of a record is taken as a typical one, which a model agrees with \
             from a third less to a half more (ours)."
        ),
        "{said}"
    );
    // One part, said.
    let said = home
        .run(&["models", "verify", "OPAMP_JFET", "--part", "TL072"])
        .unwrap();
    assert!(
        said.starts_with("OPAMP_JFET beside the record of TL072:\n"),
        "{said}"
    );
    // The model is a class's, a JFET-input op-amp's, and the part's
    // record states its maker's sheet: where they differ it is said.
    assert!(
        said.contains(": agrees with the record's 1.50 V\n"),
        "{said}"
    );
    assert!(
        said.contains(": DIFFERS from the record's 5.25 MHz\n"),
        "{said}"
    );
    assert!(
        said.contains(": DIFFERS from the record's 20.0 V/µs\n"),
        "{said}"
    );
    let json = home
        .run(&[
            "models",
            "verify",
            "OPAMP_JFET",
            "--part",
            "TL072",
            "--json",
        ])
        .unwrap();
    let json: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["for"], "opamp");
    assert_eq!(json["beside"][0]["part"], "TL072");
    assert_eq!(json["beside"][0]["figures"][2]["name"], "gbw");
    assert_eq!(json["beside"][0]["figures"][2]["verdict"], "differs");
    assert_eq!(json["beside"][0]["figures"][0]["verdict"], "agrees");
    // A part of another kind is said to be one.
    let said = home
        .run(&["models", "verify", "QN_SMALL", "--part", "TL072"])
        .unwrap();
    assert!(
        said.starts_with("TL072 is a opamp, and QN_SMALL was measured as a npn\n"),
        "{said}"
    );
    // A tube is measured at the point its own record states, and a
    // record with none says what to give. The seed's states its
    // sheet's, which is taken away here, and all the figures with it
    // but the amplification factor.
    home.with_backend(|| {
        let mut edit = vec!["parts", "edit", "12AX7"];
        for name in [
            "point_plate",
            "point_grid",
            "plate_current",
            "gm",
            "plate_resistance",
        ] {
            edit.extend(["--unset", name]);
        }
        home.run(&edit).unwrap();
    });
    let said = home.run(&["models", "verify", "TRIODE_12AX7"]).unwrap();
    assert!(
        said.starts_with(
            "the record of 12AX7 does not state the operating point its sheet's figures are at \
             (`point_plate`, `point_grid` are missing): a tube's figures are measured at its own \
             sheet's point and at no other."
        ),
        "{said}"
    );
    home.with_backend(|| {
        home.run(&[
            "parts",
            "edit",
            "12AX7",
            "--param",
            "point_plate=250",
            "--param",
            "point_grid=-2",
        ])
        .unwrap();
    });
    let said = home.run(&["models", "verify", "TRIODE_12AX7"]).unwrap();
    assert!(
        said.starts_with("TRIODE_12AX7 beside the record of 12AX7:\n  plate current ")
            && said.contains(
                " at 250 V on its plate and -2.00 V on its grid: the record states none\n"
            )
            && said.contains("\n  amplification factor ")
            && said.contains(": agrees with the record's 100\n")
            && said.contains("\n  grid current ")
            && said.contains(
                "Each figure was measured at the operating point the part's record states"
            ),
        "{said}"
    );
    // What has no figure, what is no model, what is not for the kind.
    assert_eq!(
        home.run(&["models", "verify", "MN_SMALL"]).unwrap(),
        "MN_SMALL as mosfet_n: no figure a record has is measured from a model of this kind"
    );
    assert_eq!(
        home.run(&["models", "verify", "NOPE"]).unwrap_err(),
        "daudio: there is no model NOPE: `daudio models list` gives the ones there are"
    );
    assert_eq!(
        home.run(&["models", "verify", "QN_SMALL", "--for", "pnp"])
            .unwrap_err(),
        "daudio: QN_SMALL is not a model for pnp: it is for npn"
    );
    assert!(
        home.run(&["models", "verify", "QN_SMALL", "--part", "NOPE"])
            .unwrap_err()
            .contains("NOPE"),
    );
    // The tool says the same.
    let tool = home.tools(&[(
        "models_verify",
        json!({ "name": "OPAMP_JFET", "parts": ["TL072"] }),
    )]);
    assert_eq!(both(&tool[0]).unwrap().trim_end(), said_of(&home));

    // Brought in beside a part: the answer says how it stands, and the
    // model keeps that in its note. A model nothing names is measured
    // and held against nothing.
    home.with_backend(|| {
        let file = fixture("2n5088-class.lib");
        let said = home
            .run(&[
                "models", "import", &file, "--trust", "measured", "--part", "2N5088",
            ])
            .unwrap();
        assert!(
            said.contains("\nQ2N5088_CLASS beside the record of 2N5088:\n  current gain "),
            "{said}"
        );
        assert!(!said.contains("DIFFERS"), "{said}");
        let shown = home
            .run(&["models", "show", "Q2N5088_CLASS", "--json"])
            .unwrap();
        let shown: Value = serde_json::from_str(&shown).unwrap();
        assert_eq!(
            shown["note"].as_str().unwrap(),
            format!(
                "Held against the record of 2N5088 on {}: gain as the record says.",
                shown["imported"].as_str().unwrap()
            )
        );
        let said = home.run(&["models", "verify", "Q2N5088_CLASS"]).unwrap();
        assert!(
            said.starts_with("Q2N5088_CLASS as it was measured:\n  current gain ")
                && said.ends_with(
                    "held against nothing: no part of the catalogue names this model; say one \
                     with --part"
                ),
            "{said}"
        );
        // Through the tool, with the part named; a record is never given.
        let tool = home.tools(&[(
            "models_import",
            json!({
                "file": file, "trust": "measured", "replace": true, "part": "BC550C",
                "beside": { "id": "X", "kind": "npn" },
            }),
        )]);
        let said = both(&tool[0]).unwrap();
        assert!(
            said.contains("Q2N5088_CLASS beside the record of BC550C:"),
            "{said}"
        );
    });
}

fn said_of(home: &Home) -> String {
    home.run(&["models", "verify", "OPAMP_JFET", "--part", "TL072"])
        .unwrap()
}

/// What a part's record states of a capacitor reaches the netlist of a
/// circuit that names the part, from the catalogue of the repository.
#[test]
fn a_capacitors_stated_esr_is_in_the_netlist_of_a_circuit_that_names_its_part() {
    let home = Home::with("overdrive");
    let before = home
        .run(&["sim", "netlist", "--project", "overdrive"])
        .unwrap();
    assert!(!before.to_ascii_lowercase().contains("_esr"), "{before}");
    home.with_backend(|| {
        home.run(&[
            "parts",
            "add",
            "CE-TEST-47U",
            "--kind",
            "capacitor",
            "--param",
            "esr=1.2",
            "--param",
            "voltage=25",
            "--param",
            "leakage=5u",
        ])
        .unwrap();
        home.run(&[
            "circuit",
            "set",
            "C1",
            "part",
            "CE-TEST-47U",
            "--project",
            "overdrive",
        ])
        .unwrap();
    });
    let after = home
        .run(&["sim", "netlist", "--project", "overdrive"])
        .unwrap();
    assert!(after.contains("R_C1_esr c1_esr "), "{after}");
    assert!(after.contains(" 1.2e0\n"), "{after}");
    // 25 V over 5 µA.
    assert!(
        after.contains("R_C1_leak ") && after.contains(" 5e6\n"),
        "{after}"
    );
}

/// A potentiometer is as the part chosen for it says it is made: in the
/// netlist, on the knob's line, and drawn in a spread.
#[test]
fn a_potentiometer_is_run_turned_and_drawn_as_its_part_says_it_is_made() {
    let home = Home::with("booster");
    let project = ["--project", "booster"];
    let controls = |home: &Home| {
        home.run(&[&["circuit", "controls"][..], &project[..]].concat())
            .unwrap()
    };
    home.with_backend(|| {
        let before = controls(&home);
        assert!(
            before.contains("RV1 Volume: 0.70 · ") && before.contains(", log\n"),
            "{before}"
        );
        home.run(&[
            "parts",
            "add",
            "POT-TEST-A",
            "--kind",
            "potentiometer",
            "--param",
            "taper_mid_min=10%",
            "--param",
            "taper_mid_max=20%",
            "--param",
            "end_resistance=20",
        ])
        .unwrap();
        home.run(
            &[
                &["circuit", "set", "RV1", "part", "POT-TEST-A"][..],
                &project[..],
            ]
            .concat(),
        )
        .unwrap();
        // The middle of the range, on the knob's line.
        let after = controls(&home);
        assert!(after.contains(", log, 15 % at half\n"), "{after}");
        assert_ne!(before, after);
        let spread = home
            .run(
                &[
                    &["live", "spread", "--draws", "2", "--level", "10mV"][..],
                    &project[..],
                ]
                .concat(),
            )
            .unwrap();
        assert!(
            spread.contains(", and of 1 potentiometer's taper (seed 1)"),
            "{spread}"
        );
        assert!(
            spread.contains(
                "\ndrawn: RV1's taper, from 10 % to 20 % of its track under the wiper at half a \
                 turn, as its part POT-TEST-A states\n"
            ),
            "{spread}"
        );
        // A value that is none is a problem of the circuit, as any
        // value is, and the problem says what may be written.
        let wrong = home
            .run(
                &[
                    &["circuit", "set", "RV1", "value", "100k log mid=150%"][..],
                    &project[..],
                ]
                .concat(),
            )
            .unwrap();
        assert!(
            wrong.contains("problem: RV1.value:") && wrong.contains("mid=15% (from 1% to 99%)"),
            "{wrong}"
        );
        home.run(
            &[
                &["circuit", "set", "RV1", "value", "100k log mid=22% end=47"][..],
                &project[..],
            ]
            .concat(),
        )
        .unwrap();
        assert!(controls(&home).contains(", log, 22 % at half\n"));
    });
    // 0.7 of a turn on a track with 22 % at half, and 47 Ω at each end.
    let netlist = home
        .run(&[&["sim", "netlist"][..], &project[..]].concat())
        .unwrap();
    let ohms: Vec<f64> = netlist
        .lines()
        .filter(|line| line.starts_with("RV1_"))
        .map(|line| line.rsplit(' ').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(ohms.len(), 2, "{netlist}");
    assert!((ohms[0] + ohms[1] - 100e3 - 94.0).abs() < 1e-3, "{ohms:?}");
    let base = (0.78_f64 / 0.22).powi(2);
    let along = (base.powf(0.7) - 1.0) / (base - 1.0);
    assert!(
        (ohms[0] - (along * 100e3 + 47.0)).abs() < 1e-3,
        "{ohms:?} {along}"
    );
}

/// A transformer's and a loudspeaker's records reach the netlist of a
/// circuit that names them, from the command line: the tube amplifier's
/// output transformer and its speaker. The figures are made up.
#[test]
fn a_transformers_and_a_speakers_records_are_in_the_netlist() {
    let home = Home::with("tube-amp");
    let project = ["--project", "tube-amp"];
    let netlist = |home: &Home| {
        home.run(&[&["sim", "netlist"][..], &project[..]].concat())
            .unwrap()
    };
    let lines = |text: &str, starts: &[&str]| -> Vec<String> {
        text.lines()
            .filter(|line| starts.iter().any(|start| line.starts_with(start)))
            .map(str::to_owned)
            .collect()
    };
    let before = netlist(&home);
    home.with_backend(|| {
        home.run(&[
            "parts",
            "add",
            "OT-TEST",
            "--kind",
            "transformer",
            "--param",
            "primary_inductance=32H",
            "--param",
            "primary_dcr=180",
            "--param",
            "secondary_dcr=0.6",
            "--param",
            "leakage_inductance=16mH",
        ])
        .unwrap();
        home.run(&[
            "parts", "add", "SPK-TEST", "--kind", "speaker", "--param", "re=6.2", "--param",
            "le=0.9mH", "--param", "fs=80Hz", "--param", "qms=8", "--param", "qes=0.8",
        ])
        .unwrap();
        home.run(
            &[
                &["circuit", "set", "T1", "part", "OT-TEST"][..],
                &project[..],
            ]
            .concat(),
        )
        .unwrap();
        // Only a speaker is a part of the catalogue.
        let refused = home
            .run(
                &[
                    &[
                        "circuit",
                        "add-port",
                        "spk",
                        "output",
                        "spk",
                        "--load",
                        "resistive",
                    ][..],
                    &["--resistance", "8", "--part", "SPK-TEST"][..],
                    &project[..],
                ]
                .concat(),
            )
            .unwrap_err();
        assert!(
            refused.contains("only a speaker is a part of the catalogue"),
            "{refused}"
        );
        home.run(&[&["circuit", "remove-port", "spk"][..], &project[..]].concat())
            .unwrap();
        let said = home
            .run(
                &[
                    &[
                        "circuit", "add-port", "spk", "output", "spk", "--load", "speaker",
                    ][..],
                    &["--resistance", "8", "--part", "SPK-TEST"][..],
                    &project[..],
                ]
                .concat(),
            )
            .unwrap();
        println!("{said}");
        let shown = home
            .run(&[&["circuit", "read"][..], &project[..]].concat())
            .unwrap();
        assert!(shown.contains("load speaker R=8 part=SPK-TEST"), "{shown}");
    });
    let after = netlist(&home);
    // The primary is in halves about its centre tap: a quarter of the
    // inductance and half of the resistance each; the secondary is whole.
    let wound = ["L_T1_", "R_T1_", "K_T1_1 ", "K_T1_2 "];
    assert_ne!(lines(&before, &wound), lines(&after, &wound));
    let k = (1.0_f64 - 16e-3 / 32.0).sqrt();
    let number = |line: &str| -> f64 { line.rsplit(' ').next().unwrap().parse().unwrap() };
    let named = |name: &str| -> f64 {
        number(
            after
                .lines()
                .find(|line| line.starts_with(&format!("{name} ")))
                .unwrap_or_else(|| panic!("{name}: {after}")),
        )
    };
    assert_eq!(named("L_T1_p1"), 8.0);
    assert_eq!(named("R_T1_p1"), 90.0);
    assert_eq!(named("R_T1_s"), 0.6);
    assert!((named("L_T1_s") - 32.0 * 8.0 / 3400.0).abs() < 1e-9);
    // Between a half of the primary and the secondary: what the leakage
    // makes it; between the halves: ours, as before.
    assert!((named("K_T1_2") - k).abs() < 1e-9, "{after}");
    assert_eq!(lines(&before, &["K_T1_1 "]), lines(&after, &["K_T1_1 "]));
    // The speaker: its coil, and 6.2 Ω x 8 / 0.8 at 80 Hz with a Q of 8.
    assert_eq!(named("R_spk_coil"), 6.2);
    assert_eq!(named("L_spk_coil"), 0.9e-3);
    assert_eq!(named("R_spk_cone"), 62.0);
    let (henries, farads) = (named("L_spk_cone"), named("C_spk_cone"));
    let hertz = 1.0 / (std::f64::consts::TAU * (henries * farads).sqrt());
    assert!((hertz - 80.0).abs() < 1e-6, "{hertz}");
    assert!((62.0 * (farads / henries).sqrt() - 8.0).abs() < 1e-4);
}

/// What a run models and nobody states is listed by part, with what is
/// run in its place, and a figure that is then stated is gone from it.
#[test]
fn the_figures_a_run_models_and_nobody_states_are_listed_by_part() {
    let home = Home::with("booster");
    let missing = |home: &Home| {
        home.run(&["parts", "missing", "--project", "booster"])
            .unwrap()
    };
    let before = missing(&home);
    println!("{before}");
    // The booster as it comes names no part: each component by itself.
    assert!(before.starts_with("booster: "), "{before}");
    assert!(
        before.contains("\nC1, capacitor: names no part\n"),
        "{before}"
    );
    assert!(
        before.contains(
            "\nRV1, potentiometer: names no part\n  how much of its track is under the wiper \
             at half a turn (`taper_mid`, or `taper_mid_min` with `taper_mid_max`): not \
             stated; run with ours: 10 %, by its taper's word `log`\n  what is left at an end \
             of its track (`end_resistance`): not stated; run with ours: 1 Ω\n"
        ),
        "{before}"
    );
    // Its transistor names a part whose record states its gain's range.
    assert!(!before.contains("Q1"), "{before}");
    home.with_backend(|| {
        home.run(&[
            "parts",
            "add",
            "POT-TEST-B",
            "--kind",
            "potentiometer",
            "--param",
            "taper_mid=15%",
            "--param",
            "end_resistance=20",
            "--source",
            "https://maker.example/pot.pdf, 2027-01-02",
        ])
        .unwrap();
        home.run(&[
            "circuit",
            "set",
            "RV1",
            "part",
            "POT-TEST-B",
            "--project",
            "booster",
        ])
        .unwrap();
    });
    let after = missing(&home);
    assert!(!after.contains("RV1"), "{after}");
    assert!(!after.contains("Q1"), "{after}");
    assert!(
        after.contains("\nC1, capacitor: names no part\n"),
        "{after}"
    );
    let json = home
        .run(&["parts", "missing", "--project", "booster", "--json"])
        .unwrap();
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["project"], "booster");
    assert_eq!(json["missing"]["complete"], 2);
}
