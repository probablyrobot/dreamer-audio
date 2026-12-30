//! Drawings of circuits made to be unlike the reference circuits: parts
//! that use every pin their kind may have, names far longer than ours, a
//! supply under the ground, a sheet far larger than any of ours and more
//! parts than all of ours together. Nothing in the product may be tuned
//! to the circuits we have (`AGENTS.md`): what is drawn, laid out and
//! judged follows from the circuit that is given.
//!
//! The awkward circuits that go through everything derived from a
//! circuit are `any_circuit.rs`.

use daudio_core::circuit::{Circuit, CircuitOp};
use daudio_core::layout::lint;
use daudio_core::scene::{PAPER, Scene, ShapeKind, Sheet, picture};
use serde_json::{Value, json};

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
    Circuit::from_json(&whole.to_string()).unwrap()
}

fn changed(circuit: &Circuit, ops: Value) -> (Circuit, Vec<String>) {
    let ops: Vec<CircuitOp> = serde_json::from_value(ops).unwrap();
    circuit
        .changed_by(&ops)
        .unwrap_or_else(|said| panic!("{}: {said:?}", circuit.name))
}

fn at(circuit: &Circuit, reference: &str) -> [i32; 2] {
    circuit
        .components
        .iter()
        .find(|part| part.reference == reference)
        .and_then(|part| part.at)
        .unwrap_or_else(|| panic!("{reference} has no place"))
}

/// Where a pin of a component is drawn.
fn pin_at(circuit: &Circuit, reference: &str, pin: &str) -> [f64; 2] {
    let (_, geometry) = Scene::with_geometry(circuit);
    geometry
        .pins
        .iter()
        .find(|drawn| drawn.owner == format!("component:{reference}") && drawn.pin == pin)
        .unwrap_or_else(|| panic!("{reference}'s pin {pin} is not drawn"))
        .at
}

/// A transformer with both of its centre taps, a pentode with its
/// suppressor and its heater, a triode and a rectifier of which only the
/// second end of the heater is used.
fn every_pin() -> Circuit {
    circuit(
        "Every pin",
        json!([
            {"ref": "T1", "kind": "transformer", "value": "6.6k:8",
             "pins": {"p1": "anode", "p2": "far", "pct": "high", "s1": "hot", "s2": "cold",
                      "sct": "com"}},
            {"ref": "V1", "kind": "pentode", "model": "PENTODE_EL34",
             "pins": {"p": "anode", "g2": "screen", "g1": "grid", "k": "cathode",
                      "g3": "suppressor", "h1": "glow", "h2": "com"}},
            {"ref": "V2", "kind": "triode", "model": "TRIODE_12AX7",
             "pins": {"p": "far", "g": "grid", "k": "cathode", "h2": "glow"}},
            {"ref": "V3", "kind": "rectifier_tube",
             "pins": {"p1": "hot", "p2": "cold", "k": "high", "h2": "glow"}},
            {"ref": "R1", "kind": "resistor", "value": "470", "pins": {"1": "cathode", "2": "com"}},
            {"ref": "R2", "kind": "resistor", "value": "1k", "pins": {"1": "high", "2": "screen"}},
            {"ref": "R3", "kind": "resistor", "value": "220k", "pins": {"1": "grid", "2": "com"}},
            {"ref": "R4", "kind": "resistor", "value": "100", "pins": {"1": "suppressor", "2": "cathode"}},
        ]),
        &[("com", "ground"), ("glow", "supply"), ("high", "supply")],
        json!({}),
    )
}

#[test]
fn every_pin_a_part_uses_is_drawn_whichever_of_its_kinds_pins_they_are() {
    let (tidied, _) = changed(&every_pin(), json!([{"op": "tidy"}]));
    for drawing in [every_pin(), tidied] {
        let (_, geometry) = Scene::with_geometry(&drawing);
        for part in &drawing.components {
            for (pin, net) in &part.pins {
                let Some(net) = net else { continue };
                assert!(
                    geometry.pins.iter().any(|drawn| {
                        drawn.owner == format!("component:{}", part.reference)
                            && drawn.pin == *pin
                            && drawn.net == *net
                    }),
                    "{}'s pin {pin}, on {net}, is not in the drawing",
                    part.reference
                );
            }
        }
    }
}

#[test]
fn text_is_inside_a_drawing_however_long_it_is() {
    // A net, a port, a part's value and a probe with names longer than
    // anything of ours, each at an edge of the drawing.
    let long = "the_node_between_the_second_gain_stage_and_the_tone_stack";
    let drawing = circuit(
        "Long names",
        json!([
            {"ref": "R1", "kind": "resistor", "value": "10k", "at": [0, 0],
             "pins": {"1": long, "2": "com"}},
            {"ref": "C1", "kind": "capacitor", "value": "100n", "at": [0, 12], "rot": 90,
             "part": "a film capacitor of a make and a series with a long name",
             "pins": {"1": long, "2": "com"}},
        ]),
        &[(long, "signal"), ("com", "ground")],
        json!({
            "ports": [
                {"name": "the output to the power amplifier's own input", "kind": "output",
                 "net": long, "at": [12, 0],
                 "load": {"kind": "resistive", "resistance": "100k"}},
            ],
            "probes": [{"name": "what_the_tone_stack_sees_at_its_top", "net": long, "at": [0, 24]}],
        }),
    );
    let (scene, geometry) = Scene::with_geometry(&drawing);
    let [left, top, right, bottom] = scene.bounds;
    let mut texts = 0;
    for shape in geometry
        .shapes
        .iter()
        .filter(|shape| shape.kind == ShapeKind::Label)
    {
        texts += 1;
        let [l, t, r, b] = shape.bounds;
        assert!(
            l >= left && t >= top && r <= right && b <= bottom,
            "the text \"{}\" at {:?} runs out of the drawing, {:?}",
            shape.note,
            shape.bounds,
            scene.bounds
        );
    }
    assert!(texts >= 7, "{texts} texts");
    // A picture is of the same bounds.
    let sheet = Sheet {
        stage: None,
        palette: PAPER,
        title: None,
    };
    let drawn = picture(&drawing, &sheet).unwrap();
    assert_eq!(drawn.size, [right - left, bottom - top]);
}

/// Supplies either side of the ground, 15 V each way, and a resistor
/// from each to a node, from each to the ground and between the two.
fn either_side() -> Circuit {
    circuit(
        "Either side",
        json!([
            {"ref": "R1", "kind": "resistor", "value": "10k", "pins": {"1": "node", "2": "plus"}},
            {"ref": "R2", "kind": "resistor", "value": "10k", "pins": {"1": "minus", "2": "node"}},
            {"ref": "R3", "kind": "resistor", "value": "22k", "pins": {"1": "com", "2": "minus"}},
            {"ref": "R4", "kind": "resistor", "value": "22k", "pins": {"1": "minus", "2": "plus"}},
            {"ref": "R5", "kind": "resistor", "value": "47k", "pins": {"1": "node", "2": "com"}},
        ]),
        &[
            ("com", "ground"),
            ("node", "signal"),
            ("plus", "supply"),
            ("minus", "supply"),
        ],
        json!({"ports": [
            {"name": "to", "kind": "output", "net": "node",
             "load": {"kind": "resistive", "resistance": "100k"}},
            {"name": "over", "kind": "supply", "net": "plus", "voltage": "15"},
            {"name": "under", "kind": "supply", "net": "minus", "voltage": "-15"},
        ]}),
    )
}

#[test]
fn a_supply_under_the_ground_is_laid_out_and_judged_as_one() {
    for ops in [
        json!([{"op": "tidy"}]),
        json!([{"op": "tidy", "sheet": "single"}]),
    ] {
        let (tidied, _) = changed(&either_side(), ops);
        let tidied = if tidied.single.is_some() {
            tidied.arranged(daudio_core::circuit::Arrangement::Single)
        } else {
            tidied
        };
        let y = |reference: &str, pin: &str| pin_at(&tidied, reference, pin)[1];
        // What hangs from the supply over the ground has it at the top.
        assert!(y("R1", "2") < y("R1", "1"), "R1");
        // What stands on the supply under the ground has it at the
        // bottom: from a node, from the ground and from the other
        // supply alike.
        assert!(y("R2", "1") > y("R2", "2"), "R2");
        assert!(y("R3", "2") > y("R3", "1"), "R3");
        assert!(y("R4", "1") > y("R4", "2"), "R4");
        assert!(y("R5", "2") > y("R5", "1"), "R5");
        assert!(lint(&tidied).is_empty(), "{:?}", lint(&tidied));
    }
    // A rail drawn by hand: of the supply under the ground it points
    // down, and one that points up is the finding; of the supply over it
    // the other way round, as it was.
    let (tidied, _) = changed(&either_side(), json!([{"op": "tidy"}]));
    let far = at(&tidied, "R1")[0] - 40;
    let flagged = |net: &str, rot: u16| {
        let (drawn, _) = changed(
            &tidied,
            json!([{"op": "flag", "net": net, "at": [far, 0], "rot": rot}]),
        );
        lint(&drawn)
            .into_iter()
            .filter(|finding| finding.rule == "upside-down")
            .map(|finding| finding.message)
            .collect::<Vec<_>>()
    };
    assert_eq!(flagged("minus", 180), Vec::<String>::new());
    assert_eq!(
        flagged("minus", 0),
        [format!(
            "at {far}, 0 the rail of a supply under the ground points up; turn it to 180"
        )]
    );
    assert_eq!(flagged("plus", 0), Vec::<String>::new());
    assert_eq!(
        flagged("plus", 180),
        [format!("at {far}, 0 the rail points down; turn it to 0")]
    );
}

#[test]
fn a_wire_is_found_across_a_sheet_far_larger_than_ours() {
    // Two parts with nothing between them, as far apart as a sheet of a
    // few hundred parts is wide, and not in line.
    let apart = circuit(
        "Far apart",
        json!([
            {"ref": "R1", "kind": "resistor", "value": "10k", "at": [0, 0],
             "pins": {"1": "com", "2": "across"}},
            {"ref": "R2", "kind": "resistor", "value": "10k", "at": [260, 180],
             "pins": {"1": "across", "2": "com"}},
        ]),
        &[("across", "signal"), ("com", "ground")],
        json!({}),
    );
    let (drawn, said) = changed(&apart, json!([{"op": "route"}]));
    assert_eq!(said, ["drew 1 net as wires; 0 are named at their pins"]);
    let wires = &drawn
        .nets
        .iter()
        .find(|net| net.name == "across")
        .unwrap()
        .wires;
    assert!(!wires.is_empty());
    assert!(lint(&drawn).is_empty(), "{:?}", lint(&drawn));

    // Further than a way is looked for, the net keeps its name and the
    // answer says that this is why, with the limit.
    let text = apart.to_json().replace("[260, 180]", "[900, 700]");
    let further = Circuit::from_json(&text).unwrap();
    let (drawn, said) = changed(&further, json!([{"op": "route"}]));
    assert_eq!(
        said,
        [
            "drew 0 nets as wires; 1 is named at its pins; across has pins further apart than a way \
          is looked for, a box of 250000 places"
        ]
    );
    assert!(drawn.nets.iter().all(|net| net.wires.is_empty()));
}
