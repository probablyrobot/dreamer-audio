//! `daudio circuit` changing a project's circuit, in a temporary home:
//! through a backend the test starts, and on disk with none running.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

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
        home.run(&["projects", "new", "booster"]).unwrap();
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
            .env_remove("DAUDIO_PROJECTS")
            .env_remove("XDG_CONFIG_HOME");
        command
    }

    /// What a command printed, or what it said when it failed.
    fn run(&self, arguments: &[&str]) -> Result<String, String> {
        let output = self.command().args(arguments).output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
        if output.status.success() {
            Ok(text(&output.stdout))
        } else {
            Err(text(&output.stderr))
        }
    }

    /// `daudio circuit WORDS`, the words split at spaces.
    fn circuit(&self, words: &str) -> Result<String, String> {
        let mut arguments = vec!["circuit"];
        arguments.extend(words.split(' '));
        self.run(&arguments)
    }

    fn file(&self) -> PathBuf {
        self.dir
            .path()
            .join("Devel/dreamer-audio-projects/projects/booster/circuit.json")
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
}

fn fixture(name: &str) -> String {
    let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/circuits/");
    fs::read_to_string(format!("{directory}{name}")).unwrap()
}

/// The booster, one command a line: nothing but `daudio circuit`.
const BOOSTER: &str = "\
add-stage gain Gain_stage
add-stage out Volume
add C1 capacitor 100n 1=in 2=b --stage gain --at 12,20
add C2 capacitor 100n 1=c 2=o --stage gain --at 26,17
add C3 capacitor 1n 1=sw 2=out --stage out --at 41,17 --rot 270
add Q1 npn c=c b=b e=gnd --model QN_SMALL --part 2N5088 --stage gain --at 20,20
add R1 resistor 2.2M --stage gain
connect b R1.1
connect c R1.2
move R1 18,16
add R2 resistor 10k 1=vcc 2=c --stage gain --at 21,12
rotate R2 270
add RV1 potentiometer 100k_log 1=gnd 2=out 3=o --stage out --at 34,20 --rot 270 --mirror
add SW1 switch_spst 1=o 2=sw --stage out --at 37,14
net-class vcc supply
wire b 15,20,18,20 15,16,15,20
wire c 21,15,21,16 21,16,21,17 21,17,21,18 21,17,23,17
flag gnd 21,22
flag gnd 34,23
wire in 6,20,9,20
wire o 29,17,34,17 34,17,34,14 34,14,35,14
wire out 36,20,41,20 41,20,45,20
wire sw 39,14,41,14
wire vcc 21,6,21,9
control RV1 0.7 --name Volume
control SW1 off --name Bright
add-port in input in --source pickup --resistance 6k --inductance 2.5 --capacitance 500p --at 6,20
add-port out output out --load resistive --resistance 1M --at 45,20
add-port 9V supply vcc --voltage 9 --at 21,6
add-probe out --net out --at 36,20
add-probe ic --through R2
tidy --sheet single";

/// Builds the booster in the selected project with commands only. Words
/// with a space in them are written with `_` above.
fn build(home: &Home, project: &[&str]) {
    let described = home.run(
        &[
            &["circuit", "describe", "--name", "Booster", "--description"][..],
            &["One transistor, a volume control and a bright switch."],
            project,
        ]
        .concat(),
    );
    assert_eq!(described.unwrap(), "described the circuit");
    for line in BOOSTER.lines() {
        let mut arguments = vec!["circuit"];
        let spaced: Vec<String> = line.split(' ').map(|word| word.replace('_', " ")).collect();
        // `switch_spst` and `add-stage` keep their own spelling.
        let words: Vec<&str> = line
            .split(' ')
            .zip(&spaced)
            .map(|(word, spaced)| {
                if word == "Gain_stage" || word == "100k_log" {
                    spaced.as_str()
                } else {
                    word
                }
            })
            .collect();
        arguments.extend(words);
        arguments.extend(project);
        home.run(&arguments)
            .unwrap_or_else(|error| panic!("{line}: {error}"));
    }
}

#[test]
fn the_booster_is_built_with_commands_only_through_the_backend() {
    let home = Home::new();
    home.with_backend(|| {
        home.run(&["projects", "select", "booster"]).unwrap();
        build(&home, &[]);
        assert_eq!(
            fs::read_to_string(home.file()).unwrap(),
            fixture("booster.json")
        );

        // Reading it back: the whole, a component, a net.
        assert_eq!(
            home.circuit("read").unwrap() + "\n",
            fixture("built/booster.summary.txt")
        );
        assert!(
            home.circuit("read Q1")
                .unwrap()
                .starts_with("Q1 is an NPN transistor\n  model: QN_SMALL")
        );
        assert_eq!(
            home.circuit("read vcc").unwrap(),
            "vcc is a supply net\n  on it: R2.1 port 9V\n  wires: 21,6,21,9"
        );
        assert_eq!(
            home.circuit("read Q9").unwrap_err(),
            "daudio: there is no component or net `Q9` in `booster`"
        );

        // A change says what it did; undo and redo take it back and make
        // it again, and the file is the fixture once more.
        assert_eq!(
            home.circuit("set R2 value 22k").unwrap(),
            "R2: value is 22k"
        );
        assert_eq!(
            home.circuit("remove RV1").unwrap().lines().next().unwrap(),
            "removed RV1, and its control"
        );
        assert_ne!(
            fs::read_to_string(home.file()).unwrap(),
            fixture("booster.json")
        );
        assert_eq!(
            home.circuit("undo").unwrap(),
            "took back:\nremoved RV1, and its control"
        );
        assert_eq!(
            home.circuit("undo").unwrap(),
            "took back:\nR2: value is 22k"
        );
        assert_eq!(
            fs::read_to_string(home.file()).unwrap(),
            fixture("booster.json")
        );
        assert_eq!(
            home.circuit("redo").unwrap(),
            "made again:\nR2: value is 22k"
        );
        assert!(
            fs::read_to_string(home.file())
                .unwrap()
                .contains("\"value\": \"22k\"")
        );
        assert_eq!(
            home.circuit("undo").unwrap(),
            "took back:\nR2: value is 22k"
        );
        // A new change ends what could be made again.
        home.circuit("set R2 part MF25").unwrap();
        assert_eq!(
            home.circuit("redo").unwrap_err(),
            "daudio: there is nothing to redo"
        );
        home.circuit("undo").unwrap();

        // An input states the largest its source gives, and it is in the
        // file; one that is nothing is a problem, said with the change.
        home.circuit("remove-port in").unwrap();
        assert_eq!(
            home.circuit("add-port in input in --source line --resistance 600 --level 2 --at 6,20")
                .unwrap(),
            "added the input in on in"
        );
        assert!(
            fs::read_to_string(home.file()).unwrap().contains(
                r#"{"name": "in", "kind": "input", "net": "in", "source": {"kind": "line", "resistance": "600"}, "level": "2", "at": [6, 20]}"#
            )
        );
        home.circuit("undo").unwrap();
        let refused = home
            .circuit("add-port in input in --source line --resistance 600 --level 0 --at 6,20")
            .unwrap();
        assert!(
            refused.contains("ports.in.level: 0 is out of range for the largest an input's source gives"),
            "{refused}"
        );
        home.circuit("undo").unwrap();
        home.circuit("undo").unwrap();
        assert_eq!(
            fs::read_to_string(home.file()).unwrap(),
            fixture("booster.json")
        );

        // A refusal names the operation and changes nothing.
        assert_eq!(
            home.circuit("connect x Q1.d").unwrap_err(),
            "daudio: an NPN transistor has no pin \"d\"; its pins are c, b, e; nothing was changed"
        );
        // Several as one: the second cannot be made, so neither is.
        let batch = home.dir.path().join("batch.json");
        fs::write(
            &batch,
            r#"[{"op":"set","ref":"R1","field":"value","value":"1M"},{"op":"remove","ref":"R9"}]"#,
        )
        .unwrap();
        assert_eq!(
            home.run(&["circuit", "apply", batch.to_str().unwrap()])
                .unwrap_err(),
            "daudio: change 2 of 2 (remove): there is no component R9; nothing was changed"
        );
        // A change that leaves a problem is made and says so; strictly, it
        // is refused.
        let strict = home.circuit("set R1 value big --strict").unwrap_err();
        assert!(
            strict.starts_with(
                "daudio: the change would leave the circuit with a new problem: R1.value: "
            ),
            "{strict}"
        );
        assert!(strict.ends_with("; nothing was changed"));
        assert_eq!(
            fs::read_to_string(home.file()).unwrap(),
            fixture("booster.json")
        );
        let loose = home.circuit("set R1 value big").unwrap();
        assert!(
            loose.starts_with("R1: value is big\nproblem: R1.value: "),
            "{loose}"
        );
        home.circuit("undo").unwrap();

        // Something else writes the file: undo will not throw that away.
        home.circuit("set R2 value 22k").unwrap();
        let by_hand = fs::read_to_string(home.file())
            .unwrap()
            .replace("2.2M", "1M");
        fs::write(home.file(), by_hand).unwrap();
        let refused = home.circuit("undo").unwrap_err();
        assert!(
            refused.contains("was changed by something else since"),
            "{refused}"
        );
        assert!(
            fs::read_to_string(home.file())
                .unwrap()
                .contains("\"value\": \"1M\"")
        );
    });
}

#[test]
fn the_same_commands_work_on_disk_when_no_backend_runs() {
    let home = Home::new();
    let project = ["--project", "booster"];
    build(&home, &project);
    assert_eq!(
        fs::read_to_string(home.file()).unwrap(),
        fixture("booster.json")
    );
    // Nothing is left beside the file by the way it is written.
    let beside: Vec<String> = fs::read_dir(home.file().parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert_eq!(beside, Vec::<String>::new());

    assert_eq!(
        home.circuit("read RV1 --project booster")
            .unwrap()
            .lines()
            .next(),
        Some("RV1 is a potentiometer")
    );
    assert_eq!(
        home.circuit("set R1 value 1M").unwrap_err(),
        "daudio: no backend is running to say which project is selected; name one with --project"
    );
    let undo = home.circuit("undo --project booster").unwrap_err();
    assert!(
        undo.starts_with("daudio: undo needs the running backend"),
        "{undo}"
    );
    assert!(
        home.circuit("kinds")
            .unwrap()
            .contains("npn              c b e")
    );

    // The netlist the simulator is given: the stored one, every time,
    // with the transistor on the card of its part. The stored one is
    // made with no catalogue; here the seed is the catalogue, and its
    // 2N5088 states a gain of 300 to 900 at 100 µA.
    let netlist = home
        .run(&["sim", "netlist", "--project", "booster"])
        .unwrap();
    let stored = fixture("netlists/booster.cir")
        .replace(
            "* Supplies, source and load\n",
            "* Models of parts: a class's, with what the part's record states\n\
             .model QN_SMALL_OF_Q1 NPN(IS=20f NF=1 VAF=100 IKF=0.1 NE=1.5 BR=6 VAR=30 RB=120 \
             RE=0.5 RC=1 CJE=11p VJE=0.7 MJE=0.33 CJC=4p VJC=0.55 MJC=0.33 TF=450p TR=50n \
             XTB=1.5 BF=8.61472184e2 ISE=2.61180807e-14)\n\
             * Supplies, source and load\n",
        )
        .replace("\nQ1 c b 0 QN_SMALL\n", "\nQ1 c b 0 QN_SMALL_OF_Q1\n");
    assert_eq!(netlist.trim_end(), stored.trim_end());
    let hash = home
        .run(&["sim", "netlist", "--hash", "--project", "booster"])
        .unwrap();
    assert!(hash.trim().len() == 32 && hash.trim().bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        home.run(&["sim", "netlist", "--hash", "--project", "booster"])
            .unwrap(),
        hash
    );
    // A part whose model the library does not have: refused, by name.
    home.circuit("set Q1 model 2N5088 --project booster")
        .unwrap();
    assert_eq!(
        home.run(&["sim", "netlist", "--project", "booster"])
            .unwrap_err(),
        "booster cannot be simulated:\n  Q1.model: the model 2N5088 of Q1 is not in the model library; QN_SMALL is a generic model of its class, or import the part's own"
    );
    home.circuit("set Q1 model QN_SMALL --project booster")
        .unwrap();

    // Pictures, with no backend and no window.
    let out = home.dir.path().join("out");
    fs::create_dir(&out).unwrap();
    let [svg, png, pdf] = ["svg", "png", "pdf"].map(|kind| out.join(format!("booster.{kind}")));
    let said = home
        .circuit(&format!(
            "render --project booster --svg {} --png {} --pdf {}",
            svg.display(),
            png.display(),
            pdf.display()
        ))
        .unwrap();
    assert_eq!(
        said.lines().collect::<Vec<_>>(),
        [&svg, &png, &pdf].map(|file| format!("booster: wrote {}", file.display()))
    );
    let drawn = fs::read_to_string(&svg).unwrap();
    for wanted in [
        "data-key=\"component:Q1\"",
        "<text class=\"title\"",
        ">Booster</text>",
        ">project</text>",
        ">booster</text>",
        ">revision</text>",
        // The repository has its first commit; the circuit is not in it.
        ", changed since</text>",
        ">date</text>",
    ] {
        assert!(drawn.contains(wanted), "{wanted}");
    }
    assert!(fs::read(&png).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(fs::read(&pdf).unwrap().starts_with(b"%PDF-"));
    // With no file, the SVG is printed; one stage, and no title block.
    let stage = home
        .circuit("render --project booster --stage Volume --no-title")
        .unwrap();
    assert!(stage.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\""));
    assert!(stage.contains("data-key=\"component:RV1\""));
    assert!(!stage.contains("data-key=\"component:Q1\"") && !stage.contains("class=\"sheet\""));
    assert_eq!(
        home.circuit("render --project booster --stage tone")
            .unwrap_err(),
        "daudio: there is no stage `tone` in `booster`; its stages are gain, out"
    );

    // Standard input is a batch too.
    use std::io::Write as _;
    let mut apply = home
        .command()
        .args(["circuit", "apply", "--project", "booster", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    apply
        .stdin
        .take()
        .unwrap()
        .write_all(br#"[{"op":"rename_net","from":"o","to":"wiper"},{"op":"mirror","ref":"Q1","mirror":true}]"#)
        .unwrap();
    let output = apply.wait_with_output().unwrap();
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(answer["changes"][0], "renamed the net o to wiper");
    assert_eq!(answer["changed"], true);
    assert_eq!(answer["problems"], serde_json::json!([]));
}

/// A position is tried in the running backend and stored only when it
/// is kept; with no backend there is nowhere to try one.
#[test]
fn a_position_is_tried_through_the_backend_and_stored_only_when_kept() {
    let home = Home::new();
    fs::write(home.file(), fixture("booster.json")).unwrap();
    let stored = fs::read_to_string(home.file()).unwrap();
    home.with_backend(|| {
        home.run(&["projects", "select", "booster"]).unwrap();
        let tried = home.circuit("control RV1 0.25 --try").unwrap();
        println!("{tried}");
        assert!(
            tried.starts_with("booster:\nRV1 Volume: 0.25 · ")
                && tried.contains(", log (tried; stored 0.7)\nSW1 Bright: off\n"),
            "{tried}"
        );
        home.circuit("control SW1 on --try").unwrap();
        // Nothing of it is in the file, and reading the circuit says what
        // is stored.
        assert_eq!(fs::read_to_string(home.file()).unwrap(), stored);
        let said = home.circuit("controls").unwrap();
        assert!(
            said.contains("SW1 Bright: on (tried; stored off)"),
            "{said}"
        );
        // What cannot be is refused, and changes nothing.
        let refused = home.circuit("control RV1 1.5 --try").unwrap_err();
        assert!(refused.contains("0 to 1"), "{refused}");
        let refused = home.circuit("control SW1 middle --try").unwrap_err();
        assert!(refused.contains("SW1"), "{refused}");
        let refused = home.circuit("control R1 0.5 --try").unwrap_err();
        assert!(refused.contains("R1"), "{refused}");
        // One control back, and the other kept.
        let back = home.circuit("controls --back SW1").unwrap();
        assert!(
            back.contains("SW1 Bright: off\n") && back.contains("(tried; stored 0.7)"),
            "{back}"
        );
        let kept = home.circuit("controls --keep").unwrap();
        assert!(
            kept.contains("RV1 Volume: 0.25 · ")
                && !kept.contains("(tried")
                && kept.ends_with("the positions that were tried are stored in circuit.json"),
            "{kept}"
        );
        assert_eq!(
            fs::read_to_string(home.file()).unwrap(),
            stored.replace(
                r#"{"ref": "RV1", "name": "Volume", "setting": 0.7}"#,
                r#"{"ref": "RV1", "name": "Volume", "setting": 0.25}"#
            )
        );
        // Keeping is a change like any other: it is taken back.
        home.circuit("undo").unwrap();
        assert_eq!(fs::read_to_string(home.file()).unwrap(), stored);
        // With nothing tried, keeping and going back change nothing.
        let nothing = home.circuit("controls --keep").unwrap();
        assert!(!nothing.contains("are stored in"), "{nothing}");
        home.circuit("controls --back").unwrap();
        assert_eq!(fs::read_to_string(home.file()).unwrap(), stored);
    });
    // With no backend: the stored positions are said, and a trial is
    // refused with what to do.
    let said = home.circuit("controls --project booster").unwrap();
    assert!(said.starts_with("booster:\nRV1 Volume: 0.70 · "), "{said}");
    let refused = home
        .circuit("control RV1 0.25 --try --project booster")
        .unwrap_err();
    assert!(refused.contains("none is running"), "{refused}");
    assert_eq!(fs::read_to_string(home.file()).unwrap(), stored);
}
