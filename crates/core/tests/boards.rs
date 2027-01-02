//! The board files in `fixtures/boards/`: each reference circuit's board
//! as it starts, with a footprint for every component; what is left to do
//! as the circuit and the copper change; every broken file with its
//! message; and the schema against the code.

#![recursion_limit = "256"]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::board::{
    Board, BoardOp, FORMAT, Key, Left, OP_NAMES, PAD_SHAPES, SIDES, What, devices,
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
        // Each is said, and after the parts one line more: which of them
        // are the usual of their kind for want of a rating and of a run,
        // and what each is taken to stand.
        assert_eq!(changes.len(), board.parts.len() + 1, "{name}");
        assert!(
            changes[parts].starts_with(
                "sized by the usual, ours, where no part's record says and no run at rest was \
                 given: "
            ),
            "{name}: {}",
            changes[parts]
        );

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
    assert_eq!(footprint("tube-amp.json", "C1"), "RADIAL-30");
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

/// A part whose record states its body gets a footprint that takes
/// that body, whatever its rating would have given it; a capacitor that
/// lies down gets one that lies down; and a can is as far across as a
/// maker's table of sizes has it for what it holds at its voltage.
#[test]
fn a_part_is_given_the_footprint_its_own_body_asks_for() {
    use daudio_core::board::{By, Seen, Wanted, body_of, can_across, chosen, unverified};
    // What a package's words state.
    assert_eq!(body_of("axial 12 x 5 mm"), Some([12.0, 5.0]));
    assert_eq!(body_of("Axial 14x28mm"), Some([14.0, 28.0]));
    assert_eq!(body_of("radial 16 × 31.5"), Some([16.0, 31.5]));
    assert_eq!(body_of("radial 5 mm"), None);
    assert_eq!(body_of("axial"), None);
    assert_eq!(body_of("16 mm, solder lugs or PCB"), None);

    let made = |kind: &str, value: &str, params: Value| -> Option<(&'static str, By)> {
        let part: Part = serde_json::from_value(json!({
            "id": "MADE-UP", "manufacturer": "any", "number": "made up", "kind": kind,
            "params": params,
        }))
        .unwrap();
        chosen(&Wanted {
            kind,
            value: Some(value),
            part: Some(&part),
            sections: 1,
            pins: 2,
            supply: 9.0,
            seen: Seen::default(),
        })
    };
    let by_record = |kind: &str, value: &str, params: Value| -> &'static str {
        let (footprint, by) = made(kind, value, params).unwrap();
        assert_eq!(by, By::Record, "{footprint}");
        footprint
    };
    // A resistor of one watt with no body on record has room for the
    // larger of those sold; one whose record states its body has the
    // footprint that body fits, smaller or larger.
    assert_eq!(
        by_record(
            "resistor",
            "100k",
            json!({ "power": "1", "package": "axial" })
        ),
        "AXIAL-20.32"
    );
    assert_eq!(
        by_record(
            "resistor",
            "100k",
            json!({ "power": "1", "package": "axial 11.5 x 4.5 mm" })
        ),
        "AXIAL-15.24"
    );
    assert_eq!(
        by_record(
            "resistor",
            "100k",
            json!({ "power": "1", "package": "axial 12 x 5 mm" })
        ),
        "AXIAL-20.32"
    );
    assert_eq!(
        by_record(
            "resistor",
            "100k",
            json!({ "power": "1", "package": "axial 6 x 2.3 mm" })
        ),
        "AXIAL-10.16"
    );
    // A film capacitor that lies down: by its body, written either way
    // about; and with no body stated, by what it holds and its voltage.
    for package in ["axial 26 x 10 mm", "axial 10 x 25"] {
        assert_eq!(
            by_record(
                "capacitor",
                "100n",
                json!({ "voltage": "630", "package": package })
            ),
            "AXIAL-FILM-26x10"
        );
    }
    assert_eq!(
        by_record(
            "capacitor",
            "22n",
            json!({ "voltage": "500", "package": "axial" })
        ),
        "AXIAL-FILM-19x8"
    );
    // An electrolytic one that lies down, and one that stands.
    assert_eq!(
        by_record(
            "capacitor_polarized",
            "47u",
            json!({ "voltage": "350", "package": "axial 14 x 28 mm" })
        ),
        "AXIAL-POLAR-28x14"
    );
    assert_eq!(
        by_record(
            "capacitor_polarized",
            "47u",
            json!({ "voltage": "350", "package": "axial" })
        ),
        "AXIAL-POLAR-36x16"
    );
    assert_eq!(
        by_record(
            "capacitor_polarized",
            "47u",
            json!({ "voltage": "450", "package": "radial 16 x 31.5" })
        ),
        "RADIAL-16"
    );
    // A body larger than any of the family gets the largest.
    assert_eq!(
        by_record(
            "capacitor",
            "1u",
            json!({ "voltage": "630", "package": "axial 60 x 30 mm" })
        ),
        "AXIAL-FILM-40x17"
    );
    // A potentiometer of 24 mm with pins for a board, and one that has
    // only lugs to solder wires to, which is three pads for its wires.
    assert_eq!(
        by_record(
            "potentiometer",
            "1M log",
            json!({ "package": "24 mm, PCB pins" })
        ),
        "POT-24"
    );
    assert_eq!(
        by_record(
            "potentiometer",
            "1M log",
            json!({ "package": "24 mm, solder lugs" })
        ),
        "WIRE-3"
    );
    assert_eq!(
        by_record(
            "potentiometer",
            "1M log",
            json!({ "package": "16 mm, solder lugs or PCB" })
        ),
        "POT-16"
    );

    // A can, as Nichicon's sheet for its UVR series has it.
    for (micro, volts, across) in [
        (47.0, 450.0, 18.0),
        (47.0, 350.0, 16.0),
        (22.0, 450.0, 16.0),
        (10.0, 450.0, 12.5),
        (1.0, 450.0, 8.0),
        (1000.0, 16.0, 10.0),
        (100.0, 50.0, 8.0),
        (470.0, 63.0, 12.5),
        // The least rated voltage that is enough: 300 V is the row for 315.
        (47.0, 300.0, 16.0),
        // Under what the table lists, smaller cans of ours, up to 100 V.
        (10.0, 16.0, 5.0),
        (47.0, 16.0, 6.3),
        (220.0, 16.0, 8.0),
        (0.47, 450.0, 8.0),
        // Over what it lists, cans that snap in, ours.
        (100.0, 450.0, 22.0),
        (220.0, 450.0, 30.0),
        (10000.0, 50.0, 30.0),
        // Over 450 V: the row for 450 V, for more microfarads.
        (47.0, 600.0, 22.0),
    ] {
        assert_eq!(
            can_across(micro * 1e-6, volts),
            across,
            "{micro} uF at {volts} V"
        );
    }

    // The new footprints are whole, and each says that no sheet holds it.
    for name in [
        "AXIAL-FILM-13x6",
        "AXIAL-FILM-19x8",
        "AXIAL-FILM-26x10",
        "AXIAL-FILM-32x13",
        "AXIAL-FILM-40x17",
        "AXIAL-POLAR-20x10",
        "AXIAL-POLAR-28x14",
        "AXIAL-POLAR-36x16",
        "AXIAL-POLAR-40x21",
        "AXIAL-POLAR-50x26",
        "POT-24",
    ] {
        let footprint = daudio_core::board::shipped_named(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(footprint.problems(), Vec::<String>::new(), "{name}");
        assert!(unverified(name).is_some(), "{name}");
        assert!(daudio_core::board::sheet_of(name).is_none(), "{name}");
    }
    // The leads of one that lies down are past its body at both ends.
    let lying = daudio_core::board::shipped_named("AXIAL-POLAR-28x14").unwrap();
    assert_eq!(
        lying.pads.iter().map(|pad| pad.at).collect::<Vec<_>>(),
        [[-16510, 0], [16510, 0]]
    );
    // The 24 mm potentiometer's three pins are 18.8 mm from its shaft.
    let pot = daudio_core::board::shipped_named("POT-24").unwrap();
    let shaft = pot.panel.unwrap();
    assert_eq!(shaft[2], 8500);
    for pad in &pot.pads {
        let away = f64::from(pad.at[0] - shaft[0]).hypot(f64::from(pad.at[1] - shaft[1]));
        assert!((away - 18800.0).abs() < 2.0, "{}: {away}", pad.name);
        assert_eq!(pad.drill, 1200);
    }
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
    assert_eq!(
        changes,
        [
            "R3 (resistor, 1k) has the footprint AXIAL-10.16",
            "sized by the usual, ours, where no part's record says and no run at rest was given: \
             R3 for 250 mW. Choose a part, say a footprint, or see `faults` hold them to a run",
        ]
    );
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
         out of the circuit first, or say with `off` that it is on the chassis"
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
        { "op": "off", "ref": "R1" }, { "op": "on", "ref": "R1" },
        { "op": "prune" }, { "op": "import", "footprint": own }, { "op": "unimport", "name": "x" },
        { "op": "place", "ref": "R1", "at": [0, 0] }, { "op": "turn", "ref": "R1", "rot": 90 },
        { "op": "flip", "ref": "R1" }, { "op": "move", "things": ["R1"], "by": [0, 0] },
        { "op": "align", "things": ["R1"], "along": "row" }, { "op": "lock", "things": ["R1"] },
        { "op": "unplace", "things": ["R1"] }, { "op": "place_all" },
        { "op": "enclosure", "name": "125B" }, { "op": "keepout", "name": "a" },
        { "op": "metal", "ref": "R1" },
        { "op": "hole", "at": [0, 0] }, { "op": "text", "at": [0, 0] },
        { "op": "route" }, { "op": "unroute" }, { "op": "via", "net": "a", "at": [0, 0] },
        { "op": "zone", "net": "a", "layer": "back" }, { "op": "unzone", "net": "a" },
        { "op": "width" }, { "op": "volts", "net": "in" }, { "op": "spacing" },
        { "op": "rules" }, { "op": "route_all" },
        { "op": "strips" }, { "op": "cut", "at": [1, 1] },
        { "op": "link", "from": [1, 1], "to": [1, 2] }, { "op": "strip_all" },
    ]))
    .iter()
    .map(BoardOp::name)
    .collect();
    assert_eq!(named, OP_NAMES);
}

/// One stage about a tube that stands on the chassis, with a heater
/// wired point to point: made up for this test.
fn on_a_chassis() -> Circuit {
    Circuit::from_json(
        &json!({
            "format": 1,
            "components": [
                { "ref": "R1", "kind": "resistor", "value": "100k", "pins": { "1": "ht", "2": "plate" } },
                { "ref": "R2", "kind": "resistor", "value": "1k5", "pins": { "1": "cathode", "2": "gnd" } },
                { "ref": "R3", "kind": "resistor", "value": "1M", "pins": { "1": "in", "2": "gnd" } },
                { "ref": "R4", "kind": "resistor", "value": "100", "pins": { "1": "heater", "2": "gnd" } },
                { "ref": "V1a", "kind": "triode", "pins": { "p": "plate", "g": "in", "k": "cathode" } },
                { "ref": "V1b", "kind": "triode", "pins": { "p": "ht", "g": "plate", "k": "follower" } },
                { "ref": "L1", "kind": "inductor", "value": "5", "pins": { "1": "raw", "2": "ht" } },
            ],
            "nets": [{ "name": "gnd", "class": "ground" }, { "name": "ht", "class": "supply" }],
            "ports": [
                { "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } },
                { "name": "out", "kind": "output", "net": "follower",
                  "load": { "kind": "resistive", "resistance": "1M" } },
                { "name": "HT", "kind": "supply", "net": "raw", "voltage": "300" },
            ],
        })
        .to_string(),
    )
    .unwrap()
}

#[test]
fn what_is_on_the_chassis_is_off_the_board_and_wired_to_its_pads() {
    let circuit = on_a_chassis();
    let (board, _) = Board::started(&circuit, &[]).unwrap();
    let change = |board: &Board, given: Value| board.changed_by(&ops(given), &circuit, &[]);
    let wires = |board: &Board| -> Vec<String> { kinds(&board.left(&circuit, &[]), "wire") };

    // The tube goes on the chassis: it gives up its footprint, and each
    // pin's wire is said with the pad it goes to. Nothing on the board
    // is a pad for the plate or the cathode yet, and that is left.
    let (off, changes) = change(
        &board,
        json!([{ "op": "off", "ref": "V1", "where": "the chassis" }]),
    )
    .unwrap();
    assert_eq!(
        changes,
        [
            "V1 is off the board, on the chassis (it had the footprint NOVAL, not placed)",
            "V1a.g (net in) goes to port in",
            "V1a.k (net cathode) has no pad on the board for its wire: `daudio board pad NAME \
             cathode` makes one",
            "V1a.p (net plate) has no pad on the board for its wire: `daudio board pad NAME \
             plate` makes one",
            "V1b.g (net plate) has no pad on the board for its wire: `daudio board pad NAME \
             plate` makes one",
            "V1b.k (net follower) goes to port out",
            "V1b.p (net ht) has no pad on the board for its wire: `daudio board pad NAME ht` \
             makes one",
        ]
    );
    assert!(off.placed(Key::Part("V1")).is_none());
    assert!(off.problems().is_empty());
    assert_eq!(wires(&off).len(), 4);
    assert!(kinds(&off.left(&circuit, &[]), "footprint").is_empty());
    // It is written, and read back the same.
    assert!(
        off.to_json()
            .contains("\"off\": [\n    {\"ref\": \"V1\", \"where\": \"the chassis\"}\n  ],"),
        "{}",
        off.to_json()
    );
    assert_eq!(Board::from_json(&off.to_json()).unwrap(), off);
    // `fill` gives it no footprint again, and it cannot be given one.
    let (filled, changes) = change(&off, json!([{ "op": "fill" }])).unwrap();
    assert_eq!((filled, changes), (off.clone(), Vec::new()));
    assert_eq!(
        change(
            &off,
            json!([{ "op": "footprint", "ref": "V1", "footprint": "NOVAL" }])
        )
        .unwrap_err()
        .to_string(),
        "footprint (1): V1 is said to be off the board, where it has no footprint: `on` puts \
         it back"
    );

    // A pad for each wire, and the tube leaves nothing to do.
    let (padded, _) = change(
        &off,
        json!([
            { "op": "pad", "name": "plate", "net": "plate" },
            { "op": "pad", "name": "cathode", "net": "cathode" },
            { "op": "pad", "name": "ht", "net": "ht" },
        ]),
    )
    .unwrap();
    assert_eq!(wires(&padded), Vec::<String>::new());
    assert_eq!(
        padded
            .off_wires(&circuit)
            .iter()
            .map(|wire| (wire.pin.as_str(), wire.how, wire.to.join(" ")))
            .collect::<Vec<_>>(),
        [
            ("V1a.g", "pad", "port in".to_owned()),
            ("V1a.k", "pad", "pad cathode".to_owned()),
            ("V1a.p", "pad", "pad plate".to_owned()),
            ("V1b.g", "pad", "pad plate".to_owned()),
            ("V1b.k", "pad", "port out".to_owned()),
            ("V1b.p", "pad", "pad ht".to_owned()),
        ]
    );

    // The choke and the supply's wire are on the chassis too. The net
    // between them is on nothing of the board and asks no pad; the
    // choke's other end goes to the board's pad for the supply.
    let (chassis, changes) = change(
        &padded,
        json!([{ "op": "off", "ref": "L1" }, { "op": "off", "port": "HT" }]),
    )
    .unwrap();
    assert_eq!(
        changes,
        [
            "L1 is off the board (it had the footprint WIRE-2, not placed)",
            "L1.1 (net raw) goes to port HT",
            "L1.2 (net ht) goes to pad ht",
            "port HT is off the board (it had the footprint WIRE-1, not placed)",
            "port HT (net raw) is wired off the board: nothing on the board is on raw",
        ],
        "{changes:#?}"
    );
    assert_eq!(
        chassis.off_wires(&circuit)[0].text,
        "L1.1 (net raw) is wired off the board: nothing on the board is on raw"
    );

    // A net with two pads: the wire goes to either until one is said,
    // and a pad that is not on the pin's net is refused.
    let (two, _) = change(
        &chassis,
        json!([{ "op": "pad", "name": "ht2", "net": "ht" }]),
    )
    .unwrap();
    assert_eq!(
        two.off_wires(&circuit)[1].text,
        "L1.2 (net ht) goes to any of pad ht, pad ht2: they are one net"
    );
    let (said, changes) = change(
        &two,
        json!([{ "op": "off", "ref": "L1", "to": { "2": "ht2" } }]),
    )
    .unwrap();
    assert_eq!(
        changes,
        [
            "L1 is off the board",
            "L1.1 (net raw) is wired off the board: nothing on the board is on raw",
            "L1.2 (net ht) goes to pad ht2, as said",
        ]
    );
    for (op, why) in [
        (
            json!({ "op": "off", "ref": "L1", "to": { "2": "plate" } }),
            "off (1): pad plate is on net plate, and L1.2 is on ht",
        ),
        (
            json!({ "op": "off", "ref": "L1", "to": { "2": "nowhere" } }),
            "off (1): pad nowhere is not on the board",
        ),
        (
            json!({ "op": "off", "ref": "L1", "to": { "3": "ht" } }),
            "off (1): L1 has no pin `3`: it has L1.1, L1.2",
        ),
        (
            json!({ "op": "off", "ref": "V1", "to": { "p": "plate" } }),
            "off (1): V1 has more than one pin `p`: say which section's, as in V1a.p",
        ),
        (
            json!({ "op": "off", "ref": "Q9" }),
            "off (1): the circuit has no part `Q9`",
        ),
        (
            json!({ "op": "off", "ref": "L1", "port": "HT" }),
            "off (1): say what with exactly one of `ref`, `port` and `net`",
        ),
        (
            json!({ "op": "on", "ref": "R1" }),
            "on (1): R1 is not said to be off the board",
        ),
    ] {
        assert_eq!(change(&two, json!([op])).unwrap_err().to_string(), why);
    }
    // The pad that was said goes: the wire has nowhere to go, and that
    // is left to do, not a broken file.
    let (gone, _) = change(&said, json!([{ "op": "forget", "pad": "ht2" }])).unwrap();
    assert!(gone.problems().is_empty());
    assert_eq!(
        wires(&gone),
        ["L1.2 (net ht) is said to go to pad ht2, which the board has not"]
    );

    // The heater is wired point to point: its net gets no copper, and
    // what is on it is not left to route.
    let placed = |board: &Board| {
        change(
            board,
            json!([
                { "op": "outline", "points": [[0, 0], [60000, 0], [60000, 40000], [0, 40000]] },
                { "op": "pad", "name": "heater", "net": "heater" },
                { "op": "place", "ref": "R4", "at": [20000, 20000] },
                { "op": "place", "pad": "heater", "at": [40000, 20000] },
            ]),
        )
        .unwrap()
        .0
    };
    let routed = placed(&said);
    assert_eq!(
        kinds(&routed.left(&circuit, &[]), "unrouted"),
        ["net heater: 1 connection not routed: R4.1 to pad heater"]
    );
    let (wired, changes) = change(
        &routed,
        json!([{ "op": "off", "net": "heater", "where": "the tube sockets" }]),
    )
    .unwrap();
    assert_eq!(
        changes,
        [
            "net heater is wired off the board, on the tube sockets: it gets no copper, and what \
          is there stays"
        ]
    );
    assert!(kinds(&wired.left(&circuit, &[]), "unrouted").is_empty());
    assert!(wired.airwires(&circuit, &[]).is_empty());
    assert_eq!(
        wired.off_text(&circuit),
        "  L1 (inductor, 5): off the board\n    L1.1 (net raw) is wired off the board: nothing \
         on the board is on raw\n    L1.2 (net ht) goes to pad ht2, as said\n  V1 (triode): \
         off the board, on the chassis\n    V1a.g (net in) goes to port in\n    V1a.k (net \
         cathode) goes to pad cathode\n    V1a.p (net plate) goes to pad plate\n    V1b.g (net \
         plate) goes to pad plate\n    V1b.k (net follower) goes to port out\n    V1b.p (net \
         ht) goes to any of pad ht, pad ht2: they are one net\n  port HT: off the board\n    port HT (net raw) is \
         wired off the board: nothing on the board is on raw\n  net heater: off the board, on \
         the tube sockets, joined by wire\n"
    );

    // Back on the board, it wants its footprint again; and what the
    // circuit no longer has is said, and pruned.
    let (back, changes) = change(&wired, json!([{ "op": "on", "ref": "V1" }])).unwrap();
    assert_eq!(
        changes,
        ["V1 is on the board again: `fill` gives it a footprint"]
    );
    assert_eq!(
        kinds(&back.left(&circuit, &[]), "footprint"),
        ["V1 (triode) has no footprint: it is not on the board"]
    );
    let mut without = circuit.clone();
    without
        .components
        .retain(|component| component.reference != "L1");
    assert_eq!(
        kinds(&wired.left(&without, &[]), "gone"),
        ["L1 is said to be off the board, and the circuit no longer has it"]
    );
    let (pruned, changes) = wired
        .changed_by(&[BoardOp::Prune {}], &without, &[])
        .unwrap();
    assert_eq!(
        changes,
        ["1 thing said to be off the board, which the circuit no longer has, is forgotten"]
    );
    assert!(kinds(&pruned.left(&without, &[]), "gone").is_empty());
}

/// A board is held up by screws: a hole is drilled with the maker's
/// other holes, nothing is placed over it, and no copper comes into the
/// room it keeps clear or into an area that is kept free, by the router
/// or by hand.
#[test]
fn holes_and_areas_kept_free_are_kept_by_placing_routing_and_the_check() {
    let circuit = divider();
    let change = |board: &Board, given: Value| board.changed_by(&ops(given), &circuit, &[]);
    let (board, _) = Board::started(&circuit, &[]).unwrap();
    // R1 and R2 either side of the middle, where a standoff goes: the
    // straight way between them is through it.
    let (placed, changes) = change(
        &board,
        json!([
            { "op": "outline", "points": [[0, 0], [60000, 0], [60000, 30000], [0, 30000]] },
            { "op": "place", "ref": "R1", "at": [12000, 15000] },
            { "op": "place", "ref": "R2", "at": [48000, 15000] },
            { "op": "hole", "at": [30000, 15000], "drill": 3200, "clear": 3000 },
            { "op": "text", "at": [30000, 4000], "text": " REV A " },
        ]),
    )
    .unwrap();
    assert_eq!(
        changes[3..],
        [
            "a hole of 3.2 mm at 30, 15 mm, not plated, with 3 mm about it kept clear of copper",
            "`REV A` is printed at 30, 4 mm on the front, 1 mm tall",
        ]
    );
    assert!(placed.problems().is_empty());
    let text = placed.to_json();
    assert!(
        text.contains(
            "\"holes\": [\n    {\"at\": [30000, 15000], \"drill\": 3200, \"clear\": 3000}\n  ],"
        ),
        "{text}"
    );
    assert!(text.contains("{\"text\": \"REV A\", \"at\": [30000, 4000], \"size\": 1000}"));
    assert_eq!(Board::from_json(&text).unwrap(), placed);

    // The router goes about the hole's room; the check measures what it
    // laid and finds nothing.
    let (routed, _) = change(
        &placed,
        json!([{ "op": "route", "from": "R1.2", "to": "R2.1" }]),
    )
    .unwrap();
    assert!(!routed.tracks.is_empty());
    let near = |board: &Board| {
        board
            .faults(&circuit, &[], None)
            .into_iter()
            .filter(|fault| fault.rule == "edge" || fault.rule == "keepout")
            .map(|fault| fault.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(near(&routed), Vec::<String>::new());
    // Straight through by hand, it is a fault, with the room the hole
    // keeps and not only the rule set's clearance.
    let straight = json!({ "op": "route", "net": "mid", "layer": "front",
                           "points": [[17080, 15000], [27500, 15000], [27500, 12000]] });
    let (by_hand, _) = change(&placed, json!([straight])).unwrap();
    assert_eq!(
        near(&by_hand),
        ["a track of mid is 0.75 mm from a hole that keeps 3 mm about it clear, at 30, 15 mm"]
    );
    // With nothing kept clear the same track is far enough.
    let (plain, changes) = change(
        &by_hand,
        json!([{ "op": "hole", "at": [30000, 15000], "drill": 3200, "clear": 0, "plated": true }]),
    )
    .unwrap();
    assert_eq!(changes, ["a hole of 3.2 mm at 30, 15 mm, plated"]);
    assert_eq!(near(&plain), Vec::<String>::new());

    // An area kept free: the router goes about it, and a track or a via
    // laid in it by hand is said.
    let (kept, _) = change(
        &placed,
        json!([
            { "op": "hole", "at": [30000, 15000] },
            { "op": "keepout", "name": "bracket", "area": [26000, 2000, 34000, 28000],
              "why": "the bracket" },
        ]),
    )
    .unwrap();
    assert!(kept.holes.is_empty());
    let (about, _) = change(
        &kept,
        json!([{ "op": "route", "from": "R1.2", "to": "R2.1" }]),
    )
    .unwrap();
    assert!(!about.tracks.is_empty());
    assert_eq!(near(&about), Vec::<String>::new());
    let (through, _) = change(
        &kept,
        json!([
            { "op": "route", "net": "mid", "layer": "back",
              "points": [[17080, 15000], [42920, 15000]] },
            { "op": "via", "net": "gnd", "at": [30000, 5000] },
        ]),
    )
    .unwrap();
    assert_eq!(
        near(&through),
        [
            "a track of mid is in bracket, which is kept free (the bracket), at 30, 15 mm",
            "a via of gnd is in bracket, which is kept free (the bracket), at 30, 5 mm",
        ]
    );

    // Nothing is placed over a hole: place all goes about it, and a
    // part put there by hand is left to move.
    let (holed, _) = change(
        &board,
        json!([
            { "op": "outline", "points": [[0, 0], [60000, 0], [60000, 30000], [0, 30000]] },
            { "op": "hole", "at": [12000, 15000], "drill": 3200, "clear": 2000 },
            { "op": "place_all" },
        ]),
    )
    .unwrap();
    assert!(kinds(&holed.left(&circuit, &[]), "overlap").is_empty());
    assert!(holed.parts.iter().all(|placed| placed.at.is_some()));
    let (over, _) = change(
        &holed,
        json!([{ "op": "place", "ref": "R1", "at": [12000, 15000] }]),
    )
    .unwrap();
    assert!(
        kinds(&over.left(&circuit, &[]), "overlap")
            .contains(&"R1 is over the hole at 12, 15 mm".to_owned())
    );

    // What cannot be: a hole of nothing, words on no side, and taking
    // away what is not there.
    for (op, why) in [
        (
            json!({ "op": "hole", "at": [1000, 1000], "drill": 0 }),
            "hole (1): a hole of 0 micrometres there is not a hole",
        ),
        (
            json!({ "op": "hole", "at": [1000, 1000] }),
            "hole (1): there is no hole at 1, 1 mm",
        ),
        (
            json!({ "op": "hole", "at": [1000, 1000], "drill": 3000, "clear": -1 }),
            "hole (1): what is kept clear about a hole is from nothing to 50 mm",
        ),
        (
            json!({ "op": "text", "at": [1000, 1000], "text": "A", "side": "top" }),
            "text (1): `top` is not a side; `front` or `back`",
        ),
        (
            json!({ "op": "text", "at": [1000, 1000], "text": " " }),
            "text (1): it says nothing, or more than 200 letters",
        ),
        (
            json!({ "op": "text", "at": [30000, 4000], "side": "back" }),
            "text (1): there are no words at 30, 4 mm on the back",
        ),
    ] {
        assert_eq!(change(&placed, json!([op])).unwrap_err().to_string(), why);
    }
    let (gone, changes) = change(&placed, json!([{ "op": "text", "at": [30000, 4000] }])).unwrap();
    assert_eq!(changes, ["`REV A` at 30, 4 mm on the front is gone"]);
    assert!(gone.texts.is_empty());
}

/// A circuit with a high supply, a plate that swings far about where
/// it rests, and a winding's alternating voltage the circuit does not
/// model: made up for the spacing a voltage asks.
fn with_a_plate() -> Circuit {
    Circuit::from_json(
        &json!({
            "format": 1,
            "components": [
                { "ref": "R1", "kind": "resistor", "value": "100k", "pins": { "1": "ht", "2": "plate" } },
                { "ref": "R2", "kind": "resistor", "value": "100k", "pins": { "1": "plate", "2": "gnd" } },
                { "ref": "R3", "kind": "resistor", "value": "100", "pins": { "1": "heater", "2": "gnd" } },
                { "ref": "R4", "kind": "resistor", "value": "1M", "pins": { "1": "in", "2": "gnd" } },
            ],
            "nets": [{ "name": "gnd", "class": "ground" }, { "name": "ht", "class": "supply" }],
            "ports": [
                { "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } },
                { "name": "out", "kind": "output", "net": "plate",
                  "load": { "kind": "resistive", "resistance": "1M" } },
                { "name": "ht", "kind": "supply", "net": "ht", "voltage": "280" },
            ],
        })
        .to_string(),
    )
    .unwrap()
}

/// Copper is spaced for the voltage on it: from other nets, from the
/// board's edge and from a screw in one of its holes. A net is taken
/// where it rests, as far as it swings where a run says, and by what
/// the board says of it where the circuit cannot; each fault names the
/// figure it went by, and a table the user gives is held beside the
/// tool's own, never in place of a larger figure.
#[test]
fn copper_is_spaced_for_its_voltage_from_nets_the_edge_and_screws() {
    use daudio_core::results::OperatingPoint;
    let circuit = with_a_plate();
    let change = |board: &Board, given: Value| board.changed_by(&ops(given), &circuit, &[]);
    let (board, _) = Board::started(&circuit, &[]).unwrap();
    let (placed, _) = change(
        &board,
        json!([
            { "op": "outline", "points": [[0, 0], [80000, 0], [80000, 50000], [0, 50000]] },
            { "op": "place", "ref": "R1", "at": [20000, 25000] },
            { "op": "place", "ref": "R2", "at": [40000, 25000] },
            { "op": "place", "ref": "R3", "at": [60000, 25000] },
            { "op": "place", "ref": "R4", "at": [70000, 40000] },
            { "op": "hole", "at": [40000, 10000], "drill": 3200, "clear": 1500 },
        ]),
    )
    .unwrap();
    let mut rest = OperatingPoint::default();
    for (net, volts) in [
        ("ht", 280.0),
        ("plate", 140.0),
        ("in", 0.0),
        ("heater", 0.0),
    ] {
        rest.nets.insert(net.to_owned(), volts);
    }
    let creepage = |board: &Board, rest: Option<&OperatingPoint>| -> Vec<String> {
        board
            .faults(&circuit, &[], rest)
            .into_iter()
            .filter(|fault| fault.rule == "creepage")
            .map(|fault| fault.text)
            .collect()
    };
    // Tracks laid by hand: the plate's 1 mm from a track of the input,
    // 2 mm from the edge, and 0.8 mm from what the hole keeps clear.
    let by_hand = json!([
        { "op": "route", "net": "plate", "layer": "front", "width": 400,
          "points": [[25080, 25000], [34920, 25000]] },
        { "op": "route", "net": "in", "layer": "front", "width": 400,
          "points": [[27500, 26400], [32500, 26400]] },
        { "op": "route", "net": "plate", "layer": "back", "width": 400,
          "points": [[30000, 25000], [30000, 47800]] },
        { "op": "route", "net": "plate", "layer": "back", "width": 400,
          "points": [[34920, 25000], [35900, 10000]] },
    ]);
    let (laid, _) = change(&placed, by_hand).unwrap();
    // At rest the plate is 140 V from the ground and from the input:
    // 0.6 mm is asked, and all of it is kept.
    assert_eq!(creepage(&laid, Some(&rest)), Vec::<String>::new());

    // Under signal it swings to 270 V: 1.25 mm is asked, and each fault
    // says that it went by the swing.
    let mut swung = rest.clone();
    swung.swing.insert("plate".to_owned(), [12.0, 270.0]);
    swung.swing.insert("in".to_owned(), [-2.0, 2.0]);
    assert_eq!(
        creepage(&laid, Some(&swung)),
        [
            "a track of plate is 1 mm from a track of in with up to 272 V between them (plate \
             from 12.0 V to 270 V under signal; in up to 2.00 V either way under signal), \
             which asks 1.25 mm, at 27.5, 26.4 mm",
            "a track of plate is 0.8 mm from what a hole keeps clear (plate from 12.0 V to \
             270 V under signal), which asks 1.25 mm to a screw, at 40, 10 mm",
        ]
    );
    // What a run under signal found never makes a net less than where
    // it rests.
    let mut less = rest.clone();
    less.swing.insert("plate".to_owned(), [100.0, 120.0]);
    let plate = laid.span_of(&circuit, Some(&less), "plate").unwrap();
    assert_eq!((plate.least, plate.most), (100.0, 140.0));

    // A net the circuit cannot say the voltage of is said by the board:
    // an alternating one by its root mean square, taken by its peak.
    let (said_of, changes) = change(
        &laid,
        json!([
            { "op": "volts", "net": "heater", "volts": "325", "ac": true },
            { "op": "route", "net": "heater", "layer": "front", "width": 400,
              "points": [[54920, 25000], [54920, 48000]] },
        ]),
    )
    .unwrap();
    assert_eq!(
        changes[0],
        "heater is taken to be at 325 V alternating, 460 V at its peak either way: copper is \
         spaced for that"
    );
    assert!(
        said_of
            .to_json()
            .contains("\"volts\":[{\"net\":\"heater\",\"volts\":\"325\",\"ac\":true}]"),
        "{}",
        said_of.to_json()
    );
    assert_eq!(Board::from_json(&said_of.to_json()).unwrap(), said_of);
    // With no run at all it is still held: to the ground's, at the
    // edge, by the peak.
    assert_eq!(
        creepage(&said_of, None),
        [
            "a track of heater is 1.8 mm from the board's edge (heater up to 460 V either way as \
          the board says of it), which asks 2.5 mm to the edge, at 54.92, 25 mm"
        ]
    );

    // The tool's figures are its own, and the check's note says so and
    // which voltages it took.
    let note = said_of.spacing_note(&circuit, Some(&swung)).unwrap();
    assert!(
        note.starts_with(
            "spacing for voltage is by the tool's own figures, after IPC-2221's table for \
             bare conductors on the outside of a board: they are no safety standard's; \
             `daudio board spacing` holds a standard's table beside them. A net is taken by \
             where it rests, as far as it goes under the signal kept for the heat, which \
             took 2 of them farther than where they rest, what the board says of heater."
        ),
        "{note}"
    );
    assert!(
        laid.spacing_note(&circuit, Some(&rest))
            .unwrap()
            .contains("nothing of how far it swings under signal, which no run gave")
    );
    // Nothing is said where no voltage asks anything.
    let low = Board::started(&divider(), &[]).unwrap().0;
    assert_eq!(low.spacing_note(&divider(), None), None);

    // A table the user gives is held beside the tool's own: where it
    // asks more it is named, and where it asks less or stops, the
    // tool's figure stays and the fault says so.
    let (tabled, changes) = change(
        &laid,
        json!([{ "op": "spacing", "name": "the works standard, table 3",
                 "rows": [[50, 200], [150, 1300], [200, 1700]] }]),
    )
    .unwrap();
    assert_eq!(
        changes,
        [
            "spacing for voltage is held to the table given as the works standard, table 3 too, \
          as it was given and where it asks more than the tool's own figures: 0.2 mm to 50 V, \
          1.3 mm to 150 V, 1.7 mm to 200 V"
        ]
    );
    assert_eq!(Board::from_json(&tabled.to_json()).unwrap(), tabled);
    assert_eq!(
        creepage(&tabled, Some(&rest)),
        [
            "a track of plate is 1 mm from a track of in with 140 V between them at rest, \
             which asks 1.3 mm by the works standard, table 3 (ours asks 0.6 mm), at 27.5, \
             26.4 mm",
            "a track of plate is 0.8 mm from what a hole keeps clear (plate at 140 V at rest), \
             which asks 1.3 mm by the works standard, table 3 (ours asks 0.6 mm) to a screw, \
             at 40, 10 mm",
        ]
    );
    let stopped = creepage(&tabled, Some(&swung));
    assert!(
        stopped[0].ends_with(
            "which asks 1.25 mm by our own figure (the works standard, table 3 stops at 200 V), \
             at 27.5, 26.4 mm"
        ),
        "{stopped:?}"
    );
    let (lower, _) = change(
        &laid,
        json!([{ "op": "spacing", "name": "a lax table", "rows": [[300, 300]] }]),
    )
    .unwrap();
    assert!(
        creepage(&lower, Some(&swung))[0]
            .contains("which asks 1.25 mm by our own figure (a lax table asks 0.3 mm)"),
    );
    let (none, changes) = change(&tabled, json!([{ "op": "spacing" }])).unwrap();
    assert_eq!(none, laid);
    assert_eq!(
        changes,
        [
            "the table given as the works standard, table 3 is held no more: spacing for \
          voltage is by the tool's own figures"
        ]
    );

    // The router keeps what the check holds: from the other net, from
    // the edge and from the screw, by the same figures.
    // The screw is in the straight way from one end of the plate to the
    // other.
    let (routed, answer) = board
        .changed_by_at(
            &ops(json!([
                { "op": "outline", "points": [[0, 0], [80000, 0], [80000, 50000], [0, 50000]] },
                { "op": "place", "ref": "R1", "at": [20000, 25000] },
                { "op": "place", "ref": "R2", "at": [44000, 25000] },
                { "op": "place", "ref": "R3", "at": [64000, 25000] },
                { "op": "place", "ref": "R4", "at": [64000, 40000] },
                { "op": "hole", "at": [32000, 25000], "drill": 3200, "clear": 1500 },
                { "op": "route_all" },
            ])),
            &circuit,
            &[],
            Some(&swung),
        )
        .unwrap();
    assert!(routed.tracks.iter().any(|track| track.net == "plate"));
    assert!(
        kinds(&routed.left(&circuit, &[]), "unrouted")
            .iter()
            .all(|left| !left.contains("plate")),
    );
    assert_eq!(creepage(&routed, Some(&swung)), Vec::<String>::new());
    let answer = answer.join("\n");
    assert!(
        answer
            .contains("nets far apart in voltage are kept apart by what that asks: up to 1.25 mm")
            && answer.contains(
                "a net far from the ground is kept from the board's edge, from a screw in one \
                 of its holes and from a part's own metal by what that asks: up to 1.25 mm for \
                 270 V"
            ),
        "{answer}"
    );
    // Laid with no run to go by, the same board goes straight past the
    // screw, and the check says so once there is one.
    let (blind, _) = board
        .changed_by(
            &ops(json!([
                { "op": "outline", "points": [[0, 0], [80000, 0], [80000, 50000], [0, 50000]] },
                { "op": "place", "ref": "R1", "at": [20000, 25000] },
                { "op": "place", "ref": "R2", "at": [44000, 25000] },
                { "op": "place", "ref": "R3", "at": [64000, 25000] },
                { "op": "place", "ref": "R4", "at": [64000, 40000] },
                { "op": "hole", "at": [32000, 25000], "drill": 3200, "clear": 1500 },
                { "op": "route_all" },
            ])),
            &circuit,
            &[],
        )
        .unwrap();
    assert!(
        creepage(&blind, Some(&swung))
            .iter()
            .any(|fault| fault.contains("to a screw")),
        "{:?}",
        creepage(&blind, Some(&swung))
    );

    // What cannot be said.
    for (op, why) in [
        (
            json!({ "op": "volts", "net": "nowhere", "volts": "5" }),
            "volts (1): the circuit has no net `nowhere`",
        ),
        (
            json!({ "op": "volts", "net": "gnd", "volts": "5" }),
            "volts (1): gnd is the ground, which everything else is measured from",
        ),
        (
            json!({ "op": "volts", "net": "ht", "volts": "a lot" }),
            "volts (1): `a lot` is not a voltage from -10 kV to 10 kV, written as on a \
             schematic: `450`, `6.3`, `-46V`",
        ),
        (
            json!({ "op": "volts", "net": "ht", "volts": "-6.3", "ac": true }),
            "volts (1): an alternating voltage is said by its root mean square, which is more \
             than nothing",
        ),
        (
            json!({ "op": "volts", "net": "ht" }),
            "volts (1): the board says nothing of what ht is at",
        ),
        (
            json!({ "op": "spacing", "name": "a table" }),
            "spacing (1): a table of spacing has a `name` and `rows`; with neither, the one \
             there is is taken away",
        ),
        (
            json!({ "op": "spacing", "name": "a table", "rows": [[300, 3200], [150, 1600]] }),
            "spacing (1): the rows of a table of spacing are by rising voltage, and no row \
             asks less than the one before it",
        ),
        (
            json!({ "op": "spacing" }),
            "spacing (1): the board has no table of spacing",
        ),
    ] {
        assert_eq!(change(&laid, json!([op])).unwrap_err().to_string(), why);
    }
}

/// Two stages with a supply and a ground between them, made up for the
/// optional rules.
fn in_two_stages() -> Circuit {
    Circuit::from_json(
        &json!({
            "format": 1,
            "stages": [{ "id": "first", "name": "First" }, { "id": "second", "name": "Second" }],
            "components": [
                { "ref": "R1", "kind": "resistor", "value": "1k", "stage": "first",
                  "pins": { "1": "vcc", "2": "x1" } },
                { "ref": "R2", "kind": "resistor", "value": "1k", "stage": "second",
                  "pins": { "1": "vcc", "2": "x2" } },
                { "ref": "R3", "kind": "resistor", "value": "10k", "stage": "first",
                  "pins": { "1": "x1", "2": "gnd" } },
                { "ref": "R4", "kind": "resistor", "value": "10k", "stage": "second",
                  "pins": { "1": "x2", "2": "gnd" } },
                { "ref": "R5", "kind": "resistor", "value": "1M", "stage": "first",
                  "pins": { "1": "in", "2": "gnd" } },
                { "ref": "R6", "kind": "resistor", "value": "1M", "stage": "second",
                  "pins": { "1": "out", "2": "gnd" } },
            ],
            "nets": [{ "name": "gnd", "class": "ground" }, { "name": "vcc", "class": "supply" }],
            "ports": [
                { "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } },
                { "name": "out", "kind": "output", "net": "out",
                  "load": { "kind": "resistive", "resistance": "1M" } },
                { "name": "vcc", "kind": "supply", "net": "vcc", "voltage": "9" },
            ],
        })
        .to_string(),
    )
    .unwrap()
}

/// Route all lays what the optional rules the board asks for allow: a
/// supply's track keeps its distance from a signal's, and under a star
/// the ground of each stage is joined in itself and the way back to the
/// star is left for the hand, and said to be.
#[test]
fn route_all_keeps_the_optional_rules_the_board_asks_for() {
    let circuit = in_two_stages();
    let change = |board: &Board, given: Value| board.changed_by(&ops(given), &circuit, &[]);
    let (board, _) = Board::started(&circuit, &[]).unwrap();
    // The supply's two pads one above the other, and a signal's tracks
    // on both sides of the straight way between them, front and back.
    let mut laid = vec![
        json!({ "op": "outline", "points": [[0, 0], [80000, 0], [80000, 50000], [0, 50000]] }),
        json!({ "op": "place", "ref": "R1", "at": [20000, 15000] }),
        json!({ "op": "place", "ref": "R2", "at": [20000, 35000] }),
        json!({ "op": "place", "ref": "R3", "at": [40000, 15000] }),
        json!({ "op": "place", "ref": "R4", "at": [40000, 35000] }),
        json!({ "op": "place", "ref": "R5", "at": [60000, 15000] }),
        json!({ "op": "place", "ref": "R6", "at": [60000, 35000] }),
        json!({ "op": "pad", "name": "gnd", "net": "gnd" }),
        json!({ "op": "place", "pad": "gnd", "at": [72000, 25000] }),
    ];
    for layer in ["front", "back"] {
        for x in [13500, 16300] {
            laid.push(
                json!({ "op": "route", "net": "in", "layer": layer, "width": 300,
                              "points": [[x, 19000], [x, 31000]] }),
            );
        }
    }
    let (placed, _) = change(&board, Value::Array(laid)).unwrap();
    let of = |board: &Board, rule: &str| -> Vec<String> {
        board
            .faults(&circuit, &[], None)
            .into_iter()
            .filter(|fault| fault.rule == rule)
            .map(|fault| fault.text)
            .collect()
    };
    let asked = json!({ "op": "rules", "also": ["star_ground", "separation"] });

    // Routed before the rules are asked for, the board breaks both: the
    // supply goes straight down between the signal's tracks, and the
    // ground is one tree.
    let (blind, _) = change(&placed, json!([{ "op": "route_all" }, asked])).unwrap();
    assert!(
        of(&blind, "separation")
            .iter()
            .any(|fault| fault.contains("a supply and a signal are to keep 1 mm apart")),
        "{:?}",
        of(&blind, "separation")
    );
    assert!(
        of(&blind, "star_ground").iter().any(|fault| fault
            .starts_with("the stages first and second share one way back to pad gnd on gnd")),
        "{:?}",
        of(&blind, "star_ground")
    );

    // Asked for first, route all keeps both.
    let (kept, answer) = change(&placed, json!([asked, { "op": "route_all" }])).unwrap();
    assert_eq!(of(&kept, "separation"), Vec::<String>::new());
    assert_eq!(of(&kept, "star_ground"), Vec::<String>::new());
    // The supply is joined, by a way about the signal's tracks.
    let unrouted = kinds(&kept.left(&circuit, &[]), "unrouted");
    assert!(
        unrouted.iter().all(|left| !left.contains("vcc")),
        "{unrouted:?}"
    );
    // Each stage's ground is joined in itself: what is left is the two
    // ways back to the star, and no more.
    assert_eq!(
        kept.airwires(&circuit, &[])
            .iter()
            .filter(|wire| wire.net == "gnd")
            .count(),
        2
    );
    assert!(kept.tracks.iter().any(|track| track.net == "gnd"));
    assert_eq!(
        answer[2..],
        [
            "a supply's track and a signal's are kept 1 mm apart, as `separation` asks",
            "gnd is left for the hand where `star_ground` asks each stage its own way back: \
             the ground of each of first, second is joined in itself where a way was found, and \
             to nothing of another's, and 2 connections of gnd are not made. Lay a track from \
             each stage to pad gnd along points (`route` with `points`), each ending on the pad \
             apart from the others: two that touch there are one way to the check",
        ],
        "{answer:?}"
    );

    // Each stage's own way back, by hand, ending apart on the pad: the
    // star is whole and nothing is left.
    let (whole, _) = change(
        &kept,
        json!([
            { "op": "route", "net": "gnd", "layer": "front", "width": 600,
              "points": [[65080, 15000], [72000, 15000], [72000, 24400]] },
            { "op": "route", "net": "gnd", "layer": "front", "width": 600,
              "points": [[65080, 35000], [72000, 35000], [72000, 25600]] },
        ]),
    )
    .unwrap();
    assert_eq!(of(&whole, "star_ground"), Vec::<String>::new());
    assert_eq!(of(&whole, "unrouted"), Vec::<String>::new());

    // With no stage named more than once, any way of joining the ground
    // is a star to the check, and route all joins it all.
    let plain = divider();
    let (low, _) = Board::started(&plain, &[]).unwrap();
    let (low, answer) = low
        .changed_by(
            &ops(json!([
                { "op": "outline", "points": [[0, 0], [60000, 0], [60000, 30000], [0, 30000]] },
                { "op": "pad", "name": "gnd", "net": "gnd" },
                { "op": "rules", "also": ["star_ground"] },
                { "op": "place_all" },
                { "op": "route_all" },
            ])),
            &plain,
            &[],
        )
        .unwrap();
    assert!(
        low.airwires(&plain, &[])
            .iter()
            .all(|wire| wire.net != "gnd"),
        "{answer:?}"
    );
    assert!(!answer.join("\n").contains("left for the hand"));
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
    board.parts[0].metal = Some("gnd".to_owned());
    board
        .footprints
        .push(daudio_core::board::shipped()[0].clone());
    board.footprints[0].name = "OWN".to_owned();
    board.footprints[0].circles.push([0, 0, 1000]);
    board.footprints[0].holes.push([0, 0, 1000]);
    board.footprints[0].metal.push([0, 0, 1000, 1000]);
    board.footprints[0].panel = Some([0, 0, 7200]);
    board.enclosure = Some("125B".to_owned());
    board.strips = Some(
        serde_json::from_value(json!({
            "across": 10, "down": 8, "run": "down", "cuts": [[2, 3]], "links": [[[1, 1], [1, 4]]]
        }))
        .unwrap(),
    );
    board.rules = serde_json::from_value(json!({
        "set": "jlcpcb", "also": ["separation"],
        "widths": [{ "net": "in", "width": 400 }, { "class": "supply", "width": 800 }],
        "volts": [{ "net": "in", "volts": "6.3", "ac": true }],
        "spacing": { "name": "a table", "rows": [[150, 1600], [300, 3200]] }
    }))
    .unwrap();
    board.keepouts.push(
        serde_json::from_value(json!({
            "name": "heatsink", "area": [0, 0, 1000, 1000], "why": "the heatsink",
            "no_pour": true
        }))
        .unwrap(),
    );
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
    board.holes.push(
        serde_json::from_value(
            json!({ "at": [0, 0], "drill": 3200, "plated": true, "clear": 2000 }),
        )
        .unwrap(),
    );
    board.off = serde_json::from_value(json!([
        { "ref": "V1", "where": "the chassis", "to": { "V1a.p": "plate" } },
        { "port": "HT" },
        { "net": "heater" },
    ]))
    .unwrap();
    let written: Value = serde_json::from_str(&board.to_json()).unwrap();
    let keys = |value: &Value| -> Vec<String> {
        let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    assert_eq!(keys(&written), keys(&schema["properties"]));
    assert_eq!(
        listed(&schema["properties"]["enclosure"]["enum"]),
        daudio_core::board::enclosures()
            .iter()
            .map(|known| known.name)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        keys(&written["strips"]),
        keys(&schema["properties"]["strips"]["properties"])
    );
    assert_eq!(
        schema["properties"]["strips"]["additionalProperties"],
        false
    );
    let rules = &schema["properties"]["rules"]["properties"];
    assert_eq!(keys(&written["rules"]), keys(rules));
    assert_eq!(
        listed(&rules["set"]["enum"]),
        daudio_core::board::rule_sets()
            .iter()
            .map(|set| set.name)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        listed(&rules["also"]["items"]["enum"]),
        daudio_core::board::OPTIONAL_RULES
    );
    let mut width_keys: Vec<String> = written["rules"]["widths"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(&keys)
        .collect();
    width_keys.sort();
    width_keys.dedup();
    assert_eq!(width_keys, keys(&defs["width"]["properties"]));
    for (section, def) in [
        ("keepouts", "keepout"),
        ("off", "off"),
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
        { "op": "off", "ref": "V1", "where": "the chassis", "to": { "V1a.p": "plate" } },
        { "op": "off", "port": "in" },
        { "op": "off", "net": "heater" },
        { "op": "on", "ref": "V1" },
        { "op": "on", "port": "in" },
        { "op": "on", "net": "heater" },
        { "op": "prune" },
        { "op": "import", "footprint": own },
        { "op": "unimport", "name": "OWN" },
        { "op": "place", "ref": "R1", "at": [10000, 12000] },
        { "op": "place", "port": "in", "at": [3000, 12000], "side": "back", "rot": 90 },
        { "op": "place", "ref": "R1", "hole": [3, 1], "rot": 270 },
        { "op": "turn", "ref": "R1", "rot": 270 },
        { "op": "flip", "pad": "gnd" },
        { "op": "move", "things": ["R1", "port:in"], "by": [2540, 0] },
        { "op": "align", "things": ["R1", "R2"], "along": "row" },
        { "op": "align", "things": ["R1", "R2"], "along": "column", "at": 12000 },
        { "op": "lock", "things": ["R1"] },
        { "op": "lock", "things": ["R1"], "locked": false },
        { "op": "unplace", "things": ["R1", "pad:gnd"] },
        { "op": "place_all" },
        { "op": "enclosure", "name": "125B" },
        { "op": "enclosure" },
        { "op": "keepout", "name": "heatsink", "area": [0, 0, 20000, 10000], "why": "the heatsink",
          "no_pour": true },
        { "op": "keepout", "name": "heatsink" },
        { "op": "metal", "ref": "RV1", "net": "gnd" },
        { "op": "metal", "ref": "RV1" },
        { "op": "hole", "at": [3000, 3000], "drill": 3200, "plated": true, "clear": 2000 },
        { "op": "hole", "at": [3000, 3000] },
        { "op": "text", "at": [3000, 3000], "text": "IN", "side": "back", "size": 1500, "rot": 90 },
        { "op": "text", "at": [3000, 3000] },
        { "op": "route", "from": "R1.1", "to": "port in" },
        { "op": "route", "from": "R1.1", "to": "port in", "width": 500 },
        { "op": "route", "net": "in", "layer": "front", "points": [[0, 0], [1000, 0]], "width": 300 },
        { "op": "unroute", "net": "in" },
        { "op": "unroute" },
        { "op": "via", "net": "in", "at": [1000, 1000] },
        { "op": "via", "net": "in", "at": [1000, 1000], "drill": 400, "size": 800 },
        { "op": "zone", "net": "gnd", "layer": "back" },
        { "op": "zone", "net": "gnd", "layer": "back", "outline": [[0, 0], [1000, 0], [1000, 1000]] },
        { "op": "unzone", "net": "gnd" },
        { "op": "unzone", "net": "gnd", "layer": "back" },
        { "op": "width", "net": "in", "width": 400 },
        { "op": "width", "class": "supply", "width": 800 },
        { "op": "width", "class": "supply" },
        { "op": "volts", "net": "in", "volts": "6.3", "ac": true },
        { "op": "volts", "net": "in" },
        { "op": "spacing", "name": "a table", "rows": [[150, 1600], [300, 3200]] },
        { "op": "spacing" },
        { "op": "rules", "set": "jlcpcb" },
        { "op": "rules", "also": ["star_ground", "separation"] },
        { "op": "route_all" },
        { "op": "strips", "across": 24, "down": 12 },
        { "op": "strips", "across": 24, "down": 12, "run": "down" },
        { "op": "strips" },
        { "op": "cut", "at": [5, 3] },
        { "op": "cut", "at": [5, 3], "mend": true },
        { "op": "link", "from": [2, 3], "to": [2, 7] },
        { "op": "link", "from": [2, 3], "to": [2, 7], "remove": true },
        { "op": "strip_all" },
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

/// The divider's board with its two resistors and its input placed, the
/// input routed to R1, and the rest left: something of every kind to
/// draw.
fn placed_divider() -> (Circuit, Board) {
    let circuit = divider();
    let (mut board, _) = Board::started(&circuit, &catalogue()).unwrap();
    board.outline = vec![[0, 0], [40_000, 0], [40_000, 30_000], [0, 30_000]];
    for placed in &mut board.parts {
        match (placed.reference.as_deref(), placed.port.as_deref()) {
            (Some("R1"), _) => placed.at = Some([10_000, 10_000]),
            (Some("R2"), _) => {
                placed.at = Some([20_000, 18_000]);
                placed.rot = 90;
            }
            (_, Some("in")) => placed.at = Some([3_000, 10_000]),
            _ => {}
        }
    }
    let read = |value: Value| Board::from_json(&value.to_string()).unwrap();
    let extra = read(json!({
        "format": 1,
        "tracks": [{ "net": "in", "layer": "front", "width": 300,
                     "points": [[3000, 10000], [4920, 10000]] }],
        "vias": [{ "net": "gnd", "at": [30000, 25000], "drill": 400, "size": 800 }],
        "zones": [{ "net": "gnd", "layer": "back",
                    "outline": [[0, 0], [40000, 0], [40000, 30000], [0, 30000]] }],
        "holes": [{ "at": [3000, 3000], "drill": 3200 }],
        "texts": [{ "text": "IN", "at": [3000, 13000], "size": 1000 },
                  { "text": "REV A", "at": [30000, 3000], "size": 1000, "side": "back" }],
    }));
    board.tracks = extra.tracks;
    board.vias = extra.vias;
    board.zones = extra.zones;
    board.holes = extra.holes;
    board.texts = extra.texts;
    assert_eq!(board.problems(), Vec::new());
    (circuit, board)
}

#[test]
fn a_board_is_drawn_in_keyed_pieces_with_what_there_is_to_say_of_each() {
    use daudio_core::board::scene::{Seen, drawing};
    let (circuit, board) = placed_divider();
    let catalogue = catalogue();
    let drawn = drawing(&board, &circuit, &catalogue, Seen::default());
    let keys: Vec<&str> = drawn.items.iter().map(|item| item.key.as_str()).collect();
    // The edge, copper from the far side to the near, what is not placed,
    // parts, the via, the hole, what is still to connect, the words.
    assert_eq!(
        keys,
        [
            "edge",
            "copper:back:gnd",
            "copper:front:in",
            "tray",
            "part:R1",
            "part:R2",
            "port:in",
            "port:out",
            "pad:gnd",
            "via:30000,25000",
            "hole:3000,3000",
            "air:mid",
            "text:0",
            "text:1",
        ]
    );
    assert_eq!(drawn.layers, ["front", "back"]);
    assert_eq!(drawn.of["R1"], "part:R1");
    assert_eq!(drawn.of.len(), 2);

    // Every piece is one group with its key; a pad says its net.
    for item in &drawn.items {
        assert!(
            item.svg.starts_with("<g class=\"pcb ") && item.svg.ends_with("</g>"),
            "{}",
            item.svg
        );
        assert!(
            item.svg.contains(&format!("data-key=\"{}\"", item.key)),
            "{}",
            item.key
        );
        let [l, t, r, b] = item.bounds;
        assert!(l <= r && t <= b, "{}: {:?}", item.key, item.bounds);
    }
    let r1 = &drawn.item("part:R1").unwrap().svg;
    assert!(r1.contains("data-net=\"in\"") && r1.contains("data-net=\"mid\""));
    // R1 lies from 4.92 to 15.08 mm: its pads are 10.16 mm apart.
    assert!(r1.contains("cx=\"4.92\" cy=\"10\"") && r1.contains("cx=\"15.08\" cy=\"10\""));
    // R2 is turned a quarter, counter-clockwise: its first pad is below.
    let r2 = &drawn.item("part:R2").unwrap().svg;
    assert!(r2.contains("cx=\"20\" cy=\"23.08\"") && r2.contains("cx=\"20\" cy=\"12.92\""));
    // What has no place is drawn under the board, and marked.
    let out = drawn.item("port:out").unwrap();
    assert!(out.svg.contains(" unplaced"));
    assert!(out.bounds[1] > 30.0, "{:?}", out.bounds);
    assert!(!r1.contains("unplaced"));

    // What there is to say, lengths in millimetres.
    let rows = |key: &str| -> Vec<String> {
        drawn.about[key]
            .iter()
            .map(|[word, value]| format!("{word}: {value}"))
            .collect()
    };
    assert_eq!(rows("edge"), ["board: 40 mm by 30 mm", "copper: 2 layers"]);
    assert_eq!(
        rows("part:R1"),
        [
            "R1: AXIAL-10.16: a quarter-watt resistor, lying down, its leads 10.16 mm apart",
            "at: 10, 10 mm",
            "side: front",
            "takes: 12.46 mm by 3 mm",
            "pad 1: R1.1 on in",
            "pad 2: R1.2 on mid",
        ]
    );
    assert_eq!(
        rows("copper:front:in"),
        [
            "in: copper on the front",
            "tracks: 1, 1.92 mm in all",
            "width: 0.3 mm"
        ]
    );
    assert_eq!(
        rows("copper:back:gnd"),
        ["gnd: copper on the back", "zones: 1"]
    );
    assert_eq!(
        rows("air:mid"),
        ["mid: 1 connection to make", "R1.2 to R2.1: 13.975 mm"]
    );
    assert_eq!(rows("port:out")[1], "place: not placed yet");
    assert_eq!(
        rows("via:30000,25000"),
        ["via: gnd", "size: 0.8 mm", "drill: 0.4 mm"]
    );

    // What is kept free is drawn with its name, and the enclosure said.
    let mut kept = board.clone();
    kept.enclosure = Some("125B".to_owned());
    kept.keepouts.push(
        serde_json::from_value(json!({
            "name": "heatsink", "area": [20000, 2000, 38000, 9000], "why": "the heatsink"
        }))
        .unwrap(),
    );
    let with = drawing(&kept, &circuit, &catalogue, Seen::default());
    assert_eq!(with.items[1].key, "keepout:heatsink");
    assert!(
        with.items[1]
            .svg
            .contains("x=\"20\" y=\"2\" width=\"18\" height=\"7\"")
    );
    assert_eq!(
        with.about["keepout:heatsink"],
        [
            ["heatsink".to_owned(), "kept free: the heatsink".to_owned()],
            ["area".to_owned(), "18 mm by 7 mm".to_owned()],
            ["at".to_owned(), "20, 2 mm".to_owned()],
        ]
    );
    assert!(
        with.about["edge"][2][1]
            .starts_with("125B: 65.5 by 121.2 by 39.8 mm, a board of 58 by 62 mm")
    );

    // Seen from the back everything is mirrored, the back's copper lies
    // on top, and what is on the front is behind.
    let back = drawing(
        &board,
        &circuit,
        &catalogue,
        Seen {
            back: true,
            layers: None,
        },
    );
    assert!(back.back);
    let position = |key: &str| back.items.iter().position(|item| item.key == key).unwrap();
    assert!(position("copper:front:in") < position("copper:back:gnd"));
    for item in &drawn.items {
        let [l, t, r, b] = item.bounds;
        let other = back.item(&item.key).unwrap().bounds;
        for (got, wanted) in other.iter().zip([-r, t, -l, b]) {
            assert!((got - wanted).abs() < 1e-9, "{}: {other:?}", item.key);
        }
    }
    assert!(back.item("part:R1").unwrap().svg.contains(" behind"));
    // Words on the side that is looked at read the right way round; the
    // others are mirrored, as through the board.
    assert!(!drawn.item("text:0").unwrap().svg.contains("scale(-1 1)"));
    assert!(drawn.item("text:1").unwrap().svg.contains("scale(-1 1)"));
    assert!(back.item("text:0").unwrap().svg.contains("scale(-1 1)"));
    assert!(!back.item("text:1").unwrap().svg.contains("scale(-1 1)"));

    // Only some layers' copper.
    let only = ["back".to_owned()];
    let some = drawing(
        &board,
        &circuit,
        &catalogue,
        Seen {
            back: false,
            layers: Some(&only),
        },
    );
    assert!(some.item("copper:back:gnd").is_some());
    assert!(some.item("copper:front:in").is_none());
    assert!(some.item("part:R1").is_some());

    // Sections of one case are one piece.
    let overdrive = circuit_named("overdrive.json");
    let (started, _) = Board::started(&overdrive, &catalogue).unwrap();
    let drawn = drawing(&started, &overdrive, &catalogue, Seen::default());
    assert_eq!(drawn.of["U1a"], "part:U1");
    assert_eq!(drawn.of["U1b"], "part:U1");
    assert!(drawn.item("part:U1").is_some());
    // Nothing is placed, so nothing is to be connected yet, and all of it
    // is drawn under where the board will be.
    assert!(drawn.items.iter().all(|item| !item.key.starts_with("air:")));
    assert_eq!(
        drawn.about["tray"],
        [["not placed yet".to_owned(), "39 things".to_owned()]]
    );
}

fn circuit_named(name: &str) -> Circuit {
    circuit(name)
}

/// The picture of each reference circuit's board as it starts, and of
/// one with copper on it: the canvas's pieces with the colours written
/// out.
#[test]
fn a_boards_picture_is_its_pieces_with_the_colours_written_out() {
    use daudio_core::board::scene::{STYLE, Seen, Sheet, drawing, picture};
    use daudio_core::scene::{COPPER_NAMES, DARK, PAPER, TitleBlock};
    let catalogue = catalogue();
    let mut boards: Vec<(String, Circuit, Board)> =
        ["booster", "overdrive", "tube-amp", "power-amp"]
            .iter()
            .map(|name| {
                let circuit = circuit(&format!("{name}.json"));
                let (board, _) = Board::started(&circuit, &catalogue).unwrap();
                ((*name).to_owned(), circuit, board)
            })
            .collect();
    let (circuit, board) = placed_divider();
    boards.push(("divider".to_owned(), circuit, board));
    for (name, circuit, board) in &boards {
        let sheet = Sheet {
            seen: Seen::default(),
            palette: PAPER,
            title: None,
        };
        let made = picture(board, circuit, &catalogue, &sheet);
        assert!(!made.svg.contains("var(--"), "{name}");
        assert!(!made.svg.contains("fill:transparent"), "{name}");
        let drawn = drawing(board, circuit, &catalogue, Seen::default());
        for item in &drawn.items {
            assert!(made.svg.contains(&item.svg), "{name}: {}", item.key);
        }
        assert_eq!(
            made.size,
            [
                drawn.bounds[2] - drawn.bounds[0],
                drawn.bounds[3] - drawn.bounds[1]
            ]
        );
        let file = fixtures()
            .join("boards/pictures")
            .join(format!("{name}.svg"));
        if std::env::var_os("DAUDIO_UPDATE_BOARDS").is_some() {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, &made.svg).unwrap();
        }
        assert_eq!(
            made.svg,
            fs::read_to_string(&file).unwrap_or_default(),
            "{name}: the picture is not the one kept; store it again with \
             DAUDIO_UPDATE_BOARDS=1 and look at it"
        );
    }

    // The canvas's colours, and a title block, as a circuit's sheet has.
    let (_, circuit, board) = boards.last().unwrap();
    let block = TitleBlock {
        title: "Divider".to_owned(),
        lines: vec![("project".to_owned(), "tests/divider".to_owned())],
    };
    let dark = picture(
        board,
        circuit,
        &catalogue,
        &Sheet {
            seen: Seen::default(),
            palette: DARK,
            title: Some(&block),
        },
    );
    for wanted in [
        format!("fill=\"{}\"", DARK.paper),
        format!(".pcb.copper{{color:{}}}", DARK.copper[0]),
        format!(".pcb.copper.l-back{{color:{}}}", DARK.copper[5]),
        format!(".pcb .pad{{fill:{}}}", DARK.pad),
        "<text class=\"title\"".to_owned(),
        "tests/divider".to_owned(),
    ] {
        assert!(dark.svg.contains(&wanted), "{wanted}");
    }

    // The colours are the stylesheet's tokens, and the drawing's own
    // defaults for where no page sets them.
    let sheet = include_str!("../../../web/style.css");
    let token = |name: &str| {
        let start = sheet
            .find(&format!("\n  --{name}: "))
            .unwrap_or_else(|| panic!("no token --{name}"));
        let rest = &sheet[start + name.len() + 7..];
        rest[..rest.find(';').unwrap()].to_owned()
    };
    for (layer, colour) in COPPER_NAMES.iter().zip(DARK.copper) {
        assert_eq!(token(&format!("copper-{layer}")), colour);
        assert!(
            STYLE.contains(&format!("var(--copper-{layer},{colour})")),
            "{layer}"
        );
    }
    assert_eq!(token("pad"), DARK.pad);
    assert!(STYLE.contains(&format!("var(--pad,{})", DARK.pad)));
}

/// Operations as a command gives them.
fn ops(value: Value) -> Vec<BoardOp> {
    serde_json::from_value(value).unwrap()
}

/// The issue's own case: the overdrive in a 125B, everything placed at
/// once.
fn overdrive_in_a_125b() -> (Circuit, Board, Vec<String>) {
    let circuit = circuit("overdrive.json");
    let catalogue = catalogue();
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let (board, changes) = board
        .changed_by(
            &ops(json!([
                { "op": "enclosure", "name": "125b" },
                { "op": "place_all" },
            ])),
            &circuit,
            &catalogue,
        )
        .unwrap();
    (circuit, board, changes)
}

/// A board laid out while `POT-16` had its shaft 7.5 mm from its pins has
/// its potentiometers 8.5 mm off their holes: the check says so of each,
/// and moves nothing.
/// A footprint that is held to no maker's sheet is said with what
/// stands on it, and one that is held is not.
#[test]
fn a_board_says_which_of_its_footprints_no_sheet_was_read_for() {
    let (_, mut board, _) = overdrive_in_a_125b();
    assert_eq!(board.unverified(), Vec::<String>::new());
    for placed in &mut board.parts {
        if matches!(placed.reference.as_deref(), Some("R1" | "R2")) {
            "AXIAL-12.7".clone_into(&mut placed.footprint);
        }
    }
    let said = board.unverified();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("AXIAL-12.7 (R1, R2) is ours and not verified, "),
        "{said:?}"
    );
    assert!(
        said[0].ends_with(
            ": hold the part against `daudio board footprints AXIAL-12.7` before the board is \
             ordered"
        ),
        "{said:?}"
    );
}

#[test]
fn a_potentiometer_placed_for_the_figure_before_is_said_and_not_moved() {
    let catalogue = catalogue();
    let (circuit, board, _) = overdrive_in_a_125b();
    let said = |board: &Board| -> Vec<String> {
        board
            .faults(&circuit, &catalogue, None)
            .into_iter()
            .filter(|fault| fault.rule == "panel")
            .map(|fault| fault.text)
            .collect()
    };
    assert_eq!(said(&board), Vec::<String>::new());
    // As it was laid out then: the pins 7.5 mm under each hole.
    let mut before = board.clone();
    for placed in &mut before.parts {
        if placed.footprint == "POT-16" {
            placed.at = placed.at.map(|at| [at[0], at[1] - 8_500]);
        }
    }
    assert_eq!(
        said(&before),
        [
            "RV1 is where it was put while POT-16 had its shaft 7.5 mm from its pins, which no \
             such part has: its shaft is 16 mm from them (Taiwan Alpha, RV16AF-41), 8.5 mm from \
             the hole it was put under. Move it and route it again, or the enclosure's `refit` \
             drills where its shaft is, at 9.6, 2.5 mm",
            "RV2 is where it was put while POT-16 had its shaft 7.5 mm from its pins, which no \
             such part has: its shaft is 16 mm from them (Taiwan Alpha, RV16AF-41), 8.5 mm from \
             the hole it was put under. Move it and route it again, or the enclosure's `refit` \
             drills where its shaft is, at 29, 2.5 mm",
            "RV3 is where it was put while POT-16 had its shaft 7.5 mm from its pins, which no \
             such part has: its shaft is 16 mm from them (Taiwan Alpha, RV16AF-41), 8.5 mm from \
             the hole it was put under. Move it and route it again, or the enclosure's `refit` \
             drills where its shaft is, at 48.3, 2.5 mm",
        ]
    );
    // One that was moved since is the user's own business.
    let mut moved = before.clone();
    for placed in &mut moved.parts {
        if placed.footprint == "POT-16" {
            placed.at = placed.at.map(|at| [at[0] + 1_000, at[1]]);
        }
    }
    assert_eq!(said(&moved), Vec::<String>::new());
}

#[test]
fn place_all_gives_the_overdrive_a_board_in_a_125b_with_nothing_in_anothers_way() {
    use daudio_core::board::scene::{Seen, Sheet, picture};
    use daudio_core::board::{Room, enclosure_named};
    let catalogue = catalogue();
    let (circuit, board, changes) = overdrive_in_a_125b();
    assert_eq!(board.problems(), Vec::new());
    assert_eq!(
        changes,
        [
            "the board is for the 125B: 58 by 62 mm, its controls on the back, 3 across",
            "the controls and lamps are on the back, where they come through the 125B's face: \
             RV1, RV2, RV3",
            "4 pads are for wires at the edges: inputs at the left, outputs at the right, \
             supplies and grounds along the bottom",
            "32 parts are on the front in columns from the left, in the order of the stages",
        ]
    );
    // Everything has a place, on the board, and nothing is in another's
    // way: what is left is only the wiring.
    let left = board.left(&circuit, &catalogue);
    for what in [
        "outline",
        "footprint",
        "pins",
        "gone",
        "place",
        "overlap",
        "keepout",
        "stray",
    ] {
        assert_eq!(kinds(&left, what), Vec::<String>::new(), "{what}");
    }
    assert!(!kinds(&left, "unrouted").is_empty());
    assert!(board.parts.iter().all(|placed| placed.at.is_some()));
    let rooms = board.rooms();
    assert_eq!(rooms.len(), 39);
    for (index, room) in rooms.iter().enumerate() {
        assert!(board.holds(room.yard), "{}", room.name);
        for other in &rooms[index + 1..] {
            assert!(!room.clashes(other, 0), "{} and {}", room.name, other.name);
        }
    }
    let _: &Room = &rooms[0];

    // The controls are on the back, their shafts at the template's holes.
    let template = enclosure_named("125B").unwrap();
    assert_eq!(board.enclosure.as_deref(), Some("125B"));
    assert_eq!(board.extent(), Some([0, 0, 58_000, 62_000]));
    let holes = template.controls(3);
    for (name, hole) in ["RV1", "RV2", "RV3"].iter().zip(&holes) {
        let placed = board
            .parts
            .iter()
            .find(|placed| placed.reference.as_deref() == Some(name))
            .unwrap();
        assert_eq!(placed.side, "back", "{name}");
        let panel = board.footprint(&placed.footprint).unwrap().panel.unwrap();
        assert_eq!(placed.point([panel[0], panel[1]]), Some(*hole), "{name}");
    }
    // Pads for wires are at the edges: the input at the left, the output
    // at the right, the supply and the ground at the bottom.
    let at = |port: &str| {
        board
            .parts
            .iter()
            .find(|placed| {
                placed.port.as_deref() == Some(port) || placed.pad.as_deref() == Some(port)
            })
            .and_then(|placed| placed.at)
            .unwrap()
    };
    assert!(at("in")[0] < 4_000 && at("out")[0] > 54_000);
    assert!(at("9V")[1] > 58_000 && at("gnd")[1] > 58_000);
    // The signal goes one way: the input stage's parts are left of the
    // output stage's.
    let middle = |stage: &str| -> f64 {
        let of: Vec<f64> = devices(&circuit)
            .iter()
            .filter(|device| device.components[0].stage.as_deref() == Some(stage))
            .filter(|device| !device.reference.starts_with("RV"))
            .filter_map(|device| board.placed(daudio_core::board::Key::Part(&device.reference)))
            .filter_map(|placed| placed.at)
            .map(|at| f64::from(at[0]))
            .collect();
        assert!(!of.is_empty(), "{stage}");
        of.iter().sum::<f64>() / of.len() as f64
    };
    let stages: Vec<&str> = circuit
        .stages
        .iter()
        .map(|stage| stage.id.as_str())
        .collect();
    let (first, last) = (stages[0], stages[stages.len() - 1]);
    assert!(middle(first) < middle(last), "{first} {last}");

    // The same again gives the same, and changes nothing.
    let (again, changes) = board
        .changed_by(&ops(json!([{ "op": "place_all" }])), &circuit, &catalogue)
        .unwrap();
    assert_eq!((again, changes), (board.clone(), Vec::new()));

    // Kept, with its picture, to look at.
    let file = fixtures().join("boards/placed/overdrive-125B.json");
    let sheet = Sheet {
        seen: Seen::default(),
        palette: daudio_core::scene::PAPER,
        title: None,
    };
    let made = picture(&board, &circuit, &catalogue, &sheet);
    if std::env::var_os("DAUDIO_UPDATE_BOARDS").is_some() {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, board.to_json()).unwrap();
        fs::write(file.with_extension("svg"), &made.svg).unwrap();
    }
    assert_eq!(
        board.to_json(),
        fs::read_to_string(&file).unwrap_or_default(),
        "the placed board is not the one kept; store it again with DAUDIO_UPDATE_BOARDS=1 and \
         look at its picture"
    );
    assert_eq!(
        made.svg,
        fs::read_to_string(file.with_extension("svg")).unwrap()
    );
}

#[test]
fn things_are_placed_turned_moved_and_locked_one_at_a_time() {
    let circuit = divider();
    let catalogue = catalogue();
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let change = |board: &Board, value: Value| board.changed_by(&ops(value), &circuit, &catalogue);
    let refused = |board: &Board, value: Value| change(board, value).unwrap_err().to_string();
    let at = |board: &Board, reference: &str| {
        board
            .parts
            .iter()
            .find(|placed| placed.reference.as_deref() == Some(reference))
            .map(|placed| (placed.at, placed.side.clone(), placed.rot, placed.locked))
            .unwrap()
    };

    let (board, changes) = change(
        &board,
        json!([
            { "op": "outline", "points": [[0, 0], [40000, 0], [40000, 30000], [0, 30000]] },
            { "op": "place", "ref": "R1", "at": [10000, 10000] },
            { "op": "place", "ref": "R2", "at": [10000, 20000], "side": "back", "rot": 90 },
            { "op": "place", "port": "in", "at": [20000, 5000] },
        ]),
    )
    .unwrap();
    assert_eq!(
        changes[1..],
        [
            "R1 is at 10, 10 mm",
            "R2 is at 10, 20 mm on the back, turned 90°",
            "port in is at 20, 5 mm",
        ]
    );
    assert_eq!(
        at(&board, "R2"),
        (Some([10_000, 20_000]), "back".to_owned(), 90, false)
    );
    // Said again, nothing changes.
    let (same, changes) = change(
        &board,
        json!([{ "op": "place", "ref": "R1", "at": [10000, 10000] }]),
    )
    .unwrap();
    assert_eq!((same, changes), (board.clone(), Vec::new()));

    let (board, changes) = change(
        &board,
        json!([
            { "op": "turn", "ref": "R1", "rot": 270 },
            { "op": "flip", "ref": "R2" },
            { "op": "move", "things": ["R1", "port:in"], "by": [2540, -1270] },
            { "op": "align", "things": ["R1", "R2"], "along": "column" },
            { "op": "lock", "things": ["R1", "R2"] },
        ]),
    )
    .unwrap();
    assert_eq!(
        changes,
        [
            "R1 is turned to 270°",
            "R2 is on the front",
            "2 things are moved by 2.54, -1.27 mm",
            "2 things are in one column, at x 12.54 mm",
            "R1, R2 stay where they are",
        ]
    );
    assert_eq!(
        at(&board, "R1"),
        (Some([12_540, 8_730]), "front".to_owned(), 270, true)
    );
    assert_eq!(at(&board, "R2").0, Some([12_540, 20_000]));
    let (rowed, changes) = change(
        &board,
        json!([{ "op": "align", "things": ["R1", "R2"], "along": "row", "at": 15000 }]),
    )
    .unwrap();
    assert_eq!(changes, ["2 things are in one row, at y 15 mm"]);
    assert_eq!(at(&rowed, "R1").0, Some([12_540, 15_000]));
    // In one row at one place, they take the same room, and that is left
    // to do, not refused.
    let left = rowed.left(&circuit, &catalogue);
    assert_eq!(kinds(&left, "overlap"), ["R1 and R2 take the same room"]);

    // Placing everything leaves what is locked where it is, and puts
    // nothing in its way.
    let (board, _) = change(
        &board,
        json!([{ "op": "place", "ref": "R2", "at": [25000, 20000] }]),
    )
    .unwrap();
    let (placed, changes) = change(&board, json!([{ "op": "place_all" }])).unwrap();
    assert_eq!(at(&placed, "R1"), at(&board, "R1"));
    assert_eq!(at(&placed, "R2"), at(&board, "R2"));
    assert_eq!(
        changes,
        [
            "3 pads are for wires at the edges: inputs at the left, outputs at the right, \
             supplies and grounds along the bottom",
            "2 locked things stay where each was",
        ]
    );
    let left = placed.left(&circuit, &catalogue);
    for what in ["place", "overlap", "keepout"] {
        assert_eq!(kinds(&left, what), Vec::<String>::new(), "{what}");
    }
    let (freed, changes) = change(
        &placed,
        json!([
            { "op": "lock", "things": ["R1"], "locked": false },
            { "op": "unplace", "things": ["R1", "port:out"] },
        ]),
    )
    .unwrap();
    assert_eq!(
        changes,
        ["R1 can be placed again", "R1, port out have no place"]
    );
    assert_eq!(at(&freed, "R1"), (None, "front".to_owned(), 270, false));

    // A keep-out: nothing is placed in it, and what is in it is said.
    let (kept, changes) = change(
        &freed,
        json!([
            { "op": "keepout", "name": "heatsink", "area": [20000, 10000, 2000, 2000],
              "why": "the heatsink" },
            { "op": "lock", "things": ["R2"], "locked": false },
            { "op": "place_all" },
        ]),
    )
    .unwrap();
    assert_eq!(
        changes[0],
        "nothing is to be placed in heatsink: 18 by 8 mm at 2, 2 mm (the heatsink)"
    );
    assert_eq!(kept.keepouts[0].area, [2_000, 2_000, 20_000, 10_000]);
    let left = kept.left(&circuit, &catalogue);
    for what in ["place", "overlap", "keepout"] {
        assert_eq!(kinds(&left, what), Vec::<String>::new(), "{what}");
    }
    let (inside, _) = change(
        &kept,
        json!([{ "op": "place", "ref": "R1", "at": [10000, 6000] }]),
    )
    .unwrap();
    assert_eq!(
        kinds(&inside.left(&circuit, &catalogue), "keepout"),
        ["R1 is in heatsink, where nothing is to be placed (the heatsink)"]
    );
    let (gone, changes) = change(&kept, json!([{ "op": "keepout", "name": "heatsink" }])).unwrap();
    assert_eq!(changes, ["the keep-out heatsink is gone"]);
    assert!(gone.keepouts.is_empty());
    // Over the edge.
    let (over, _) = change(
        &kept,
        json!([{ "op": "place", "ref": "R1", "at": [36000, 20000] }]),
    )
    .unwrap();
    assert_eq!(
        kinds(&over.left(&circuit, &catalogue), "place"),
        ["R1 reaches over the board's edge"]
    );

    // A board too small for its parts: what does not fit is said, and has
    // no place.
    let (small, changes) = change(
        &freed,
        json!([
            { "op": "lock", "things": ["R2"], "locked": false },
            { "op": "outline", "points": [[0, 0], [16000, 0], [16000, 8000], [0, 8000]] },
            { "op": "place_all" },
        ]),
    )
    .unwrap();
    assert_eq!(
        changes.last().unwrap(),
        "2 parts did not fit and have no place: R1, R2; the board is too small, or too much of it \
         is kept free"
    );
    assert_eq!(at(&small, "R2").0, None);
    assert_eq!(
        kinds(&small.left(&circuit, &catalogue), "place"),
        [
            "R1 (AXIAL-10.16) has no place yet",
            "R2 (AXIAL-10.16) has no place yet"
        ]
    );
    // With no outline yet, everything is set out all the same.
    let (bare, _) = Board::started(&circuit, &catalogue).unwrap();
    let (bare, changes) = change(&bare, json!([{ "op": "place_all" }])).unwrap();
    assert!(bare.parts.iter().all(|placed| placed.at.is_some()));
    assert_eq!(
        changes.last().unwrap(),
        "the board has no outline yet: everything is set out in 40 by 30 mm from the corner"
    );

    // An enclosure gives the outline; none takes only the name away.
    let (boxed, changes) = change(&bare, json!([{ "op": "enclosure", "name": "1590b" }])).unwrap();
    assert_eq!(
        changes,
        ["the board is for the 1590B: 53 by 50 mm, its controls on the back, 2 across"]
    );
    assert_eq!(boxed.enclosure.as_deref(), Some("1590B"));
    let (unboxed, changes) = change(&boxed, json!([{ "op": "enclosure" }])).unwrap();
    assert_eq!(
        changes,
        ["the board is for no enclosure (it was for the 1590B)"]
    );
    assert_eq!(unboxed.outline, boxed.outline);

    // What cannot be carried out.
    for (value, wanted) in [
        (
            json!([{ "op": "place", "ref": "R9", "at": [0, 0] }]),
            "R9 is not on the board",
        ),
        (
            json!([{ "op": "place", "ref": "R1", "at": [0, 0], "side": "top" }]),
            "a side is front or back, not `top`",
        ),
        (
            json!([{ "op": "place", "ref": "R1", "at": [0, 0], "rot": 360 }]),
            "a turn is from 0 to 359 degrees",
        ),
        (
            json!([{ "op": "turn", "ref": "R1", "rot": 400 }]),
            "a turn is from 0 to 359 degrees",
        ),
        (
            json!([{ "op": "flip", "port": "aux" }]),
            "port aux is not on the board",
        ),
        (
            json!([{ "op": "move", "things": [], "by": [0, 0] }]),
            "say which things: R1, port:in, pad:gnd",
        ),
        (
            json!([{ "op": "move", "things": ["R1"], "by": [1000, 0] }]),
            "R1 has no place to move from",
        ),
        (
            json!([{ "op": "align", "things": ["R2", "R1"], "along": "row" }]),
            "R1 has no place yet",
        ),
        (
            json!([{ "op": "align", "things": ["R2"], "along": "slant" }]),
            "things are put in a row or a column, not `slant`",
        ),
        (
            json!([{ "op": "lock", "things": ["pad:shield"] }]),
            "pad shield is not on the board",
        ),
        (
            json!([{ "op": "enclosure", "name": "1590Z" }]),
            "there is no enclosure `1590Z`: `daudio board enclosures` lists them",
        ),
        (
            json!([{ "op": "keepout", "name": "tube" }]),
            "there is no keep-out `tube`",
        ),
        (
            json!([{ "op": "keepout", "name": "a b", "area": [0, 0, 10, 10] }]),
            "`a b` is not a name for a keep-out",
        ),
        (
            json!([{ "op": "keepout", "name": "flat", "area": [0, 0, 10, 0] }]),
            "an area is left, top, right, bottom, with room between them",
        ),
    ] {
        let said = refused(&freed, value.clone());
        assert!(said.ends_with(wanted), "{value}: {said}");
    }
}

#[test]
fn route_all_routes_the_booster_and_the_overdrive_and_they_pass_the_check() {
    use daudio_core::board::scene::{Seen, Sheet, picture};
    let catalogue = catalogue();

    // The overdrive, as placed in its 125B.
    let (overdrive, board, _) = overdrive_in_a_125b();
    let (routed, changes) = board
        .changed_by(&ops(json!([{ "op": "route_all" }])), &overdrive, &catalogue)
        .unwrap();
    assert_eq!(
        changes,
        ["62 of 62 connections are routed, in 69 tracks and 7 vias"]
    );
    assert_eq!(routed.problems(), Vec::new());
    assert_eq!(routed.airwires(&overdrive, &catalogue), Vec::new());
    assert_eq!(routed.left(&overdrive, &catalogue), Vec::new());
    assert_eq!(routed.faults(&overdrive, &catalogue, None), Vec::new());
    // Every track is on the front or the back, as wide as its net is to
    // be, and nothing that was there has moved.
    assert_eq!(routed.parts, board.parts);
    for track in &routed.tracks {
        assert!(["front", "back"].contains(&track.layer.as_str()));
        assert_eq!(
            track.width,
            routed.width_of(&overdrive, &track.net),
            "{}",
            track.net
        );
    }
    assert!(routed.tracks.iter().any(|track| track.width == 600));
    assert!(routed.tracks.iter().any(|track| track.width == 300));
    // Again there is nothing to do.
    let (again, changes) = routed
        .changed_by(&ops(json!([{ "op": "route_all" }])), &overdrive, &catalogue)
        .unwrap();
    assert_eq!((again, changes), (routed.clone(), Vec::new()));
    // It passes a maker's rules too.
    for set in ["jlcpcb", "oshpark", "pcbway"] {
        let (held, _) = routed
            .changed_by(
                &ops(json!([{ "op": "rules", "set": set }])),
                &overdrive,
                &catalogue,
            )
            .unwrap();
        assert_eq!(
            held.faults(&overdrive, &catalogue, None),
            Vec::new(),
            "{set}"
        );
    }
    let file = fixtures().join("boards/placed/overdrive-125B-routed.json");
    let sheet = Sheet {
        seen: Seen::default(),
        palette: daudio_core::scene::PAPER,
        title: None,
    };
    let made = picture(&routed, &overdrive, &catalogue, &sheet);
    if std::env::var_os("DAUDIO_UPDATE_BOARDS").is_some() {
        fs::write(&file, routed.to_json()).unwrap();
        fs::write(file.with_extension("svg"), &made.svg).unwrap();
    }
    assert_eq!(
        routed.to_json(),
        fs::read_to_string(&file).unwrap_or_default(),
        "the routed board is not the one kept; store it again with DAUDIO_UPDATE_BOARDS=1 and \
         look at its picture"
    );
    assert_eq!(
        made.svg,
        fs::read_to_string(file.with_extension("svg")).unwrap()
    );

    // The booster, in a 1590B.
    let booster = circuit("booster.json");
    let (board, _) = Board::started(&booster, &catalogue).unwrap();
    let (routed, changes) = board
        .changed_by(
            &ops(json!([
                { "op": "enclosure", "name": "1590B" },
                { "op": "place_all" },
                { "op": "route_all" },
            ])),
            &booster,
            &catalogue,
        )
        .unwrap();
    assert!(
        changes
            .last()
            .unwrap()
            .starts_with("14 of 14 connections are routed"),
        "{changes:?}"
    );
    assert_eq!(routed.left(&booster, &catalogue), Vec::new());
    assert_eq!(routed.faults(&booster, &catalogue, None), Vec::new());
}

#[test]
fn what_breaks_a_rule_is_said_with_its_place() {
    use daudio_core::board::faults_text;
    use daudio_core::results::{OperatingPoint, Reading};
    let catalogue = catalogue();
    let circuit = circuit("booster.json");
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let change = |board: &Board, value: Value| board.changed_by(&ops(value), &circuit, &catalogue);
    let (routed, _) = change(
        &board,
        json!([
            { "op": "enclosure", "name": "1590B" },
            { "op": "place_all" },
            { "op": "route_all" },
        ]),
    )
    .unwrap();
    let rules = |board: &Board| -> Vec<String> {
        board
            .faults(&circuit, &catalogue, None)
            .into_iter()
            .map(|fault| format!("{}: {}", fault.rule, fault.text))
            .collect()
    };
    assert_eq!(rules(&routed), Vec::<String>::new());
    assert_eq!(
        faults_text(&routed.faults(&circuit, &catalogue, None)),
        "the board passes its rules\n"
    );
    let pad = |name: &str| {
        routed
            .pads(&circuit, &catalogue)
            .into_iter()
            .find(|pad| pad.name() == name)
            .unwrap()
    };

    // A track of the supply laid across to a pad of the ground: a short,
    // where it is.
    let (from, to) = (pad("port 9V").at, pad("pad gnd").at);
    let (shorted, changes) = change(
        &routed,
        json!([{ "op": "route", "net": "vcc", "layer": "front", "points": [from, to] }]),
    )
    .unwrap();
    assert_eq!(
        changes,
        ["a track of vcc on the front, 0.6 mm wide, through 2 points"]
    );
    let found = shorted.faults(&circuit, &catalogue, None);
    let short = found
        .iter()
        .find(|fault| fault.rule == "short" && fault.text.contains("pad gnd"))
        .unwrap_or_else(|| panic!("{found:?}"));
    assert_eq!(short.at, Some(to));
    assert_eq!(
        short.text,
        format!(
            "a track of vcc touches pad gnd (net gnd), at {}, {} mm",
            f64::from(to[0]) / 1000.0,
            f64::from(to[1]) / 1000.0
        )
    );

    // A supply's track that is too thin: thinner than the rules allow,
    // thinner than its net is to have, thinner than its current asks.
    let (unrouted, _) = change(&routed, json!([{ "op": "unroute", "net": "vcc" }])).unwrap();
    assert!(!unrouted.airwires(&circuit, &catalogue).is_empty());
    assert!(
        rules(&unrouted)[0].starts_with("unrouted: net vcc has "),
        "{:?}",
        rules(&unrouted)
    );
    let (thin, _) = change(
        &unrouted,
        json!([
            { "op": "route", "from": "port 9V", "to": "R2.1", "width": 200 },
        ]),
    )
    .unwrap();
    let track = thin.tracks.iter().find(|track| track.net == "vcc").unwrap();
    let start = track.points[0];
    let at = format!(
        "{}, {} mm",
        f64::from(start[0]) / 1000.0,
        f64::from(start[1]) / 1000.0
    );
    let widths = |board: &Board, point: Option<&OperatingPoint>| -> Vec<String> {
        board
            .faults(&circuit, &catalogue, point)
            .into_iter()
            .filter(|fault| fault.rule == "width" && fault.about == "vcc")
            .map(|fault| fault.text)
            .collect()
    };
    // Every piece of the way is said, the first where it starts.
    let held = |lines: &[String], text: &str| {
        assert!(!lines.is_empty(), "{text}");
        assert_eq!(lines[0], format!("{text}, at {at}"));
        assert!(lines.iter().all(|line| line.starts_with(text)), "{lines:?}");
    };
    held(
        &widths(&thin, None),
        "a track of vcc is 0.2 mm wide, and the thinnest the rules allow is 0.25 mm",
    );
    // A maker that makes thinner allows it; a width said for the class
    // does not.
    let (finer, _) = change(&thin, json!([{ "op": "rules", "set": "oshpark" }])).unwrap();
    assert_eq!(widths(&finer, None), Vec::<String>::new());
    let (said, changes) = change(
        &finer,
        json!([{ "op": "width", "class": "supply", "width": 500 }]),
    )
    .unwrap();
    assert_eq!(
        changes,
        [
            "the tracks of every supply net are to be 0.5 mm wide; the ones there are stay as they \
          are"
        ]
    );
    held(
        &widths(&said, None),
        "a track of vcc is 0.2 mm wide, and its net is to have 0.5 mm",
    );
    // And the current the run found: 1.5 A through R2 asks more copper
    // than 0.2 mm, by the formula.
    let mut point = OperatingPoint::default();
    point.components.insert(
        "R2".to_owned(),
        Reading {
            current: Some(1.5),
            power: None,
        },
    );
    assert_eq!(daudio_core::board::width_for_current(1.5), 526);
    held(
        &widths(&finer, Some(&point)),
        "a track of vcc is 0.2 mm wide and carries 1.50 A at rest, which asks 0.526 mm",
    );

    // Copper too near other copper, and too near the edge.
    let gnd = pad("pad gnd").at;
    // A tenth of a millimetre between the via's copper and the pad's.
    let off = pad("pad gnd").size[1] / 2 + 400 + 100;
    let (near, _) = change(
        &routed,
        json!([
            { "op": "via", "net": "vcc", "at": [gnd[0], gnd[1] - off] },
            { "op": "via", "net": "vcc", "at": [300, 20000], "drill": 300, "size": 500 },
        ]),
    )
    .unwrap();
    let found = rules(&near);
    assert!(
        found.iter().any(|line| line.starts_with(
            "clearance: pad gnd (net gnd) is 0.1 mm from a via of vcc, and the rules ask 0.25 mm"
        )),
        "{found:?}"
    );
    assert!(found.contains(&"edge: a via of vcc is 0.05 mm from the board's edge, and the rules ask 0.5 mm, at 0.3, 20 mm".to_owned()), "{found:?}");
    assert!(found.contains(&"hole: a via of vcc has a hole of 0.3 mm, and the smallest the rules allow is 0.4 mm, at 0.3, 20 mm".to_owned()), "{found:?}");
    assert!(found.contains(&"ring: a via of vcc has 0.1 mm of copper about its hole, and the rules ask 0.2 mm, at 0.3, 20 mm".to_owned()), "{found:?}");

    // High voltage: two nets 300 V apart at rest ask more room than the
    // clearance.
    let (b, c) = (pad("Q1.b").at, pad("Q1.c").at);
    assert!((b[0] - c[0]).abs() + (b[1] - c[1]).abs() > 0);
    let mut hot = OperatingPoint::default();
    hot.nets.insert("vcc".to_owned(), 300.0);
    hot.nets.insert("in".to_owned(), 0.0);
    let close = change(
        &unrouted,
        json!([
            { "op": "route", "net": "vcc", "layer": "front", "points": [[20000, 30000], [30000, 30000]] },
            { "op": "route", "net": "in", "layer": "front", "points": [[20000, 31000], [30000, 31000]], "width": 300 },
        ]),
    );
    let (close, _) = close.unwrap();
    let found: Vec<String> = close
        .faults(&circuit, &catalogue, Some(&hot))
        .into_iter()
        .filter(|fault| fault.rule == "creepage")
        .map(|fault| fault.text)
        .collect();
    assert!(
        found.contains(
            &"a track of vcc is 0.55 mm from a track of in with 300 V between them at rest, \
              which asks 1.25 mm, at 20, 31 mm"
                .to_owned()
        ),
        "{found:?}"
    );
    // Without the run nothing is known of the voltage, and nothing said.
    assert!(
        !rules(&close)
            .iter()
            .any(|line| line.starts_with("creepage"))
    );
    // A supply beside a signal, when that is asked for.
    let (apart, changes) =
        change(&close, json!([{ "op": "rules", "also": ["separation"] }])).unwrap();
    assert_eq!(changes, ["also asked for: separation"]);
    assert!(
        rules(&apart)
            .iter()
            .any(|line| line.starts_with("separation: ")
                && line.contains("a supply and a signal are to keep 1 mm apart")),
        "{:?}",
        rules(&apart)
    );

    // Star grounding: on the routed board the stages' grounds meet
    // before the star, and that is said; a pour is not a star.
    let (star, _) = change(&routed, json!([{ "op": "rules", "also": ["star_ground"] }])).unwrap();
    let found = rules(&star);
    assert!(
        found.iter().all(|line| line.starts_with("star_ground: ")),
        "{found:?}"
    );
    let (poured, changes) = change(
        &star,
        json!([{ "op": "unroute", "net": "gnd" }, { "op": "zone", "net": "gnd", "layer": "back" }]),
    )
    .unwrap();
    assert_eq!(
        changes.last().unwrap(),
        "the back is poured with gnd, inside 4 corners"
    );
    assert!(
        !poured
            .airwires(&circuit, &catalogue)
            .iter()
            .any(|wire| wire.net == "gnd")
    );
    assert_eq!(rules(&poured).len(), 1, "{:?}", rules(&poured));
    assert!(
        rules(&poured)[0]
            .starts_with("star_ground: gnd is poured on the back: a pour is not a star")
    );
    let (bare, changes) = change(&poured, json!([{ "op": "unzone", "net": "gnd" }])).unwrap();
    assert_eq!(changes, ["1 pour of gnd is gone"]);
    assert!(bare.zones.is_empty());

    // What cannot be carried out.
    let refused = |value: Value| change(&routed, value).unwrap_err().to_string();
    for (value, wanted) in [
        (
            json!([{ "op": "route", "from": "R1.1", "to": "R1.1x" }]),
            "there is no placed pad `R1.1x`",
        ),
        (
            json!([{ "op": "route", "from": "port in", "to": "port out" }]),
            "a track joins pads of one net",
        ),
        (
            json!([{ "op": "route", "from": "port 9V", "to": "R2.1" }]),
            "are joined already",
        ),
        (
            json!([{ "op": "route", "net": "vcc", "points": [[0, 0], [1000, 0]] }]),
            "says its net and its layer",
        ),
        (
            json!([{ "op": "route", "net": "nine", "layer": "front", "points": [[0, 0], [1000, 0]] }]),
            "the circuit has no net `nine`",
        ),
        (
            json!([{ "op": "route", "net": "vcc", "layer": "inner1", "points": [[0, 0], [1000, 0]] }]),
            "`inner1` is not a layer of this board",
        ),
        (
            json!([{ "op": "route" }]),
            "a route is from one pad to another",
        ),
        (
            json!([{ "op": "unroute", "net": "nine" }]),
            "there are no tracks or vias of `nine`",
        ),
        (
            json!([{ "op": "via", "net": "nine", "at": [0, 0] }]),
            "the circuit has no net `nine`",
        ),
        (
            json!([{ "op": "zone", "net": "gnd", "layer": "middle" }]),
            "is not a layer of this board",
        ),
        (
            json!([{ "op": "unzone", "net": "gnd" }]),
            "there is no pour of `gnd`",
        ),
        (
            json!([{ "op": "width", "class": "loud", "width": 500 }]),
            "a class is signal, supply or ground",
        ),
        (
            json!([{ "op": "width", "net": "vcc", "width": 10 }]),
            "a track is from 0.05 to 20 mm wide",
        ),
        (
            json!([{ "op": "width", "width": 500 }]),
            "for a net or for a class",
        ),
        (
            json!([{ "op": "rules", "set": "anyone" }]),
            "there is no rule set `anyone`",
        ),
        (
            json!([{ "op": "rules", "also": ["tidy"] }]),
            "`tidy` is not a rule that can be asked for",
        ),
        (json!([{ "op": "rules" }]), "say the rule `set`"),
    ] {
        let said = refused(value.clone());
        assert!(said.contains(wanted), "{value}: {said}");
    }
    let (bare, _) = Board::started(&circuit, &catalogue).unwrap();
    let said = change(&bare, json!([{ "op": "route_all" }]))
        .unwrap_err()
        .to_string();
    assert!(said.contains("the board has no edge yet"), "{said}");
}

#[test]
fn the_booster_gets_a_stripboard_that_the_check_finds_equal_to_its_circuit() {
    use daudio_core::board::scene::{Seen, Sheet, drawing, picture};
    let catalogue = catalogue();
    let circuit = circuit("booster.json");
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let change = |board: &Board, value: Value| board.changed_by(&ops(value), &circuit, &catalogue);
    let (laid, changes) = change(&board, json!([{ "op": "strip_all" }])).unwrap();
    assert_eq!(
        changes,
        [
            "RV1 is off the board, on wires: WIRE-3 in place of POT-16",
            "SW1 is off the board, on wires: WIRE-3 in place of TOGGLE-3",
            "12 things are laid out on a stripboard of 9 holes by 8, with 4 cuts and 3 links",
        ]
    );
    // Sound, with nothing left to do and nothing against the check:
    // every net is one conductor and no conductor holds two nets.
    assert_eq!(laid.problems(), Vec::new());
    assert_eq!(laid.left(&circuit, &catalogue), Vec::new());
    assert_eq!(laid.faults(&circuit, &catalogue, None), Vec::new());
    let strips = laid.strips.clone().unwrap();
    assert_eq!(
        (strips.across, strips.down, strips.run.as_str()),
        (9, 8, "across")
    );
    assert_eq!(
        laid.outline,
        [[0, 0], [22_860, 0], [22_860, 20_320], [0, 20_320]]
    );
    assert!(laid.tracks.is_empty() && laid.vias.is_empty() && laid.zones.is_empty());
    // Worked out apart from the layout: each lead's conductor, by net.
    let pads = laid.pads(&circuit, &catalogue);
    assert_eq!(pads.len(), 23);
    let mut of_net: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut of_conductor: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut holes = BTreeSet::new();
    for pad in &pads {
        let hole = strips
            .hole_of(pad.at)
            .unwrap_or_else(|| panic!("{}", pad.name()));
        assert!(holes.insert(hole), "{}", pad.name());
        assert!(!strips.cuts.contains(&hole));
        let conductor = strips.conductor(hole).unwrap();
        // A lead on nothing (the switch's spare) is on a strip of its
        // own.
        let net = pad
            .net
            .clone()
            .unwrap_or_else(|| format!("nothing, {}", pad.name()));
        of_net.entry(net.clone()).or_default().insert(conductor);
        of_conductor.entry(conductor).or_default().insert(net);
    }
    assert_eq!(
        of_net
            .keys()
            .filter(|net| !net.starts_with("nothing"))
            .count(),
        8
    );
    assert!(
        of_net.values().all(|conductors| conductors.len() == 1),
        "{of_net:?}"
    );
    assert!(
        of_conductor.values().all(|nets| nets.len() == 1),
        "{of_conductor:?}"
    );
    // The same again changes nothing.
    let (again, changes) = change(&laid, json!([{ "op": "strip_all" }])).unwrap();
    assert_eq!((again, changes), (laid.clone(), Vec::new()));

    // The list a builder works from.
    let list = laid.strips_text(&circuit, &catalogue).unwrap();
    assert!(
        list.starts_with(
            "stripboard, 9 holes across and 8 down, the strips running across; holes are \
             counted from the top left, seen from the parts' side\ncuts (4) "
        ),
        "{list}"
    );
    assert!(list.contains("\nlinks (3) "), "{list}");
    assert!(list.contains("\n  Q1: 1 in "), "{list}");
    assert_eq!(board.strips_text(&circuit, &catalogue), None);

    // Drawn from both sides: the strips and the cuts are on the back,
    // the links on the parts' side.
    let front = drawing(&laid, &circuit, &catalogue, Seen::default());
    let keys: Vec<&str> = front.items.iter().map(|item| item.key.as_str()).collect();
    assert_eq!(keys[..2], ["edge", "strips"]);
    assert_eq!(keys.iter().filter(|key| key.starts_with("cut:")).count(), 4);
    assert_eq!(
        keys.iter().filter(|key| key.starts_with("link:")).count(),
        3
    );
    assert!(!keys.iter().any(|key| key.starts_with("air:")));
    assert_eq!(front.items[1].svg.matches("class=\"strip\"").count(), 8);
    assert_eq!(front.items[1].svg.matches("class=\"bore\"").count(), 72);
    assert_eq!(
        front.about["strips"],
        [
            [
                "strips".to_owned(),
                "running across, on the back".to_owned()
            ],
            [
                "holes".to_owned(),
                "9 across, 8 down, 2.54 mm apart".to_owned()
            ],
            ["cuts".to_owned(), "4".to_owned()],
            ["links".to_owned(), "3".to_owned()],
        ]
    );
    let back = drawing(
        &laid,
        &circuit,
        &catalogue,
        Seen {
            back: true,
            layers: None,
        },
    );
    assert!(
        back.items[1].svg.contains("x=\"-22.606\""),
        "{}",
        &back.items[1].svg[..200]
    );
    let file = fixtures().join("boards/placed/booster-stripboard.json");
    for (seen, name) in [
        (Seen::default(), "svg"),
        (
            Seen {
                back: true,
                layers: None,
            },
            "back.svg",
        ),
    ] {
        let sheet = Sheet {
            seen,
            palette: daudio_core::scene::PAPER,
            title: None,
        };
        let made = picture(&laid, &circuit, &catalogue, &sheet);
        if std::env::var_os("DAUDIO_UPDATE_BOARDS").is_some() {
            fs::write(&file, laid.to_json()).unwrap();
            fs::write(file.with_extension(name), &made.svg).unwrap();
        }
        assert_eq!(
            made.svg,
            fs::read_to_string(file.with_extension(name)).unwrap()
        );
    }
    assert_eq!(
        laid.to_json(),
        fs::read_to_string(&file).unwrap(),
        "the stripboard is not the one kept; store it again with DAUDIO_UPDATE_BOARDS=1 and \
         look at its pictures"
    );
    assert_eq!(Board::from_json(&laid.to_json()).unwrap(), laid);
}

#[test]
fn a_stripboard_is_made_by_hand_and_held_to_its_circuit() {
    let catalogue = catalogue();
    let circuit = divider();
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let change = |board: &Board, value: Value| board.changed_by(&ops(value), &circuit, &catalogue);
    let found = |board: &Board| -> Vec<String> {
        board
            .faults(&circuit, &catalogue, None)
            .into_iter()
            .map(|fault| format!("{}: {}", fault.rule, fault.text))
            .collect()
    };
    // The divider: in - R1 - out - R2 - gnd. Strips across; both
    // resistors upright in one column would share no strip, so R1 goes
    // from row 1 to row 5 and R2 from row 5 to row 9.
    let (made, changes) = change(
        &board,
        json!([
            { "op": "strips", "across": 6, "down": 9 },
            { "op": "place", "ref": "R1", "hole": [3, 1], "rot": 270 },
            { "op": "place", "ref": "R2", "hole": [4, 5], "rot": 270 },
            { "op": "place", "port": "in", "hole": [1, 1] },
            { "op": "place", "port": "out", "hole": [1, 5] },
            { "op": "place", "pad": "gnd", "hole": [1, 9] },
        ]),
    )
    .unwrap();
    assert_eq!(
        changes[0],
        "the board is a stripboard of 6 holes across and 9 down, its strips running across"
    );
    assert_eq!(made.problems(), Vec::new());
    let list = made.strips_text(&circuit, &catalogue).unwrap();
    assert!(
        list.contains("  R1: 1 in 3,1, 2 in 3,5\n  R2: 1 in 4,5, 2 in 4,9\n"),
        "{list}"
    );
    assert_eq!(made.left(&circuit, &catalogue), Vec::new());
    assert_eq!(found(&made), Vec::<String>::new());

    // A cut between the port and the resistor parts the net, and the
    // check says so; a link over the cut mends it.
    let (cut, changes) = change(&made, json!([{ "op": "cut", "at": [2, 5] }])).unwrap();
    assert_eq!(changes, ["the strip is cut at hole 2,5"]);
    assert_eq!(
        found(&cut),
        ["unrouted: net mid has 1 connection not made, the first, at 1.27, 11.43 mm"]
    );
    assert_eq!(kinds(&cut.left(&circuit, &catalogue), "unrouted").len(), 1);
    let (linked, changes) = change(
        &cut,
        json!([{ "op": "link", "from": [1, 4], "to": [5, 5] }, { "op": "link", "from": [1, 4], "to": [1, 5] }]),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        changes,
        ["a link from hole 1,4 to 5,5", "a link from hole 1,4 to 1,5"]
    );
    // The second link ends where the port's lead is, and that is said;
    // the net is whole again all the same.
    assert_eq!(
        found(&linked),
        ["strip: a link ends in hole 1,5, where port out is, at 1.27, 11.43 mm"]
    );
    let (mended, changes) = change(
        &linked,
        json!([
            { "op": "link", "from": [1, 5], "to": [1, 4], "remove": true },
            { "op": "link", "from": [5, 5], "to": [1, 4], "remove": true },
            { "op": "cut", "at": [2, 5], "mend": true },
        ]),
    )
    .unwrap();
    assert_eq!(
        changes.last().unwrap(),
        "the strip is whole again at hole 2,5"
    );
    assert_eq!(mended, made);

    // Two nets on one strip are a short, said where.
    let (short, _) = change(&made, json!([{ "op": "place", "port": "in", "hole": [1, 5] }, { "op": "place", "port": "out", "hole": [2, 1] }])).unwrap();
    let said = found(&short);
    assert!(
        said.iter()
            .any(|line| line.starts_with("short: ") && line.contains("is on the same strip as")),
        "{said:?}"
    );
    // A lead in a cut hole, two leads in one hole, a lead in no hole.
    let (bad, _) = change(
        &made,
        json!([
            { "op": "cut", "at": [1, 9] },
            { "op": "place", "port": "out", "hole": [3, 5] },
            { "op": "place", "port": "in", "at": [2540, 1270] },
        ]),
    )
    .unwrap();
    let said = found(&bad);
    for wanted in [
        "strip: pad gnd is in hole 1,9, where the strip is cut, at 1.27, 21.59 mm",
        "strip: R1.2 and port out are in one hole, 3,5, at 6.35, 11.43 mm",
        "strip: port in is in no hole of the board, at 2.54, 1.27 mm",
    ] {
        assert!(said.contains(&wanted.to_owned()), "{wanted}: {said:?}");
    }

    // Strips running down; and back to a printed board.
    let (down, changes) = change(
        &made,
        json!([{ "op": "strips", "across": 6, "down": 9, "run": "down" }]),
    )
    .unwrap();
    assert_eq!(
        changes,
        ["the board is a stripboard of 6 holes across and 9 down, its strips running down"]
    );
    // Now each resistor's two leads are on one strip: shorts.
    assert!(found(&down).iter().any(|line| line.starts_with("short: ")));
    let (printed, changes) = change(&made, json!([{ "op": "strips" }])).unwrap();
    assert_eq!(
        changes,
        ["the board is a printed board again; its cuts and links are gone"]
    );
    assert!(printed.strips.is_none());

    // What cannot be carried out.
    for (value, wanted) in [
        (
            json!([{ "op": "strips", "across": 1, "down": 9 }]),
            "a stripboard is from 2 to 200 holes",
        ),
        (
            json!([{ "op": "strips", "across": 6 }]),
            "holes across and down, both",
        ),
        (
            json!([{ "op": "strips", "across": 6, "down": 9, "run": "round" }]),
            "strips run across or down, not `round`",
        ),
        (
            json!([{ "op": "cut", "at": [7, 1] }]),
            "the board has no hole 7,1: it is 6 across and 9 down",
        ),
        (
            json!([{ "op": "cut", "at": [2, 2], "mend": true }]),
            "there is no cut at hole 2,2",
        ),
        (
            json!([{ "op": "link", "from": [1, 1], "to": [1, 1] }]),
            "a link goes from one hole to another",
        ),
        (
            json!([{ "op": "link", "from": [1, 1], "to": [1, 10] }]),
            "the board has no hole 1,10",
        ),
        (
            json!([{ "op": "link", "from": [1, 1], "to": [1, 2], "remove": true }]),
            "there is no link from hole 1,1 to 1,2",
        ),
        (
            json!([{ "op": "place", "ref": "R1", "hole": [9, 9] }]),
            "the board has no hole 9,9",
        ),
        (
            json!([{ "op": "place", "ref": "R1" }]),
            "`at` a point or in a `hole`",
        ),
        (
            json!([{ "op": "route_all" }]),
            "a stripboard has no tracks to route",
        ),
        (json!([{ "op": "place_all" }]), "`strip_all` lays it out"),
        (
            json!([{ "op": "enclosure", "name": "125B" }]),
            "it takes no enclosure",
        ),
        (
            json!([{ "op": "via", "net": "in", "at": [0, 0] }]),
            "a stripboard has no tracks, vias or pours",
        ),
    ] {
        let said = change(&made, value.clone()).unwrap_err().to_string();
        assert!(said.contains(wanted), "{value}: {said}");
    }
    for (value, wanted) in [
        (
            json!([{ "op": "cut", "at": [1, 1] }]),
            "only a stripboard has strips to cut",
        ),
        (
            json!([{ "op": "link", "from": [1, 1], "to": [1, 2] }]),
            "only a stripboard has links",
        ),
        (
            json!([{ "op": "place", "ref": "R1", "hole": [1, 1] }]),
            "only a stripboard has holes to place by",
        ),
    ] {
        let said = change(&board, value.clone()).unwrap_err().to_string();
        assert!(said.contains(wanted), "{value}: {said}");
    }
    let (locked, _) = change(&board, json!([{ "op": "lock", "things": ["R1"] }])).unwrap();
    let said = change(&locked, json!([{ "op": "strip_all" }]))
        .unwrap_err()
        .to_string();
    assert!(said.contains("R1 is locked"), "{said}");
}

/// A footprint smaller than the body its part's record states is said,
/// with what would take it: one given by hand, and the largest of its
/// kind where the body is larger than any that comes with the app.
#[test]
fn a_footprint_smaller_than_its_parts_stated_body_is_said() {
    let part = |id: &str, kind: &str, package: &str| -> Part {
        serde_json::from_value(json!({
            "id": id, "manufacturer": "any", "number": "made up", "kind": kind,
            "params": { "package": package },
        }))
        .unwrap()
    };
    let catalogue = vec![
        part("FILM-A", "capacitor", "axial 26 x 10 mm"),
        part("CAN-A", "capacitor_polarized", "radial 16x31.5"),
        part("CAN-B", "capacitor_polarized", "axial 60 x 30 mm"),
        part("RES-A", "resistor", "axial 11.5 x 4.5 mm"),
        part("RES-B", "resistor", "axial"),
    ];
    let circuit = Circuit::from_json(
        &json!({
            "format": 1,
            "components": [
                { "ref": "C1", "kind": "capacitor", "value": "100n", "part": "FILM-A",
                  "pins": { "1": "in", "2": "a" } },
                { "ref": "C2", "kind": "capacitor_polarized", "value": "47u", "part": "CAN-A",
                  "pins": { "+": "a", "-": "gnd" } },
                { "ref": "C3", "kind": "capacitor_polarized", "value": "220u", "part": "CAN-B",
                  "pins": { "+": "a", "-": "gnd" } },
                { "ref": "R1", "kind": "resistor", "value": "100k", "part": "RES-A",
                  "pins": { "1": "a", "2": "gnd" } },
                { "ref": "R2", "kind": "resistor", "value": "100k", "part": "RES-B",
                  "pins": { "1": "a", "2": "gnd" } },
            ],
            "nets": [{ "name": "gnd", "class": "ground" }],
            "ports": [
                { "name": "in", "kind": "input", "net": "in", "source": { "kind": "ideal" } },
                { "name": "out", "kind": "output", "net": "a",
                  "load": { "kind": "resistive", "resistance": "1M" } },
            ],
        })
        .to_string(),
    )
    .unwrap();
    let bodies = |board: &Board| -> Vec<String> {
        board
            .faults(&circuit, &catalogue, None)
            .into_iter()
            .filter(|fault| fault.rule == "body")
            .map(|fault| fault.text)
            .collect()
    };
    // Filled, each has the footprint its body asks for; the one whose
    // body is larger than any here has the largest, and that is said.
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let largest = "C3 has the footprint AXIAL-POLAR-50x26, which is made for a body of 50 by \
                   26 mm, and its part CAN-B states a body of 60 by 30 mm (`axial 60 x 30 mm`): \
                   no footprint that comes with the app takes it, so it needs one of its own";
    assert_eq!(bodies(&board), [largest]);
    // Given smaller ones by hand. A package that states no body (R2's
    // `axial`) asks nothing.
    let change = |given: Value| {
        let ops: Vec<BoardOp> = serde_json::from_value(given).unwrap();
        board.changed_by(&ops, &circuit, &catalogue).unwrap().0
    };
    let by_hand = change(json!([
        { "op": "footprint", "ref": "C1", "footprint": "AXIAL-FILM-19x8" },
        { "op": "footprint", "ref": "C2", "footprint": "RADIAL-10" },
        { "op": "footprint", "ref": "R1", "footprint": "AXIAL-10.16" },
        { "op": "footprint", "ref": "R2", "footprint": "AXIAL-7.62" },
    ]));
    assert_eq!(
        bodies(&by_hand),
        [
            "C1 has the footprint AXIAL-FILM-19x8, which is made for a body of 19 by 8 mm, and \
             its part FILM-A states a body of 26 by 10 mm (`axial 26 x 10 mm`): AXIAL-FILM-26x10 \
             takes it",
            "C2 has the footprint RADIAL-10, which is made for a can 10 mm across, and its part \
             CAN-A states a can 16 mm across (`radial 16x31.5`): RADIAL-16 takes it",
            largest,
            "R1 has the footprint AXIAL-10.16, which is made for a body of 6.5 by 2.5 mm, and \
             its part RES-A states a body of 11.5 by 4.5 mm (`axial 11.5 x 4.5 mm`): AXIAL-15.24 \
             takes it",
        ]
    );
    // A footprint that is not sized by a body is held by its courtyard,
    // which a body must at least be inside. One of another family that
    // takes the body is no fault, and neither are pads for the wires of
    // a part that is off the board.
    let other = change(json!([
        { "op": "footprint", "ref": "C1", "footprint": "WIRE-2" },
        { "op": "footprint", "ref": "C2", "footprint": "BOX-7.5" },
        { "op": "footprint", "ref": "R1", "footprint": "AXIAL-FILM-13x6" },
    ]));
    assert_eq!(
        bodies(&other),
        [
            "C2 has the footprint BOX-7.5, whose courtyard has room for a can 5 mm across at \
             most, and its part CAN-A states a can 16 mm across (`radial 16x31.5`): RADIAL-16 \
             takes it",
            largest,
        ]
    );
}
