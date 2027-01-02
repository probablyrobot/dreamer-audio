//! `daudio mcp` driven as a harness drives it: started in a fresh projects
//! repository, spoken to in JSON-RPC lines. Everything is in a temporary
//! home; no harness is run.

use base64::Engine as _;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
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
        home
    }

    fn repository(&self) -> PathBuf {
        self.dir.path().join("Devel/dreamer-audio-projects")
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
            .env_remove("XDG_CONFIG_HOME")
            // Without a key the tools of the web search are not offered.
            .env_remove("PARALLEL_API_KEY")
            .env_remove("EXA_API_KEY")
            // Nor an image model's: its tool is offered only with one.
            .env_remove("OPENAI_API_KEY")
            .env_remove("BFL_API_KEY");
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

    /// Starts the server as `.mcp.json` says to, in the repository.
    fn mcp(&self) -> Mcp {
        let settings: Value =
            serde_json::from_str(&fs::read_to_string(self.repository().join(".mcp.json")).unwrap())
                .unwrap();
        let server = &settings["mcpServers"]["daudio"];
        assert_eq!(server["command"], "daudio");
        let arguments: Vec<&str> = server["args"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let mut child = self
            .command()
            .args(arguments)
            .current_dir(self.repository())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut mcp = Mcp {
            child,
            stdin,
            stdout,
            next: 0,
        };
        let hello = mcp.request(
            "initialize",
            json!({ "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": { "name": "test", "version": "0" } }),
        );
        assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(hello["result"]["serverInfo"]["name"], "daudio");
        assert_eq!(hello["result"]["capabilities"], json!({ "tools": {} }));
        mcp.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        mcp
    }
}

struct Mcp {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

impl Mcp {
    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap();
        self.stdin.flush().unwrap();
    }

    /// Sends a request and returns its answer, which is the next line: a
    /// notification gets none, so nothing else is ever in the way.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let answer: Value =
            serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line}"));
        assert_eq!(answer["jsonrpc"], "2.0");
        assert_eq!(answer["id"], id);
        answer
    }

    /// Calls a tool: what it said, or what it said when it failed.
    fn call(&mut self, name: &str, arguments: Value) -> Result<String, String> {
        let answer = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        let result = &answer["result"];
        assert_eq!(result["content"][0]["type"], "text", "{answer}");
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        if result["isError"] == true {
            Err(text)
        } else {
            Ok(text)
        }
    }

    /// Ends standard input, at which the server stops.
    fn close(mut self) {
        drop(self.stdin);
        assert!(self.child.wait().unwrap().success());
    }
}

#[test]
fn an_agent_builds_a_small_circuit_through_the_tools() {
    let home = Home::new();
    home.run(&["projects", "new", "buffer", "--folder", "pedals"])
        .unwrap();
    home.with_backend(|| {
        let mut mcp = home.mcp();

        // The tools, each with a schema of what it takes.
        let listed = mcp.request("tools/list", json!({}));
        let tools = listed["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|tool| tool["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "projects_list", "project_select", "circuit_read", "circuit_check", "circuit_controls", "circuit_lint", "circuit_picture", "sim_netlist", "sim_list", "sim_run", "sim_cancel", "audio_list", "audio_add", "audio_make", "sim_generator", "measure", "measure_history", "measure_compare", "measure_targets", "measure_target_set", "measure_target_remove", "measure_check", "sounds_list", "sounds_show", "sounds_add", "sounds_fetch", "sounds_get", "sounds_make", "sounds_copy", "sounds_remove", "sounds_rename", "play_list", "play_start", "play_stop", "play_status", "live_start", "live_stop", "live_latency", "live_record", "live_status", "live_set", "live_check", "live_spread", "sim_set", "sim_remove", "models_list", "models_show", "models_import", "models_find", "models_verify", "models_jfet", "models_remove", "parts_search", "parts_show", "parts_missing", "parts_seed", "parts_live", "parts_add", "parts_edit", "parts_remove", "bom_show", "bom_edit", "bom_buy", "bom_sellers", "bom_offers", "bom_offer", "enclosure_show", "enclosure_edit", "enclosure_picture", "enclosure_art", "enclosure_art_graphic", "enclosure_art_painting", "enclosure_art_part", "enclosure_art_image", "enclosure_art_look", "enclosure_art_candidates", "enclosure_art_choose", "enclosure_art_discard", "enclosure_view", "enclosure_boxes", "enclosure_kinds", "enclosure_hardware", "enclosure_export", "heat_show", "heat_edit", "build_plan", "build_package", "build_check", "build_edit", "build_unit", "build_built", "import_spice", "import_ltspice", "import_kicad", "ref_add", "ref_list", "ref_show", "ref_remove", "circuit_kinds",
                "circuit_edit", "circuit_undo", "circuit_redo", "circuit_show", "board_read", "board_left", "board_new", "board_edit", "board_footprints", "board_faults", "board_strips", "board_export", "board_rules", "board_enclosures", "board_picture", "board_import"
            ]
        );
        for tool in tools {
            assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
            assert!(tool["description"].as_str().unwrap().len() > 20);
        }
        let edit = tools.iter().find(|tool| tool["name"] == "circuit_edit").unwrap();
        assert_eq!(edit["inputSchema"]["properties"]["ops"]["items"]["oneOf"].as_array().unwrap().len(), 31);

        // Nothing is selected yet, and a tool that needs a project says so.
        assert_eq!(mcp.call("projects_list", json!({})).unwrap(), "pedals/\n  buffer\nno project is selected\n");
        assert_eq!(mcp.call("circuit_read", json!({})).unwrap_err(), "no project is selected");
        assert_eq!(mcp.call("project_select", json!({ "project": "pedals/buffer" })).unwrap(), "selected pedals/buffer\n");
        assert_eq!(mcp.call("projects_list", json!({})).unwrap(), "pedals/\n  buffer  (selected)\n");
        assert!(mcp.call("circuit_kinds", json!({})).unwrap().contains("jfet_n           d g s\n"));

        // The plan first: the stages, in signal order.
        let planned = mcp
            .call(
                "circuit_edit",
                json!({ "ops": [
                    { "op": "describe", "name": "Buffer", "description": "A JFET source follower." },
                    { "op": "add_stage", "id": "buffer", "name": "Buffer" },
                    { "op": "add_stage", "id": "supply", "name": "Supply" },
                ] }),
            )
            .unwrap();
        assert_eq!(
            planned,
            "pedals/buffer:\ndescribed the circuit\nadded the stage Buffer\nadded the stage Supply\nno problems\n"
        );

        // A stage as one list. The first try has a pin the part does not
        // have: the whole list is refused and nothing is changed.
        let stage = |gate: &str| {
            json!({ "ops": [
                { "op": "add", "ref": "C1", "kind": "capacitor", "value": "100n", "stage": "buffer", "pins": { "1": "in", "2": "g" } },
                { "op": "add", "ref": "R1", "kind": "resistor", "value": "1M", "stage": "buffer", "pins": { "1": "g", "2": "vref" } },
                { "op": "add", "ref": "Q1", "kind": "jfet_n", "model": "J201", "stage": "buffer", "pins": { "d": "vcc", gate: "g", "s": "s" } },
                { "op": "add", "ref": "R2", "kind": "resistor", "value": "10k", "stage": "buffer", "pins": { "1": "s", "2": "gnd" } },
                { "op": "add", "ref": "C2", "kind": "capacitor", "value": "1u", "stage": "buffer", "pins": { "1": "s", "2": "out" } },
                { "op": "add", "ref": "R3", "kind": "resistor", "value": "100k", "stage": "buffer", "pins": { "1": "out", "2": "gnd" } },
            ] })
        };
        assert_eq!(
            mcp.call("circuit_edit", stage("b")).unwrap_err(),
            "change 3 of 6 (add): an N-channel JFET has no pin \"b\"; its pins are d, g, s; nothing was changed"
        );
        assert!(mcp.call("circuit_read", json!({})).unwrap().contains("0 components"));
        let built = mcp.call("circuit_edit", stage("g")).unwrap();
        assert!(built.starts_with("pedals/buffer:\nadded C1 (capacitor 100n)\n"), "{built}");
        // It is not finished, and the answer says what is missing.
        assert!(built.contains("\nproblem: "), "{built}");

        // The supply, the reference and the ports finish it.
        let finished = mcp
            .call(
                "circuit_edit",
                json!({ "ops": [
                    { "op": "add", "ref": "R4", "kind": "resistor", "value": "10k", "stage": "supply", "pins": { "1": "vcc", "2": "vref" } },
                    { "op": "add", "ref": "R5", "kind": "resistor", "value": "10k", "stage": "supply", "pins": { "1": "vref", "2": "gnd" } },
                    { "op": "add", "ref": "C3", "kind": "capacitor_polarized", "value": "47u", "stage": "supply", "pins": { "+": "vref", "-": "gnd" } },
                    { "op": "net_class", "net": "vcc", "class": "supply" },
                    { "op": "add_port", "name": "in", "kind": "input", "net": "in", "source": { "kind": "pickup", "resistance": "6k", "inductance": "2.5", "capacitance": "500p" } },
                    { "op": "add_port", "name": "out", "kind": "output", "net": "out", "load": { "kind": "resistive", "resistance": "1M" } },
                    { "op": "add_port", "name": "9V", "kind": "supply", "net": "vcc", "voltage": "9" },
                    { "op": "add_probe", "name": "out", "net": "out" },
                ] }),
            )
            .unwrap();
        assert!(finished.ends_with("added the probe out on out\nno problems\n"), "{finished}");
        assert_eq!(mcp.call("circuit_check", json!({})).unwrap(), "pedals/buffer: no problems\n");
        // Its controls: it has none, and one cannot be tried without its name.
        assert_eq!(mcp.call("circuit_controls", json!({})).unwrap(), "pedals/buffer:\nthe circuit has no controls\n");
        assert_eq!(mcp.call("circuit_controls", json!({ "setting": 0.5 })).unwrap_err(), "give the `ref` of the control to try");

        // Read back, whole and in part; by name as well as by selection.
        let read = mcp.call("circuit_read", json!({ "project": "pedals/buffer" })).unwrap();
        assert!(read.starts_with("pedals/buffer:\nBuffer: A JFET source follower.\n9 components, 7 nets, 0 controls, 3 ports, 1 probe\n"), "{read}");
        assert!(read.contains("\nStage buffer: Buffer\n  C1 capacitor 100n  1=in 2=g\n"));
        assert!(read.contains("  Q1 jfet_n J201  d=vcc g=g s=s\n"));
        let q1 = mcp.call("circuit_read", json!({ "item": "Q1" })).unwrap();
        assert!(q1.contains("  pin s: s, with C2.1 R2.1\n"), "{q1}");

        // A change, taken back and made again.
        assert_eq!(
            mcp.call("circuit_edit", json!({ "ops": [{ "op": "set", "ref": "R2", "field": "value", "value": "4.7k" }] })).unwrap(),
            "pedals/buffer:\nR2: value is 4.7k\nno problems\n"
        );
        assert_eq!(mcp.call("circuit_undo", json!({})).unwrap(), "pedals/buffer: took back\nR2: value is 4.7k\nno problems\n");
        assert!(mcp.call("circuit_read", json!({ "item": "R2" })).unwrap().contains("  value: 10k\n"));
        assert_eq!(mcp.call("circuit_redo", json!({})).unwrap(), "pedals/buffer: made again\nR2: value is 4.7k\nno problems\n");
        assert_eq!(mcp.call("circuit_show", json!({ "target": "Q1" })).unwrap(), "pedals/buffer: showing component Q1\n");
        // A view is asked for, alone or with a piece in it; the command
        // says the same.
        assert_eq!(mcp.call("circuit_show", json!({ "view": "board" })).unwrap(), "pedals/buffer: showing the board\n");
        assert_eq!(
            mcp.call("circuit_show", json!({ "target": "Q1", "view": "enclosure" })).unwrap(),
            "pedals/buffer: showing component Q1 in the enclosure\n"
        );
        assert_eq!(
            mcp.call("circuit_show", json!({ "view": "3d" })).unwrap_err(),
            "there is no view `3d`; the views are schematic, board, enclosure"
        );
        assert_eq!(
            mcp.call("circuit_show", json!({})).unwrap_err(),
            "say what to show: a `target`, a `view`, a `sheet`, or several"
        );
        // The schematic's arrangement is asked for the same way.
        assert_eq!(
            mcp.call("circuit_show", json!({ "sheet": "single" })).unwrap(),
            "pedals/buffer: showing the schematic, on a single sheet\n"
        );
        assert_eq!(
            mcp.call("circuit_show", json!({ "target": "Q1", "sheet": "staged" })).unwrap(),
            "pedals/buffer: showing component Q1, by stage\n"
        );
        assert_eq!(
            mcp.call("circuit_show", json!({ "sheet": "folded" })).unwrap_err(),
            "\"folded\" is not an arrangement; use staged or single"
        );
        assert_eq!(home.run(&["show", "--sheet", "single"]).unwrap(), "showing the schematic, on a single sheet");
        assert_eq!(
            home.run(&["show", "--sheet", "folded"]).unwrap_err(),
            "daudio: \"folded\" is not an arrangement; use staged or single"
        );
        assert_eq!(home.run(&["show", "--view", "schematic"]).unwrap(), "showing the schematic");
        assert_eq!(home.run(&["show", "Q1", "--view", "board"]).unwrap(), "showing component Q1 in the board");
        assert_eq!(
            home.run(&["show", "--view", "3d"]).unwrap_err(),
            "daudio: there is no view `3d`; the views are schematic, board, enclosure"
        );

        // Nothing is placed yet, and the linter says so; one operation lays
        // the circuit out, and then it reads well.
        let lint = mcp.call("circuit_lint", json!({})).unwrap();
        assert!(lint.starts_with("pedals/buffer:\nC1: C1, C2, C3, Q1, R1, R2, R3, R4 and 1 more have no place; "), "{lint}");
        let tidied = mcp.call("circuit_edit", json!({ "ops": [{ "op": "tidy" }] })).unwrap();
        assert!(tidied.starts_with("pedals/buffer:\nlaid out 9 components in 2 stages; drew "), "{tidied}");
        assert_eq!(mcp.call("circuit_lint", json!({})).unwrap(), "pedals/buffer: reads well\n");
        // The same circuit on a single sheet: every circuit has that
        // drawing, and an operation that says `sheet` changes it alone.
        assert_eq!(
            mcp.call("circuit_lint", json!({ "sheet": "single" })).unwrap(),
            "pedals/buffer: reads well\n"
        );
        let single = mcp
            .call("circuit_edit", json!({ "ops": [{ "op": "tidy", "sheet": "single" }] }))
            .unwrap();
        assert!(
            single.starts_with("pedals/buffer:\nlaid out 9 components on one sheet, ")
                && single.contains(", on the single sheet\n"),
            "{single}"
        );
        // Nothing of the staged drawing moved.
        assert_eq!(mcp.call("circuit_lint", json!({})).unwrap(), "pedals/buffer: reads well\n");
        assert_eq!(
            mcp.call("circuit_edit", json!({ "ops": [{ "op": "tidy", "sheet": "single", "stage": "in" }] }))
                .unwrap_err(),
            "the single sheet is laid out whole: leave the stage out; nothing was changed"
        );
        assert_eq!(
            mcp.call("circuit_lint", json!({ "sheet": "single" })).unwrap(),
            "pedals/buffer: reads well\n"
        );
        // A part put beside another by relation, not by coordinates.
        let placed = mcp
            .call("circuit_edit", json!({ "ops": [{ "op": "place", "ref": "R3", "relation": "below", "of": "C2", "pin": "2", "faces": "down" }] }))
            .unwrap();
        assert!(placed.starts_with("pedals/buffer:\nR3 is below C2, at "), "{placed}");

        // The file is the circuit, written the one way it is written.
        let file = home.repository().join("projects/pedals/buffer/circuit.json");
        let text = fs::read_to_string(file).unwrap();
        let circuit = daudio_core::circuit::Circuit::from_json(&text).unwrap();
        assert_eq!(circuit.to_json(), text);
        assert!(circuit.single.is_some(), "the single sheet is kept in the file");
        assert_eq!(circuit.components.len(), 9);
        assert!(circuit.problems().is_empty());

        // What is not the protocol is answered as the protocol says.
        assert_eq!(mcp.request("ping", json!({}))["result"], json!({}));
        assert_eq!(mcp.request("resources/list", json!({}))["error"]["code"], -32601);
        let unknown = mcp.request("tools/call", json!({ "name": "explode", "arguments": {} }));
        assert_eq!(unknown["error"]["code"], -32602);
        assert_eq!(
            mcp.call("circuit_edit", json!({ "ops": [{ "op": "explode" }] })).unwrap_err().split(':').next(),
            Some("`ops` is not a list of operations")
        );
        mcp.send(&json!("not a request"));
        let mut line = String::new();
        mcp.stdout.read_line(&mut line).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["error"]["code"], -32600);
        mcp.close();
    });
}

#[test]
fn without_the_window_the_tools_work_on_a_named_project() {
    let home = Home::new();
    home.run(&["projects", "new", "buffer"]).unwrap();
    let mut mcp = home.mcp();
    assert_eq!(
        mcp.call("projects_list", json!({})).unwrap(),
        "buffer\nno project is selected\n"
    );
    let made = mcp
        .call(
            "circuit_edit",
            json!({ "project": "buffer", "ops": [{ "op": "add", "ref": "R1", "kind": "resistor", "value": "10k" }] }),
        )
        .unwrap();
    assert!(
        made.starts_with("buffer:\nadded R1 (resistor 10k)\n"),
        "{made}"
    );
    assert!(
        mcp.call("circuit_read", json!({ "project": "buffer" }))
            .unwrap()
            .contains("  R1 resistor 10k  1=- 2=-\n")
    );
    // A picture needs no window: an image an agent can take in, and a
    // line saying what it is.
    let answer = mcp.request(
        "tools/call",
        json!({ "name": "circuit_picture", "arguments": { "project": "buffer" } }),
    );
    let content = &answer["result"]["content"];
    assert_eq!(answer["result"]["isError"], false, "{answer}");
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    let png = base64::engine::general_purpose::STANDARD
        .decode(content[0]["data"].as_str().unwrap())
        .unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    // The size is in the file's header, and in what the tool says.
    let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    let [width, height] = [side(16), side(20)];
    assert!(
        width.max(height) <= 1568 && width.min(height) >= 100,
        "{width} by {height}"
    );
    assert_eq!(
        content[1]["text"],
        format!("buffer: the whole circuit, {width} by {height} pixels\n")
    );
    assert_eq!(
        mcp.call(
            "circuit_picture",
            json!({ "project": "buffer", "stage": "tone" })
        )
        .unwrap_err(),
        "there is no stage `tone` in `buffer`; it has no stages"
    );
    assert_eq!(
        mcp.call(
            "circuit_picture",
            json!({ "project": "buffer", "overlays": ["currents"] })
        )
        .unwrap_err(),
        "there is no overlay `currents`; the overlays are voltages, heat, classes"
    );
    // The single sheet's picture: another drawing of the same circuit.
    let single = mcp.request(
        "tools/call",
        json!({ "name": "circuit_picture", "arguments": { "project": "buffer", "sheet": "single" } }),
    );
    assert_eq!(single["result"]["isError"], false, "{single}");
    assert_eq!(single["result"]["content"][0]["type"], "image");
    assert!(
        single["result"]["content"][1]["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("buffer: the whole circuit, ")),
        "{single}"
    );
    assert_eq!(
        mcp.call(
            "circuit_picture",
            json!({ "project": "buffer", "sheet": "single", "stage": "tone" })
        )
        .unwrap_err(),
        "the single sheet has no stage to show alone: leave the stage out"
    );
    // The enclosure's picture, once the project has a box.
    assert_eq!(
        mcp.call("enclosure_picture", json!({ "project": "buffer" }))
            .unwrap_err(),
        "`buffer` has no box of a known size yet: `daudio enclosure box 125B` gives it one"
    );
    mcp.call(
        "enclosure_edit",
        json!({ "project": "buffer", "ops": [{ "op": "box", "name": "1590B" }] }),
    )
    .unwrap();
    let answer = mcp.request(
        "tools/call",
        json!({ "name": "enclosure_picture",
                "arguments": { "project": "buffer", "look": "solid", "turn": 200 } }),
    );
    let content = &answer["result"]["content"];
    assert_eq!(answer["result"]["isError"], false, "{answer}");
    assert_eq!(content[0]["type"], "image");
    let said = content[1]["text"].as_str().unwrap();
    assert!(
        said.starts_with("buffer: the box, turned 200 degrees, "),
        "{said}"
    );
    assert_eq!(
        mcp.call(
            "enclosure_picture",
            json!({ "project": "buffer", "overlays": ["classes"] })
        )
        .unwrap_err(),
        "the enclosure has no `classes` to lay over it: it has heat"
    );

    // A painting, drawn here: the answer is the panel as it now looks,
    // with the measure of its colours, so that whoever drew it can
    // judge it and go on.
    let painted = mcp.request(
        "tools/call",
        json!({ "name": "enclosure_art_painting", "arguments": {
            "project": "buffer", "id": "face", "panel": "top",
            "svg": "<svg viewBox='0 0 60 112'><g id='sky'><rect width='60' height='112' \
                    fill='#c8102e'/></g><g id='eye'><circle cx='30' cy='40' r='9' fill='#fff1c9' \
                    stroke='#170a12' stroke-width='1'/><text x='5' y='5'>hi</text></g></svg>" } }),
    );
    let content = &painted["result"]["content"];
    assert_eq!(painted["result"]["isError"], false, "{painted}");
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    let said = content[1]["text"].as_str().unwrap();
    assert!(
        said.starts_with(
            "buffer: the painting `face` is on the top, under the rest; not taken, being no \
             shape: text\nbuffer: the top as it is looked at, "
        ),
        "{said}"
    );
    assert!(
        said.contains("\nof what is seen of the artwork: red 9"),
        "{said}"
    );
    assert_eq!(
        mcp.call(
            "enclosure_art_part",
            json!({ "project": "buffer", "id": "face" })
        )
        .unwrap(),
        "buffer: the painting `face`, from the back:\n  sky: 1 shape\n  eye: 1 shape\n"
    );
    // A part's colours changed: the picture again, and the measure with
    // the brief held to it.
    mcp.call(
        "enclosure_edit",
        json!({ "project": "buffer", "ops": [{ "op": "art_brief", "dominant": "red" }] }),
    )
    .unwrap();
    let again = mcp.request(
        "tools/call",
        json!({ "name": "enclosure_art_part", "arguments": {
            "project": "buffer", "id": "face", "part": "sky",
            "recolour": [["#c8102e", "#1030d0"]] } }),
    );
    let content = &again["result"]["content"];
    assert_eq!(content[0]["type"], "image", "{again}");
    let said = content[1]["text"].as_str().unwrap();
    assert!(
        said.starts_with(
            "buffer: in the painting `face`: 1 of the colours of the part `sky` are changed\n"
        ),
        "{said}"
    );
    assert!(
        said.contains(
            "\nwrong: the brief asks for red to take most of what is seen, and blue does: blue 9"
        ),
        "{said}"
    );
    let looked = mcp.request(
        "tools/call",
        json!({ "name": "enclosure_art_look", "arguments": { "project": "buffer" } }),
    );
    assert_eq!(looked["result"]["content"][0]["type"], "image", "{looked}");
    assert!(
        looked["result"]["content"][1]["text"]
            .as_str()
            .unwrap()
            .starts_with("buffer: the top as it is looked at, "),
        "{looked}"
    );
    for (arguments, why) in [
        (
            json!({ "project": "buffer", "id": "face", "panel": "top" }),
            "the drawing is needed, as `svg` or `file`",
        ),
        (
            json!({ "project": "buffer", "id": "face", "svg": "<svg viewBox='0 0 1 1'><rect width='1' height='1'/></svg>" }),
            "say the `panel` it covers, or the panels it wraps `over`",
        ),
        (
            json!({ "project": "buffer", "id": "face", "panel": "top", "svg": "<svg viewBox='0 0 1 1'><script/></svg>" }),
            "drawn here: the file has no shape to take (it has: script)",
        ),
    ] {
        assert_eq!(
            mcp.call("enclosure_art_painting", arguments).unwrap_err(),
            why
        );
    }
    assert_eq!(
        mcp.call(
            "enclosure_art_image",
            json!({ "project": "buffer", "id": "photo", "panel": "top", "file": "/nowhere/at/all.png" })
        )
        .unwrap_err(),
        "/nowhere/at/all.png cannot be read: No such file or directory (os error 2)"
    );

    // The netlist, under its hash; or why there is none.
    let made = mcp
        .call("sim_netlist", json!({ "project": "buffer" }))
        .unwrap();
    let (first, rest) = made.split_once('\n').unwrap();
    assert!(
        first.starts_with("buffer: netlist ") && first.len() == 16 + 32,
        "{first}"
    );
    assert!(
        rest.starts_with("* buffer\n") && rest.contains("\nR1 "),
        "{rest}"
    );
    mcp.call(
        "circuit_edit",
        json!({ "project": "buffer", "ops": [{ "op": "add", "ref": "Q1", "kind": "npn", "model": "BC549" }] }),
    )
    .unwrap();
    assert_eq!(
        mcp.call("sim_netlist", json!({ "project": "buffer" }))
            .unwrap_err(),
        "buffer cannot be simulated:\nQ1.model: the model BC549 of Q1 is not in the model library"
    );

    // What needs the window says so, and how the user starts it.
    for (tool, arguments) in [
        ("project_select", json!({ "project": "buffer" })),
        ("circuit_show", json!({ "target": "R1" })),
    ] {
        let refused = mcp.call(tool, arguments).unwrap_err();
        assert_eq!(
            refused,
            format!(
                "{tool} needs the window, which is not running; the user starts it with `daudio up`"
            )
        );
    }
    assert!(
        mcp.call("circuit_undo", json!({ "project": "buffer" }))
            .unwrap_err()
            .starts_with("undo needs the running backend")
    );
    assert!(
        mcp.call(
            "circuit_edit",
            json!({ "ops": [{ "op": "remove", "ref": "R1" }] })
        )
        .unwrap_err()
        .contains("name one with --project")
    );
    mcp.close();
}

#[test]
fn a_projects_repository_carries_the_instructions_and_keeps_what_the_user_wrote() {
    let home = Home::new();
    let root = home.repository();
    let read = |name: &str| fs::read_to_string(root.join(name)).unwrap();
    // A new repository has them all, committed with the rest.
    assert!(read("AGENTS.md").contains("| change it, several changes as one | `circuit_edit` |"));
    assert_eq!(read("CLAUDE.md"), "@AGENTS.md\n");
    let skills = [
        "circuit-design",
        "parts-and-buying",
        "simulation",
        "live-play",
        "heat",
        "board",
        "chassis",
        "production",
        "circuit-import",
    ];
    let skill = |name: &str| format!(".claude/skills/{name}/SKILL.md");
    for name in skills {
        let text = read(&skill(name));
        assert!(
            text.starts_with(&format!("---\nname: {name}\ndescription: ")),
            "{name}"
        );
        assert!(
            text.contains("\n<!-- daudio skill, sha256 of the rest "),
            "{name}"
        );
        // The block of AGENTS.md names each.
        assert!(
            read("AGENTS.md").contains(&format!("| `{name}` | ")),
            "{name}"
        );
    }
    assert!(read(".mcp.json").contains("\"daudio\""));
    assert_eq!(
        home.run(&["projects", "status"])
            .unwrap()
            .lines()
            .filter(|line| line.contains("AGENTS") || line.contains(".mcp"))
            .count(),
        0
    );
    assert_eq!(
        home.run(&["projects", "update-instructions"]).unwrap(),
        "the instructions are current"
    );

    // The user adds their own, and an older build's block is in the file.
    let mine = read("AGENTS.md").replace("## The workbench", "## An older heading")
        + "\n## Mine\n\nUse 1% resistors.\n";
    fs::write(root.join("AGENTS.md"), &mine).unwrap();
    fs::write(
        root.join(".mcp.json"),
        r#"{"mcpServers": {"other": {"command": "x"}}}"#,
    )
    .unwrap();
    fs::remove_file(root.join(".claude/skills/circuit-design/SKILL.md")).unwrap();
    assert_eq!(
        home.run(&["projects", "update-instructions"]).unwrap(),
        "wrote AGENTS.md\nwrote .mcp.json\nwrote .claude/skills/circuit-design/SKILL.md"
    );
    let updated = read("AGENTS.md");
    assert!(updated.contains("## The workbench") && !updated.contains("## An older heading"));
    assert!(updated.ends_with("\n## Mine\n\nUse 1% resistors.\n"));
    let settings: Value = serde_json::from_str(&read(".mcp.json")).unwrap();
    assert_eq!(settings["mcpServers"]["other"]["command"], "x");
    assert_eq!(
        settings["mcpServers"]["daudio"],
        json!({ "command": "daudio", "args": ["mcp"] })
    );
    assert_eq!(
        home.run(&["projects", "update-instructions"]).unwrap(),
        "the instructions are current"
    );

    // A repository from before there were several skills: the one it
    // has is an earlier build's text, with no stamp, and the rest are
    // not there. It gets them all, and the old one is replaced.
    let earlier = "# Designing a circuit\n\nAn earlier build's text.\n";
    for name in &skills[1..] {
        fs::remove_dir_all(root.join(format!(".claude/skills/{name}"))).unwrap();
    }
    // Not one a build came with: somebody's own, with no stamp.
    fs::write(root.join(skill("circuit-design")), earlier).unwrap();
    let said = home.run(&["projects", "update-instructions"]).unwrap();
    assert_eq!(
        said.lines().collect::<Vec<_>>(),
        [
            "kept .claude/skills/circuit-design/SKILL.md, which was changed here; this build's \
             is beside it as .claude/skills/circuit-design/SKILL.md.daudio, and `daudio \
             projects update-instructions --replace circuit-design` puts it in place of yours",
            "wrote .claude/skills/parts-and-buying/SKILL.md",
            "wrote .claude/skills/simulation/SKILL.md",
            "wrote .claude/skills/live-play/SKILL.md",
            "wrote .claude/skills/heat/SKILL.md",
            "wrote .claude/skills/board/SKILL.md",
            "wrote .claude/skills/chassis/SKILL.md",
            "wrote .claude/skills/production/SKILL.md",
            "wrote .claude/skills/circuit-import/SKILL.md",
        ]
    );
    assert_eq!(read(&skill("circuit-design")), earlier);
    let beside = read(".claude/skills/circuit-design/SKILL.md.daudio");
    assert!(beside.starts_with("---\nname: circuit-design\n"));

    // A skill the user changed is theirs, and is said each time.
    let mine = read(&skill("board")) + "\nWe order from the shop in town.\n";
    fs::write(root.join(skill("board")), &mine).unwrap();
    let said = home.run(&["projects", "update-instructions"]).unwrap();
    assert_eq!(said.lines().count(), 2, "{said}");
    assert!(said.contains("kept .claude/skills/board/SKILL.md, which was changed here"));
    assert_eq!(read(&skill("board")), mine);

    // Asked to, this build's goes in place of one, and only that one.
    assert_eq!(
        home.run(&[
            "projects",
            "update-instructions",
            "--replace",
            "circuit-design"
        ])
        .unwrap()
        .lines()
        .next()
        .unwrap(),
        "wrote .claude/skills/circuit-design/SKILL.md"
    );
    assert_eq!(read(&skill("circuit-design")), beside);
    assert!(
        !root
            .join(".claude/skills/circuit-design/SKILL.md.daudio")
            .exists()
    );
    assert_eq!(read(&skill("board")), mine);
    let refused = home
        .run(&["projects", "update-instructions", "--replace", "soldering"])
        .unwrap_err();
    assert!(
        refused.contains("`soldering` is no skill of this build's; they are circuit-design, "),
        "{refused}"
    );
}
