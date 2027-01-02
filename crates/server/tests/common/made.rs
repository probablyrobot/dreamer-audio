//! Circuits made for tests that need one of a size and a kind and may
//! not lean on a reference circuit: a pedal of some sixty parts (a
//! transistor, three op-amp stages, diodes and LEDs that clip, two
//! controls), half of it, and as many of it in a row as are asked for.

use daudio_core::circuit::Circuit;
use serde_json::{Value, json};

pub struct Making {
    components: Vec<Value>,
    nets: Vec<Value>,
    controls: Vec<Value>,
    counts: std::collections::BTreeMap<&'static str, usize>,
}

impl Making {
    fn new() -> Self {
        Self {
            components: Vec::new(),
            nets: vec![
                json!({"name": "com", "class": "ground"}),
                json!({"name": "plus", "class": "supply"}),
            ],
            controls: Vec::new(),
            counts: std::collections::BTreeMap::new(),
        }
    }

    fn add(&mut self, letter: &'static str, kind: &str, more: Value, pins: Value) -> String {
        let count = self.counts.entry(letter).or_insert(0);
        *count += 1;
        let reference = format!("{letter}{count}");
        let at = self.components.len();
        #[allow(clippy::cast_possible_wrap)]
        let mut part = json!({
            "ref": reference, "kind": kind, "pins": pins,
            "at": [12 * (at / 8) as i64, 12 * (at % 8) as i64],
        });
        for (key, value) in more.as_object().unwrap() {
            part[key] = value.clone();
        }
        for net in pins.as_object().unwrap().values() {
            let name = net.as_str().unwrap();
            if !self.nets.iter().any(|net| net["name"] == name) {
                self.nets.push(json!({"name": name, "class": "signal"}));
            }
        }
        self.components.push(part);
        reference
    }

    fn two(&mut self, letter: &'static str, kind: &str, value: &str, from: &str, to: &str) {
        self.add(
            letter,
            kind,
            json!({ "value": value }),
            json!({"1": from, "2": to}),
        );
    }

    fn diode(&mut self, kind: &str, model: &str, anode: &str, cathode: &str) {
        self.add(
            "D",
            kind,
            json!({ "model": model }),
            json!({"a": anode, "k": cathode}),
        );
    }

    fn pot(&mut self, value: &str, low: &str, wiper: &str, high: &str, setting: f64) {
        let reference = self.add(
            "RV",
            "potentiometer",
            json!({ "value": value }),
            json!({"1": low, "2": wiper, "3": high}),
        );
        self.controls.push(json!({
            "ref": reference, "name": format!("Turn {reference}"), "setting": setting,
        }));
    }

    /// An op-amp stage on the single supply: the signal into the plus
    /// input held at half the supply, a gain set by two resistors with a
    /// capacitor to the ground under the lower, and a small capacitor
    /// across the upper.
    fn stage(&mut self, name: &str, from: &str, to: &str, (upper, lower): (&str, &str)) {
        let (plus, minus, foot) = (
            format!("{name}_p"),
            format!("{name}_m"),
            format!("{name}_f"),
        );
        self.two("C", "capacitor", "100n", from, &plus);
        self.two("R", "resistor", "470k", &plus, "half");
        self.two("R", "resistor", upper, to, &minus);
        self.two("C", "capacitor", "100p", to, &minus);
        self.two("R", "resistor", lower, &minus, &foot);
        self.two("C", "capacitor", "1u", &foot, "com");
        self.add(
            "U",
            "opamp",
            json!({ "model": "OPAMP_AUDIO" }),
            json!({"+": plus, "-": minus, "out": to, "v+": "plus", "v-": "com"}),
        );
    }

    fn circuit(self, name: &str, output: &str) -> Circuit {
        let text = json!({
            "format": 1,
            "name": name,
            "components": self.components,
            "nets": self.nets,
            "controls": self.controls,
            "ports": [
                {"name": "in", "kind": "input", "net": "in", "at": [-12, 0],
                 "source": {"kind": "line", "resistance": "10k"}},
                {"name": "out", "kind": "output", "net": output, "at": [-12, 12],
                 "load": {"kind": "resistive", "resistance": "100k"}},
                {"name": "9V", "kind": "supply", "net": "plus", "voltage": "9", "at": [-12, 24]},
            ],
        })
        .to_string();
        let circuit = Circuit::from_json(&text).unwrap_or_else(|said| panic!("{said}"));
        let problems: Vec<String> = circuit.problems().iter().map(ToString::to_string).collect();
        assert!(problems.is_empty(), "{name}: {problems:?}");
        circuit
    }
}

/// A pedal as many are: an emitter follower, then `sections` of a gain
/// stage with diodes across its feedback, a stage with LEDs to half the
/// supply after it, a tone control, and a stage that makes the level up.
/// One section is 57 parts.
pub fn pedal(sections: usize) -> Circuit {
    let mut making = Making::new();
    // Half the supply, for every stage to stand on.
    making.two("R", "resistor", "10k", "plus", "half");
    making.two("R", "resistor", "10k", "half", "com");
    making.two("C", "capacitor", "47u", "half", "com");
    making.two("C", "capacitor", "100u", "plus", "com");
    // The follower.
    making.two("R", "resistor", "1M", "in", "com");
    making.two("C", "capacitor", "47n", "in", "qb");
    making.two("R", "resistor", "1M", "qb", "half");
    making.add(
        "Q",
        "npn",
        json!({ "model": "QN_SMALL" }),
        json!({"c": "plus", "b": "qb", "e": "qe"}),
    );
    making.two("R", "resistor", "10k", "qe", "com");
    let mut from = "qe".to_owned();
    for section in 0..sections {
        let n = |name: &str| format!("{name}{section}");
        // Gain with two diodes each way across the feedback, the drive a
        // control in series with it.
        making.stage(&n("a"), &from, &n("a_o"), ("47k", "4.7k"));
        making.pot("500k log", &n("a_m"), &n("a_d"), &n("a_d"), 0.7);
        making.two("R", "resistor", "10k", &n("a_d"), &n("a_o"));
        making.diode("diode", "D_SIGNAL", &n("a_o"), &n("a_u"));
        making.diode("diode", "D_SIGNAL", &n("a_u"), &n("a_m"));
        making.diode("diode", "D_SIGNAL", &n("a_m"), &n("a_o"));
        // A second stage, and LEDs to half the supply after it.
        making.stage(&n("b"), &n("a_o"), &n("b_o"), ("100k", "10k"));
        making.two("C", "capacitor", "1u", &n("b_o"), &n("b_c"));
        making.two("R", "resistor", "2.2k", &n("b_c"), &n("b_l"));
        making.diode("led", "D_LED", &n("b_l"), "half");
        making.diode("led", "D_LED", "half", &n("b_l"));
        making.diode("diode", "D_GE", &n("b_l"), &n("b_g"));
        making.diode("diode", "D_GE", "half", &n("b_g"));
        // The tone: a low-pass and a high-pass, a control between them.
        making.two("R", "resistor", "6.8k", &n("b_l"), &n("t_l"));
        making.two("C", "capacitor", "22n", &n("t_l"), "half");
        making.two("C", "capacitor", "4.7n", &n("b_l"), &n("t_h"));
        making.two("R", "resistor", "33k", &n("t_h"), "half");
        making.pot("100k lin", &n("t_l"), &n("t_w"), &n("t_h"), 0.5);
        // The level made up, and its control.
        making.stage(&n("c"), &n("t_w"), &n("c_o"), ("22k", "10k"));
        making.two("C", "capacitor", "1u", &n("c_o"), &n("c_c"));
        making.pot("100k log", "com", &n("out"), &n("c_c"), 0.8);
        making.two("R", "resistor", "1M", &n("out"), "com");
        from = n("out");
    }
    making.circuit(&format!("A made pedal of {sections}"), &from)
}

/// Half of it: the follower, one gain stage with its diodes, a level.
pub fn small() -> Circuit {
    let mut making = Making::new();
    making.two("R", "resistor", "10k", "plus", "half");
    making.two("R", "resistor", "10k", "half", "com");
    making.two("C", "capacitor", "47u", "half", "com");
    making.two("R", "resistor", "1M", "in", "com");
    making.two("C", "capacitor", "47n", "in", "qb");
    making.two("R", "resistor", "1M", "qb", "half");
    making.add(
        "Q",
        "npn",
        json!({ "model": "QN_SMALL" }),
        json!({"c": "plus", "b": "qb", "e": "qe"}),
    );
    making.two("R", "resistor", "10k", "qe", "com");
    making.stage("a", "qe", "a_o", ("220k", "4.7k"));
    making.diode("diode", "D_SIGNAL", "a_o", "a_m");
    making.diode("diode", "D_SIGNAL", "a_m", "a_o");
    making.two("C", "capacitor", "1u", "a_o", "a_c");
    making.pot("100k log", "com", "out", "a_c", 0.8);
    making.two("R", "resistor", "1M", "out", "com");
    making.circuit("A made pedal, small", "out")
}

/// One the live engine has no model for, which it says by name: a
/// MOSFET that follows its gate.
pub fn follower() -> Circuit {
    let mut making = Making::new();
    making.two("C", "capacitor", "100n", "in", "gate");
    making.two("R", "resistor", "1M", "plus", "gate");
    making.two("R", "resistor", "1M", "gate", "com");
    making.add(
        "M",
        "mosfet_n",
        json!({ "model": "MN_SMALL" }),
        json!({"d": "plus", "g": "gate", "s": "source"}),
    );
    making.two("R", "resistor", "10k", "source", "com");
    making.two("C", "capacitor", "1u", "source", "out");
    making.two("R", "resistor", "1M", "out", "com");
    making.circuit("A made follower", "out")
}

/// One for heat: a follower on a heatsink, another in free air, and
/// resistors that are cool, near their rating, over it and of no part
/// at all, so that every state a part's heat has is in it. On 24 V.
pub fn warm() -> Circuit {
    let text = json!({
        "format": 1,
        "name": "A made supply",
        "components": [
            {"ref": "C1", "kind": "capacitor", "value": "1u", "pins": {"1": "in", "2": "base"}},
            {"ref": "R1", "kind": "resistor", "value": "1k", "part": "R-MF-0.25W-1",
             "pins": {"1": "plus", "2": "base"}},
            {"ref": "R2", "kind": "resistor", "value": "1k", "part": "R-MF-0.6W-1",
             "pins": {"1": "base", "2": "com"}},
            {"ref": "Q1", "kind": "npn", "model": "QN_POWER", "part": "MJE15032",
             "pins": {"c": "plus", "b": "base", "e": "one"}},
            {"ref": "R3", "kind": "resistor", "value": "68", "part": "R-WW-5W-5",
             "pins": {"1": "one", "2": "com"}},
            {"ref": "Q2", "kind": "npn", "model": "QN_POWER", "part": "MJE15032",
             "pins": {"c": "plus", "b": "base", "e": "two"}},
            {"ref": "R4", "kind": "resistor", "value": "82", "part": "R-WW-5W-5",
             "pins": {"1": "two", "2": "com"}},
            {"ref": "R5", "kind": "resistor", "value": "1.5k", "part": "R-MF-0.25W-1",
             "pins": {"1": "plus", "2": "com"}},
            {"ref": "R6", "kind": "resistor", "value": "2.2k", "pins": {"1": "plus", "2": "com"}},
            {"ref": "C2", "kind": "capacitor", "value": "100u", "pins": {"1": "one", "2": "out"}},
            {"ref": "R7", "kind": "resistor", "value": "100k", "part": "R-MF-0.25W-1",
             "pins": {"1": "out", "2": "com"}},
        ],
        "nets": [
            {"name": "com", "class": "ground"},
            {"name": "plus", "class": "supply"},
        ],
        "ports": [
            {"name": "in", "kind": "input", "net": "in",
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "out", "kind": "output", "net": "out",
             "load": {"kind": "resistive", "resistance": "100k"}},
            {"name": "24V", "kind": "supply", "net": "plus", "voltage": "24"},
        ],
    })
    .to_string();
    let circuit = Circuit::from_json(&text).unwrap_or_else(|said| panic!("{said}"));
    let problems: Vec<String> = circuit.problems().iter().map(ToString::to_string).collect();
    assert!(problems.is_empty(), "{problems:?}");
    circuit
}

/// One for heat on a crowded sheet: `rows` followers on 24 V, each with
/// its divider and its emitter resistor, whose values go from what
/// leaves everything cool to what puts a part over its rating. A row is
/// four parts; fifteen rows and the input's and output's parts are 63.
#[allow(dead_code)]
pub fn warm_rows(rows: usize) -> Circuit {
    // Emitter resistors, from cool to over: the follower's emitter is
    // near 11 V.
    const LOADS: [&str; 5] = ["47k", "4.7k", "1.2k", "680", "330"];
    let mut components = vec![json!(
        {"ref": "C1", "kind": "capacitor", "value": "1u", "pins": {"1": "in", "2": "b1"}}
    )];
    for row in 1..=rows {
        let load = LOADS[(row - 1) % LOADS.len()];
        // Every third transistor has no part chosen, and so no rating.
        let mut follower = json!({"ref": format!("Q{row}"), "kind": "npn", "model": "QN_SMALL",
            "pins": {"c": "plus", "b": format!("b{row}"), "e": format!("e{row}")}});
        if row % 3 != 0 {
            follower["part"] = json!("2N3904");
        }
        components.extend([
            json!({"ref": format!("R{}", 3 * row - 2), "kind": "resistor", "value": "100k",
                "part": "R-MF-0.25W-1", "pins": {"1": "plus", "2": format!("b{row}")}}),
            json!({"ref": format!("R{}", 3 * row - 1), "kind": "resistor", "value": "100k",
                "part": "R-MF-0.25W-1", "pins": {"1": format!("b{row}"), "2": "com"}}),
            follower,
            json!({"ref": format!("R{}", 3 * row), "kind": "resistor", "value": load,
                "part": "R-MF-0.25W-1", "pins": {"1": format!("e{row}"), "2": "com"}}),
        ]);
    }
    components.extend([
        json!({"ref": "C2", "kind": "capacitor", "value": "10u", "pins": {"1": "e1", "2": "out"}}),
        json!({"ref": format!("R{}", 3 * rows + 1), "kind": "resistor", "value": "100k",
            "part": "R-MF-0.25W-1", "pins": {"1": "out", "2": "com"}}),
    ]);
    let text = json!({
        "format": 1,
        "name": "A made supply of many rows",
        "components": components,
        "nets": [
            {"name": "com", "class": "ground"},
            {"name": "plus", "class": "supply"},
        ],
        "ports": [
            {"name": "in", "kind": "input", "net": "in",
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "out", "kind": "output", "net": "out",
             "load": {"kind": "resistive", "resistance": "100k"}},
            {"name": "24V", "kind": "supply", "net": "plus", "voltage": "24"},
        ],
    })
    .to_string();
    let circuit = Circuit::from_json(&text).unwrap_or_else(|said| panic!("{said}"));
    let problems: Vec<String> = circuit.problems().iter().map(ToString::to_string).collect();
    assert!(problems.is_empty(), "{problems:?}");
    circuit
}

/// An output stage as a valve amplifier's, alone: two beam tetrodes
/// into an output transformer and a loudspeaker with its coil, the one
/// grid driven and nothing across the plates. Driven past cutoff by a
/// square (20 V at the grid), the transformer's leakage and the coil
/// throw the plates by kilovolts within a step of a live model, in
/// ngspice as well: a circuit whose steps the solver might have no
/// answer for, and with the tetrodes that come with the app has one
/// for each.
pub fn output_stage() -> Circuit {
    let at = |n: i64| json!([12 * (n / 8), 12 * (n % 8)]);
    let tetrode = |reference: &str, letter: &str, place: i64| {
        json!({
            "ref": reference, "kind": "pentode", "model": "PENTODE_6L6", "at": at(place),
            "pins": {
                "p": format!("p{letter}"), "g2": format!("s{letter}"),
                "g1": format!("g{letter}"), "k": "com",
            },
        })
    };
    let two = |reference: &str, kind: &str, value: &str, from: &str, to: &str, place: i64| {
        json!({
            "ref": reference, "kind": kind, "value": value, "at": at(place),
            "pins": {"1": from, "2": to},
        })
    };
    let net = |name: &str, class: &str| json!({"name": name, "class": class});
    let text = json!({
        "format": 1,
        "name": "A made output stage",
        "components": [
            two("C1", "capacitor", "100n", "in", "ga", 0),
            two("R1", "resistor", "220k", "ga", "bias", 1),
            two("R2", "resistor", "220k", "gb", "bias", 2),
            two("R3", "resistor", "1k", "high", "sa", 3),
            two("R4", "resistor", "1k", "high", "sb", 4),
            tetrode("V1", "a", 5),
            tetrode("V2", "b", 6),
            {"ref": "T1", "kind": "transformer", "value": "8k:8 rp=200", "at": at(9),
             "pins": {"p1": "pa", "p2": "pb", "s1": "spk", "s2": "com", "pct": "high"}},
        ],
        "nets": [
            net("com", "ground"), net("high", "supply"), net("bias", "supply"),
            net("in", "signal"), net("ga", "signal"), net("gb", "signal"),
            net("sa", "signal"), net("sb", "signal"), net("pa", "signal"),
            net("pb", "signal"), net("spk", "signal"),
        ],
        "controls": [],
        "ports": [
            {"name": "in", "kind": "input", "net": "in", "at": [-12, 0],
             "source": {"kind": "line", "resistance": "10k"}},
            {"name": "out", "kind": "output", "net": "spk", "at": [-12, 12],
             "load": {"kind": "speaker", "resistance": "8"}},
            {"name": "HT", "kind": "supply", "net": "high", "voltage": "450", "at": [-12, 24]},
            {"name": "bias", "kind": "supply", "net": "bias", "voltage": "-40", "at": [-12, 36]},
        ],
    })
    .to_string();
    let circuit = Circuit::from_json(&text).unwrap_or_else(|said| panic!("{said}"));
    let problems: Vec<String> = circuit.problems().iter().map(ToString::to_string).collect();
    assert!(problems.is_empty(), "{problems:?}");
    circuit
}

/// One that stays cool: a follower on 9 V, every part with a rating and
/// none near it.
#[allow(dead_code)]
pub fn cool() -> Circuit {
    let text = json!({
        "format": 1,
        "name": "A made follower",
        "components": [
            {"ref": "C1", "kind": "capacitor", "value": "100n", "pins": {"1": "in", "2": "base"}},
            {"ref": "R1", "kind": "resistor", "value": "100k", "part": "R-MF-0.25W-1",
             "pins": {"1": "plus", "2": "base"}},
            {"ref": "R2", "kind": "resistor", "value": "100k", "part": "R-MF-0.25W-1",
             "pins": {"1": "base", "2": "com"}},
            {"ref": "Q1", "kind": "npn", "model": "QN_SMALL", "part": "2N3904",
             "pins": {"c": "plus", "b": "base", "e": "emitter"}},
            {"ref": "R3", "kind": "resistor", "value": "1k", "part": "R-MF-0.25W-1",
             "pins": {"1": "emitter", "2": "com"}},
            {"ref": "C2", "kind": "capacitor", "value": "10u", "pins": {"1": "emitter", "2": "out"}},
            {"ref": "R4", "kind": "resistor", "value": "100k", "part": "R-MF-0.25W-1",
             "pins": {"1": "out", "2": "com"}},
        ],
        "nets": [
            {"name": "com", "class": "ground"},
            {"name": "plus", "class": "supply"},
        ],
        "ports": [
            {"name": "in", "kind": "input", "net": "in",
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "out", "kind": "output", "net": "out",
             "load": {"kind": "resistive", "resistance": "100k"}},
            {"name": "9V", "kind": "supply", "net": "plus", "voltage": "9"},
        ],
    })
    .to_string();
    let circuit = Circuit::from_json(&text).unwrap_or_else(|said| panic!("{said}"));
    let problems: Vec<String> = circuit.problems().iter().map(ToString::to_string).collect();
    assert!(problems.is_empty(), "{problems:?}");
    circuit
}
