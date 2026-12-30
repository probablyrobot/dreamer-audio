//! Circuits that are not ours: nothing in the product may be tuned to
//! the reference circuits, since a user's circuit can be any circuit
//! (`AGENTS.md`).
//!
//! The circuits here are made for the purpose and are unlike the
//! references. Some are generated: a chain of stages chosen by a seed,
//! of the kinds the live engine plays, with values, supplies and models
//! drawn by the same seed, each held to ngspice as the references are
//! (`live::check`, `live::bent`). The same seed gives the same circuit
//! on every computer: the generator has its own arithmetic and asks no
//! clock and no library for a number. A few are made by hand to be
//! awkward: one part, forty controls, an input that is not against the
//! ground, supplies of other voltages, another sample rate.
//!
//! What is stated of them is no figure of a circuit: it is the limit
//! the product itself states (`live::LIMIT`, `live::BENT_LIMIT`), which
//! a circuit either meets or is said not to meet. A seed that is found
//! not to meet it is a finding about the product, and is fixed there.

use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_server::live;
use daudio_server::sim::{Ngspice, Runner};
use serde_json::{Value, json};
use tempfile::TempDir;

fn ngspice() -> bool {
    let found = Ngspice::at("ngspice".into()).is_ok();
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
    }
    found
}

fn runner(directory: &TempDir) -> Runner {
    Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {})
}

/// Numbers from a seed, the same everywhere: xorshift64*, which needs
/// nothing but multiplication and shifts.
struct Drawn(u64);

impl Drawn {
    fn new(seed: u64) -> Self {
        // No seed leaves it at nought, where it would stay.
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// One of `count`.
    fn below(&mut self, count: usize) -> usize {
        usize::try_from(self.next() >> 33).unwrap() % count
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }

    /// A value of the E12 series from `least` up to less than `most`, as
    /// it is written: no arithmetic of the computer's is in it but
    /// multiplying whole numbers.
    fn e12(&mut self, least: f64, most: f64) -> String {
        const SERIES: [u32; 12] = [10, 12, 15, 18, 22, 27, 33, 39, 47, 56, 68, 82];
        let mut all: Vec<(f64, String)> = Vec::new();
        for (decade, (scale, suffix)) in [
            (1e-12, "p"),
            (1e-9, "n"),
            (1e-6, "u"),
            (1e-3, "m"),
            (1.0, ""),
            (1e3, "k"),
            (1e6, "M"),
        ]
        .into_iter()
        .enumerate()
        {
            let _ = decade;
            for times in [1_u32, 10, 100] {
                for step in SERIES {
                    // 10 to 82, 100 to 820, 1000 to 8200 of the prefix,
                    // in tenths: 1.0 to 820.
                    let tenths = step * times;
                    let value = f64::from(tenths) / 10.0 * scale;
                    let written = if tenths % 10 == 0 {
                        format!("{}{suffix}", tenths / 10)
                    } else {
                        format!("{}.{}{suffix}", tenths / 10, tenths % 10)
                    };
                    all.push((value, written));
                }
            }
        }
        let fit: Vec<&String> = all
            .iter()
            .filter(|(value, _)| *value >= least * 0.999 && *value < most)
            .map(|(_, written)| written)
            .collect();
        assert!(!fit.is_empty(), "no value from {least} to {most}");
        fit[self.below(fit.len())].clone()
    }
}

/// A circuit as it is being made: parts on nets, each part with a place
/// of its own.
struct Making {
    components: Vec<Value>,
    nets: Vec<Value>,
    controls: Vec<Value>,
    counts: std::collections::BTreeMap<&'static str, usize>,
}

impl Making {
    fn new() -> Self {
        Self {
            components: Vec::new(),
            nets: vec![json!({"name": "com", "class": "ground"})],
            controls: Vec::new(),
            counts: std::collections::BTreeMap::new(),
        }
    }

    fn net(&mut self, name: &str, class: &str) {
        if !self.nets.iter().any(|net| net["name"] == name) {
            self.nets.push(json!({"name": name, "class": class}));
        }
    }

    /// Adds a part and gives its reference.
    fn add(&mut self, letter: &'static str, kind: &str, more: Value, pins: Value) -> String {
        let count = self.counts.entry(letter).or_insert(0);
        *count += 1;
        let reference = format!("{letter}{count}");
        let at = self.components.len();
        let mut part = json!({
            "ref": reference,
            "kind": kind,
            "pins": pins,
            // A column of eight, far enough apart for any symbol.
            "at": [12 * (at / 8) as i64, 12 * (at % 8) as i64],
        });
        for (key, value) in more.as_object().unwrap() {
            part[key] = value.clone();
        }
        for net in pins_nets(&part) {
            self.net(&net, "signal");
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
}

fn pins_nets(part: &Value) -> Vec<String> {
    part["pins"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|net| net.as_str().map(str::to_owned))
        .collect()
}

/// What a seed gives: a chain of one to four stages between an input
/// and an output, each of a kind the live engine plays. The ground is
/// called `com` and the supplies by their own names, the input and the
/// output are `guitar` and `amp`: nothing here has a name a reference
/// circuit has.
fn generated(seed: u64) -> (Circuit, Vec<&'static str>) {
    made(seed, &KINDS, "Seed")
}

/// The kinds of stage a seed draws from.
const KINDS: [&str; 9] = [
    "lowpass",
    "highpass",
    "divider",
    "clipper",
    "transistor",
    "opamp",
    "jfet",
    "coil",
    "bright",
];

/// Stages with a node that only junctions hold, which the engine has
/// to split the junctions for (`daudio_live::device::HELD`): a
/// transistor with another stacked on it, two as a pair with the one's
/// emitter or collector on the other's base and on nothing else, a
/// JFET stacked on a JFET, a transistor whose emitter stands on a
/// diode. And some of the others between them.
const STACKS: [&str; 7] = [
    "cascode", "pair", "stacked", "raised", "lowpass", "divider", "clipper",
];

/// A chain like [`generated`]'s, of stages that are mostly of the kinds
/// in [`STACKS`].
fn stacks(seed: u64) -> (Circuit, Vec<&'static str>) {
    made(seed, &STACKS, "Stack")
}

fn made(seed: u64, of: &[&'static str], name: &str) -> (Circuit, Vec<&'static str>) {
    let mut drawn = Drawn::new(seed);
    let mut making = Making::new();
    let volts = drawn.one(&["5", "9", "12", "18", "24"]);
    let stages = 1 + drawn.below(4);
    let mut kinds = Vec::new();
    let mut needs = (false, false);
    making.net("n0", "signal");
    for stage in 0..stages {
        let (from, to) = (format!("n{stage}"), format!("n{}", stage + 1));
        let kind = drawn.one(of);
        kinds.push(kind);
        match kind {
            "lowpass" => {
                making.two("R", "resistor", &drawn.e12(1e3, 100e3), &from, &to);
                making.two("C", "capacitor", &drawn.e12(100e-12, 10e-9), &to, "com");
            }
            "highpass" => {
                making.two("C", "capacitor", &drawn.e12(10e-9, 1e-6), &from, &to);
                making.two("R", "resistor", &drawn.e12(10e3, 1e6), &to, "com");
            }
            "divider" => {
                let value = format!("{} {}", drawn.e12(10e3, 1e6), drawn.one(&["lin", "log"]));
                let reference = making.add(
                    "RV",
                    "potentiometer",
                    json!({ "value": value }),
                    json!({"1": "com", "2": to, "3": from}),
                );
                let setting = [0.2, 0.35, 0.5, 0.65, 0.9][drawn.below(5)];
                making.controls.push(json!({
                    "ref": reference, "name": format!("Turn {reference}"), "setting": setting,
                }));
            }
            "clipper" => {
                making.two("R", "resistor", &drawn.e12(1e3, 22e3), &from, &to);
                // One or two in series each way, and not always the same
                // kind or as many up as down: the node between two in
                // series is held by diodes only.
                for way in [true, false] {
                    let (diode, model) = [
                        ("diode", "D_SIGNAL"),
                        ("diode", "D_GE"),
                        ("diode", "D_SCHOTTKY"),
                        ("led", "D_LED"),
                    ][drawn.below(4)];
                    let count = 1 + drawn.below(2);
                    let mut at = to.clone();
                    for nth in 0..count {
                        let next = if nth + 1 == count {
                            "com".to_owned()
                        } else {
                            format!("{to}_{}{nth}", if way { "u" } else { "d" })
                        };
                        let (anode, cathode) = if way { (&at, &next) } else { (&next, &at) };
                        making.add(
                            "D",
                            diode,
                            json!({ "model": model }),
                            json!({"a": anode, "k": cathode}),
                        );
                        at = next;
                    }
                }
            }
            "transistor" => {
                needs.0 = true;
                let (base, collector) = (format!("{to}_b"), format!("{to}_c"));
                making.two("C", "capacitor", &drawn.e12(22e-9, 470e-9), &from, &base);
                making.two("R", "resistor", &drawn.e12(1e6, 4.7e6), &base, &collector);
                making.two("R", "resistor", &drawn.e12(4.7e3, 22e3), "plus", &collector);
                // Sometimes a resistor under the emitter, with nothing
                // across it.
                let emitter = if drawn.below(2) == 0 {
                    "com".to_owned()
                } else {
                    let emitter = format!("{to}_e");
                    making.two("R", "resistor", &drawn.e12(100.0, 1e3), &emitter, "com");
                    emitter
                };
                making.add(
                    "Q",
                    "npn",
                    json!({ "model": drawn.one(&["QN_SMALL", "QN_GP"]) }),
                    json!({"c": collector, "b": base, "e": emitter}),
                );
                making.two("C", "capacitor", &drawn.e12(47e-9, 1e-6), &collector, &to);
                making.two("R", "resistor", &drawn.e12(100e3, 1e6), &to, "com");
            }
            "opamp" => {
                needs = (true, true);
                let (plus, minus) = (format!("{to}_p"), format!("{to}_m"));
                making.two("C", "capacitor", &drawn.e12(22e-9, 470e-9), &from, &plus);
                making.two("R", "resistor", &drawn.e12(220e3, 1e6), &plus, "com");
                making.two("R", "resistor", &drawn.e12(4.7e3, 100e3), &to, &minus);
                making.two("R", "resistor", &drawn.e12(1e3, 22e3), &minus, "com");
                making.add(
                    "U",
                    "opamp",
                    json!({ "model": drawn.one(&["OPAMP_AUDIO", "OPAMP_JFET", "OPAMP_LOWNOISE"]) }),
                    json!({"+": plus, "-": minus, "out": to, "v+": "plus", "v-": "minus"}),
                );
            }
            "jfet" => {
                needs.0 = true;
                let (gate, drain, source) =
                    (format!("{to}_g"), format!("{to}_d"), format!("{to}_s"));
                making.two("C", "capacitor", &drawn.e12(10e-9, 220e-9), &from, &gate);
                making.two("R", "resistor", &drawn.e12(470e3, 2.2e6), &gate, "com");
                making.two("R", "resistor", &drawn.e12(2.2e3, 10e3), "plus", &drain);
                making.two("R", "resistor", &drawn.e12(470.0, 3.3e3), &source, "com");
                if drawn.below(2) == 0 {
                    making.two("C", "capacitor", &drawn.e12(1e-6, 22e-6), &source, "com");
                }
                making.add(
                    "J",
                    "jfet_n",
                    json!({ "model": drawn.one(&["JN_LOW", "JN_MID", "JN_HIGH"]) }),
                    json!({"d": drain, "g": gate, "s": source}),
                );
                making.two("C", "capacitor", &drawn.e12(47e-9, 1e-6), &drain, &to);
                making.two("R", "resistor", &drawn.e12(100e3, 1e6), &to, "com");
            }
            "coil" => {
                making.two("L", "inductor", &drawn.e12(10e-3, 1.0), &from, &to);
                making.two("R", "resistor", &drawn.e12(1e3, 47e3), &to, "com");
            }
            "bright" => {
                let across = format!("{to}_sw");
                making.two("R", "resistor", &drawn.e12(10e3, 220e3), &from, &to);
                making.two("C", "capacitor", &drawn.e12(470e-12, 10e-9), &from, &across);
                let reference = making.add(
                    "SW",
                    "switch_spst",
                    json!({}),
                    json!({"1": across, "2": to}),
                );
                making.controls.push(json!({
                    "ref": reference,
                    "name": format!("Throw {reference}"),
                    "setting": drawn.one(&["off", "on"]),
                }));
                making.two("R", "resistor", &drawn.e12(100e3, 1e6), &to, "com");
            }
            "cascode" => {
                needs.0 = true;
                let net = |what: &str| format!("{to}_{what}");
                let (base, emitter, between) = (net("b"), net("e"), net("m"));
                let (top, collector) = (net("t"), net("c"));
                making.two("C", "capacitor", &drawn.e12(22e-9, 470e-9), &from, &base);
                making.two("R", "resistor", &drawn.e12(220e3, 1e6), "plus", &base);
                making.two("R", "resistor", &drawn.e12(47e3, 220e3), &base, "com");
                making.two("R", "resistor", &drawn.e12(470.0, 2.2e3), &emitter, "com");
                if drawn.below(2) == 0 {
                    making.two("C", "capacitor", &drawn.e12(1e-6, 22e-6), &emitter, "com");
                }
                // The upper one's base from a divider of its own,
                // sometimes with a capacitor to hold it still.
                making.two("R", "resistor", &drawn.e12(47e3, 220e3), "plus", &top);
                making.two("R", "resistor", &drawn.e12(47e3, 220e3), &top, "com");
                if drawn.below(2) == 0 {
                    making.two("C", "capacitor", &drawn.e12(1e-6, 22e-6), &top, "com");
                }
                making.two("R", "resistor", &drawn.e12(2.2e3, 10e3), "plus", &collector);
                making.add(
                    "Q",
                    "npn",
                    json!({ "model": drawn.one(&["QN_SMALL", "QN_GP"]) }),
                    json!({"c": between, "b": base, "e": emitter}),
                );
                making.add(
                    "Q",
                    "npn",
                    json!({ "model": drawn.one(&["QN_SMALL", "QN_GP", "QN_HV"]) }),
                    json!({"c": collector, "b": top, "e": between}),
                );
                making.two("C", "capacitor", &drawn.e12(47e-9, 1e-6), &collector, &to);
                making.two("R", "resistor", &drawn.e12(100e3, 1e6), &to, "com");
            }
            "pair" => {
                needs.0 = true;
                let net = |what: &str| format!("{to}_{what}");
                let (base, between, emitter) = (net("b"), net("m"), net("e"));
                making.two("C", "capacitor", &drawn.e12(22e-9, 470e-9), &from, &base);
                making.two("R", "resistor", &drawn.e12(470e3, 2.2e6), "plus", &base);
                making.two("R", "resistor", &drawn.e12(470e3, 2.2e6), &base, "com");
                making.two("R", "resistor", &drawn.e12(2.2e3, 22e3), &emitter, "com");
                let first = drawn.one(&["QN_SMALL", "QN_GP"]);
                if drawn.below(2) == 0 {
                    // The one's emitter on the other's base.
                    making.add(
                        "Q",
                        "npn",
                        json!({ "model": first }),
                        json!({"c": "plus", "b": base, "e": between}),
                    );
                    making.add(
                        "Q",
                        "npn",
                        json!({ "model": drawn.one(&["QN_SMALL", "QN_GP", "QN_DRIVER"]) }),
                        json!({"c": "plus", "b": between, "e": emitter}),
                    );
                } else {
                    // The one's collector on the base of one of the
                    // other kind, whose collector is the pair's
                    // emitter.
                    making.add(
                        "Q",
                        "npn",
                        json!({ "model": first }),
                        json!({"c": between, "b": base, "e": emitter}),
                    );
                    making.add(
                        "Q",
                        "pnp",
                        json!({ "model": drawn.one(&["QP_SMALL", "QP_GP", "QP_DRIVER"]) }),
                        json!({"c": emitter, "b": between, "e": "plus"}),
                    );
                }
                making.two("C", "capacitor", &drawn.e12(47e-9, 1e-6), &emitter, &to);
                making.two("R", "resistor", &drawn.e12(100e3, 1e6), &to, "com");
            }
            "stacked" => {
                needs.0 = true;
                let net = |what: &str| format!("{to}_{what}");
                let (gate, source, between, drain) = (net("g"), net("s"), net("m"), net("d"));
                making.two("C", "capacitor", &drawn.e12(10e-9, 220e-9), &from, &gate);
                making.two("R", "resistor", &drawn.e12(470e3, 2.2e6), &gate, "com");
                making.two("R", "resistor", &drawn.e12(2.2e3, 10e3), "plus", &drain);
                making.two("R", "resistor", &drawn.e12(470.0, 3.3e3), &source, "com");
                if drawn.below(2) == 0 {
                    making.two("C", "capacitor", &drawn.e12(1e-6, 22e-6), &source, "com");
                }
                making.add(
                    "J",
                    "jfet_n",
                    json!({ "model": drawn.one(&["JN_LOW", "JN_MID", "JN_HIGH"]) }),
                    json!({"d": between, "g": gate, "s": source}),
                );
                // The upper one's gate on the lower one's source, or
                // on the ground.
                let upper = if drawn.below(2) == 0 {
                    source.clone()
                } else {
                    "com".to_owned()
                };
                making.add(
                    "J",
                    "jfet_n",
                    json!({ "model": drawn.one(&["JN_LOW", "JN_MID", "JN_HIGH"]) }),
                    json!({"d": drain, "g": upper, "s": between}),
                );
                making.two("C", "capacitor", &drawn.e12(47e-9, 1e-6), &drain, &to);
                making.two("R", "resistor", &drawn.e12(100e3, 1e6), &to, "com");
            }
            "raised" => {
                needs.0 = true;
                let net = |what: &str| format!("{to}_{what}");
                let (base, collector, emitter) = (net("b"), net("c"), net("e"));
                making.two("C", "capacitor", &drawn.e12(22e-9, 470e-9), &from, &base);
                making.two("R", "resistor", &drawn.e12(1e6, 4.7e6), &base, &collector);
                making.two("R", "resistor", &drawn.e12(4.7e3, 22e3), "plus", &collector);
                making.add(
                    "Q",
                    "npn",
                    json!({ "model": drawn.one(&["QN_SMALL", "QN_GP"]) }),
                    json!({"c": collector, "b": base, "e": emitter}),
                );
                // Its emitter on a diode, and on nothing else.
                let (diode, model) = [
                    ("diode", "D_SIGNAL"),
                    ("diode", "D_GE"),
                    ("diode", "D_SCHOTTKY"),
                    ("led", "D_LED"),
                ][drawn.below(4)];
                making.add(
                    "D",
                    diode,
                    json!({ "model": model }),
                    json!({"a": emitter, "k": "com"}),
                );
                making.two("C", "capacitor", &drawn.e12(47e-9, 1e-6), &collector, &to);
                making.two("R", "resistor", &drawn.e12(100e3, 1e6), &to, "com");
            }
            _ => unreachable!(),
        }
    }
    let last = format!("n{stages}");
    let mut ports = vec![
        json!({
            "name": "guitar", "kind": "input", "net": "n0", "at": [-12, 0],
            "source": {"kind": "line", "resistance": drawn.e12(100.0, 22e3)},
        }),
        json!({
            "name": "amp", "kind": "output", "net": last, "at": [-12, 12],
            "load": {"kind": "resistive", "resistance": drawn.e12(47e3, 1e6)},
        }),
    ];
    if needs.0 {
        making.net("plus", "supply");
        ports.push(json!({
            "name": "up", "kind": "supply", "net": "plus", "voltage": volts, "at": [-12, 24],
        }));
    }
    if needs.1 {
        making.net("minus", "supply");
        ports.push(json!({
            "name": "down", "kind": "supply", "net": "minus", "voltage": format!("-{volts}"),
            "at": [-12, 36],
        }));
    }
    let mut nets = making.nets;
    for net in &mut nets {
        if net["name"] == "plus" || net["name"] == "minus" {
            net["class"] = json!("supply");
        }
    }
    let text = json!({
        "format": 1,
        "name": format!("{name} {seed}"),
        "components": making.components,
        "nets": nets,
        "controls": making.controls,
        "ports": ports,
    })
    .to_string();
    let circuit = Circuit::from_json(&text).unwrap_or_else(|said| panic!("seed {seed}: {said}"));
    (circuit, kinds)
}

/// The rates the generated circuits are made at, one by each seed: the
/// six a sound card usually gives, and three that were on no list and
/// were refused for it: live play takes any rate whose half is above
/// the band a model is judged in.
const DRAWN_AT: [f64; 9] = [
    44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0, 50_000.0, 64_000.0, 352_800.0,
];

fn rate_of(seed: u64) -> f64 {
    DRAWN_AT[usize::try_from(seed).unwrap() % DRAWN_AT.len()]
}

/// How many seeds: the first twenty-four, which take some four minutes;
/// `DAUDIO_ANY_SEEDS=N` asks for the first N, and `DAUDIO_ANY_SEED=S`
/// for one, with each sine's figures printed.
fn seeds() -> Vec<u64> {
    if let Ok(one) = std::env::var("DAUDIO_ANY_SEED") {
        return vec![one.parse().expect("DAUDIO_ANY_SEED is a number")];
    }
    let count: u64 = std::env::var("DAUDIO_ANY_SEEDS").ok().map_or(24, |count| {
        count.parse().expect("DAUDIO_ANY_SEEDS is a number")
    });
    (1..=count).collect()
}

/// The same seed gives the same circuit, and seeds give circuits that
/// differ: every kind of stage is among the first sixteen's.
#[test]
fn a_seed_gives_one_circuit_and_the_seeds_give_every_kind_of_stage() {
    let mut met = std::collections::BTreeSet::new();
    let mut texts = std::collections::BTreeSet::new();
    for seed in 1..=16 {
        let (circuit, kinds) = generated(seed);
        assert_eq!(
            circuit.to_json(),
            generated(seed).0.to_json(),
            "seed {seed}"
        );
        assert_eq!(
            circuit
                .problems()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            Vec::<String>::new(),
            "seed {seed}"
        );
        texts.insert(circuit.to_json());
        met.extend(kinds);
    }
    assert_eq!(texts.len(), 16);
    assert_eq!(
        met.into_iter().collect::<Vec<_>>(),
        [
            "bright",
            "clipper",
            "coil",
            "divider",
            "highpass",
            "jfet",
            "lowpass",
            "opamp",
            "transistor"
        ]
    );
}

/// Every generated circuit plays live and is held to ngspice as the
/// reference circuits are: what it does to a small signal at five
/// positions of each of its knobs, and to a sine at three levels where
/// it has parts that bend one. Each meets the limit the product states.
/// A chain of so many stages of one passive kind, by hand: a divider
/// is a control each, a low-pass a capacitor each.
fn chain(kind: &str, count: usize) -> Circuit {
    let mut making = Making::new();
    making.net("n0", "signal");
    for stage in 0..count {
        let (from, to) = (format!("n{stage}"), format!("n{}", stage + 1));
        if kind == "divider" {
            let reference = making.add(
                "RV",
                "potentiometer",
                json!({ "value": "10k" }),
                json!({"1": "com", "2": to, "3": from}),
            );
            making.controls.push(
                json!({"ref": reference, "name": format!("Turn {reference}"), "setting": 0.9}),
            );
        } else {
            making.two("R", "resistor", "100", &from, &to);
            making.two("C", "capacitor", "1n", &to, "com");
        }
    }
    let text = json!({
        "format": 1,
        "name": format!("{count} in a row"),
        "components": making.components,
        "nets": making.nets,
        "controls": making.controls,
        "ports": [
            {"name": "desk", "kind": "input", "net": "n0", "at": [-12, 0],
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "next", "kind": "output", "net": format!("n{count}"), "at": [-12, 12],
             "load": {"kind": "resistive", "resistance": "1Meg"}},
        ],
    })
    .to_string();
    Circuit::from_json(&text).unwrap_or_else(|said| panic!("{said}"))
}

/// A circuit too large for a live model is told so when it is compiled,
/// with the limit, which is ours. It was told nothing until an engine
/// was handed the model and would not take its bytes: with more than 64
/// controls in words about positions, and past some five hundred
/// capacitors as "the model says it is larger than a model is".
#[test]
fn a_circuit_past_a_models_size_is_told_so_when_it_is_compiled() {
    let compile =
        |circuit: &Circuit| live::compile_stepping(circuit, Library::generic(), 48_000.0, Some(1));
    let most = compile(&chain("divider", 64)).unwrap_or_else(|said| panic!("{said:?}"));
    assert_eq!(most.controls.len(), 64);
    // What is compiled is what an engine takes.
    daudio_live::Compiled::from_bytes(&most.model.to_bytes()).unwrap();
    let said = compile(&chain("divider", 65)).unwrap_err();
    assert_eq!(
        said,
        [
            "the circuit has 65 controls, and a live model is turned by 64 at most, which is a \
          limit of ours"
        ]
    );
    let said = compile(&chain("lowpass", 520)).unwrap_err().join("\n");
    assert!(
        said.starts_with("the circuit is larger than a live model may be: its 520 capacitors")
            && said.contains("matrices of 521 by 522 numbers")
            && said.ends_with("262144 at most, which is a limit of ours"),
        "{said}"
    );
    compile(&chain("lowpass", 200)).unwrap_or_else(|said| panic!("{said:?}"));
}

/// A line stage: an op-amp between supplies of so many volts either
/// side of the ground, with a gain of two. Made by hand: at 15 V it is
/// a circuit that a volt does nothing to, and at 1.65 V one whose
/// op-amp has next to no room.
fn line_stage(volts: &str) -> Circuit {
    let mut making = Making::new();
    making.net("n0", "signal");
    making.two("R", "resistor", "100k", "n0", "com");
    making.two("R", "resistor", "10k", "n1", "fb");
    making.two("R", "resistor", "10k", "fb", "com");
    making.add(
        "U",
        "opamp",
        json!({ "model": "OPAMP_AUDIO" }),
        json!({"+": "n0", "-": "fb", "out": "n1", "v+": "plus", "v-": "minus"}),
    );
    let mut nets = making.nets;
    for net in &mut nets {
        if net["name"] == "plus" || net["name"] == "minus" {
            net["class"] = json!("supply");
        }
    }
    let text = json!({
        "format": 1,
        "name": "Line stage",
        "components": making.components,
        "nets": nets,
        "controls": [],
        "ports": [
            {"name": "desk", "kind": "input", "net": "n0", "at": [-12, 0],
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "next", "kind": "output", "net": "n1", "at": [-12, 12],
             "load": {"kind": "resistive", "resistance": "10k"}},
            {"name": "up", "kind": "supply", "net": "plus", "voltage": volts, "at": [-12, 24]},
            {"name": "down", "kind": "supply", "net": "minus", "voltage": format!("-{volts}"),
             "at": [-12, 36]},
        ],
    })
    .to_string();
    Circuit::from_json(&text).unwrap_or_else(|said| panic!("{said}"))
}

/// The levels a model is held at follow the circuit. They were 10 mV,
/// 100 mV and 1 V for every circuit, a guitar's: a line stage on 15 V
/// either side gives two volts of one, as clean as it gives twenty
/// millivolts, so that its clipping was held to nothing. They are
/// raised until the circuit bends the largest, and what it does at its
/// supplies is ngspice's too.
#[tokio::test]
async fn a_circuit_that_a_volt_does_not_bend_is_held_where_it_does() {
    let circuit = line_stage("15");
    let compiled = live::compile_stepping(&circuit, Library::generic(), 48_000.0, None)
        .unwrap_or_else(|said| panic!("{said:?}"));
    assert_eq!(compiled.levels, live::LEVELS.map(|level| level * 10.0));
    assert!(
        compiled.advice.contains("of up to 10 V peak"),
        "{}",
        compiled.advice
    );
    // The generated ones with a pedal's supply bend a volt, and are
    // held at the levels they were.
    let (pedal, _) = generated(5);
    let pedal = live::compile_stepping(&pedal, Library::generic(), 48_000.0, None).unwrap();
    assert_eq!(pedal.levels, live::LEVELS);
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let sounds = daudio_server::sounds::Library::starter_only();
    let bent = live::bent(
        &runner,
        Library::generic(),
        &sounds,
        &circuit,
        Path::new(directory.path()),
        &ProjectPath::root(),
        48_000.0,
        None,
    )
    .await
    .unwrap_or_else(|said| panic!("{said:?}"));
    for one in &bent {
        eprintln!(
            "the line stage at {} V: {:.3} dB of the fundamental, {:.3} dB of the harmonics, \
             {:.2} % of distortion in ngspice",
            one.level,
            one.fundamental,
            one.harmonics,
            100.0 * one.thd_ngspice
        );
    }
    assert_eq!(
        bent.iter().map(|one| one.level).collect::<Vec<_>>(),
        [0.1, 1.0, 10.0]
    );
    // At a volt ngspice finds it clean, and at ten it is into its
    // supplies: 20 V asked of 15.
    assert!(
        bent[1].thd_ngspice < 0.001 && bent[2].thd_ngspice > 0.05,
        "{bent:?}"
    );
    assert!(bent.iter().all(|one| one.meets), "{bent:?}");
    assert!(
        live::bent_said(&bent, live::TONE, 8, 48_000.0).contains("sine of 0.1 V, 1 V, 10 V peak")
    );
}

/// A stage round an op-amp between supplies of so many volts either
/// side of the ground, with a gain of one more than `feedback` over
/// `foot`, from a source of a kind, and anything between the input and
/// the op-amp that `before` adds (it is given the input's net and
/// gives the one the op-amp's input is on).
fn gain_stage(
    volts: &str,
    (feedback, foot): (&str, &str),
    source: &Value,
    before: impl FnOnce(&mut Making) -> &'static str,
) -> Circuit {
    let mut making = Making::new();
    making.net("n0", "signal");
    making.two("R", "resistor", "100k", "n0", "com");
    let plus = before(&mut making);
    making.two("R", "resistor", feedback, "n1", "fb");
    making.two("R", "resistor", foot, "fb", "com");
    making.add(
        "U",
        "opamp",
        json!({ "model": "OPAMP_LOWNOISE" }),
        json!({"+": plus, "-": "fb", "out": "n1", "v+": "plus", "v-": "minus"}),
    );
    let mut nets = making.nets;
    for net in &mut nets {
        if net["name"] == "plus" || net["name"] == "minus" {
            net["class"] = json!("supply");
        }
    }
    let text = json!({
        "format": 1,
        "name": "A stage with gain",
        "components": making.components,
        "nets": nets,
        "controls": [],
        "ports": [
            {"name": "from", "kind": "input", "net": "n0", "at": [-12, 0], "source": source},
            {"name": "next", "kind": "output", "net": "n1", "at": [-12, 12],
             "load": {"kind": "resistive", "resistance": "10k"}},
            {"name": "up", "kind": "supply", "net": "plus", "voltage": volts, "at": [-12, 24]},
            {"name": "down", "kind": "supply", "net": "minus", "voltage": format!("-{volts}"),
             "at": [-12, 36]},
        ],
    })
    .to_string();
    Circuit::from_json(&text).unwrap_or_else(|said| panic!("{said}"))
}

/// The levels a model is held at follow where the circuit starts to
/// bend, both ways, from a guitar's as the default, and the answer
/// says which they are and why. They were only ever raised:
///
/// - a stage as a power amplifier's, a gain of 23 between 60 V either
///   side, does not bend a volt: raised, as a line stage's are;
/// - a head amplifier's, a gain of 4700 on 15 V, bends ten millivolts
///   already, and was held nowhere that it is clean: lowered until the
///   smallest is not bent, unless its input is said to be a guitar's
///   pickup, which gives what a guitar gives;
/// - a phono stage's, a gain of 1000, is clean at 10 mV and is asked a
///   thousand volts at 1 V. Nothing in a circuit says how large its
///   input is, so the levels stay a guitar's, said to be that, and the
///   check takes the levels its input does give;
/// - a stage behind a divider of a hundred does not bend a hundred
///   volts: the levels stop where they are raised to at most, and the
///   answer says that its clipping is held to nothing.
#[tokio::test]
async fn the_levels_follow_where_a_circuit_starts_to_bend_and_say_why() {
    let line = json!({"kind": "line", "resistance": "600"});
    let pickup = json!({
        "kind": "pickup", "resistance": "6k", "inductance": "2.5", "capacitance": "500p",
    });
    let straight = |_: &mut Making| "n0";
    let compiled = |circuit: &Circuit| {
        live::compile_stepping(circuit, Library::generic(), 48_000.0, None)
            .unwrap_or_else(|said| panic!("{said:?}"))
    };
    let power = compiled(&gain_stage("60", ("22k", "1k"), &line, straight));
    assert_eq!(power.levels, [0.1, 1.0, 10.0]);
    assert_eq!(
        power.levels_said,
        "The levels are 100 mV, 1.00 V, 10.0 V, the usual ones (a guitar's, 10.0 mV, 100 mV, \
         1.00 V) raised to where the circuit bends the largest: less than 1 % of what comes \
         out of it for 1.00 V is harmonics. They are assumed: its input states no level \
         (`level`, the largest its source gives)."
    );
    let head = gain_stage("15", ("47k", "10"), &line, straight);
    let lowered = compiled(&head);
    assert_eq!(lowered.levels, [0.001, 0.01, 0.1]);
    assert_eq!(
        lowered.levels_said,
        "The levels are 1.00 mV, 10.0 mV, 100 mV, the usual ones (a guitar's, 10.0 mV, 100 mV, \
         1.00 V) lowered to where the circuit does not bend the smallest: it bends 10.0 mV \
         already, and its input is not said to be a guitar's pickup. `--levels` states others. \
         They are assumed: its input states no level (`level`, the largest its source gives)."
    );
    assert!(
        lowered.advice.contains("of up to 0.1 V peak"),
        "{}",
        lowered.advice
    );
    let guitar = compiled(&gain_stage("15", ("47k", "10"), &pickup, straight));
    assert_eq!(guitar.levels, live::LEVELS);
    assert_eq!(
        guitar.levels_said,
        "The levels are the usual 10.0 mV, 100 mV, 1.00 V, a guitar's, which its input is said \
         to be: the circuit bends the largest of them. `--levels` states others. They are \
         assumed: its input states no level (`level`, the largest its source gives)."
    );
    let phono = gain_stage("15", ("100k", "100"), &line, straight);
    let as_usual = compiled(&phono);
    assert_eq!(as_usual.levels, live::LEVELS);
    assert_eq!(
        as_usual.levels_said,
        "The levels are the usual 10.0 mV, 100 mV, 1.00 V, a guitar's: the circuit bends the \
         largest of them. `--levels` states others. They are assumed: its input states no \
         level (`level`, the largest its source gives)."
    );
    let behind = compiled(&gain_stage("15", ("10k", "10k"), &line, |making| {
        making.two("R", "resistor", "99k", "n0", "low");
        making.two("R", "resistor", "1k", "low", "com");
        "low"
    }));
    assert_eq!(behind.levels, [1.0, 10.0, 100.0]);
    assert!(
        behind.levels_said.contains(
            "raised 100 times, the most they are raised, which is a limit of ours: the circuit \
             does not bend the largest of them either"
        ) && behind
            .levels_said
            .contains("so what it does when it clips is held to nothing"),
        "{}",
        behind.levels_said
    );
    // An input that states the largest its source gives is held at
    // that, a tenth and a hundredth of it, and nothing is moved: the
    // stage a volt does not bend is held at a volt if that is the most
    // it is given, and the one that ten millivolts bend at a volt if a
    // volt is what goes into it. Each says that it was stated, and what
    // that leaves unheld.
    let stating = |circuit: &Circuit, level: &str| {
        let mut circuit = circuit.clone();
        let input = circuit
            .ports
            .iter_mut()
            .find(|port| port.kind == "input")
            .unwrap();
        input.level = Some(level.to_owned());
        assert_eq!(circuit.problems(), []);
        compiled(&circuit)
    };
    let quiet = stating(&gain_stage("60", ("22k", "1k"), &line, straight), "1");
    assert_eq!(quiet.levels, [0.01, 0.1, 1.0]);
    assert!(
        quiet.levels_said.starts_with(
            "The levels are 10.0 mV, 100 mV, 1.00 V, as stated: the largest the source of its \
             input "
        ) && quiet
            .levels_said
            .contains("gives (its `level`), a tenth and a hundredth of it.")
            && quiet.levels_said.contains(
                "The circuit does not bend the largest of them (less than 1 % of what comes \
                 out is harmonics), so what it does when it clips is held to nothing, which is \
                 as its input is stated."
            )
            && !quiet.levels_said.contains("assumed"),
        "{}",
        quiet.levels_said
    );
    let driven = stating(&head, "1");
    assert_eq!(driven.levels, [0.01, 0.1, 1.0]);
    assert!(
        driven.levels_said.contains("as stated")
            && driven
                .levels_said
                .contains("The circuit bends the smallest of them too"),
        "{}",
        driven.levels_said
    );
    let cartridge = stating(&head, "300u");
    assert_eq!(cartridge.levels, [0.000_003, 0.000_03, 0.0003]);
    assert!(
        cartridge
            .levels_said
            .starts_with("The levels are 3.00 µV, 30.0 µV, 300 µV, as stated"),
        "{}",
        cartridge.levels_said
    );
    // What is asked that is no three levels is refused in words.
    for (levels, said) in [
        ([0.1, 0.1, 1.0], "from the smallest to the largest"),
        ([0.0, 0.1, 1.0], "three voltages above nothing"),
    ] {
        let asked = live::Asked {
            levels: Some(levels),
            ..live::Asked::default()
        };
        assert!(asked.problem().unwrap().contains(said));
    }
    if !ngspice() {
        return;
    }
    // The phono stage at the levels a cartridge gives, which whoever
    // asks states: half a millivolt, five and fifty, the last past
    // where its 13.7 V of swing end. And the head amplifier at the
    // levels it was lowered to.
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let sounds = daudio_server::sounds::Library::starter_only();
    // And the phono stage that states those levels itself, held at
    // them with nothing asked.
    let mut states = phono.clone();
    for port in &mut states.ports {
        if port.kind == "input" {
            port.level = Some("50m".to_owned());
        }
    }
    for (name, circuit, asked, levels) in [
        (
            "the phono stage that states its level",
            &states,
            live::Asked::default(),
            [0.0005, 0.005, 0.05],
        ),
        (
            "the phono stage",
            &phono,
            live::Asked {
                levels: Some([0.0005, 0.005, 0.05]),
                ..live::Asked::default()
            },
            [0.0005, 0.005, 0.05],
        ),
        (
            "the head amplifier",
            &head,
            live::Asked::default(),
            [0.001, 0.01, 0.1],
        ),
    ] {
        let bent = live::bent_with(
            &runner,
            Library::generic(),
            &sounds,
            circuit,
            Path::new(directory.path()),
            &ProjectPath::root(),
            48_000.0,
            None,
            asked,
        )
        .await
        .unwrap_or_else(|said| panic!("{name}: {said:?}"));
        for one in &bent {
            eprintln!(
                "{name} at {} V: {:.3} dB of the fundamental, {:.3} dB of the harmonics, \
                 {:.2} % of distortion in ngspice",
                one.level,
                one.fundamental,
                one.harmonics,
                100.0 * one.thd_ngspice
            );
        }
        assert_eq!(
            bent.iter().map(|one| one.level).collect::<Vec<_>>(),
            levels,
            "{name}"
        );
        // Clean at the smallest, bent at the largest, and the model's
        // within the limit at each.
        assert!(
            bent[0].thd_ngspice < live::BENDS && bent[2].thd_ngspice > live::BENDS,
            "{name}: {bent:?}"
        );
        assert!(bent.iter().all(|one| one.meets), "{name}: {bent:?}");
    }
}

/// An op-amp on 3.3 V in all. The op-amp that comes with the app stops
/// 1.3 V short of each supply, a figure of its kind (a 4558, which
/// wants four volts either side at least) and not of a circuit. On
/// 1.65 V either side that leaves it 0.35 V each way, and its two
/// clamps, which are diodes and give way softly, both conduct a little
/// at rest: its gain of two is 0.57, and a volt comes out as an eighth
/// of one. The audit read the figure as one that might be ours for our
/// circuits' supplies. It is the part's, said in the library's line
/// for it, and what it does below the supply its kind runs on is the
/// same in ngspice and in the live model: nothing is tuned here, and a
/// part that goes to its supplies states its own swing in its record.
#[tokio::test]
async fn an_op_amp_with_next_to_no_room_is_ngspices_too() {
    if !ngspice() {
        return;
    }
    let circuit = line_stage("1.65");
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let sounds = daudio_server::sounds::Library::starter_only();
    let compiled = live::compile_stepping(&circuit, Library::generic(), 48_000.0, None).unwrap();
    assert_eq!(compiled.levels, live::LEVELS);
    let held = live::check(
        &runner,
        Library::generic(),
        &sounds,
        &circuit,
        Path::new(directory.path()),
        &ProjectPath::root(),
        48_000.0,
        None,
    )
    .await
    .unwrap_or_else(|said| panic!("{said:?}"));
    assert!(held.iter().all(|one| one.meets), "{held:?}");
    let bent = live::bent(
        &runner,
        Library::generic(),
        &sounds,
        &circuit,
        Path::new(directory.path()),
        &ProjectPath::root(),
        48_000.0,
        None,
    )
    .await
    .unwrap_or_else(|said| panic!("{said:?}"));
    for one in &bent {
        eprintln!(
            "the op-amp on 3.3 V at {} V: {:.3} V out in ngspice and {:.3} V live, {:.3} dB of \
             the harmonics, {:.2} % of distortion in ngspice",
            one.level,
            one.out_ngspice,
            one.out_live,
            one.harmonics,
            100.0 * one.thd_ngspice
        );
    }
    assert!(bent.iter().all(|one| one.meets), "{bent:?}");
    // In ngspice it has less than its gain of two at ten millivolts,
    // and at a volt no more than the room it has.
    assert!(
        bent[0].out_ngspice < 0.01 && bent[2].out_ngspice < 0.35,
        "{bent:?}"
    );
    assert!(bent[2].thd_ngspice > 0.2, "{bent:?}");
}

/// A stage with a gain of two round an op-amp on one supply of so many
/// volts, biased half way: the op-amp is a part of the catalogue, with
/// the model written from what its record states.
fn single_supply_stage(volts: &str, part: &str) -> Circuit {
    let mut making = Making::new();
    making.net("n0", "signal");
    making.two("C", "capacitor", "100n", "n0", "half");
    making.two("R", "resistor", "100k", "rail", "half");
    making.two("R", "resistor", "100k", "half", "com");
    making.two("R", "resistor", "10k", "n1", "fb");
    making.two("R", "resistor", "10k", "fb", "foot");
    making.two("C", "capacitor", "10u", "foot", "com");
    making.add(
        "U",
        "opamp",
        json!({ "part": part }),
        json!({"+": "half", "-": "fb", "out": "n1", "v+": "rail", "v-": "com"}),
    );
    making.two("C", "capacitor", "1u", "n1", "n2");
    making.two("R", "resistor", "100k", "n2", "com");
    let mut nets = making.nets;
    for net in &mut nets {
        if net["name"] == "rail" {
            net["class"] = json!("supply");
        }
    }
    let text = json!({
        "format": 1,
        "name": "One supply",
        "components": making.components,
        "nets": nets,
        "controls": [],
        "ports": [
            {"name": "sensor", "kind": "input", "net": "n0", "at": [-12, 0],
             "source": {"kind": "line", "resistance": "600"}},
            {"name": "next", "kind": "output", "net": "n2", "at": [-12, 12],
             "load": {"kind": "resistive", "resistance": "100k"}},
            {"name": "cell", "kind": "supply", "net": "rail", "voltage": volts, "at": [-12, 24]},
        ],
    })
    .to_string();
    Circuit::from_json(&text).unwrap_or_else(|said| panic!("{said}"))
}

/// An op-amp of the catalogue whose record states its speed and
/// nothing of how near its supplies its output goes, as most records
/// do, with the model written from it; `swing` adds that figure.
fn op_amp_stated(swing: Option<&str>) -> (daudio_core::parts::Part, Library) {
    let mut part = daudio_core::parts::Part {
        id: "RAIL-TO-RAIL".to_owned(),
        kind: "opamp".to_owned(),
        model: "RAIL_TO_RAIL_LIVE".to_owned(),
        ..daudio_core::parts::Part::default()
    };
    part.params.insert("gbw".to_owned(), "1Meg".to_owned());
    part.params.insert("slew".to_owned(), "0.6".to_owned());
    if let Some(swing) = swing {
        part.params.insert("swing".to_owned(), swing.to_owned());
    }
    let mut record = daudio_server::reduce::stated(&part, "2026-12-29").unwrap();
    record.of.clone_from(&part.model);
    let ours = Library::parse(&format!(
        "*> for: opamp; what: an op-amp as its record states it\n{}\n",
        record.card(&part.model)
    ))
    .unwrap();
    let library = Library::default()
        .with(
            Library::generic()
                .models()
                .cloned()
                .chain(ours.models().cloned()),
        )
        .unwrap();
    part.live = Some(record);
    (part, library)
}

/// How many times larger a 1 kHz sine of 10 mV comes out of a model.
fn gain_at_ten_millivolts(model: &daudio_live::Compiled) -> f64 {
    let rate = model.rate;
    let mut runtime = daudio_live::Runtime::new(model.clone());
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let input: Vec<f64> = (0..(0.2 * rate) as usize)
        .map(|n| 0.01 * (std::f64::consts::TAU * live::TONE * n as f64 / rate).sin())
        .collect();
    let mut output = vec![0.0; input.len()];
    runtime.process(&input, &mut output);
    let tail = &output[output.len() - 4800..];
    daudio_dsp::tone::harmonics(tail, rate, live::TONE, 2).fundamental / 0.01
}

/// An op-amp whose record states no swing is written with ours, a
/// usual audio op-amp's 1.5 V short of each supply
/// (`reduce::OURS`), and its record says so. What nothing said is what
/// that does in the circuit it is put in: on one supply of 3.3 V it
/// leaves the output 0.3 V, and the stage's gain of two is next to
/// nothing, in ngspice too since both run the one model; on 2.7 V the
/// two limits cross. Wherever the part is used that is now said with
/// the supplies the circuit gives it, and with what to state; with the
/// part's own swing in its record the stage has its gain, and nothing
/// of ours is in it to say.
#[test]
fn an_op_amp_given_our_swing_says_what_that_leaves_it_between_its_supplies() {
    let said_of = |volts: &str, swing: Option<&str>| {
        let (part, library) = op_amp_stated(swing);
        let circuit = single_supply_stage(volts, &part.id);
        let parts = [part];
        let ready = live::ready(&circuit, &library, &parts);
        let mut compiled = live::compile_stepping(&ready.circuit, &ready.playing, 48_000.0, None)
            .unwrap_or_else(|said| panic!("{said:?}"));
        live::told(&mut compiled, &ready, &parts);
        let from = compiled
            .taken
            .iter()
            .find(|taken| taken.kind == "opamp")
            .unwrap()
            .from
            .clone();
        (gain_at_ten_millivolts(&compiled.model), from)
    };
    // Ours on 3.3 V: the stage that is to double gives a small part of
    // what goes in.
    let (gain, said) = said_of("3.3", None);
    eprintln!("our swing on 3.3 V: a gain of {gain:.3} where 2 is asked");
    assert!(gain < 1.0, "{gain}");
    assert!(
        said.contains(
            "how far its output stops short of each supply, 1.50 V, is ours and not \
             RAIL-TO-RAIL's, whose record states no `swing`: between the 3.30 V of its \
             supplies here that leaves its output 300 mV, less than half of them, and where it \
             stops is our figure's doing and not the part's; state the part's own (`daudio \
             parts edit RAIL-TO-RAIL --set swing=...`, then `daudio parts live RAIL-TO-RAIL \
             --stated`)"
        ),
        "{said}"
    );
    // On 2.7 V the limits cross.
    let (gain, said) = said_of("2.7", None);
    eprintln!("our swing on 2.7 V: a gain of {gain:.3}");
    assert!(gain < 0.5, "{gain}");
    assert!(
        said.contains(
            "between the 2.70 V of its supplies here that leaves its output no room at all, \
             its two limits cross"
        ),
        "{said}"
    );
    // On 30 V it has most of them, and that is said without alarm. The
    // gain is two less what the source's 600 ohms lose into the 50 k of
    // the two resistors that bias the input.
    let doubled = 2.0 * 50e3 / 50.6e3;
    let (gain, said) = said_of("30", None);
    assert!((gain - doubled).abs() < 0.01, "{gain}");
    assert!(
        said.ends_with("between the 30.0 V of its supplies here that leaves its output 27.0 V"),
        "{said}"
    );
    // The part's own swing stated, 50 mV: the stage doubles on 3.3 V,
    // and there is nothing of ours to say.
    let (gain, said) = said_of("3.3", Some("50m"));
    eprintln!("the part's own swing on 3.3 V: a gain of {gain:.3}");
    assert!((gain - doubled).abs() < 0.01, "{gain}");
    assert!(!said.contains("is ours and not"), "{said}");
}

/// Full scale going out follows what the circuit gives. It was four
/// times the largest that goes in whatever the circuit, and the limiter
/// takes nothing to be more than sixteen times full scale
/// (`ends::LOUDEST`): a circuit with more than 36 dB of gain was cut
/// flat by that, not by itself. Some of these are such circuits, two
/// op-amps in a row, and the test says which; with full scale taken
/// from the circuit, a sine as large as the one it was taken with goes
/// out of every one of them untouched by the limiter, and none is
/// quieter than it was for it.
#[test]
fn full_scale_going_out_follows_what_a_generated_circuit_gives() {
    let into = 0.1;
    let mut cut_flat = Vec::new();
    for seed in seeds() {
        let (circuit, kinds) = generated(seed);
        let rate = rate_of(seed);
        let compiled = live::compile_stepping(&circuit, Library::generic(), rate, None)
            .unwrap_or_else(|said| panic!("seed {seed} ({kinds:?}): {said:?}"));
        let scale = live::full_scale(&compiled.model, &compiled.controls, into);
        assert!(scale >= live::ROOM * into, "seed {seed}: {scale}");
        let mut runtime = daudio_live::Runtime::new(compiled.model.clone());
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let input: Vec<f64> = (0..(0.01 * rate) as usize + runtime.delay())
            .map(|n| into * (std::f64::consts::TAU * live::TONE * n as f64 / rate).sin())
            .collect();
        let mut output = vec![0.0; input.len()];
        runtime.process(&input, &mut output);
        let peak = output
            .iter()
            .fold(0.0_f64, |peak, volt| peak.max(volt.abs()));
        // As it was: of four times what goes in.
        if peak / (live::ROOM * into) > daudio_live::ends::LOUDEST {
            cut_flat.push(format!(
                "seed {seed} {kinds:?}: {peak:.2} V out, {:.0} times the full scale it had",
                peak / (live::ROOM * into)
            ));
        }
        let mut ends = daudio_live::Ends::new(rate);
        ends.give(&mut output, scale);
        let seen = ends.read();
        assert_eq!(
            seen.limited, 0,
            "seed {seed} ({kinds:?}): {peak} V out of a full scale of {scale} V"
        );
        // And where the circuit gives more than it had room for, it is
        // as loud as can be and no louder.
        if peak > live::ROOM * into {
            assert!(
                (seen.out_peak - daudio_live::CEILING).abs() < 1e-6,
                "seed {seed}: {}",
                seen.out_peak
            );
        }
    }
    eprintln!(
        "cut flat by the limiter's clamp as it was:\n{}",
        cut_flat.join("\n")
    );
    assert!(
        !cut_flat.is_empty(),
        "none of these seeds is a circuit with more than 36 dB of gain any more"
    );
}

#[tokio::test]
async fn the_generated_circuits_are_held_to_ngspice_as_the_references_are() {
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let mut failed = Vec::new();
    for seed in seeds() {
        let (circuit, kinds) = generated(seed);
        // Each at a rate of its own, by its seed, of the usual ones
        // and of ones that are not: no figure of the model is a figure
        // of 48 kHz, or of a list of rates.
        held_as_the_references_are(
            &runner,
            &directory,
            &circuit,
            &format!("seed {seed} {kinds:?}"),
            rate_of(seed),
            &mut failed,
        )
        .await;
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// Holds one circuit to ngspice as the reference circuits are, at a
/// rate, and adds what does not meet the limits to `failed`.
async fn held_as_the_references_are(
    runner: &Runner,
    directory: &TempDir,
    circuit: &Circuit,
    what: &str,
    rate: f64,
    failed: &mut Vec<String>,
) {
    let sounds = daudio_server::sounds::Library::starter_only();
    // Each at a rate of its own, by its seed, of the usual ones
    // and of ones that are not: no figure of the model is a figure
    // of 48 kHz, or of a list of rates.
    let compiled = live::compile(circuit, Library::generic(), rate, None, None)
        .unwrap_or_else(|said| panic!("{what} does not compile: {said:?}"));
    let held = live::check(
        runner,
        Library::generic(),
        &sounds,
        circuit,
        Path::new(directory.path()),
        &ProjectPath::root(),
        rate,
        None,
    )
    .await
    .unwrap_or_else(|said| panic!("{what}: {said:?}"));
    let worst = |of: fn(&live::Held) -> f64| held.iter().map(of).fold(0.0, f64::max);
    eprintln!(
        "{what} at {rate} Hz: {:.3} dB to 10 kHz, {:.3} dB to 20 kHz over {} \
         places",
        worst(|one| one.to_10k),
        worst(|one| one.to_20k),
        held.len()
    );
    assert!(!held.is_empty(), "{what}");
    for one in &held {
        if !(one.meets && one.to_10k.is_finite() && one.to_20k.is_finite()) {
            failed.push(format!(
                "{what}, {} at {}: {} dB to 10 kHz, {} dB to 20 kHz",
                one.control, one.position, one.to_10k, one.to_20k
            ));
        }
    }
    if compiled.model.devices.is_empty() {
        return;
    }
    // Stepping as advised, which is judged by a sine at these same
    // settings against stepping eight times: a circuit that clips
    // hard is advised the steps its harmonics need.
    let bent = live::bent(
        runner,
        Library::generic(),
        &sounds,
        circuit,
        Path::new(directory.path()),
        &ProjectPath::root(),
        rate,
        None,
    )
    .await
    .unwrap_or_else(|said| panic!("{what}: {said:?}"));
    let worst = |of: fn(&live::Bent) -> f64| bent.iter().map(of).fold(0.0, f64::max);
    eprintln!(
        "  bent, stepping {} times a sample: {:.3} dB of the fundamental, {:.3} dB of \
         the harmonics over {} sines",
        compiled.model.over,
        worst(|one| one.fundamental),
        worst(|one| one.harmonics),
        bent.len()
    );
    assert!(bent.len() >= 3, "{what}");
    let missed: Vec<String> = bent
        .iter()
        .filter(|one| !one.meets)
        .map(|one| {
            format!(
                "{what}, {} V with {} at {}: {} dB of the fundamental, \
                 {} dB of the harmonics, stepping {} times",
                one.level,
                one.control,
                one.position,
                one.fundamental,
                one.harmonics,
                compiled.model.over
            )
        })
        .collect();
    failed.extend(missed);
}

/// A node that only junctions hold is solved for as any other is: a
/// transistor stacked on another, a pair, a JFET on a JFET, an emitter
/// on a diode. Such a circuit was refused, by the name of a part whose
/// node it was. Each seed's is held to ngspice as the references are,
/// to the limits the product states.
#[tokio::test]
async fn circuits_with_nodes_that_only_junctions_hold_are_held_to_ngspice() {
    const OF_THESE: [&str; 4] = ["cascode", "pair", "stacked", "raised"];
    // Those of the first twenty-four that have such a stage, which is
    // eighteen, with every kind among them; `DAUDIO_STACK_SEED=S` asks
    // for one.
    let seeds: Vec<u64> = match std::env::var("DAUDIO_STACK_SEED") {
        Ok(one) => vec![one.parse().expect("DAUDIO_STACK_SEED is a number")],
        Err(_) => (1..=24)
            .filter(|seed| stacks(*seed).1.iter().any(|kind| OF_THESE.contains(kind)))
            .collect(),
    };
    if seeds.len() > 1 {
        let met: std::collections::BTreeSet<&str> =
            seeds.iter().flat_map(|seed| stacks(*seed).1).collect();
        assert!(OF_THESE.iter().all(|kind| met.contains(kind)), "{met:?}");
        assert_eq!(seeds.len(), 18);
    }
    assert_eq!(stacks(4).0.to_json(), stacks(4).0.to_json());
    if !ngspice() {
        return;
    }
    let directory = TempDir::new().unwrap();
    let runner = runner(&directory);
    let mut failed = Vec::new();
    for seed in seeds {
        let (circuit, kinds) = stacks(seed);
        held_as_the_references_are(
            &runner,
            &directory,
            &circuit,
            &format!("stack {seed} {kinds:?}"),
            rate_of(seed),
            &mut failed,
        )
        .await;
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
