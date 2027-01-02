//! `daudio sim`: a project's analyses are listed, kept, taken out and
//! run, from the command line and through the tools, with a backend and
//! without. Everything is in a temporary home.
//!
//! Runs that need ngspice are skipped with a note where there is none,
//! except under `DAUDIO_SIM_TESTS=required`; one run is made with a
//! stand-in for it, so that the way from the command to the report is
//! tested everywhere.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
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

#[test]
fn analyses_are_listed_kept_and_taken_out() {
    let home = Home::with("booster");
    let usual = "booster:\n\
        op: operating point (usual settings)\n\
        ac: frequency response (usual settings)\n\
        tran: transient (usual settings)\n\
        dc: DC sweep (usual settings)\n\
        transfer: transfer curve (usual settings)\n\
        noise: noise (usual settings)\n\
        controls to hold or sweep: RV1 (turned from 0 to 1), SW1 (at off or on)";
    assert_eq!(
        home.run(&["sim", "list", "--project", "booster"]).unwrap(),
        usual
    );

    let wide = r#"{"name": "wide", "kind": "ac", "stop": "1MHz", "start": 20, "output": "out"}"#;
    assert_eq!(
        home.run(&["sim", "set", wide, "--project", "booster"])
            .unwrap(),
        "booster: kept the analysis `wide`: frequency response, 20 to 1MHz, at out"
    );
    assert_eq!(
        home.run(&["sim", "set", wide, "--project", "booster"])
            .unwrap(),
        "booster: the analysis `wide` is already kept as that: frequency response, 20 to 1MHz, \
         at out"
    );
    // The file is the project's, written as the workbench writes it.
    assert_eq!(
        fs::read_to_string(home.project("booster").join("analysis.json")).unwrap(),
        "{\n  \"format\": 1,\n  \"analyses\": [\n    {\n      \"name\": \"wide\",\n      \
         \"kind\": \"ac\",\n      \"output\": \"out\",\n      \"start\": \"20\",\n      \
         \"stop\": \"1MHz\"\n    }\n  ]\n}\n"
    );
    // One of a usual name replaces the usual one; from a file, too.
    let file = home.dir.path().join("tran.json");
    fs::write(
        &file,
        r#"{"name": "tran", "kind": "tran", "time": "50ms",
            "signal": {"kind": "sine", "frequency": "440Hz", "amplitude": "50mV"}}"#,
    )
    .unwrap();
    home.run(&[
        "sim",
        "set",
        "--file",
        file.to_str().unwrap(),
        "--project",
        "booster",
    ])
    .unwrap();
    let listed = home.run(&["sim", "list", "--project", "booster"]).unwrap();
    assert!(
        listed.starts_with(
            "booster:\n\
             wide: frequency response, 20 to 1MHz, at out\n\
             tran: transient, sine 440Hz 50mV, for 50ms\n\
             op: operating point (usual settings)\n"
        ),
        "{listed}"
    );
    let as_json: Value = serde_json::from_str(
        &home
            .run(&["sim", "list", "--project", "booster", "--json"])
            .unwrap(),
    )
    .unwrap();
    assert_eq!(as_json["kept"].as_array().unwrap().len(), 2);
    assert_eq!(as_json["analyses"].as_array().unwrap().len(), 7);

    // What is not an analysis is refused, and says why.
    let refused = |settings: &str| {
        home.run(&["sim", "set", settings, "--project", "booster"])
            .unwrap_err()
    };
    assert!(refused("{").starts_with("daudio: that is not an analysis: "));
    assert!(
        refused(r#"{"name": "x", "kind": "spectrum"}"#).contains("unknown variant `spectrum`"),
        "{}",
        refused(r#"{"name": "x", "kind": "spectrum"}"#)
    );
    assert_eq!(
        refused(r#"{"name": "x", "kind": "op", "time": "1s"}"#),
        "daudio: `time` means nothing to an op analysis (operating point)"
    );
    assert_eq!(
        home.run(&[
            "sim",
            "run",
            "--settings",
            r#"{"name": "x", "kind": "ac", "stop": "soon"}"#,
            "--project",
            "booster"
        ])
        .unwrap_err(),
        "daudio: `stop` is `soon`, which is not a frequency; write it like 1k, 440 or 20kHz"
    );
    assert_eq!(
        home.run(&["sim", "run", "spectrum", "--project", "booster"])
            .unwrap_err(),
        "daudio: there is no analysis `spectrum`; there are: wide, tran, op, ac, dc, transfer, noise"
    );

    assert_eq!(
        home.run(&["sim", "remove", "wide", "--project", "booster"])
            .unwrap(),
        "booster: took out the analysis `wide`"
    );
    assert_eq!(
        home.run(&["sim", "remove", "wide", "--project", "booster"])
            .unwrap_err(),
        "daudio: `booster` keeps no analysis `wide` (it keeps: tran)"
    );
    home.run(&["sim", "remove", "tran", "--project", "booster"])
        .unwrap();
    assert_eq!(
        home.run(&["sim", "list", "--project", "booster"]).unwrap(),
        usual
    );

    // The tools do the same.
    let said = home.tools(&[
        ("sim_set", json!({ "project": "booster", "settings":
            { "name": "hot", "kind": "tran", "controls": { "RV1": 1 } } })),
        ("sim_list", json!({ "project": "booster" })),
        ("sim_set", json!({ "project": "booster", "settings": { "name": "hot", "kind": "op", "points": 3 } })),
        ("sim_remove", json!({ "project": "booster", "name": "hot" })),
        ("sim_remove", json!({ "project": "booster", "name": "hot" })),
        ("sim_run", json!({ "project": "booster" })),
    ]);
    assert_eq!(
        both(&said[0]),
        Ok("booster: kept the analysis `hot`: transient, RV1 at 1\n")
    );
    assert!(
        both(&said[1])
            .unwrap()
            .starts_with("booster:\nhot: transient, RV1 at 1\nop: "),
        "{said:?}"
    );
    assert_eq!(
        both(&said[2]),
        Err("`points` means nothing to an op analysis (operating point)")
    );
    assert_eq!(both(&said[3]), Ok("booster: took out the analysis `hot`\n"));
    assert_eq!(
        both(&said[4]),
        Err("`booster` keeps no analysis `hot` (it keeps: none)")
    );
    assert_eq!(
        both(&said[5]),
        Err("give the `name` of an analysis, or `settings`")
    );
}

/// A script in place of ngspice that answers every run with these
/// operating-point results.
#[cfg(unix)]
fn stand_in(directory: &Path) -> PathBuf {
    use daudio_server::sim::{Plot, Vector, raw};
    use std::os::unix::fs::PermissionsExt as _;
    let vector = |name: &str, kind: &str, value: f64| Vector {
        name: name.to_owned(),
        kind: kind.to_owned(),
        real: vec![value],
        imag: None,
    };
    let canned = directory.join("canned.raw");
    fs::write(
        &canned,
        raw::written(&[Plot {
            name: "Operating Point".to_owned(),
            vectors: vec![
                vector("v(vcc)", "voltage", 9.0),
                vector("v(b)", "voltage", 0.62),
                vector("v(c)", "voltage", 4.5),
                vector("v(out)", "voltage", 0.0),
                vector("v(in)", "voltage", 0.0),
                vector("i(v_9v)", "current", -5e-4),
                vector("i(v_sense_ic)", "current", 4.5e-4),
                vector("@r2[p]", "power", 2.03e-3),
                vector("i(@r2[i])", "current", 4.5e-4),
            ],
        }]),
    )
    .unwrap();
    let script = directory.join("ngspice");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--version\" ]; then echo '** ngspice-47 : a stand-in'; exit 0; fi\n\
             cp {} out.raw\necho 'No. of Data Rows : 1'\n",
            canned.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[test]
fn a_run_answers_with_a_summary_and_numbers() {
    let mut home = Home::with("booster");
    home.ngspice = Some(stand_in(home.dir.path()));
    let run = |arguments: &[&str]| {
        let mut all = vec!["sim", "run"];
        all.extend(arguments);
        all.extend(["--project", "booster"]);
        home.run(&all)
    };
    // With no backend the run is made here.
    let said = run(&["op"]).unwrap();
    assert_eq!(
        said,
        "booster, op: operating point\n\
         supplies: 9V at 9.00 V gives 500 µA (4.50 mW)\n\
         ports: in 0 V, out 0 V\n\
         probes: out 0 V, ic 450 µA\n\
         nets: b 620 mV, c 4.50 V, in 0 V, out 0 V, vcc 9.00 V\n\
         dissipation: R2 2.03 mW\n\
         note: run with their parts' own figures: Q1 with a gain of 520 at 100 µA, the middle by \
         ratio of the 300 to 900 its part 2N5088 states for that current, which are its \
         sheet's, read 2027-01-02, and the rest of it \
         QN_SMALL's, a model of its class. A part is anywhere in its range, and a spread draws \
         it: this is the one point a single run takes\n\
         note: no dissipation could be worked out for Q1, R1, RV1, SW1\n\
         tables: nets, supplies, components, probes"
    );
    // Again, it is read; with the numbers asked for, they follow.
    let said = run(&["op", "--rows", "2"]).unwrap();
    assert!(
        said.starts_with("booster, op: operating point (kept from an earlier run)\n"),
        "{said}"
    );
    assert!(
        said.contains("\nnets: 2 of 5 rows\nname\tvoltage (V)\nb\t6.2000e-1\nvcc\t9.0000e0\n"),
        "{said}"
    );
    assert!(said.contains("\nsupplies:\nname\tvoltage (V)\tcurrent (A)\tpower (W)\n9V\t9.0000e0\t5.0000e-4\t4.5000e-3\n"), "{said}");

    let as_json: Value = serde_json::from_str(&run(&["op", "--json"]).unwrap()).unwrap();
    assert_eq!(as_json["project"], "booster");
    assert_eq!(as_json["kind"], "op");
    assert_eq!(as_json["cached"], true);
    assert_eq!(as_json["tables"][2]["name"], "components");
    let parts = &as_json["tables"][2];
    let row = |reference: &str| {
        parts["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| row == reference)
            .unwrap()
    };
    assert_eq!(parts["columns"][1]["name"], "power");
    assert_eq!(parts["columns"][1]["values"][row("R2")], 2.03e-3);
    // What is not known is left out, not made up.
    assert_eq!(parts["columns"][1]["values"][row("Q1")], Value::Null);

    let tables = home.dir.path().join("tables");
    let said = run(&["op", "--csv", tables.to_str().unwrap()]).unwrap();
    assert!(
        said.ends_with(&format!("wrote 4 tables to {}", tables.display())),
        "{said}"
    );
    assert_eq!(
        fs::read_to_string(tables.join("supplies.csv")).unwrap(),
        "name,voltage (V),current (A),power (W)\n9V,9e0,5e-4,4.5e-3\n"
    );

    // Settings given for one run are run and not kept.
    let said = run(&[
        "--settings",
        r#"{"name": "loud", "kind": "op", "controls": {"RV1": 1}}"#,
    ])
    .unwrap();
    assert!(
        said.starts_with("booster, loud: operating point\n"),
        "{said}"
    );
    assert!(
        !home.project("booster").join("analysis.json").exists()
            || !fs::read_to_string(home.project("booster").join("analysis.json"))
                .unwrap()
                .contains("loud")
    );

    // The tools answer with the summary and a few rows of each table.
    let said = home.tools(&[
        ("sim_run", json!({ "project": "booster", "name": "op" })),
        (
            "sim_run",
            json!({ "project": "booster", "rows": 2,
            "settings": { "name": "loud", "kind": "op", "controls": { "RV1": 1 } } }),
        ),
        (
            "sim_run",
            json!({ "project": "booster", "name": "spectrum" }),
        ),
        (
            "sim_run",
            json!({ "project": "booster",
            "settings": { "name": "x", "kind": "op", "controls": { "RV9": 1 } } }),
        ),
    ]);
    let text = both(&said[0]).unwrap();
    assert!(
        text.starts_with("booster, op: operating point (kept from an earlier run)\nsupplies: "),
        "{text}"
    );
    assert!(
        text.contains("\ncomponents:\nname\tcurrent (A)\tpower (W)\n"),
        "{text}"
    );
    let text = both(&said[1]).unwrap();
    assert!(text.contains("\nnets: 2 of 5 rows\n"), "{text}");
    assert_eq!(
        both(&said[2]),
        Err("there is no analysis `spectrum`; there are: op, ac, tran, dc, transfer, noise")
    );
    assert_eq!(
        both(&said[3]),
        Err("`RV9` is not a potentiometer or a switch in this circuit (there are: RV1, SW1)")
    );

    // With the backend running, it makes the run, and answers the same.
    home.with_backend(|| {
        let through = home
            .run(&["sim", "run", "op", "--project", "booster"])
            .unwrap();
        assert!(
            through.contains("supplies: 9V at 9.00 V gives 500 µA (4.50 mW)"),
            "{through}"
        );
        assert_eq!(
            home.run(&["sim", "run", "spectrum", "--project", "booster"])
                .unwrap_err(),
            "daudio: there is no analysis `spectrum`; there are: op, ac, tran, dc, transfer, noise"
        );
        home.run(&["projects", "select", "booster"]).unwrap();
        let selected = home.run(&["sim", "run", "op", "--rows", "2"]).unwrap();
        assert!(selected.contains("\nnets: 2 of 5 rows\n"), "{selected}");
        let said = home.tools(&[("sim_run", json!({ "name": "op" }))]);
        assert!(
            both(&said[0])
                .unwrap()
                .starts_with("booster, op: operating point"),
            "{said:?}"
        );
    });

    // Without ngspice, the answer is how to get it.
    home.ngspice = Some(home.dir.path().join("no-such-ngspice"));
    let missing = home
        .run(&[
            "sim",
            "run",
            "--settings",
            r#"{"name": "y", "kind": "op", "controls": {"RV1": 0}}"#,
            "--project",
            "booster",
        ])
        .unwrap_err();
    assert!(
        missing.starts_with("daudio: there is no ngspice (")
            && missing.ends_with("`daudio doctor` says how to install it"),
        "{missing}"
    );
}

#[test]
fn every_analysis_runs_on_a_reference_circuit() {
    if !ngspice() {
        return;
    }
    let home = Home::with("overdrive");
    let kinds = [
        (
            "op",
            "operating point",
            "supplies: 9V at 9.00 V gives",
            "nets",
        ),
        (
            "ac",
            "frequency response",
            "gain from in to out: +27.3 dB at 1.00 kHz",
            "response",
        ),
        ("tran", "transient", "distortion: THD 10.", "harmonics"),
        ("dc", "DC sweep", "out does not move", "sweep"),
        ("transfer", "transfer curve", "out swings from", "curve"),
        ("noise", "noise", "noise at out: 44.8 µV rms", "noise"),
    ];
    // From the command line, with no backend.
    for (name, phrase, finding, table) in kinds {
        let said = home
            .run(&["sim", "run", name, "--rows", "3", "--project", "overdrive"])
            .unwrap();
        assert!(
            said.starts_with(&format!("overdrive, {name}: {phrase}\n")),
            "{said}"
        );
        assert!(said.contains(finding), "{said}");
        assert!(said.contains(&format!("\n{table}:")), "{said}");
    }
    // Through the tools, with the backend running: kept from the runs
    // above, since the cache is the repository's.
    home.with_backend(|| {
        let calls: Vec<(&str, Value)> = kinds
            .iter()
            .map(|(name, ..)| ("sim_run", json!({ "project": "overdrive", "name": name })))
            .collect();
        for (said, (name, phrase, finding, table)) in home.tools(&calls).iter().zip(kinds) {
            let said = both(said).unwrap();
            assert!(
                said.starts_with(&format!(
                    "overdrive, {name}: {phrase} (kept from an earlier run)\n"
                )),
                "{said}"
            );
            assert!(said.contains(finding), "{said}");
            assert!(said.contains(&format!("\n{table}:")), "{said}");
        }
        // A sweep of the drive control, asked of the backend.
        let said = home.tools(&[(
            "sim_run",
            json!({ "project": "overdrive", "settings":
                { "name": "drive", "kind": "ac", "sweep": { "control": "RV1", "steps": 3 } } }),
        )]);
        let said = both(&said[0]).unwrap();
        assert!(
            said.contains("\nRV1 at 0.5: +27.3 dB at 1.00 kHz"),
            "{said}"
        );
        assert!(
            said.contains("\nresponse with RV1 at 1: 12 of 81 rows\n"),
            "{said}"
        );
    });
}

/// A clip goes into a project by the command and by the tool, plays
/// through the circuit as a `render`, and a run in the backend can be
/// stopped.
#[test]
fn a_clip_is_added_rendered_and_a_run_can_be_stopped() {
    let home = Home::with("overdrive");
    let audio =
        |arguments: &[&str]| home.run(&[&["audio", "--project", "overdrive"], arguments].concat());
    // None yet; the ones that come with the app are offered.
    let said = audio(&[]).unwrap();
    assert!(said.starts_with("overdrive:\nno clips yet\n"), "{said}");
    for name in ["guitar", "bass", "music"] {
        assert!(said.contains(&format!("\n  {name}: ")), "{said}");
    }
    assert_eq!(
        audio(&["add", "guitar"]).unwrap(),
        "overdrive: audio/guitar.wav"
    );
    // Again is no change, and no error.
    assert_eq!(
        audio(&["add", "guitar"]).unwrap(),
        "overdrive: audio/guitar.wav"
    );
    let clip = home.project("overdrive").join("audio/guitar.wav");
    assert!(clip.is_file());
    let said = audio(&["list"]).unwrap();
    assert!(
        said.starts_with("overdrive:\nguitar.wav: 6.00 s, 48000 Hz, 1 channel\n"),
        "{said}"
    );
    // A file of the user's own, by its path; and what is no sound.
    let own = home.dir.path().join("take one.wav");
    fs::copy(&clip, &own).unwrap();
    assert_eq!(
        audio(&["add", own.to_str().unwrap()]).unwrap(),
        "overdrive: audio/take one.wav"
    );
    let not = home.dir.path().join("notes.wav");
    fs::write(&not, "not sound").unwrap();
    let refused = audio(&["add", not.to_str().unwrap()]).unwrap_err();
    assert!(refused.contains("notes.wav"), "{refused}");
    assert!(!home.project("overdrive").join("audio/notes.wav").exists());
    let refused = audio(&["add", "piano"]).unwrap_err();
    assert!(
        refused.contains("is not a clip that comes with the app (guitar, bass, music)"),
        "{refused}"
    );

    // The tools do the same.
    let said = home.tools(&[
        (
            "audio_add",
            json!({ "project": "overdrive", "from": "bass" }),
        ),
        ("audio_list", json!({ "project": "overdrive" })),
        ("sim_cancel", json!({ "project": "overdrive" })),
    ]);
    assert_eq!(both(&said[0]), Ok("overdrive: audio/bass.wav\n"));
    let listed = said[1].as_ref().unwrap();
    assert!(
        listed.starts_with("overdrive:\nbass.wav: 6.00 s, 48000 Hz, 1 channel\nguitar.wav: "),
        "{listed}"
    );
    // With no backend there is no run of its to stop.
    assert!(
        said[2]
            .as_ref()
            .unwrap_err()
            .contains("no backend is running"),
        "{:?}",
        said[2]
    );
    let refused = home
        .run(&["sim", "cancel", "--project", "overdrive"])
        .unwrap_err();
    assert!(refused.contains("stopped with Ctrl-C"), "{refused}");

    // With one, nothing is going, and it says so.
    home.with_backend(|| {
        assert_eq!(
            home.run(&["sim", "cancel", "--project", "overdrive"])
                .unwrap(),
            "overdrive: no run was going"
        );
    });

    if !ngspice() {
        return;
    }
    // A tenth of a second of the guitar through the pedal, from a pickup.
    let settings = r#"{"name": "riff", "kind": "render", "time": "0.1", "oversample": 2,
        "signal": {"kind": "clip", "file": "guitar.wav"},
        "driver": {"kind": "pickup", "resistance": "8k", "inductance": "3", "capacitance": "500p"}}"#;
    let said = home
        .run(&[
            "sim",
            "run",
            "--project",
            "overdrive",
            "--settings",
            settings,
        ])
        .unwrap();
    assert!(
        said.starts_with("overdrive, riff: rendered audio\n"),
        "{said}"
    );
    assert!(
        said.contains("\n100 ms of `guitar.wav` at 48.0 kHz, simulated at 96.0 kHz\n"),
        "{said}"
    );
    // The sound it names is there, and is of that length.
    let file = said
        .lines()
        .find_map(|line| line.strip_prefix("sound: "))
        .unwrap_or_else(|| panic!("{said}"));
    // 4801 samples of 32 bits, and a header.
    let bytes = fs::read(file).unwrap().len();
    assert!((4801 * 4..4801 * 4 + 200).contains(&bytes), "{bytes}");
    assert!(
        Path::new(file).starts_with(home.dir.path().join("Devel/dreamer-audio-projects/.cache")),
        "{file}"
    );
    // The tool runs the same and is answered from what was kept.
    let said = home.tools(&[(
        "sim_run",
        json!({ "project": "overdrive", "settings": serde_json::from_str::<Value>(settings).unwrap() }),
    )]);
    let again = said[0].as_ref().unwrap();
    assert!(
        again.starts_with("overdrive, riff: rendered audio (kept from an earlier run)\n"),
        "{again}"
    );
    // The same file, whichever way its directory is spelled.
    let name = Path::new(file).file_name().unwrap().to_str().unwrap();
    assert!(
        again
            .lines()
            .any(|line| line.starts_with("sound: ") && line.ends_with(name)),
        "{again}"
    );
}

/// The generator from the command line and as tools: what it can make,
/// what one setting makes, a clip made from it, and its settings kept
/// in the project's analysis.json to run by name.
#[test]
fn the_generator_is_listed_looked_at_kept_and_made_into_a_clip() {
    let home = Home::with("overdrive");
    let sim =
        |arguments: &[&str]| home.run(&[&["sim", "--project", "overdrive"], arguments].concat());
    let said = sim(&["generator"]).unwrap();
    for wave in daudio_core::generator::WAVES {
        assert!(said.contains(&format!("\n  {}: ", wave.name)), "{said}");
    }
    assert!(said.contains("Presets:\n  1 kHz at -10 dBV"), "{said}");
    // -10 dBV is 316 mV rms, and a sine of that peaks at 447 mV.
    let signal = r#"{"kind": "generator", "wave": "sine", "frequency": "1kHz", "level": "-10dBV"}"#;
    assert_eq!(
        sim(&["generator", signal]).unwrap(),
        "sine 1kHz -10dBV: peaks at 447 mV, 316 mV rms, over its first 3.00 ms"
    );
    let refused = sim(&["generator", r#"{"kind": "generator", "wave": "wobble"}"#]).unwrap_err();
    assert!(refused.contains("`signal.wave` is `wobble`"), "{refused}");
    let refused = sim(&[
        "generator",
        r#"{"kind": "sine", "frequency": "1k", "amplitude": "1"}"#,
    ])
    .unwrap_err();
    assert!(refused.contains("not of kind `generator`"), "{refused}");

    // Kept as an analysis, it is written in the project and listed.
    let kept = format!(
        r#"{{"name": "imd", "kind": "tran", "signal": {}}}"#,
        r#"{"kind": "generator", "wave": "smpte", "level": "100mV"}"#
    );
    sim(&["set", &kept]).unwrap();
    let file = fs::read_to_string(home.project("overdrive").join("analysis.json")).unwrap();
    assert!(file.contains(r#""wave": "smpte""#), "{file}");
    let said = sim(&["list"]).unwrap();
    assert!(said.contains("smpte 100mV"), "{said}");
    let refused = sim(&[
        "set",
        r#"{"name": "bad", "kind": "tran", "signal": {"kind": "generator", "wave": "sine", "duty": 0.2}}"#,
    ])
    .unwrap_err();
    assert!(
        refused.contains("`signal.duty` is not a setting of a `sine`"),
        "{refused}"
    );

    // A chord to listen to, kept as a clip.
    let audio =
        |arguments: &[&str]| home.run(&[&["audio", "--project", "overdrive"], arguments].concat());
    let strum = r#"{"kind": "generator", "wave": "strum", "chord": "E", "level": "300mV"}"#;
    assert_eq!(
        audio(&["make", "e-chord", strum, "--time", "1s"]).unwrap(),
        "overdrive: audio/e-chord.wav"
    );
    let said = audio(&["list"]).unwrap();
    assert!(
        said.contains("e-chord.wav: 1.00 s, 48000 Hz, 1 channel"),
        "{said}"
    );
    let refused = audio(&["make", "e chord", strum]).unwrap_err();
    assert!(refused.contains("cannot name a clip"), "{refused}");

    // The tools do the same.
    let said = home.tools(&[
        ("sim_generator", json!({})),
        (
            "sim_generator",
            json!({ "signal": { "kind": "generator", "wave": "pink", "level": "100mVrms" } }),
        ),
        (
            "audio_make",
            json!({ "project": "overdrive", "name": "hiss", "time": "500ms",
                    "signal": { "kind": "generator", "wave": "pink", "level": "100mVrms" } }),
        ),
    ]);
    let listed = said[0].as_ref().unwrap();
    assert!(listed.contains("\n  strum: "), "{listed}");
    let looked = said[1].as_ref().unwrap();
    assert!(looked.starts_with("pink 100mVrms: peaks at "), "{looked}");
    assert_eq!(both(&said[2]), Ok("overdrive: audio/hiss.wav\n"));
    assert!(home.project("overdrive").join("audio/hiss.wav").is_file());
}

/// What a render gave is listed, and is started, switched and stopped
/// from the command and from the tools. Nothing plays it here, and the
/// answer says so: no pane is open.
#[test]
fn rendered_sound_is_listed_started_switched_and_stopped() {
    if !ngspice() {
        return;
    }
    let home = Home::with("overdrive");
    let play =
        |arguments: &[&str]| home.run(&[&["play", "--project", "overdrive"], arguments].concat());
    // The analysis pane plays, so there is nothing to ask without the
    // window.
    let refused = play(&[]).unwrap_err();
    assert!(refused.contains("playing needs the window"), "{refused}");

    home.with_backend(|| {
        assert_eq!(
            play(&[]).unwrap(),
            "overdrive:\nno sound yet: run an analysis of kind `render`, with the window running"
        );
        let refused = play(&["start"]).unwrap_err();
        assert!(refused.contains("there is nothing to play yet"), "{refused}");
        home.run(&[
            "sim", "--project", "overdrive", "run", "--settings",
            r#"{"name": "heard", "kind": "render", "time": "0.5s", "signal": {"kind": "generator", "wave": "sine", "frequency": "220Hz", "level": "100mV"}}"#,
        ])
        .unwrap();

        // What came out, then what went in: 100 mV peak against a full
        // scale of 1 V is -23.0 dBFS by root mean square.
        let listed = play(&["list"]).unwrap();
        let lines: Vec<&str> = listed.lines().collect();
        assert_eq!(lines[0], "overdrive:");
        assert!(lines[1].starts_with("1:out  heard, out: 0.50 s of sine 220Hz 100mV, "), "{listed}");
        assert_eq!(
            lines[2],
            "1:in  heard, in: 0.50 s of sine 220Hz 100mV, -23.0 dBFS rms, peak -20.0"
        );

        let said = play(&["start"]).unwrap();
        assert!(
            said.starts_with(
                "overdrive: playing: 1:out (heard, out)\ngoing round the whole 0.50 s\n\
                 no pane has said it is playing this"
            ),
            "{said}"
        );
        let said = play(&[
            "start", "1:out", "--against", "1:in", "--match", "--loop", "0.1..0.4", "--hear", "b",
        ])
        .unwrap();
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(lines[0], "overdrive: playing: B, 1:in (heard, in)");
        assert_eq!(lines[1], "A is 1:out (heard, out), B is 1:in (heard, in)");
        assert!(lines[2].starts_with("matched in level: A at -"), "{said}");
        assert!(lines[2].ends_with(" dB, B at +0.0 dB"), "{said}");
        assert_eq!(lines[3], "going round 0.100 s to 0.400 s");
        let said = play(&["hear", "a"]).unwrap();
        assert!(said.starts_with("overdrive: playing: A, 1:out (heard, out)"), "{said}");
        assert_eq!(play(&["status"]).unwrap(), said);

        for (arguments, problem) in [
            (&["start", "9:out"][..], "there is no sound `9:out`"),
            (&["start", "1:out", "--against", "1:out"], "give two sounds"),
            (&["start", "--loop", "0.2..0.9"], "the sound is 0.500 s long"),
            (&["start", "--loop", "soon"], "write one like `0.5..1.2`"),
        ] {
            let refused = play(arguments).unwrap_err();
            assert!(refused.contains(problem), "{arguments:?}: {refused}");
        }
        // A refusal left what was playing as it was.
        assert_eq!(play(&["status"]).unwrap(), said);

        // The tools are the commands.
        let answers = home.tools(&[
            ("play_list", json!({ "project": "overdrive" })),
            ("play_status", json!({ "project": "overdrive" })),
            (
                "play_start",
                json!({ "project": "overdrive", "sound": "1:in", "against": "1:out", "loop": "0.1..0.3" }),
            ),
            ("play_start", json!({ "project": "overdrive", "sound": "2:out" })),
            ("play_stop", json!({ "project": "overdrive" })),
        ]);
        assert_eq!(answers[0].as_ref().unwrap().trim_end(), listed);
        assert_eq!(answers[1].as_ref().unwrap().trim_end(), said);
        let started = answers[2].as_ref().unwrap();
        assert!(
            started.starts_with("overdrive: playing: A, 1:in (heard, in)\nA is 1:in (heard, in), B is 1:out (heard, out)\nnot matched in level: B is +"),
            "{started}"
        );
        assert!(started.contains("going round 0.100 s to 0.300 s"), "{started}");
        assert!(answers[3].as_ref().unwrap_err().contains("there is no sound `2:out`"));
        let stopped = answers[4].as_ref().unwrap();
        assert!(stopped.starts_with("overdrive: stopped: A, 1:in (heard, in)"), "{stopped}");
        assert!(!stopped.contains("pane"), "{stopped}");
        assert!(play(&["status"]).unwrap().starts_with("overdrive: stopped"));
    });
}

/// An analysis is run at a temperature: the deck says it, the devices
/// move as their own models say, the answer says what was and was not
/// moved, and a run at 27 degrees is the run it always was.
#[test]
fn an_analysis_is_run_cold_and_hot_and_says_what_moved() {
    if !ngspice() {
        return;
    }
    let home = Home::with("booster");
    // The base, which is one junction above ground here.
    let junction = |said: &str| -> f64 {
        let after = said
            .split("nets: b ")
            .nth(1)
            .unwrap_or_else(|| panic!("no base in: {said}"));
        let mut words = after.split_whitespace();
        let (number, unit) = (words.next().unwrap(), words.next().unwrap());
        let scale = if unit.starts_with("mV") { 1e-3 } else { 1.0 };
        number.parse::<f64>().unwrap() * scale
    };
    let usual = home
        .run(&["sim", "run", "op", "--project", "booster"])
        .unwrap();
    assert!(!usual.contains("°C"), "{usual}");
    let room = home
        .run(&["sim", "run", "op", "--temp", "27", "--project", "booster"])
        .unwrap();
    // The same run, kept: nothing of the deck says 27 degrees.
    assert_eq!(
        room,
        usual.replacen(
            "operating point",
            "operating point (kept from an earlier run)",
            1
        )
    );

    let corners = home
        .run(&[
            "sim",
            "run",
            "op",
            "--temp",
            "-10",
            "--temp",
            "60",
            "--project",
            "booster",
        ])
        .unwrap();
    let (cold, hot) = corners
        .split_once("at 60 °C:\n")
        .unwrap_or_else(|| panic!("{corners}"));
    assert!(cold.starts_with("at -10 °C:\n"), "{cold}");
    for (one, degrees) in [(cold, "-10"), (hot, "60")] {
        assert!(
            one.contains(&format!(
                "run at {degrees} °C, not the 27 °C every model's figures are given at"
            )) && one.contains("Resistors, capacitors, inductors, transformers and potentiometers are what they are at 27 °C")
                && one.contains("Live play is always at 27 °C"),
            "{one}"
        );
    }
    // A junction's drop falls by about 2 mV a degree: 70 degrees is
    // between 100 and 200 mV.
    let fell = junction(cold) - junction(hot);
    assert!((0.1..0.2).contains(&fell), "{fell}: {corners}");
    let between = junction(&usual);
    assert!(junction(hot) < between && between < junction(cold));

    // Kept in an analysis's settings, and through the tool.
    let said = home.tools(&[
        (
            "sim_run",
            json!({ "project": "booster", "name": "op", "temperature": 60 }),
        ),
        (
            "sim_run",
            json!({ "project": "booster", "settings": { "name": "hot", "kind": "op", "temperature": 60 } }),
        ),
        (
            "sim_run",
            json!({ "project": "booster", "settings": { "name": "far", "kind": "op", "temperature": 200 } }),
        ),
    ]);
    let through = both(&said[0]).unwrap();
    assert!(
        through.contains("run at 60 °C") && (junction(through) - junction(hot)).abs() < 1e-6,
        "{through}"
    );
    assert!(both(&said[1]).unwrap().contains("run at 60 °C"), "{said:?}");
    assert!(
        both(&said[2])
            .unwrap_err()
            .contains("`temperature` must be from -55 to 150 degrees Celsius"),
        "{said:?}"
    );
    // The backend takes it the same way.
    home.with_backend(|| {
        let through = home
            .run(&["sim", "run", "op", "--temp", "60", "--project", "booster"])
            .unwrap();
        assert!(
            (junction(&through) - junction(hot)).abs() < 1e-6,
            "{through}"
        );
        assert!(through.contains("run at 60 °C"), "{through}");
    });
}
