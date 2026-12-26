//! The board files in `fixtures/boards/`: each reference circuit's board
//! as it starts, with a footprint for every component; what is left to do
//! as the circuit and the copper change; every broken file with its
//! message; and the schema against the code.

use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::board::{
    Board, BoardOp, FORMAT, Left, OP_NAMES, PAD_SHAPES, SIDES, What, devices,
};
use daudio_core::circuit::{Circuit, CircuitOp};
use daudio_core::parts::{self, Part};
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn circuit(name: &str) -> Circuit {
    let text = fs::read_to_string(fixtures().join("circuits").join(name)).unwrap();
    Circuit::from_json(&text).unwrap()
}

fn catalogue() -> Vec<Part> {
    parts::seed()
}

fn kinds(left: &[Left], what: &str) -> Vec<String> {
    left.iter()
        .filter(|left| left.what == what)
        .map(|left| left.text.clone())
        .collect()
}

fn names(text: &str) -> String {
    text.to_owned()
}

/// A divider: in, R1, mid, R2, ground.
fn divider() -> Circuit {
    Circuit::from_json(
        &json!({
            "format": 1,
            "components": [
                { "ref": "R1", "kind": "resistor", "value": "10k", "pins": { "1": "in", "2": "mid" } },
                { "ref": "R2", "kind": "resistor", "value": "10k", "pins": { "1": "mid", "2": "gnd" } },
            ],
            "nets": [{ "name": "gnd", "class": "ground" }],
            "ports": [
                { "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } },
                { "name": "out", "kind": "output", "net": "mid",
                  "load": { "kind": "resistive", "resistance": "1M" } },
            ],
        })
        .to_string(),
    )
    .unwrap()
}

fn said(text: &str) -> Vec<String> {
    match Board::from_json(text) {
        Err(error) => vec![error.to_string()],
        Ok(board) => board.problems().iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn each_reference_circuit_gets_a_board_with_a_footprint_for_every_component() {
    // (file, devices, ports, of which in a case with another)
    let references = [
        ("booster.json", 8, 3),
        ("overdrive.json", 35, 3),
        ("tube-amp.json", 73, 4),
        ("power-amp.json", 173, 4),
    ];
    let catalogue = catalogue();
    for (name, parts, ports) in references {
        let circuit = circuit(name);
        let (board, changes) = Board::started(&circuit, &catalogue).unwrap();
        assert_eq!(board.problems(), Vec::new(), "{name}");
        assert_eq!(devices(&circuit).len(), parts, "{name}");
        assert_eq!(circuit.ports.len(), ports, "{name}");
        // Every part, a pad for each port, and one for the ground.
        assert_eq!(board.parts.len(), parts + ports + 1, "{name}");
        assert_eq!(changes.len(), board.parts.len(), "{name}");

        // The file is what the writer writes, and reads back the same.
        let file = fixtures().join("boards").join(name);
        let text = board.to_json();
        if std::env::var_os("DAUDIO_UPDATE_BOARDS").is_some() {
            fs::write(&file, &text).unwrap();
        }
        let kept = fs::read_to_string(&file).unwrap_or_default();
        assert_eq!(
            text, kept,
            "{name}: the board that starts is not the fixture; store it again with \
             DAUDIO_UPDATE_BOARDS=1 and read the difference"
        );
        assert_eq!(Board::from_json(&text).unwrap(), board, "{name}");

        // Every component has a footprint whose pads its pins are on:
        // what is left is the outline and a place for each thing.
        let left = board.left(&circuit, &catalogue);
        for what in ["footprint", "pins", "gone", "unrouted", "stray"] {
            assert_eq!(kinds(&left, what), Vec::<String>::new(), "{name}");
        }
        assert_eq!(kinds(&left, "outline").len(), 1, "{name}");
        assert_eq!(kinds(&left, "place").len(), board.parts.len(), "{name}");
        assert_eq!(left.len(), board.parts.len() + 1, "{name}");
        for device in devices(&circuit) {
            let placed = board
                .parts
                .iter()
                .find(|placed| placed.reference.as_deref() == Some(&device.reference))
                .unwrap_or_else(|| panic!("{name}: {} is not on the board", device.reference));
            assert!(
                board.footprint(&placed.footprint).is_some(),
                "{}",
                placed.footprint
            );
        }
        // Started again on what it made, nothing changes.
        let (again, changes) = board
            .changed_by(&[BoardOp::Fill {}], &circuit, &catalogue)
            .unwrap();
        assert_eq!((again, changes), (board, Vec::new()), "{name}");
    }
}

#[test]
fn the_boards_have_the_footprints_their_parts_and_ratings_ask_for() {
    let catalogue = catalogue();
    let footprint = |name: &str, reference: &str| {
        let circuit = circuit(name);
        let (board, _) = Board::started(&circuit, &catalogue).unwrap();
        board
            .parts
            .iter()
            .find(|placed| placed.reference.as_deref() == Some(reference))
            .unwrap_or_else(|| panic!("{reference}"))
            .footprint
            .clone()
    };
    // The overdrive's dual op-amp is one case for U1a and U1b; its
    // transistors and diodes are in their parts' packages.
    assert_eq!(footprint("overdrive.json", "U1"), "DIP-8");
    assert_eq!(footprint("overdrive.json", "Q1"), "TO-92");
    assert_eq!(footprint("overdrive.json", "D1"), "DO-35");
    assert_eq!(footprint("overdrive.json", "RV1"), "POT-16");
    // On 9 V a 47 microfarad capacitor is a small can.
    assert_eq!(footprint("overdrive.json", "C1"), "RADIAL-6.3");
    // The tube amplifier: sockets by the tubes' bases, and what is not
    // on a board as pads for its wires.
    assert_eq!(footprint("tube-amp.json", "V1"), "NOVAL");
    assert_eq!(footprint("tube-amp.json", "V4"), "OCTAL");
    assert_eq!(footprint("tube-amp.json", "T1"), "WIRE-5");
    assert_eq!(footprint("tube-amp.json", "L1"), "WIRE-2");
    // On 470 V the filter capacitors are large cans.
    assert_eq!(footprint("tube-amp.json", "C1"), "RADIAL-16");
    assert_eq!(footprint("power-amp.json", "C1"), "RADIAL-35");

    // The pins of the overdrive's op-amp are on the pads a dual has
    // them on, and both halves' supply pins on the same two.
    let overdrive = circuit("overdrive.json");
    let (mut board, _) = Board::started(&overdrive, &catalogue).unwrap();
    for placed in &mut board.parts {
        placed.at = Some([0, 0]);
    }
    let pads = board.pads(&overdrive, &catalogue);
    let on = |pad: &str| {
        pads.iter()
            .find(|found| found.of == "U1" && found.pad == pad)
            .unwrap()
            .pins
            .join(" ")
    };
    assert_eq!(on("1"), "U1a.out");
    assert_eq!(on("7"), "U1b.out");
    assert_eq!(on("8"), "U1a.v+ U1b.v+");
    assert_eq!(on("4"), "U1a.v- U1b.v-");
    let supply = pads
        .iter()
        .find(|found| found.of == "U1" && found.pad == "8")
        .unwrap();
    assert_eq!(supply.net.as_deref(), Some("vcc"));
    assert_eq!(supply.name(), "U1 pad 8");
}

#[test]
fn changing_the_circuit_changes_what_is_left_to_do() {
    let catalogue = catalogue();
    let mut circuit = circuit("booster.json");
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let before = board.left(&circuit, &catalogue);
    assert_eq!(kinds(&before, "footprint"), Vec::<String>::new());

    // A part is added to the circuit: the board has it to place.
    let (changed, _) = circuit
        .changed_by(&[serde_json::from_value::<CircuitOp>(json!({
            "op": "add", "kind": "resistor", "ref": "R3", "value": "1k",
            "pins": { "1": "out", "2": "gnd" }
        }))
        .unwrap()])
        .unwrap();
    circuit = changed;
    let left = board.left(&circuit, &catalogue);
    assert_eq!(
        kinds(&left, "footprint"),
        ["R3 (resistor, 1k) has no footprint: it is not on the board"]
    );
    assert_eq!(left.len(), before.len() + 1);
    let (filled, changes) = board
        .changed_by(&[BoardOp::Fill {}], &circuit, &catalogue)
        .unwrap();
    assert_eq!(changes, ["R3 (resistor, 1k) has the footprint AXIAL-10.16"]);
    let left = filled.left(&circuit, &catalogue);
    assert_eq!(kinds(&left, "footprint"), Vec::<String>::new());
    assert!(kinds(&left, "place").contains(&"R3 (AXIAL-10.16) has no place yet".to_owned()));

    // One is taken out, and a port with it: they are on the board still,
    // and said to be, until the board is told to let go of them.
    circuit
        .components
        .retain(|component| component.reference != "C3");
    circuit.ports.retain(|port| port.name != "out");
    let left = filled.left(&circuit, &catalogue);
    assert_eq!(
        kinds(&left, "gone"),
        [
            "C3 is on the board, and the circuit no longer has it",
            "port out is on the board, and the circuit no longer has it"
        ]
    );
    let kept = filled
        .changed_by(
            &[BoardOp::Forget {
                what: What::parse("R1"),
            }],
            &circuit,
            &catalogue,
        )
        .unwrap_err();
    assert_eq!(
        kept.to_string(),
        "forget (1): R1 is in the circuit, and a board has every part of its circuit; take it \
         out of the circuit first"
    );
    let (pruned, changes) = filled
        .changed_by(&[BoardOp::Prune {}], &circuit, &catalogue)
        .unwrap();
    assert_eq!(
        changes,
        ["C3 is off the board", "port out is off the board"]
    );
    assert_eq!(
        kinds(&pruned.left(&circuit, &catalogue), "gone"),
        Vec::<String>::new()
    );
    let _ = names("");
}

#[test]
fn copper_joins_what_it_touches_and_what_is_not_joined_is_left() {
    let circuit = divider();
    let (mut board, _) = Board::started(&circuit, &[]).unwrap();
    let mm = daudio_core::board::mm;
    // In a row, 10 mm down: the input's pad, R1, R2, the ground's pad;
    // the output's pad under the middle.
    for (name, x, y) in [
        ("R1", 10.0, 10.0),
        ("R2", 30.0, 10.0),
        ("in", 0.0, 10.0),
        ("gnd", 40.0, 10.0),
        ("out", 20.0, 20.0),
    ] {
        let placed = board
            .parts
            .iter_mut()
            .find(|placed| {
                [&placed.reference, &placed.port, &placed.pad]
                    .into_iter()
                    .flatten()
                    .any(|own| own == name)
            })
            .unwrap();
        placed.at = Some([mm(x), mm(y)]);
    }
    board.outline = vec![
        [mm(-5.0), 0],
        [mm(45.0), 0],
        [mm(45.0), mm(25.0)],
        [mm(-5.0), mm(25.0)],
    ];
    assert_eq!(board.problems(), Vec::new());
    let unrouted = |board: &Board| kinds(&board.left(&circuit, &[]), "unrouted");
    assert_eq!(
        unrouted(&board),
        [
            "net gnd: 1 connection not routed: R2.2 to pad gnd",
            "net in: 1 connection not routed: R1.1 to port in",
            "net mid: 2 connections not routed: R1.2 to R2.1, R1.2 to port out",
        ]
    );
    // The lines to draw: from each pad to the nearest of another piece.
    let wires = board.airwires(&circuit, &[]);
    assert_eq!(wires.len(), 4);
    assert_eq!(
        (wires[1].a, wires[1].b),
        ([mm(4.92), mm(10.0)], [0, mm(10.0)])
    );
    // Nothing else is left: every part has its footprint and its place.
    assert_eq!(board.left(&circuit, &[]).len(), 3);

    let track = |net: &str, layer: &str, points: &[[f64; 2]]| daudio_core::board::Track {
        net: net.to_owned(),
        layer: layer.to_owned(),
        width: 300,
        points: points
            .iter()
            .map(|point| [mm(point[0]), mm(point[1])])
            .collect(),
    };
    // A track from pad to pad joins them; the third pad of the net is
    // still apart.
    board
        .tracks
        .push(track("mid", "front", &[[15.08, 10.0], [24.92, 10.0]]));
    assert_eq!(
        unrouted(&board)[2],
        "net mid: 1 connection not routed: R1.2 to port out"
    );
    // A second track that ends on the first, and goes to the pad.
    board
        .tracks
        .push(track("mid", "front", &[[20.0, 10.0], [20.0, 20.0]]));
    assert_eq!(unrouted(&board).len(), 2);
    // A track that stops short of its pad joins nothing.
    board
        .tracks
        .push(track("in", "front", &[[0.0, 10.0], [2.0, 10.0]]));
    assert_eq!(
        unrouted(&board)[1],
        "net in: 1 connection not routed: R1.1 to port in"
    );
    // On the back from there to the resistor is not joined to the front
    // by nothing; a via at the place joins them.
    board
        .tracks
        .push(track("in", "back", &[[2.0, 10.0], [4.92, 10.0]]));
    assert_eq!(unrouted(&board).len(), 2);
    board.vias.push(daudio_core::board::Via {
        net: "in".to_owned(),
        at: [mm(2.0), mm(10.0)],
        drill: 400,
        size: 800,
    });
    assert_eq!(
        unrouted(&board),
        ["net gnd: 1 connection not routed: R2.2 to pad gnd"]
    );
    // A zone of the ground's copper over both pads joins them.
    board.zones.push(daudio_core::board::Zone {
        net: "gnd".to_owned(),
        layer: "back".to_owned(),
        outline: vec![
            [mm(33.0), mm(5.0)],
            [mm(42.0), mm(5.0)],
            [mm(42.0), mm(15.0)],
            [mm(33.0), mm(15.0)],
        ],
    });
    assert_eq!(board.left(&circuit, &[]), Vec::new());
    assert_eq!(board.airwires(&circuit, &[]), Vec::new());
    board.order();
    assert_eq!(board.problems(), Vec::new());
    assert_eq!(
        Board::from_json(&board.to_json()).unwrap().to_json(),
        board.to_json()
    );

    // Copper of another net does not join, wherever it lies.
    let mut wrong = board.clone();
    let between = wrong
        .tracks
        .iter_mut()
        .find(|track| track.net == "mid" && track.points[0][1] == track.points[1][1])
        .unwrap();
    between.net = "in".to_owned();
    // (The track down to the output's pad now starts on nothing of its net.)
    assert_eq!(
        unrouted(&wrong),
        ["net mid: 2 connections not routed: R1.2 to R2.1, R1.2 to port out"]
    );

    // The circuit's net is renamed: its copper is on a net that is gone,
    // and the pads it joined are apart again.
    let mut renamed = circuit.clone();
    for component in &mut renamed.components {
        for net in component.pins.values_mut() {
            if net.as_deref() == Some("mid") {
                *net = Some("centre".to_owned());
            }
        }
    }
    renamed.ports[1].net = "centre".to_owned();
    let left = board.left(&renamed, &[]);
    assert_eq!(
        kinds(&left, "stray"),
        ["net mid: 2 tracks on a net the circuit no longer has"]
    );
    assert_eq!(
        kinds(&left, "unrouted"),
        ["net centre: 2 connections not routed: R1.2 to R2.1, R1.2 to port out"]
    );
    let (pruned, changes) = board
        .changed_by(&[BoardOp::Prune {}], &renamed, &[])
        .unwrap();
    assert_eq!(
        changes,
        ["2 tracks on nets the circuit no longer has are gone"]
    );
    assert_eq!(pruned.tracks.len(), 2);

    // A part moved off the board is said to be.
    let mut off = board.clone();
    assert_eq!(off.parts[0].reference.as_deref(), Some("R1"));
    off.parts[0].at = Some([mm(100.0), mm(10.0)]);
    assert!(
        kinds(&off.left(&circuit, &[]), "place")
            .contains(&"R1 is at 100, 10 mm, off the board".to_owned())
    );
}

#[test]
fn an_operation_says_what_it_changed_or_why_it_cannot() {
    let circuit = circuit("booster.json");
    let catalogue = catalogue();
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let ops = |value: Value| -> Vec<BoardOp> { serde_json::from_value(value).unwrap() };
    let (made, changes) = board
        .changed_by(
            &ops(json!([
                { "op": "outline", "points": [[0, 0], [60000, 0], [60000, 40000], [0, 40000]] },
                { "op": "footprint", "ref": "R1", "footprint": "axial-12.7" },
                { "op": "footprint", "port": "in", "footprint": "WIRE-2" },
                { "op": "pad", "name": "shield", "net": "gnd" },
                { "op": "layers", "layers": 4 },
            ])),
            &circuit,
            &catalogue,
        )
        .unwrap();
    assert_eq!(
        changes,
        [
            "the board's outline has 4 corners and fits in 60 by 40 mm",
            "R1 has the footprint AXIAL-12.7 (it had AXIAL-10.16)",
            "port in has the footprint WIRE-2 (it had WIRE-1)",
            "pad shield is on net gnd, as WIRE-1",
            "the board has 4 copper layers",
        ]
    );
    assert_eq!(made.problems(), Vec::new());
    assert_eq!(
        kinds(&made.left(&circuit, &catalogue), "outline"),
        Vec::<String>::new()
    );
    // The same again changes nothing.
    let again = ops(json!([
        { "op": "footprint", "ref": "R1", "footprint": "AXIAL-12.7" },
        { "op": "pad", "name": "shield", "net": "gnd" },
        { "op": "layers", "layers": 4 },
    ]));
    assert_eq!(
        made.changed_by(&again, &circuit, &catalogue).unwrap(),
        (made.clone(), vec![])
    );

    // A footprint its pins do not fit is taken, and said in what is left.
    let (odd, _) = made
        .changed_by(
            &ops(json!([{ "op": "footprint", "ref": "Q1", "footprint": "AXIAL-10.16" }])),
            &circuit,
            &catalogue,
        )
        .unwrap();
    let pins = kinds(&odd.left(&circuit, &catalogue), "pins");
    assert_eq!(pins.len(), 1);
    assert!(
        pins[0].starts_with("nothing says which pad of AXIAL-10.16 pin"),
        "{pins:?}"
    );

    // A footprint of the board's own, from a KiCad file.
    let own = daudio_core::board::from_kicad(
        "(footprint \"Jack_6.35\" (descr \"a jack\")\n  (pad \"T\" thru_hole circle (at 0 0) \
         (size 3 3) (drill 1.5) (layers *.Cu))\n  (pad \"S\" thru_hole circle (at 0 6) (size 3 3) \
         (drill 1.5) (layers *.Cu)))",
    )
    .unwrap();
    let (with, changes) = made
        .changed_by(
            &[
                BoardOp::Import {
                    footprint: own.clone(),
                },
                BoardOp::Footprint {
                    what: What::parse("port:out"),
                    footprint: "jack_6.35".to_owned(),
                },
            ],
            &circuit,
            &catalogue,
        )
        .unwrap();
    assert_eq!(
        changes,
        [
            "the board has the footprint Jack_6.35: 2 pads, 3.5 by 9.5 mm; a jack",
            "port out has the footprint Jack_6.35 (it had WIRE-1)",
        ]
    );
    assert_eq!(with.problems(), Vec::new());
    assert_eq!(Board::from_json(&with.to_json()).unwrap(), with);

    for (op, said) in [
        (
            json!({ "op": "footprint", "ref": "R1", "footprint": "AXIAL-11" }),
            "footprint (1): there is no footprint `AXIAL-11`: `daudio board footprints` lists them",
        ),
        (
            json!({ "op": "footprint", "ref": "R9", "footprint": "AXIAL-12.7" }),
            "footprint (1): there is no R9 in the circuit or on the board",
        ),
        (
            json!({ "op": "footprint", "footprint": "AXIAL-12.7" }),
            "footprint (1): say what with exactly one of `ref`, `port` and `pad`",
        ),
        (
            json!({ "op": "outline", "points": [[0, 0], [1, 1]] }),
            "outline (1): a shape has at least three corners",
        ),
        (
            json!({ "op": "layers", "layers": 3 }),
            "layers (1): a board has 2, 4 or 6 copper layers, not 3",
        ),
        (
            json!({ "op": "pad", "name": "x", "net": "nowhere" }),
            "pad (1): the circuit has no net `nowhere`",
        ),
        (
            json!({ "op": "forget", "ref": "R7" }),
            "forget (1): R7 is not on the board",
        ),
        (
            json!({ "op": "unimport", "name": "Jack_6.35" }),
            "unimport (1): Jack_6.35 is the footprint of port out",
        ),
        (
            json!({ "op": "unimport", "name": "DIP-8" }),
            "unimport (1): the board has no footprint of its own called `DIP-8`",
        ),
        (
            json!({ "op": "import", "footprint": { "name": "DIP-8", "pads": [
            { "name": "1", "at": [0, 0], "shape": "round", "size": [1600, 1600], "drill": 800 }],
            "courtyard": [-1000, -1000, 1000, 1000] } }),
            "import (1): DIP-8 comes with the app; give this one a name of its own",
        ),
    ] {
        let refused = with
            .changed_by(&ops(json!([op])), &circuit, &catalogue)
            .unwrap_err();
        assert_eq!(refused.to_string(), said);
    }
    // All or none: a good operation before a refused one changes nothing.
    assert!(
        with.changed_by(
            &ops(json!([{ "op": "layers", "layers": 2 }, { "op": "layers", "layers": 5 }])),
            &circuit,
            &catalogue
        )
        .is_err()
    );
    // A pad for a wire is let go of by name, and a footprint no longer
    // used can go.
    let (without, changes) = with
        .changed_by(
            &ops(json!([
                { "op": "forget", "pad": "shield" },
                { "op": "footprint", "port": "out", "footprint": "WIRE-1" },
                { "op": "unimport", "name": "jack_6.35" },
            ])),
            &circuit,
            &catalogue,
        )
        .unwrap();
    assert_eq!(changes.last().unwrap(), "the footprint Jack_6.35 is gone");
    assert!(without.footprints.is_empty());
    // Every operation there is has its name in the list.
    let named: Vec<&str> = ops(json!([
        { "op": "fill" }, { "op": "footprint", "ref": "R1", "footprint": "x" },
        { "op": "outline", "points": [] }, { "op": "layers", "layers": 2 },
        { "op": "pad", "name": "a", "net": "b" }, { "op": "forget", "pad": "a" },
        { "op": "prune" }, { "op": "import", "footprint": own }, { "op": "unimport", "name": "x" },
    ]))
    .iter()
    .map(BoardOp::name)
    .collect();
    assert_eq!(named, OP_NAMES);
}

#[test]
fn every_broken_file_gives_its_message() {
    let directory = fixtures().join("boards/broken");
    let mut files: Vec<PathBuf> = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    files.sort();
    assert!(files.len() >= 24, "only {} broken files", files.len());
    for file in files {
        let got = said(&fs::read_to_string(&file).unwrap());
        if std::env::var_os("DAUDIO_UPDATE_BOARDS").is_some() {
            fs::write(file.with_extension("txt"), format!("{}\n", got.join("\n"))).unwrap();
        }
        let expected = fs::read_to_string(file.with_extension("txt"))
            .unwrap_or_else(|_| panic!("{} has no .txt beside it", file.display()));
        let expected: Vec<&str> = expected.lines().collect();
        assert!(!expected.is_empty(), "{} expects nothing", file.display());
        assert_eq!(got, expected, "{}", file.display());
    }
}

#[test]
fn the_schema_lists_what_the_code_knows() {
    let path = fixtures().join("../schema/board.schema.json");
    let schema: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(schema["properties"]["format"]["const"], FORMAT);
    let listed = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .unwrap_or_else(|| panic!("not a list: {value}"))
            .iter()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    let defs = &schema["$defs"];
    assert_eq!(listed(&defs["side"]["enum"]), SIDES);
    assert_eq!(
        listed(&defs["pad"]["properties"]["shape"]["enum"]),
        PAD_SHAPES
    );
    assert_eq!(schema["properties"]["layers"]["enum"], json!([2, 4, 6]));

    // A board with one of everything: every key the writer writes is a
    // property of the schema, at each level, and the schema has no other.
    let circuit = divider();
    let (mut board, _) = Board::started(&circuit, &[]).unwrap();
    board.outline = vec![[0, 0], [1000, 0], [1000, 1000]];
    board.parts[0].at = Some([0, 0]);
    board.parts[0].side = "back".to_owned();
    board.parts[0].rot = 90;
    board.parts[0].locked = true;
    board
        .footprints
        .push(daudio_core::board::shipped()[0].clone());
    board.footprints[0].name = "OWN".to_owned();
    board.footprints[0].circles.push([0, 0, 1000]);
    board.footprints[0].holes.push([0, 0, 1000]);
    board.footprints[0].source = "made here".to_owned();
    board.footprints[0].licence = "CC0-1.0".to_owned();
    let text: Value = serde_json::from_value(json!({
        "text": "IN", "at": [0, 0], "side": "back", "size": 1000, "rot": 90
    }))
    .unwrap();
    board.texts.push(serde_json::from_value(text).unwrap());
    board.tracks.push(
        serde_json::from_value(json!({
            "net": "in", "layer": "front", "width": 300, "points": [[0, 0], [1000, 0]]
        }))
        .unwrap(),
    );
    board.vias.push(
        serde_json::from_value(json!({
            "net": "in", "at": [0, 0], "drill": 400, "size": 800
        }))
        .unwrap(),
    );
    board.zones.push(
        serde_json::from_value(json!({
            "net": "gnd", "layer": "back", "outline": [[0, 0], [1000, 0], [1000, 1000]]
        }))
        .unwrap(),
    );
    board
        .holes
        .push(serde_json::from_value(json!({ "at": [0, 0], "drill": 3200 })).unwrap());
    let written: Value = serde_json::from_str(&board.to_json()).unwrap();
    let keys = |value: &Value| -> Vec<String> {
        let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    assert_eq!(keys(&written), keys(&schema["properties"]));
    for (section, def) in [
        ("footprints", "footprint"),
        ("parts", "placed"),
        ("tracks", "track"),
        ("vias", "via"),
        ("zones", "zone"),
        ("holes", "hole"),
        ("texts", "text"),
    ] {
        let mut written_keys: Vec<String> = written[section]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(&keys)
            .collect();
        written_keys.sort();
        written_keys.dedup();
        assert_eq!(written_keys, keys(&defs[def]["properties"]), "{section}");
        assert_eq!(defs[def]["additionalProperties"], false, "{section}");
    }
    assert_eq!(
        keys(&written["footprints"][0]["pads"][0]),
        keys(&defs["pad"]["properties"])
    );
}

/// `schema/board-op.schema.json` describes the operations there are: the
/// same names in the same order, and each one's fields.
#[test]
fn the_schema_of_operations_names_every_operation() {
    let schema = fs::read_to_string(fixtures().join("../schema/board-op.schema.json")).unwrap();
    let schema: Value = serde_json::from_str(&schema).unwrap();
    let described: Vec<&str> = schema["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|op| op["properties"]["op"]["const"].as_str().unwrap())
        .collect();
    assert_eq!(described, OP_NAMES);
    // One of each, with every field it can have: it reads as an
    // operation, and has no field its schema does not list.
    let own = serde_json::to_value(&daudio_core::board::shipped()[0]).unwrap();
    let examples = json!([
        { "op": "fill" },
        { "op": "footprint", "ref": "R1", "footprint": "AXIAL-12.7" },
        { "op": "footprint", "port": "in", "footprint": "WIRE-2" },
        { "op": "footprint", "pad": "gnd", "footprint": "WIRE-2" },
        { "op": "outline", "points": [[0, 0], [1000, 0], [1000, 1000]] },
        { "op": "layers", "layers": 4 },
        { "op": "pad", "name": "gnd2", "net": "gnd", "footprint": "WIRE-1" },
        { "op": "forget", "ref": "R1" },
        { "op": "forget", "port": "in" },
        { "op": "forget", "pad": "gnd" },
        { "op": "prune" },
        { "op": "import", "footprint": own },
        { "op": "unimport", "name": "OWN" },
    ]);
    let mut seen = Vec::new();
    for example in examples.as_array().unwrap() {
        let op: BoardOp = serde_json::from_value(example.clone())
            .unwrap_or_else(|error| panic!("{example}: {error}"));
        let described = schema["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|described| described["properties"]["op"]["const"] == op.name())
            .unwrap();
        for field in example.as_object().unwrap().keys() {
            assert!(
                described["properties"][field].is_object(),
                "{}: the schema has no `{field}`",
                op.name()
            );
        }
        for required in described["required"].as_array().unwrap() {
            assert!(
                example.get(required.as_str().unwrap()).is_some(),
                "{}",
                op.name()
            );
        }
        // Written back, it is what was given.
        assert_eq!(&serde_json::to_value(&op).unwrap(), example);
        seen.push(op.name());
    }
    seen.dedup();
    assert_eq!(seen, OP_NAMES);
    // An operation with a field it has not is refused.
    assert!(serde_json::from_value::<BoardOp>(json!({ "op": "prune", "all": true })).is_err());
}
