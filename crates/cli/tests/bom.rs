//! `daudio bom`: the bill of materials of a project is derived and
//! shown, and what the project keeps for it is changed, from the command
//! line and through the tools. Everything is in a temporary home, and
//! nothing here needs a backend.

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
fn the_list_is_shown_and_what_is_kept_is_changed() {
    let home = Home::with("booster");
    let shown = home.on(&["bom", "show", "--no-run"]).unwrap();
    assert!(
        shown.starts_with("booster:\n1 x R2: any 10k resistor, 1%\n"),
        "{shown}"
    );
    assert!(shown.contains("\n1 x Q1: 2N5088 (onsemi)\n"), "{shown}");
    assert!(
        shown.ends_with(
            "7 lines, 8 to buy; 6 with no part chosen\n7 lines are still only needs: no real part with a maker's number confirmed on a page\n7 lines have no price\nnote: no run at \
             rest says what the parts must withstand: ratings are not checked"
        ),
        "{shown}"
    );

    // Choosing a part is a change to the circuit; the list follows it.
    home.on(&["circuit", "set", "C2", "part", "C-FILM-63V"])
        .unwrap();
    assert_eq!(
        home.on(&[
            "bom",
            "price",
            "C2",
            "0.21",
            "--currency",
            "EUR",
            "--source",
            "a shop's page",
            "--date",
            "2026-12-20"
        ]),
        Ok("booster: the line of C2 costs 0.21 EUR each (a shop's page, 2026-12-20)".to_owned())
    );
    assert_eq!(
        home.on(&["bom", "fit", "C3", "SW1", "--no"]),
        Ok("booster: C3, SW1 are not fitted".to_owned())
    );
    assert_eq!(
        home.on(&["bom", "note", "film, not ceramic", "C2"]),
        Ok("booster: noted on C2: film, not ceramic".to_owned())
    );
    assert_eq!(
        home.on(&[
            "bom",
            "extra",
            "enclosure",
            "--description",
            "1590B die-cast enclosure",
            "--price",
            "7.90",
            "--currency",
            "EUR",
            "--source",
            "a shop's page",
            "--date",
            "2026-12-20",
        ]),
        Ok("booster: added the extra line enclosure: 1 x 1590B die-cast enclosure".to_owned())
    );
    assert_eq!(
        home.on(&[
            "bom",
            "extra",
            "knob",
            "--description",
            "knob",
            "--quantity",
            "2"
        ]),
        Ok("booster: added the extra line knob: 2 x knob".to_owned())
    );
    let shown = home.on(&["bom", "show", "--no-run"]).unwrap();
    for part in [
        "1 x C3: any 1n capacitor [not fitted]\n",
        "1 x C2: C-FILM-63V (polyester film box capacitor); 0.21 EUR each\n    note: film, not ceramic\n",
        "1 x enclosure: 1590B die-cast enclosure; 7.90 EUR each\n",
        "2 x knob: knob\n",
        "10 lines, 9 to buy; 6 with no part chosen\n6 lines are still only needs: no real part with a maker's number confirmed on a page\ntotal: 8.11 EUR, at prices since 2026-12-20\n6 lines have no price: the total is short of them\n",
    ] {
        assert!(shown.contains(part), "no `{part}` in:\n{shown}");
    }
    // As JSON it is the same list, for a page or a script.
    let json: Value =
        serde_json::from_str(&home.on(&["bom", "show", "--no-run", "--json"]).unwrap()).unwrap();
    assert_eq!(json["project"], "booster");
    assert_eq!(
        json["bom"]["totals"][0],
        json!({ "currency": "EUR", "amount": "8.11", "since": "2026-12-20" })
    );
    let c2 = json["bom"]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["refs"] == json!(["C2"]))
        .unwrap();
    assert_eq!(c2["key"], "part:c-film-63v");
    assert_eq!(c2["cost"], "0.21");
    // The project holds what was said and nothing else.
    let kept: Value = serde_json::from_str(
        &fs::read_to_string(home.project("booster").join("bom.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        kept["devices"],
        json!({ "C2": { "note": "film, not ceramic" }, "C3": { "fit": false }, "SW1": { "fit": false } })
    );
    assert_eq!(
        kept["extras"][1],
        json!({ "id": "knob", "description": "knob", "quantity": 2 })
    );

    // Written out: rows for a spreadsheet, or a table for the notes.
    let csv = home.on(&["bom", "export", "--no-run"]).unwrap();
    assert!(
        csv.starts_with("Quantity,References,Kind,Value,Part,Description,Fitted,At rest,Marks,"),
        "{csv}"
    );
    assert!(
        csv.contains(
            "\r\n1,C2,capacitor,100n,C-FILM-63V,C-FILM-63V (polyester film box \
             capacitor),yes,,,\"film, not ceramic\",0.21,EUR,0.21,a shop's page,2026-12-20,"
        ),
        "{csv}"
    );
    assert!(
        csv.contains("\r\n1,enclosure,extra,,,1590B die-cast enclosure,yes,,,,7.90,EUR,7.90,"),
        "{csv}"
    );
    let file = home.dir.path().join("list.md");
    assert_eq!(
        home.on(&[
            "bom",
            "export",
            "--format",
            "table",
            "--no-run",
            "--to",
            file.to_str().unwrap()
        ]),
        Ok(format!("booster: wrote 10 lines to {}", file.display()))
    );
    let table = fs::read_to_string(&file).unwrap();
    assert!(
        table.starts_with("| Qty | References | What | At rest | Note | Each |\n"),
        "{table}"
    );
    assert!(table.contains("| 1 | C2 | C-FILM-63V (polyester film box capacitor) |  | film, not ceramic | 0.21 EUR |\n"), "{table}");
    assert!(
        table.ends_with(
            "\n9 to buy. Total 8.11 EUR, at prices since 2026-12-20. 6 lines have no price. \
             Ratings were not checked against a run.\n"
        ),
        "{table}"
    );
    // The tool gives the same.
    let said = home.tools(&[
        (
            "bom_show",
            json!({ "project": "booster", "run": false, "format": "table" }),
        ),
        (
            "bom_show",
            json!({ "project": "booster", "run": false, "format": "csv" }),
        ),
        (
            "bom_show",
            json!({ "project": "booster", "run": false, "format": "xlsx" }),
        ),
    ]);
    assert_eq!(both(&said[0]), Ok(table.as_str()));
    assert_eq!(both(&said[1]).map(str::trim_end), Ok(csv.as_str()));
    assert_eq!(
        both(&said[2]),
        Err("`xlsx` is not a format: text, csv or table")
    );

    // What cannot be done says why.
    assert_eq!(
        home.on(&["bom", "fit", "R9"]),
        Err("daudio: there is no R9 in the circuit's bill of materials".to_owned())
    );
    assert_eq!(
        home.on(&["bom", "price", "R1", "0.02"]),
        Err("daudio: a price has a --currency and a --source: where it was read".to_owned())
    );
    assert_eq!(
        home.on(&["bom", "price", "R1"]),
        Err("daudio: the line of R1 has no price to take away".to_owned())
    );
    assert_eq!(
        home.on(&["bom", "price", "C2"]),
        Ok("booster: the line of C2 has no price any more".to_owned())
    );
    assert_eq!(
        home.on(&["bom", "remove-extra", "knob"]),
        Ok("booster: took out the extra line knob".to_owned())
    );
}

#[test]
fn the_tools_do_what_the_commands_do() {
    let home = Home::with("booster");
    let said = home.tools(&[
        ("bom_show", json!({ "project": "booster", "run": false })),
        (
            "bom_edit",
            json!({ "project": "booster", "ops": [
                { "op": "note", "refs": ["R1"], "note": "metal film" },
                { "op": "fit", "refs": ["C3"], "fit": false },
                { "op": "price", "ref": "Q1", "price": { "each": "0.35", "currency": "EUR",
                    "date": "2026-12-20", "source": "an invoice" } },
                { "op": "extra", "id": "enclosure", "description": "1590B enclosure",
                    "quantity": 1 },
            ] }),
        ),
        (
            "bom_edit",
            json!({ "project": "booster", "ops": [
                { "op": "fit", "refs": ["C1"], "fit": false },
                { "op": "remove_extra", "id": "knob" },
            ] }),
        ),
        (
            "bom_edit",
            json!({ "project": "booster", "ops": [{ "op": "burn" }] }),
        ),
        ("bom_show", json!({ "project": "booster", "run": false })),
    ]);
    assert_eq!(
        both(&said[0]).map(|text| text.lines().next().unwrap_or_default()),
        Ok("booster:")
    );
    assert_eq!(
        both(&said[1]),
        Ok(
            "booster: noted on R1: metal film; C3 is not fitted; the line of Q1 costs 0.35 EUR \
            each (an invoice, 2026-12-20); added the extra line enclosure: 1 x 1590B enclosure\n"
        )
    );
    assert_eq!(
        both(&said[2]),
        Err("change 2: there is no extra line `knob`; nothing was changed")
    );
    assert!(
        both(&said[3]).is_err_and(|text| text.starts_with("`ops` is not a list of changes: ")),
        "{:?}",
        said[3]
    );
    let shown = both(&said[4]).unwrap();
    // C1 was not unfitted: the list that held it was refused whole.
    assert!(
        shown.contains("2 x C1, C2: any 100n capacitor\n"),
        "{shown}"
    );
    assert!(shown.contains("1 x R1: any 2.2M resistor, 1%\n    in the catalogue: R-CF-0.25W-5, R-MF-0.25W-1, R-MF-0.6W-1\n    note: metal film\n"), "{shown}");
    assert!(
        shown.contains("total: 0.35 EUR, at prices since 2026-12-20\n"),
        "{shown}"
    );
    // The tool's answer is the command's.
    assert_eq!(
        home.on(&["bom", "show", "--no-run"]).unwrap(),
        shown.trim_end()
    );
}

/// With ngspice, the list says what the parts see at rest; the command
/// runs the circuit itself when no backend is running.
#[test]
fn the_command_runs_the_circuit_for_what_the_parts_must_withstand() {
    let found = Command::new("ngspice").arg("--version").output().is_ok();
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
        return;
    }
    let home = Home::with("tube-amp");
    home.on(&["circuit", "set", "C19", "part", "C-FILM-63V"])
        .unwrap();
    let shown = home.on(&["bom"]).unwrap();
    let at = shown
        .find("1 x C19: C-FILM-63V")
        .unwrap_or_else(|| panic!("{shown}"));
    let lines: Vec<&str> = shown[at..].lines().take(3).collect();
    assert!(
        lines[1].starts_with("    at rest: ")
            && lines[1].contains(" V at C19, rated 63.0 V (0.")
            && lines[1].ends_with(" times)"),
        "{lines:?}"
    );
    assert!(
        lines[2].starts_with("    ! C-FILM-63V is rated 63 V, and C19 sees "),
        "{lines:?}"
    );
    assert!(!shown.contains("ratings are not checked"), "{shown}");
}
