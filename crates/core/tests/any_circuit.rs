//! Awkward circuits, made by hand to be unlike the reference circuits:
//! one part, forty controls, no input at all, supplies under the ground
//! and far over it, nets and ports called nothing ours are called.
//! Nothing in the product may be tuned to the circuits we have, since a
//! user's circuit can be any circuit (`AGENTS.md`): each of these goes
//! through everything that is derived from a circuit (its checks, its
//! netlist, its drawing laid out, its board placed and routed, its box,
//! its plan), and what each of those says of it is held here.
//!
//! The generated ones, held to ngspice, are
//! `crates/server/tests/any_circuit.rs`.

use daudio_core::board::{Board, BoardOp};
use daudio_core::bom::{Kept, derive as bill};
use daudio_core::build::{Choices, Inputs, Plan, derive};
use daudio_core::circuit::{Circuit, CircuitOp};
use daudio_core::enclosure::{Check, Enclosure, EnclosureOp};
use daudio_core::layout::lint;
use daudio_core::models::Library;
use daudio_core::netlist::{Options, netlist};
use daudio_core::parts::{self, Part};
use daudio_core::results::{OperatingPoint, Reading};
use daudio_core::scene::{PAPER, Sheet, picture};
use serde_json::{Value, json};

mod read;

/// A circuit of these parts and ports, with a ground called `com`. No
/// part has a place: laying it out is the product's.
fn circuit(name: &str, components: Value, nets: &[(&str, &str)], more: Value) -> Circuit {
    let mut whole = json!({
        "format": 1,
        "name": name,
        "components": components,
        "nets": nets
            .iter()
            .map(|(name, class)| json!({"name": name, "class": class}))
            .collect::<Vec<_>>(),
    });
    for (key, value) in more.as_object().unwrap() {
        whole[key] = value.clone();
    }
    for (at, part) in whole["components"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        part["at"] = json!([10 * (at / 8) as i64, 10 * (at % 8) as i64]);
    }
    let circuit = Circuit::from_json(&whole.to_string()).unwrap();
    assert_eq!(
        circuit
            .problems()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        Vec::<String>::new(),
        "{name}"
    );
    circuit
}

/// One resistor from the input to the ground, and the output where the
/// input is.
fn one_part() -> Circuit {
    circuit(
        "One part",
        json!([{"ref": "R1", "kind": "resistor", "value": "10k", "pins": {"1": "sig", "2": "com"}}]),
        &[("sig", "signal"), ("com", "ground")],
        json!({"ports": [
            {"name": "from", "kind": "input", "net": "sig", "at": [-10, 0],
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "to", "kind": "output", "net": "sig", "at": [-10, 10],
             "load": {"kind": "resistive", "resistance": "100k"}},
        ]}),
    )
}

/// Forty potentiometers, each the divider of the one before.
fn forty_controls() -> Circuit {
    let mut parts = Vec::new();
    let mut controls = Vec::new();
    let mut nets = vec![("com".to_owned(), "ground"), ("n0".to_owned(), "signal")];
    for at in 0..40 {
        parts.push(json!({
            "ref": format!("RV{}", at + 1), "kind": "potentiometer", "value": "100k lin",
            "pins": {"1": "com", "2": format!("n{}", at + 1), "3": format!("n{at}")},
        }));
        controls.push(json!({
            "ref": format!("RV{}", at + 1), "name": format!("Band {}", at + 1), "setting": 0.5,
        }));
        nets.push((format!("n{}", at + 1), "signal"));
    }
    let nets: Vec<(&str, &str)> = nets
        .iter()
        .map(|(name, class)| (name.as_str(), *class))
        .collect();
    circuit(
        "Forty controls",
        json!(parts),
        &nets,
        json!({"controls": controls, "ports": [
            {"name": "from", "kind": "input", "net": "n0", "at": [-10, 0],
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "to", "kind": "output", "net": "n40", "at": [-10, 10],
             "load": {"kind": "resistive", "resistance": "1M"}},
        ]}),
    )
}

/// No input: two supplies, one 12 V under the ground and one 48 V over
/// it, a ladder of resistors between them and two outputs on it.
fn no_input() -> Circuit {
    circuit(
        "No input",
        json!([
            {"ref": "R1", "kind": "resistor", "value": "10k", "pins": {"1": "under", "2": "a"}},
            {"ref": "R2", "kind": "resistor", "value": "4.7k", "pins": {"1": "a", "2": "b"}},
            {"ref": "R3", "kind": "resistor", "value": "22k", "pins": {"1": "b", "2": "com"}},
            {"ref": "R4", "kind": "resistor", "value": "100k", "pins": {"1": "over", "2": "b"}},
        ]),
        &[
            ("com", "ground"),
            ("a", "signal"),
            ("b", "signal"),
            ("under", "supply"),
            ("over", "supply"),
        ],
        json!({"ports": [
            {"name": "left", "kind": "output", "net": "a", "at": [-10, 0],
             "load": {"kind": "resistive", "resistance": "100k"}},
            {"name": "right", "kind": "output", "net": "b", "at": [-10, 10],
             "load": {"kind": "resistive", "resistance": "100k"}},
            {"name": "minus12", "kind": "supply", "net": "under", "voltage": "-12", "at": [-10, 20]},
            {"name": "phantom", "kind": "supply", "net": "over", "voltage": "48", "at": [-10, 30]},
        ]}),
    )
}

/// Everything that is derived from a circuit, for one in a standard
/// box.
struct Through {
    circuit: Circuit,
    netlist: String,
    board: Board,
    boxed: Enclosure,
    check: Check,
    plan: Plan,
}

fn through(circuit: &Circuit, box_name: &str) -> Through {
    let catalogue: Vec<Part> = parts::seed();
    let name = circuit.name.clone();
    let made = netlist(circuit, Library::generic(), Options::default())
        .unwrap_or_else(|said| panic!("{name}: {said:?}"));
    // Laid out by the product, both ways, and drawn.
    let ops: Vec<CircuitOp> = serde_json::from_value(json!([
        {"op": "tidy"},
        {"op": "tidy", "sheet": "single"},
    ]))
    .unwrap();
    let (tidied, _) = circuit
        .changed_by(&ops)
        .unwrap_or_else(|said| panic!("{name}: {said:?}"));
    assert_eq!(
        tidied.problems().len(),
        0,
        "{name}: {:?}",
        tidied.problems()
    );
    // The same circuit: laying out changes no part and no net's pins.
    assert_eq!(
        netlist(&tidied, Library::generic(), Options::default())
            .unwrap()
            .text,
        made.text,
        "{name}"
    );
    let sheet = Sheet {
        stage: None,
        palette: PAPER,
        title: None,
    };
    let drawn = picture(&tidied, &sheet).unwrap_or_else(|said| panic!("{name}: {said}"));
    for part in &tidied.components {
        assert!(
            drawn.svg.contains(&format!(">{}<", part.reference)),
            "{name}: {} is not in the drawing",
            part.reference
        );
    }
    // A board for the box, placed and routed: what is left is said.
    let ops: Vec<BoardOp> = serde_json::from_value(json!([
        {"op": "enclosure", "name": box_name},
        {"op": "place_all"},
        {"op": "route_all"},
    ]))
    .unwrap();
    let (board, _) = Board::started(&tidied, &catalogue)
        .and_then(|(board, _)| board.changed_by(&ops, &tidied, &catalogue))
        .unwrap_or_else(|said| panic!("{name}: {said:?}"));
    let _ = board.left(&tidied, &catalogue);
    let _ = board.faults(&tidied, &catalogue, None);
    // Its box.
    let ops: Vec<EnclosureOp> = serde_json::from_value(json!([
        {"op": "box", "name": box_name},
        {"op": "material", "id": "AL-DIECAST", "finish": "powder"},
        {"op": "place_all"},
    ]))
    .unwrap();
    let boxed = ops.iter().fold(Enclosure::new(), |now, op| {
        now.changed_by(&tidied, Some(&board), &catalogue, op)
            .unwrap_or_else(|said| panic!("{name}, {op:?}: {said}"))
            .0
    });
    let check = boxed.check(&tidied, Some(&board), &catalogue);
    // And the plan of building it.
    let bom = bill(&tidied, &catalogue, &Kept::default(), None);
    let plan = derive(&Inputs {
        name: "any",
        circuit: &tidied,
        catalogue: &catalogue,
        board: Some(&board),
        enclosure: Some(&boxed),
        bom: &bom,
        buying: Err("no region is set"),
        point: None,
        supplies: &[],
        heat: None,
        targets: 0,
        verdicts: None,
        refs: &[],
        choices: &Choices::default(),
        of: "any",
    });
    // Every part is in one step of the assembly.
    let fitted: Vec<&String> = plan
        .assembly
        .iter()
        .flat_map(|step| &step.parts)
        .map(|part| &part.reference)
        .collect();
    for part in &tidied.components {
        assert_eq!(
            fitted.iter().filter(|one| **one == &part.reference).count(),
            1,
            "{name}: {} in the assembly",
            part.reference
        );
    }
    Through {
        circuit: tidied,
        netlist: made.text,
        board,
        boxed,
        check,
        plan,
    }
}

fn items<'a>(boxed: &'a Enclosure, kind: &str) -> Vec<&'a str> {
    boxed
        .items
        .iter()
        .filter(|item| item.kind == kind)
        .map(|item| item.what.as_str())
        .collect()
}

#[test]
fn a_circuit_of_one_part_goes_through_everything() {
    let made = through(&one_part(), "125B");
    assert!(made.netlist.contains("R1 sig 0 1e4\n"), "{}", made.netlist);
    assert!(lint(&made.circuit).is_empty(), "{:?}", lint(&made.circuit));
    // One input and one output: a bypass goes between them.
    assert_eq!(items(&made.boxed, "jack"), ["from", "to"]);
    assert_eq!(items(&made.boxed, "footswitch"), ["footswitch"]);
    assert!(made.check.faults.is_empty(), "{:?}", made.check.faults);
    let ends: Vec<String> = made
        .plan
        .wiring
        .iter()
        .map(|wire| format!("{} | {}", wire.from, wire.to))
        .collect();
    // No supply: nothing is wired to one, and the lamp says that it has
    // none to be lit from.
    assert!(!ends.iter().any(|end| end.contains("socket")), "{ends:?}");
    assert!(
        ends.iter().any(|end| end.contains("the board's pad com")),
        "{ends:?}"
    );
    let _ = made.board;
}

#[test]
fn forty_controls_are_all_placed_and_what_is_in_the_way_is_said() {
    let made = through(&forty_controls(), "1590DD");
    assert_eq!(made.circuit.controls.len(), 40);
    // Every control is on the box once, and what forty of them do to
    // one another on a face made for a few is said, each by its name.
    assert_eq!(items(&made.boxed, "control").len(), 40);
    let said = [made.check.faults.clone(), made.check.left.clone()].concat();
    assert!(
        !said.is_empty(),
        "forty controls on one face, and nothing said"
    );
    for line in &said {
        assert!(!line.contains("NaN") && !line.is_empty(), "{line}");
    }
    // The netlist has both halves of each.
    assert_eq!(
        made.netlist.matches("\nRV").count() + made.netlist.matches("\nR_RV").count(),
        80,
        "{}",
        made.netlist
    );
}

/// Switched on, each supply is at nothing where a run starts and at its
/// own voltage a moment later, whichever side of the ground it is; as a
/// netlist is otherwise made, it is at its voltage throughout. Nothing
/// else of the netlist differs.
#[test]
fn supplies_switched_on_start_at_nothing_either_side_of_the_ground() {
    let circuit = no_input();
    let made = |switched_on| {
        netlist(
            &circuit,
            Library::generic(),
            Options {
                switched_on,
                ..Options::default()
            },
        )
        .unwrap()
        .text
    };
    let (at_rest, started) = (made(None), made(Some(1e-6)));
    let differing: Vec<(&str, &str)> = at_rest
        .lines()
        .zip(started.lines())
        .filter(|(rest, start)| rest != start)
        .collect();
    assert_eq!(
        differing,
        [
            (
                "V_minus12 under 0 DC -1.2e1",
                "V_minus12 under 0 PWL(0 0 1e-6 -1.2e1)"
            ),
            (
                "V_phantom over 0 DC 4.8e1",
                "V_phantom over 0 PWL(0 0 1e-6 4.8e1)"
            ),
        ]
    );
    assert_eq!(at_rest.lines().count(), started.lines().count());
}

#[test]
fn a_circuit_with_no_input_and_supplies_either_side_of_the_ground_goes_through_everything() {
    // Four things through the end of a small box have no room there,
    // and the check says which, by name; in a wide one they have.
    let small = through(&no_input(), "125B");
    assert!(
        small
            .check
            .faults
            .iter()
            .any(|fault| fault.contains("phantom") || fault.contains("minus12")),
        "{:?}",
        small.check.faults
    );
    let made = through(&no_input(), "1590DD");
    assert!(lint(&made.circuit).is_empty(), "{:?}", lint(&made.circuit));
    // Two outputs and no input: nothing for a bypass to go between, so
    // no footswitch and no lamp of one; each output has its jack and
    // each supply its socket, inside the panel they are on.
    assert_eq!(items(&made.boxed, "jack"), ["left", "right"]);
    assert_eq!(items(&made.boxed, "footswitch"), Vec::<&str>::new());
    assert_eq!(items(&made.boxed, "lamp"), Vec::<&str>::new());
    assert_eq!(items(&made.boxed, "socket"), ["minus12", "phantom"]);
    assert!(made.check.faults.is_empty(), "{:?}", made.check.faults);
    let ends: Vec<String> = made
        .plan
        .wiring
        .iter()
        .map(|wire| format!("{} | {}", wire.from, wire.to))
        .collect();
    let has = |line: &str| {
        assert!(
            ends.iter().any(|one| one == line),
            "no `{line}` in {ends:#?}"
        )
    };
    // The supply under the ground has its negative pole on its pad.
    has("the socket minus12, its negative pole | the board's pad minus12");
    has("the socket minus12, its positive pole | the board's pad com");
    has("the socket phantom, its positive pole | the board's pad phantom");
    has("the jack left, its tip | the board's pad left");
    has("the jack right, its tip | the board's pad right");
    // 48 V is under the 60 V that is called hazardous, and no run says
    // what the nets are at: nobody calls it a low-voltage build.
    let safety = made.plan.safety.join(" ");
    assert!(
        safety.contains("no run at rest says the same of every net"),
        "{safety}"
    );
}

/// A circuit with 400 V on it and a resistor that carries amperes: what
/// a router that knows only a rule set's figures lays too thin and too
/// near.
fn high_and_heavy() -> (Circuit, OperatingPoint) {
    let circuit = circuit(
        "High and heavy",
        json!([
            {"ref": "R1", "kind": "resistor", "value": "220k", "pins": {"1": "ht", "2": "a"}},
            {"ref": "R2", "kind": "resistor", "value": "220k", "pins": {"1": "a", "2": "com"}},
            {"ref": "R3", "kind": "resistor", "value": "100k", "pins": {"1": "a", "2": "b"}},
            {"ref": "R4", "kind": "resistor", "value": "100k", "pins": {"1": "b", "2": "com"}},
            {"ref": "R5", "kind": "resistor", "value": "2.2", "pins": {"1": "low", "2": "c"}},
            {"ref": "R6", "kind": "resistor", "value": "0.1", "pins": {"1": "c", "2": "com"}},
            {"ref": "R7", "kind": "resistor", "value": "1M", "pins": {"1": "ht", "2": "b"}},
            {"ref": "R8", "kind": "resistor", "value": "1M", "pins": {"1": "ht", "2": "c"}},
        ]),
        &[
            ("com", "ground"),
            ("ht", "supply"),
            ("low", "supply"),
            ("a", "signal"),
            ("b", "signal"),
            ("c", "signal"),
        ],
        json!({"ports": [
            {"name": "to", "kind": "output", "net": "b", "at": [-10, 0],
             "load": {"kind": "resistive", "resistance": "1M"}},
            {"name": "ht", "kind": "supply", "net": "ht", "voltage": "400", "at": [-10, 10]},
            {"name": "low", "kind": "supply", "net": "low", "voltage": "12", "at": [-10, 20]},
        ]}),
    );
    // The circuit at rest, as a run gives it.
    let amperes = 12.0 / 2.3;
    let mut point = OperatingPoint::default();
    for (net, volts) in [
        ("ht", 400.0),
        ("a", 200.0),
        ("b", 120.0),
        ("low", 12.0),
        ("c", amperes * 0.1),
    ] {
        point.nets.insert(net.to_owned(), volts);
    }
    for (part, current) in [
        ("R1", 0.0009),
        ("R2", 0.0009),
        ("R3", 0.0008),
        ("R4", 0.0012),
        ("R5", amperes),
        ("R6", amperes),
        ("R7", 0.00028),
        ("R8", 0.0004),
    ] {
        point.components.insert(
            part.to_owned(),
            Reading {
                current: Some(current),
                power: None,
            },
        );
    }
    (circuit, point)
}

#[test]
fn the_router_lays_no_board_that_its_own_check_faults_for_current_or_voltage() {
    let (circuit, point) = high_and_heavy();
    let catalogue: Vec<Part> = parts::seed();
    let ops: Vec<BoardOp> = serde_json::from_value(json!([
        {"op": "outline", "points": [[0, 0], [90000, 0], [90000, 70000], [0, 70000]]},
        {"op": "place_all"},
        {"op": "route_all"},
    ]))
    .unwrap();
    // Routed with no run to go by, it is a board the check faults once
    // there is one: tracks too near for the volts between them, and one
    // too thin for its amperes.
    let (started, _) = Board::started(&circuit, &catalogue).unwrap();
    let laid = |board: &Board| -> Vec<String> {
        board
            .faults(&circuit, &catalogue, Some(&point))
            .iter()
            .filter(|fault| {
                fault.rule == "width"
                    || (fault.rule == "creepage"
                        && (fault.text.contains("a track of") || fault.text.contains("a via of")))
            })
            .map(|fault| fault.text.clone())
            .collect()
    };
    let (blind, _) = started.changed_by(&ops, &circuit, &catalogue).unwrap();
    let found = laid(&blind);
    assert!(
        found.iter().any(|fault| fault.contains("V between them")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|fault| fault.contains("carries")),
        "{found:?}"
    );
    // Given the run, the router lays what the check passes, and says
    // what of it follows the run.
    let (board, said) = started
        .changed_by_at(&ops, &circuit, &catalogue, Some(&point))
        .unwrap();
    assert!(!board.tracks.is_empty());
    assert_eq!(laid(&board), Vec::<String>::new());
    let said = said.join("\n");
    assert!(
        said.contains("low is 2.933 mm wide for the 5.22 A it carries at rest"),
        "{said}"
    );
    assert!(
        said.contains(
            "nets far apart in voltage at rest are kept apart by what that asks: up to 2.5 mm \
             for 400 V"
        ),
        "{said}"
    );
    // What it found no way for is said, never forced.
    let unrouted = board.airwires(&circuit, &catalogue).len();
    assert_eq!(said.contains("no way was found"), unrouted > 0, "{said}");
    // One connection asked for by its pads is held to the same.
    let (placed, _) = started.changed_by(&ops[..2], &circuit, &catalogue).unwrap();
    let one: Vec<BoardOp> =
        serde_json::from_value(json!([{"op": "route", "from": "R5.1", "to": "port low"}])).unwrap();
    let (joined, said) = placed
        .changed_by_at(&one, &circuit, &catalogue, Some(&point))
        .unwrap();
    assert_eq!(laid(&joined), Vec::<String>::new());
    assert!(said[0].contains("2.933 mm wide"), "{said:?}");
}

/// A circuit whose supply port says little of what its parts must
/// stand: 12 V comes in, a source in the circuit makes 350 V of it, a
/// resistor and a transistor dissipate watts.
fn hot_and_high() -> (Circuit, OperatingPoint) {
    let circuit = circuit(
        "Hot and high",
        json!([
            {"ref": "V1", "kind": "voltage_source", "value": "350", "pins": {"+": "hi", "-": "com"}},
            {"ref": "C1", "kind": "capacitor_polarized", "value": "47u",
             "pins": {"+": "hi", "-": "com"}},
            {"ref": "C2", "kind": "capacitor", "value": "100n", "pins": {"1": "hi", "2": "a"}},
            {"ref": "C3", "kind": "capacitor", "value": "100n", "pins": {"1": "low", "2": "com"}},
            {"ref": "R1", "kind": "resistor", "value": "100", "pins": {"1": "low", "2": "com"}},
            {"ref": "R2", "kind": "resistor", "value": "1M", "pins": {"1": "a", "2": "com"}},
            {"ref": "R3", "kind": "resistor", "value": "10", "pins": {"1": "low", "2": "c"}},
            {"ref": "R4", "kind": "resistor", "value": "1k", "pins": {"1": "low", "2": "b"}},
            {"ref": "Q1", "kind": "npn", "model": "QN_POWER",
             "pins": {"c": "c", "b": "b", "e": "com"}},
        ]),
        &[
            ("com", "ground"),
            ("low", "supply"),
            ("hi", "supply"),
            ("a", "signal"),
            ("b", "signal"),
            ("c", "signal"),
        ],
        json!({"ports": [
            {"name": "to", "kind": "output", "net": "a", "at": [-10, 0],
             "load": {"kind": "resistive", "resistance": "1M"}},
            {"name": "low", "kind": "supply", "net": "low", "voltage": "12", "at": [-10, 10]},
        ]}),
    );
    let mut point = OperatingPoint::default();
    for (net, volts) in [
        ("hi", 350.0),
        ("a", 0.0),
        ("low", 12.0),
        ("b", 0.8),
        ("c", 6.0),
    ] {
        point.nets.insert(net.to_owned(), volts);
    }
    for (part, current, power) in [
        ("R1", 0.12, 1.44),
        ("R2", 0.0, 0.0),
        ("R3", 0.6, 3.6),
        ("R4", 0.0112, 0.125),
        ("Q1", 0.6, 3.6),
    ] {
        point.components.insert(
            part.to_owned(),
            Reading {
                current: Some(current),
                power: Some(power),
            },
        );
    }
    (circuit, point)
}

#[test]
fn a_footprint_follows_what_the_run_says_of_its_part_and_a_usual_one_is_said_to_be() {
    let (circuit, point) = hot_and_high();
    let catalogue: Vec<Part> = parts::seed();
    let footprint = |board: &Board, name: &str| {
        board
            .parts
            .iter()
            .find(|placed| placed.reference.as_deref() == Some(name))
            .unwrap()
            .footprint
            .clone()
    };
    // With no run to go by, each is the usual of its kind: a can for
    // half again the 12 V that comes in, a quarter-watt resistor, a
    // TO-92. They are said to be that, with what each is taken to
    // stand.
    let (blind, said) = Board::started(&circuit, &catalogue).unwrap();
    assert_eq!(footprint(&blind, "C1"), "RADIAL-6.3");
    assert_eq!(footprint(&blind, "C2"), "BOX-5");
    assert_eq!(footprint(&blind, "R1"), "AXIAL-10.16");
    assert_eq!(footprint(&blind, "R3"), "AXIAL-10.16");
    assert_eq!(footprint(&blind, "Q1"), "TO-92");
    let usual = said
        .iter()
        .find(|line| line.starts_with("sized by the usual"))
        .unwrap_or_else(|| panic!("{said:#?}"));
    assert!(usual.contains("no run at rest was given"), "{usual}");
    for each in [
        "C1 for 18.0 V",
        "C2 for 63.0 V",
        "R1 for 250 mW",
        "Q1 for 625 mW",
    ] {
        assert!(usual.contains(each), "{each}: {usual}");
    }
    // The run finds 350 V across two of the capacitors and watts in
    // three parts: the check says which footprints that is too much
    // for, and names the usual for what was found.
    let rated: Vec<String> = blind
        .faults(&circuit, &catalogue, Some(&point))
        .into_iter()
        .filter(|fault| fault.rule == "rating")
        .map(|fault| fault.text)
        .collect();
    assert_eq!(
        rated,
        [
            "C1 has the footprint RADIAL-6.3, the usual for 18.0 V, and the run at rest asks 438 V \
             of it: the usual for that is RADIAL-12.5",
            "C2 has the footprint BOX-5, the usual for 63.0 V, and the run at rest asks 438 V of \
             it: the usual for that is BOX-10",
            "Q1 has the footprint TO-92, the usual for 625 mW, and the run at rest asks 7.20 W of \
             it: the usual for that is TO-220",
            "R1 has the footprint AXIAL-10.16, the usual for 250 mW, and the run at rest asks \
             2.88 W of it: the usual for that is AXIAL-25.4",
            "R3 has the footprint AXIAL-10.16, the usual for 250 mW, and the run at rest asks \
             7.20 W of it: the usual for that is AXIAL-30.48",
        ]
    );
    // With no run the check says nothing of it, as it says nothing of
    // currents and voltages.
    assert!(
        !blind
            .faults(&circuit, &catalogue, None)
            .iter()
            .any(|fault| fault.rule == "rating")
    );
    // Started with the run, each is sized by it, and that is said.
    let ops: Vec<BoardOp> = serde_json::from_value(json!([{"op": "fill"}])).unwrap();
    let (seen, said) = Board::from_json(r#"{"format": 1}"#)
        .unwrap()
        .changed_by_at(&ops, &circuit, &catalogue, Some(&point))
        .unwrap();
    assert_eq!(footprint(&seen, "C1"), "RADIAL-12.5");
    assert_eq!(footprint(&seen, "C2"), "BOX-10");
    // 12 V across it: the least a film capacitor is sold for is more.
    assert_eq!(footprint(&seen, "C3"), "BOX-5");
    assert_eq!(footprint(&seen, "R1"), "AXIAL-25.4");
    // A resistor that dissipates next to nothing is still a
    // quarter-watt one.
    assert_eq!(footprint(&seen, "R2"), "AXIAL-10.16");
    assert_eq!(footprint(&seen, "R3"), "AXIAL-30.48");
    assert_eq!(footprint(&seen, "Q1"), "TO-220");
    let by_run = said
        .iter()
        .find(|line| line.starts_with("sized by the run at rest"))
        .unwrap_or_else(|| panic!("{said:#?}"));
    for each in ["C1 for 438 V", "R1 for 2.88 W", "Q1 for 7.20 W"] {
        assert!(by_run.contains(each), "{each}: {by_run}");
    }
    assert!(
        !seen
            .faults(&circuit, &catalogue, Some(&point))
            .iter()
            .any(|fault| fault.rule == "rating")
    );
}

/// So many resistors one after another from the input to the output,
/// and one to the ground: more than a small board holds in a row.
fn chain(links: usize) -> Circuit {
    let mut parts = vec![json!({
        "ref": "R0", "kind": "resistor", "value": "1M", "pins": {"1": "n0", "2": "com"},
    })];
    let mut nets = vec![("com".to_owned(), "ground"), ("n0".to_owned(), "signal")];
    for at in 0..links {
        parts.push(json!({
            "ref": format!("R{}", at + 1), "kind": "resistor", "value": "10k",
            "pins": {"1": format!("n{at}"), "2": format!("n{}", at + 1)},
        }));
        nets.push((format!("n{}", at + 1), "signal"));
    }
    let nets: Vec<(&str, &str)> = nets
        .iter()
        .map(|(name, class)| (name.as_str(), *class))
        .collect();
    circuit(
        "A chain",
        json!(parts),
        &nets,
        json!({"ports": [
            {"name": "from", "kind": "input", "net": "n0", "at": [-10, 0],
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "to", "kind": "output", "net": format!("n{links}"), "at": [-10, 10],
             "load": {"kind": "resistive", "resistance": "1M"}},
        ]}),
    )
}

#[test]
fn a_stripboard_is_as_large_as_its_circuit_asks() {
    // Sixty-four things are more than the grid a layout used to be
    // worked out on had room for, and none of them is among the first
    // twelve for any reason but its name.
    let catalogue: Vec<Part> = parts::seed();
    let circuit = chain(60);
    let ops: Vec<BoardOp> = serde_json::from_value(json!([{"op": "strip_all"}])).unwrap();
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let (board, said) = board.changed_by(&ops, &circuit, &catalogue).unwrap();
    let strips = board.strips.as_ref().expect("a stripboard");
    assert!(
        said[0].starts_with("64 things are laid out on a stripboard of "),
        "{said:?}"
    );
    // It is the circuit, by the check's own account, and no long row.
    assert_eq!(board.problems(), Vec::new());
    assert_eq!(board.faults(&circuit, &catalogue, None), Vec::new());
    let (long, short) = (
        strips.across.max(strips.down),
        strips.across.min(strips.down),
    );
    assert!(long <= 4 * short, "{} by {}", strips.across, strips.down);
    // Not every part was started from, and that is said.
    assert_eq!(
        said[1],
        "the layout was started from 2 of its 64 things, the ones joined to most others, and the \
         cheapest kept: a budget of ours, so another start might give a smaller board"
    );
}

/// A mixer's worth of controls: so many potentiometers, each from the
/// input to the ground with its wiper on a net of its own.
fn many_controls(count: usize) -> Circuit {
    let mut parts = Vec::new();
    let mut nets = vec![("com".to_owned(), "ground"), ("bus".to_owned(), "signal")];
    let mut controls = Vec::new();
    for at in 1..=count {
        parts.push(json!({
            "ref": format!("RV{at}"), "kind": "potentiometer", "value": "10k",
            "pins": {"1": "com", "2": format!("w{at}"), "3": "bus"},
        }));
        parts.push(json!({
            "ref": format!("R{at}"), "kind": "resistor", "value": "10k",
            "pins": {"1": format!("w{at}"), "2": "sum"},
        }));
        nets.push((format!("w{at}"), "signal"));
        controls
            .push(json!({"ref": format!("RV{at}"), "name": format!("Send {at}"), "setting": 0.5}));
    }
    nets.push(("sum".to_owned(), "signal"));
    let nets: Vec<(&str, &str)> = nets
        .iter()
        .map(|(name, class)| (name.as_str(), *class))
        .collect();
    circuit(
        "Many controls",
        json!(parts),
        &nets,
        json!({"controls": controls, "ports": [
            {"name": "from", "kind": "input", "net": "bus", "at": [-10, 0],
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "to", "kind": "output", "net": "sum", "at": [-10, 10],
             "load": {"kind": "resistive", "resistance": "10k"}},
        ]}),
    )
}

#[test]
fn a_chassis_gets_as_many_rows_of_controls_as_its_front_asks() {
    let catalogue: Vec<Part> = parts::seed();
    let placed = |count: usize, size: [i32; 3]| {
        let circuit = many_controls(count);
        let ops: Vec<EnclosureOp> = serde_json::from_value(json!([
            {"op": "shape", "kind": "folded", "size": size, "thickness": 1500},
            {"op": "place_all"},
        ]))
        .unwrap();
        let mut found = Enclosure::new();
        for op in &ops {
            found = found.changed_by(&circuit, None, &catalogue, op).unwrap().0;
        }
        let check = found.check(&circuit, None, &catalogue);
        (found, check)
    };
    let rows = |found: &Enclosure| {
        let mut rows: Vec<i32> = found
            .items
            .iter()
            .filter(|item| item.panel == "front")
            .map(|item| item.at[1])
            .collect();
        rows.sort_unstable();
        rows.dedup();
        rows
    };
    let in_the_way = |check: &Check| -> Vec<String> {
        check
            .faults
            .iter()
            .filter(|fault| {
                fault.contains("in each other's way") || fault.contains("over the edge")
            })
            .cloned()
            .collect()
    };

    // Forty across 430 mm have no room in one row: two rows have, in a
    // front tall enough for two.
    let (found, check) = placed(40, [430_000, 200_000, 90_000]);
    assert_eq!(
        found
            .items
            .iter()
            .filter(|item| item.kind == "control")
            .count(),
        40
    );
    assert_eq!(rows(&found).len(), 2, "{:?}", rows(&found));
    assert_eq!(in_the_way(&check), Vec::<String>::new());

    // A few are one row across the middle, as they were.
    let (found, check) = placed(4, [430_000, 200_000, 90_000]);
    assert_eq!(rows(&found), [45_000]);
    assert_eq!(in_the_way(&check), Vec::<String>::new());

    // Where the front has no room for them in any number of rows, they
    // are placed all the same and the check says which are in the way.
    let (found, check) = placed(40, [200_000, 200_000, 40_000]);
    assert_eq!(
        found
            .items
            .iter()
            .filter(|item| item.kind == "control")
            .count(),
        40
    );
    assert!(!in_the_way(&check).is_empty());
}

/// A tone stage whose control and whose choke stand off the board: a
/// potentiometer on wires and five henries of iron.
fn off_the_board() -> Circuit {
    circuit(
        "Off the board",
        json!([
            {"ref": "R1", "kind": "resistor", "value": "10k", "pins": {"1": "sig", "2": "mid"}},
            {"ref": "L1", "kind": "inductor", "value": "5", "pins": {"1": "mid", "2": "top"}},
            {"ref": "RV1", "kind": "potentiometer", "value": "100k lin",
             "pins": {"1": "com", "2": "wiper", "3": "top"}},
            {"ref": "C1", "kind": "capacitor", "value": "100n", "pins": {"1": "wiper", "2": "com"}},
        ]),
        &[
            ("com", "ground"),
            ("sig", "signal"),
            ("mid", "signal"),
            ("top", "signal"),
            ("wiper", "signal"),
        ],
        json!({"controls": [{"ref": "RV1", "name": "Depth", "setting": 0.5}], "ports": [
            {"name": "from", "kind": "input", "net": "sig", "at": [-10, 0],
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "to", "kind": "output", "net": "wiper", "at": [-10, 10],
             "load": {"kind": "resistive", "resistance": "1M"}},
        ]}),
    )
}

#[test]
fn the_plan_lists_a_wire_for_every_pin_that_stands_off_the_board() {
    let catalogue: Vec<Part> = parts::seed();
    let circuit = off_the_board();
    let ops: Vec<BoardOp> = serde_json::from_value(json!([
        {"op": "enclosure", "name": "1590BB"},
        {"op": "footprint", "ref": "RV1", "footprint": "WIRE-3"},
        {"op": "place_all"},
        {"op": "route_all"},
    ]))
    .unwrap();
    let (board, _) = Board::started(&circuit, &catalogue)
        .and_then(|(board, _)| board.changed_by(&ops, &circuit, &catalogue))
        .unwrap();
    let footprint = |name: &str| {
        board
            .parts
            .iter()
            .find(|placed| placed.reference.as_deref() == Some(name))
            .map(|placed| placed.footprint.clone())
    };
    // The choke is on wires by its kind, the control because it was said.
    assert_eq!(footprint("L1").as_deref(), Some("WIRE-2"));
    assert_eq!(footprint("RV1").as_deref(), Some("WIRE-3"));
    let ops: Vec<EnclosureOp> = serde_json::from_value(json!([
        {"op": "box", "name": "1590BB"},
        {"op": "place_all"},
    ]))
    .unwrap();
    let boxed = ops.iter().fold(Enclosure::new(), |now, op| {
        now.changed_by(&circuit, Some(&board), &catalogue, op)
            .unwrap()
            .0
    });
    assert_eq!(items(&boxed, "control"), ["RV1"]);
    let bom = bill(&circuit, &catalogue, &Kept::default(), None);
    let plan = derive(&Inputs {
        name: "any",
        circuit: &circuit,
        catalogue: &catalogue,
        board: Some(&board),
        enclosure: Some(&boxed),
        bom: &bom,
        buying: Err("no region is set"),
        point: None,
        supplies: &[],
        heat: None,
        targets: 0,
        verdicts: None,
        refs: &[],
        choices: &Choices::default(),
        of: "any",
    });
    let wires: Vec<(String, String, bool)> = plan
        .wiring
        .iter()
        .filter(|wire| wire.from.contains("RV1") || wire.from.contains("L1"))
        .map(|wire| {
            (
                format!("{} | {}", wire.from, wire.to),
                wire.carries.clone(),
                wire.length.is_some(),
            )
        })
        .collect();
    // One for each pin, with the net it carries; a length where the box
    // says where the thing is, and none where it does not.
    let wire =
        |ends: &str, carries: &str, length: bool| (ends.to_owned(), carries.to_owned(), length);
    assert_eq!(
        wires,
        [
            wire(
                "the board's pad L1.1 | the inductor L1, its pin 1",
                "mid",
                false
            ),
            wire(
                "the board's pad L1.2 | the inductor L1, its pin 2",
                "top",
                false
            ),
            wire(
                "the board's pad RV1.1 | the potentiometer RV1, its pin 1",
                "com",
                true
            ),
            wire(
                "the board's pad RV1.2 | the potentiometer RV1, its pin 2",
                "wiper",
                true
            ),
            wire(
                "the board's pad RV1.3 | the potentiometer RV1, its pin 3",
                "top",
                true
            ),
        ]
    );
    assert!(
        plan.notes.iter().any(|note| note
            == "L1 stands off the board and the enclosure has no place for it: its wires have \
                no lengths"),
        "{:?}",
        plan.notes
    );
}

#[test]
fn a_first_design_names_each_control_as_the_circuit_does() {
    let catalogue: Vec<Part> = parts::seed();
    let circuit = many_controls(4);
    let ops: Vec<EnclosureOp> = serde_json::from_value(json!([
        {"op": "shape", "kind": "folded", "size": [430_000, 200_000, 90_000], "thickness": 1500},
        {"op": "place_all"},
        {"op": "art_first"},
    ]))
    .unwrap();
    let mut found = Enclosure::new();
    let mut said = String::new();
    for op in &ops {
        (found, said) = found.changed_by(&circuit, None, &catalogue, op).unwrap();
    }
    let art = serde_json::to_value(&found.artwork).unwrap();
    let texts: Vec<(&str, &str)> = art["marks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|mark| mark["mark"]["kind"] == "text")
        .map(|mark| {
            (
                mark["id"].as_str().unwrap(),
                mark["mark"]["text"].as_str().unwrap(),
            )
        })
        .collect();
    // What is printed beside a knob is its control's name, which the
    // circuit has, and not the reference a schematic knows it by.
    assert_eq!(
        texts,
        [
            ("name-RV1", "Send 1"),
            ("name-RV2", "Send 2"),
            ("name-RV3", "Send 3"),
            ("name-RV4", "Send 4"),
        ]
    );
    // A control has no range in the circuit: the scale's ends are ours,
    // and that is said with how to change them.
    assert!(
        said.ends_with(
            "each scale is marked 0 and 10 at its ends, ours: the circuit gives a control a \
             name and no range; `art` with the scale's `from` and `to` says others"
        ),
        "{said}"
    );
}

/// Where a potentiometer's shaft is on the face, worked out from where
/// its three pins are in the board and nothing else: its maker's sheet
/// draws it from the shaft's end with pins 1 to 3 from the left and the
/// shaft `away` over the middle one, and that is how the face is seen
/// from outside, whichever side of the board the part is on.
fn shaft_on_the_face(
    board: &Board,
    circuit: &Circuit,
    catalogue: &[Part],
    corner: [i32; 2],
    name: &str,
    away: f64,
) -> [f64; 2] {
    let [_, top, right, _] = board.extent().unwrap();
    let pad = |pad: &str| {
        let found: Vec<[i32; 2]> = board
            .pads(circuit, catalogue)
            .into_iter()
            .filter(|at| at.of == name && at.pad == pad)
            .map(|at| at.at)
            .collect();
        assert_eq!(found.len(), 1, "{name} pad {pad}");
        // The board is seen from its front and the face from outside,
        // which is from the board's back: left and right change places.
        [
            f64::from(corner[0] + right - found[0][0]),
            f64::from(corner[1] + found[0][1] - top),
        ]
    };
    let (one, two, three) = (pad("1"), pad("2"), pad("3"));
    let along = [three[0] - one[0], three[1] - one[1]];
    let long = along[0].hypot(along[1]);
    // From the left to the right is turned a quarter to point up the
    // page, where down is the way Y grows.
    [
        two[0] + along[1] / long * away,
        two[1] - along[0] / long * away,
    ]
}

/// The lid is drilled where the parts on the board are: each control's
/// hole is over its shaft, through the place the board has in the box,
/// for a part on the back of the board and for one behind it, turned
/// any way, with the board anywhere.
#[test]
fn a_controls_hole_is_over_its_shaft_wherever_the_part_and_the_board_are() {
    let catalogue: Vec<Part> = parts::seed();
    let circuit = many_controls(4);
    // Each terminal of the 16 mm potentiometer, with what its sheet
    // gives from the pins to the shaft.
    let kinds = [
        ("RV1", "POT-16", 16_000.0),
        ("RV2", "POT-16-30", 10_900.0),
        ("RV3", "POT-16-40", 13_600.0),
        ("RV4", "POT-16", 16_000.0),
    ];
    let (board, _) = Board::started(&circuit, &catalogue).unwrap();
    let ops: Vec<BoardOp> = serde_json::from_value(json!([
        {"op": "footprint", "ref": "RV2", "footprint": "POT-16-30"},
        {"op": "footprint", "ref": "RV3", "footprint": "POT-16-40"},
        {"op": "enclosure", "name": "1590BB"},
        {"op": "place_all"},
    ]))
    .unwrap();
    let (placed, _) = board.changed_by(&ops, &circuit, &catalogue).unwrap();
    let side = |board: &Board, name: &str| {
        board
            .parts
            .iter()
            .find(|part| part.reference.as_deref() == Some(name))
            .unwrap()
            .side
            .clone()
    };
    // The one whose bush comes through the board is behind it.
    assert_eq!(side(&placed, "RV1"), "back");
    assert_eq!(side(&placed, "RV2"), "front");
    let turned: Vec<BoardOp> = serde_json::from_value(json!([
        {"op": "turn", "ref": "RV1", "rot": 90},
        {"op": "turn", "ref": "RV2", "rot": 270},
        {"op": "turn", "ref": "RV3", "rot": 180},
        {"op": "move", "things": ["RV4"], "by": [-1500, 2300]},
    ]))
    .unwrap();
    let (turned, _) = placed.changed_by(&turned, &circuit, &catalogue).unwrap();
    for (board, at) in [
        (&placed, None),
        (&turned, None),
        (&turned, Some([9_300, 31_700])),
    ] {
        let mut ops = vec![json!({"op": "box", "name": "1590BB"})];
        if let Some(at) = at {
            ops.push(json!({"op": "board", "at": at}));
        }
        ops.push(json!({"op": "place_all"}));
        let ops: Vec<EnclosureOp> = serde_json::from_value(json!(ops)).unwrap();
        let boxed = ops.iter().fold(Enclosure::new(), |now, op| {
            now.changed_by(&circuit, Some(board), &catalogue, op)
                .unwrap()
                .0
        });
        let corner = boxed.board.unwrap().at;
        if let Some(at) = at {
            assert_eq!(corner, at);
        }
        for (name, _, away) in kinds {
            let item = boxed.items.iter().find(|item| item.what == name).unwrap();
            assert_eq!(item.panel, "top", "{name}");
            let shaft = shaft_on_the_face(board, &circuit, &catalogue, corner, name, away);
            let off = (f64::from(item.at[0]) - shaft[0]).hypot(f64::from(item.at[1]) - shaft[1]);
            assert!(
                off <= 1.0,
                "{name}: its hole is at {:?} and its shaft at {shaft:?}",
                item.at
            );
        }
        // And the check holds each hole to its part: none is said to
        // be off its own.
        let faults = boxed.check(&circuit, Some(board), &catalogue).faults;
        assert!(
            !faults.iter().any(|fault| fault.contains("comes through")),
            "{faults:#?}"
        );
    }

    // A hole that is not over its part is said, with how far off it is,
    // and `refit` puts it over it.
    let ops: Vec<EnclosureOp> = serde_json::from_value(json!([
        {"op": "box", "name": "1590BB"},
        {"op": "place_all"},
    ]))
    .unwrap();
    let boxed = ops.iter().fold(Enclosure::new(), |now, op| {
        now.changed_by(&circuit, Some(&placed), &catalogue, op)
            .unwrap()
            .0
    });
    let faults = boxed.check(&circuit, Some(&turned), &catalogue).faults;
    let off: Vec<&String> = faults
        .iter()
        .filter(|fault| fault.contains("comes through"))
        .collect();
    assert_eq!(off.len(), 4, "{faults:#?}");
    assert!(
        off.iter()
            .any(|fault| fault.starts_with("the hole for RV4 is ")
                && fault.ends_with(
                    "2.746 mm away: move the part on the board, or `refit` puts the hole over it"
                )),
        "{off:#?}"
    );
    let (refit, said) = boxed
        .changed_by(&circuit, Some(&turned), &catalogue, &EnclosureOp::Refit)
        .unwrap();
    assert_eq!(said, "put RV1, RV2, RV3, RV4 where place all puts them now");
    let faults = refit.check(&circuit, Some(&turned), &catalogue).faults;
    assert!(
        !faults.iter().any(|fault| fault.contains("comes through")),
        "{faults:#?}"
    );
}

/// What an export's files say of each other holds for a board of any
/// circuit: the ones made here, each through everything.
#[test]
fn the_files_of_a_made_circuits_export_agree_with_each_other() {
    let catalogue: Vec<Part> = parts::seed();
    let mut pads = 0;
    for (circuit, box_name) in [
        (one_part(), "125B"),
        (no_input(), "1590BB"),
        (many_controls(4), "1590BB"),
        (many_controls(7), "1590BB"),
    ] {
        let name = circuit.name.clone();
        let made = through(&circuit, box_name);
        let found = read::files_agree(&name, &made.board, &made.circuit, &catalogue);
        assert!(found.pads > 0, "{name}");
        pads += found.pads;
    }
    assert!(pads > 60, "{pads}");
}
