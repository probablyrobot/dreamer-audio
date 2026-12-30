//! `daudio enclosure`: a box is chosen or sized, what comes through its
//! panels is placed, what is left and wrong is said, and its drawings
//! are written, from the command line and through the tools. Everything
//! is in a temporary home, and nothing here needs a backend or ngspice.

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

/// A PDF's page, across and down, in millimetres.
fn page_of(pdf: &[u8]) -> [f64; 2] {
    assert!(pdf.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(pdf);
    let at = text.find("/MediaBox").expect("a page with no size");
    let numbers: Vec<f64> = text[at..]
        .split(['[', ']'])
        .nth(1)
        .unwrap()
        .split_whitespace()
        .map(|number| number.parse().unwrap())
        .collect();
    [numbers[2] / 72.0 * 25.4, numbers[3] / 72.0 * 25.4]
}

fn fixture(name: &str) -> String {
    let file = format!(
        "{}/../../fixtures/enclosures/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read_to_string(file).unwrap()
}

#[test]
fn the_overdrive_gets_a_125b_and_its_drilling_template() {
    let home = Home::with("overdrive");
    let file = home.project("overdrive").join("enclosure.json");
    // Nothing yet, and no file made to say so.
    let said = home.on(&["enclosure"]).unwrap();
    assert!(said.contains("no box yet"), "{said}");
    assert!(
        said.contains("there is no box yet: choose a standard one, or size one"),
        "{said}"
    );
    assert!(!file.exists());

    assert_eq!(
        home.on(&["enclosure", "box", "125b"]).unwrap(),
        "overdrive: the box is a 125B die-cast box, 65.5 by 121.2 by 39.8 mm"
    );
    assert_eq!(
        home.on(&["enclosure", "material", "al-diecast", "--finish", "powder"])
            .unwrap(),
        "overdrive: the box is of AL-DIECAST, powder"
    );
    assert_eq!(
        home.on(&["enclosure", "place-all"]).unwrap(),
        "overdrive: placed RV1, RV2, RV3, lamp, footswitch, in, out, 9V; the board is taken to \
         hang 10.7 mm under the top, as one does that stands on the long pins of 16 mm \
         potentiometers, and its parts to stand 12 mm from it, which is ours: `board` with \
         `under` and `tall` says what yours does"
    );
    assert_eq!(
        home.on(&["enclosure", "legend", "top", "33,10", "OVERDRIVE"])
            .unwrap(),
        "overdrive: `OVERDRIVE` is written on the top"
    );
    // Four feet stuck on under it: a kind that has no hole.
    for (name, at) in [
        ("foot1", "15,16"),
        ("foot2", "50.5,16"),
        ("foot3", "15,105.5"),
        ("foot4", "50.5,105.5"),
    ] {
        home.on(&["enclosure", "place", name, "bottom", at, "--kind", "foot"])
            .unwrap();
    }
    // Its artwork: the colours, a first design, and a graphic from a
    // file of ours, of which only the path is taken.
    assert_eq!(
        home.on(&["enclosure", "art"]).unwrap(),
        "overdrive: no artwork yet; `daudio enclosure art first` makes a first design"
    );
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "colours",
            "--box",
            "#2F3338",
            "--ink",
            "#f2f2f2"
        ])
        .unwrap(),
        "overdrive: the box is #2f3338, the ink is #f2f2f2"
    );
    assert_eq!(
        home.on(&["enclosure", "art", "first", "--title", "OVERDRIVE"])
            .unwrap(),
        "overdrive: a first design: scale-RV1, name-RV1, scale-RV2, name-RV2, scale-RV3, \
         name-RV3, title; each scale is marked 0 and 10 at its ends, ours: the circuit gives a \
         control a name and no range; `art` with the scale's `from` and `to` says others"
    );
    let bolt = home.dir.path().join("bolt.svg");
    fs::write(
        &bolt,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 36\">\n\
         <script>fetch('http://example.invalid/')</script>\n\
         <path d=\"M14 0 L2 20 H11 L8 36 L22 14 H13 Z\"/>\n</svg>\n",
    )
    .unwrap();
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "graphic",
            "bolt",
            "top",
            "32.75,86",
            "7",
            bolt.to_str().unwrap(),
            "--colour",
            "#e8a23d",
        ])
        .unwrap(),
        "overdrive: the graphic `bolt` is on the top; not taken, being no path: script"
    );
    // What is kept is the reference enclosure, byte for byte.
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        fixture("overdrive-125B.json")
    );
    // The same change again writes nothing.
    let written = fs::metadata(&file).unwrap().modified().unwrap();
    home.on(&["enclosure", "place-all"]).unwrap();
    home.on(&["enclosure", "box", "125B"]).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), written);

    let said = home.on(&["enclosure"]).unwrap();
    for line in [
        "a 125B die-cast box, 65.5 by 121.2 by 39.8 mm",
        "material: AL-DIECAST, powder",
        "screening: the box conducts, and screens what is in it",
        "  RV1 (control): a hole of 7.5 mm, 52.1 mm from the left, 37 mm from the top",
        "  footswitch (footswitch): a hole of 12.5 mm, 32.75 mm from the left, 101.2 mm from the top",
        "  foot1 (foot): no hole, 15 mm from the left, 16 mm from the top",
        "  in (jack): a hole of 9.2 mm, 16 mm from the left, 19.9 mm from the top",
        "legend on the top: OVERDRIVE",
        "artwork: 8 marks on the top",
        "nothing is left to do, and nothing is wrong",
    ] {
        assert!(
            said.lines().any(|said| said == line),
            "no `{line}` in:\n{said}"
        );
    }

    // Its drawings, into a directory that is named.
    let out = home.dir.path().join("out");
    let said = home
        .on(&["enclosure", "export", out.to_str().unwrap()])
        .unwrap();
    assert!(said.starts_with("overdrive: wrote 10 files\n"), "{said}");
    let mut names: Vec<String> = fs::read_dir(&out)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "overdrive-art-top-proof.pdf",
            "overdrive-art-top-uv.pdf",
            "overdrive-art-top-uv.svg",
            "overdrive-body.stl",
            "overdrive-hardware.stl",
            "overdrive-legend-top.svg",
            "overdrive-lid.stl",
            "overdrive-panel-back.pdf",
            "overdrive-panel-top.pdf",
            "overdrive.step"
        ]
    );
    // The artwork for the printer is the stored one, and the solids are
    // the box: a body and a lid, in millimetres.
    assert_eq!(
        fs::read_to_string(out.join("overdrive-art-top-uv.svg")).unwrap(),
        fixture("drawn/overdrive-125B-art-top-uv.svg")
    );
    let body = fs::read_to_string(out.join("overdrive-body.stl")).unwrap();
    assert!(
        body.starts_with("solid overdrive body\n") && body.ends_with("endsolid overdrive body\n")
    );
    let step = fs::read_to_string(out.join("overdrive.step")).unwrap();
    assert!(step.starts_with("ISO-10303-21;\n") && step.contains("FACETED_BREP"));
    assert_eq!(
        home.on(&[
            "enclosure",
            "export",
            out.to_str().unwrap(),
            "--art",
            "gold-leaf"
        ])
        .unwrap_err(),
        "daudio: `gold-leaf` is not a way to put artwork on a box; there are: uv, waterslide, \
         waterslide-mirrored, etch, screen"
    );
    let names: Vec<String> = names
        .into_iter()
        .filter(|name| name.contains("-panel-") || name.contains("-legend-"))
        .collect();

    // A shaded picture of it, as it is looked at: a PNG of the size
    // asked for, and a look that is none is refused.
    let shot = home.dir.path().join("box.png");
    assert_eq!(
        home.on(&[
            "enclosure",
            "render",
            "--shaded",
            "--orbit",
            "top",
            "--apart",
            "20",
            "--ghost",
            "--pixels",
            "320x240",
            "--png",
            shot.to_str().unwrap(),
        ])
        .unwrap(),
        format!(
            "overdrive: wrote {}, seen top, the lid 20 mm off, the walls seen through",
            shot.display()
        )
    );
    let png = fs::read(&shot).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    assert_eq!(
        [&png[16..20], &png[20..24]].map(|size| u32::from_be_bytes(size.try_into().unwrap())),
        [320, 240]
    );
    assert!(
        home.on(&[
            "enclosure",
            "render",
            "--shaded",
            "--orbit",
            "0,120",
            "--png",
            shot.to_str().unwrap()
        ])
        .unwrap_err()
        .contains("raised -90 to 90")
    );
    // The pane is the backend's: without one, the command says so.
    assert!(
        home.on(&["enclosure", "view", "--orbit", "front"])
            .unwrap_err()
            .starts_with("daudio: the pane is the running backend's, and none is running")
    );
    // Each template is a page of A4, so that a millimetre on it is one.
    for name in &names[1..] {
        let pdf = fs::read(out.join(name)).unwrap();
        let [across, down] = page_of(&pdf);
        assert!(
            (across - 210.0).abs() < 0.05 && (down - 297.0).abs() < 0.05,
            "{name}: {across} by {down}"
        );
        // Kept where asked, to be looked at and measured by hand.
        if let Some(shots) = std::env::var_os("DAUDIO_PAGE_SHOTS") {
            fs::create_dir_all(&shots).unwrap();
            fs::write(PathBuf::from(&shots).join(name), &pdf).unwrap();
        }
    }
    // Nothing of them was written into the project.
    let mut kept: Vec<String> = fs::read_dir(home.project("overdrive"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".pdf") || name.ends_with(".svg"))
        .collect();
    kept.sort();
    assert_eq!(kept, Vec::<String>::new());

    // The box and what is on it are in the bill, and nothing is kept for
    // that.
    let bill = home.on(&["bom", "show", "--no-run"]).unwrap();
    for line in [
        "1 x enclosure: 125B die-cast enclosure (AL-DIECAST): Hammond Manufacturing 1590N1, with \
         its lid and 4 screws",
        "4 x lid-screw: 6-32 x 1/2 in cover screw for the lid, thread 6-32 UNC",
        "    note: they come with the box",
        "3 x knob: knob for a 6 mm shaft",
        "2 x jack-socket: 6.35 mm jack socket for a panel: checked as Lumberg KLB 3",
        "1 x footswitch: footswitch: checked as Taiwan Alpha SF17020F-0302-21R-L",
        "4 x foot: foot that sticks on: checked as Hammond 1421T2",
    ] {
        assert!(
            bill.lines().any(|said| said == line),
            "no `{line}` in:\n{bill}"
        );
    }
    assert!(!home.project("overdrive").join("bom.json").exists());

    // Something wrong is said, and is a failure to a script that asks.
    home.on(&["enclosure", "place", "RV3", "top", "6,33"])
        .unwrap();
    let output = home
        .command()
        .args(["enclosure", "show", "--project", "overdrive"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stdout).contains(
        "RV3 is too near the edge of the top: it is 17 mm wide behind the panel, and the wall \
         is 2.645 mm"
    ));
    // What is known of the box, and where from: the maker's drawing.
    let known = home.run(&["enclosure", "boxes", "125b"]).unwrap();
    assert!(
        known.starts_with("1590N1, Hammond Manufacturing (the size called 125B;")
            && known.contains("  outside, with its lid: 121.2 by 65.5 by 39.8 mm\n")
            && known.contains("  inside at the floor: 115.91 by 60.21 mm\n")
            && known
                .contains("  corner bosses: stand in 6.8 by 6.5 mm from the opening's corners\n")
            && known.contains("  not known: the draft angle of the walls")
            && known.ends_with(
                "  read from: https://www.hammfg.com/files/parts/pdf/1590N1.pdf on 2026-12-26"
            ),
        "{known}"
    );
    let all = home.run(&["enclosure", "boxes"]).unwrap();
    assert_eq!(
        all.matches("  read from: https://www.hammfg.com/").count(),
        6
    );
    assert_eq!(
        home.run(&["enclosure", "boxes", "1590Z"]).unwrap_err(),
        "daudio: there is no record of a box called `1590Z`; there are: 1590A, 1590B, 1590N1, \
         1590BB, 1590XX, 1590DD"
    );
    assert_eq!(
        home.tools(&[("enclosure_boxes", json!({ "name": "1590B" }))])[0]
            .as_deref()
            .map(|text| text.lines().next().unwrap_or_default().to_owned()),
        Ok("1590B, Hammond Manufacturing".to_owned())
    );
    // An enclosure whose board was put for other figures of the box is
    // brought to these in one step, and a second changes nothing.
    home.on(&["enclosure", "board", "2.75,22"]).unwrap();
    assert_eq!(
        home.on(&["enclosure", "refit"]).unwrap(),
        // RV3 too, which this test moved a little way above.
        "overdrive: put RV3, the board where place all puts them now"
    );
    assert_eq!(
        home.on(&["enclosure", "refit"]).unwrap(),
        "overdrive: everything is where place all puts it already"
    );
    // What cannot be is refused, and nothing is changed by it.
    let before = fs::read_to_string(&file).unwrap();
    assert_eq!(
        home.on(&["enclosure", "box", "1590Z"]).unwrap_err(),
        "daudio: there is no box called `1590Z`; there are: 1590A, 1590B, 125B, 1590BB, 1590XX, 1590DD"
    );
    assert_eq!(
        home.on(&["enclosure", "place", "RV1", "top", "here"])
            .unwrap_err(),
        "daudio: `here` is not a place across and down: 30,20, in millimetres"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
}

#[test]
fn the_tube_amplifier_gets_a_folded_chassis_through_the_tools() {
    let home = Home::with("tube-amp");
    let out = home.dir.path().join("made");
    let said = home.tools(&[
        (
            "enclosure_edit",
            json!({ "project": "tube-amp", "ops": [
                { "op": "shape", "kind": "folded", "size": [430000, 200000, 60000],
                  "thickness": 1500 },
                { "op": "material", "id": "STEEL-SHEET", "finish": "powder" },
                { "op": "place_all" },
                { "op": "place", "what": "T1", "kind": "transformer", "panel": "top",
                  "at": [370000, 140000], "size": [63500, 68280], "drill": 5160 },
            ] }),
        ),
        ("enclosure_show", json!({ "project": "tube-amp" })),
        // Plywood, for this answer only.
        (
            "enclosure_show",
            json!({ "project": "tube-amp",
                    "try": [{ "op": "material", "id": "PLYWOOD-BIRCH" }] }),
        ),
        // All or none: the second change cannot be, so the first is not
        // made either.
        (
            "enclosure_edit",
            json!({ "project": "tube-amp", "ops": [
                { "op": "remove", "what": "fuse" },
                { "op": "place", "what": "vent", "kind": "vent", "panel": "bottom",
                  "at": [0, 0], "size": [10000, 10000] },
            ] }),
        ),
        (
            "enclosure_export",
            json!({ "project": "tube-amp", "directory": out }),
        ),
    ]);
    assert_eq!(
        both(&said[0]),
        Ok(
            "tube-amp: the box is a tray folded from 1.5 mm sheet, 430 by 200 by 60 mm; the box \
             is of STEEL-SHEET, powder; placed in, RV1, RV2, RV3, RV4, RV5, RV6, lamp, mains, \
             fuse, earth, spk, V1, V2, V3, V4, V5; T1 is on the top, 370 mm from its left and \
             140 mm from its top\n"
        )
    );
    let steel = said[1].as_ref().unwrap();
    for line in [
        "a tray folded from 1.5 mm sheet, 430 by 200 by 60 mm",
        "screening: the box conducts, and screens what is in it",
        "fed from the mains",
        "  mains (mains): a cut-out of 28 mm by 20 mm, 53.7 mm from the left, 30 mm from the top",
        "nothing is left to do, and nothing is wrong",
    ] {
        assert!(
            steel.lines().any(|said| said == line),
            "no `{line}` in:\n{steel}"
        );
    }
    let plywood = said[2].as_ref().unwrap();
    for piece in [
        "tried, not kept: the box is of PLYWOOD-BIRCH, powder",
        "screening: the box does not conduct, and screens nothing",
        "PLYWOOD-BIRCH does not conduct, so the box screens nothing",
    ] {
        assert!(plywood.contains(piece), "no `{piece}` in:\n{plywood}");
    }
    // Far lighter in plywood than in steel.
    let weight = |text: &str| -> u32 {
        text.lines()
            .find_map(|line| line.strip_prefix("weight: about "))
            .and_then(|rest| rest.split(' ').next())
            .and_then(|grams| grams.parse().ok())
            .unwrap_or_else(|| panic!("no weight in:\n{text}"))
    };
    assert!(
        weight(plywood) * 10 < weight(steel),
        "{} and {}",
        weight(plywood),
        weight(steel)
    );
    assert_eq!(
        both(&said[3]),
        Err(
            "change 2: the box has no panel `bottom`; it has: top, front, back, left, right; \
             nothing was changed"
        )
    );
    // What was tried and what was refused are not kept.
    assert_eq!(
        fs::read_to_string(home.project("tube-amp").join("enclosure.json")).unwrap(),
        fixture("tube-amp-chassis.json")
    );

    let wrote = said[4].as_ref().unwrap();
    // Three templates, the flat pattern twice, the chassis as a solid
    // twice, it has no lid, and what is on it as solids.
    assert!(wrote.starts_with("tube-amp: wrote 8 files\n"), "{wrote}");
    // The flat pattern is the one kept with the fixtures.
    for ending in ["svg", "dxf"] {
        assert_eq!(
            fs::read_to_string(out.join(format!("tube-amp-flat.{ending}"))).unwrap(),
            fixture(&format!("drawn/tube-amp-chassis-flat.{ending}"))
        );
    }
    // A panel wider than a page gets a page as wide as it needs, still
    // in millimetres: 430 mm and a margin of 15 each side.
    let [across, down] = page_of(&fs::read(out.join("tube-amp-panel-front.pdf")).unwrap());
    assert!(
        (across - 460.0).abs() < 0.05 && (down - 297.0).abs() < 0.05,
        "{across} by {down}"
    );
}

/// `daudio enclosure render` and `enclosure_picture`: the box as the
/// pane draws it, flat and turned, with no window.
#[test]
fn an_enclosure_is_drawn_to_a_file_and_for_an_agent() {
    let home = Home::with("overdrive");
    // No box yet: said, and how to get one.
    assert_eq!(
        home.on(&["enclosure", "render"]).unwrap_err(),
        "daudio: `overdrive` has no box of a known size yet: `daudio enclosure box 125B` gives \
         it one"
    );
    home.on(&["enclosure", "box", "125B"]).unwrap();
    home.on(&["enclosure", "place-all"]).unwrap();
    // With no file, the SVG is printed: every panel, and the controls.
    let flat = home.on(&["enclosure", "render", "--no-title"]).unwrap();
    assert!(flat.starts_with("<svg "), "{}", &flat[..80.min(flat.len())]);
    for key in [
        "panel:top",
        "panel:bottom",
        "panel:back",
        "part:RV1",
        "port:in",
    ] {
        assert!(flat.contains(&format!("data-key=\"{key}\"")), "no {key}");
    }
    assert!(!flat.contains("var(--"));
    // As a box seen from behind: the back and no front.
    let svg = home.dir.path().join("box.svg");
    let png = home.dir.path().join("box.png");
    let said = home
        .on(&[
            "enclosure",
            "render",
            "--solid",
            "--turn",
            "180",
            "--dark",
            "--svg",
            svg.to_str().unwrap(),
            "--png",
            png.to_str().unwrap(),
        ])
        .unwrap();
    assert_eq!(
        said,
        format!(
            "overdrive: wrote {}\noverdrive: wrote {}",
            svg.display(),
            png.display()
        )
    );
    let solid = fs::read_to_string(&svg).unwrap();
    assert!(
        solid.contains("data-key=\"panel:back\"") && !solid.contains("data-key=\"panel:front\"")
    );
    assert!(
        solid.contains(">the box, turned 180 degrees<"),
        "its title block says how it is seen"
    );
    assert!(fs::read(&png).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    // A box has no nets to lay over it.
    assert_eq!(
        home.on(&["enclosure", "render", "--overlay", "voltages"])
            .unwrap_err(),
        "daudio: the enclosure has no `voltages` to lay over it: it has heat"
    );
    assert_eq!(
        home.on(&["circuit", "render", "--overlay", "currents"])
            .unwrap_err(),
        "daudio: there is no overlay `currents`; the overlays are voltages, heat, classes"
    );
    // The classes need no run, on the schematic or on the board.
    let classes = home
        .on(&["circuit", "render", "--no-title", "--overlay", "classes"])
        .unwrap();
    assert!(classes.contains(".scene .net.signal{opacity:0.35}"));
    // Nothing was written into the project.
    assert!(!home.project("overdrive").join("box.svg").exists());
}

/// The bench overdrive from a bare box to a finished look, by commands
/// and the tools alone: the box, what comes through it, the finish of
/// the box and of its knobs and lamp, and the artwork. The shaded
/// picture is read back and looked at: it has the box's colour, the
/// knobs' and the lamp's where the bare box's picture had none, and
/// nothing is wrong with the box at the end.
#[test]
fn the_harness_takes_the_overdrive_from_a_bare_box_to_a_finished_look() {
    use resvg::tiny_skia::Pixmap;
    let home = Home::with("overdrive");
    // What a picture from above has of a colour: how many of its points
    // are like it.
    let seen = |name: &str| -> [usize; 3] {
        let file = home.dir.path().join(name);
        home.on(&[
            "enclosure",
            "render",
            "--shaded",
            "--orbit",
            "top",
            "--pixels",
            "360x480",
            "--png",
            file.to_str().unwrap(),
        ])
        .unwrap();
        let picture = Pixmap::decode_png(&fs::read(&file).unwrap()).unwrap();
        assert_eq!((picture.width(), picture.height()), (360, 480));
        let count = |like: fn(u8, u8, u8) -> bool| {
            picture
                .pixels()
                .iter()
                .filter(|point| like(point.red(), point.green(), point.blue()))
                .count()
        };
        [
            // The box's oxblood, lit.
            count(|r, g, b| r > 80 && g < 70 && b < 70),
            // The knobs' cream.
            count(|r, g, b| r > 150 && g > b.saturating_add(10) && r > g && b > 100),
            // The lamp's green.
            count(|r, g, b| g > 120 && r < 110 && b < 130),
        ]
    };

    // A bare box: a 125B of die-cast aluminium, with everything of the
    // circuit through it.
    home.on(&["enclosure", "box", "125B"]).unwrap();
    home.on(&["enclosure", "material", "AL-DIECAST", "--finish", "bare"])
        .unwrap();
    home.on(&["enclosure", "place-all"]).unwrap();
    let bare = seen("bare.png");
    assert_eq!(bare[2], 0, "{bare:?}");
    assert!(
        bare[0] < 200 && bare[1] < 30,
        "only the lamp's lens is red, and where it shines nearly cream: {bare:?}"
    );

    // Its look, by commands.
    assert_eq!(
        home.on(&["enclosure", "material", "--finish", "painted"])
            .unwrap(),
        "overdrive: the box is of AL-DIECAST, painted"
    );
    assert_eq!(
        home.on(&[
            "enclosure",
            "finish",
            "--colour",
            "#7A1F1F",
            "--gloss",
            "gloss"
        ])
        .unwrap(),
        "overdrive: the box is #7a1f1f, gloss"
    );
    assert_eq!(
        home.on(&[
            "enclosure",
            "finish",
            "RV1",
            "--colour",
            "#f2e8c9",
            "--gloss",
            "satin"
        ])
        .unwrap(),
        "overdrive: RV1 is #f2e8c9, satin"
    );
    assert_eq!(
        home.on(&["enclosure", "finish", "lamp", "--colour", "#30c040"])
            .unwrap(),
        "overdrive: lamp is #30c040"
    );
    // And by the tools, as a harness gives them: the other knobs, the
    // footswitch, and the artwork.
    let said = home.tools(&[
        (
            "enclosure_edit",
            json!({ "project": "overdrive", "ops": [
                { "op": "finish", "what": "RV2", "colour": "#f2e8c9", "gloss": "satin" },
                { "op": "finish", "what": "RV3", "colour": "#f2e8c9", "gloss": "satin" },
                { "op": "finish", "what": "footswitch", "made_of": "metal", "gloss": "gloss" },
                { "op": "art_first", "title": "OVERDRIVE" },
                { "op": "art_colours", "ink": "#f2e8c9" },
            ] }),
        ),
        ("enclosure_show", json!({ "project": "overdrive" })),
    ]);
    let edited = said[0].as_ref().unwrap();
    assert!(
        edited.contains("RV2 is #f2e8c9, satin") && edited.contains("footswitch is metal, gloss"),
        "{edited}"
    );
    let shown = said[1].as_ref().unwrap();
    assert!(shown.contains("look: #7a1f1f, gloss"), "{shown}");
    assert!(shown.contains("; #f2e8c9, satin"), "{shown}");

    // The picture has it all.
    let dressed = seen("dressed.png");
    assert!(dressed[0] > 20_000, "the box is oxblood: {dressed:?}");
    assert!(dressed[1] > 1_500, "three cream knobs: {dressed:?}");
    assert!(dressed[2] > 30, "a green lamp: {dressed:?}");

    // Nothing the look changed is wrong with the real box: what was
    // left and wrong before is what is left and wrong now.
    let shown = home.on(&["enclosure", "show", "--json"]).unwrap();
    let shown: Value = serde_json::from_str(&shown).unwrap();
    assert_eq!(shown["check"]["faults"], json!([]), "{shown:#}");

    // What cannot be is refused, in words.
    assert!(
        home.on(&["enclosure", "finish", "RV1", "--gloss", "shiny"])
            .unwrap_err()
            .contains("`shiny` is not a gloss; there are: matte, satin, gloss")
    );
    assert!(
        home.on(&["enclosure", "finish", "--made-of", "metal"])
            .unwrap_err()
            .contains("is its `material`")
    );
}

#[test]
fn the_overdrive_gets_three_knobs_by_commands_in_its_picture_its_files_and_its_bill() {
    use resvg::tiny_skia::Pixmap;
    let home = Home::with("overdrive");
    home.on(&["enclosure", "box", "125B"]).unwrap();
    home.on(&["enclosure", "material", "AL-DIECAST", "--finish", "powder"])
        .unwrap();
    home.on(&["enclosure", "place-all"]).unwrap();

    // What there is to choose among, without a project or a backend.
    let listed = home.on(&["enclosure", "hardware"]).unwrap();
    for name in ["davies-1900", "davies-1400", "chicken-head", "round-6.35"] {
        assert!(listed.contains(&format!("  {name}: ")), "{listed}");
    }
    assert!(
        listed.contains("from Davies Molding, catalog 56"),
        "{listed}"
    );

    // Three knobs, each its own colour: by the command, and by the tool.
    assert_eq!(
        home.on(&[
            "enclosure",
            "knob",
            "RV1",
            "davies-1900",
            "--colour",
            "#E030E0"
        ])
        .unwrap(),
        "overdrive: RV1 has the `davies-1900` knob on its round-6 shaft: its hole of 6.35 mm is \
         0.35 mm wider than the round-6 shaft: the set screw takes that up, and the knob sits \
         that much off its middle; RV1 is #e030e0"
    );
    assert_eq!(
        home.on(&[
            "enclosure",
            "knob",
            "RV2",
            "davies-1400",
            "--shaft",
            "round-6.35",
            "--colour",
            "#e0e030"
        ])
        .unwrap(),
        "overdrive: RV2 has the `davies-1400` knob on its round-6.35 shaft; RV2 is #e0e030"
    );
    let said = home.tools(&[
        ("enclosure_hardware", json!({})),
        (
            "enclosure_edit",
            json!({ "project": "overdrive", "ops": [
                { "op": "knob", "what": "RV3", "knob": "chicken-head" },
                { "op": "finish", "what": "RV3", "colour": "#30e0e0" },
            ] }),
        ),
        ("enclosure_show", json!({ "project": "overdrive" })),
    ]);
    assert_eq!(said[0].as_ref().unwrap().trim_end(), listed);
    assert!(
        said[1]
            .as_ref()
            .unwrap()
            .contains("RV3 has the `chicken-head` knob on its round-6 shaft"),
        "{said:?}"
    );
    let shown = said[2].as_ref().unwrap();
    assert!(
        shown.contains("the `davies-1400` knob; a round-6.35 shaft; #e0e030"),
        "{shown}"
    );
    // One that does not go on its shaft is refused, and nothing changes.
    assert_eq!(
        home.on(&["enclosure", "knob", "RV2", "chicken-head"])
            .unwrap_err(),
        "daudio: RV2: `chicken-head` has a hole of 6 mm and the round-6.35 shaft is 6.35 mm \
         across: it does not go on"
    );

    // The picture from above: three knobs of three colours and three
    // shapes, each as long for its width as its kind is.
    let file = home.dir.path().join("knobs.png");
    home.on(&[
        "enclosure",
        "render",
        "--shaded",
        "--orbit",
        "top",
        "--pixels",
        "360x480",
        "--png",
        file.to_str().unwrap(),
    ])
    .unwrap();
    // Kept for whoever wants to look at it.
    if let Some(kept) = std::env::var_os("DAUDIO_PAGE_SHOTS") {
        let _ = fs::copy(&file, PathBuf::from(kept).join("knobs.png"));
    }
    let picture = Pixmap::decode_png(&fs::read(&file).unwrap()).unwrap();
    let shape = |like: fn(u8, u8, u8) -> bool| -> (usize, f64) {
        let (mut across, mut along, mut count) = ([usize::MAX, 0], [usize::MAX, 0], 0);
        for (index, point) in picture.pixels().iter().enumerate() {
            if like(point.red(), point.green(), point.blue()) {
                let (x, y) = (index % 360, index / 360);
                across = [across[0].min(x), across[1].max(x)];
                along = [along[0].min(y), along[1].max(y)];
                count += 1;
            }
        }
        assert!(count > 150, "{count}");
        (
            count,
            (along[1] - along[0] + 1) as f64 / (across[1] - across[0] + 1) as f64,
        )
    };
    // Magenta, yellow and cyan: nothing else on the box is like them.
    let (_, round) = shape(|r, g, b| r > 110 && b > 110 && g < r / 2);
    let (_, nosed) = shape(|r, g, b| r > 110 && g > 110 && b < r / 2 && r.abs_diff(g) < 40);
    let (_, bar) = shape(|r, g, b| g > 110 && b > 110 && r < g / 2);
    // The 1900 is round; the 1400 is 27/32 in long on a body of twice
    // 11/32 in; the chicken head is 23 mm long and half as wide.
    assert!((round - 1.0).abs() < 0.12, "{round}");
    assert!((nosed - 27.0 / 22.0).abs() < 0.15, "{nosed}");
    assert!(bar > 1.5, "{bar}");

    // The files a workshop is given have them as solids, and the bill
    // has each chosen knob as a line to buy.
    let out = home.dir.path().join("out");
    let said = home
        .on(&["enclosure", "export", out.to_str().unwrap()])
        .unwrap();
    assert!(said.contains("overdrive-hardware.stl"), "{said}");
    let stl = fs::read_to_string(out.join("overdrive-hardware.stl")).unwrap();
    assert!(
        stl.starts_with("solid overdrive hardware\n"),
        "{}",
        &stl[..60]
    );
    let step = fs::read_to_string(out.join("overdrive.step")).unwrap();
    for name in [
        "'body'",
        "'RV1 knob 5'",
        "'RV2 knob 5'",
        "'RV3 knob 5'",
        "'footswitch metal 5'",
    ] {
        assert!(step.contains(name), "{name}");
    }
    let bill = home.on(&["bom", "show", "--no-run"]).unwrap();
    for line in [
        "Davies Molding 1900 knob, 12.7 mm across and 15.875 mm tall, for a shaft of 6.35 mm",
        "Davies Molding 1400 knob, 21.431 mm across and 10.319 mm tall, for a shaft of 6.35 mm",
        "chicken-head knob, 23 mm across and 14 mm tall, for a 6 mm shaft",
    ] {
        assert!(bill.contains(line), "{line}\n{bill}");
    }
    assert!(!bill.contains("knob for a 6 mm shaft"), "{bill}");
}

/// "A dark teal box with a cream wave pattern and art-deco lettering":
/// by commands alone the overdrive gets artwork that passes the check,
/// shows on the solid and is written for a printer; and by the tools, a
/// second design kept beside it and compared.
#[test]
fn the_overdrive_gets_artwork_from_a_description_by_commands_alone() {
    use resvg::tiny_skia::Pixmap;
    let home = Home::with("overdrive");
    home.on(&["enclosure", "box", "125B"]).unwrap();
    home.on(&["enclosure", "material", "AL-DIECAST", "--finish", "powder"])
        .unwrap();
    home.on(&["enclosure", "place-all"]).unwrap();

    // The description, as commands.
    assert_eq!(
        home.on(&["enclosure", "art", "palette"]).unwrap(),
        "overdrive: no colour has a name yet; `daudio enclosure art palette teal #0f4c4c` gives \
         one"
    );
    assert_eq!(
        home.on(&["enclosure", "art", "palette", "teal", "#0F4C4C"])
            .unwrap(),
        "overdrive: `teal` is #0f4c4c"
    );
    home.on(&["enclosure", "art", "palette", "cream", "#f2e8c9"])
        .unwrap();
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "colours",
            "--box",
            "teal",
            "--ink",
            "cream"
        ])
        .unwrap(),
        "overdrive: the box is #0f4c4c, the ink is #f2e8c9"
    );
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "first",
            "--title",
            "OVERDRIVE",
            "--font",
            "deco"
        ])
        .unwrap(),
        "overdrive: a first design: scale-RV1, name-RV1, scale-RV2, name-RV2, scale-RV3, \
         name-RV3, title; each scale is marked 0 and 10 at its ends, ours: the circuit gives a \
         control a name and no range; `art` with the scale's `from` and `to` says others"
    );
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "pattern",
            "waves",
            "top",
            "waves",
            "--pitch",
            "5",
            "--weight",
            "0.5",
            "--seed",
            "3",
            "--clear",
            "1.5",
            "--colour",
            "cream",
        ])
        .unwrap(),
        "overdrive: the pattern `waves` is on the top, under the rest"
    );
    // A colour that is no colour and no name, a pattern there is none
    // of, a word the lettering cannot write: refused, nothing changed.
    assert_eq!(
        home.on(&["enclosure", "art", "colours", "--ink", "ivory"])
            .unwrap_err(),
        "daudio: `ivory` is no colour: write `#rrggbb`, or a name of the palette: cream, teal"
    );
    assert_eq!(
        home.on(&["enclosure", "art", "pattern", "p", "top", "paisley"])
            .unwrap_err(),
        "daudio: `paisley` is no pattern; there are: stripes, waves, chevrons, diamonds, dots, \
         noise"
    );
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "text",
            "w",
            "top",
            "33,70",
            "50 %",
            "--font",
            "deco"
        ])
        .unwrap_err(),
        "daudio: the `deco` lettering has no `%`: `w` cannot be written in it"
    );

    // What there is, from the back.
    let art = home.on(&["enclosure", "art"]).unwrap();
    for line in [
        "overdrive: the box is #0f4c4c, the ink #f2e8c9",
        "the palette: cream #f2e8c9, teal #0f4c4c",
        "its marks, from the back:\n  waves (pattern on the top, #f2e8c9): waves, 5 mm apart \
         and 0.5 mm wide, seed 3, 1.5 mm clear of the rest",
        "  title (text on the top): `OVERDRIVE`, deco letters 7 mm, at ",
    ] {
        assert!(art.contains(line), "{line}\n{art}");
    }
    // It passes the check.
    let shown = home.on(&["enclosure"]).unwrap();
    assert!(
        shown.ends_with("nothing is left to do, and nothing is wrong"),
        "{shown}"
    );
    assert!(shown.contains("artwork: 8 marks on the top"), "{shown}");

    // It shows on the solid: from above the box is teal with cream on
    // it, and no cream where a knob, the lamp or the footswitch is.
    let file = home.dir.path().join("top.png");
    home.on(&[
        "enclosure",
        "render",
        "--shaded",
        "--orbit",
        "top",
        "--pixels",
        "360x480",
        "--png",
        file.to_str().unwrap(),
    ])
    .unwrap();
    if let Some(kept) = std::env::var_os("DAUDIO_PAGE_SHOTS") {
        let _ = fs::copy(&file, PathBuf::from(kept).join("teal-waves.png"));
    }
    let picture = Pixmap::decode_png(&fs::read(&file).unwrap()).unwrap();
    let (mut teal, mut cream) = (0, 0);
    for point in picture.pixels() {
        let (r, g, b) = (point.red(), point.green(), point.blue());
        if r < 40 && (50..110).contains(&g) && (50..110).contains(&b) && g.abs_diff(b) < 25 {
            teal += 1;
        }
        if r > 200 && g > 190 && (150..235).contains(&b) && r > b {
            cream += 1;
        }
    }
    assert!(teal > 20_000, "{teal} of the box's colour");
    assert!(cream > 1_500 && cream < teal / 3, "{cream} of the ink");

    // What each way of making it holds.
    let suits = home.on(&["enclosure", "art", "suits"]).unwrap();
    assert!(
        suits.contains("uv (taken to hold a line of 0.15 mm and letters of 1.2 mm): all of it"),
        "{suits}"
    );
    assert!(
        suits.contains(
            "  the text `name-RV1` is drawn 0.225 mm wide: under the 0.25 mm etch is taken to \
             hold"
        ),
        "{suits}"
    );

    // The print files: each way's layers, and the same as a PDF at the
    // panel's own size.
    for (way, layers) in [
        ("uv", vec!["white", "colour", "drill"]),
        ("waterslide", vec!["colour", "cut", "drill"]),
        ("etch", vec!["etch", "drill"]),
        ("screen", vec!["screen-1-f2e8c9", "drill"]),
    ] {
        let out = home.dir.path().join(way);
        let said = home
            .on(&["enclosure", "export", out.to_str().unwrap(), "--art", way])
            .unwrap();
        let svg = fs::read_to_string(out.join(format!("overdrive-art-top-{way}.svg"))).unwrap();
        for layer in &layers {
            assert!(
                svg.contains(&format!("<g id=\"{layer}\"")),
                "{way}: {layer}"
            );
        }
        // The waves, kept clear, and the lettering as strokes.
        assert!(svg.contains("<mask id=\"clear-waves-"), "{way}");
        assert!(svg.contains("stroke-linecap=\"round\" stroke-linejoin=\"round\""));
        let pdf = fs::read(out.join(format!("overdrive-art-top-{way}.pdf"))).unwrap();
        let page = page_of(&pdf);
        // The page is the panel, whichever way it is made.
        assert!((page[0] - 65.5).abs() < 0.1, "{way}: {page:?}");
        assert!((page[1] - 121.2).abs() < 0.1, "{way}: {page:?}");
        assert!(fs::read(out.join("overdrive-art-top-proof.pdf")).is_ok());
        if way == "etch" {
            assert!(
                said.contains("; to know for etch: the text `name-RV1` is drawn"),
                "{said}"
            );
        }
    }

    // By the tools: keep it, try it in another colour with a gradient
    // under it, compare the two, and take the first again.
    let said = home.tools(&[
        (
            "enclosure_edit",
            json!({ "project": "overdrive", "ops": [
                { "op": "art_keep", "name": "teal-waves" },
                { "op": "art_palette", "name": "cream", "colour": "#e8d8a0" },
                { "op": "art", "id": "fade", "panel": "top", "colour": "teal", "mark":
                  { "kind": "gradient", "to": "#062a2a" } },
                { "op": "art_order", "id": "title", "to": "front" },
            ] }),
        ),
        (
            "enclosure_art",
            json!({ "project": "overdrive", "compare": ["teal-waves"] }),
        ),
        (
            "enclosure_art",
            json!({ "project": "overdrive", "suits": true }),
        ),
        ("enclosure_show", json!({ "project": "overdrive" })),
        (
            "enclosure_edit",
            json!({ "project": "overdrive", "ops": [
                { "op": "art_keep", "name": "sand" },
                { "op": "art_take", "name": "teal-waves" },
            ] }),
        ),
        ("enclosure_art", json!({ "project": "overdrive" })),
    ]);
    let edited = said[0].as_ref().unwrap();
    for line in [
        "the artwork is kept as `teal-waves`",
        "`cream` is #e8d8a0, where it was #f2e8c9: 2 of the artwork's colours changed with it",
        "the gradient `fade` is on the top, under the rest",
        "from the back: fade, waves, scale-RV1, name-RV1, scale-RV2, name-RV2, scale-RV3, \
         name-RV3, title",
    ] {
        assert!(edited.contains(line), "{line}\n{edited}");
    }
    let compared = said[1].as_ref().unwrap();
    for line in [
        "`teal-waves` and the box's: 4 differences",
        "  the ink: #f2e8c9 in `teal-waves`, #e8d8a0 in the box's",
        "  only in the box's: the gradient `fade` on the top",
        "`teal-waves`: 8 marks, the box #0f4c4c, nothing wrong",
        "the box's: 9 marks, the box #0f4c4c, nothing wrong",
    ] {
        assert!(compared.contains(line), "{line}\n{compared}");
    }
    assert!(
        said[2]
            .as_ref()
            .unwrap()
            .contains("  the gradient `fade` cannot be made by etch, and is left out of its file"),
        "{:?}",
        said[2]
    );
    assert!(
        said[3]
            .as_ref()
            .unwrap()
            .contains("artwork kept: teal-waves"),
        "{:?}",
        said[3]
    );
    assert!(
        said[4]
            .as_ref()
            .unwrap()
            .contains("the box has the artwork kept as `teal-waves`"),
        "{:?}",
        said[4]
    );
    let back = said[5].as_ref().unwrap();
    assert!(
        back.contains("the palette: cream #f2e8c9, teal #0f4c4c"),
        "{back}"
    );
    assert!(back.contains("kept beside it: sand, teal-waves"), "{back}");
    assert!(!back.contains("fade"), "{back}");
    // The command says the same of the two.
    assert_eq!(
        home.on(&["enclosure", "art", "compare", "teal-waves"])
            .unwrap(),
        "overdrive: `teal-waves` and the box's: the same\n`teal-waves`: 8 marks, the box \
         #0f4c4c, nothing wrong\nthe box's: 8 marks, the box #0f4c4c, nothing wrong"
    );
    assert_eq!(
        home.on(&["enclosure", "art", "drop", "sand"]).unwrap(),
        "overdrive: the artwork kept as `sand` is forgotten"
    );
    assert_eq!(
        home.on(&["enclosure", "art", "take", "sand"]).unwrap_err(),
        "daudio: no artwork is kept as `sand`; there are: teal-waves"
    );
}

/// From a sentence, a painted box by commands alone: the brief kept, a
/// drawing of ours wrapped over the box, a part of it drawn again after
/// looking, its lettering, the measure of its colours, the check, the
/// shaded solid and the print files. The drawing is
/// `fixtures/enclosures/painted/red-mane.svg`, made for this.
#[test]
fn the_overdrive_is_painted_from_a_description_by_commands_alone() {
    use resvg::tiny_skia::Pixmap;
    let painted =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/enclosures/painted");
    let drawing = painted.join("red-mane.svg");
    let curls = painted.join("red-mane-curls.svg");
    let home = Home::with("overdrive");
    // What `daudio enclosure` says, whether or not it found a fault: it
    // ends in failure when it did.
    let checked = |home: &Home| -> (bool, String) {
        let output = home
            .command()
            .args(["enclosure", "--project", "overdrive"])
            .output()
            .unwrap();
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout)
                .trim_end()
                .to_owned(),
        )
    };
    home.on(&["enclosure", "box", "125B"]).unwrap();
    home.on(&["enclosure", "material", "AL-DIECAST", "--finish", "powder"])
        .unwrap();
    home.on(&["enclosure", "place-all"]).unwrap();

    // What was asked for, kept with the design.
    assert_eq!(
        home.on(&["enclosure", "art", "brief"]).unwrap(),
        "overdrive: no brief is kept: `daudio enclosure art brief --said \"...\" --dominant \
         red` keeps what was asked for"
    );
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "brief",
            "--said",
            "i want this to be psychedelic box inspired by hendrix head with plugs and dominant red",
            "--subject",
            "a head with a great mane, jack plugs in its ears",
            "--mood",
            "psychedelic",
            "--dominant",
            "red",
        ])
        .unwrap(),
        "overdrive: the brief: what was said: i want this to be psychedelic box inspired by \
         hendrix head with plugs and dominant red; the subject: a head with a great mane, jack \
         plugs in its ears; the mood: psychedelic; the dominant colour: red"
    );
    // Before anything is painted there is nothing to hold it to: said.
    let bare = home.on(&["enclosure"]).unwrap();
    assert!(
        bare.contains(
            "the brief asks for red to take most of what is seen, and there is no artwork yet \
             to measure"
        ),
        "{bare}"
    );
    home.on(&[
        "enclosure",
        "art",
        "colours",
        "--box",
        "#c8102e",
        "--ink",
        "#fff1c9",
    ])
    .unwrap();

    // The painting, one sheet over the whole box.
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "wrap",
            "head",
            drawing.to_str().unwrap()
        ])
        .unwrap(),
        "overdrive: one painting of 129 shapes wraps the box, under the rest: head-top, \
         head-front, head-back, head-left, head-right"
    );
    let parts = home.on(&["enclosure", "art", "part", "head-top"]).unwrap();
    assert!(
        parts.starts_with("overdrive: the painting `head-top`, from the back:\n  sky: 15 shapes\n  mane: 33 shapes\n  curls: 13 shapes\n"),
        "{parts}"
    );
    assert!(parts.ends_with("  plugs: 20 shapes"), "{parts}");
    // Looked at: the panel with what is on it drawn over the painting.
    let look = home.dir.path().join("top.png");
    let said = home
        .on(&[
            "enclosure",
            "art",
            "look",
            "top",
            "--png",
            look.to_str().unwrap(),
        ])
        .unwrap();
    assert!(
        said.ends_with("the top as it is looked at, 655 by 1212 pixels"),
        "{said}"
    );
    let seen = Pixmap::decode_png(&fs::read(&look).unwrap()).unwrap();
    assert_eq!((seen.width(), seen.height()), (655, 1212));
    // The face is there: orange on its near side, violet on its far.
    let at = |x: f64, y: f64| {
        let pixel = seen.pixel((x * 10.0) as u32, (y * 10.0) as u32).unwrap();
        (pixel.red(), pixel.green(), pixel.blue())
    };
    assert_eq!(at(24.0, 68.0), (0xff, 0x8a, 0x1c));
    assert_eq!(at(42.0, 68.0), (0x5b, 0x1e, 0x8c));
    // And a knob is drawn over the painting, darker than what is under.
    let (r, g, b) = at(13.4, 34.0);
    assert!(r < 0x6e && g < 0x30 && b < 0x30, "{r} {g} {b}");

    // Two curls sat in the rings round the outer knobs: that part is
    // drawn again without them, on every side at once.
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "part",
            "head",
            "curls",
            "--redraw",
            curls.to_str().unwrap()
        ])
        .unwrap(),
        "overdrive: in the 5 sides of the painting `head`: the part `curls` is drawn again: 11 \
         shapes where there were 13"
    );
    // A part moved and put back is as it was; its colours changed, and
    // changed back.
    let was = fs::read_to_string(home.project("overdrive").join("enclosure.json")).unwrap();
    home.on(&[
        "enclosure",
        "art",
        "part",
        "head",
        "mouth",
        "--move",
        "0,-1",
    ])
    .unwrap();
    assert_ne!(
        fs::read_to_string(home.project("overdrive").join("enclosure.json")).unwrap(),
        was
    );
    home.on(&["enclosure", "art", "part", "head", "mouth", "--move", "0,1"])
        .unwrap();
    assert_eq!(
        fs::read_to_string(home.project("overdrive").join("enclosure.json")).unwrap(),
        was
    );
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "part",
            "head",
            "band",
            "--recolour",
            "#22c7c0=#21c7c0"
        ])
        .unwrap(),
        "overdrive: in the 5 sides of the painting `head`: 1 of the colours of the part `band` \
         are changed"
    );
    home.on(&[
        "enclosure",
        "art",
        "part",
        "head",
        "band",
        "--recolour",
        "#21c7c0=#22c7c0",
    ])
    .unwrap();
    assert_eq!(
        fs::read_to_string(home.project("overdrive").join("enclosure.json")).unwrap(),
        was
    );

    // The lettering, over the painting.
    for (id, at, text, height) in [
        ("level", "13.4,51.5", "LEVEL", "2.6"),
        ("tone", "32.7,51.5", "TONE", "2.6"),
        ("drive", "52.1,51.5", "DRIVE", "2.6"),
        ("title", "32.75,118.6", "RED MANE", "3.4"),
    ] {
        home.on(&[
            "enclosure",
            "art",
            "text",
            id,
            "top",
            at,
            text,
            "--height",
            height,
            "--font",
            "deco",
        ])
        .unwrap();
    }

    // The measure: red takes most, as the brief asks.
    let measure = home.on(&["enclosure", "art", "measure"]).unwrap();
    assert!(
        measure.starts_with("overdrive: of what is seen of the artwork: red 8"),
        "{measure}"
    );
    assert!(measure.contains("\n  the top: red 7"), "{measure}");
    assert!(
        measure.contains("\nred takes most of what is seen, 8")
            && measure.contains(" %, as the brief asks\n"),
        "{measure}"
    );
    // The check passes, and says what the painting goes under.
    let check = home.on(&["enclosure"]).unwrap();
    assert!(
        check.ends_with("nothing is left to do, and nothing is wrong"),
        "{check}"
    );
    assert!(
        check.contains(
            "the painting `head-top` goes under RV1, RV2, RV3, footswitch, lamp: about 10 % of \
             the top is not seen, and nothing of it is where a hole is"
        ),
        "{check}"
    );
    // A word in the painting's own colour where it lies is said not to
    // be read, and the box is then not right.
    home.on(&[
        "enclosure",
        "art",
        "text",
        "lost",
        "top",
        "32.75,8",
        "LOST",
        "--height",
        "3",
        "--colour",
        "#6e0b22",
    ])
    .unwrap();
    let (right, wrong) = checked(&home);
    assert!(!right);
    assert!(
        wrong.contains("the text `lost` cannot be read on the painting:"),
        "{wrong}"
    );
    home.on(&["enclosure", "art", "remove", "lost"]).unwrap();

    // It shows on the solid: from above, most of what is not paper or
    // hardware is red.
    let file = home.dir.path().join("solid.png");
    home.on(&[
        "enclosure",
        "render",
        "--shaded",
        "--orbit",
        "top",
        "--png",
        file.to_str().unwrap(),
    ])
    .unwrap();
    if let Some(kept) = std::env::var_os("DAUDIO_PAGE_SHOTS") {
        let _ = fs::copy(&file, PathBuf::from(kept).join("red-mane.png"));
    }
    let picture = Pixmap::decode_png(&fs::read(&file).unwrap()).unwrap();
    let (mut red, mut orange, mut violet, mut other) = (0, 0, 0, 0);
    for point in picture.pixels() {
        let (r, g, b) = (point.red(), point.green(), point.blue());
        if r > 240 && g > 240 && b > 240 {
            continue;
        }
        if r > 90 && g < 70 && b < 70 {
            red += 1;
        } else if r > 220 && (110..170).contains(&g) && b < 70 {
            orange += 1;
        } else if (60..120).contains(&r) && g < 60 && (110..170).contains(&b) {
            violet += 1;
        } else {
            other += 1;
        }
    }
    // More than half of the box seen from above, knobs and all.
    assert!(
        red > orange + violet + other,
        "{red} {orange} {violet} {other}"
    );
    assert!(orange > 2_000 && violet > 2_000, "{orange} {violet}");

    // And in the print files: every side's, with the painting's own
    // colours; not for a way that makes one ink.
    let out = home.dir.path().join("made");
    home.on(&["enclosure", "export", out.to_str().unwrap()])
        .unwrap();
    for side in ["top", "front", "back", "left", "right"] {
        let svg = fs::read_to_string(out.join(format!("overdrive-art-{side}-uv.svg"))).unwrap();
        assert!(
            svg.contains("fill=\"#c8102e\"") && svg.contains("fill=\"#ec2b1f\""),
            "{side}"
        );
        assert!(fs::read(out.join(format!("overdrive-art-{side}-uv.pdf"))).is_ok());
    }
    let top = fs::read_to_string(out.join("overdrive-art-top-uv.svg")).unwrap();
    assert!(top.contains("fill=\"#ff8a1c\"") && top.contains("fill=\"#5b1e8c\""));
    let page = page_of(&fs::read(out.join("overdrive-art-top-uv.pdf")).unwrap());
    assert!(
        (page[0] - 65.5).abs() < 0.1 && (page[1] - 121.2).abs() < 0.1,
        "{page:?}"
    );
    let suits = home.on(&["enclosure", "art", "suits"]).unwrap();
    assert!(suits.contains("the painting `head-top`"), "{suits}");

    // A picture of pixels is a layer too: kept in the project's art/,
    // and held to the pixels to an inch it comes to.
    let mut pixels = Pixmap::new(200, 100).unwrap();
    pixels.fill(resvg::tiny_skia::Color::from_rgba8(255, 210, 63, 255));
    let photo = home.dir.path().join("sun.png");
    fs::write(&photo, pixels.encode_png().unwrap()).unwrap();
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "image",
            "sun",
            "bottom",
            photo.to_str().unwrap(),
            "--at",
            "32.75,60",
            "--size",
            "20x10"
        ])
        .unwrap(),
        "overdrive: the image `sun` is on the bottom, under the rest"
    );
    let kept: Vec<_> = fs::read_dir(home.project("overdrive").join("art"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].len() == 20 && kept[0].ends_with(".png"), "{kept:?}");
    let art = home.on(&["enclosure", "art"]).unwrap();
    assert!(
        art.contains("sun (image on the bottom): 200 by 100 pixels from sun.png, 20 by 10 mm at 32.75, 60, 254 pixels to an inch"),
        "{art}"
    );
    // Over the whole bottom it is 200 pixels on 121.2 mm: too few.
    home.on(&[
        "enclosure",
        "art",
        "image",
        "sun",
        "bottom",
        photo.to_str().unwrap(),
    ])
    .unwrap();
    let (right, coarse) = checked(&home);
    assert!(!right);
    assert!(
        coarse.contains("`sun`") && coarse.contains("pixels to an inch"),
        "{coarse}"
    );
    // What is no picture is not brought in.
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "image",
            "x",
            "bottom",
            drawing.to_str().unwrap()
        ])
        .unwrap_err(),
        "daudio: the file is not a PNG or a JPEG picture as one begins"
    );
    // And a drawing that is none is refused by its file's name.
    assert_eq!(
        home.on(&[
            "enclosure",
            "art",
            "painting",
            "x",
            "top",
            photo.to_str().unwrap()
        ])
        .unwrap_err()
        .split(": ")
        .nth(1)
        .unwrap(),
        format!("{} cannot be read", photo.display())
    );
}

/// A picture that is meant to run off its panel and under a lamp is
/// said to be one by a command or a tool, and unsaid: the check goes
/// from two faults to two notes and back, the artwork's listing says
/// it, and every file written for a maker has the mark cut at the
/// panel's edge.
#[test]
fn a_picture_that_may_be_cut_is_said_by_a_command_and_by_the_tools() {
    let home = Home::with("overdrive");
    let file = home.project("overdrive").join("enclosure.json");
    for arguments in [
        &["enclosure", "box", "125b"][..],
        &["enclosure", "material", "al-diecast", "--finish", "powder"],
        &["enclosure", "place-all"],
        &["enclosure", "place", "lamp", "top", "54,108"],
        &["enclosure", "art", "first", "--title", "OVERDRIVE"],
    ] {
        home.on(arguments).unwrap();
    }
    let figure = home.dir.path().join("figure.svg");
    fs::write(
        &figure,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\">\
         <path d=\"M0 12L12 0L24 12L12 24Z\"/></svg>\n",
    )
    .unwrap();
    let lay = |more: &[&str]| {
        let mut arguments = vec![
            "enclosure",
            "art",
            "graphic",
            "figure",
            "top",
            "56,111.2",
            "30",
            figure.to_str().unwrap(),
            "--colour",
            "#e8a23d",
        ];
        arguments.extend(more);
        home.on(&arguments).unwrap()
    };
    let of_it = || -> Vec<String> {
        // Whatever the check finds: with a fault the command exits 1.
        let output = home
            .command()
            .args(["enclosure", "--project", "overdrive"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| line.contains("`figure`"))
            .map(|line| line.trim().to_owned())
            .collect()
    };
    let wrong = [
        "the mark `figure` is within 1.5 mm of the edge of the top, or over it",
        "the mark `figure` on the top is under lamp's flange",
    ];
    let known = [
        "the mark `figure` runs over the right and bottom edges of the top and is cut there: \
         about 33 % of the rectangle it takes is off the panel",
        "the mark `figure` on the top goes under lamp's flange: about 13 % of the rectangle it \
         takes on the panel is not seen",
    ];

    // Laid as any mark: wrong twice.
    assert_eq!(lay(&[]), "overdrive: the graphic `figure` is on the top");
    assert_eq!(of_it(), wrong);
    assert!(!fs::read_to_string(&file).unwrap().contains("may_be_cut"));

    // Said by the command, and unsaid.
    assert_eq!(
        home.on(&["enclosure", "art", "cut", "figure"]).unwrap(),
        "overdrive: may be cut by the panel's edge and lie partly under what is on the panel: \
         figure"
    );
    assert_eq!(of_it(), known);
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .contains("\"may_be_cut\": true")
    );
    let listed = home.on(&["enclosure", "art"]).unwrap();
    assert!(
        listed.contains("figure (graphic on the top, #e8a23d, may be cut)"),
        "{listed}"
    );
    assert_eq!(
        home.on(&["enclosure", "art", "cut", "figure", "--not"])
            .unwrap(),
        "overdrive: to be whole, clear of the edge and of what is on the panel: figure"
    );
    assert_eq!(of_it(), wrong);
    // Letters are to be read whole.
    assert_eq!(
        home.on(&["enclosure", "art", "cut", "title"]).unwrap_err(),
        "daudio: the mark `title` is a text, which is not a picture that may be cut: a graphic \
         is, and a rectangle or a circle that is filled"
    );

    // Said with the laying of it, and kept when it is laid again.
    assert_eq!(
        lay(&["--may-be-cut"]),
        "overdrive: the graphic `figure` on the top is changed; may be cut by the panel's edge \
         and lie partly under what is on the panel: figure"
    );
    assert_eq!(of_it(), known);
    lay(&[]);
    assert_eq!(of_it(), known);

    // By the tools: unsaid and said with `enclosure_edit`, and said
    // where a graphic is laid.
    let said = home.tools(&[
        (
            "enclosure_edit",
            json!({ "project": "overdrive", "ops": [
                { "op": "art_cut", "ids": ["figure"], "may": false } ] }),
        ),
        ("enclosure_show", json!({ "project": "overdrive" })),
        (
            "enclosure_art_graphic",
            json!({ "project": "overdrive", "id": "figure", "panel": "top",
                    "at": [56000, 111200], "width": 30000, "file": figure.to_str().unwrap(),
                    "colour": "#e8a23d", "may_be_cut": true }),
        ),
        ("enclosure_show", json!({ "project": "overdrive" })),
    ]);
    let shown = |index: usize| -> &str { said[index].as_deref().unwrap() };
    assert!(
        wrong.iter().all(|line| shown(1).contains(line)),
        "{}",
        shown(1)
    );
    assert!(
        shown(2).contains("may be cut by the panel's edge"),
        "{}",
        shown(2)
    );
    assert!(
        known.iter().all(|line| shown(3).contains(line)),
        "{}",
        shown(3)
    );
    assert!(
        !wrong.iter().any(|line| shown(3).contains(line)),
        "{}",
        shown(3)
    );

    // Every file for a maker has it drawn through a clip the size of
    // the panel, which cuts it at the panel's edge: each time it is in
    // the file, under its ink too where a printer lays white.
    let clip = "<rect width=\"65.5\" height=\"121.2\"/></clipPath><g clip-path=\"url(#cut-figure-";
    for (way, times) in [
        ("uv", 2),
        ("waterslide", 1),
        ("waterslide-mirrored", 1),
        ("etch", 1),
        ("screen", 1),
    ] {
        let out = home.dir.path().join(format!("out-{way}"));
        home.on(&["enclosure", "export", out.to_str().unwrap(), "--art", way])
            .unwrap();
        let art = fs::read_to_string(out.join(format!("overdrive-art-top-{way}.svg"))).unwrap();
        assert_eq!(art.matches(clip).count(), times, "{way}");
    }
}
