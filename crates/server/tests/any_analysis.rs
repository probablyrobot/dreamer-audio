//! The analyses and the measurements on circuits that are not ours: an
//! oscillator, which has no input; a stage on supplies a pedal has not;
//! one that carries less than a microamp; one fed by a part and not a
//! port. Each was made for a finding of the audit of issue #206, where
//! what the workbench did had been written with a pedal in mind, and
//! holds what it does now. The ground is `earth` and nothing here has a
//! name a reference circuit has.
use std::collections::BTreeMap;
use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::analysis::Analysis;
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_server::sim::analyses::run_on;
use daudio_server::sim::report::{Report, RunError};
use daudio_server::sim::{Ngspice, Runner};
use serde_json::{Value, json};
use tempfile::TempDir;

struct Bench {
    directory: TempDir,
    runner: Runner,
}

impl Bench {
    fn new() -> Self {
        let directory = TempDir::new().unwrap();
        let runner = Runner::with(Ngspice::find(), directory.path().join("kept"), |_| {});
        Self { directory, runner }
    }
    async fn run(&self, circuit: &Circuit, settings: Value) -> Result<Report, RunError> {
        let mut settings = settings;
        if settings.get("name").is_none() {
            settings["name"] = json!("tried");
        }
        let analysis: Analysis = serde_json::from_value(settings).unwrap();
        run_on(
            &self.runner,
            Library::generic(),
            &daudio_server::sounds::Library::starter_only(),
            circuit.clone(),
            Path::new(self.directory.path()),
            &ProjectPath::root(),
            &analysis,
        )
        .await
    }
    /// What was measured, each with its note, and what was not.
    async fn measured(
        &self,
        circuit: &Circuit,
        conditions: Value,
        names: &[&str],
    ) -> (BTreeMap<String, (f64, String)>, Vec<String>) {
        let conditions = serde_json::from_value(conditions).unwrap();
        let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        let found = daudio_server::measure::measure(
            &self.runner,
            Library::generic(),
            circuit,
            Path::new(self.directory.path()),
            &ProjectPath::root(),
            &conditions,
            &names,
        )
        .await
        .unwrap_or_else(|error| panic!("{}: {error}", circuit.name));
        (
            found
                .values
                .into_iter()
                .map(|value| (value.quantity, (value.value, value.note)))
                .collect(),
            found.missing,
        )
    }
}

/// Parts on nets: `(ref, kind, more, pins)`; the ground is `earth`.
fn circuit(
    name: &str,
    parts: &[(&str, &str, Value, Value)],
    supplies: &[&str],
    ports: Value,
) -> Circuit {
    let mut nets = vec![json!({"name": "earth", "class": "ground"})];
    let mut components = Vec::new();
    for (at, (reference, kind, more, pins)) in parts.iter().enumerate() {
        let mut part = json!({"ref": reference, "kind": kind, "pins": pins,
            "at": [12 * (at / 6) as i64, 12 * (at % 6) as i64]});
        for (k, v) in more.as_object().unwrap() {
            part[k] = v.clone();
        }
        for net in pins.as_object().unwrap().values().filter_map(Value::as_str) {
            if !nets.iter().any(|n| n["name"] == net) {
                let class = if supplies.contains(&net) {
                    "supply"
                } else {
                    "signal"
                };
                nets.push(json!({"name": net, "class": class}));
            }
        }
        components.push(part);
    }
    let text =
        json!({"format": 1, "name": name, "components": components, "nets": nets, "ports": ports})
            .to_string();
    Circuit::from_json(&text).unwrap_or_else(|said| panic!("{name}: {said}"))
}

fn v(value: &str) -> Value {
    json!({ "value": value })
}
fn m(model: &str) -> Value {
    json!({ "model": model })
}
fn two(a: &str, b: &str) -> Value {
    json!({"1": a, "2": b})
}

fn oscillator() -> Circuit {
    circuit(
        "Astable",
        &[
            ("R1", "resistor", v("1k"), two("rail", "c1")),
            ("R2", "resistor", v("47k"), two("rail", "b2")),
            ("R3", "resistor", v("47k"), two("rail", "b1")),
            ("R4", "resistor", v("1.2k"), two("rail", "c2")),
            ("C1", "capacitor", v("10n"), two("c1", "b2")),
            ("C2", "capacitor", v("15n"), two("c2", "b1")),
            (
                "Q1",
                "npn",
                m("QN_GP"),
                json!({"c": "c1", "b": "b1", "e": "earth"}),
            ),
            (
                "Q2",
                "npn",
                m("QN_GP"),
                json!({"c": "c2", "b": "b2", "e": "earth"}),
            ),
        ],
        &["rail"],
        json!([
            {"name": "battery", "kind": "supply", "net": "rail", "voltage": "9", "at": [-12, 0]},
            {"name": "wave", "kind": "output", "net": "c2", "at": [-12, 12], "load": {"kind": "resistive", "resistance": "100k"}},
        ]),
    )
}

/// A relaxation oscillator: no input, and at rest it sits balanced.
fn relaxation() -> Circuit {
    circuit(
        "Relaxation",
        &[
            ("R1", "resistor", v("100k"), two("swing", "plus")),
            ("R2", "resistor", v("100k"), two("plus", "earth")),
            ("R3", "resistor", v("47k"), two("swing", "ramp")),
            ("C1", "capacitor", v("10n"), two("ramp", "earth")),
            (
                "U1",
                "opamp",
                m("OPAMP_AUDIO"),
                json!({"+": "plus", "-": "ramp", "out": "swing", "v+": "pos", "v-": "neg"}),
            ),
        ],
        &["pos", "neg"],
        json!([
            {"name": "wave", "kind": "output", "net": "swing", "at": [-12, 12], "load": {"kind": "resistive", "resistance": "100k"}},
            {"name": "up", "kind": "supply", "net": "pos", "voltage": "12", "at": [-12, 24]},
            {"name": "down", "kind": "supply", "net": "neg", "voltage": "-12", "at": [-12, 36]},
        ]),
    )
}

fn buffer(volts: &str) -> Circuit {
    circuit(
        "Buffer",
        &[
            ("R1", "resistor", v("100k"), two("sig", "earth")),
            (
                "U1",
                "opamp",
                m("OPAMP_AUDIO"),
                json!({"+": "sig", "-": "sent", "out": "sent", "v+": "pos", "v-": "neg"}),
            ),
        ],
        &["pos", "neg"],
        json!([
            {"name": "line", "kind": "input", "net": "sig", "at": [-12, 0], "source": {"kind": "line", "resistance": "600"}},
            {"name": "next", "kind": "output", "net": "sent", "at": [-12, 12], "load": {"kind": "resistive", "resistance": "10k"}},
            {"name": "up", "kind": "supply", "net": "pos", "voltage": volts, "at": [-12, 24]},
            {"name": "down", "kind": "supply", "net": "neg", "voltage": format!("-{volts}"), "at": [-12, 36]},
        ]),
    )
}

fn clipper() -> Circuit {
    circuit(
        "Clipper",
        &[
            ("R1", "resistor", v("4.7k"), two("sig", "cut")),
            (
                "D1",
                "diode",
                m("D_SIGNAL"),
                json!({"a": "cut", "k": "earth"}),
            ),
            (
                "D2",
                "diode",
                m("D_SIGNAL"),
                json!({"a": "earth", "k": "cut"}),
            ),
        ],
        &[],
        json!([
            {"name": "line", "kind": "input", "net": "sig", "at": [-12, 0], "source": {"kind": "line", "resistance": "600"}},
            {"name": "next", "kind": "output", "net": "cut", "at": [-12, 12], "load": {"kind": "resistive", "resistance": "1M"}},
        ]),
    )
}

/// A stage on 3 V that carries half a microamp, and works.
fn micropower() -> Circuit {
    circuit(
        "Micropower",
        &[
            ("C1", "capacitor", v("100n"), two("sig", "base")),
            ("R1", "resistor", v("22M"), two("coll", "base")),
            ("R2", "resistor", v("3.3M"), two("cell", "coll")),
            (
                "Q1",
                "npn",
                m("QN_SMALL"),
                json!({"c": "coll", "b": "base", "e": "earth"}),
            ),
            ("C2", "capacitor", v("100n"), two("coll", "sent")),
            (
                "J1",
                "jfet_n",
                m("JN_LOW"),
                json!({"d": "cell", "g": "earth", "s": "src"}),
            ),
            ("R3", "resistor", v("10"), two("src", "earth")),
        ],
        &["cell"],
        json!([
            {"name": "line", "kind": "input", "net": "sig", "at": [-12, 0], "source": {"kind": "line", "resistance": "10k"}},
            {"name": "next", "kind": "output", "net": "sent", "at": [-12, 12], "load": {"kind": "resistive", "resistance": "10M"}},
            {"name": "coin", "kind": "supply", "net": "cell", "voltage": "3", "at": [-12, 24]},
        ]),
    )
}

/// Fed by a voltage source that is a part, not a port.
fn fed_by_part() -> Circuit {
    circuit(
        "Fed by a part",
        &[
            (
                "V1",
                "voltage_source",
                v("12"),
                json!({"+": "fed", "-": "earth"}),
            ),
            ("R1", "resistor", v("120"), two("fed", "mid")),
            ("R2", "resistor", v("120"), two("mid", "earth")),
            ("C1", "capacitor", v("1u"), two("sig", "mid")),
        ],
        &[],
        json!([
            {"name": "line", "kind": "input", "net": "sig", "at": [-12, 0], "source": {"kind": "line", "resistance": "600"}},
            {"name": "next", "kind": "output", "net": "mid", "at": [-12, 12], "load": {"kind": "resistive", "resistance": "10k"}},
        ]),
    )
}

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

/// A stage that distorts a middling signal and neither a small one nor
/// a large: two diodes back to back with a resistor across them, and a
/// buffer on 60 V either side after them.
fn dead_zone() -> Circuit {
    circuit(
        "Dead zone",
        &[
            (
                "D1",
                "diode",
                m("D_SIGNAL"),
                json!({"a": "sig", "k": "past"}),
            ),
            (
                "D2",
                "diode",
                m("D_SIGNAL"),
                json!({"a": "past", "k": "sig"}),
            ),
            ("R1", "resistor", v("3.3k"), two("sig", "past")),
            ("R2", "resistor", v("10k"), two("past", "earth")),
            (
                "U1",
                "opamp",
                m("OPAMP_AUDIO"),
                json!({"+": "past", "-": "sent", "out": "sent", "v+": "pos", "v-": "neg"}),
            ),
        ],
        &["pos", "neg"],
        json!([
            {"name": "line", "kind": "input", "net": "sig", "at": [-12, 0],
             "source": {"kind": "line", "resistance": "100"}},
            {"name": "next", "kind": "output", "net": "sent", "at": [-12, 12],
             "load": {"kind": "resistive", "resistance": "10k"}},
            {"name": "up", "kind": "supply", "net": "pos", "voltage": "60", "at": [-12, 24]},
            {"name": "down", "kind": "supply", "net": "neg", "voltage": "-60", "at": [-12, 36]},
        ]),
    )
}

/// The number a line of a summary gives before a unit: `986 Hz`.
fn figure(report: &Report, before: &str, unit: &str) -> f64 {
    let line = report
        .summary
        .iter()
        .find(|line| line.contains(before))
        .unwrap_or_else(|| panic!("no line with `{before}` in {:#?}", report.summary));
    let rest = &line[line.find(before).unwrap() + before.len()..];
    let mut words = rest.split_whitespace();
    let number: f64 = words.next().unwrap().parse().unwrap();
    let scale = match words.next().unwrap().trim_end_matches([',', ':', ';', ')']) {
        prefixed if prefixed == unit => 1.0,
        prefixed if prefixed == format!("k{unit}") => 1e3,
        prefixed if prefixed == format!("m{unit}") => 1e-3,
        prefixed if prefixed == format!("µ{unit}") => 1e-6,
        other => panic!("{other} in {line}"),
    };
    number * scale
}

fn column<'a>(report: &'a Report, table: &str, name: &str) -> &'a [f64] {
    &report
        .tables
        .iter()
        .find(|found| found.name == table)
        .unwrap_or_else(|| panic!("no table {table}"))
        .columns
        .iter()
        .find(|found| found.name == name)
        .unwrap_or_else(|| panic!("no column {name}"))
        .values
}

/// An oscillator has no input, and a transient asked for one. With no
/// signal it is the circuit from the moment its supplies are switched
/// on, since at rest an oscillator is balanced and nothing in it moves.
///
/// The relaxation oscillator's frequency is worked out from its values:
/// its capacitor goes between a half of the output's swing one way and a
/// half the other through 47 kΩ, which takes RC·ln 3 each way, so it
/// repeats at 1 / (2 × 47 kΩ × 10 nF × ln 3) = 968 Hz, whatever the
/// swing is. Within 3 %: the op-amp's own inputs load the divider that
/// sets the half, which makes the half a little less and the cycle a
/// little shorter (986 Hz was found).
///
/// The two transistors swap every 0.693 × 47 kΩ × C, with 10 nF one way
/// and 15 nF the other: 1 / (0.693 × 47 kΩ × 25 nF) = 1228 Hz. Within
/// 5 %: 0.693 is for a base that starts a whole supply under where it
/// conducts, and it starts a base's drop less than that under.
#[tokio::test]
async fn a_circuit_with_no_input_is_run_from_its_supplies_switched_on() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    for (circuit, hertz, within) in [
        (relaxation(), 1.0 / (2.0 * 47e3 * 10e-9 * 3f64.ln()), 0.03),
        (oscillator(), 1.0 / (2f64.ln() * 47e3 * 25e-9), 0.05),
    ] {
        let found = bench
            .run(&circuit, json!({"kind": "tran"}))
            .await
            .unwrap_or_else(|error| panic!("{}: {error}", circuit.name));
        let repeats = figure(&found, "repeats at ", "Hz");
        eprintln!(
            "{}: repeats at {repeats} Hz, {hertz:.1} Hz by hand",
            circuit.name
        );
        assert!(
            (repeats / hertz - 1.0).abs() < within,
            "{}: {repeats} Hz, and {hertz} Hz by hand",
            circuit.name
        );
        assert!(
            found
                .notes
                .iter()
                .any(|note| note.contains("has no input to drive")
                    && note.contains("switched on")
                    && note.contains("which is ours")),
            "{:#?}",
            found.notes
        );
        // It starts from nothing: the first supply's own wave is in the
        // table, from nothing to its voltage.
        let supply = circuit
            .ports
            .iter()
            .find(|port| port.kind == "supply")
            .unwrap();
        let wave = column(&found, "waveforms", &supply.name);
        assert_eq!(wave[0], 0.0);
        assert!(wave[wave.len() - 1].abs() > 8.0);
        // No spike of the solver's in it: nothing past the supplies by
        // more than a diode's drop.
        let out = column(&found, "waveforms", "wave");
        let most = out
            .iter()
            .fold(0.0_f64, |most, value| most.max(value.abs()));
        assert!(most < 13.0, "{}: {most} V", circuit.name);
    }
    // A signal has nowhere to go in, and that is said with what does run.
    let refused = bench
        .run(
            &oscillator(),
            json!({"kind": "tran", "signal": {"kind": "sine", "frequency": "1kHz", "amplitude": "1V"}}),
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("no input port with a source to drive")
            && refused.contains("a `tran` with no `signal` is of its supplies being switched on"),
        "{refused}"
    );
    // The limit on a run's points counts the steps ngspice takes, of
    // which such a run has sixteen to a sample: three seconds at
    // 96 kHz is under the limit as samples and over it as steps.
    let long = bench
        .run(&oscillator(), json!({"kind": "tran", "time": "3s"}))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        long.contains("is 4608000 points") && long.contains("at most 4 million"),
        "{long}"
    );
    // What neither repeats nor moves is said to end where it does.
    let still = bench
        .run(&no_input_at_all(), json!({"kind": "tran"}))
        .await
        .unwrap();
    assert!(
        still
            .summary
            .iter()
            .any(|line| line.contains("does not repeat: it ends at 5.97 V")),
        "{:#?}",
        still.summary
    );
}

/// Two resistors across a supply: no input, and nothing that moves. Its
/// output is 12 V over 10 kΩ and then 10 kΩ beside a megohm: 5.97 V.
fn no_input_at_all() -> Circuit {
    circuit(
        "Divider",
        &[
            ("R1", "resistor", v("10k"), two("rail", "half")),
            ("R2", "resistor", v("10k"), two("half", "earth")),
        ],
        &["rail"],
        json!([
            {"name": "battery", "kind": "supply", "net": "rail", "voltage": "12", "at": [-12, 0]},
            {"name": "wave", "kind": "output", "net": "half", "at": [-12, 12],
             "load": {"kind": "resistive", "resistance": "1M"}},
        ]),
    )
}

/// Clipping was looked for from a millivolt to ten volts at the source,
/// and was the first level over the mark.
///
/// A buffer on 18 V either side gives what goes in until its output is
/// 1.3 V from a supply, the model's own figure: 16.7 V, and 16.8 V at
/// the source, whose 600 Ω stand before the 100 kΩ across the input. One
/// percent of distortion is a little above where it starts: between
/// 16.8 V and 18 V. It was "does not clip".
///
/// On 160 V either side it does not clip under the hundred volts a level
/// is looked for up to, and that limit is said.
///
/// The stage with a dead zone is over one percent from 1.8 V to 18 V and
/// under it again above, until its buffer clips 1.3 V under 60 V. Its
/// gain there is 10 kΩ over 10 kΩ and the 100 Ω of the source, the 3.3 kΩ
/// having a diode's drop across it and no more: 58.7 V going out is
/// 59.3 V and a diode's drop at the source, and one percent a little
/// above: between 59.5 V and 64 V. It was 1.78 V.
#[tokio::test]
async fn clipping_is_looked_for_past_ten_volts_and_is_where_the_distortion_stays_over() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let (values, missing) = bench
        .measured(&buffer("18"), json!({}), &["clipping"])
        .await;
    let clips = values["clipping"].0;
    assert!((16.8..18.0).contains(&clips), "{clips} V; {missing:?}");

    let (values, missing) = bench
        .measured(&buffer("160"), json!({}), &["clipping"])
        .await;
    assert!(values.is_empty(), "{values:?}");
    assert!(
        missing[0].contains("up to 100 V at the source: it does not clip there")
            && missing[0].contains("which is a limit of ours"),
        "{missing:?}"
    );

    let (values, _) = bench.measured(&dead_zone(), json!({}), &["clipping"]).await;
    let (clips, note) = &values["clipping"];
    eprintln!("the dead zone clips at {clips} V: {note}");
    assert!((59.5..64.0).contains(clips), "{clips} V");
    assert!(
        note.contains("is also over 1 % at 17.8 V and under")
            && note.contains("that is not clipping"),
        "{note}"
    );
}

/// A transient ran at 96 kHz whatever its tone, so that of a 10 kHz
/// tone's harmonics only three were under half the rate and the rest
/// were left out, or came back as others: two diodes that clip a 2 V
/// sine were given 21.4 % of distortion, and a second harmonic that two
/// diodes the same either way do not make. At a rate twenty times as
/// high they make 28.9 %. With no rate asked for the run is at forty
/// times the tone and says so, and a measurement is the same run.
///
/// Within a hundredth of the figure: at forty times the tone the tenth
/// harmonic and above are not read, which the higher rate does not read
/// either, and what is above half the rate there is 60 dB down.
#[tokio::test]
async fn a_high_tones_distortion_keeps_its_harmonics() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let tone = |rate: Option<&str>| {
        let mut settings = json!({
            "kind": "tran", "time": "10ms",
            "signal": {"kind": "sine", "frequency": "10kHz", "amplitude": "2V"},
        });
        if let Some(rate) = rate {
            settings["rate"] = json!(rate);
        }
        settings
    };
    let usual = bench.run(&clipper(), tone(None)).await.unwrap();
    let high = bench.run(&clipper(), tone(Some("1.92MHz"))).await.unwrap();
    let (found, held) = (figure(&usual, "THD ", "%"), figure(&high, "THD ", "%"));
    eprintln!("10 kHz clipped: {found} % as it comes, {held} % at 1.92 MHz");
    assert!((found / held - 1.0).abs() < 0.01, "{found} % and {held} %");
    assert!(
        usual
            .notes
            .iter()
            .any(|note| note.contains("the run is at 400 kHz and not the usual 96.0 kHz")),
        "{:#?}",
        usual.notes
    );
    assert_eq!(column(&usual, "harmonics", "level").len(), 9);
    // Asked to run at 96 kHz it does, and says what that leaves out.
    let asked = bench.run(&clipper(), tone(Some("96kHz"))).await.unwrap();
    assert!(figure(&asked, "THD ", "%") < 0.8 * held);
    assert!(
        asked.notes.iter().any(|note| note
            .contains("only the second to the 4th harmonic of 10.0 kHz is under half the rate")),
        "{:#?}",
        asked.notes
    );
    // A tone the usual rate has room for runs at it, and says nothing.
    let low = bench
        .run(
            &clipper(),
            json!({"kind": "tran", "signal": {"kind": "sine", "frequency": "1kHz", "amplitude": "2V"}}),
        )
        .await
        .unwrap();
    assert!(low.notes.is_empty(), "{:#?}", low.notes);
    assert_eq!(column(&low, "waveforms", "time").len(), 1921);
    // A measurement at 10 kHz is of the same run.
    let (values, _) = bench
        .measured(
            &clipper(),
            json!({"frequency": "10kHz", "level": "2V"}),
            &["thd"],
        )
        .await;
    // To the three figures the summary gives it in.
    assert!((values["thd"].0 / found - 1.0).abs() < 2e-3, "{values:?}");
    // And with no signal given, the one that is used is said to be the
    // usual, and whose.
    let plain = bench
        .run(&clipper(), json!({"kind": "tran"}))
        .await
        .unwrap();
    assert!(
        plain
            .notes
            .iter()
            .any(|note| note.contains("no `signal` was given")
                && note.contains("1 kHz and 100 mV peak")),
        "{:#?}",
        plain.notes
    );
}

/// At rest a transistor was cut off under a microamp and saturated
/// under 0.2 V, whatever the circuit, and nothing was said of any other
/// kind. This stage runs on 3 V and 0.7 µA with 36 dB of gain: the
/// warning is still made, since nothing in a circuit says how little a
/// stage is meant to carry, and now says that the limit is ours and
/// that such a stage is not at fault. The JFET beside it is named as
/// not judged. What saturated means follows from the transistor's own
/// drive (`daudio_core::results`, with germanium in its test).
#[tokio::test]
async fn what_is_judged_at_rest_says_its_limits_and_what_it_leaves_out() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let rest = bench
        .run(&micropower(), json!({"kind": "op"}))
        .await
        .unwrap();
    assert_eq!(rest.warnings.len(), 1, "{:?}", rest.warnings);
    let said = &rest.warnings[0].message;
    assert!(
        said.starts_with("Q1 is cut off: it carries 7")
            && said
                .contains("which is a limit of ours; a stage meant to carry less is not at fault"),
        "{said}"
    );
    assert!(
        rest.notes.iter().any(|note| note
            .contains("only bipolar transistors and op-amps are judged")
            && note.contains("nothing is said of J1 (an N-channel JFET)")),
        "{:#?}",
        rest.notes
    );
    // It works: the gain is there.
    let gain = bench
        .run(&micropower(), json!({"kind": "ac"}))
        .await
        .unwrap();
    assert!(figure(&gain, "gain from line to next: +", "dB") > 30.0);
    // Both transistors of the oscillator, which rests with both on,
    // are saturated by the rule that follows from their own drive.
    let rest = bench
        .run(&oscillator(), json!({"kind": "op"}))
        .await
        .unwrap();
    assert_eq!(rest.warnings.len(), 2, "{:?}", rest.warnings);
    assert!(
        rest.warnings
            .iter()
            .all(|warning| warning.message.contains("is saturated")
                && warning.message.contains("under half the 72"))
    );
}

/// A supply was a supply port: a circuit fed by a voltage source that
/// is a part was told of no supply and that the part's dissipation
/// could not be worked out, and its supply current was measured as
/// nothing. 12 V across 120 Ω and then 120 Ω beside the 10 kΩ of the
/// load is 12 / (120 + 118.58) = 50.30 mA, and 603.6 mW.
#[tokio::test]
async fn a_source_that_is_a_part_is_a_supply() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let amperes = 12.0 / (120.0 + 1.0 / (1.0 / 120.0 + 1.0 / 10e3));
    let rest = bench
        .run(&fed_by_part(), json!({"kind": "op"}))
        .await
        .unwrap();
    assert!(
        rest.summary
            .iter()
            .any(|line| line == "supplies: V1 at 12.0 V gives 50.3 mA (604 mW)"),
        "{:#?}",
        rest.summary
    );
    assert!(rest.notes.is_empty(), "{:#?}", rest.notes);
    let gives = column(&rest, "supplies", "current")[0];
    assert!((gives / amperes - 1.0).abs() < 1e-6, "{gives} A");
    let (values, missing) = bench
        .measured(
            &fed_by_part(),
            json!({}),
            &["supply_current", "supply_power"],
        )
        .await;
    assert!(missing.is_empty(), "{missing:?}");
    assert!(
        (values["supply_current"].0 / amperes - 1.0).abs() < 1e-6,
        "{values:?}"
    );
    assert!(
        (values["supply_power"].0 / (12.0 * amperes) - 1.0).abs() < 1e-6,
        "{values:?}"
    );
}

/// A sweep's response was read at thirds of an octave from 10 Hz to
/// 25 kHz and no further, whatever the sweep: one from 2 Hz to 40 kHz
/// was told of 9.84 Hz to 25.4 kHz. It is read as far as the sweep goes,
/// but for the third of an octave at each end.
#[tokio::test]
async fn a_sweeps_response_goes_as_far_as_the_sweep() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let swept = bench
        .run(
            &clipper(),
            json!({
                "kind": "tran", "time": "2s", "rate": "192kHz",
                "signal": {"kind": "generator", "wave": "sweep", "start": "2Hz", "stop": "40kHz",
                           "level": "100mV"},
            }),
        )
        .await
        .unwrap();
    let read = column(&swept, "response", "frequency");
    let (first, last) = (read[0], read[read.len() - 1]);
    assert!((2.52..3.2).contains(&first), "{first} Hz");
    assert!((25e3..31.8e3).contains(&last), "{last} Hz");
    // Thirds of an octave, each a third from the last.
    assert!(
        read.windows(2)
            .all(|pair| (pair[1] / pair[0] - 2f64.powf(1.0 / 3.0)).abs() < 1e-9)
    );
}

/// A `load` went on the first output port whatever was measured: with a
/// net named, the net that was read was not the one that was loaded, and
/// nothing said so. 100 Ω on the net at the input, beside the megohm
/// and more the circuit shows there, is what the source then sees.
#[tokio::test]
async fn a_load_goes_on_the_net_that_is_measured() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let load = json!({"kind": "resistive", "resistance": "100"});
    let at_net = bench
        .run(
            &clipper(),
            json!({"kind": "ac", "output": "sig", "load": load}),
        )
        .await
        .unwrap();
    let seen = figure(&at_net, "input impedance at 1.00 kHz: ", "Ω");
    assert!((seen - 100.0).abs() < 0.5, "{seen} Ω");
    assert!(
        at_net
            .notes
            .iter()
            .any(|note| note.starts_with("the load is on the net `sig`")),
        "{:#?}",
        at_net.notes
    );
    // On the port that is named it is the port's, as before: 4.7 kΩ and
    // the 100 Ω after it.
    let at_port = bench
        .run(
            &clipper(),
            json!({"kind": "ac", "output": "next", "load": load}),
        )
        .await
        .unwrap();
    let seen = figure(&at_port, "input impedance at 1.00 kHz: ", "Ω");
    assert!((seen - 4800.0).abs() < 5.0, "{seen} Ω");
    assert!(at_port.notes.is_empty(), "{:#?}", at_port.notes);
    // A probe is not a place a load can be: it goes on the first output
    // and that is said.
    let mut probed = clipper();
    probed.probes.push(daudio_core::circuit::Probe {
        name: "across".to_owned(),
        net: Some("sig".to_owned()),
        minus: Some("cut".to_owned()),
        through: None,
        at: None,
    });
    let at_probe = bench
        .run(
            &probed,
            json!({"kind": "ac", "output": "across", "load": load}),
        )
        .await
        .unwrap();
    assert!(
        at_probe.notes.iter().any(|note| note
            .starts_with("the load is on `next`, the first output port: `across` is a probe")),
        "{:#?}",
        at_probe.notes
    );
}

/// The clipper with its input saying how large what goes into it is.
fn clipper_fed(level: &str) -> Circuit {
    let mut stated = clipper();
    stated.ports[0].level = Some(level.to_owned());
    assert_eq!(stated.problems(), Vec::new());
    stated
}

const STATED: &str = "peak, the largest the source of the input `line` gives, as the circuit \
                      states (its `level`)";
const OURS: &str = "which is ours and about what a guitar's pickup gives";

/// A transient with no `signal` was a sine of 100 mV whatever the
/// circuit said of its input. The clipper is clean at 100 mV and clips
/// 2 V: where its input states 2 V the run is at 2 V, as if that sine
/// had been asked for, and says whose figure it is; where it states
/// none the 100 mV are said to be ours.
#[tokio::test]
async fn a_transient_with_no_signal_is_at_the_level_the_input_states() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let plain = json!({"kind": "tran"});
    let asked =
        json!({"kind": "tran", "signal": {"kind": "sine", "frequency": "1kHz", "amplitude": "2V"}});
    let stated = bench.run(&clipper_fed("2"), plain.clone()).await.unwrap();
    let given = bench.run(&clipper(), asked).await.unwrap();
    let (found, held) = (figure(&stated, "THD ", "%"), figure(&given, "THD ", "%"));
    assert!(held > 5.0, "{held} %");
    assert!((found / held - 1.0).abs() < 1e-6, "{found} % and {held} %");
    assert!(
        stated
            .notes
            .iter()
            .any(|note| note.contains("a sine of 1 kHz and 2.00 V") && note.contains(STATED)),
        "{:#?}",
        stated.notes
    );
    let usual = bench.run(&clipper(), plain).await.unwrap();
    assert!(figure(&usual, "THD ", "%") < 0.1 * held);
    assert!(
        usual.notes.iter().any(|note| note.contains("100 mV peak")
            && note.contains(OURS)
            && note.contains("its input states no `level`")),
        "{:#?}",
        usual.notes
    );
}

/// A dissipation with no `signal` likewise: 2 V into the clipper's
/// 4.7 kΩ and its diodes is some four hundred times the power 100 mV
/// puts there, and the table is the one a sine of 2 V gives.
#[tokio::test]
async fn a_dissipation_with_no_signal_is_at_the_level_the_input_states() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let plain = json!({"kind": "dissipation"});
    let asked = json!({"kind": "dissipation",
        "signal": {"kind": "sine", "frequency": "1kHz", "amplitude": "2V"}});
    let stated = bench.run(&clipper_fed("2"), plain.clone()).await.unwrap();
    let given = bench.run(&clipper(), asked).await.unwrap();
    let usual = bench.run(&clipper(), plain).await.unwrap();
    let tables = |report: &Report| serde_json::to_string(&report.tables).unwrap();
    assert_eq!(tables(&stated), tables(&given));
    assert_ne!(tables(&stated), tables(&usual));
    assert!(
        stated
            .notes
            .iter()
            .any(|note| note.contains("a sine of 1 kHz and 2.00 V") && note.contains(STATED)),
        "{:#?}",
        stated.notes
    );
    assert!(given.notes.iter().all(|note| !note.contains("`signal`")));
    assert!(
        usual
            .notes
            .iter()
            .any(|note| note.contains("100 mV peak") && note.contains(OURS)),
        "{:#?}",
        usual.notes
    );
}

/// A measurement under conditions that give no level was at 100 mV, and
/// only the command's help said so. It is at the input's stated level,
/// and its answer says which it was; a level in the conditions is that
/// level whatever the circuit states, and nothing is said.
#[tokio::test]
async fn a_measurement_with_no_level_is_at_the_one_the_input_states_and_says_whose_it_is() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let found = |circuit: Circuit, conditions: Value| {
        let bench = &bench;
        async move {
            let conditions = serde_json::from_value(conditions).unwrap();
            let names = ["thd".to_owned(), "input_level".to_owned()];
            daudio_server::measure::measure(
                &bench.runner,
                Library::generic(),
                &circuit,
                Path::new(bench.directory.path()),
                &ProjectPath::root(),
                &conditions,
                &names,
            )
            .await
            .unwrap()
        }
    };
    let value = |found: &daudio_server::measure::Found, name: &str| {
        let value = found
            .values
            .iter()
            .find(|value| value.quantity == name)
            .unwrap_or_else(|| panic!("{name}: {:?}", found.missing));
        (value.value, value.note.clone())
    };
    let stated = found(clipper_fed("2"), json!({})).await;
    let given = found(clipper(), json!({"level": "2V"})).await;
    let stated_note = "the largest the source of the input `line` gives, as the circuit states \
                       (its `level`)";
    assert_eq!(value(&stated, "input_level"), (2.0, stated_note.to_owned()));
    assert_eq!(value(&given, "input_level"), (2.0, String::new()));
    assert!(value(&given, "thd").0 > 5.0);
    assert_eq!(value(&stated, "thd").0, value(&given, "thd").0);
    // A level in the conditions is that level, whatever the input says.
    let over = found(clipper_fed("2"), json!({"level": "100mV"})).await;
    assert_eq!(value(&over, "input_level"), (0.1, String::new()));
    // With none anywhere it is ours, and said to be.
    let usual = found(clipper(), json!({})).await;
    assert_eq!(
        value(&usual, "input_level"),
        (
            0.1,
            "ours, about what a guitar's pickup gives: neither the circuit's input nor the \
             conditions state a level"
                .to_owned()
        )
    );
    assert_eq!(value(&usual, "thd").0, value(&over, "thd").0);
    // And it is said with whatever is measured, asked for or not: a
    // kept measurement is known by it to have been made at that level.
    let conditions = serde_json::from_value(json!({})).unwrap();
    let only = daudio_server::measure::measure(
        &bench.runner,
        Library::generic(),
        &clipper_fed("2"),
        Path::new(bench.directory.path()),
        &ProjectPath::root(),
        &conditions,
        &["gain".to_owned()],
    )
    .await
    .unwrap();
    assert_eq!(value(&only, "input_level"), (2.0, stated_note.to_owned()));
}
