//! `daudio board`: a board started from a project's circuit, its
//! footprints set, and what is left to do following the circuit; the
//! tools saying what the commands say.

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
    /// A projects repository with one project, the booster.
    fn new() -> Self {
        let home = Self {
            dir: TempDir::new().unwrap(),
        };
        home.run(&["projects", "init"]).unwrap();
        home.run(&["projects", "new", "booster"]).unwrap();
        let fixture = format!(
            "{}/../../fixtures/circuits/booster.json",
            env!("CARGO_MANIFEST_DIR")
        );
        fs::copy(fixture, home.project().join("circuit.json")).unwrap();
        home
    }

    fn repository(&self) -> PathBuf {
        self.dir.path().join("Devel/dreamer-audio-projects")
    }

    fn project(&self) -> PathBuf {
        self.repository().join("projects/booster")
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

    /// `daudio board ...` on the booster.
    fn board(&self, arguments: &[&str]) -> Result<String, String> {
        self.run(&[&["board", "--project", "booster"], arguments].concat())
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
                // A picture's answer is the image, then what it shows.
                let text = result["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find_map(|part| part["text"].as_str())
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

/// A footprint written for this test, in KiCad's form.
const JACK: &str = "(footprint \"Ours:Jack_6.35\" (descr \"a quarter-inch jack\")\n  \
    (pad \"T\" thru_hole circle (at 0 0) (size 3 3) (drill 1.5) (layers \"*.Cu\"))\n  \
    (pad \"S\" thru_hole circle (at 0 6.5) (size 3 3) (drill 1.5) (layers \"*.Cu\"))\n  \
    (fp_rect (start -6 -3) (end 6 12) (layer \"F.CrtYd\") (width 0.05)))\n";

#[test]
fn a_board_is_started_from_the_circuit_and_follows_it() {
    let home = Home::new();
    let file = home.project().join("board.json");

    // Before there is one, that is said, with what to do.
    let none = home.board(&[]).unwrap_err();
    assert_eq!(
        none,
        "daudio: the project has no board yet: `daudio board new` starts one from its circuit"
    );
    assert!(!file.exists());

    // Started: a line for each footprint chosen, then what is left.
    let made = home.board(&["new", "--size", "60x40", "--no-run"]).unwrap();
    let lines: Vec<&str> = made.lines().collect();
    assert_eq!(lines[0], "booster:");
    assert_eq!(lines[1], "  C1 (capacitor, 100n) has the footprint BOX-5");
    assert_eq!(lines[4], "  Q1 (npn, 2N5088) has the footprint TO-92");
    // The circuit was not run, so what has no rating on record has the
    // usual of its kind, which is said with what each is taken to stand.
    assert_eq!(
        lines[9],
        "  sized by the usual, ours, where no part's record says and no run at rest was given: \
         C1 for 63.0 V, C2 for 63.0 V, C3 for 63.0 V, R1 for 250 mW, R2 for 250 mW; a \
         capacitor's is half again what the supplies give and at least 16 V for a can, 63 V for \
         a film one. Choose a part, say a footprint, or see `faults` hold them to a run"
    );
    assert_eq!(
        lines[10],
        "  port in (net in) has a pad for its wire, WIRE-1"
    );
    assert_eq!(lines[13], "  pad gnd is on net gnd, as WIRE-1");
    assert_eq!(
        lines[14],
        "  the board's outline has 4 corners and fits in 60 by 40 mm"
    );
    assert_eq!(
        lines[15],
        "  the circuit was not run at rest (it was asked not to be): a part with no rating on \
         record has the usual footprint of its kind, and what was routed has the rule set's \
         widths and clearance; `daudio board faults` holds both to a run"
    );
    assert_eq!(lines[16], "left to do (12):");
    assert_eq!(
        lines[17],
        "  12 things have no place yet: C1, C2, C3, Q1, R1, R2, RV1, SW1, port 9V, port in, \
         port out, pad gnd"
    );
    assert_eq!(lines.len(), 18);
    // The file is the fixture's board, with its edge.
    let fixture = fs::read_to_string(format!(
        "{}/../../fixtures/boards/booster.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        fixture.replace(
            "\"outline\": []",
            "\"outline\": [[0, 0], [60000, 0], [60000, 40000], [0, 40000]]"
        )
    );
    let again = home.board(&["new"]).unwrap_err();
    assert!(again.contains("the project has a board already"), "{again}");

    // Shown: the board in words, and the tool says the same.
    let shown = home.board(&[]).unwrap();
    assert!(
        shown.starts_with(
            "booster:\nboard: 60 by 40 mm, 2 copper layers; 12 things on it, 0 placed; 0 tracks, \
             0 vias, 0 zones\n  C1 (capacitor, 100n): BOX-5, not placed\n"
        ),
        "{shown}"
    );
    assert_eq!(home.board(&["show"]).unwrap(), shown);
    assert_eq!(
        home.board(&["check"]).unwrap(),
        "booster: the board file is sound"
    );
    let (fine, left, _) = home.ran(&["board", "--project", "booster", "left"]);
    assert!(
        !fine,
        "something is left, and the command says so by how it ends"
    );
    assert_eq!(left, format!("booster:\n{}\n{}", lines[16], lines[17]));
    let said = home.tools(&[
        ("board_read", json!({ "project": "booster" })),
        ("board_left", json!({ "project": "booster" })),
        (
            "board_footprints",
            json!({ "project": "booster", "words": ["tube"] }),
        ),
    ]);
    assert_eq!(said[0].as_deref().unwrap().trim_end(), shown);
    assert_eq!(said[1].as_deref().unwrap().trim_end(), left);
    assert_eq!(
        said[2].as_deref().unwrap().trim_end(),
        home.board(&["footprints", "tube"]).unwrap()
    );

    // Footprints are set by name, whatever its case; the same again
    // changes nothing and does not touch the file.
    let set = home.board(&["footprint", "Q1", "to-126"]).unwrap();
    assert!(
        set.starts_with("booster:\n  Q1 has the footprint TO-126 (it had TO-92)\n"),
        "{set}"
    );
    let modified = fs::metadata(&file).unwrap().modified().unwrap();
    let same = home.board(&["footprint", "Q1", "TO-126"]).unwrap();
    assert!(
        same.starts_with("booster:\n  nothing changed\nleft to do (12):"),
        "{same}"
    );
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), modified);
    for (arguments, said) in [
        (
            &["footprint", "Q1", "TO-93"][..],
            "there is no footprint `TO-93`",
        ),
        (
            &["footprint", "Q9", "TO-92"],
            "there is no Q9 in the circuit or on the board",
        ),
        (
            &["layers", "3"],
            "a board has 2, 4 or 6 copper layers, not 3",
        ),
        (&["outline", "60"], "`60` is not a size"),
        (&["pad", "x", "nowhere"], "the circuit has no net `nowhere`"),
        (
            &["forget", "R1"],
            "R1 is in the circuit, and a board has every part of its circuit",
        ),
        (
            &["unimport", "DIP-8"],
            "the board has no footprint of its own called `DIP-8`",
        ),
    ] {
        let refused = home.board(arguments).unwrap_err();
        assert!(refused.contains(said), "{arguments:?}: {refused}");
    }
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), modified);

    // The edge, the layers, a pad for another wire.
    assert!(
        home.board(&["outline", "0,0", "70,0", "70,45", "0,45"])
            .unwrap()
            .contains("the board's outline has 4 corners and fits in 70 by 45 mm")
    );
    assert!(
        home.board(&["layers", "4"])
            .unwrap()
            .contains("the board has 4 copper layers")
    );
    assert!(
        home.board(&["pad", "shield", "gnd"])
            .unwrap()
            .contains("pad shield is on net gnd, as WIRE-1")
    );
    assert!(
        home.board(&["forget", "pad:shield"])
            .unwrap()
            .contains("pad shield is off the board")
    );

    // A footprint of the board's own, from a KiCad file, with where it
    // is from and its licence; without them it is not read.
    let jack = home.dir.path().join("jack.kicad_mod");
    fs::write(&jack, JACK).unwrap();
    let jack = jack.to_str().unwrap();
    let unlicensed = home
        .board(&[
            "import",
            jack,
            "--source",
            "made for the test",
            "--licence",
            " ",
        ])
        .unwrap_err();
    assert!(
        unlicensed.contains("say where the footprint is from and its licence"),
        "{unlicensed}"
    );
    let imported = home
        .board(&[
            "import",
            jack,
            "--source",
            "made for the test",
            "--licence",
            "CC0-1.0",
        ])
        .unwrap();
    assert!(
        imported.contains(
            "the board has the footprint Jack_6.35: 2 pads, 12 by 15 mm; a quarter-inch jack"
        ),
        "{imported}"
    );
    assert!(
        home.board(&["footprint", "port:out", "jack_6.35"])
            .unwrap()
            .contains("port out has the footprint Jack_6.35 (it had WIRE-1)")
    );
    let one = home.board(&["footprints", "Jack_6.35"]).unwrap();
    assert!(
        one.contains("  pad S: round 3 by 3 mm at 0, 6.5 mm, a hole of 1.5 mm"),
        "{one}"
    );
    assert!(one.ends_with("  from made for the test, CC0-1.0"), "{one}");
    assert!(
        home.board(&["footprints", "jack"])
            .unwrap()
            .ends_with("(the board's own)")
    );
    let used = home.board(&["unimport", "Jack_6.35"]).unwrap_err();
    assert!(
        used.contains("Jack_6.35 is the footprint of port out"),
        "{used}"
    );
    let not_one = home.dir.path().join("not.kicad_mod");
    fs::write(&not_one, "(kicad_pcb)").unwrap();
    let refused = home
        .board(&[
            "import",
            not_one.to_str().unwrap(),
            "--source",
            "x",
            "--licence",
            "y",
        ])
        .unwrap_err();
    assert!(refused.contains("it is not a KiCad footprint"), "{refused}");

    // The circuit changes: the board says what it has to do, and the
    // tools change it as the commands do.
    home.run(&[
        "circuit",
        "--project",
        "booster",
        "add",
        "R3",
        "resistor",
        "1k",
        "1=out",
        "2=gnd",
    ])
    .unwrap();
    home.run(&["circuit", "--project", "booster", "remove", "C3"])
        .unwrap();
    let (_, left, _) = home.ran(&["board", "--project", "booster", "left"]);
    assert!(
        left.contains("  R3 (resistor, 1k) has no footprint: it is not on the board\n"),
        "{left}"
    );
    assert!(
        left.contains("  C3 is on the board, and the circuit no longer has it"),
        "{left}"
    );
    let said = home.tools(&[
        ("board_edit", json!({ "project": "booster", "run": false, "ops": [{ "op": "fill" }, { "op": "prune" }] })),
        ("board_edit", json!({ "project": "booster", "ops": [{ "op": "footprint", "ref": "R3", "footprint": "nothing" }] })),
        ("board_edit", json!({ "project": "booster", "ops": [] })),
        ("board_left", json!({ "project": "booster" })),
    ]);
    assert!(
        said[0].as_deref().unwrap().starts_with(
            "booster:\n  R3 (resistor, 1k) has the footprint AXIAL-10.16\n  sized by the usual, \
             ours, where no part's record says and no run at rest was given: R3 for 250 mW. \
             Choose a part, say a footprint, or see `faults` hold them to a run\n  C3 is off the \
             board\n  the circuit was not run at rest (it was asked not to be): "
        ),
        "{:?}",
        said[0]
    );
    assert!(
        said[1]
            .as_ref()
            .unwrap_err()
            .contains("there is no footprint `nothing`")
    );
    assert!(said[2].as_ref().unwrap_err().contains("`ops` is empty"));
    let left = said[3].as_deref().unwrap();
    assert!(
        !left.contains("no footprint") && !left.contains("no longer has"),
        "{left}"
    );
    // As JSON, for a program: the board, what is left, the pads.
    let json: Value = serde_json::from_str(&home.board(&["--json"]).unwrap()).unwrap();
    assert_eq!(json["project"], "booster");
    assert_eq!(json["board"]["layers"], 4);
    assert_eq!(json["board"]["footprints"][0]["licence"], "CC0-1.0");
    assert!(json["left"].as_array().unwrap().len() >= 12);
}

/// A switch that stays on the face of its box is said to be off the
/// board, by the command and by the tool: it is asked no footprint, and
/// each of its wires a pad.
#[test]
fn what_is_not_on_the_board_is_said_and_wired_to_its_pads() {
    let home = Home::new();
    home.board(&["new", "--size", "50x30", "--no-run"]).unwrap();
    assert_eq!(
        home.board(&["off"]).unwrap(),
        "booster: nothing is said to be off the board"
    );
    let off = home.board(&["off", "SW1", "--where", "the face"]).unwrap();
    assert!(
        off.contains(
            "  SW1 is off the board, on the face (it had the footprint TOGGLE-3, not placed)\n  \
             SW1.1 (net o) has no pad on the board for its wire: `daudio board pad NAME o` \
             makes one\n"
        ),
        "{off}"
    );
    home.board(&["pad", "bright-a", "o"]).unwrap();
    home.board(&["pad", "bright-b", "sw"]).unwrap();
    let left = home.ran(&["board", "--project", "booster", "left"]).1;
    assert!(!left.contains("SW1") && !left.contains("wire"), "{left}");
    assert_eq!(
        home.board(&["off"]).unwrap(),
        "booster:\n  SW1 (switch_spst): off the board, on the face\n    SW1.1 (net o) goes to \
         pad bright-a\n    SW1.2 (net sw) goes to pad bright-b"
    );
    let shown = home.board(&[]).unwrap();
    assert!(shown.contains("; 1 thing off the board\n"), "{shown}");
    assert!(
        shown.contains("    SW1.2 (net sw) goes to pad bright-b\n"),
        "{shown}"
    );
    for (arguments, said) in [
        (
            &["off", "SW1", "--to", "1=bright-b"][..],
            "pad bright-b is on net sw, and SW1.1 is on o",
        ),
        (&["off", "SW1", "--to", "1"], "`1` is not PIN=PAD"),
        (&["off", "--where", "x"], "say what is off the board"),
        (&["off", "net:nowhere"], "the circuit has no net `nowhere`"),
        (&["on", "R1"], "R1 is not said to be off the board"),
        (
            &["footprint", "SW1", "WIRE-2"],
            "SW1 is said to be off the board, where it has no footprint",
        ),
    ] {
        let refused = home.board(arguments).unwrap_err();
        assert!(refused.contains(said), "{arguments:?}: {refused}");
    }
    let made = home.tools(&[
        (
            "board_edit",
            json!({ "project": "booster", "run": false, "ops": [
                { "op": "off", "port": "out" }, { "op": "off", "net": "vcc" },
                { "op": "on", "ref": "SW1" }, { "op": "fill" },
            ] }),
        ),
        ("board_read", json!({ "project": "booster" })),
    ]);
    let edited = made[0].as_deref().unwrap();
    assert!(
        edited.contains("  SW1 is on the board again: `fill` gives it a footprint\n"),
        "{edited}"
    );
    assert!(
        edited.contains("  net vcc is wired off the board: it gets no copper"),
        "{edited}"
    );
    let read = made[1].as_deref().unwrap();
    assert!(
        read.contains("  port out: off the board\n") && read.contains("; 2 things off the board"),
        "{read}"
    );
}

/// A hole for a screw and words on the board, by the commands and by
/// the tool, and in what a maker is given.
#[test]
fn a_hole_and_words_are_put_on_the_board_and_given_to_a_maker() {
    let home = Home::new();
    home.board(&["new", "--size", "50x30", "--no-run"]).unwrap();
    let hole = home
        .board(&["hole", "3.5,3.5", "3.2", "--clear", "2"])
        .unwrap();
    assert!(
        hole.contains(
            "  a hole of 3.2 mm at 3.5, 3.5 mm, not plated, with 2 mm about it kept clear of \
             copper\n"
        ),
        "{hole}"
    );
    let plated = home.board(&["hole", "3.5,3.5", "3.2", "--plated"]).unwrap();
    assert!(
        plated.contains("  a hole of 3.2 mm at 3.5, 3.5 mm, plated, with 2 mm about it kept"),
        "{plated}"
    );
    let words = home
        .board(&["text", "25,3", "REV A", "--size", "1.5", "--side", "back"])
        .unwrap();
    assert!(
        words.contains("  `REV A` is printed at 25, 3 mm on the back, 1.5 mm tall\n"),
        "{words}"
    );
    for (arguments, said) in [
        (&["hole", "9,9"][..], "there is no hole at 9, 9 mm"),
        (&["hole", "9", "3"], "`9` is not a place"),
        (
            &["text", "9,9"],
            "there are no words at 9, 9 mm on the front",
        ),
    ] {
        let refused = home.board(arguments).unwrap_err();
        assert!(refused.contains(said), "{arguments:?}: {refused}");
    }
    let made = home.tools(&[(
        "board_edit",
        json!({ "project": "booster", "run": false, "ops": [
            { "op": "hole", "at": [46500, 26500], "drill": 3200 },
            { "op": "text", "at": [25000, 3000], "side": "back" },
            { "op": "place_all" },
        ] }),
    )]);
    let edited = made[0].as_deref().unwrap();
    assert!(
        edited.contains("  a hole of 3.2 mm at 46.5, 26.5 mm, not plated\n")
            && edited.contains("  `REV A` at 25, 3 mm on the back is gone\n"),
        "{edited}"
    );
    // Both holes are drilled, each in the file of its kind.
    let out = home.dir.path().join("made");
    home.board(&["export", out.to_str().unwrap()]).unwrap();
    let read = |name: &str| fs::read_to_string(out.join(name)).unwrap();
    // A drill file's Y grows upwards, from the board's lower edge.
    let (bare, walled) = (read("booster-NPTH.drl"), read("booster-PTH.drl"));
    assert!(bare.contains("X46.500Y3.500"), "{bare}");
    assert!(walled.contains("X3.500Y26.500"), "{walled}");
}

/// A net's voltage is said where the circuit does not say it, a table
/// of spacing is given by its name, and the check says whose figures
/// it went by.
#[test]
fn a_nets_voltage_and_a_table_of_spacing_are_said_and_the_check_says_whose_figures() {
    let home = Home::new();
    home.board(&["new", "--size", "50x30", "--no-run"]).unwrap();
    let said = home.board(&["volts", "c", "325", "--ac"]).unwrap();
    assert!(
        said.contains(
            "  c is taken to be at 325 V alternating, 460 V at its peak either way: copper is \
             spaced for that\n"
        ),
        "{said}"
    );
    let tabled = home
        .board(&["spacing", "the works table", "50=0.6", "400=3"])
        .unwrap();
    assert!(
        tabled.contains(
            "  spacing for voltage is held to the table given as the works table too, as it \
             was given and where it asks more than the tool's own figures: 0.6 mm to 50 V, 3 mm \
             to 400 V\n"
        ),
        "{tabled}"
    );
    let (_, faults, _) = home.ran(&["board", "--project", "booster", "faults", "--no-run"]);
    assert!(
        faults.contains(
            "note: the circuit was not run at rest (it was asked not to be): widths are not \
             held to their currents, nor spacing to the voltage between nets but for the nets \
             the board says the voltage of\n"
        ),
        "{faults}"
    );
    assert!(
        faults.contains(
            "note: spacing for voltage is by the tool's own figures, after IPC-2221's table \
             for bare conductors on the outside of a board: they are no safety standard's, and \
             the table given as the works table is held beside them as it was given. A net is \
             taken by what the board says of c. The board's edge and a screw in one of its \
             holes are taken to be at the ground's"
        ),
        "{faults}"
    );
    // By the tool, and taken away again.
    let made = home.tools(&[(
        "board_edit",
        json!({ "project": "booster", "run": false, "ops": [
            { "op": "volts", "net": "c" },
            { "op": "spacing" },
        ] }),
    )]);
    let edited = made[0].as_deref().unwrap();
    assert!(
        edited.contains("  the board says nothing of what c is at again\n")
            && edited.contains("  the table given as the works table is held no more"),
        "{edited}"
    );
    let (_, faults, _) = home.ran(&["board", "--project", "booster", "faults", "--no-run"]);
    assert!(!faults.contains("spacing for voltage"), "{faults}");
    for (arguments, why) in [
        (
            &["spacing", "a table", "150:1.6"][..],
            "`150:1.6` is not a row",
        ),
        (
            &["spacing", "a table"],
            "a table of spacing has from 1 to 40 rows",
        ),
        (
            &["volts", "nowhere", "5"],
            "the circuit has no net `nowhere`",
        ),
        (&["spacing", "none"], "the board has no table of spacing"),
    ] {
        let refused = home.board(arguments).unwrap_err();
        assert!(refused.contains(why), "{arguments:?}: {refused}");
    }
}

#[test]
fn a_new_board_and_its_tools_work_on_a_project_named_to_them() {
    let home = Home::new();
    let made = home.tools(&[
        ("board_read", json!({ "project": "booster" })),
        (
            "board_new",
            json!({ "project": "booster", "size": "50x30", "run": false }),
        ),
        ("board_new", json!({ "project": "booster" })),
        ("board_footprints", json!({ "words": ["DIP-8"] })),
        (
            "board_import",
            json!({ "project": "booster", "file": "/nowhere/x.kicad_mod",
                                 "source": "x", "licence": "y" }),
        ),
        ("board_new", json!({ "project": "booster", "size": "50" })),
    ]);
    assert!(
        made[0]
            .as_ref()
            .unwrap_err()
            .contains("the project has no board yet")
    );
    let started = made[1].as_deref().unwrap();
    assert!(
        started.contains("the board's outline has 4 corners and fits in 50 by 30 mm"),
        "{started}"
    );
    // With the two lines that say the circuit was not run and what
    // the parts were then sized by.
    assert_eq!(started.trim_end().lines().count(), 18);
    assert!(
        made[2]
            .as_ref()
            .unwrap_err()
            .contains("the project has a board already")
    );
    assert!(made[3].as_deref().unwrap().starts_with("DIP-8: 8 pads, "));
    assert!(
        made[4]
            .as_ref()
            .unwrap_err()
            .contains("/nowhere/x.kicad_mod: ")
    );
    assert!(made[5].as_ref().unwrap_err().contains("`50` is not a size"));
}

/// A picture of the board, by the command and by the tool: the pane's
/// pieces in a file, from either side, with only the layers asked for.
#[test]
fn a_board_is_rendered_to_files_and_shown_to_the_agent() {
    let home = Home::new();
    // No board, no picture.
    let refused = home.board(&["render"]).unwrap_err();
    assert!(refused.contains("no board"), "{refused}");
    let answers = home.tools(&[("board_picture", json!({ "project": "booster" }))]);
    assert!(answers[0].as_ref().unwrap_err().contains("no board"));

    home.board(&["new", "--size", "50x30"]).unwrap();
    let out = home.dir.path().join("out");
    fs::create_dir(&out).unwrap();
    let file = |name: &str| out.join(name).display().to_string();
    let said = home
        .board(&[
            "render",
            "--svg",
            &file("board.svg"),
            "--png",
            &file("board.png"),
            "--pdf",
            &file("board.pdf"),
        ])
        .unwrap();
    assert_eq!(said.lines().count(), 3, "{said}");
    assert!(said.starts_with("booster: wrote "), "{said}");
    let svg = fs::read_to_string(out.join("board.svg")).unwrap();
    for wanted in [
        "data-key=\"edge\"",
        "data-key=\"part:Q1\"",
        "data-key=\"port:in\"",
        "data-key=\"pad:gnd\"",
        "data-key=\"tray\"",
        // The sheet's corner says whose it is and from which side.
        "<text class=\"title\"",
        "from the front",
        // Dark on white unless asked.
        "fill=\"#ffffff\"",
    ] {
        assert!(svg.contains(wanted), "{wanted}");
    }
    assert!(!svg.contains("var(--"));
    assert!(
        fs::read(out.join("board.png"))
            .unwrap()
            .starts_with(b"\x89PNG")
    );
    assert!(
        fs::read(out.join("board.pdf"))
            .unwrap()
            .starts_with(b"%PDF")
    );

    // With no file it prints the picture; from the back, in the pane's
    // colours, without the title block.
    let printed = home
        .board(&["render", "--back", "--dark", "--no-title"])
        .unwrap();
    assert!(printed.starts_with("<svg "), "{printed}");
    assert!(printed.contains("fill=\"#11151a\"") && !printed.contains("class=\"title\""));
    assert!(printed.contains(" behind"));
    assert_ne!(printed, svg);

    // Only a layer the board has.
    home.board(&["render", "--layer", "back"]).unwrap();
    let refused = home.board(&["render", "--layer", "inner1"]).unwrap_err();
    assert!(
        refused.contains("no layer `inner1`") && refused.contains("front, back"),
        "{refused}"
    );
    let refused = home.board(&["render", "--scale", "0"]).unwrap_err();
    assert!(refused.contains("--scale"), "{refused}");

    // The tool answers with the image and a line saying what it shows.
    let answers = home.tools(&[
        ("board_picture", json!({ "project": "booster" })),
        (
            "board_picture",
            json!({ "project": "booster", "side": "back", "layers": ["back"] }),
        ),
        (
            "board_picture",
            json!({ "project": "booster", "side": "top" }),
        ),
        (
            "board_picture",
            json!({ "project": "booster", "layers": ["inner3"] }),
        ),
    ]);
    let front = answers[0].as_ref().unwrap();
    assert!(
        front.starts_with("booster: the board from the front, ") && front.contains(" pixels, "),
        "{front}"
    );
    assert!(
        answers[1]
            .as_ref()
            .unwrap()
            .starts_with("booster: the board from the back, ")
    );
    assert!(answers[2].as_ref().unwrap_err().contains("front or back"));
    assert!(
        answers[3]
            .as_ref()
            .unwrap_err()
            .contains("no layer `inner3`")
    );
}

#[test]
fn a_board_is_placed_by_commands_and_by_the_tools() {
    let home = Home::new();
    let file = home.project().join("board.json");
    home.board(&["new"]).unwrap();

    // The enclosures there are, to the command and to the agent alike.
    let listed = home.board(&["enclosures"]).unwrap();
    assert!(
        listed.contains("125B: 65.5 by 121.2 by 39.8 mm, a board of 58 by 62 mm"),
        "{listed}"
    );
    let answers = home.tools(&[("board_enclosures", json!({}))]);
    assert_eq!(answers[0].as_ref().unwrap().trim_end(), listed.trim_end());

    // A box, then everything at once.
    let boxed = home.board(&["enclosure", "1590b"]).unwrap();
    assert!(
        boxed.contains("the board is for the 1590B: 53 by 50 mm"),
        "{boxed}"
    );
    let placed = home.board(&["place-all"]).unwrap();
    assert!(
        placed.contains("on the front in columns from the left"),
        "{placed}"
    );
    let board: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(board["enclosure"], "1590B");
    assert!(
        board["parts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|part| part["at"].is_array()),
        "{board}"
    );
    // Work is left (the routing), so the command ends as a check does.
    let (_, left, _) = home.ran(&["board", "--project", "booster", "left"]);
    assert!(left.contains("not routed"), "{left}");
    for word in ["no place", "same room", "over the board's edge"] {
        assert!(!left.contains(word), "{left}");
    }
    // Again changes nothing, and the file is not written.
    let before = fs::read_to_string(&file).unwrap();
    home.board(&["place-all"]).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), before);

    // One thing at a time, in millimetres.
    let said = home
        .board(&["place", "R1", "20,12.7", "--side", "back", "--rot", "90"])
        .unwrap();
    assert!(
        said.contains("R1 is at 20, 12.7 mm on the back, turned 90°"),
        "{said}"
    );
    let said = home.board(&["turn", "R1", "180"]).unwrap();
    assert!(said.contains("R1 is turned to 180°"), "{said}");
    let said = home.board(&["flip", "R1"]).unwrap();
    assert!(said.contains("R1 is on the front"), "{said}");
    let said = home.board(&["move", "-2.54,1.27", "R1", "R2"]).unwrap();
    assert!(
        said.contains("2 things are moved by -2.54, 1.27 mm"),
        "{said}"
    );
    let said = home
        .board(&["align", "row", "R1", "R2", "--at", "14"])
        .unwrap();
    assert!(
        said.contains("2 things are in one row, at y 14 mm"),
        "{said}"
    );
    let said = home.board(&["lock", "R1"]).unwrap();
    assert!(said.contains("R1 stays where it is"), "{said}");
    let said = home.board(&["unlock", "R1"]).unwrap();
    assert!(said.contains("R1 can be placed again"), "{said}");
    let said = home.board(&["unplace", "R2"]).unwrap();
    assert!(said.contains("R2 has no place"), "{said}");
    let board: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    let part = |name: &str| {
        board["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|part| part["ref"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(
        part("R1"),
        json!({ "ref": "R1", "footprint": "AXIAL-10.16", "at": [17460, 14000], "rot": 180 })
    );
    assert!(part("R2")["at"].is_null());

    // An area kept free, by its corners; what is in it is said.
    let said = home
        .board(&[
            "keepout",
            "heatsink",
            "10,10",
            "30,20",
            "--why",
            "the heatsink",
        ])
        .unwrap();
    assert!(
        said.contains(
            "nothing is to be placed in heatsink: 20 by 10 mm at 10, 10 mm (the heatsink)"
        ),
        "{said}"
    );
    assert!(
        said.contains("R1 is in heatsink, where nothing is to be placed (the heatsink)"),
        "{said}"
    );
    let said = home.board(&["keepout", "heatsink"]).unwrap();
    assert!(said.contains("the keep-out heatsink is gone"), "{said}");

    // What cannot be carried out changes nothing.
    let before = fs::read_to_string(&file).unwrap();
    for (arguments, wanted) in [
        (vec!["place", "R1", "twelve"], "`twelve` is not a place"),
        (vec!["place", "R99", "1,1"], "R99 is not on the board"),
        (vec!["enclosure", "1590Z"], "there is no enclosure `1590Z`"),
        (
            vec!["keepout", "tube", "1,1"],
            "an area is two opposite corners",
        ),
        (vec!["align", "slant", "R1"], "a row or a column"),
    ] {
        let refused = home.board(&arguments).unwrap_err();
        assert!(refused.contains(wanted), "{refused}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), before);

    // The agent does the same with operations, in micrometres.
    let answers = home.tools(&[
        (
            "board_edit",
            json!({ "project": "booster", "ops": [
                { "op": "enclosure" },
                { "op": "outline", "points": [[0, 0], [50000, 0], [50000, 40000], [0, 40000]] },
                { "op": "keepout", "name": "tube", "area": [2000, 30000, 14000, 38000] },
                { "op": "place_all" },
                { "op": "lock", "things": ["Q1"] },
            ] }),
        ),
        ("board_left", json!({ "project": "booster" })),
    ]);
    let edited = answers[0].as_ref().unwrap();
    assert!(
        edited.contains("the board is for no enclosure (it was for the 1590B)"),
        "{edited}"
    );
    assert!(edited.contains("Q1 stays where it is"), "{edited}");
    let left = answers[1].as_ref().unwrap();
    for word in [
        "no place",
        "same room",
        "over the board's edge",
        "is in tube",
    ] {
        assert!(!left.contains(word), "{left}");
    }
}

#[test]
fn a_board_is_routed_and_held_to_its_rules_by_commands_and_tools() {
    let home = Home::new();
    let file = home.project().join("board.json");
    home.board(&["new"]).unwrap();
    home.board(&["enclosure", "1590B"]).unwrap();
    home.board(&["place-all"]).unwrap();

    // Not routed yet: the check says so, with a place, and ends badly.
    let (fine, said, _) = home.ran(&["board", "--project", "booster", "faults", "--no-run"]);
    assert!(!fine);
    assert!(
        said.contains("unrouted: net c has 3 connections not routed, the first, at "),
        "{said}"
    );
    assert!(
        said.contains("note: the circuit was not run at rest (it was asked not to be)"),
        "{said}"
    );

    // The rule sets there are, to the command and the agent alike.
    let sets = home.board(&["rules"]).unwrap();
    assert!(
        sets.starts_with("default: roomy enough for any maker"),
        "{sets}"
    );
    assert!(
        sets.contains("oshpark: OSH Park, two layers; clearance 0.153 mm"),
        "{sets}"
    );
    let answers = home.tools(&[("board_rules", json!({}))]);
    assert_eq!(answers[0].as_ref().unwrap().trim_end(), sets.trim_end());

    // Everything at once.
    let routed = home.board(&["route-all"]).unwrap();
    assert!(
        routed.contains("14 of 14 connections are routed"),
        "{routed}"
    );
    assert!(routed.contains("nothing is left to do"), "{routed}");
    let passed = home.board(&["faults", "--no-run"]).unwrap();
    assert!(passed.contains("the board passes its rules"), "{passed}");
    let board: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert!(board["tracks"].as_array().unwrap().len() >= 14);
    // Again writes nothing.
    let before = fs::read_to_string(&file).unwrap();
    home.board(&["route-all"]).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), before);

    // One net taken away and made again by hand: a way looked for, a
    // track along points, a via, a width, a pour.
    let said = home.board(&["unroute", "vcc"]).unwrap();
    assert!(said.contains("of vcc are gone"), "{said}");
    let (_, said, _) = home.ran(&["board", "--project", "booster", "route", "port 9V", "R2.1"]);
    assert!(
        said.contains("port 9V is joined to R2.1 on vcc, 0.6 mm wide"),
        "{said}"
    );
    let (_, said, _) = home.ran(&[
        "board",
        "--project",
        "booster",
        "width",
        "class:supply",
        "0.8",
    ]);
    assert!(
        said.contains("the tracks of every supply net are to be 0.8 mm wide"),
        "{said}"
    );
    let (fine, said, _) = home.ran(&["board", "--project", "booster", "faults", "--no-run"]);
    assert!(!fine);
    assert!(
        said.contains("width: a track of vcc is 0.6 mm wide, and its net is to have 0.8 mm, at "),
        "{said}"
    );
    // Laid again, it is as wide as its net is to be.
    home.board(&["unroute", "vcc"]).unwrap();
    let (_, said, _) = home.ran(&["board", "--project", "booster", "route", "port 9V", "R2.1"]);
    assert!(
        said.contains("port 9V is joined to R2.1 on vcc, 0.8 mm wide"),
        "{said}"
    );
    home.board(&["width", "class:supply"]).unwrap();
    home.board(&["rules", "jlcpcb", "--also", "separation"])
        .unwrap();
    let board: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        board["rules"],
        json!({ "set": "jlcpcb", "also": ["separation"] })
    );
    home.board(&["rules", "default", "--also", "none"]).unwrap();
    let board: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert!(board["rules"].is_null());

    let said = home
        .board(&[
            "route", "--net", "vcc", "--layer", "back", "1.5,1.5", "1.5,3",
        ])
        .unwrap();
    assert!(
        said.contains("a track of vcc on the back, 0.6 mm wide, through 2 points"),
        "{said}"
    );
    let said = home.board(&["via", "vcc", "1.5,1.5"]).unwrap();
    assert!(
        said.contains("a via of vcc at 1.5, 1.5 mm, 0.8 mm with a hole of 0.4 mm"),
        "{said}"
    );
    let said = home.board(&["zone", "gnd", "back"]).unwrap();
    assert!(
        said.contains("the back is poured with gnd, inside 4 corners"),
        "{said}"
    );
    let said = home.board(&["unzone", "gnd", "back"]).unwrap();
    assert!(said.contains("1 pour of gnd is gone"), "{said}");
    let said = home.board(&["unroute", "--all"]).unwrap();
    assert!(said.contains("of every net are gone"), "{said}");
    let board: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert!(
        board["tracks"].as_array().unwrap().is_empty()
            && board["vias"].as_array().unwrap().is_empty()
    );

    // What cannot be carried out changes nothing.
    let before = fs::read_to_string(&file).unwrap();
    for (arguments, wanted) in [
        (vec!["route", "R1.1"], "a route is from one pad to another"),
        (
            vec!["route", "port in", "port out"],
            "a track joins pads of one net",
        ),
        (vec!["unroute"], "say the net, or --all"),
        (vec!["rules", "anyone"], "there is no rule set `anyone`"),
        (
            vec!["width", "class:loud", "0.5"],
            "a class is signal, supply or ground",
        ),
    ] {
        let refused = home.board(&arguments).unwrap_err();
        assert!(refused.contains(wanted), "{refused}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), before);

    // The agent: route everything and hold it to the rules, unrun.
    let answers = home.tools(&[
        (
            "board_edit",
            json!({ "project": "booster", "ops": [{ "op": "route_all" }] }),
        ),
        (
            "board_faults",
            json!({ "project": "booster", "run": false }),
        ),
    ]);
    assert!(
        answers[0]
            .as_ref()
            .unwrap()
            .contains("14 of 14 connections are routed")
    );
    let found = answers[1].as_ref().unwrap();
    assert!(
        found.contains("booster:\nthe board passes its rules"),
        "{found}"
    );
    assert!(
        found.contains("note: the circuit was not run at rest"),
        "{found}"
    );
}

#[test]
fn a_stripboard_is_laid_out_and_built_from_by_commands_and_tools() {
    let home = Home::new();
    let file = home.project().join("board.json");
    home.board(&["new"]).unwrap();
    // No stripboard yet: the list says how to get one.
    let said = home.board(&["strips"]).unwrap_err();
    assert!(said.contains("the board is not a stripboard"), "{said}");

    // Everything at once, and the check finds it equal to the circuit.
    let laid = home.board(&["strip-all"]).unwrap();
    assert!(
        laid.contains(
            "12 things are laid out on a stripboard of 9 holes by 8, with 4 cuts and 3 links"
        ),
        "{laid}"
    );
    assert!(laid.contains("nothing is left to do"), "{laid}");
    let passed = home.board(&["faults", "--no-run"]).unwrap();
    assert!(passed.contains("the board passes its rules"), "{passed}");
    let board: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(board["strips"]["across"], 9);
    assert_eq!(board["strips"]["cuts"].as_array().unwrap().len(), 4);
    // Again writes nothing.
    let before = fs::read_to_string(&file).unwrap();
    home.board(&["strip-all"]).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), before);

    // The list to build from, the same to the command and the agent.
    let list = home.board(&["strips"]).unwrap();
    assert!(
        list.contains("stripboard, 9 holes across and 8 down, the strips running across"),
        "{list}"
    );
    assert!(
        list.contains("\ncuts (4) ") && list.contains("\nlinks (3) "),
        "{list}"
    );
    let answers = home.tools(&[("board_strips", json!({ "project": "booster" }))]);
    assert_eq!(answers[0].as_ref().unwrap().trim_end(), list.trim_end());

    // By hand: a cut parts a net and the check says where; taking it
    // away mends it.
    let cut = board["strips"]["links"][0][0].clone();
    let (across, down) = (cut[0].as_u64().unwrap(), cut[1].as_u64().unwrap());
    let (from, to) = (format!("{across},{down}"), {
        let end = &board["strips"]["links"][0][1];
        format!("{},{}", end[0], end[1])
    });
    let said = home.board(&["unlink", &from, &to]).unwrap();
    assert!(
        said.contains(&format!("the link from hole {from} to {to} is gone")),
        "{said}"
    );
    let (fine, said, _) = home.ran(&["board", "--project", "booster", "faults", "--no-run"]);
    assert!(!fine);
    assert!(said.contains("unrouted: net "), "{said}");
    home.board(&["link", &from, &to]).unwrap();
    home.board(&["faults", "--no-run"]).unwrap();
    let said = home.board(&["cut", "1,7"]).unwrap();
    assert!(said.contains("the strip is cut at hole 1,7"), "{said}");
    let said = home.board(&["uncut", "1,7"]).unwrap();
    assert!(
        said.contains("the strip is whole again at hole 1,7"),
        "{said}"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&fs::read_to_string(&file).unwrap()).unwrap()["strips"],
        board["strips"]
    );

    // A part by its first lead's hole; what cannot be is said.
    let said = home.board(&["place", "R1", "--hole", "40,1"]).unwrap_err();
    assert!(said.contains("the board has no hole 40,1"), "{said}");
    let said = home.board(&["cut", "five"]).unwrap_err();
    assert!(said.contains("`five` is not a hole"), "{said}");
    let said = home.board(&["route-all"]).unwrap_err();
    assert!(
        said.contains("a stripboard has no tracks to route"),
        "{said}"
    );
    // Drawn from the back, the strips are there.
    let picture = home.project().join("strip.svg");
    home.board(&["render", "--back", "--svg", picture.to_str().unwrap()])
        .unwrap();
    assert!(
        fs::read_to_string(&picture)
            .unwrap()
            .contains("class=\"strip\"")
    );

    // A printed board again.
    let said = home.board(&["strips", "none"]).unwrap();
    assert!(
        said.contains("the board is a printed board again"),
        "{said}"
    );
    let said = home.board(&["strips", "24x12", "--run", "down"]).unwrap();
    assert!(
        said.contains("a stripboard of 24 holes across and 12 down, its strips running down"),
        "{said}"
    );
    let said = home.board(&["strips", "wide"]).unwrap_err();
    assert!(said.contains("`wide` is not a size in holes"), "{said}");
}

#[test]
fn what_a_maker_needs_is_written_by_a_command_and_a_tool() {
    let home = Home::new();
    home.board(&["new"]).unwrap();
    home.board(&["enclosure", "1590B"]).unwrap();
    home.board(&["place-all"]).unwrap();
    home.board(&["route-all"]).unwrap();
    let out = home.project().join("../made-for-a-test");
    let said = home.board(&["export", out.to_str().unwrap()]).unwrap();
    assert!(said.contains("booster: wrote 12 files"), "{said}");
    // A board with no holes without copper has no drill file for them,
    // and that is said.
    assert!(
        said.contains("no -NPTH.drl is written: the board has no holes without copper"),
        "{said}"
    );
    assert!(
        said.contains("hold it to its rules with `daudio board faults`"),
        "{said}"
    );
    let mut names: Vec<String> = fs::read_dir(&out)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "booster-B_Cu.gbr",
            "booster-B_Mask.gbr",
            "booster-B_Silk.gbr",
            "booster-Edge_Cuts.gbr",
            "booster-F_Cu.gbr",
            "booster-F_Mask.gbr",
            "booster-F_Silk.gbr",
            "booster-PTH.drl",
            "booster-bom.csv",
            "booster-drilling.pdf",
            "booster-place.csv",
            "booster.kicad_pcb",
        ]
    );
    let read = |name: &str| fs::read_to_string(out.join(name)).unwrap();
    assert!(
        read("booster-F_Cu.gbr").starts_with("%TF.GenerationSoftware,dreamer-audio,daudio*%\n")
    );
    assert!(read("booster-F_Cu.gbr").ends_with("M02*\n"));
    assert!(read("booster-PTH.drl").starts_with("M48\n"));
    assert!(read("booster.kicad_pcb").starts_with("(kicad_pcb (version 20211014)"));
    // The bill says each part's footprint.
    let bill = read("booster-bom.csv");
    let rows: Vec<&str> = bill.split("\r\n").collect();
    assert_eq!(
        rows[0],
        "Quantity,References,Kind,Value,Part,Description,Footprint,Fitted"
    );
    let q1 = rows.iter().find(|row| row.contains(",Q1,")).unwrap();
    assert!(q1.contains(",TO-92,yes"), "{q1}");
    // The template is a page of A4: 210 by 297 mm in points, so that a
    // millimetre on it is a millimetre.
    let template = fs::read(out.join("booster-drilling.pdf")).unwrap();
    assert!(template.starts_with(b"%PDF-"));
    // Kept where asked, to be looked at and measured by hand.
    if let Some(shots) = std::env::var_os("DAUDIO_PAGE_SHOTS") {
        fs::create_dir_all(&shots).unwrap();
        fs::write(
            PathBuf::from(&shots).join("booster-drilling.pdf"),
            &template,
        )
        .unwrap();
    }
    let text = String::from_utf8_lossy(&template);
    let at = text.find("/MediaBox").expect("a page with no size");
    let numbers: Vec<f64> = text[at..]
        .split(['[', ']'])
        .nth(1)
        .unwrap()
        .split_whitespace()
        .map(|number| number.parse().unwrap())
        .collect();
    assert!(
        (numbers[2] - 210.0 / 25.4 * 72.0).abs() < 0.1,
        "{numbers:?}"
    );
    assert!(
        (numbers[3] - 297.0 / 25.4 * 72.0).abs() < 0.1,
        "{numbers:?}"
    );

    // The same files again, byte for byte, and by the tool.
    let before: Vec<Vec<u8>> = names
        .iter()
        .map(|name| fs::read(out.join(name)).unwrap())
        .collect();
    let other = home.project().join("../made-by-the-tool");
    let answers = home.tools(&[(
        "board_export",
        json!({ "project": "booster", "directory": other.to_str().unwrap() }),
    )]);
    let answer = answers[0].as_ref().unwrap();
    assert!(answer.contains("booster: wrote 12 files"), "{answer}");
    assert!(
        answer.contains("no -NPTH.drl is written: the board has no holes without copper"),
        "{answer}"
    );
    for (name, bytes) in names.iter().zip(&before) {
        if name.ends_with(".pdf") {
            continue;
        }
        assert_eq!(&fs::read(other.join(name)).unwrap(), bytes, "{name}");
    }
    // Nothing was written into the project.
    assert!(!home.project().join("booster-F_Cu.gbr").exists());

    // Without a box there is no template, and a stripboard is not made
    // from files.
    home.board(&["enclosure", "none"]).unwrap();
    let plain = home.project().join("../made-without-a-box");
    let said = home.board(&["export", plain.to_str().unwrap()]).unwrap();
    assert!(said.contains("wrote 11 files"), "{said}");
    home.board(&["unroute", "--all"]).unwrap();
    home.board(&["strip-all"]).unwrap();
    let said = home
        .board(&["export", plain.to_str().unwrap()])
        .unwrap_err();
    assert!(
        said.contains("a stripboard is built by hand from its list"),
        "{said}"
    );
}

/// With ngspice, starting a board runs the circuit at rest first, and a
/// part with no rating on record is sized by what it must stand; left
/// unrun it gets the usual of its kind, and the check then says so.
#[test]
fn a_new_board_sizes_a_part_by_the_run_at_rest_and_faults_holds_a_usual_one_to_it() {
    let found = Command::new("ngspice").arg("--version").output().is_ok();
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
        return;
    }
    // The booster with a collector resistor of 100 ohms and its base
    // fed through 1 kilohm: the transistor is hard on, and the resistor
    // has most of the supply across it, a good half of a watt.
    let hot = |home: &Home| {
        let file = home.project().join("circuit.json");
        let mut circuit: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        for part in circuit["components"].as_array_mut().unwrap() {
            if part["ref"] == "R2" {
                part["value"] = json!("100");
            }
            if part["ref"] == "R1" {
                part["value"] = json!("1k");
            }
        }
        fs::write(&file, serde_json::to_string_pretty(&circuit).unwrap()).unwrap();
    };

    let home = Home::new();
    hot(&home);
    let made = home.board(&["new"]).unwrap();
    assert!(
        made.contains("R2 (resistor, 100) has the footprint AXIAL-")
            && !made.contains("R2 (resistor, 100) has the footprint AXIAL-10.16"),
        "{made}"
    );
    assert!(
        made.contains(
            "sized by the run at rest, with the bill of materials' room (1.25 times a voltage, \
             2 times a dissipation), where no part's record says: R2 for "
        ),
        "{made}"
    );
    assert!(!made.contains("was not run at rest"), "{made}");
    let (_, said, _) = home.ran(&["board", "--project", "booster", "faults"]);
    assert!(!said.contains("rating"), "{said}");

    // Left unrun, it is the usual quarter of a watt, which is said; and
    // the check, which runs the circuit, says what the run asks of it.
    let home = Home::new();
    hot(&home);
    let made = home.board(&["new", "--no-run"]).unwrap();
    assert!(
        made.contains("R2 (resistor, 100) has the footprint AXIAL-10.16"),
        "{made}"
    );
    assert!(
        made.contains("the circuit was not run at rest (it was asked not to be)"),
        "{made}"
    );
    let (fine, said, _) = home.ran(&["board", "--project", "booster", "faults"]);
    assert!(!fine);
    assert!(
        said.contains(
            "R2 has the footprint AXIAL-10.16, the usual for 250 mW, and the run at rest asks "
        ),
        "{said}"
    );
}

/// A board takes the room the project's own box leaves it: a chassis
/// folded from sheet gives it its outline, the box is told where the
/// board sits, and the enclosure then says that it fits and draws it.
#[test]
fn a_board_takes_the_room_of_the_projects_own_chassis() {
    let home = Home::new();
    home.board(&["new", "--no-run"]).unwrap();
    let project = ["--project", "booster"];
    // No box yet: there is no room to take.
    let none = home.board(&["enclosure", "project"]).unwrap_err();
    assert!(
        none.contains("the project has no box yet, so there is no room to take"),
        "{none}"
    );
    for arguments in [
        &[
            "enclosure",
            "shape",
            "folded",
            "200x120x50",
            "--thickness",
            "1.5",
        ][..],
        // Something deep under the top, a quarter of the way along.
        &[
            "enclosure",
            "place",
            "S1",
            "top",
            "50,60",
            "--kind",
            "switch",
            "--behind",
            "30",
        ],
    ] {
        let mut all = arguments.to_vec();
        all.extend(project);
        home.run(&all).unwrap();
    }
    // The switch's body is 1 mm clear of the board's left edge; the
    // room is from there to 1 mm short of the right wall and from wall
    // to wall the other way, taken down to the half millimetre.
    let took = home.board(&["enclosure", "project"]).unwrap();
    assert!(
        took.starts_with(
            "booster:\n  the board's outline has 4 corners and fits in 140 by 115 mm\n  that is \
             the room the project's box leaves under its top, inside its walls and clear of what \
             is on its panels, for a board 10.7 mm under the top whose parts stand 12 mm from \
             it, taken down to the half millimetre; a smaller board is `outline` with its own \
             size\n  in the box, the board is 57.35 mm from the left and 2.5 mm from the back, \
             10.7 mm under the top\n"
        ),
        "{took}"
    );
    // The enclosure says that it fits, and where.
    let shown = home
        .run(&["enclosure", "show", "--project", "booster"])
        .unwrap();
    assert!(
        shown.contains(
            "  the board, 140 mm by 115 mm, fits where it sits, 57.35 mm from the left and \
             2.5 mm from the back, 10.7 mm under the top with its parts taken to stand 12 mm \
             from it: it is clear of what is on the panels, and 1 mm from the back wall"
        ),
        "{shown}"
    );
    // Its drawing has the board under the top.
    let svg = home.dir.path().join("box.svg");
    home.run(&[
        "enclosure",
        "render",
        "--svg",
        svg.to_str().unwrap(),
        "--project",
        "booster",
    ])
    .unwrap();
    let drawn = fs::read_to_string(&svg).unwrap();
    assert!(
        drawn.contains("the board, 140 by 115 mm, seen through the top</text>"),
        "{drawn}"
    );
    // A board made larger by hand no longer fits, and that is a fault.
    home.board(&["outline", "190x115"]).unwrap();
    let (fine, shown, _) = home.ran(&["enclosure", "show", "--project", "booster"]);
    assert!(!fine);
    assert!(
        shown.contains("  the board, 190 mm by 115 mm, fits the box but not where it is put")
            && !shown.contains("fits where it sits"),
        "{shown}"
    );
    // The same through the tools.
    let made = home.tools(&[(
        "board_edit",
        json!({ "project": "booster", "run": false, "ops": [
            { "op": "enclosure", "name": "project" },
        ] }),
    )]);
    assert!(
        made[0]
            .as_ref()
            .unwrap()
            .contains("the board's outline has 4 corners and fits in 140 by 115 mm"),
        "{:?}",
        made[0]
    );
    // A control of the usual depth that is not the board's own ends
    // above where the board hangs: it takes nothing from the room, and
    // both answers say that it was not counted.
    home.run(&[
        "enclosure",
        "place",
        "spare",
        "top",
        "120,60",
        "--kind",
        "control",
        "--project",
        "booster",
    ])
    .unwrap();
    let not_counted = "Not counted as in its way, since it ends above a board 10.7 mm under the \
                       top: spare (reaches 9.1 mm); the board is taken to go under it, and the \
                       room its lugs and wires need is not checked";
    let took = home.board(&["enclosure", "project"]).unwrap();
    assert!(
        took.contains(&format!(
            "taken down to the half millimetre. {not_counted}; a smaller board is `outline` \
             with its own size\n"
        )),
        "{took}"
    );
    let shown = home
        .run(&["enclosure", "show", "--project", "booster"])
        .unwrap();
    assert!(
        shown.contains(&format!("of which 1 mm is to be kept. {not_counted}")),
        "{shown}"
    );
}

/// A keep-out that holds pours back, the net a part's metal is on, and
/// a pour held back for voltage, all by commands: the export says what
/// it held back and by which figures.
#[test]
fn a_pour_is_held_back_for_voltage_in_the_files_a_maker_gets() {
    let home = Home::new();
    home.board(&["new", "--size", "60x40", "--no-run"]).unwrap();
    let kept = home
        .board(&[
            "keepout",
            "wire",
            "2,2",
            "12,8",
            "--why",
            "the supply's wire",
            "--no-pour",
        ])
        .unwrap();
    assert!(
        kept.contains(
            "  nothing is to be placed in wire, and no pour comes into it: 10 by 6 mm at 2, \
             2 mm (the supply's wire)\n"
        ),
        "{kept}"
    );
    let metal = home.board(&["metal", "RV1", "vcc"]).unwrap();
    assert!(
        metal.contains(
            "  the metal of RV1 (its body, its mounting holes' screws, its lugs) is on vcc\n"
        ),
        "{metal}"
    );
    let chassis = home.board(&["metal", "RV1"]).unwrap();
    assert!(
        chassis.contains("  the metal of RV1 is taken to be on the chassis, at the ground's\n"),
        "{chassis}"
    );
    let refused = home.board(&["metal", "R1", "vcc"]).unwrap_err();
    assert!(
        refused.contains("which has no metal that is not a pad"),
        "{refused}"
    );
    // The supply said to be at 300 V: the ground's pour is held back
    // from it by what that asks, with no run of the circuit.
    home.board(&["place-all", "--no-run"]).unwrap();
    home.board(&["volts", "vcc", "300"]).unwrap();
    home.board(&["zone", "gnd", "back"]).unwrap();
    let out = home.dir.path().join("made");
    let wrote = home
        .board(&["export", out.to_str().unwrap(), "--no-run"])
        .unwrap();
    for line in [
        "  the pour of gnd on the back is held back for its voltage, by what the check asks of \
         a track: up to 1.25 mm from other nets' copper (300 V from vcc)\n",
        "  the pour of gnd on the back is kept out of wire\n",
        "  the circuit was not run at rest (it was asked not to be), so a pour is held back by \
         voltage only where the board says a net's\n",
    ] {
        assert!(wrote.contains(line), "no `{line}` in:\n{wrote}");
    }
    // The same through the tool, which runs nothing when told not to.
    let made = home.tools(&[(
        "board_export",
        json!({ "project": "booster", "directory": out, "run": false }),
    )]);
    assert!(
        made[0]
            .as_ref()
            .unwrap()
            .contains("up to 1.25 mm from other nets' copper (300 V from vcc)"),
        "{:?}",
        made[0]
    );
}

/// A pour that, as it is made, joins nothing of its net is said by the
/// check, which had taken it to join every pad inside it.
#[test]
fn the_check_says_what_a_pour_as_it_is_made_leaves_open() {
    let home = Home::new();
    home.board(&["new", "--size", "60x40", "--no-run"]).unwrap();
    home.board(&["place-all", "--no-run"]).unwrap();
    home.board(&["zone", "gnd", "back"]).unwrap();
    let faults = |home: &Home| {
        home.ran(&["board", "--project", "booster", "faults", "--no-run"])
            .1
    };
    let before = faults(&home);
    assert!(!before.contains("the pour of gnd"), "{before}");
    // Kept out of the whole board, the pour is no copper at all.
    home.board(&["keepout", "all", "0,0", "60,40", "--no-pour"])
        .unwrap();
    let after = faults(&home);
    for pad in ["RV1.1", "pad gnd"] {
        let line = format!(
            "  pour: the pour of gnd does not join {pad} to the rest of gnd as it is made, held \
             back from other copper, the edge, holes and keep-outs (by the rules, and by \
             voltage where that is known and asks more): none of its copper reaches it. Lay a \
             track to it, or make room for the pour, at "
        );
        assert!(after.contains(&line), "no `{line}` in:\n{after}");
    }
}
