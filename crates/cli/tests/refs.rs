//! `daudio ref`: a project's own references are recorded without a
//! backend, a part's with one, from the command line and through the
//! tools, and both are found from the project. Everything is in a
//! temporary home, and nothing is fetched.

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

/// `shasum -a 256 fixtures/refs/small-signal-npn.txt`.
const FIXTURE_HASH: &str = "985eb16807532fbcb304da42ed9a054b51b79894019d0419e3d0a3bd78328b73";

fn fixture() -> String {
    format!(
        "{}/../../fixtures/refs/small-signal-npn.txt",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// The id a line of a list or an answer begins with, after any project.
fn id_in(text: &str) -> String {
    text.split_whitespace()
        .find(|word| word.len() == 10 && word.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or_else(|| panic!("no id in: {text}"))
        .to_owned()
}

#[test]
fn a_projects_own_reference_needs_no_backend() {
    let home = Home::with("booster");
    assert_eq!(
        home.run(&["ref", "list", "--project", "booster"]).unwrap(),
        "no reference is recorded for the project or for the parts its circuit uses"
    );
    let added = home
        .run(&[
            "ref",
            "add",
            "https://www.example.org/articles/boosters",
            "--what",
            "article",
            "--title",
            "One-transistor boosters",
            "--taken",
            "the circuit",
            "--file",
            &fixture(),
            "--fetched",
            "2026-11-30",
            "--project",
            "booster",
        ])
        .unwrap();
    let id = id_in(&added);
    assert_eq!(
        added,
        format!(
            "booster: recorded {id} (article)\n  title: One-transistor boosters\n  address: \
             https://www.example.org/articles/boosters\n  fetched: 2026-11-30\n  taken: the \
             circuit\n  sha256: {FIXTURE_HASH}\n  size: 480 bytes\n  kept: in refs/{id}.txt"
        )
    );
    let project = home.project("booster");
    assert_eq!(
        fs::read(project.join(format!("refs/{id}.txt"))).unwrap(),
        fs::read(fixture()).unwrap()
    );
    assert!(project.join("refs.json").exists());
    assert_eq!(
        home.run(&["ref", "list", "--project", "booster"]).unwrap(),
        format!(
            "{id} article: One-transistor boosters <https://www.example.org/articles/boosters>, \
             fetched 2026-11-30"
        )
    );
    let shown = home
        .run(&["ref", "show", &id, "--project", "booster"])
        .unwrap();
    assert!(shown.starts_with(&format!("{id} (article)\n")), "{shown}");
    assert!(shown.ends_with(&format!("refs/{id}.txt")), "{shown}");
    let json: Value = serde_json::from_str(
        &home
            .run(&["ref", "list", "--project", "booster", "--json"])
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["project"], "booster");
    assert_eq!(json["references"][0]["hash"], FIXTURE_HASH);

    // A part's is the backend's to write.
    assert_eq!(
        home.run(&[
            "ref",
            "add",
            "https://www.example.com/2n5088.pdf",
            "--what",
            "datasheet",
            "--title",
            "2N5088",
            "--part",
            "2N5088",
        ])
        .unwrap_err(),
        "daudio: the backend is not running, and it is the one that writes the catalogue and \
         its references; start it with `daudio up` or `daudio serve`"
    );
    assert_eq!(
        home.run(&["ref", "list", "--part", "2n5088"]).unwrap(),
        "no reference is recorded for the part"
    );
    assert_eq!(
        home.run(&[
            "ref",
            "add",
            "ftp://x/y",
            "--what",
            "article",
            "--title",
            "T",
            "--project",
            "booster"
        ])
        .unwrap_err(),
        "daudio: a reference's address begins http:// or https:// and has no spaces: it is \
         where the thing was fetched from; a file that came from this computer and has no \
         address is file:NAME"
    );
    assert_eq!(
        home.run(&["ref", "show", "0123456789", "--project", "booster"])
            .unwrap_err(),
        "daudio: there is no reference 0123456789; see `daudio ref list`"
    );

    assert_eq!(
        home.run(&["ref", "remove", &id, "--project", "booster"])
            .unwrap(),
        "booster: removed the reference to https://www.example.org/articles/boosters; its \
         record is in the trash (.trash/refs)"
    );
    assert!(!project.join(format!("refs/{id}.txt")).exists());
    let trash = home
        .dir
        .path()
        .join("Devel/dreamer-audio-projects/.trash/refs");
    assert!(trash.join(format!("{id}.txt")).exists() && trash.join(format!("{id}.json")).exists());
    assert_eq!(
        home.run(&["ref", "remove", &id, "--project", "booster"])
            .unwrap_err(),
        format!("daudio: there is no reference {id}; see `daudio ref list`")
    );
}

#[test]
fn a_parts_reference_is_found_from_the_part_and_from_the_project() {
    let home = Home::with("booster");
    home.with_backend(|| {
        let address = "https://www.example.com/datasheets/2n5088.pdf";
        let added = home
            .run(&[
                "ref",
                "add",
                address,
                "--what",
                "datasheet",
                "--title",
                "2N5088 small-signal NPN transistor",
                "--taken",
                "ratings and pinout",
                "--part",
                "2n5088",
                "--file",
                &fixture(),
            ])
            .unwrap();
        let id = id_in(&added);
        assert!(
            added.starts_with(&format!("recorded {id} (datasheet)\n")),
            "{added}"
        );
        assert!(added.contains("\n  part: 2N5088\n"), "{added}");
        assert!(
            added.contains(&format!("\n  sha256: {FIXTURE_HASH}\n")),
            "{added}"
        );
        // The part names its maker's sheet already, and keeps that.
        assert!(added.ends_with("  kept: in the database"), "{added}");
        assert!(
            home.run(&["parts", "show", "2N5088"])
                .unwrap()
                .contains("\n  datasheet: https://www.onsemi.com/pdf/datasheet/2n5088-d.pdf\n")
        );
        // A part that names none links to the one recorded for it.
        let other = "https://www.example.com/datasheets/mpf102.pdf";
        let added = home
            .run(&[
                "ref",
                "add",
                other,
                "--what",
                "datasheet",
                "--title",
                "MPF102 JFET",
                "--part",
                "mpf102",
                "--file",
                &fixture(),
            ])
            .unwrap();
        assert!(
            added
                .ends_with("  kept: in the database\nnote: MPF102's datasheet is now this address"),
            "{added}"
        );
        assert!(
            home.run(&["parts", "show", "MPF102"])
                .unwrap()
                .contains(&format!("\n  datasheet: {other}\n"))
        );
        // From the part, and from the project whose Q1 is one.
        let line = format!(
            "{id} datasheet: 2N5088 small-signal NPN transistor <{address}>, of 2N5088, fetched "
        );
        let of_part = home.run(&["ref", "list", "--part", "2N5088"]).unwrap();
        assert!(
            of_part.starts_with(&line) && of_part.lines().count() == 1,
            "{of_part}"
        );
        let of_project = home.run(&["ref", "list", "--project", "booster"]).unwrap();
        assert!(
            of_project.starts_with(&line) && of_project.ends_with(" (Q1)"),
            "{of_project}"
        );
        // Its text is there to read.
        let shown = home.run(&["ref", "show", &id]).unwrap();
        assert!(
            shown.contains("\n  kept: in the database\n\nSMALL-SIGNAL NPN TRANSISTOR"),
            "{shown}"
        );
        assert!(
            shown.ends_with("leads down: emitter, base, collector"),
            "{shown}"
        );

        // The tools say the same.
        let said = home.tools(&[
            ("ref_list", json!({ "project": "booster" })),
            ("ref_list", json!({ "part": "2N5088" })),
            ("ref_show", json!({ "id": id })),
            (
                "ref_add",
                json!({ "address": "https://www.example.org/schematics/booster", "what":
                        "schematic", "title": "A booster", "project": "booster", "file":
                        fixture() }),
            ),
            ("ref_list", json!({ "project": "booster" })),
            (
                "ref_add",
                json!({ "address": address, "what": "datasheet", "title": "T", "part": "2N5088",
                        "project": "booster" }),
            ),
            (
                "ref_add",
                json!({ "address": address, "what": "book", "title": "T" }),
            ),
            ("ref_remove", json!({ "id": id })),
            ("ref_list", json!({ "part": "2N5088" })),
        ]);
        assert_eq!(both(&said[0]).unwrap(), format!("booster: {of_project}\n"));
        assert_eq!(both(&said[1]).unwrap(), format!("{of_part}\n"));
        assert_eq!(both(&said[2]).unwrap().trim_end(), shown);
        let own = both(&said[3]).unwrap();
        assert!(
            own.starts_with("booster: recorded ") && own.contains("(schematic)"),
            "{own}"
        );
        let both_kinds = both(&said[4]).unwrap();
        assert_eq!(both_kinds.lines().count(), 2, "{both_kinds}");
        assert!(both_kinds.contains("schematic: A booster") && both_kinds.contains("(Q1)"));
        assert!(
            both(&said[5])
                .unwrap_err()
                .starts_with("give `part` or `project`, not both")
        );
        assert!(
            both(&said[6])
                .unwrap_err()
                .starts_with("that is not a reference to record:"),
            "{:?}",
            said[6]
        );
        assert_eq!(
            both(&said[7]),
            Ok(format!(
                "removed the reference to {address}; its record is in the trash (.trash/refs)\n"
            )
            .as_str())
        );
        assert_eq!(
            both(&said[8]),
            Ok("no reference is recorded for the part\n")
        );
    });
}
