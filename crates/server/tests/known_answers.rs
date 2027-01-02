//! Circuits whose answers can be worked out without a simulator, each
//! held to that answer with a stated tolerance; and the reference circuits
//! against what is published of the designs they follow.
//!
//! The answer is worked out in the test, from the circuit's values, by the
//! formula a designer would use: the netlist, ngspice, the reading of its
//! results and the analysis that reports them are what is under test.
//! Where the formula is itself an approximation (a transistor's 0.65 V),
//! the tolerance is the approximation's and says so.
//!
//! They need ngspice and are skipped with a note where there is none,
//! except under `DAUDIO_SIM_TESTS=required`, which CI sets in the job
//! that builds the pinned ngspice.

use std::f64::consts::TAU;
use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::analysis::Analysis;
use daudio_core::circuit::Circuit;
use daudio_core::models::Library;
use daudio_server::sim::analyses::run_on;
use daudio_server::sim::{Ngspice, Report, Runner};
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

/// The thermal voltage at ngspice's 27 degrees Celsius.
const VT: f64 = 1.380_649e-23 * 300.15 / 1.602_176_634e-19;

fn pins(pins: &[(&str, &str)]) -> Value {
    Value::Object(
        pins.iter()
            .map(|(pin, net)| ((*pin).to_owned(), json!(net)))
            .collect(),
    )
}

fn resistor(reference: &str, ohms: f64, a: &str, b: &str) -> Value {
    json!({ "ref": reference, "kind": "resistor", "value": format!("{ohms}"),
            "pins": pins(&[("1", a), ("2", b)]) })
}

fn capacitor(reference: &str, farads: f64, a: &str, b: &str) -> Value {
    // As on a schematic: in picofarads.
    json!({ "ref": reference, "kind": "capacitor", "value": format!("{}p", farads * 1e12),
            "pins": pins(&[("1", a), ("2", b)]) })
}

fn device(reference: &str, kind: &str, model: &str, on: &[(&str, &str)]) -> Value {
    json!({ "ref": reference, "kind": kind, "model": model, "pins": pins(on) })
}

fn input(net: &str) -> Value {
    json!({ "name": "in", "kind": "input", "net": net, "source": { "kind": "ideal" } })
}

fn output(net: &str, load: f64) -> Value {
    json!({ "name": "out", "kind": "output", "net": net,
            "load": { "kind": "resistive", "resistance": format!("{load}") } })
}

/// A load in two halves, one a part and one the port's, for a circuit
/// with nothing else on its ground: a net joins at least two pins.
fn loaded(net: &str, load: f64) -> (Value, Value) {
    (
        resistor("R9", load * 2.0, net, "gnd"),
        output(net, load * 2.0),
    )
}

fn supply(name: &str, net: &str, volts: f64) -> Value {
    json!({ "name": name, "kind": "supply", "net": net, "voltage": format!("{volts}") })
}

fn circuit(components: Vec<Value>, ports: Vec<Value>) -> Circuit {
    let made = json!({
        "format": 1,
        "name": "Known answer",
        "components": components,
        "nets": [{ "name": "gnd", "class": "ground" }],
        "ports": ports,
    });
    let circuit = Circuit::from_json(&made.to_string()).unwrap();
    assert_eq!(
        circuit
            .problems()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        Vec::<String>::new()
    );
    circuit
}

fn fixture(name: &str) -> Circuit {
    let path = format!(
        "{}/../../fixtures/circuits/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    Circuit::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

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

    async fn run(&self, circuit: &Circuit, settings: Value) -> Report {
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
        .unwrap_or_else(|error| panic!("{error}"))
    }
}

fn column<'a>(report: &'a Report, table: &str, column: &str) -> &'a [f64] {
    report
        .table(table)
        .unwrap_or_else(|| panic!("no table {table}"))
        .column(column)
        .unwrap_or_else(|| panic!("no column {column} in {table}"))
}

fn net(report: &Report, name: &str) -> f64 {
    report
        .table("nets")
        .unwrap()
        .value(name, "voltage")
        .unwrap_or_else(|| panic!("no net {name}"))
}

/// The value of `of` where the frequency is nearest to `at`.
fn at(report: &Report, of: &str, at: f64) -> f64 {
    let frequency = column(report, "response", "frequency");
    let nearest = (0..frequency.len())
        .min_by(|a, b| {
            (frequency[*a] / at)
                .ln()
                .abs()
                .total_cmp(&(frequency[*b] / at).ln().abs())
        })
        .unwrap();
    column(report, "response", of)[nearest]
}

fn within(what: &str, found: f64, answer: f64, tolerance: f64) {
    assert!(
        (found - answer).abs() <= tolerance,
        "{what}: found {found}, the answer is {answer} (within {tolerance})"
    );
}

/// Within a share of the answer.
fn near(what: &str, found: f64, answer: f64, share: f64) {
    within(what, found, answer, answer.abs() * share);
}

/// A complex number, for the answers that are one.
#[derive(Clone, Copy, Debug)]
struct C(f64, f64);

impl C {
    const ZERO: Self = Self(0.0, 0.0);
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0, self.1 + o.1)
    }
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0, self.1 - o.1)
    }
    fn mul(self, o: Self) -> Self {
        Self(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn div(self, o: Self) -> Self {
        let d = o.0 * o.0 + o.1 * o.1;
        Self(
            (self.0 * o.0 + self.1 * o.1) / d,
            (self.1 * o.0 - self.0 * o.1) / d,
        )
    }
    fn size(self) -> f64 {
        self.0.hypot(self.1)
    }
    fn db(self) -> f64 {
        20.0 * self.size().log10()
    }
    fn degrees(self) -> f64 {
        self.1.atan2(self.0).to_degrees()
    }
    /// The two in parallel.
    fn beside(self, o: Self) -> Self {
        self.mul(o).div(self.add(o))
    }
}

fn r(ohms: f64) -> C {
    C(ohms, 0.0)
}

/// A capacitor's impedance.
fn zc(farads: f64, hertz: f64) -> C {
    C(0.0, -1.0 / (TAU * hertz * farads))
}

/// Holds a response to an answer at every frequency of its table: the
/// gain within 0.01 dB and the phase within 0.1 degrees.
fn follows(report: &Report, answer: impl Fn(f64) -> C) {
    let frequency = column(report, "response", "frequency");
    let gain = column(report, "response", "gain");
    let phase = column(report, "response", "phase");
    assert!(frequency.len() > 40);
    for at in 0..frequency.len() {
        let answer = answer(frequency[at]);
        within(
            &format!("gain at {} Hz", frequency[at]),
            gain[at],
            answer.db(),
            0.01,
        );
        let turn = (phase[at] - answer.degrees()).rem_euclid(360.0);
        within(
            &format!("phase at {} Hz", frequency[at]),
            turn.min(360.0 - turn),
            0.0,
            0.1,
        );
    }
}

const AC: &str = "ac";

fn ac() -> Value {
    json!({ "name": AC, "kind": "ac", "start": "10Hz", "stop": "100kHz", "points": 20 })
}

#[tokio::test]
async fn an_rc_low_pass_has_its_corner_where_the_formula_puts_it() {
    if !ngspice() {
        return;
    }
    // 10k and 15.9n into 1M: the corner is 1 / (2 pi (R || RL) C).
    let (res, cap, load) = (10e3, 15.9e-9, 1e6);
    let (half, port) = loaded("out", load);
    let made = circuit(
        vec![
            resistor("R1", res, "in", "out"),
            capacitor("C1", cap, "out", "gnd"),
            half,
        ],
        vec![input("in"), port],
    );
    let report = Bench::new().run(&made, ac()).await;
    // Every point, against the divider it is: 0.01 dB and 0.1 degrees.
    follows(&report, |f| {
        let lower = zc(cap, f).beside(r(load));
        lower.div(r(res).add(lower))
    });
    // The corner itself: 3.01 dB under the level far below it, within
    // 0.02 dB, at 1011 Hz.
    let corner = 1.0 / (TAU * (res * load / (res + load)) * cap);
    near("corner", corner, 1011.0, 0.001);
    let exact = Bench::new()
        .run(
            &made,
            json!({ "name": AC, "kind": "ac", "start": format!("{corner}"),
                    "stop": format!("{}", corner * 10.0), "points": 2 }),
        )
        .await;
    let flat = 20.0 * (load / (res + load)).log10();
    within(
        "gain at the corner",
        column(&exact, "response", "gain")[0],
        flat - 3.0103,
        0.02,
    );
    // What the source sees and what the load sees, within 0.1 %.
    let f = 1000.0;
    near(
        "input impedance",
        at(&report, "input impedance", f),
        r(res).add(zc(cap, f).beside(r(load))).size(),
        1e-3,
    );
    // The load sees everything but the port's own half of it.
    near(
        "output impedance",
        at(&report, "output impedance", f),
        r(res).beside(zc(cap, f)).beside(r(load * 2.0)).size(),
        1e-3,
    );
}

#[tokio::test]
async fn an_rc_high_pass_has_its_corner_where_the_formula_puts_it() {
    if !ngspice() {
        return;
    }
    // 100n into 10k beside a 1M load: 1 / (2 pi C (R || RL)) = 161 Hz.
    let (cap, res, load) = (100e-9, 10e3, 1e6);
    let (half, port) = loaded("out", load);
    let made = circuit(
        vec![
            capacitor("C1", cap, "in", "out"),
            resistor("R1", res, "out", "gnd"),
            half,
        ],
        vec![input("in"), port],
    );
    let bench = Bench::new();
    let report = bench.run(&made, ac()).await;
    let lower = r(res).beside(r(load));
    follows(&report, |f| lower.div(zc(cap, f).add(lower)));
    let corner = 1.0 / (TAU * cap * lower.0);
    near("corner", corner, 160.7, 0.001);
    let exact = bench
        .run(
            &made,
            json!({ "name": AC, "kind": "ac", "start": format!("{corner}"),
                    "stop": format!("{}", corner * 10.0), "points": 2 }),
        )
        .await;
    within(
        "gain at the corner",
        column(&exact, "response", "gain")[0],
        -3.0103,
        0.02,
    );
    within(
        "phase at the corner",
        column(&exact, "response", "phase")[0],
        45.0,
        0.1,
    );
}

#[tokio::test]
async fn a_loaded_divider_gives_the_voltage_of_its_resistors() {
    if !ngspice() {
        return;
    }
    // 9 V over 10k and 22k, with 47k across the 22k.
    let (upper, lower, load, volts) = (10e3, 22e3, 47e3, 9.0);
    let (half, port) = loaded("out", load);
    let made = circuit(
        vec![
            resistor("R1", upper, "vcc", "out"),
            resistor("R2", lower, "out", "gnd"),
            half,
        ],
        vec![supply("9V", "vcc", volts), port],
    );
    let report = Bench::new()
        .run(&made, json!({ "name": "op", "kind": "op" }))
        .await;
    let beside = lower * load / (lower + load);
    let answer = volts * beside / (upper + beside);
    near("the divider", answer, 5.4, 0.01);
    // One part in a million: nothing here is an approximation.
    near("out", net(&report, "out"), answer, 1e-6);
    let current = volts / (upper + beside);
    let supplies = report.table("supplies").unwrap();
    near(
        "the supply's current",
        supplies.value("9V", "current").unwrap(),
        current,
        1e-6,
    );
    let parts = report.table("components").unwrap();
    near(
        "what R1 dissipates",
        parts.value("R1", "power").unwrap(),
        current * current * upper,
        1e-6,
    );
}

/// An op-amp stage on +-15 V: `feedback` from the output to the inverting
/// input, `ground` from there to the input (inverting) or to the ground.
fn opamp_stage(inverting: bool, feedback: f64, ground: f64) -> Circuit {
    let (to, plus) = if inverting {
        ("in", "gnd")
    } else {
        ("gnd", "in")
    };
    circuit(
        vec![
            resistor("R1", ground, to, "m"),
            resistor("R2", feedback, "m", "out"),
            // What holds the source's node when it drives only an input.
            resistor("R3", 1e6, "in", "gnd"),
            device(
                "U1",
                "opamp",
                "OPAMP_AUDIO",
                &[
                    ("+", plus),
                    ("-", "m"),
                    ("v+", "vp"),
                    ("v-", "vn"),
                    ("out", "out"),
                ],
            ),
        ],
        vec![
            input("in"),
            output("out", 10e3),
            supply("V+", "vp", 15.0),
            supply("V-", "vn", -15.0),
        ],
    )
}

#[tokio::test]
async fn op_amp_stages_have_the_gain_of_their_resistors() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let (feedback, ground) = (47e3, 10e3);
    let wide = json!({ "name": AC, "kind": "ac", "start": "10Hz", "stop": "10MHz", "points": 20 });

    // Inverting: -Rf / Rin, 13.44 dB and turned half way round. The
    // model's open-loop gain of 100 dB leaves an error of 6 parts in
    // 100 000, so 0.01 dB and 0.1 degrees.
    let report = bench
        .run(&opamp_stage(true, feedback, ground), wide.clone())
        .await;
    let answer = 20.0 * (feedback / ground).log10();
    near("inverting gain", answer, 13.44, 0.001);
    within(
        "inverting gain at 1 kHz",
        at(&report, "gain", 1e3),
        answer,
        0.01,
    );
    within(
        "inverting phase at 100 Hz",
        at(&report, "phase", 100.0).abs(),
        180.0,
        0.1,
    );
    // Its input is its input resistor, beside the 1M that holds the
    // node: 1 %.
    near(
        "inverting input impedance",
        at(&report, "input impedance", 1e3),
        ground * 1e6 / (ground + 1e6),
        0.01,
    );

    // Non-inverting: 1 + Rf / Rg, 15.12 dB and in step.
    let report = bench.run(&opamp_stage(false, feedback, ground), wide).await;
    let noise_gain = 1.0 + feedback / ground;
    let answer = 20.0 * noise_gain.log10();
    near("non-inverting gain", answer, 15.12, 0.001);
    within(
        "non-inverting gain at 1 kHz",
        at(&report, "gain", 1e3),
        answer,
        0.01,
    );
    within(
        "non-inverting phase at 100 Hz",
        at(&report, "phase", 100.0),
        0.0,
        0.1,
    );
    // The band ends where the open-loop gain has fallen to the gain asked
    // for: the model's 3.0 MHz gain-bandwidth over 5.7, 527 kHz. The
    // table's nearest point is within 6 % of that, so 0.5 dB.
    let product = 1e-3 / (TAU * 53e-12);
    let corner = product / noise_gain;
    near("the corner", corner, 527e3, 0.005);
    within(
        "non-inverting gain at its corner",
        at(&report, "gain", corner),
        answer - 3.01,
        0.5,
    );
}

#[tokio::test]
async fn a_common_emitter_stage_biases_and_amplifies_as_worked_by_hand() {
    if !ngspice() {
        return;
    }
    // 12 V; 47k over 10k to the base; 4.7k in the collector, 1k under
    // the emitter with nothing across it; 10u in and out; 1M load.
    let (vcc, upper, lower, collector, emitter, load) = (12.0, 47e3, 10e3, 4.7e3, 1e3, 1e6);
    let made = circuit(
        vec![
            capacitor("C1", 10e-6, "in", "b"),
            resistor("R1", upper, "vcc", "b"),
            resistor("R2", lower, "b", "gnd"),
            resistor("R3", collector, "vcc", "c"),
            resistor("R4", emitter, "e", "gnd"),
            device(
                "Q1",
                "npn",
                "QN_SMALL",
                &[("c", "c"), ("b", "b"), ("e", "e")],
            ),
            capacitor("C2", 10e-6, "c", "out"),
            resistor("R5", 1e6, "in", "gnd"),
        ],
        vec![input("in"), output("out", load), supply("12V", "vcc", vcc)],
    );
    let bench = Bench::new();
    let op = bench
        .run(&made, json!({ "name": "op", "kind": "op" }))
        .await;

    // By hand: the divider as a source of 2.1 V behind 8.2k, 0.65 V from
    // base to emitter, and the model's current gain of 450.
    let (junction, beta) = (0.65, 450.0);
    let behind = upper * lower / (upper + lower);
    let open = vcc * lower / (upper + lower);
    let base = (open - junction) / (behind + (beta + 1.0) * emitter);
    let current = beta * base;
    near("collector current by hand", current, 1.43e-3, 0.01);
    // The 0.65 V is the approximation: the model's junction is within
    // 30 mV of it at this current, which is 2 % of the 1.4 V across the
    // emitter resistor. 3 %.
    near(
        "emitter voltage",
        net(&op, "e"),
        (current + base) * emitter,
        0.03,
    );
    near(
        "collector voltage",
        net(&op, "c"),
        vcc - current * collector,
        0.03,
    );
    within(
        "base to emitter",
        net(&op, "b") - net(&op, "e"),
        junction,
        0.03,
    );
    let parts = op.table("components").unwrap();
    near(
        "collector current",
        parts.value("Q1", "current").unwrap(),
        current,
        0.03,
    );

    // The gain: the collector's load over the emitter's resistor and the
    // emitter's own 26 mV / Ic. 13.2 dB, turned half way round. Base
    // resistance, the Early effect and the current the base takes are
    // left out of that: 2 %, 0.2 dB.
    let ac = bench.run(&made, ac()).await;
    let own = VT / current;
    let answer = (collector * load / (collector + load)) / (emitter + own);
    near("gain by hand", answer, 4.59, 0.01);
    within(
        "gain at 1 kHz",
        at(&ac, "gain", 1e3),
        20.0 * answer.log10(),
        0.2,
    );
    within("phase at 1 kHz", at(&ac, "phase", 1e3).abs(), 180.0, 1.0);
}

#[tokio::test]
async fn a_diode_clipper_stops_where_the_diode_equation_says() {
    if !ngspice() {
        return;
    }
    // 2 V peak through 10k into two D_SIGNAL back to back, 1M load.
    let (peak, series, load) = (2.0, 10e3, 1e6);
    // The model's: saturation current, emission coefficient, resistance.
    let (is, n, rs) = (2.5e-9, 1.75, 0.6);
    let made = circuit(
        vec![
            resistor("R1", series, "in", "out"),
            device("D1", "diode", "D_SIGNAL", &[("a", "out"), ("k", "gnd")]),
            device("D2", "diode", "D_SIGNAL", &[("a", "gnd"), ("k", "out")]),
        ],
        vec![input("in"), output("out", load)],
    );
    // At the top of the wave the current through the resistor is the
    // diode's and the load's: solved for the voltage by halving.
    let (mut low, mut high) = (0.0, peak);
    for _ in 0..60 {
        let middle: f64 = (low + high) / 2.0;
        // The junction's own voltage, under the diode's resistance.
        let mut junction = middle;
        for _ in 0..20 {
            junction = middle - rs * is * ((junction / (n * VT)).exp() - 1.0);
        }
        let through = is * ((junction / (n * VT)).exp() - 1.0)
            // The other diode, backwards.
            + is * (1.0 - (-middle / (n * VT)).exp())
            + middle / load;
        if through > (peak - middle) / series {
            high = middle;
        } else {
            low = middle;
        }
    }
    let answer = (low + high) / 2.0;
    near("the threshold by hand", answer, 0.497, 0.01);

    let report = Bench::new()
        .run(
            &made,
            json!({ "name": "clip", "kind": "tran",
                    "signal": { "kind": "sine", "frequency": "100Hz", "amplitude": format!("{peak}") } }),
        )
        .await;
    let out = column(&report, "waveforms", "out");
    let (top, bottom) = out.iter().fold((f64::MIN, f64::MAX), |(top, bottom), v| {
        (top.max(*v), bottom.min(*v))
    });
    // Half a percent: the wave is sampled, and its top is flat.
    near("the positive peak", top, answer, 0.005);
    near("the negative peak", bottom, -answer, 0.005);
    // Two alike diodes clip alike: no even harmonics, a strong third.
    let harmonics = report.table("harmonics").unwrap();
    assert!(harmonics.value("2", "level").unwrap() < -100.0);
    let third = harmonics.value("3", "level").unwrap();
    assert!((-14.0..-10.0).contains(&third), "third harmonic {third} dB");
}

/// Solves `a x = b` for complex numbers, by elimination.
fn solve(mut a: Vec<Vec<C>>, mut b: Vec<C>) -> Vec<C> {
    let n = b.len();
    for column in 0..n {
        let pivot = (column..n)
            .max_by(|x, y| a[*x][column].size().total_cmp(&a[*y][column].size()))
            .unwrap();
        a.swap(column, pivot);
        b.swap(column, pivot);
        let (above, below) = a.split_at_mut(column + 1);
        let pivot_row = &above[column];
        for (offset, row) in below.iter_mut().enumerate() {
            let factor = row[column].div(pivot_row[column]);
            for (value, over) in row.iter_mut().zip(pivot_row).skip(column) {
                *value = value.sub(factor.mul(*over));
            }
            b[column + 1 + offset] = b[column + 1 + offset].sub(factor.mul(b[column]));
        }
    }
    let mut x = vec![C::ZERO; n];
    for row in (0..n).rev() {
        let known = a[row]
            .iter()
            .zip(&x)
            .skip(row + 1)
            .fold(C::ZERO, |sum, (value, x)| sum.add(value.mul(*x)));
        x[row] = b[row].sub(known).div(a[row][row]);
    }
    x
}

#[tokio::test]
async fn a_tone_stack_has_the_response_of_its_network() {
    if !ngspice() {
        return;
    }
    // The treble, middle and bass network of the tube amplifiers, with
    // its controls at fixed places: 250p from the input to the top of a
    // 250k treble control, 56k to two 22n, a 1M bass control between
    // them and a 25k middle control from the lower one to the ground.
    let (treble_cap, slope, upper_cap, lower_cap) = (250e-12, 56e3, 22e-9, 22e-9);
    let (treble_top, treble_bottom, bass, middle, load) = (100e3, 150e3, 300e3, 10e3, 1e6);
    let (half, port) = loaded("out", load);
    let made = circuit(
        vec![
            capacitor("C1", treble_cap, "in", "a"),
            resistor("R1", slope, "in", "b"),
            capacitor("C2", upper_cap, "b", "c"),
            capacitor("C3", lower_cap, "b", "d"),
            resistor("R2", treble_top, "a", "out"),
            resistor("R3", treble_bottom, "out", "c"),
            resistor("R4", bass, "c", "d"),
            resistor("R5", middle, "d", "gnd"),
            half,
        ],
        vec![input("in"), port],
    );
    let report = Bench::new().run(&made, ac()).await;

    // Its node equations, written out and solved at each frequency: for
    // each of a, b, c, d and out, the currents that leave it are none.
    // 0.01 dB and 0.1 degrees.
    let answer = |f: f64| {
        let y = |z: C| C(1.0, 0.0).div(z);
        let (y1, ys) = (y(zc(treble_cap, f)), y(r(slope)));
        let (y2, y3) = (y(zc(upper_cap, f)), y(zc(lower_cap, f)));
        let (yt, yb) = (y(r(treble_top)), y(r(treble_bottom)));
        let (ybass, ymid, yl) = (y(r(bass)), y(r(middle)), y(r(load)));
        let o = C::ZERO;
        let neg = |v: C| o.sub(v);
        // Unknowns: a, b, c, d, out. The input is 1 V.
        let rows = vec![
            vec![y1.add(yt), o, o, o, neg(yt)],
            vec![o, ys.add(y2).add(y3), neg(y2), neg(y3), o],
            vec![o, neg(y2), y2.add(yb).add(ybass), neg(ybass), neg(yb)],
            vec![o, neg(y3), neg(ybass), y3.add(ybass).add(ymid), o],
            vec![neg(yt), o, neg(yb), o, yt.add(yb).add(yl)],
        ];
        solve(rows, vec![y1, ys, o, o, o])[4]
    };
    follows(&report, answer);
    // And it is a tone stack: a dip in the middle, some decibels under
    // both ends.
    let (low, dip, high) = (
        at(&report, "gain", 50.0),
        at(&report, "gain", 500.0),
        at(&report, "gain", 10e3),
    );
    assert!(dip < low - 3.0 && dip < high - 6.0, "{low} {dip} {high}");
}

#[tokio::test]
async fn a_cathode_biased_triode_rests_where_its_load_line_meets_its_curve() {
    if !ngspice() {
        return;
    }
    // Half a 12AX7 on 250 V: 100k to the plate, 1.5k under the cathode,
    // 1M from the grid to the ground.
    let (supply_volts, plate, cathode) = (250.0, 100e3, 1.5e3);
    let made = circuit(
        vec![
            resistor("R1", plate, "b", "p"),
            resistor("R2", 1e6, "g", "gnd"),
            resistor("R3", cathode, "k", "gnd"),
            device(
                "V1",
                "triode",
                "TRIODE_12AX7",
                &[("p", "p"), ("g", "g"), ("k", "k")],
            ),
            resistor("R4", 1e6, "p", "out"),
        ],
        vec![supply("B+", "b", supply_volts), output("out", 1e6)],
    );
    // Koren's equation for the plate current, with his 12AX7 numbers, on
    // the load line: the current that puts the tube where it draws that
    // current. Solved by halving.
    let (mu, ex, kg1, kp, kvb) = (100.0, 1.4, 1060.0, 600.0, 300.0);
    let tube = |across: f64, grid: f64| {
        let e1: f64 = across / kp
            * (1.0 + (kp * (1.0 / mu + grid / (kvb + across * across).sqrt())).exp()).ln();
        2.0 * e1.max(0.0).powf(ex) / kg1
    };
    // The output's 2M hangs on the plate as well.
    let (mut low, mut high) = (0.0, supply_volts / plate);
    for _ in 0..60 {
        let current = (low + high) / 2.0;
        let at_cathode = current * cathode;
        let at_plate = (supply_volts / plate - current) / (1.0 / plate + 1.0 / 2e6);
        if tube(at_plate - at_cathode, -at_cathode) > current {
            low = current;
        } else {
            high = current;
        }
    }
    let current = (low + high) / 2.0;
    // In the range the tube's data gives for this stage: about 1.1 V of
    // bias at 0.7 to 0.8 mA.
    assert!((0.7e-3..0.8e-3).contains(&current), "{current}");

    let report = Bench::new()
        .run(&made, json!({ "name": "op", "kind": "op" }))
        .await;
    // Half a percent: the model adds 1G from plate to cathode and a grid
    // that draws nothing here.
    near(
        "cathode voltage",
        net(&report, "k"),
        current * cathode,
        0.005,
    );
    near(
        "plate voltage",
        net(&report, "p"),
        (supply_volts / plate - current) / (1.0 / plate + 1.0 / 2e6),
        0.005,
    );
    near(
        "plate current",
        report
            .table("components")
            .unwrap()
            .value("V1", "current")
            .unwrap(),
        current,
        0.005,
    );
    // The grid's diode passes its 1 nA backwards through the 1M: 1 mV.
    within("grid voltage", net(&report, "g"), 1e-3, 0.5e-3);
}

#[tokio::test]
async fn the_overdrive_has_the_gain_and_corners_published_for_it() {
    if !ngspice() {
        return;
    }
    // R.G. Keen, "The Technology of the Tube Screamer" (geofex.com), and
    // ElectroSmash, "Tube Screamer Analysis" (electrosmash.com), give for
    // the clipping amplifier: a gain of 1 + (51k + drive) / 4.7k, 12 to
    // 118 (21.5 dB to 41.4 dB) over the 500k drive control; a high-pass
    // corner of 720 Hz from 4.7k and 47n; and a low-pass corner from the
    // 51p across the feedback, 5.7 kHz with the drive full up.
    let overdrive = fixture("overdrive");
    let bench = Bench::new();
    // From the clipping amplifier's own input, after the follower.
    let clip = |drive: f64| {
        json!({ "name": AC, "kind": "ac", "reference": "p1", "output": "clipped",
                "start": "10Hz", "stop": "100kHz", "points": 40, "controls": { "RV1": drive } })
    };
    let corner = 1.0 / (TAU * 4.7e3 * 47e-9);
    near("the high-pass corner", corner, 720.0, 0.005);
    near(
        "the least gain",
        20.0 * (1.0_f64 + 51e3 / 4.7e3).log10(),
        21.5,
        0.005,
    );
    near(
        "the most gain",
        20.0 * (1.0_f64 + (51e3 + 500e3) / 4.7e3).log10(),
        41.4,
        0.005,
    );
    near(
        "the low-pass corner, drive up",
        1.0 / (TAU * (51e3 + 500e3) * 51e-12),
        5.66e3,
        0.005,
    );

    // The published formula with both corners in it, against the stage
    // at each end of the drive control, at every point from 20 Hz to
    // 20 kHz. Beside the feedback are the two diodes at rest, which the
    // published figures leave out and the model has: 18 M and 4 p each.
    // And the op-amp's own gain, which with the drive up is what ends
    // the band. Within 0.3 dB.
    let (is, n, cjo) = (2.5e-9, 1.75, 4e-12);
    let at_rest = n * VT / is / 2.0;
    let stage = |drive: f64, f: f64| {
        let across = r(51e3 + 500e3 * drive)
            .beside(zc(51e-12 + 2.0 * cjo, f))
            .beside(r(at_rest));
        let under = r(4.7e3).add(zc(47e-9, f));
        let asked = C(1.0, 0.0).add(across.div(under));
        // The op-amp has 100 dB of its own up to 30 Hz and 3 MHz of
        // gain-bandwidth: what is asked, over one and its share of that.
        let own = C(1e5, 0.0).div(C(1.0, f / 30.0));
        asked.div(C(1.0, 0.0).add(asked.div(own)))
    };
    let mut reports = Vec::new();
    for drive in [0.0, 1.0] {
        let report = bench.run(&overdrive, clip(drive)).await;
        let frequency = column(&report, "response", "frequency");
        let measured = column(&report, "response", "gain");
        for (f, measured) in frequency.iter().zip(measured) {
            if (20.0..=20e3).contains(f) {
                within(
                    &format!("gain at {f} Hz, drive at {drive}"),
                    *measured,
                    stage(drive, *f).db(),
                    0.3,
                );
            }
        }
        reports.push(report);
    }
    let (low, high) = (&reports[0], &reports[1]);
    // The published round numbers themselves. Drive down: 21.5 dB well
    // above the corner, within 0.3 dB at 5 kHz.
    within("gain at 5 kHz, drive down", at(low, "gain", 5e3), 21.5, 0.3);
    // Drive up: the corners are three octaves apart and the diodes at
    // rest take half a decibel, so the top of the hump is 1.5 dB under
    // the 41.4 dB, within 0.5 dB, and lies between the corners near
    // 2 kHz.
    let frequency = column(high, "response", "frequency");
    let measured = column(high, "response", "gain");
    let most = (0..frequency.len())
        .max_by(|a, b| measured[*a].total_cmp(&measured[*b]))
        .unwrap();
    assert!(
        (1.5e3..2.7e3).contains(&frequency[most]),
        "most gain at {} Hz",
        frequency[most]
    );
    within("the most gain there is", measured[most], 41.4 - 1.5, 0.5);

    // The tone control's fixed low-pass of 1k and 220n, 723 Hz, is in
    // every published analysis: with the tone control at its middle the
    // whole pedal's response from the clipper to the output falls from
    // there. The whole pedal with drive down and level up: its gain at
    // 300 Hz is within 3 dB of the clipper's, and at 5 kHz at least 6 dB
    // under it.
    let whole = bench
        .run(
            &overdrive,
            json!({ "name": AC, "kind": "ac", "reference": "p1", "start": "10Hz",
                    "stop": "100kHz", "points": 40, "controls": { "RV1": 0.0, "RV3": 1.0 } }),
        )
        .await;
    within(
        "the pedal's gain at 300 Hz against the clipper's",
        at(&whole, "gain", 300.0),
        at(low, "gain", 300.0),
        3.0,
    );
    assert!(at(&whole, "gain", 5e3) < at(low, "gain", 5e3) - 6.0);
}

#[tokio::test]
async fn the_tube_amplifier_gives_the_power_its_kind_is_rated_for() {
    if !ngspice() {
        return;
    }
    // The Marshall 1987 the fixture follows is rated 50 W into its load
    // (the "50" in its name, and Mullard's figure for two EL34 on 425 V
    // into 3.4k plate to plate is 55 W at 5 % distortion).
    //
    // The workbench gives more, and the bound says by how much: the
    // power into 8 ohms at the first of these drive levels where
    // distortion passes 5 % is not under the rated 50 W and not over
    // half as much again. It is 66 W at 4.4 % and 69 W at 7.0 %. The
    // output valves share the cathode's current between plate and
    // screen, so the screens take what the plates let go of and the
    // stage clips; with Koren's pentodes, whose screens took no more,
    // it was about 90 W. What is left over the rating is the fixture's
    // own: its supply is an ideal 470 V behind its filter, where the
    // amplifier's sags under load, and JJ's typical valve is not
    // Mullard's. `docs/models.md` says so.
    let text = std::fs::read_to_string(format!(
        "{}/../../fixtures/circuits/tube-amp.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    // Rated power is into a resistor, not a loudspeaker.
    let speaker = r#""load": {"kind": "speaker", "resistance": "8"}"#;
    assert!(text.contains(speaker));
    let amp = Circuit::from_json(&text.replace(
        speaker,
        r#""load": {"kind": "resistive", "resistance": "8"}"#,
    ))
    .unwrap();
    let bench = Bench::new();
    let mut said = Vec::new();
    let mut rated = None;
    for millivolts in [3.3, 4.7, 5.6, 6.8, 7.5, 8.2, 9.1, 10.0, 15.0] {
        let report = bench
            .run(
                &amp,
                json!({ "name": "power", "kind": "tran",
                        "signal": { "kind": "sine", "frequency": "1kHz",
                                    "amplitude": format!("{millivolts}mV") } }),
            )
            .await;
        let amplitude = column(&report, "harmonics", "amplitude");
        let all: f64 = amplitude.iter().map(|a| a * a).sum();
        let distortion =
            ((all - amplitude[0] * amplitude[0]) / (amplitude[0] * amplitude[0])).sqrt();
        let watts = all / 2.0 / 8.0;
        said.push(format!(
            "{millivolts} mV: {watts:.1} W at {:.1} %",
            distortion * 100.0
        ));
        if distortion >= 0.05 {
            rated = Some(watts);
            break;
        }
    }
    let said = said.join("; ");
    println!("{said}");
    let rated = rated.unwrap_or_else(|| panic!("never reached 5 %: {said}"));
    assert!(
        (50.0..=75.0).contains(&rated),
        "power at 5 %: {rated} W ({said})"
    );
    // Under that the amplifier is clean: the published figure is where
    // clipping sets in, and at 36 W there is under 2 % here.
    assert!(
        said.contains("5.6 mV: 3") && said.contains(" W at 1."),
        "{said}"
    );
}

#[tokio::test]
async fn the_power_amplifier_has_the_gain_of_its_feedback_network() {
    if !ngspice() {
        return;
    }
    // Written for this repository, so nothing is published of it. Its
    // answers are its own design's: a gain of 1 + 22k / 1k = 23
    // (27.2 dB) from its feedback network, less what the 600 ohm source
    // loses in the input's resistance; flat over the audio band; and an
    // output that rests at nothing.
    let amp = fixture("power-amp");
    let bench = Bench::new();
    let report = bench.run(&amp, ac()).await;
    let answer = 20.0 * 23.0_f64.log10();
    near("the gain", answer, 27.23, 0.001);
    // Within 0.5 dB: the source's 600 ohms against the input's
    // resistance is most of that.
    within("gain at 1 kHz", at(&report, "gain", 1e3), answer, 0.5);
    // Flat within 0.5 dB from 20 Hz to 20 kHz.
    for f in [20.0, 100.0, 10e3, 20e3] {
        within(
            &format!("gain at {f} Hz against 1 kHz"),
            at(&report, "gain", f),
            at(&report, "gain", 1e3),
            0.5,
        );
    }
    // The output rests within 20 mV of the ground.
    let op = bench.run(&amp, json!({ "name": "op", "kind": "op" })).await;
    within("the output at rest", net(&op, "spk"), 0.0, 0.02);
}

/// What `daudio measure` gives for a circuit under the usual conditions:
/// each quantity's value, and what it could not give.
async fn measured(bench: &Bench, circuit: &Circuit) -> (impl Fn(&str) -> f64, Vec<String>) {
    let found = daudio_server::measure::measure(
        &bench.runner,
        Library::generic(),
        circuit,
        Path::new(bench.directory.path()),
        &ProjectPath::root(),
        &daudio_core::measure::Conditions::default(),
        &[],
    )
    .await
    .unwrap_or_else(|error| panic!("{error}"));
    let values = found.values;
    (
        move |quantity: &str| {
            values
                .iter()
                .find(|value| value.quantity == quantity)
                .unwrap_or_else(|| panic!("no {quantity}: {values:?}"))
                .value
        },
        found.missing,
    )
}

#[tokio::test]
async fn the_measurements_of_an_op_amp_stage_are_what_its_parts_give() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let (feedback, ground, load) = (47e3, 10e3, 10e3);
    let stage = opamp_stage(false, feedback, ground);
    let (value, missing) = measured(&bench, &stage).await;
    let times = 1.0 + feedback / ground;

    // The gain of its resistors, as the response gives it: 0.01 dB, the
    // model's open-loop gain of 100 dB leaving 6 parts in 100 000.
    within("gain", value("gain"), 20.0 * times.log10(), 0.01);
    // The 1M that holds the input's node, beside the model's own 5M
    // between its inputs, which feedback holds 100 dB / 5.7 times
    // larger: 1 %.
    near("input impedance", value("input_impedance"), 1e6, 0.01);
    // 100 mV peak comes out 5.7 times as large; by root mean square
    // 403 mV, within 0.1 %: the level is read over whole cycles.
    let out = 0.1 * times / 2f64.sqrt();
    near("the sum by hand", out, 0.403, 0.001);
    near("output level", value("output_level"), out, 0.001);
    near(
        "output power",
        value("output_power"),
        out * out / load,
        0.002,
    );
    assert_eq!(value("input_level"), 0.1);
    // With that much feedback there is nothing to measure but the
    // simulation's own error: under a thousandth of a percent.
    assert!(value("thd") < 0.001, "{}", value("thd"));

    // It clips where the model's output stops, about 1.3 V short of its
    // 15 V: 13.7 V at the output, which is 13.7 / 5.7 at the source.
    // Within 3 %: the clamp is a diode, whose drop moves with what flows
    // in it, and a distortion of 1 % is reached a little past the first
    // touch of it.
    let swing = 15.0 - 1.3;
    near("clipping", value("clipping"), swing / times, 0.03);
    near(
        "largest output",
        value("max_output"),
        swing / 2f64.sqrt(),
        0.03,
    );
    near(
        "largest power",
        value("max_power"),
        swing * swing / 2.0 / load,
        0.06,
    );
    // The headroom is the same two numbers again: the level under
    // where it clips.
    within(
        "headroom",
        value("headroom"),
        20.0 * (value("clipping") / 0.1).log10(),
        0.001,
    );
    // The model takes nothing from its supplies, and says so; what is
    // left is the leak of the clamps, far under a microampere.
    assert!(
        value("supply_current") < 1e-6,
        "{}",
        value("supply_current")
    );
    assert!(
        value("output_rest").abs() < 1e-9,
        "{}",
        value("output_rest")
    );
    // Asked for at a power: 1 mW into its 10k is 3.162 V, which takes
    // 3.162 * sqrt(2) / 5.7 at the source. The level is searched for
    // until the output is within 0.5 % of what was wanted, which is
    // 1 % in power.
    let at_power: daudio_core::measure::Conditions =
        serde_json::from_value(json!({ "power": "1mW" })).unwrap();
    let found = daudio_server::measure::measure(
        &bench.runner,
        Library::generic(),
        &stage,
        Path::new(bench.directory.path()),
        &ProjectPath::root(),
        &at_power,
        &[
            "output_power".to_owned(),
            "input_level".to_owned(),
            "thd".to_owned(),
        ],
    )
    .await
    .unwrap();
    assert_eq!(found.missing, Vec::<String>::new());
    let of = |quantity: &str| {
        found
            .values
            .iter()
            .find(|value| value.quantity == quantity)
            .unwrap()
            .value
    };
    near("power asked for", of("output_power"), 1e-3, 0.01);
    near(
        "the level that gives it",
        of("input_level"),
        (1e-3 * load).sqrt() * 2f64.sqrt() / times,
        0.005,
    );
    // And one it cannot give is not measured at another: 100 mW into
    // 10k would be 31.6 V, twice its supply.
    let too_much: daudio_core::measure::Conditions =
        serde_json::from_value(json!({ "power": "100mW" })).unwrap();
    let found = daudio_server::measure::measure(
        &bench.runner,
        Library::generic(),
        &stage,
        Path::new(bench.directory.path()),
        &ProjectPath::root(),
        &too_much,
        &["thd".to_owned()],
    )
    .await
    .unwrap();
    assert!(found.values.is_empty(), "{found:?}");
    assert!(
        found.missing[0]
            .starts_with("thd: the circuit does not give 100 mW into its load of 10.0 kΩ"),
        "{:?}",
        found.missing
    );

    // Coupled to nothing, it has no low corner to give, and the answer
    // says so and does not invent one.
    assert_eq!(missing.len(), 2, "{missing:?}");
    assert!(
        missing[0]
            .starts_with("low_corner: the response is within 3 dB of its largest down to 1 Hz")
    );
    assert!(missing[1].starts_with("bandwidth: "));
}

#[tokio::test]
async fn the_measured_corners_of_rc_filters_are_where_the_formulas_put_them() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    // The low-pass and the high-pass of the tests above: 1011 Hz and
    // 160.7 Hz are where they are at half power, 3.0103 dB down. A
    // corner is measured 3 dB down, as it is read off a plot, which for
    // one pole is at sqrt(10^0.3 - 1) = 0.9976 of that. It is read on a
    // straight line between points a thirtieth of a decade apart, where
    // the response bends by 23 dB a decade squared: 0.1 %.
    let three = (10f64.powf(0.3) - 1.0).sqrt();
    near("three decibels against half power", three, 0.9976, 0.0001);
    let (res, cap, load) = (10e3, 15.9e-9, 1e6);
    let (half, port) = loaded("out", load);
    let low_pass = circuit(
        vec![
            resistor("R1", res, "in", "out"),
            capacitor("C1", cap, "out", "gnd"),
            half,
        ],
        vec![input("in"), port],
    );
    let (value, missing) = measured(&bench, &low_pass).await;
    let corner = 1.0 / (TAU * (res * load / (res + load)) * cap);
    near("high corner", value("high_corner"), corner * three, 0.001);
    // At 1 kHz it is nearly at its corner: the divider's loss and the
    // filter's own, within 0.01 dB.
    let lower = zc(cap, 1000.0).beside(r(load));
    within(
        "gain at 1 kHz",
        value("gain"),
        20.0 * lower.div(r(res).add(lower)).size().log10(),
        0.01,
    );
    assert!(
        missing.iter().any(|line| line.starts_with("low_corner: ")),
        "{missing:?}"
    );
    // A passive circuit does not clip, and that is said, not a number.
    assert!(
        missing.iter().any(|line| line.starts_with(
            "clipping, headroom, max_output, max_power: the distortion stays under 1 %"
        )),
        "{missing:?}"
    );

    let (cap, res, load) = (100e-9, 10e3, 1e6);
    let (half, port) = loaded("out", load);
    let high_pass = circuit(
        vec![
            capacitor("C1", cap, "in", "out"),
            resistor("R1", res, "out", "gnd"),
            half,
        ],
        vec![input("in"), port],
    );
    let (value, missing) = measured(&bench, &high_pass).await;
    let corner = 1.0 / (TAU * cap * (res * load / (res + load)));
    near("low corner", value("low_corner"), corner / three, 0.001);
    assert!(
        missing.iter().any(|line| line.starts_with("high_corner: ")),
        "{missing:?}"
    );
}

/// What a run found of each part's heat, with the seed's parts and
/// these things kept.
async fn heat_of(
    bench: &Bench,
    circuit: &Circuit,
    kept: &daudio_core::heat::Kept,
) -> daudio_core::heat::Heat {
    let rest = bench
        .run(circuit, json!({ "name": "op", "kind": "op" }))
        .await
        .at_rest()
        .expect("the circuit at rest");
    let under = match daudio_server::heat::analysis(kept) {
        Some(analysis) => Some(
            bench
                .run(circuit, serde_json::to_value(analysis).unwrap())
                .await,
        ),
        None => None,
    };
    daudio_server::heat::of(
        circuit,
        &daudio_core::parts::seed(),
        kept,
        &rest,
        under.as_ref(),
    )
}

#[tokio::test]
async fn the_power_amplifiers_output_devices_get_the_junction_temperature_and_the_heatsink_of_a_hand_calculation()
 {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    // The power amplifier with its output devices chosen, all of them on
    // one heatsink of 0.25 K/W, in air at 25 °C, a washer of 0.5 K/W
    // under each.
    let mut circuit = fixture("power-amp");
    let mut devices = Vec::new();
    for component in &mut circuit.components {
        if component.stage.as_deref() == Some("output") {
            match component.kind.as_str() {
                "npn" => component.part = Some("MJL3281A".to_owned()),
                "pnp" => component.part = Some("MJL1302A".to_owned()),
                _ => continue,
            }
            devices.push(component.reference.clone());
        }
    }
    let count = devices.len() as f64;
    assert_eq!(count, 28.0);
    let (sink, washer, ambient) = (0.25, 0.5, 25.0);
    let kept: daudio_core::heat::Kept = daudio_core::heat::Kept::from_json(
        &json!({
            "format": 1,
            // 3.5 V at the input is just under clipping (the stage's gain
            // is 26.8 dB and its rails 80 V), so the levels tried reach
            // from 27 V to 77 V at the loudspeaker, and 0.64 of it is
            // 49 V.
            "signal": { "kind": "sine", "frequency": "1kHz", "amplitude": "3.5" },
            "sinks": [{ "name": "main", "devices": devices, "rth": sink }],
        })
        .to_string(),
    )
    .unwrap();
    let heat = heat_of(&bench, &circuit, &kept).await;

    // By hand. A class B stage on rails of ±V into R gives a sine of
    // peak v: it takes 2 V v / (π R) from the rails and puts v² / (2 R)
    // into the load, and its devices dissipate the difference, which is
    // greatest at v = 2 V / π, where it is 2 V² / (π² R). The curve is
    // flat there: at 49 V it is within a thousandth of its most at
    // 50.9 V.
    let seed = daudio_core::parts::seed();
    let record = seed.iter().find(|part| part.id == "MJL3281A").unwrap();
    let (junction_to_case, limit) = (
        record.number("rth_jc").unwrap(),
        record.number("tj_max").unwrap(),
    );
    let (rail, load) = (80.0, 8.0);
    let together = 2.0 * rail * rail / (std::f64::consts::PI.powi(2) * load);
    let each = together / count;
    near("class B at its worst, together", together, 162.1, 0.001);
    // The formula leaves out the idle current, which each device still
    // carries about every crossing (it idles at 3 W), and gives all of
    // the stage's loss to the transistors, a little of which is in their
    // 0.22 Ω emitter resistors: the run is 3.5 % above it, and is held
    // to 6 %.
    let share = 0.06;
    let sink_heat = &heat.sinks[0];
    near("the heat into the sink", sink_heat.power, together, share);
    for device in ["Q28", "Q29", "Q55"] {
        let found = heat
            .parts
            .iter()
            .find(|part| part.reference == device)
            .unwrap();
        let under = found.under.expect("dissipation under signal");
        near(device, under.power, each, share);
        // Warmest at 0.64 of full swing, not at full power.
        assert_eq!(under.level, 0.64, "{device}");
        // The sink is at the air's temperature and its K/W times all of
        // it, the case above that by the washer, the junction above
        // that by the device's own K/W: 25 + 40.5 + 2.9 + 3.6 = 72 °C.
        // The rise is the power's, so it is held to the same share.
        let rise = sink * together + each * (washer + junction_to_case);
        near("the rise by hand", rise, 47.0, 0.01);
        within(
            &format!("{device}'s junction"),
            found.junction.unwrap(),
            ambient + rise,
            rise * share,
        );
        within(
            &format!("{device}'s case"),
            found.case.unwrap(),
            ambient + sink * together + each * washer,
            rise * share,
        );
        assert_eq!(
            (found.state, found.limit),
            ("fine", Some(limit)),
            "{device}"
        );
    }
    // The heatsink they need: what is left of the rise to 25 K under the
    // limit after each device's own washer and case, over all the heat:
    // (150 - 25 - 25 - 5.79 x 1.125) / 162.1 = 0.577 K/W.
    let needed =
        (limit - daudio_core::heat::HEADROOM - ambient - each * (washer + junction_to_case))
            / together;
    near("the heatsink by hand", needed, 0.577, 0.002);
    near(
        "the heatsink needed",
        sink_heat.needed.unwrap(),
        needed,
        share,
    );
    assert_eq!(sink_heat.state, "fine");
    // One of 1 K/W is not enough, and the catalogue's that would do are
    // named: its 0.4 K/W class is the smallest that is.
    let mut small = kept.clone();
    small.sinks[0].rth = Some(1.0);
    let rest_only = daudio_core::heat::Kept {
        signal: None,
        ..small.clone()
    };
    let heat = heat_of(&bench, &circuit, &small).await;
    assert_eq!(heat.sinks[0].state, "over");
    assert_eq!(heat.sinks[0].candidates[0], "HS-0.4 (0.4 K/W)");
    assert!(heat.over());
    // At rest alone the same sink looks enough: 28 devices idling at 3 W
    // each. That is why the signal is asked for, and it is said.
    let heat = heat_of(&bench, &circuit, &rest_only).await;
    near("idle, together", heat.sinks[0].power, 28.0 * 3.0, 0.02);
    assert_eq!(heat.sinks[0].state, "fine");
    assert!(
        heat.assumptions
            .iter()
            .any(|line| line.starts_with("only the circuit at rest was looked at")),
        "{:?}",
        heat.assumptions
    );
}

#[tokio::test]
async fn an_under_rated_resistor_is_reported() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    // 9 V across 100 Ω is 0.81 W, in a quarter-watt resistor; across
    // 1 kΩ it is 81 mW, a third of what one may take; across 470 Ω,
    // 172 mW, which it holds with less than twice in hand.
    let mut circuit = circuit(
        vec![
            resistor("R1", 100.0, "vcc", "gnd"),
            resistor("R2", 1000.0, "vcc", "gnd"),
            resistor("R3", 470.0, "vcc", "gnd"),
            resistor("R4", 100.0, "vcc", "gnd"),
        ],
        vec![supply("V+", "vcc", 9.0)],
    );
    for component in &mut circuit.components {
        if component.reference != "R4" {
            component.part = Some("R-MF-0.25W-1".to_owned());
        }
    }
    let kept = daudio_core::heat::Kept::default();
    let heat = heat_of(&bench, &circuit, &kept).await;
    let of = |reference: &str| {
        heat.parts
            .iter()
            .find(|part| part.reference == reference)
            .unwrap_or_else(|| panic!("no {reference}"))
    };
    // A resistor's power is exact to the simulator's own tolerance.
    near("R1", of("R1").power, 9.0 * 9.0 / 100.0, 1e-6);
    assert_eq!((of("R1").state, of("R1").allowed), ("over", Some(0.25)));
    assert_eq!(
        of("R1").text,
        "R1 dissipates 810 mW at rest, 324 % of what it may take; it may dissipate 250 mW: \
         under-rated"
    );
    near("R2", of("R2").power, 9.0 * 9.0 / 1000.0, 1e-6);
    assert_eq!(of("R2").state, "fine");
    near("R3", of("R3").power, 9.0 * 9.0 / 470.0, 1e-6);
    assert_eq!(of("R3").state, "warm");
    // One with no part chosen has no rating to be held to, and that is
    // said, not passed over.
    assert_eq!(of("R4").state, "unknown");
    assert!(heat.over());
    // In air at 100 °C the quarter watt is 0.25 x (155 - 100) / (155 -
    // 70) = 162 mW, and R3's 172 mW is then too much.
    let warm = daudio_core::heat::Kept {
        ambient: Some(100.0),
        ..kept
    };
    let heat = heat_of(&bench, &circuit, &warm).await;
    let r3 = heat
        .parts
        .iter()
        .find(|part| part.reference == "R3")
        .unwrap();
    near("derated", r3.allowed.unwrap(), 0.25 * 55.0 / 85.0, 1e-9);
    assert_eq!(r3.state, "over");

    // The bill of materials says the same of R1, from the same run.
    let rest = bench
        .run(&circuit, json!({ "name": "op", "kind": "op" }))
        .await
        .at_rest()
        .unwrap();
    let bom = daudio_core::bom::derive(
        &circuit,
        &daudio_core::parts::seed(),
        &daudio_core::bom::Kept::default(),
        Some(&rest),
    );
    let marks: Vec<&str> = bom
        .lines
        .iter()
        .filter(|line| line.refs.iter().any(|reference| reference == "R1"))
        .flat_map(|line| &line.marks)
        .map(|mark| mark.message.as_str())
        .collect();
    assert!(
        marks.contains(&"R-MF-0.25W-1 is rated 0.25 W, and R1 sees 810 mW at rest"),
        "{marks:?}"
    );
}

#[tokio::test]
async fn a_resistor_under_a_sine_dissipates_half_its_peak_power_at_each_level() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    // A sine of peak v across R is v² / (2 R) on average: 2 V across
    // 1 kΩ is 2 mW, and at half the level a quarter of that. The load's
    // half, 2 kΩ, takes half as much. A capacitor across them takes
    // nothing on average, whatever goes in and out of it.
    let (volts, res, load) = (2.0, 1e3, 1e3);
    let (half, port) = loaded("in", load);
    let made = circuit(
        vec![
            resistor("R1", res, "in", "gnd"),
            capacitor("C1", 100e-9, "in", "gnd"),
            half,
        ],
        vec![input("in"), port],
    );
    let report = bench
        .run(
            &made,
            json!({ "name": "heat", "kind": "dissipation",
                    "signal": { "kind": "sine", "frequency": "1kHz", "amplitude": volts },
                    "levels": [0.5, 1.0] }),
        )
        .await;
    let table = report.table("dissipation").unwrap();
    assert_eq!(table.rows, ["R1", "C1", "R9"]);
    let names: Vec<&str> = table
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    assert_eq!(names, ["most", "at", "at 0.5", "at 1"]);
    // The mean is taken over ten whole cycles of samples a 96th of a
    // cycle apart, of a waveform the simulator steps as finely: a
    // thousandth.
    let full = volts * volts / (2.0 * res);
    near(
        "R1 at full level",
        column(&report, "dissipation", "at 1")[0],
        full,
        0.001,
    );
    near(
        "R1 at half level",
        column(&report, "dissipation", "at 0.5")[0],
        full / 4.0,
        0.001,
    );
    near(
        "R1 at most",
        column(&report, "dissipation", "most")[0],
        full,
        0.001,
    );
    assert_eq!(column(&report, "dissipation", "at"), [1.0, 1.0, 1.0]);
    near(
        "the load's half",
        column(&report, "dissipation", "most")[2],
        full / 2.0,
        0.001,
    );
    assert_eq!(column(&report, "dissipation", "most")[1], 0.0);
    // Every net is watched over all of each run: the input goes as far
    // as the sine's peak at the largest level, both ways. It is what
    // copper on a board is spaced for.
    let swing = daudio_server::heat::swings(&report);
    let found = swing.get("in").copied().unwrap();
    near("the least the input is at", found[0], -volts, 0.001);
    near("the most the input is at", found[1], volts, 0.001);
    assert_eq!(report.table("swing").unwrap().rows, ["in"]);
    assert!(
        report
            .summary
            .iter()
            .any(|line| line == "most dissipation: R1 2.00 mW at 1, R9 1.00 mW at 1"),
        "{:?}",
        report.summary
    );
}

/// A reference enclosure, as it is kept with the fixtures.
fn enclosure_fixture(name: &str) -> daudio_core::enclosure::Enclosure {
    let file = format!(
        "{}/../../fixtures/enclosures/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    daudio_core::enclosure::Enclosure::from_json(&std::fs::read_to_string(file).unwrap()).unwrap()
}

/// The film an outside surface radiates through, as the network takes
/// it: 4 e sigma T^3 at ten kelvin over a room at 25 °C.
fn radiated(emissivity: f64) -> f64 {
    4.0 * emissivity * 5.670_374e-8 * (25.0_f64 + 273.15 + 10.0).powi(3)
}

#[tokio::test]
async fn the_overdrive_in_its_die_cast_box_gets_the_temperatures_of_a_hand_calculation() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let circuit = fixture("overdrive");
    let kept = daudio_core::heat::Kept::default();
    let heat = heat_of(&bench, &circuit, &kept).await;
    // What it dissipates is what its supply gives it: 9 V at the current
    // the run found, a few milliamperes.
    assert!(heat.total > 0.005 && heat.total < 0.1, "{} W", heat.total);
    let enclosure = enclosure_fixture("overdrive-125B");
    let found = daudio_core::thermal::derive(
        &circuit,
        &daudio_core::parts::seed(),
        &heat,
        &kept,
        None,
        Some(&enclosure),
    )
    .expect("a box gives a result");
    let inside = found.enclosure.as_ref().expect("the box has an answer");
    // All of it stays in the box: 65.5 by 121.2 by 39.8 mm of powder coated
    // aluminium, 307.39 cm² that lose 5 W/m²K to the air and radiate
    // with an emissivity of 0.9; the air inside gives the walls 5 W/m²K
    // and the heat crosses 1.75 mm at 100 W/mK.
    let area = 2.0 * (0.0655 * 0.1212 + 0.0655 * 0.0398 + 0.1212 * 0.0398);
    let surface = 25.0 + heat.total / ((5.0 + radiated(0.9)) * area);
    let air = surface + heat.total * (1.0 / (5.0 * area) + 0.00175 / (100.0 * area));
    // The same arithmetic on the same watts: to rounding.
    assert!(
        (inside.surface - surface).abs() < 1e-6,
        "{} for {surface}",
        inside.surface
    );
    assert!((inside.air - air).abs() < 1e-6, "{} for {air}", inside.air);
    assert!((inside.power - heat.total).abs() < 1e-12);
    // A pedal that takes milliamperes does not warm its box: well under
    // a kelvin.
    assert!(inside.air - 25.0 < 1.0, "{}", inside.air);
    assert_eq!(inside.state, "fine");
    assert!(!found.over());
}

#[tokio::test]
async fn the_tube_amplifier_in_its_steel_chassis_gets_the_temperatures_of_a_hand_calculation() {
    if !ngspice() {
        return;
    }
    let bench = Bench::new();
    let circuit = fixture("tube-amp");
    let kept = daudio_core::heat::Kept::default();
    let heat = heat_of(&bench, &circuit, &kept).await;
    let enclosure = enclosure_fixture("tube-amp-chassis");
    let found = daudio_core::thermal::derive(
        &circuit,
        &daudio_core::parts::seed(),
        &heat,
        &kept,
        None,
        Some(&enclosure),
    )
    .expect("a chassis gives a result");
    let inside = found.enclosure.as_ref().expect("the chassis has an answer");
    // Its tubes stand on the chassis: what each dissipates is the run's,
    // and a fifth of it is taken to reach the steel.
    let tubes: f64 = heat
        .parts
        .iter()
        .filter(|part| ["triode", "pentode", "rectifier_tube"].contains(&part.kind.as_str()))
        .map(|part| part.power)
        .sum();
    // Two output tubes near their 25 W and three small ones: tens of
    // watts, most of what the amplifier takes.
    assert!(tubes > 20.0 && tubes < 60.0, "{tubes} W in the tubes");
    assert!(tubes > 0.6 * heat.total, "{tubes} of {}", heat.total);
    let under = heat.total - tubes;
    let to_steel = 0.2 * tubes;
    assert!(
        (inside.power - (under + to_steel)).abs() < 1e-9,
        "{}",
        inside.power
    );
    // A tray of 430 by 200 by 60 mm, its top and four flanges, powder
    // coated: 1616 cm².
    let area = 0.43 * 0.2 + 2.0 * 0.43 * 0.06 + 2.0 * 0.2 * 0.06;
    let surface = 25.0 + (under + to_steel) / ((5.0 + radiated(0.9)) * area);
    // Only what is under the chassis crosses from the air to the steel,
    // 1.5 mm at 50 W/mK.
    let air = surface + under * (1.0 / (5.0 * area) + 0.0015 / (50.0 * area));
    assert!(
        (inside.surface - surface).abs() < 1e-6,
        "{} for {surface}",
        inside.surface
    );
    assert!((inside.air - air).abs() < 1e-6, "{} for {air}", inside.air);
    // Warm to the hand and no more: some kelvin over the room, far from
    // what cannot be touched.
    assert!(
        inside.surface > 27.0 && inside.surface < 45.0,
        "{}",
        inside.surface
    );
    assert!(inside.air > inside.surface);
    assert_eq!(inside.state, "fine");
    // It takes a good while to get there: a kilogram and more of steel.
    let minutes = inside
        .warm_after
        .expect("steel's record states its heat capacity");
    assert!(minutes > 10.0 && minutes < 120.0, "{minutes} minutes");
    for tube in found
        .parts
        .iter()
        .filter(|part| part.reference.starts_with('V'))
    {
        assert_eq!(
            tube.into, "the room, standing on the chassis outside it",
            "{}",
            tube.reference
        );
    }
}

/// The booster is a reference circuit, so it works: its transistor rests
/// away from both ends of its swing, by a resistor from its collector to
/// its base. That resistor carries the base current, R2 the collector's
/// and the base's together: with a gain of `b` and 0.6 V from base to
/// emitter,
///
/// ```text
/// Vc = (0.6 + 9 k) / (1 + k),  k = R1 / (R2 (b + 1))
/// ```
///
/// The model's gain is its `BF` of 450 at most, and at half a milliamp,
/// where what leaks past its base (`ISE`) still counts, not under half of
/// that. So the collector rests between the two answers, 3.35 V and
/// 4.74 V, and the run has nothing to warn of. The same resistor from the
/// supply, as the circuit once had it, would saturate the transistor.
#[tokio::test]
async fn the_booster_rests_between_the_ends_of_its_swing() {
    if !ngspice() {
        return;
    }
    let booster = fixture("booster");
    let ohms = |reference: &str| {
        let part = booster
            .components
            .iter()
            .find(|component| component.reference == reference)
            .unwrap();
        daudio_core::circuit::parse_quantity(
            part.value.as_deref().unwrap(),
            daudio_core::circuit::Unit::Ohm,
        )
        .unwrap()
    };
    let (r1, r2, volts) = (ohms("R1"), ohms("R2"), 9.0);
    let rests = |gain: f64| {
        let k = r1 / (r2 * (gain + 1.0));
        (0.6 + volts * k) / (1.0 + k)
    };
    let (low, high) = (rests(450.0), rests(225.0));
    near("with all of its gain", low, 3.35, 0.01);
    near("with half of it", high, 4.74, 0.01);
    let report = Bench::new()
        .run(&booster, json!({ "name": "op", "kind": "op" }))
        .await;
    let collector = net(&report, "c");
    assert!(
        low < collector && collector < high,
        "the collector rests at {collector} V, not between {low} and {high}"
    );
    assert_eq!(report.warnings, Vec::new(), "{}", report.text());
    // What goes through the feedback resistor is the base's current.
    let base = net(&report, "b");
    assert!((0.5..0.7).contains(&base), "the base rests at {base} V");
}
