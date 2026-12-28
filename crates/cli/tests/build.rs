//! `daudio build`: the overdrive with its board and its box gets a plan,
//! written as files into a directory somebody names; a plan written
//! before a resistor changed is said to be out of date; and the PDF is
//! read back by a reader that shares nothing with its writer. Everything
//! is in a temporary home, and nothing here needs ngspice.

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

/// The overdrive with the board and the enclosure that go with it.
fn overdrive() -> Home {
    let home = Home::with("overdrive");
    for (file, from) in [
        ("board.json", "boards/placed/overdrive-125B-routed.json"),
        ("enclosure.json", "enclosures/overdrive-125B.json"),
    ] {
        let fixture = format!("{}/../../fixtures/{from}", env!("CARGO_MANIFEST_DIR"));
        fs::copy(fixture, home.project("overdrive").join(file)).unwrap();
    }
    home
}

/// A PDF's pages and the titles of its outline, read from its bytes
/// alone: each page is an object of type `Page`, and an outline's item
/// has a `Title` in brackets.
fn pdf(bytes: &[u8]) -> (usize, Vec<String>) {
    let find = |needle: &[u8], from: usize| {
        bytes[from..]
            .windows(needle.len())
            .position(|window| window == needle)
            .map(|at| at + from)
    };
    let mut pages = 0;
    let mut at = 0;
    while let Some(found) = find(b"/Type /Page", at) {
        at = found + b"/Type /Page".len();
        // Not the tree of pages, which is of type `Pages`.
        if bytes.get(at) != Some(&b's') {
            pages += 1;
        }
    }
    let mut titles = Vec::new();
    let mut at = 0;
    while let Some(found) = find(b"/Title (", at) {
        let start = found + b"/Title (".len();
        let end = find(b")", start).unwrap();
        titles.push(String::from_utf8(bytes[start..end].to_vec()).unwrap());
        at = end;
    }
    (pages, titles)
}

#[test]
fn a_plan_is_written_as_files_and_a_resistor_changed_marks_it_out_of_date() {
    let home = overdrive();
    let out = home.dir.path().join("made");
    let to = out.to_str().unwrap();

    // Printed, it starts with what holds it up.
    let shown = home.on(&["build", "plan", "--no-run"]).unwrap();
    assert!(
        shown.starts_with("overdrive:\n# overdrive: a production plan for 1 unit\n"),
        "{shown}"
    );
    assert!(
        shown.contains("Not ready: 4 of 9 gates do not pass. Nothing should be ordered yet."),
        "{shown}"
    );
    assert!(
        shown.contains("- FAIL bill: 23 lines are still only needs"),
        "{shown}"
    );
    // Written: the document three ways, a picture of the board for each
    // step that has parts on it, and the wiring.
    let wrote = home.on(&["build", "plan", "--no-run", "--to", to]).unwrap();
    assert_eq!(
        wrote,
        format!(
            "overdrive: wrote the plan to {to}: plan.md, checklist.md, plan.pdf, plan.json, \
             step-1.svg, step-2.svg, step-3.svg, step-4.svg, step-5.svg, step-6.svg, \
             wiring.svg\nnot ready: 4 of 9 gates do not pass"
        )
    );
    let read =
        |name: &str| fs::read(out.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
    // The Markdown is what was printed, with its pictures by name.
    let markdown = String::from_utf8(read("plan.md")).unwrap();
    assert!(
        markdown.starts_with("# overdrive: a production plan for 1 unit\n"),
        "{markdown}"
    );
    for picture in ["step-1.svg", "step-6.svg", "wiring.svg"] {
        assert!(markdown.contains(&format!("]({picture})")), "no {picture}");
    }
    for line in shown.lines().skip(1).filter(|line| line.starts_with("- ")) {
        assert!(markdown.contains(line), "not in the Markdown: {line}");
    }
    // A step's picture is the board with that step's parts ringed and
    // named: the resistors are step 1, the diodes step 2.
    // The board names every part; a step's picture names its own again,
    // beside their rings.
    let marked = |svg: &str, reference: &str| {
        svg.match_indices(&format!(">{reference}<")).any(|(at, _)| {
            !svg[..at]
                .rsplit('<')
                .next()
                .unwrap()
                .contains("class=\"ref\"")
        })
    };
    let first = String::from_utf8(read("step-1.svg")).unwrap();
    assert!(first.starts_with("<svg"), "{}", &first[..60]);
    assert!(marked(&first, "R1") && marked(&first, "R16"), "step 1");
    assert!(!marked(&first, "D1"), "step 1 marks a diode");
    let second = String::from_utf8(read("step-2.svg")).unwrap();
    assert!(marked(&second, "D1") && !marked(&second, "R1"), "step 2");
    let wiring = String::from_utf8(read("wiring.svg")).unwrap();
    assert!(wiring.contains("footswitch"), "the wiring's picture");

    // The PDF, read back: its headings are the plan's, in order, and it
    // has a page for each sheet the document takes.
    let (pages, titles) = pdf(&read("plan.pdf"));
    assert_eq!(
        titles,
        [
            "Readiness",
            "Orders",
            "Assembly",
            "Wiring",
            "Test and set-up",
            "Safety",
            "Batch",
            "What this rests on"
        ]
    );
    assert_eq!(pages, 7, "the pages of the document");
    assert!(read("plan.pdf").starts_with(b"%PDF-"));

    // The same project gives the same files, to the byte.
    let before: Vec<Vec<u8>> = [
        "plan.md",
        "checklist.md",
        "plan.pdf",
        "plan.json",
        "step-1.svg",
    ]
    .map(read)
    .to_vec();
    home.on(&["build", "plan", "--no-run", "--to", to]).unwrap();
    let after: Vec<Vec<u8>> = [
        "plan.md",
        "checklist.md",
        "plan.pdf",
        "plan.json",
        "step-1.svg",
    ]
    .map(read)
    .to_vec();
    assert!(before == after, "written again, a file differs");

    // Never into the projects repository.
    let inside = home.project("overdrive").join("made");
    let refused = home
        .on(&[
            "build",
            "plan",
            "--no-run",
            "--to",
            inside.to_str().unwrap(),
        ])
        .unwrap_err();
    assert!(
        refused.ends_with("is inside the projects repository: a plan is written somewhere else"),
        "{refused}"
    );
    assert!(!inside.exists());

    // The written plan is of the project as it is, until a resistor is
    // changed: then it is out of date, and the command fails.
    let plan = out.join("plan.json");
    let plan = plan.to_str().unwrap();
    assert_eq!(
        home.on(&["build", "check", plan, "--no-run"]).unwrap(),
        format!("overdrive: {plan} is of the project as it is")
    );
    home.on(&["circuit", "set", "R1", "value", "12k"]).unwrap();
    let output = home
        .command()
        .args(["build", "check", plan, "--no-run", "--project", "overdrive"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim_end(),
        format!(
            "overdrive: {plan} is out of date: the project has changed since it was written; \
             write it again with `daudio build plan --to DIR`"
        )
    );
    // Changed back, it is that plan's project again.
    home.on(&["circuit", "set", "R1", "value", "10k"]).unwrap();
    assert!(home.on(&["build", "check", plan, "--no-run"]).is_ok());
}

#[test]
fn what_is_kept_for_building_is_changed_by_commands_and_tools() {
    let home = overdrive();
    let file = home.project("overdrive").join("build.json");
    assert_eq!(
        home.on(&["build", "units", "10"]).unwrap(),
        "overdrive: 10 are built"
    );
    assert_eq!(
        home.on(&["build", "board", "--thickness", "1.0", "--finish", "ENIG"])
            .unwrap(),
        "overdrive: the board is ordered 1.0 mm thick, finished ENIG"
    );
    assert_eq!(
        home.on(&["build", "serial", "OD"]).unwrap(),
        "overdrive: serial numbers start with OD"
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"format\": 1,\n  \"units\": 10,\n  \"thickness\": \"1.0\",\n  \"finish\": \
         \"ENIG\",\n  \"serial\": \"OD\"\n}\n"
    );
    let shown = home.on(&["build", "plan", "--no-run"]).unwrap();
    assert!(
        shown.starts_with("overdrive:\n# overdrive: a production plan for 10 units\n"),
        "{shown}"
    );
    assert!(shown.contains("- 10 pieces of the board"), "{shown}");
    assert!(shown.contains("- 1.0 mm thick, finished ENIG"), "{shown}");
    assert!(
        shown.contains("Serial numbers: OD-0001, OD-0002, and on."),
        "{shown}"
    );
    // What cannot be is refused, and the file is as it was.
    assert!(home.on(&["build", "units", "0"]).is_err());
    assert!(home.on(&["build", "serial", "has space"]).is_err());
    assert!(home.on(&["build", "board"]).is_err());

    // The log of units is the backend's to write.
    let refused = home.on(&["build", "unit", "OD-0001"]).unwrap_err();
    assert!(refused.contains("the backend is not running"), "{refused}");
    assert_eq!(
        home.on(&["build", "built"]).unwrap(),
        "overdrive: no unit is logged"
    );

    // The tools are the commands.
    let out = home.dir.path().join("by-tool");
    let said = home.tools(&[
        (
            "build_edit",
            json!({ "project": "overdrive", "ops": [{ "op": "units", "units": 1 },
                                                     { "op": "serial", "prefix": "" }] }),
        ),
        (
            "build_plan",
            json!({ "project": "overdrive", "no_run": true }),
        ),
        (
            "build_plan",
            json!({ "project": "overdrive", "no_run": true, "to": out.to_str().unwrap() }),
        ),
        (
            "build_check",
            json!({ "project": "overdrive", "no_run": true,
                    "plan": out.join("plan.json").to_str().unwrap() }),
        ),
        (
            "build_edit",
            json!({ "project": "overdrive", "ops": [{ "op": "units", "units": 0 }] }),
        ),
        ("build_built", json!({ "project": "overdrive" })),
        (
            "build_unit",
            json!({ "project": "overdrive", "serial": "OD-0001" }),
        ),
    ]);
    assert_eq!(
        both(&said[0]),
        Ok("overdrive: 1 is built; serial numbers start with the project's name\n")
    );
    let shown = said[1].as_ref().unwrap();
    assert!(
        shown.starts_with("overdrive:\n# overdrive: a production plan for 1 unit\n"),
        "{shown}"
    );
    let wrote = said[2].as_ref().unwrap();
    assert!(
        wrote.starts_with(&format!(
            "overdrive:\nwritten to {}: plan.md, ",
            out.display()
        )),
        "{wrote}"
    );
    assert!(out.join("plan.pdf").exists());
    let checked = said[3].as_ref().unwrap();
    assert!(
        checked.ends_with("is of the project as it is\n"),
        "{checked}"
    );
    assert!(said[4].is_err(), "{:?}", said[4]);
    assert_eq!(both(&said[5]), Ok("overdrive: no unit is logged\n"));
    assert!(
        said[6]
            .as_ref()
            .unwrap_err()
            .contains("the backend is not running"),
        "{:?}",
        said[6]
    );
}

/// With a backend running, a unit is logged through the command, held to
/// nothing where no run gave a sheet, and listed.
#[test]
fn a_built_unit_is_logged_through_the_backend_and_listed() {
    let home = overdrive();
    let mut serve = home
        .command()
        .arg("serve")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let ready = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        home.run(&["status"]).is_ok()
    });
    let check = || {
        assert!(ready, "the backend did not start");
        let logged = home
            .on(&[
                "build",
                "unit",
                "OD-0001",
                "--reading",
                "vref=4.48",
                "--result",
                "pass",
                "--built",
                "2027-01-31",
                "--note",
                "the first",
            ])
            .unwrap();
        assert_eq!(logged, "overdrive: unit OD-0001 is logged");
        // The same again is no change.
        let again = home
            .on(&[
                "build",
                "unit",
                "OD-0001",
                "--reading",
                "vref=4.48",
                "--result",
                "pass",
                "--built",
                "2027-01-31",
                "--note",
                "the first",
            ])
            .unwrap();
        assert_eq!(again, "overdrive: unit OD-0001 was already logged as it is");
        let built = home.on(&["build", "built"]).unwrap();
        let (head, rest) = built.split_once('\n').unwrap();
        assert_eq!(head, "overdrive:");
        assert!(
            rest.starts_with("OD-0001  2027-01-31  pass  built to plan ")
                && rest.ends_with("  the first\n    vref: 4.48"),
            "{built}"
        );
        // A reading is a name and what was read.
        let wrong = home
            .on(&["build", "unit", "OD-0002", "--reading", "vref"])
            .unwrap_err();
        assert!(wrong.contains("NAME=VALUE"), "{wrong}");
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    let _ = home.run(&["stop"]);
    serve.wait().unwrap();
    result.unwrap();
}

/// An archive's files, read from its blocks alone: a name (with what
/// stands before it), a size in octal, the bytes.
/// Today as the workbench writes a day, asked of `date` and not of the
/// code under test.
fn chrono_free_today() -> String {
    let said = std::process::Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .unwrap();
    String::from_utf8(said.stdout).unwrap().trim().to_owned()
}

fn untarred(archive: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut read = Vec::new();
    let mut at = 0;
    while archive[at..at + 512].iter().any(|byte| *byte != 0) {
        let head = &archive[at..at + 512];
        let text = |from: usize, most: usize| {
            let field = &head[from..from + most];
            let end = field.iter().position(|byte| *byte == 0).unwrap_or(most);
            String::from_utf8(field[..end].to_vec()).unwrap()
        };
        let (short, prefix) = (text(0, 100), text(345, 155));
        let size = usize::from_str_radix(text(124, 12).trim(), 8).unwrap();
        let name = if prefix.is_empty() {
            short
        } else {
            format!("{prefix}/{short}")
        };
        read.push((name, archive[at + 512..at + 512 + size].to_vec()));
        at += 512 + size.div_ceil(512) * 512;
    }
    read
}

/// Every file under a directory, by its path from there.
fn files_under(root: &std::path::Path) -> Vec<String> {
    fn walk(root: &std::path::Path, at: &std::path::Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, found);
            } else {
                found.push(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    let mut found = Vec::new();
    walk(root, root, &mut found);
    found.sort();
    found
}

/// `daudio build package`: the overdrive, painted, as one folder and
/// one archive. The manifest is held to the files, the archive to the
/// folder, and a second package of the same project to the first.
#[test]
fn a_design_is_packaged_whole_with_a_manifest_and_is_the_same_bytes_twice() {
    use sha2::{Digest as _, Sha256};
    let home = overdrive();
    // The box gets a painting and a brief, so that the package has them
    // to carry.
    let drawing = format!(
        "{}/../../fixtures/enclosures/painted/red-mane.svg",
        env!("CARGO_MANIFEST_DIR")
    );
    home.on(&[
        "enclosure",
        "art",
        "brief",
        "--said",
        "a red box with a head on it",
        "--dominant",
        "red",
    ])
    .unwrap();
    home.on(&["enclosure", "art", "wrap", "head", &drawing])
        .unwrap();

    let first = home.dir.path().join("out/first");
    let said = home
        .on(&[
            "build",
            "package",
            "--no-run",
            "--day",
            "2027-01-31",
            "--to",
            first.to_str().unwrap(),
        ])
        .unwrap();
    assert!(
        said.starts_with(&format!("overdrive: packaged into {}: ", first.display())),
        "{said}"
    );
    assert!(
        said.contains(" files, the manifest, and overdrive.tar of them all\n"),
        "{said}"
    );

    // The manifest lists every file that is there but itself and the
    // archive, each with the hash and the size of its bytes, what it is
    // and what it was made from.
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(first.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["format"], 1);
    assert_eq!(manifest["name"], "overdrive");
    let version = manifest["version"].as_str().unwrap();
    assert_eq!(version.len(), 12);
    let commit = manifest["commit"].as_str().unwrap();
    assert_eq!(commit.len(), 40, "{commit}");
    // The board, the box and the painting were put there after the
    // commit.
    assert_eq!(manifest["changed"], true);
    let listed: Vec<String> = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["file"].as_str().unwrap().to_owned())
        .collect();
    let mut there = files_under(&first);
    there.retain(|file| file != "manifest.json" && file != "overdrive.tar");
    assert_eq!(listed, there);
    for entry in manifest["files"].as_array().unwrap() {
        let file = entry["file"].as_str().unwrap();
        let bytes = fs::read(first.join(file)).unwrap();
        let hash: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(entry["sha256"], hash, "{file}");
        assert_eq!(entry["bytes"], bytes.len(), "{file}");
        assert!(!bytes.is_empty(), "{file} is empty");
        assert!(entry["of"].as_str().unwrap().len() > 5, "{file}");
        assert!(entry["about"].as_str().unwrap().len() > 5, "{file}");
    }
    // Everything a finished design is, each from the writer there is.
    for file in [
        "cover.md",
        "cover.pdf",
        "schematic/overdrive.svg",
        "schematic/overdrive.pdf",
        "schematic/overdrive-single.svg",
        "schematic/overdrive-single.pdf",
        "bom/overdrive-bom.csv",
        "bom/overdrive-bom.md",
        "board/overdrive-F_Cu.gbr",
        "board/overdrive.kicad_pcb",
        "enclosure/overdrive-panel-top.pdf",
        "enclosure/overdrive-art-top-uv.svg",
        "enclosure/overdrive-art-top-uv.pdf",
        "enclosure/overdrive-art-left-uv.pdf",
        "enclosure/overdrive-artwork.txt",
        "enclosure/overdrive-body.stl",
        "enclosure/overdrive.step",
        "pictures/overdrive-three-quarter.png",
        "pictures/overdrive-top.png",
        "pictures/overdrive-art-top.png",
        "plan/plan.md",
        "plan/plan.pdf",
        "plan/checklist.md",
        "plan/plan.json",
    ] {
        assert!(
            listed.iter().any(|known| known == file),
            "no {file} in {listed:?}"
        );
    }
    // Nothing is made twice: the plan's files are the ones `build plan`
    // writes.
    let plan = home.dir.path().join("out/plan");
    home.on(&["build", "plan", "--no-run", "--to", plan.to_str().unwrap()])
        .unwrap();
    for file in ["plan.md", "plan.json", "plan.pdf", "checklist.md"] {
        assert!(
            fs::read(plan.join(file)).unwrap() == fs::read(first.join("plan").join(file)).unwrap(),
            "{file} is another than `build plan` writes"
        );
    }
    let written: Value =
        serde_json::from_str(&fs::read_to_string(plan.join("plan.json")).unwrap()).unwrap();
    assert_eq!(written["of"], version);

    // The cover names the design, its version and the commit, states
    // the gates, and says that it is not ready and why.
    let cover = fs::read_to_string(first.join("cover.md")).unwrap();
    assert!(
        cover.starts_with(&format!(
            "# overdrive\n\n## The design\n\nVersion {version}\n\nAt commit {commit} of the \
             projects repository, with changes that are not committed\n\nPackaged as of \
             2027-01-31: the day its drawings carry\n\nNOT READY: "
        )),
        "{cover}"
    );
    let gates = manifest["gates"].as_array().unwrap();
    assert!(gates.len() >= 8);
    assert_eq!(manifest["ready"], false);
    for gate in gates {
        let line = format!(
            "- {}: {} (",
            gate["name"].as_str().unwrap(),
            gate["state"].as_str().unwrap()
        );
        assert!(cover.contains(&line), "{line}");
    }
    assert!(gates.iter().any(|gate| gate["state"] != "pass"));
    assert!(
        cover.contains("\n## Not here\n\n- where to buy: no offer is kept"),
        "{cover}"
    );
    // And the painting: what was asked for and what was measured.
    assert!(
        cover.contains("\n## The artwork\n\n- Asked for: \"a red box with a head on it\"\n- To dominate: red\n- Measured: of what is seen of the artwork: red "),
        "{cover}"
    );
    let (pages, _) = pdf(&fs::read(first.join("cover.pdf")).unwrap());
    assert!(pages >= 1);
    let art = fs::read_to_string(first.join("enclosure/overdrive-art-top-uv.svg")).unwrap();
    assert!(
        art.contains("fill=\"#ff8a1c\""),
        "the print file has no painting"
    );

    // The archive is the folder: the manifest first, then each file it
    // lists, in its order, under the design's name.
    let archive = untarred(&fs::read(first.join("overdrive.tar")).unwrap());
    assert_eq!(archive[0].0, "overdrive/manifest.json");
    assert!(archive[0].1 == fs::read(first.join("manifest.json")).unwrap());
    assert_eq!(archive.len(), listed.len() + 1);
    for ((name, bytes), file) in archive[1..].iter().zip(&listed) {
        assert_eq!(name, &format!("overdrive/{file}"));
        assert!(bytes == &fs::read(first.join(file)).unwrap(), "{file}");
    }

    // The day is the one given, on the cover, in the manifest and in the
    // schematic's corner; the day this test runs is in no file, so it
    // passes across a midnight. Another day is another schematic, and
    // what is no day is refused.
    assert!(
        cover.contains("\n\nPackaged as of 2027-01-31: the day its drawings carry\n"),
        "{cover}"
    );
    assert_eq!(manifest["day"], "2027-01-31");
    let sheet = fs::read_to_string(first.join("schematic/overdrive.svg")).unwrap();
    assert!(sheet.contains("2027-01-31"));
    let today = chrono_free_today();
    for file in files_under(&first) {
        if let Ok(text) = fs::read_to_string(first.join(&file)) {
            assert!(
                !text.contains(&today),
                "{file} carries the day it was written"
            );
        }
    }
    let other = home.dir.path().join("out/other");
    home.on(&[
        "build",
        "package",
        "--no-run",
        "--day",
        "2027-02-01",
        "--to",
        other.to_str().unwrap(),
    ])
    .unwrap();
    assert!(
        fs::read(other.join("schematic/overdrive.svg")).unwrap()
            != fs::read(first.join("schematic/overdrive.svg")).unwrap()
    );
    assert!(
        fs::read(other.join("plan/plan.md")).unwrap()
            == fs::read(first.join("plan/plan.md")).unwrap()
    );
    let never = home.dir.path().join("out/never");
    assert_eq!(
        home.on(&[
            "build",
            "package",
            "--no-run",
            "--day",
            "tomorrow",
            "--to",
            never.to_str().unwrap(),
        ])
        .unwrap_err(),
        "daudio: `tomorrow` is not a day: write it as 2027-01-31"
    );
    assert!(!never.exists());

    // The same project gives the same bytes.
    let second = home.dir.path().join("out/second");
    home.on(&[
        "build",
        "package",
        "--no-run",
        "--day",
        "2027-01-31",
        "--to",
        second.to_str().unwrap(),
    ])
    .unwrap();
    let again = files_under(&second);
    assert_eq!(again, files_under(&first));
    for file in &again {
        assert!(
            fs::read(first.join(file)).unwrap() == fs::read(second.join(file)).unwrap(),
            "{file} is another the second time"
        );
    }

    // A tool writes the same.
    let third = home.dir.path().join("out/third");
    let told = home.tools(&[(
        "build_package",
        json!({ "project": "overdrive", "to": third, "no_run": true, "day": "2027-01-31" }),
    )]);
    assert!(
        both(&told[0])
            .unwrap()
            .contains("overdrive.tar of them all"),
        "{told:?}"
    );
    assert!(
        fs::read(third.join("overdrive.tar")).unwrap()
            == fs::read(first.join("overdrive.tar")).unwrap()
    );

    // It is written only where somebody names: into nothing that has
    // something in it, and never into a projects repository.
    assert_eq!(
        home.on(&[
            "build",
            "package",
            "--no-run",
            "--to",
            first.to_str().unwrap()
        ])
        .unwrap_err(),
        format!(
            "daudio: {} is not empty: a package is written into a directory of its own",
            first.display()
        )
    );
    let inside = home.project("overdrive").join("package");
    assert_eq!(
        home.on(&[
            "build",
            "package",
            "--no-run",
            "--to",
            inside.to_str().unwrap()
        ])
        .unwrap_err(),
        format!(
            "daudio: {} is inside the projects repository: a package is written somewhere else",
            inside.display()
        )
    );
    assert!(!inside.exists());
    let fourth = home.dir.path().join("out/fourth");
    let refused = home
        .on(&[
            "build",
            "package",
            "--no-run",
            "--to",
            fourth.to_str().unwrap(),
            "--art",
            "paint",
        ])
        .unwrap_err();
    assert!(refused.starts_with("daudio: "), "{refused}");
    assert!(!fourth.exists());
}
