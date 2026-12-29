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
use daudio_core::scene::{PAPER, Sheet, picture};
use serde_json::{Value, json};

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
