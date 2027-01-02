//! `daudio parts`: the catalogue is searched and shown without a backend,
//! and added to, changed and taken from with one, from the command line
//! and through the tools. Everything is in a temporary home.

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

#[test]
fn the_catalogue_is_searched_and_shown_without_a_backend() {
    let home = Home::with("booster");
    let all = home.run(&["parts", "search"]).unwrap();
    assert!(all.lines().count() >= 60, "{all}");

    // By kind and a range of a parameter.
    let found = home
        .run(&[
            "parts",
            "search",
            "--kind",
            "capacitor",
            "--where",
            "voltage>=400",
        ])
        .unwrap();
    assert_eq!(
        found,
        "C-FILM-400V (capacitor): polyester film capacitor; dielectric polyester, package \
         radial or axial, tolerance 10%, value_max 470n, value_min 1n, voltage 400\n\
         C-PP-630V (capacitor): polypropylene film capacitor; dielectric polypropylene, package \
         radial or axial, tolerance 5%, value_max 470n, value_min 1n, voltage 630"
    );
    let ids = |text: &str| -> Vec<String> {
        text.lines()
            .map(|line| line.split(' ').next().unwrap().to_owned())
            .collect()
    };
    let found = home
        .run(&[
            "parts",
            "search",
            "--kind",
            "resistor",
            "--value",
            "4k7",
            "--where",
            "power>=1",
            "--where",
            "tolerance<=5%",
        ])
        .unwrap();
    assert_eq!(ids(&found), ["R-MOX-1W-5", "R-MOX-2W-5", "R-WW-5W-5"]);
    // By number, and a negative value in a condition.
    assert_eq!(
        ids(&home.run(&["parts", "search", "ne5532p"]).unwrap()),
        ["NE5532"]
    );
    let found = home
        .run(&[
            "parts",
            "search",
            "--kind",
            "jfet_n",
            "--where",
            "vgs_off_min>=-1.5",
        ])
        .unwrap();
    assert_eq!(ids(&found), ["J201"]);
    let found = home
        .run(&[
            "parts",
            "search",
            "--kind",
            "jfet_n",
            "--where",
            "vgs_off_min<-6",
        ])
        .unwrap();
    assert_eq!(ids(&found), ["2N5458", "MPF102"]);
    assert_eq!(
        home.run(&["parts", "search", "--kind", "triode", "--where", "mu>=1000"])
            .unwrap(),
        "no part in the catalogue is that"
    );
    assert_eq!(
        home.run(&["parts", "search", "--where", "voltage"])
            .unwrap_err(),
        "daudio: `voltage` is not a condition: write a parameter, one of >= <= > < = !=, and a \
         value, as in voltage>=400 or dielectric=C0G"
    );
    assert_eq!(
        home.run(&["parts", "search", "--kind", "resistr"])
            .unwrap_err(),
        "daudio: `resistr` is not a kind of component; did you mean `resistor`?"
    );

    let shown = home.run(&["parts", "show", "tl072"]).unwrap();
    assert_eq!(
        shown,
        "TL072 (opamp)\n  manufacturer: Texas Instruments\n  number: TL072CP\n  aol: 106 (its sheet's, read 2027-01-02)\n  \
         channels: 2\n  \
         gbw: 5.25M (its sheet's, read 2027-01-02)\n  \
         ib: 65p (its sheet's, read 2027-01-02)\n  \
         package: DIP-8\n  \
         rin: 1000G (its sheet's, read 2027-01-02)\n  \
         rout: 125 (its sheet's, read 2027-01-02)\n  \
         slew: 20 (its sheet's, read 2027-01-02)\n  \
         supply_max: 42 (its sheet's, read 2027-01-02)\n  \
         swing: 1.5 (its sheet's, read 2027-01-02)\n  \
         model: OPAMP_JFET\n  datasheet: \
         https://www.ti.com/lit/ds/symlink/tl072.pdf\n  alternates: NE5532, NJM4558, OPA2134\n  \
         notes: JFET inputs. A dual in the usual pinout: outputs on 1 and 7, V- on 4, V+ on 8. \
         Its figures are those of its maker's sheet, read on 2027-01-02. They are the TL07xC's \
         in a package that is neither NS nor PS, which the sheet gives 3 MHz and 36 V. The \
         slew rate is the typical one, over a least of 8; the gain is the typical 200 V/mV, \
         over a least of 25; the input current is typical, 200 pA at most; the swing is the \
         typical ±13.5 V of ±15 V into 10 kΩ, and ±12 V at worst; the input resistance is the \
         sheet's 1 TΩ; the output's resistance is at 1 MHz.\n  source: the seed that comes \
         with dreamer-audio\n  added: 2026-12-25"
    );
    let json: Value =
        serde_json::from_str(&home.run(&["parts", "show", "TL072", "--json"]).unwrap()).unwrap();
    assert_eq!(json["params"]["supply_max"], "42");
    assert_eq!(json["alternates"], json!(["NE5532", "NJM4558", "OPA2134"]));
    assert_eq!(
        home.run(&["parts", "show", "TL07"]).unwrap_err(),
        "daudio: there is no part with the id TL07; there is TL071, TL072"
    );

    // Changing the catalogue is the backend's.
    let refused = home
        .run(&["parts", "add", "BC337-40", "--kind", "npn"])
        .unwrap_err();
    assert_eq!(
        refused,
        "daudio: the backend is not running, and it is the one that writes the parts \
         catalogue; start it with `daudio up` or `daudio serve`"
    );
    // And nothing made the database to read it.
    let database = home
        .dir
        .path()
        .join("Devel/dreamer-audio-projects/bench.sqlite");
    let before = fs::read(&database).ok();
    home.run(&["parts", "search", "tl072"]).unwrap();
    assert_eq!(fs::read(&database).ok(), before);
}

#[test]
fn a_part_is_added_changed_and_removed_through_the_backend() {
    let home = Home::with("booster");
    home.with_backend(|| {
        let added = home
            .run(&[
                "parts",
                "add",
                "BC337-40",
                "--kind",
                "npn",
                "--manufacturer",
                "onsemi",
                "--number",
                "BC337-40",
                "--param",
                "voltage=45",
                "--param",
                "current=800m",
                "--param",
                "gain_min=250",
                "--param",
                "package=TO-92",
                "--model",
                "qn_gp",
                "--alternate",
                "bc547b",
                "--datasheet",
                "https://www.onsemi.com/pdf/datasheet/bc337-d.pdf",
                "--source",
                "the maker's datasheet",
            ])
            .unwrap();
        assert!(
            added.starts_with(
                "added BC337-40 (npn)\n  manufacturer: onsemi\n  number: BC337-40\n  current: \
                 800m\n  gain_min: 250\n  package: TO-92\n  voltage: 45\n  model: QN_GP\n  \
                 datasheet: https://www.onsemi.com/pdf/datasheet/bc337-d.pdf\n  alternates: \
                 BC547B\n  source: the maker's datasheet\n  added: 20"
            ),
            "{added}"
        );
        let found = home
            .run(&[
                "parts",
                "search",
                "--kind",
                "npn",
                "--where",
                "current>=500m",
            ])
            .unwrap();
        assert!(found.starts_with("BC337-40 (npn): onsemi; "), "{found}");
        assert!(
            home.run(&["parts", "show", "BC547B"])
                .unwrap()
                .contains("alternates: 2N3904, BC337-40\n")
        );

        // What cannot be kept is refused, and says why.
        assert_eq!(
            home.run(&["parts", "add", "BC337-40", "--kind", "npn"])
                .unwrap_err(),
            "daudio: there is a part with the id BC337-40 already; change it with `daudio \
             parts edit`"
        );
        assert_eq!(
            home.run(&[
                "parts",
                "add",
                "BC338",
                "--kind",
                "npn",
                "--param",
                "voltage=some",
                "--model",
                "BC338",
            ])
            .unwrap_err(),
            "daudio: voltage is a voltage, such as 9, -15 or 470; `some` is not one; there is \
             no model named BC338; see `daudio models list --for npn`, or import the part's \
             own first"
        );
        assert_eq!(
            home.run(&[
                "parts", "add", "BC338", "--kind", "npn", "--param", "voltage"
            ])
            .unwrap_err(),
            "daudio: `voltage` is not a parameter and its value: write voltage=400 or \
             package=TO-92"
        );

        let changed = home
            .run(&[
                "parts",
                "edit",
                "bc337-40",
                "--param",
                "gain_max=630",
                "--unset",
                "current",
                "--notes",
                "the -40 is the high gain group",
                "--no-alternate",
                "BC547B",
            ])
            .unwrap();
        assert!(
            changed.starts_with(
                "changed BC337-40 (npn)\n  manufacturer: onsemi\n  number: BC337-40\n  \
                 gain_max: 630\n  gain_min: 250\n  package: TO-92\n  voltage: 45\n  model: \
                 QN_GP\n  datasheet: https://www.onsemi.com/pdf/datasheet/bc337-d.pdf\n  \
                 notes: the -40 is the high gain group\n"
            ),
            "{changed}"
        );
        assert_eq!(
            home.run(&["parts", "edit", "BC337-40", "--param", "gain_max=630"])
                .unwrap(),
            "BC337-40 is as it was: nothing of that is different"
        );
        assert_eq!(
            home.run(&["parts", "edit", "BC337-40"]).unwrap_err(),
            "daudio: nothing to change was given; see `daudio parts edit --help`"
        );

        assert_eq!(
            home.run(&["parts", "remove", "bc337-40"]).unwrap(),
            "removed BC337-40; its record is in the trash (.trash/parts)"
        );
        let kept = home
            .dir
            .path()
            .join("Devel/dreamer-audio-projects/.trash/parts/BC337-40.json");
        assert!(
            fs::read_to_string(&kept)
                .unwrap()
                .contains("\"gain_max\": \"630\"")
        );
        assert_eq!(
            home.run(&["parts", "show", "BC337-40"]).unwrap_err(),
            "daudio: there is no part with the id BC337-40; see `daudio parts search`"
        );
        // From the trash it comes back as it was, with what is said over it.
        let back = home
            .run(&[
                "parts",
                "add",
                "--from",
                kept.to_str().unwrap(),
                "--notes",
                "back",
            ])
            .unwrap();
        assert!(
            back.contains("  gain_max: 630\n") && back.contains("  notes: back\n"),
            "{back}"
        );
    });
}

#[test]
fn the_tools_do_what_the_commands_do() {
    let home = Home::with("booster");
    let said = home.tools(&[
        (
            "parts_search",
            json!({ "kind": "capacitor_polarized", "value": "220u", "where": ["voltage>=50"] }),
        ),
        ("parts_show", json!({ "id": "j201" })),
        ("parts_search", json!({ "where": ["voltage"] })),
        ("parts_add", json!({ "id": "X1", "kind": "npn" })),
    ]);
    let found = both(&said[0]).unwrap();
    assert_eq!(
        found
            .lines()
            .map(|line| line.split(' ').next().unwrap())
            .collect::<Vec<_>>(),
        ["C-EL-450V", "C-EL-50V", "C-EL-63V"]
    );
    assert_eq!(
        found,
        home.run(&[
            "parts",
            "search",
            "--kind",
            "capacitor_polarized",
            "--value",
            "220u",
            "--where",
            "voltage>=50",
        ])
        .unwrap()
            + "\n"
    );
    assert_eq!(
        both(&said[1]).unwrap().trim_end(),
        home.run(&["parts", "show", "J201"]).unwrap()
    );
    assert!(
        both(&said[2])
            .unwrap_err()
            .contains("`voltage` is not a condition"),
        "{:?}",
        said[2]
    );
    assert!(
        both(&said[3])
            .unwrap_err()
            .starts_with("the backend is not running"),
        "{:?}",
        said[3]
    );

    home.with_backend(|| {
        let said = home.tools(&[
            (
                "parts_add",
                json!({
                    "id": "LM4562", "kind": "opamp", "manufacturer": "Texas Instruments",
                    "number": "LM4562NA", "params": { "channels": "2", "supply_max": "34",
                    "gbw": "55M", "slew": "20", "package": "DIP-8" },
                    "model": "OPAMP_LOWNOISE", "alternates": ["NE5532"],
                    "datasheet": "https://www.ti.com/lit/ds/symlink/lm4562.pdf",
                    "source": "the maker's datasheet",
                }),
            ),
            (
                "parts_search",
                json!({ "kind": "opamp", "where": ["gbw>=50M"] }),
            ),
            (
                "parts_edit",
                json!({ "id": "LM4562", "set": { "slew": "20" } }),
            ),
            (
                "parts_edit",
                json!({ "id": "LM4562", "unset": ["package"], "notes": "bipolar inputs" }),
            ),
            ("parts_edit", json!({ "id": "LM4562" })),
            ("parts_add", json!({ "id": "LM4562", "kind": "opamp" })),
            (
                "parts_add",
                json!({ "id": "X1", "kind": "opamp", "colour": "black" }),
            ),
            ("parts_remove", json!({ "id": "lm4562" })),
            ("parts_show", json!({ "id": "LM4562" })),
        ]);
        assert!(
            both(&said[0])
                .unwrap()
                .starts_with("added LM4562 (opamp)\n"),
            "{:?}",
            said[0]
        );
        assert!(
            both(&said[1]).unwrap().starts_with("LM4562 (opamp): "),
            "{:?}",
            said[1]
        );
        assert_eq!(
            both(&said[2]),
            Ok("LM4562 is as it was: nothing of that is different\n")
        );
        let changed = both(&said[3]).unwrap();
        assert!(
            changed.contains("  notes: bipolar inputs\n") && !changed.contains("package"),
            "{changed}"
        );
        assert_eq!(both(&said[4]), Err("nothing to change was given"));
        assert!(
            both(&said[5])
                .unwrap_err()
                .starts_with("there is a part with the id LM4562")
        );
        assert!(
            both(&said[6])
                .unwrap_err()
                .starts_with("that is not a part's record: unknown field"),
            "{:?}",
            said[6]
        );
        assert_eq!(
            both(&said[7]),
            Ok("removed LM4562; its record is in the trash (.trash/parts)\n")
        );
        assert!(
            both(&said[8])
                .unwrap_err()
                .starts_with("there is no part with the id LM4562")
        );
    });
}

#[test]
fn a_catalogue_is_told_what_the_seed_gained_and_given_it_only_when_asked() {
    let home = Home::with("booster");
    home.with_backend(|| {
        assert_eq!(
            home.run(&["parts", "seed"]).unwrap(),
            "the catalogue has everything the seed of this build has"
        );
        // As a catalogue from before the heatsinks was, with a figure
        // its owner changed.
        home.run(&["parts", "remove", "HS-10"]).unwrap();
        home.run(&[
            "parts",
            "edit",
            "MJL3281A",
            "--unset",
            "tj_max",
            "--param",
            "power=180",
        ])
        .unwrap();
        let said = home.run(&["parts", "seed"]).unwrap();
        // The figure its owner changed is listed after, as one the
        // seed says otherwise, and is not among what there is to add.
        let differs = "\n1 record of the catalogue says otherwise than the seed of this \
                       build:\n  MJL3281A\n    power: 180 here, 200 in the seed (not what the \
                       seed ever said: set here, or from elsewhere)\nnone of these is changed \
                       by `--add`";
        assert!(
            said.starts_with(&format!(
                "the seed has 1 record and 1 record with parameters it lacked that the \
                 catalogue has not\n  HS-10: a new record, heatsink\n  MJL3281A: \
                 tj_max=150\nnothing was changed; `daudio parts seed --add` gives them to the \
                 catalogue, and changes no value that is there{differs}"
            )),
            "{said}"
        );
        // Saying changed nothing, and the doctor says there is something.
        assert!(home.run(&["parts", "show", "HS-10"]).is_err());
        let doctor = home.command().arg("doctor").output().unwrap();
        let doctor = String::from_utf8_lossy(&doctor.stdout).into_owned();
        assert!(
            doctor.contains("the seed of this build has more for 2 of them or beside them"),
            "{doctor}"
        );
        // The tool says the same.
        let told = home.tools(&[("parts_seed", json!({}))]);
        assert_eq!(both(&told[0]).unwrap().trim_end(), said);

        assert!(
            home.run(&["parts", "seed", "--add"])
                .unwrap()
                .starts_with(&format!(
                    "added 1 record and 1 record with parameters it lacked\n  HS-10: a new \
                     record, heatsink\n  MJL3281A: tj_max=150{differs}"
                ))
        );
        let shown = home.run(&["parts", "show", "MJL3281A"]).unwrap();
        assert!(
            shown.contains("  tj_max: 150 (its sheet's, read 2027-01-02)\n")
                && shown.contains("  power: 180\n"),
            "{shown}"
        );
        assert!(home.run(&["parts", "show", "HS-10"]).is_ok());
        assert!(
            home.run(&["parts", "seed", "--add"])
                .unwrap()
                .starts_with(&format!(
                    "the catalogue has everything the seed of this build has{differs}"
                ))
        );
    });
    // Without a backend it is said, and nothing is given.
    assert!(
        home.run(&["parts", "seed"])
            .unwrap()
            .starts_with("the catalogue has everything the seed of this build has\n"),
    );
}

/// A catalogue that keeps an earlier seed's values, and one its owner
/// set, is told where it says otherwise than this build's seed and
/// whose each value is; one part is given the seed's, all of them or
/// those named, and nothing else is.
#[test]
fn where_a_catalogue_differs_from_the_seed_is_listed_and_taken_one_part_at_a_time() {
    let home = Home::with("booster");
    home.with_backend(|| {
        // As a catalogue made before the seed's figures were its
        // makers' sheets': the TL072's bandwidth as it was, a slew rate
        // somebody measured, no datasheet; and a zener's power.
        home.run(&[
            "parts",
            "edit",
            "TL072",
            "--param",
            "gbw=3M",
            "--param",
            "slew=16",
            "--datasheet",
            "",
        ])
        .unwrap();
        home.run(&["parts", "edit", "1N4733A", "--param", "power=1"])
            .unwrap();
        let said = home.run(&["parts", "seed"]).unwrap();
        assert_eq!(
            said,
            "the catalogue has everything the seed of this build has\n2 records of the \
             catalogue say otherwise than the seed of this build:\n  1N4733A\n    power: 1 \
             here, 1.3 in the seed (what the seed said before: nobody set it here)\n  \
             TL072\n    gbw: 3M here, 5.25M in the seed (what the seed said before: nobody set \
             it here)\n    slew: 16 here, 20 in the seed (not what the seed ever said: set \
             here, or from elsewhere)\n    datasheet: none here, \
             https://www.ti.com/lit/ds/symlink/tl072.pdf in the seed\nnone of these is changed \
             by `--add`, and none without being asked for: `daudio parts seed --take ID` gives \
             one part the seed's for all that is listed under it, and with `--figure NAME` \
             (more than once) only for those. A value that is said to be set here is its \
             owner's: take the seed's only where the seed's is the better sourced"
        );
        let told = home.tools(&[("parts_seed", json!({}))]);
        assert_eq!(both(&told[0]).unwrap().trim_end(), said);
        let json: serde_json::Value =
            serde_json::from_str(&home.run(&["parts", "seed", "--json"]).unwrap()).unwrap();
        assert_eq!(json["differs"][1]["id"], "TL072");
        assert_eq!(json["differs"][1]["figures"][0]["was_the_seeds"], true);
        assert_eq!(json["differs"][1]["figures"][1]["was_the_seeds"], false);
        // `--add` gives nothing of it.
        assert!(
            home.run(&["parts", "seed", "--add"])
                .unwrap()
                .contains("gbw: 3M here")
        );
        let doctor = home.command().arg("doctor").output().unwrap();
        let doctor = String::from_utf8_lossy(&doctor.stdout).into_owned();
        assert!(
            doctor.contains("2 of them say otherwise than the seed of this build"),
            "{doctor}"
        );
        // One figure of one part.
        assert_eq!(
            home.run(&["parts", "seed", "--take", "TL072", "--figure", "gbw"])
                .unwrap(),
            "TL072 now has the seed's for:\n  gbw: 5.25M, where it had 3M"
        );
        let shown = home.run(&["parts", "show", "TL072"]).unwrap();
        assert!(
            shown.contains("  gbw: 5.25M (its sheet's, read 2027-01-02)\n")
                && shown.contains("  slew: 16\n"),
            "{shown}"
        );
        // What does not differ is not taken, and nothing is.
        let refused = home
            .run(&["parts", "seed", "--take", "TL072", "--figure", "gbw"])
            .unwrap_err();
        assert!(
            refused.contains(
                "TL072 does not differ from the seed in `gbw`; it differs in: slew, datasheet"
            ),
            "{refused}"
        );
        // All that is left of one part, by the tool; the other part is
        // as it was.
        let told = home.tools(&[("parts_seed", json!({ "take": "tl072" }))]);
        assert_eq!(
            both(&told[0]).unwrap().trim_end(),
            "TL072 now has the seed's for:\n  slew: 20, where it had 16\n  datasheet: \
             https://www.ti.com/lit/ds/symlink/tl072.pdf, where it had none"
        );
        let said = home.run(&["parts", "seed"]).unwrap();
        assert!(
            said.contains("1 record of the catalogue says otherwise")
                && said.contains("  1N4733A\n")
                && !said.contains("TL072"),
            "{said}"
        );
        // A part the seed has not, and figures with no part.
        home.run(&["parts", "add", "MY-R", "--kind", "resistor"])
            .unwrap();
        assert!(
            home.run(&["parts", "seed", "--take", "MY-R"])
                .unwrap_err()
                .contains("MY-R is not a part of the seed")
        );
    });
    // Taking needs the backend.
    assert!(
        home.run(&["parts", "seed", "--take", "1N4733A"])
            .unwrap_err()
            .contains("the backend is not running")
    );
}

/// Whose a figure is is said when it is set or of one that is there,
/// kept in the database, shown with the figure, dropped when the value
/// changes without it, and refused where it is not a way a figure is
/// got.
#[test]
fn whose_a_figure_is_is_kept_with_it_by_the_command_and_the_tool() {
    let home = Home::with("booster");
    home.with_backend(|| {
        home.run(&[
            "parts",
            "add",
            "MY-Q",
            "--kind",
            "npn",
            "--param",
            "gain_min=200",
            "--param",
            "voltage=40",
            "--whose",
            "sheet",
            "--day",
            "2026-11-03",
            "--at",
            "2 mA, 5 V",
        ])
        .unwrap();
        let shown = home.run(&["parts", "show", "MY-Q"]).unwrap();
        assert!(
            shown.contains(
                "  gain_min: 200 (its sheet's, at 2 mA, 5 V, read 2026-11-03)\n  voltage: 40 \
                 (its sheet's, at 2 mA, 5 V, read 2026-11-03)\n"
            ),
            "{shown}"
        );
        // One that is there, measured; and a new value without a word.
        home.run(&[
            "parts",
            "edit",
            "MY-Q",
            "--whose",
            "measured",
            "--day",
            "2026-12-01",
            "--whose-of",
            "gain_min",
        ])
        .unwrap();
        home.run(&["parts", "edit", "MY-Q", "--param", "voltage=45"])
            .unwrap();
        let shown = home.run(&["parts", "show", "MY-Q"]).unwrap();
        assert!(
            shown
                .contains("  gain_min: 200 (measured on the part, on 2026-12-01)\n  voltage: 45\n"),
            "{shown}"
        );
        // The tool: today's day where none is given.
        let told = home.tools(&[(
            "parts_edit",
            json!({ "id": "MY-Q", "set": { "gain_max": "450" },
                    "from": { "gain_max": { "whose": "sheet", "point": "most" } } }),
        )]);
        let said = both(&told[0]).unwrap();
        assert!(
            said.contains("  gain_max: 450 (its sheet's, most, read 20"),
            "{said}"
        );
        let json: serde_json::Value =
            serde_json::from_str(&home.run(&["parts", "show", "MY-Q", "--json"]).unwrap()).unwrap();
        assert_eq!(json["from"]["gain_min"]["whose"], "measured");
        assert_eq!(json["from"]["gain_max"]["point"], "most");
        // What is no way a figure is got, and a parameter that is not
        // there.
        let refused = home
            .run(&[
                "parts",
                "edit",
                "MY-Q",
                "--whose",
                "heard",
                "--whose-of",
                "gain_min",
            ])
            .unwrap_err();
        assert!(
            refused.contains("whose gain_min is: one of sheet, measured, model, typed"),
            "{refused}"
        );
        let refused = home
            .run(&[
                "parts",
                "edit",
                "MY-Q",
                "--whose",
                "sheet",
                "--whose-of",
                "colour",
            ])
            .unwrap_err();
        assert!(
            refused.contains("whose `colour` is cannot be said"),
            "{refused}"
        );
        home.run(&["parts", "edit", "MY-Q", "--no-whose", "gain_min"])
            .unwrap();
        assert!(
            home.run(&["parts", "show", "MY-Q"])
                .unwrap()
                .contains("  gain_min: 200\n")
        );
        // The seed's own say it, in a new catalogue.
        assert!(
            home.run(&["parts", "show", "TL072"])
                .unwrap()
                .contains("  gbw: 5.25M (its sheet's, read 2027-01-02)\n")
        );
    });
}

/// A part's live figures by the command and by the tool: what comes
/// with the app is listed with its terms without a backend, figures are
/// read from a part's model and kept, shown with the part and in the
/// bill, and forgotten.
#[test]
fn a_parts_live_figures_are_kept_by_the_command_and_the_tool() {
    let home = Home::with("booster");
    let offered = home.run(&["parts", "live", "--offered"]).unwrap();
    assert!(
        offered.starts_with(
            "livespice (LiveSPICE): https://github.com/dsharlet/LiveSPICE, MIT; commit \
             b2a4bb0ec4d3c4cdb158530ab4b20c13207030f7, read 2026-12-27\n"
        ),
        "{offered}"
    );
    assert!(
        offered.contains("  1N914 (diode): IS 2.52 nA, N 1.752\n"),
        "{offered}"
    );
    assert!(
        offered.contains("  AC128 (pnp): IS 20.7 µA, BF 229.6, "),
        "{offered}"
    );
    assert!(
        offered
            .contains("  LiveSPICE's 1N4733: a zener, and the source states no breakdown for it\n"),
        "{offered}"
    );
    assert!(
        offered.contains("none is in use until it is taken"),
        "{offered}"
    );
    let told = home.tools(&[("parts_live", json!({ "offered": true }))]);
    assert_eq!(both(&told[0]).unwrap().trim_end(), offered);
    // Keeping needs the backend.
    assert!(
        home.run(&["parts", "live", "1N914"])
            .unwrap_err()
            .contains("the backend is not running")
    );
    home.with_backend(|| {
        let kept = home.run(&["parts", "live", "1N914"]).unwrap();
        assert!(
            kept.starts_with(
                "1N914: IS 2.50 nA, N 1.75, RS 600 mΩ, CJO 4.00 pF, VJ 500 mV, M 0.33, TT 6.00 \
                 ns, BV 100 V, IBV 100 µA\n  read from the model D_SIGNAL on "
            ),
            "{kept}"
        );
        assert!(kept.contains("not from any maker's model; licence: the app's own"), "{kept}");
        assert!(
            kept.contains("LiveSPICE offers IS 2.52 nA, N 1.752 for it (MIT; Copyright (c) 2013 Dillon Sharlet)"),
            "{kept}"
        );
        let again = home.run(&["parts", "live", "1N914"]).unwrap();
        assert!(again.ends_with("nothing was different"), "{again}");
        let shown = home.run(&["parts", "show", "1N914"]).unwrap();
        assert!(
            shown.contains("  live figures: IS 2.50 nA, N 1.75, ")
                && shown.contains("    got: read from the model D_SIGNAL on "),
            "{shown}"
        );
        // What cannot be.
        for (arguments, why) in [
            (vec!["parts", "live"], "say which part"),
            (
                vec!["parts", "live", "TL072"],
                "`daudio parts live TL072 --stated` does that",
            ),
            (
                vec!["parts", "live", "POT-16MM-A"],
                "no device's equations for a potentiometer",
            ),
            (
                vec!["parts", "live", "1N914", "--stated"],
                "figures a record states are made a model for an op-amp",
            ),
            (
                vec!["parts", "live", "1N914", "--take", "livespice", "--forget"],
                "one of `--take`, `--given`, `--stated` and `--forget` at a time",
            ),
            (
                vec!["parts", "live", "1N914", "--take", "nowhere"],
                "is not a source that comes with the app",
            ),
            (
                vec!["parts", "live", "1N914", "--given", r#"{"device": "d", "how": "typed", "params": {"is": "1e-9"}}"#],
                "where the figures came from is not said",
            ),
        ] {
            let refused = home.run(&arguments).unwrap_err();
            assert!(refused.contains(why), "{arguments:?}: {refused}");
        }
        let told = home.tools(&[
            ("parts_live", json!({ "id": "1N914", "forget": true })),
            ("parts_live", json!({ "id": "1N914" })),
            ("parts_live", json!({ "all": true })),
        ]);
        assert!(
            both(&told[0]).unwrap().contains("no live figures are kept for it"),
            "{told:?}"
        );
        assert!(both(&told[1]).unwrap().contains("read from the model D_SIGNAL"), "{told:?}");
        // Every other part with a model the engine plays gets its own.
        let all = both(&told[2]).unwrap();
        assert!(all.contains("2N5088: IS ") && all.contains("J201: VTO "), "{all}");
        assert!(!all.contains("1N914: "), "{all}");
        assert_eq!(
            home.run(&["parts", "live", "--all"]).unwrap(),
            "every part that has a model the live engine plays has its figures"
        );
        // The bill says them for the line of the booster's transistor.
        let bill = home
            .run(&["bom", "show", "--no-run", "--project", "booster"])
            .unwrap();
        assert!(
            bill.contains("    live: IS ") && bill.contains("read from the model QN_SMALL on "),
            "{bill}"
        );
    });
}
