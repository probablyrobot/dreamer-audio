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
    let mut drawn = Drawn::new(seed);
    let mut making = Making::new();
    let volts = drawn.one(&["5", "9", "12", "18", "24"]);
    let stages = 1 + drawn.below(4);
    let mut kinds = Vec::new();
    let mut needs = (false, false);
    making.net("n0", "signal");
    for stage in 0..stages {
        let (from, to) = (format!("n{stage}"), format!("n{}", stage + 1));
        let kind = drawn.one(&[
            "lowpass",
            "highpass",
            "divider",
            "clipper",
            "transistor",
            "opamp",
            "jfet",
            "coil",
            "bright",
        ]);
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
        "name": format!("Seed {seed}"),
        "components": making.components,
        "nets": nets,
        "controls": making.controls,
        "ports": ports,
    })
    .to_string();
    let circuit = Circuit::from_json(&text).unwrap_or_else(|said| panic!("seed {seed}: {said}"));
    (circuit, kinds)
}

/// How many seeds: the first twenty-four, which take about a minute;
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
    assert!(live::bent_said(&bent).contains("sine of 0.1 V, 1 V, 10 V peak"));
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
        let rate = live::RATES[usize::try_from(seed).unwrap() % live::RATES.len()];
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
    let sounds = daudio_server::sounds::Library::starter_only();
    let mut failed = Vec::new();
    for seed in seeds() {
        let (circuit, kinds) = generated(seed);
        // Each at one of the rates live play has, by its seed: no
        // figure of the model is a figure of 48 kHz.
        let rate = live::RATES[usize::try_from(seed).unwrap() % live::RATES.len()];
        let compiled = live::compile(&circuit, Library::generic(), rate, None, None)
            .unwrap_or_else(|said| panic!("seed {seed} ({kinds:?}) does not compile: {said:?}"));
        let held = live::check(
            &runner,
            Library::generic(),
            &sounds,
            &circuit,
            Path::new(directory.path()),
            &ProjectPath::root(),
            rate,
            None,
        )
        .await
        .unwrap_or_else(|said| panic!("seed {seed} ({kinds:?}): {said:?}"));
        let worst = |of: fn(&live::Held) -> f64| held.iter().map(of).fold(0.0, f64::max);
        eprintln!(
            "seed {seed} {kinds:?} at {rate} Hz: {:.3} dB to 10 kHz, {:.3} dB to 20 kHz over {} \
             places",
            worst(|one| one.to_10k),
            worst(|one| one.to_20k),
            held.len()
        );
        assert!(!held.is_empty(), "seed {seed}");
        for one in &held {
            if !(one.meets && one.to_10k.is_finite() && one.to_20k.is_finite()) {
                failed.push(format!(
                    "seed {seed} {kinds:?}, {} at {}: {} dB to 10 kHz, {} dB to 20 kHz",
                    one.control, one.position, one.to_10k, one.to_20k
                ));
            }
        }
        if compiled.model.devices.is_empty() {
            continue;
        }
        // Stepping as advised, which is judged by a sine at these same
        // settings against stepping eight times: a circuit that clips
        // hard is advised the steps its harmonics need.
        let bent = live::bent(
            &runner,
            Library::generic(),
            &sounds,
            &circuit,
            Path::new(directory.path()),
            &ProjectPath::root(),
            rate,
            None,
        )
        .await
        .unwrap_or_else(|said| panic!("seed {seed} ({kinds:?}): {said:?}"));
        let worst = |of: fn(&live::Bent) -> f64| bent.iter().map(of).fold(0.0, f64::max);
        eprintln!(
            "  bent, stepping {} times a sample: {:.3} dB of the fundamental, {:.3} dB of \
             the harmonics over {} sines",
            compiled.model.over,
            worst(|one| one.fundamental),
            worst(|one| one.harmonics),
            bent.len()
        );
        assert!(bent.len() >= 3, "seed {seed}");
        let missed: Vec<String> = bent
            .iter()
            .filter(|one| !one.meets)
            .map(|one| {
                format!(
                    "seed {seed} {kinds:?}, {} V with {} at {}: {} dB of the fundamental, \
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
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
