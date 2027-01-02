//! The analyses a designer asks for: each takes a circuit and its
//! settings, has ngspice run what it needs, and answers with a few lines
//! to read and the numbers behind them.

use daudio_core::results::{OperatingPoint, Reading, Warning};
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use daudio_core::ProjectPath;
use daudio_core::analysis::{Analyses, Analysis, Kind, Signal, Sweep, amount};
use daudio_core::circuit::{
    Circuit, Control, ControlKind, Port, Setting, Unit, kind_named, parse_quantity, split_reference,
};
use daudio_core::models::Library;
use daudio_core::netlist::{Netlist, Options, Origin, load_impedance, netlist};
use daudio_dsp::generator::Wave;
use daudio_dsp::level::level;
use daudio_dsp::{decibels, resample, response, tone};

use super::report::{Column, Rendered, Report, RunError, Table, db, eng, percent};
use super::{Analysis as Deck, Follow, Outcome, Plot, Request, Runner, SimError, Tran};
use crate::circuits;
use crate::projects::CIRCUIT_FILE;
use tokio::sync::watch;

mod generated;
mod render;

/// The file in a project that holds its analyses.
pub const SETTINGS_FILE: &str = "analysis.json";

/// The longest clip a transient run takes, in seconds.
const LONGEST_CLIP: f64 = 5.0;

/// A project's analyses. A project without the file has only the usual
/// ones.
pub fn settings(directory: &Path) -> Result<Analyses, RunError> {
    let file = directory.join(SETTINGS_FILE);
    match std::fs::read_to_string(&file) {
        Ok(text) => Analyses::from_json(&text)
            .map_err(|error| RunError::Io(format!("{SETTINGS_FILE} cannot be read: {error}"))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Analyses::default()),
        Err(error) => Err(RunError::Io(format!("{}: {error}", file.display()))),
    }
}

/// Writes a project's analyses, in one step.
pub fn write_settings(directory: &Path, analyses: &Analyses) -> Result<(), RunError> {
    let file = directory.join(SETTINGS_FILE);
    circuits::write_whole(&file, &analyses.to_json())
        .map_err(|error| RunError::Io(format!("{}: {error}", file.display())))
}

/// One of a project's analyses by name: the file's, or the usual one.
pub fn named(directory: &Path, name: &str) -> Result<Analysis, RunError> {
    let all = settings(directory)?;
    all.get(name).ok_or_else(|| {
        let there: Vec<String> = all
            .all()
            .into_iter()
            .map(|analysis| analysis.name)
            .collect();
        RunError::Unknown(format!(
            "there is no analysis `{name}`; there are: {}",
            there.join(", ")
        ))
    })
}

/// A complex number: its real and imaginary parts.
type Complex = (f64, f64);

fn divide(a: Complex, b: Complex) -> Complex {
    let size = b.0 * b.0 + b.1 * b.1;
    (
        (a.0 * b.0 + a.1 * b.1) / size,
        (a.1 * b.0 - a.0 * b.1) / size,
    )
}

fn size(a: Complex) -> f64 {
    a.0.hypot(a.1)
}

fn degrees(a: Complex) -> f64 {
    a.1.atan2(a.0).to_degrees()
}

/// What to read from a run's results.
#[derive(Debug, Clone, PartialEq)]
enum Read {
    /// The voltage of a node, against another or the ground.
    Voltage(String, Option<String>),
    /// The current through a source.
    Current(String),
}

impl Read {
    /// From `v(a)`, `v(a,b)` or `i(v_x)`.
    fn of(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        let inside = text.strip_suffix(')')?;
        if let Some(nodes) = inside.strip_prefix("v(") {
            Some(match nodes.split_once(',') {
                Some((plus, minus)) => {
                    Self::Voltage(plus.trim().to_owned(), Some(minus.trim().to_owned()))
                }
                None => Self::Voltage(nodes.trim().to_owned(), None),
            })
        } else {
            inside
                .strip_prefix("i(")
                .map(|source| Self::Current(source.trim().to_owned()))
        }
    }

    fn unit(&self) -> &'static str {
        match self {
            Self::Voltage(..) => "V",
            Self::Current(_) => "A",
        }
    }

    /// What ngspice is asked to keep for it.
    fn save(&self) -> Vec<String> {
        match self {
            Self::Voltage(plus, minus) => [Some(plus), minus.as_ref()]
                .into_iter()
                .flatten()
                .filter(|node| *node != "0")
                .map(|node| format!("v({node})"))
                .collect(),
            Self::Current(source) => vec![format!("i({source})")],
        }
    }

    fn complex(&self, plot: &Plot) -> Option<Vec<Complex>> {
        let of = |name: &str| -> Option<Vec<Complex>> {
            let vector = plot.vector(name)?;
            Some(match &vector.imag {
                Some(imag) => vector
                    .real
                    .iter()
                    .copied()
                    .zip(imag.iter().copied())
                    .collect(),
                None => vector.real.iter().map(|real| (*real, 0.0)).collect(),
            })
        };
        let node = |node: &str| {
            if node == "0" {
                Some(vec![(0.0, 0.0); plot.points()])
            } else {
                of(&format!("v({node})"))
            }
        };
        match self {
            Self::Voltage(plus, None) => node(plus),
            Self::Voltage(plus, Some(minus)) => {
                let (plus, minus) = (node(plus)?, node(minus)?);
                Some(
                    plus.iter()
                        .zip(&minus)
                        .map(|(a, b)| (a.0 - b.0, a.1 - b.1))
                        .collect(),
                )
            }
            Self::Current(source) => of(&format!("i({source})")),
        }
    }

    fn real(&self, plot: &Plot) -> Option<Vec<f64>> {
        Some(
            self.complex(plot)?
                .into_iter()
                .map(|value| value.0)
                .collect(),
        )
    }
}

/// Something to measure, by the name the circuit gives it.
#[derive(Debug, Clone)]
struct Point {
    name: String,
    read: Read,
}

/// An output port, a probe or a net, by name.
fn point(circuit: &Circuit, made: &Netlist, name: &str) -> Result<Point, RunError> {
    let read = if let Some(node) = made.map.outputs.get(name) {
        Some(Read::Voltage(node.to_ascii_lowercase(), None))
    } else if let Some(read) = made.map.probes.get(name) {
        Read::of(read)
    } else {
        made.map
            .node_of(name)
            .map(|node| Read::Voltage(node.to_ascii_lowercase(), None))
    };
    read.map(|read| Point {
        name: name.to_owned(),
        read,
    })
    .ok_or_else(|| {
        let ports: Vec<&str> = made.map.outputs.keys().map(String::as_str).collect();
        let probes: Vec<&str> = circuit.probes.iter().map(|p| p.name.as_str()).collect();
        let mut there = format!("output ports: {}", list(&ports));
        if !probes.is_empty() {
            there.push_str(&format!("; probes: {}", list(&probes)));
        }
        RunError::Settings(vec![format!(
            "there is no output port, probe or net `{name}` to measure ({there}; or any net)"
        )])
    })
}

fn list(names: &[&str]) -> String {
    if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(", ")
    }
}

/// The input port that is driven.
fn input_port<'a>(circuit: &'a Circuit, named: Option<&str>) -> Result<&'a Port, RunError> {
    let mut inputs = circuit
        .ports
        .iter()
        .filter(|port| port.kind == "input" && port.source.is_some());
    let found = match named {
        Some(name) => inputs.find(|port| port.name == name),
        None => inputs.next(),
    };
    found.ok_or_else(|| {
        RunError::Settings(vec![match named {
            Some(name) => format!("there is no input port `{name}` with a source"),
            None => "the circuit has no input port with a source to drive: a `tran` with no \
                     `signal` is of its supplies being switched on, and needs none"
                .to_owned(),
        }])
    })
}

/// The sine an analysis drives the input with where it is given no
/// `signal`, and what is said of it: 1 kHz at the largest the input's
/// source gives where the circuit states that (the port's `level`), and
/// at [`USUAL_LEVEL`] where it does not, which is ours and said to be.
fn usual_signal(circuit: &Circuit, input: Option<&str>) -> (Signal, String) {
    let (volts, said) = match circuit.stated_level(input) {
        Some((volts, port)) => (
            volts,
            format!(
                "no `signal` was given: a sine of 1 kHz and {} peak, the largest the source of \
                 the input `{port}` gives, as the circuit states (its `level`)",
                eng(volts, "V")
            ),
        ),
        None => (
            USUAL_LEVEL,
            format!(
                "no `signal` was given: a sine of 1 kHz and {} peak, the usual, which is ours \
                 and about what a guitar's pickup gives, not what the circuit says it is for: \
                 its input states no `level`",
                eng(USUAL_LEVEL, "V")
            ),
        ),
    };
    let signal = Signal::Sine {
        frequency: "1kHz".into(),
        amplitude: format!("{volts}").as_str().into(),
    };
    (signal, said)
}

/// The peak voltage of the sine an analysis is run with where neither
/// it nor the circuit's input says one. Ours, and a guitar's.
const USUAL_LEVEL: f64 = 0.1;

/// Whether the circuit has an input that a signal can be put into.
fn has_input(circuit: &Circuit) -> bool {
    circuit
        .ports
        .iter()
        .any(|port| port.kind == "input" && port.source.is_some())
}

/// What is said where a transient has nothing to drive and nothing to
/// switch on.
fn nothing_starts() -> RunError {
    RunError::Settings(vec![
        "the circuit has no input port with a source to drive and no supply port to switch \
         on: nothing starts a transient"
            .to_owned(),
    ])
}

/// The name of what is measured: the one given, or the first output port.
fn output_name(circuit: &Circuit, analysis: &Analysis) -> Result<String, RunError> {
    if let Some(name) = &analysis.output {
        return Ok(name.clone());
    }
    circuit
        .ports
        .iter()
        .find(|port| port.kind == "output")
        .map(|port| port.name.clone())
        .ok_or_else(|| {
            RunError::Settings(vec![
                "the circuit has no output port; say what to measure with `output`".to_owned(),
            ])
        })
}

fn device(reference: &str) -> &str {
    split_reference(reference).map_or(reference, |(device, _)| device)
}

/// How a control in the circuit is set: by rotation, or among positions.
fn control_kind(circuit: &Circuit, control: &str) -> Result<ControlKind, String> {
    let found = circuit
        .components
        .iter()
        .filter(|component| device(&component.reference) == control)
        .find_map(|component| kind_named(&component.kind)?.control);
    found.ok_or_else(|| {
        let mut there: Vec<&str> = circuit
            .components
            .iter()
            .filter(|c| kind_named(&c.kind).is_some_and(|kind| kind.control.is_some()))
            .map(|c| device(&c.reference))
            .collect();
        there.dedup();
        format!(
            "`{control}` is not a potentiometer or a switch in this circuit (there are: {})",
            list(&there)
        )
    })
}

/// Holds a control at a setting, in a copy of the circuit.
fn hold(circuit: &mut Circuit, control: &str, setting: &Setting) -> Result<(), String> {
    match (control_kind(circuit, control)?, setting) {
        (ControlKind::Rotation, Setting::Rotation(turn)) if (0.0..=1.0).contains(turn) => {}
        (ControlKind::Rotation, _) => {
            return Err(format!(
                "`{control}` is turned from 0 to 1; {setting} is not a rotation"
            ));
        }
        (ControlKind::Positions(positions), Setting::Position(position))
            if positions.contains(&position.as_str()) => {}
        (ControlKind::Positions(positions), _) => {
            return Err(format!(
                "`{control}` has the positions {}; {setting} is not one",
                positions
                    .iter()
                    .map(|position| format!("\"{position}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    match circuit
        .controls
        .iter_mut()
        .find(|existing| existing.reference == control)
    {
        Some(existing) => existing.setting = setting.clone(),
        None => circuit.controls.push(Control {
            reference: control.to_owned(),
            name: control.to_owned(),
            setting: setting.clone(),
        }),
    }
    Ok(())
}

/// The settings a sweep goes through.
fn sweep_settings(circuit: &Circuit, sweep: &Sweep) -> Result<Vec<Setting>, String> {
    if let Some(values) = &sweep.values {
        return Ok(values.clone());
    }
    Ok(match control_kind(circuit, &sweep.control)? {
        ControlKind::Rotation => {
            let steps = sweep.steps.unwrap_or(5).max(2);
            (0..steps)
                .map(|step| Setting::Rotation(f64::from(step) / f64::from(steps - 1)))
                .collect()
        }
        ControlKind::Positions(positions) => positions
            .iter()
            .map(|position| Setting::Position((*position).to_owned()))
            .collect(),
    })
}

/// What a sweep can step that is not a control of the circuit: the
/// amplitude or the frequency of the sine a `tran` drives it with.
const SIGNAL_SWEEPS: [&str; 2] = ["amplitude", "frequency"];

/// One step of a sweep of the signal.
struct SignalStep {
    /// `amplitude at 100m`.
    at: String,
    /// The value as it was written.
    value: String,
    amplitude: f64,
    frequency: f64,
    analysis: Analysis,
}

/// The analysis at each value of a sweep of its signal.
fn signal_steps(analysis: &Analysis, sweep: &Sweep) -> Result<Vec<SignalStep>, String> {
    let control = sweep.control.as_str();
    if analysis.kind != Kind::Tran {
        return Err(format!(
            "`{control}` sweeps the sine of a `tran`; this is {}",
            analysis.kind.phrase()
        ));
    }
    let (frequency, amplitude) = match &analysis.signal {
        None => ("1k".into(), "100m".into()),
        Some(Signal::Sine {
            frequency,
            amplitude,
        }) => (frequency.clone(), amplitude.clone()),
        Some(_) => {
            return Err(format!(
                "`{control}` sweeps a sine; this analysis's signal is not one"
            ));
        }
    };
    let Some(values) = sweep.values.as_ref().filter(|values| !values.is_empty()) else {
        let example = if control == "amplitude" {
            r#"["10m", "30m", "100m", "300m", "1"]"#
        } else {
            r#"[100, "1k", "10k"]"#
        };
        return Err(format!(
            "a sweep of `{control}` needs its `values`: {example}"
        ));
    };
    let mut steps = Vec::new();
    for value in values {
        let written = match value {
            Setting::Rotation(number) => number.to_string(),
            Setting::Position(text) => text.clone(),
        };
        let (unit, name) = if control == "amplitude" {
            (Unit::Volt, "an amplitude")
        } else {
            (Unit::Hertz, "a frequency")
        };
        let read = |text: &str, unit: Unit| {
            parse_quantity(text, unit).filter(|value| value.is_finite() && *value > 0.0)
        };
        let Some(stepped) = read(&written, unit) else {
            return Err(format!("`{written}` is not {name} to sweep to"));
        };
        let (frequency, amplitude) = if control == "amplitude" {
            (
                frequency.clone(),
                daudio_core::analysis::Amount(written.clone()),
            )
        } else {
            (
                daudio_core::analysis::Amount(written.clone()),
                amplitude.clone(),
            )
        };
        let mut analysis = analysis.clone();
        analysis.sweep = None;
        let hertz = read(&frequency.0, Unit::Hertz).unwrap_or(1000.0);
        // Long enough for ten cycles of a low tone to settle and be read.
        if analysis.time.is_none() && hertz < 1000.0 {
            analysis.time = Some(daudio_core::analysis::Amount((20.0 / hertz).to_string()));
        }
        let volts = read(&amplitude.0, Unit::Volt).unwrap_or(0.1);
        analysis.signal = Some(Signal::Sine {
            frequency,
            amplitude,
        });
        steps.push(SignalStep {
            at: format!("{control} at {written}"),
            value: written,
            amplitude: if control == "amplitude" {
                stepped
            } else {
                volts
            },
            frequency: if control == "frequency" {
                stepped
            } else {
                hertz
            },
            analysis,
        });
    }
    Ok(steps)
}

/// Distortion at each step of a sweep of the signal, gathered from what
/// each run found.
#[derive(Default)]
struct Distortion {
    rows: Vec<String>,
    unit: String,
    /// input, frequency, output, thd, even, odd, second, third.
    columns: [Vec<f64>; 8],
}

impl Distortion {
    fn add(&mut self, step: &SignalStep, part: &Part) {
        let found = part
            .tables
            .iter()
            .find(|table| table.name == "harmonics")
            .and_then(|table| table.columns.first());
        let harmonics = found.map(|column| tone::Harmonics {
            fundamental: column.values.first().copied().unwrap_or(0.0),
            harmonics: column.values.iter().skip(1).copied().collect(),
        });
        if let Some(column) = found {
            self.unit.clone_from(&column.unit);
        }
        let of = |read: &dyn Fn(&tone::Harmonics) -> Option<f64>| {
            harmonics.as_ref().and_then(read).unwrap_or(f64::NAN)
        };
        let values = [
            step.amplitude,
            step.frequency,
            of(&|h| Some(h.fundamental)),
            of(&|h| Some(h.thd() * 100.0)),
            of(&|h| Some(h.even() * 100.0)),
            of(&|h| Some(h.odd() * 100.0)),
            of(&|h| h.level(2)),
            of(&|h| h.level(3)),
        ];
        self.rows.push(step.value.clone());
        for (column, value) in self.columns.iter_mut().zip(values) {
            column.push(value);
        }
    }

    /// One row a step: what went in, what came out, and how distorted.
    fn table(self) -> Option<Table> {
        if self.rows.is_empty() {
            return None;
        }
        let unit = if self.unit.is_empty() {
            "V"
        } else {
            &self.unit
        };
        let names = [
            ("input", "V"),
            ("frequency", "Hz"),
            ("output", unit),
            ("thd", "%"),
            ("even", "%"),
            ("odd", "%"),
            ("second", "dB"),
            ("third", "dB"),
        ];
        Some(Table {
            name: "distortion".to_owned(),
            rows: self.rows,
            columns: names
                .into_iter()
                .zip(self.columns)
                .map(|((name, unit), values)| Column::new(name, unit, values))
                .collect(),
        })
    }
}

/// What one run of an analysis found.
struct Part {
    /// The one thing to say of it in a list of several.
    headline: String,
    summary: Vec<String>,
    notes: Vec<String>,
    warnings: Vec<Warning>,
    tables: Vec<Table>,
    cached: bool,
    seconds: f64,
    /// The sound a render wrote.
    audio: Option<Rendered>,
}

impl Part {
    fn new() -> Self {
        Self {
            headline: String::new(),
            summary: Vec::new(),
            notes: Vec::new(),
            warnings: Vec::new(),
            tables: Vec::new(),
            cached: true,
            seconds: 0.0,
            audio: None,
        }
    }

    /// Takes note of a run that went into it.
    fn ran(&mut self, outcome: &Outcome) {
        for note in &outcome.notes {
            self.note(note.clone());
        }
        self.cached &= outcome.cached;
        self.seconds += outcome.seconds;
    }

    fn note(&mut self, note: String) {
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }
}

/// What the driven input's source does through a transient run.
enum Driven {
    /// As SPICE writes it after the source's nodes.
    Written(String),
    /// Samples it follows, in volts, and how many there are a second.
    Samples { volts: Arc<Vec<f64>>, rate: f64 },
    /// Nothing is driven: the supplies are switched on as the run
    /// starts, each coming to its voltage over so many seconds.
    Started(f64),
}

/// How many samples a second a transient run gives where none are asked
/// for.
const USUAL_RATE: f64 = 96e3;
/// And how many times its signal's highest tone at least: forty, which
/// leaves the harmonics a sine's distortion is read from, to the ninth,
/// under a quarter of the rate. At the usual rate a tone above 2.4 kHz
/// would lose them, and a 10 kHz one all but three. It is ours.
const OVER_A_TONE: f64 = 40.0;

/// How many steps to a sample ngspice takes at least in a run that the
/// supplies start. What starts by itself mostly switches, and an edge
/// taken in one step as long as a sample is not solved: an oscillator's
/// wave came out with spikes of ten times its supply in it. It is ours.
const STARTED_FINER: f64 = 16.0;

/// How long a supply that is switched on takes to come to its voltage.
/// It is ours: a switch closing, not a supply's own slow start.
const SWITCHED_OVER: f64 = 1e-6;

/// Evenly spaced samples of what a transient run was asked to keep.
struct Waves {
    rate: f64,
    /// The input's voltage, what is measured, then every other probe.
    traces: Vec<(String, &'static str, Vec<f64>)>,
    outcome: Arc<Outcome>,
    /// The hash of what was run: the netlist and what was done with it.
    netlist: String,
}

impl Waves {
    fn input(&self) -> &[f64] {
        &self.traces[0].2
    }

    fn output(&self) -> (&str, &'static str, &[f64]) {
        let (name, unit, values) = &self.traces[1];
        (name, unit, values)
    }

    fn table(&self, name: &str, from: usize) -> Table {
        let count = self.traces[0].2.len();
        let from = from.min(count);
        let mut columns = vec![Column::new(
            "time",
            "s",
            (from..count).map(|n| n as f64 / self.rate).collect(),
        )];
        for (trace, unit, values) in &self.traces {
            columns.push(Column::new(trace, unit, values[from..].to_vec()));
        }
        Table {
            name: name.to_owned(),
            rows: Vec::new(),
            columns,
        }
    }
}

/// What a sine came out as: its gain and its harmonics, over the second
/// half of the run.
/// The highest harmonic a sine's distortion is read to: the ninth.
const HARMONICS: usize = 9;

fn sine_report(part: &mut Part, waves: &Waves, frequency: f64) {
    let rate = waves.rate;
    let input = waves.input();
    let (_, unit, out) = waves.output();
    let count = out.len();
    // The second half of the run, in whole cycles, so that
    // what the start stirred up has had time to settle.
    let window = tone::whole_cycles(rate, frequency, count / 2);
    if window == 0 {
        part.note(format!(
            "the run is shorter than two cycles of {}, so no distortion was measured",
            eng(frequency, "Hz")
        ));
    } else {
        let of_out = tone::harmonics(&out[count - window..], rate, frequency, HARMONICS);
        let of_in = tone::harmonics(&input[count - window..], rate, frequency, 1);
        let gain = decibels(of_out.fundamental / of_in.fundamental);
        part.summary.push(format!(
            "at {}: {} peak, {} from {} peak at {}",
            eng(frequency, "Hz"),
            eng(of_out.fundamental, unit),
            db(gain),
            eng(of_in.fundamental, "V"),
            waves.traces[0].0
        ));
        let levels: Vec<f64> = of_out
            .harmonics
            .iter()
            .map(|h| decibels(h / of_out.fundamental))
            .collect();
        let said: Vec<String> = levels
            .iter()
            .take(4)
            .enumerate()
            .map(|(n, level)| format!("{} {}", ordinal(n + 2), db(*level)))
            .collect();
        part.summary.push(format!(
            "distortion: THD {} ({}); {}",
            percent(of_out.thd()),
            db(decibels(of_out.thd())),
            said.join(", ")
        ));
        part.summary.push(format!(
            "measured over the last {} ({:.0} cycles)",
            eng(window as f64 / rate, "s"),
            window as f64 / rate * frequency
        ));
        if of_out.harmonics.len() + 1 < HARMONICS {
            part.note(format!(
                "at a rate of {} only {} of {} is under half the rate: the distortion \
                 is of {} alone and is more than it says if the circuit makes higher ones. A \
                 higher `rate` reads them",
                eng(rate, "Hz"),
                match of_out.harmonics.len() {
                    0 => "no harmonic".to_owned(),
                    1 => "the second harmonic".to_owned(),
                    more => format!("the second to the {} harmonic", ordinal(more + 1)),
                },
                eng(frequency, "Hz"),
                if of_out.harmonics.len() < 2 {
                    "that"
                } else {
                    "those"
                },
            ));
        }
        part.headline = format!("THD {}, {}", percent(of_out.thd()), db(gain));
        let mut amplitudes = vec![of_out.fundamental];
        amplitudes.extend(&of_out.harmonics);
        let mut relative = vec![0.0];
        relative.extend(levels);
        part.tables.push(Table {
            name: "harmonics".to_owned(),
            rows: (1..=amplitudes.len()).map(|n| n.to_string()).collect(),
            columns: vec![
                Column::new("amplitude", unit, amplitudes),
                Column::new("level", "dB", relative),
            ],
        });
    }
}

/// How large what came out is against what went in, for a signal that
/// has no one frequency to measure at.
fn levels_report(part: &mut Part, waves: &Waves) {
    let input = waves.input();
    let (name, _, out) = waves.output();
    let (of_in, of_out) = (level(input), level(out));
    if of_in.ac_rms > 0.0 {
        part.summary.push(format!(
            "{name} is {} against {} by rms, {} by peak",
            db(decibels(of_out.ac_rms / of_in.ac_rms)),
            waves.traces[0].0,
            db(decibels(of_out.peak() / of_in.peak()))
        ));
    }
}

/// The most points a transient run is asked for.
const MOST_POINTS: f64 = 4e6;

/// Refuses a transient run of more points than one gives.
fn too_many(time: f64, rate: f64) -> Result<(), RunError> {
    if time * rate > MOST_POINTS {
        return Err(RunError::Settings(vec![format!(
            "{} at {} is {:.0} points, and a run gives at most 4 million; shorten `time` \
             or lower `rate`",
            eng(time, "s"),
            eng(rate, "Hz"),
            time * rate
        )]));
    }
    Ok(())
}

/// `+1.50 V / -1.48 V about 4.50 V, 1.05 V rms`.
fn swing(values: &[f64], unit: &str) -> String {
    let found = level(values);
    let about = if found.mean.abs() > 1e-3 * found.peak().max(1e-9) {
        format!(" about {}", eng(found.mean, unit))
    } else {
        String::new()
    };
    format!(
        "{} / {}{about}, {} rms",
        eng(found.highest - found.mean, unit),
        eng(found.lowest - found.mean, unit),
        eng(found.ac_rms, unit)
    )
}

fn ordinal(order: usize) -> String {
    match order {
        2 => "2nd".to_owned(),
        3 => "3rd".to_owned(),
        order => format!("{order}th"),
    }
}

/// What every run of one analysis shares.
struct Bench<'a> {
    runner: &'a Runner,
    library: &'a Library,
    project: &'a ProjectPath,
    directory: &'a Path,
    analysis: &'a Analysis,
    limit: Duration,
    /// A volume control at the driven pickup: its resistance, and how
    /// much of it lies under the wiper.
    volume: Option<(f64, f64)>,
    /// The sound of the library the analysis plays, when it plays one.
    played: Option<&'a Played>,
    /// Whether whoever asked has given up.
    given_up: &'a watch::Receiver<bool>,
}

/// A sound of the library, read for a run.
struct Played {
    sound: daudio_dsp::wav::Wav,
    /// What its record says full scale stands for, in volts.
    scale: f64,
}

impl Bench<'_> {
    fn quantity(
        &self,
        name: &str,
        written: Option<&daudio_core::analysis::Amount>,
        unit: Unit,
        usual: f64,
    ) -> Result<f64, RunError> {
        amount(name, written, unit, usual).map_err(|problem| RunError::Settings(vec![problem]))
    }

    fn netlist(&self, circuit: &Circuit, options: Options<'_>) -> Result<Netlist, RunError> {
        let options = Options {
            volume: self.volume,
            ..options
        };
        netlist(circuit, self.library, options).map_err(|problems| {
            RunError::Circuit(problems.iter().map(ToString::to_string).collect())
        })
    }

    async fn run(&self, netlist: Netlist, mut deck: Deck) -> Result<Arc<Outcome>, RunError> {
        if let Some(reltol) = self.analysis.reltol {
            deck.options.push(format!("reltol={reltol:e}"));
        }
        // Said only where it is not the usual: a run at 27 degrees is
        // the run it always was, under the name it was kept by.
        if let Some(degrees) = self.analysis.temperature
            && (degrees - daudio_core::analysis::ROOM).abs() > f64::EPSILON
        {
            deck.options.push(format!("temp={degrees}"));
        }
        let request = Request {
            project: Some(self.project.clone()),
            name: self.analysis.name.clone(),
            netlist,
            analysis: deck,
            limit: self.limit,
        };
        // A run asked for after the giving up would be one nobody stops.
        self.wanted()?;
        Ok(self.runner.run(request).await?)
    }

    /// An end, once whoever asked has given up.
    fn wanted(&self) -> Result<(), RunError> {
        if *self.given_up.borrow() {
            return Err(RunError::Sim(SimError::Cancelled));
        }
        Ok(())
    }

    /// A sound at another rate, which takes seconds for seconds of it:
    /// given up with the analysis.
    fn at_rate(&self, samples: &[f64], from: f64, to: f64) -> Result<Vec<f64>, RunError> {
        resample::to_rate_while(samples, from, to, || !*self.given_up.borrow())
            .ok_or(RunError::Sim(SimError::Cancelled))
    }

    async fn one(&self, circuit: &Circuit) -> Result<Part, RunError> {
        match self.analysis.kind {
            Kind::Op => self.op(circuit).await,
            Kind::Ac => self.ac(circuit).await,
            Kind::Noise => self.noise(circuit).await,
            Kind::Dc => self.dc(circuit).await,
            Kind::Tran => self.tran(circuit).await,
            Kind::Transfer => self.transfer(circuit).await,
            Kind::Render => self.render(circuit).await,
            Kind::Dissipation => self.dissipation(circuit).await,
        }
    }

    /// Every voltage, the current through every part that has one, and
    /// what each part dissipates.
    async fn op(&self, circuit: &Circuit) -> Result<Part, RunError> {
        let made = self.netlist(
            circuit,
            Options {
                pin_currents: true,
                ..Options::default()
            },
        )?;
        let map = made.map.clone();
        let mut save = vec!["all".to_owned()];
        for name in map.elements.keys() {
            let asked: &[&str] = match name.as_bytes().first() {
                Some(b'r') => &["i", "p"],
                Some(b'd') => &["id", "vd"],
                Some(b'q') => &["ic", "ib", "p"],
                Some(b'j' | b'm') => &["id", "p"],
                _ => &[],
            };
            save.extend(asked.iter().map(|asked| format!("@{name}[{asked}]")));
        }
        let deck = Deck {
            lines: vec![".op".to_owned()],
            save,
            ..Deck::default()
        };
        let outcome = self.run(made, deck).await?;
        let plot = outcome.plots.first().ok_or_else(no_results)?;
        let value = |name: &str| plot.vector(name).and_then(|v| v.real.first().copied());
        let volts = |node: &str| {
            if node == "0" {
                Some(0.0)
            } else {
                value(&format!("v({node})"))
            }
        };
        // ngspice names what it was asked of a device in one of these ways.
        let asked = |element: &str, asked: &str| {
            let name = format!("@{element}[{asked}]");
            value(&name)
                .or_else(|| value(&format!("i({name})")))
                .or_else(|| value(&format!("v({name})")))
        };
        let mut part = Part::new();
        part.ran(&outcome);

        let mut nets: Vec<(&str, f64)> = map
            .nodes
            .iter()
            .filter_map(|(node, net)| Some((net.as_str(), volts(node)?)))
            .collect();
        nets.sort_by(|a, b| a.0.cmp(b.0));
        let of_net = |net: &str| nets.iter().find(|(name, _)| *name == net).map(|(_, v)| *v);

        let mut supplies = Vec::new();
        for port in circuit.ports.iter().filter(|port| port.kind == "supply") {
            let Some(element) = map.supplies.get(&port.name) else {
                continue;
            };
            let emf = port
                .voltage
                .as_deref()
                .and_then(|text| parse_quantity(text, Unit::Volt))
                .unwrap_or(0.0);
            // A source's current is counted into its positive end.
            let current = -value(&format!("i({})", element.to_ascii_lowercase())).unwrap_or(0.0);
            supplies.push((port.name.as_str(), emf, current));
        }

        let mut rows = Vec::new();
        let (mut currents, mut powers) = (Vec::new(), Vec::new());
        for component in &circuit.components {
            let reference = component.reference.as_str();
            let (mut power, mut current, mut carrying) = (None::<f64>, f64::NAN, 0);
            let mut add = |watts: Option<f64>, amperes: Option<f64>| {
                if let Some(watts) = watts.filter(|watts| watts.is_finite()) {
                    power = Some(power.unwrap_or(0.0) + watts);
                }
                if let Some(amperes) = amperes {
                    carrying += 1;
                    current = if carrying == 1 { amperes } else { f64::NAN };
                }
            };
            if let Some(pins) = map.pins.get(reference) {
                let mut watts = Some(0.0);
                for (_, outside, source) in pins {
                    let into = value(&format!("i({source})"));
                    watts = match (watts, volts(outside), into) {
                        (Some(sum), Some(volts), Some(into)) => Some(sum + volts * into),
                        _ => None,
                    };
                }
                let plate = pins
                    .iter()
                    .find(|(pin, ..)| pin == "p")
                    .and_then(|(.., source)| value(&format!("i({source})")));
                add(watts, plate);
            } else {
                for (element, origin) in &map.elements {
                    if *origin != Origin::Component(reference.to_owned()) {
                        continue;
                    }
                    match element.as_bytes().first() {
                        // The resistance a part states of its capacitor
                        // or inductor dissipates as the part; what the
                        // part carries is not that resistance's alone.
                        Some(b'r')
                            if matches!(
                                component.kind.as_str(),
                                "capacitor" | "capacitor_polarized" | "inductor"
                            ) =>
                        {
                            add(asked(element, "p"), None);
                        }
                        Some(b'r') => add(asked(element, "p"), asked(element, "i")),
                        Some(b'd') => {
                            let through = asked(element, "id");
                            let across = asked(element, "vd");
                            add(through.zip(across).map(|(i, v)| i * v), through);
                        }
                        Some(b'q') => add(asked(element, "p"), asked(element, "ic")),
                        Some(b'j' | b'm') => add(asked(element, "p"), asked(element, "id")),
                        Some(b'l') => add(Some(0.0), value(&format!("i({element})"))),
                        // A source that is a part gives as a supply
                        // port's does, and is said with them.
                        Some(letter @ (b'v' | b'i')) => {
                            let at = |pin: &str| {
                                let net = component.pins.get(pin)?.as_deref()?;
                                of_net(net).or_else(|| {
                                    circuit
                                        .nets
                                        .iter()
                                        .any(|n| n.name == net && n.class == "ground")
                                        .then_some(0.0)
                                })
                            };
                            let (Some(plus), Some(minus)) = (at("+"), at("-")) else {
                                continue;
                            };
                            // A voltage source's current is counted
                            // into its positive end; a current source
                            // sends what it is written to from its
                            // positive end to its negative one inside.
                            let given = if *letter == b'v' {
                                value(&format!("i({element})")).map(|into| (plus - minus, -into))
                            } else {
                                component
                                    .value
                                    .as_deref()
                                    .and_then(|text| parse_quantity(text, Unit::Ampere))
                                    .map(|amperes| (minus - plus, amperes))
                            };
                            if let Some((across, current)) = given {
                                supplies.push((reference, across, current));
                                add(Some(0.0), Some(current));
                            }
                        }
                        Some(b'c') => add(Some(0.0), None),
                        _ => {}
                    }
                }
            }
            rows.push(reference.to_owned());
            currents.push(current);
            powers.push(power.unwrap_or(f64::NAN));
        }

        let mut probes = Vec::new();
        for probe in &circuit.probes {
            let read = map.probes.get(&probe.name).and_then(|read| Read::of(read));
            if let Some((read, values)) =
                read.and_then(|read| Some((read.clone(), read.real(plot)?)))
            {
                probes.push((probe.name.as_str(), read.unit(), values[0]));
            }
        }

        // What to read.
        let total: f64 = supplies.iter().map(|(_, emf, current)| emf * current).sum();
        if !supplies.is_empty() {
            let said: Vec<String> = supplies
                .iter()
                .map(|(name, emf, current)| {
                    format!(
                        "{name} at {} gives {} ({})",
                        eng(*emf, "V"),
                        eng(*current, "A"),
                        eng(emf * current, "W")
                    )
                })
                .collect();
            part.summary.push(format!("supplies: {}", said.join("; ")));
        }
        let ports: Vec<String> = circuit
            .ports
            .iter()
            .filter(|port| port.kind != "supply")
            .filter_map(|port| Some(format!("{} {}", port.name, eng(of_net(&port.net)?, "V"))))
            .collect();
        if !ports.is_empty() {
            part.summary.push(format!("ports: {}", ports.join(", ")));
        }
        if !probes.is_empty() {
            let said: Vec<String> = probes
                .iter()
                .map(|(name, unit, value)| format!("{name} {}", eng(*value, unit)))
                .collect();
            part.summary.push(format!("probes: {}", said.join(", ")));
        }
        const SAID: usize = 16;
        let mut said: Vec<String> = nets
            .iter()
            .take(SAID)
            .map(|(net, volts)| format!("{net} {}", eng(*volts, "V")))
            .collect();
        if nets.len() > SAID {
            said.push(format!("and {} more in the data", nets.len() - SAID));
        }
        part.summary.push(format!("nets: {}", said.join(", ")));
        let mut hot: Vec<(&str, f64)> = rows
            .iter()
            .map(String::as_str)
            .zip(powers.iter().copied())
            .filter(|(_, watts)| watts.is_finite() && *watts > 0.0)
            .collect();
        hot.sort_by(|a, b| b.1.total_cmp(&a.1));
        if !hot.is_empty() {
            let said: Vec<String> = hot
                .iter()
                .take(8)
                .map(|(reference, watts)| format!("{reference} {}", eng(*watts, "W")))
                .collect();
            let more = if hot.len() > 8 {
                format!(" (the 8 largest of {})", hot.len())
            } else {
                String::new()
            };
            part.summary
                .push(format!("dissipation: {}{more}", said.join(", ")));
        }
        let unknown: Vec<&str> = rows
            .iter()
            .zip(&powers)
            .filter(|(_, watts)| watts.is_nan())
            .map(|(reference, _)| reference.as_str())
            .collect();
        if !unknown.is_empty() {
            part.note(format!(
                "no dissipation could be worked out for {}",
                unknown.join(", ")
            ));
        }
        part.headline = format!("the supplies give {}", eng(total, "W"));
        if let Some(port) = circuit.ports.iter().find(|port| port.kind == "output")
            && let Some(volts) = of_net(&port.net)
        {
            part.headline
                .push_str(&format!("; {} rests at {}", port.name, eng(volts, "V")));
        }

        let point = OperatingPoint {
            nets: nets
                .iter()
                .map(|(net, volts)| ((*net).to_owned(), *volts))
                .collect(),
            components: rows
                .iter()
                .zip(currents.iter().zip(&powers))
                .map(|(reference, (current, power))| {
                    (
                        reference.clone(),
                        Reading {
                            current: Some(*current).filter(|value| value.is_finite()),
                            power: Some(*power).filter(|value| value.is_finite()),
                        },
                    )
                })
                .collect(),
            swing: BTreeMap::new(),
        };
        part.warnings = daudio_core::results::warnings(circuit, &point);
        let unjudged = daudio_core::results::not_judged(circuit);
        if !unjudged.is_empty() {
            part.note(format!(
                "at rest only bipolar transistors and op-amps are judged, by rules that are \
                 ours: nothing is said of {}, whatever state {} in",
                unjudged.join(", "),
                if unjudged.len() == 1 {
                    "it is"
                } else {
                    "they are"
                }
            ));
        }

        part.tables.push(Table {
            name: "nets".to_owned(),
            rows: nets.iter().map(|(net, _)| (*net).to_owned()).collect(),
            columns: vec![Column::new(
                "voltage",
                "V",
                nets.iter().map(|(_, volts)| *volts).collect(),
            )],
        });
        part.tables.push(Table {
            name: "supplies".to_owned(),
            rows: supplies
                .iter()
                .map(|(name, ..)| (*name).to_owned())
                .collect(),
            columns: vec![
                Column::new("voltage", "V", supplies.iter().map(|s| s.1).collect()),
                Column::new("current", "A", supplies.iter().map(|s| s.2).collect()),
                Column::new("power", "W", supplies.iter().map(|s| s.1 * s.2).collect()),
            ],
        });
        part.tables.push(Table {
            name: "components".to_owned(),
            rows,
            columns: vec![
                Column::new("current", "A", currents),
                Column::new("power", "W", powers),
            ],
        });
        if !probes.is_empty() {
            let column = |unit: &str| {
                probes
                    .iter()
                    .map(|(_, has, value)| if *has == unit { *value } else { f64::NAN })
                    .collect()
            };
            part.tables.push(Table {
                name: "probes".to_owned(),
                rows: probes.iter().map(|(name, ..)| (*name).to_owned()).collect(),
                columns: vec![
                    Column::new("voltage", "V", column("V")),
                    Column::new("current", "A", column("A")),
                ],
            });
        }
        Ok(part)
    }

    /// The range of a sweep over frequency, and its points in a decade.
    fn band(&self) -> Result<(f64, f64, u32), RunError> {
        let analysis = self.analysis;
        let start = self.quantity("start", analysis.start.as_ref(), Unit::Hertz, 10.0)?;
        let stop = self.quantity("stop", analysis.stop.as_ref(), Unit::Hertz, 100e3)?;
        if start >= stop {
            return Err(RunError::Settings(vec![format!(
                "the sweep starts at {} and stops at {}; `stop` must be the higher",
                eng(start, "Hz"),
                eng(stop, "Hz")
            )]));
        }
        Ok((start, stop, analysis.points.unwrap_or(20).clamp(1, 1000)))
    }

    /// Gain and phase from the reference to the output, and the
    /// impedances the circuit shows its source and its load.
    async fn ac(&self, circuit: &Circuit) -> Result<Part, RunError> {
        let analysis = self.analysis;
        let (start, stop, points) = self.band()?;
        let port = input_port(circuit, analysis.input.as_deref())?;
        let options = Options {
            input: Some(&port.name),
            ..Options::default()
        };
        let made = self.netlist(circuit, options)?;
        let output = point(circuit, &made, &output_name(circuit, analysis)?)?;
        let at_input = Read::Voltage(
            made.map
                .node_of(&port.net)
                .unwrap_or("0")
                .to_ascii_lowercase(),
            None,
        );
        let reference = match &analysis.reference {
            Some(name) => point(circuit, &made, name)?,
            None => Point {
                name: port.name.clone(),
                read: at_input.clone(),
            },
        };
        let source = made.map.inputs[&port.name].to_ascii_lowercase();
        let sweep = format!(".ac dec {points} {start:e} {stop:e}");
        let deck = |lines: Vec<String>| Deck {
            lines,
            end: Some(stop),
            ..Deck::default()
        };
        // A second run, with the input silent and one ampere pushed into
        // the output, reads the output's impedance.
        let pushed = match &output.read {
            Read::Voltage(node, None) if node != "0" => Some(node.clone()),
            _ => None,
        };
        let quiet = async {
            let Some(node) = &pushed else {
                return Ok(None);
            };
            let quiet = self.netlist(
                circuit,
                Options {
                    stimulus: "DC 0 AC 0",
                    ..options
                },
            )?;
            let lines = vec![format!("I_daudio_out 0 {node} DC 0 AC 1"), sweep.clone()];
            Ok::<_, RunError>(Some(self.run(quiet, deck(lines)).await?))
        };
        let (driven, quiet) = tokio::join!(self.run(made, deck(vec![sweep.clone()])), quiet);
        let (driven, quiet) = (driven?, quiet?);
        let mut part = Part::new();
        part.ran(&driven);

        let plot = driven.plots.first().ok_or_else(no_results)?;
        let frequency = plot
            .vector("frequency")
            .ok_or_else(no_results)?
            .real
            .clone();
        let out = output.read.complex(plot).ok_or_else(no_results)?;
        let from = reference.read.complex(plot).ok_or_else(no_results)?;
        let gain: Vec<Complex> = out.iter().zip(&from).map(|(a, b)| divide(*a, *b)).collect();
        let gain_db: Vec<f64> = gain.iter().map(|g| decibels(size(*g))).collect();
        let phase: Vec<f64> = gain.iter().map(|g| degrees(*g)).collect();

        // What the circuit shows the source: the voltage at the input
        // over the current into it, without what the source's own
        // capacitance takes.
        let across = at_input.complex(plot).ok_or_else(no_results)?;
        let cable = port
            .source
            .as_ref()
            .and_then(|source| source.capacitance.as_deref())
            .and_then(|text| parse_quantity(text, Unit::Farad))
            .unwrap_or(0.0);
        let input_ohms: Vec<f64> = match Read::Current(source).complex(plot) {
            None => vec![f64::NAN; frequency.len()],
            Some(through) => frequency
                .iter()
                .zip(across.iter().zip(&through))
                .map(|(f, (v, i))| {
                    let omega = TAU * f * cable;
                    let into = (-i.0 + omega * v.1, -i.1 - omega * v.0);
                    size(divide(*v, into))
                })
                .collect(),
        };
        // What the circuit shows the load: what is measured with the load
        // on, less the load.
        let load = circuit
            .ports
            .iter()
            .find(|port| port.kind == "output" && port.name == output.name)
            .and_then(|port| port.load.as_ref());
        let mut output_ohms = Vec::new();
        if let (Some(quiet), Some(node)) = (&quiet, &pushed) {
            part.ran(quiet);
            let measured = quiet
                .plots
                .first()
                .and_then(|plot| Read::Voltage(node.clone(), None).complex(plot))
                .ok_or_else(no_results)?;
            output_ohms = frequency
                .iter()
                .zip(&measured)
                .map(|(f, with_load)| {
                    match load.and_then(|load| load_impedance(load, *f, self.library)) {
                        None => size(*with_load),
                        Some(load) => {
                            let all = divide((1.0, 0.0), *with_load);
                            let of_load = divide((1.0, 0.0), load);
                            size(divide((1.0, 0.0), (all.0 - of_load.0, all.1 - of_load.1)))
                        }
                    }
                })
                .collect();
        }

        let mark = if (start..=stop).contains(&1000.0) {
            1000.0
        } else {
            (start * stop).sqrt()
        };
        let at = |values: &[f64]| response::at(&frequency, values, mark).unwrap_or(f64::NAN);
        let ratio = match (&output.read, &reference.read) {
            (Read::Voltage(..), Read::Voltage(..)) | (Read::Current(_), Read::Current(_)) => "gain",
            _ => "ratio",
        };
        part.summary.push(format!(
            "{ratio} from {} to {}: {} at {} (phase {:.0}°)",
            reference.name,
            output.name,
            db(at(&gain_db)),
            eng(mark, "Hz"),
            // An angle, which wraps: taken the short way round between
            // the points either side of the mark.
            response::angle_at(&frequency, &phase, mark).unwrap_or(f64::NAN)
        ));
        part.headline = format!("{} at {}", db(at(&gain_db)), eng(mark, "Hz"));
        if let Some(band) = response::band(&frequency, &gain_db, 3.0) {
            let low = band.low.map_or_else(
                || format!("below {}", eng(start, "Hz")),
                |low| eng(low, "Hz"),
            );
            let high = band.high.map_or_else(
                || format!("above {}", eng(stop, "Hz")),
                |high| eng(high, "Hz"),
            );
            part.summary.push(format!(
                "largest {} at {}; within 3 dB of that from {low} to {high}",
                db(band.peak),
                eng(band.peak_at, "Hz")
            ));
            part.headline
                .push_str(&format!(", within 3 dB from {low} to {high}"));
        }
        let mut impedances = format!(
            "input impedance at {}: {}",
            eng(mark, "Hz"),
            eng(at(&input_ohms), "Ω")
        );
        if !output_ohms.is_empty() {
            impedances.push_str(&format!(
                "; output impedance: {}",
                eng(at(&output_ohms), "Ω")
            ));
        }
        part.summary.push(impedances);
        // The source's own voltage is one volt.
        let into: Vec<f64> = across.iter().map(|v| decibels(size(*v))).collect();
        if at(&into).abs() >= 0.05 {
            part.summary.push(format!(
                "at {} the signal is {} against the source's own at {}",
                port.name,
                db(at(&into)),
                eng(mark, "Hz")
            ));
        }

        let mut columns = vec![
            Column::new("frequency", "Hz", frequency),
            Column::new("gain", "dB", gain_db),
            Column::new("phase", "deg", phase),
            Column::new("input impedance", "ohm", input_ohms),
        ];
        if !output_ohms.is_empty() {
            columns.push(Column::new("output impedance", "ohm", output_ohms));
        }
        part.tables.push(Table {
            name: "response".to_owned(),
            rows: Vec::new(),
            columns,
        });
        Ok(part)
    }

    /// The noise at the output over a band, and what it would be as a
    /// signal at the input.
    async fn noise(&self, circuit: &Circuit) -> Result<Part, RunError> {
        let analysis = self.analysis;
        let start = self.quantity("start", analysis.start.as_ref(), Unit::Hertz, 20.0)?;
        let stop = self.quantity("stop", analysis.stop.as_ref(), Unit::Hertz, 20e3)?;
        if start >= stop {
            return Err(RunError::Settings(vec![
                "`stop` must be higher than `start`".to_owned(),
            ]));
        }
        let points = analysis.points.unwrap_or(20).clamp(1, 1000);
        let port = input_port(circuit, analysis.input.as_deref())?;
        let made = self.netlist(
            circuit,
            Options {
                input: Some(&port.name),
                ..Options::default()
            },
        )?;
        let output = point(circuit, &made, &output_name(circuit, analysis)?)?;
        let at = match &output.read {
            Read::Voltage(plus, None) => format!("v({plus})"),
            Read::Voltage(plus, Some(minus)) => format!("v({plus},{minus})"),
            Read::Current(_) => {
                return Err(RunError::Settings(vec![format!(
                    "noise is measured as a voltage, and `{}` is a current",
                    output.name
                )]));
            }
        };
        let source = &made.map.inputs[&port.name];
        let deck = Deck {
            lines: vec![format!(
                ".noise {at} {source} dec {points} {start:e} {stop:e}"
            )],
            end: Some(stop),
            ..Deck::default()
        };
        let outcome = self.run(made, deck).await?;
        let mut part = Part::new();
        part.ran(&outcome);
        let with = |name: &str| {
            outcome
                .plots
                .iter()
                .find_map(|plot| plot.vector(name).map(|vector| (plot, vector.real.clone())))
        };
        let (plot, out_density) = with("onoise_spectrum").ok_or_else(no_results)?;
        let (_, in_density) = with("inoise_spectrum").ok_or_else(no_results)?;
        let frequency = plot
            .vector("frequency")
            .ok_or_else(no_results)?
            .real
            .clone();
        let total = |name: &str| {
            with(&format!("v({name})"))
                .or_else(|| with(name))
                .and_then(|(_, values)| values.first().copied())
        };
        let out_total = total("onoise_total").ok_or_else(no_results)?;
        let in_total = total("inoise_total").unwrap_or(f64::NAN);
        let band = format!("from {} to {}", eng(start, "Hz"), eng(stop, "Hz"));
        part.summary.push(format!(
            "noise at {}: {} rms {band} ({:.1} dBV)",
            output.name,
            eng(out_total, "V"),
            decibels(out_total)
        ));
        part.summary.push(format!(
            "referred to the input {}: {} rms",
            port.name,
            eng(in_total, "V")
        ));
        let mark = if (start..=stop).contains(&1000.0) {
            1000.0
        } else {
            (start * stop).sqrt()
        };
        let density = |values: &[f64]| {
            eng(
                response::at(&frequency, values, mark).unwrap_or(f64::NAN),
                "V/√Hz",
            )
        };
        part.summary.push(format!(
            "density at {}: {} at the output, {} referred to the input",
            eng(mark, "Hz"),
            density(&out_density),
            density(&in_density)
        ));
        part.note(
            "the source's own resistance makes part of this noise, as it does on the bench"
                .to_owned(),
        );
        part.headline = format!("{} rms {band}", eng(out_total, "V"));
        part.tables.push(Table {
            name: "totals".to_owned(),
            rows: vec!["output".to_owned(), "input".to_owned()],
            columns: vec![Column::new("voltage", "V", vec![out_total, in_total])],
        });
        part.tables.push(Table {
            name: "noise".to_owned(),
            rows: Vec::new(),
            columns: vec![
                Column::new("frequency", "Hz", frequency),
                Column::new("output density", "V/rtHz", out_density),
                Column::new("input density", "V/rtHz", in_density),
            ],
        });
        Ok(part)
    }

    /// The output as the direct voltage of an input or a supply is swept.
    async fn dc(&self, circuit: &Circuit) -> Result<Part, RunError> {
        let analysis = self.analysis;
        let made = self.netlist(circuit, Options::default())?;
        let swept = match &analysis.source {
            Some(name) => name.clone(),
            None => input_port(circuit, None)?.name.clone(),
        };
        let supply = circuit
            .ports
            .iter()
            .find(|port| port.kind == "supply" && port.name == swept);
        let element = made
            .map
            .inputs
            .get(&swept)
            .or_else(|| made.map.supplies.get(&swept))
            .cloned()
            .ok_or_else(|| {
                RunError::Settings(vec![format!(
                    "there is no input or supply port `{swept}` to sweep"
                )])
            })?;
        // An input from a volt below nothing to a volt above; a supply
        // from nothing to its voltage.
        let whole = supply
            .and_then(|port| parse_quantity(port.voltage.as_deref()?, Unit::Volt))
            .map_or((-1.0, 1.0), |volts| (0.0, volts));
        let start = self.quantity("start", analysis.start.as_ref(), Unit::Volt, whole.0)?;
        let stop = self.quantity("stop", analysis.stop.as_ref(), Unit::Volt, whole.1)?;
        let points = analysis.points.unwrap_or(101).clamp(2, 100_000);
        if start == stop {
            return Err(RunError::Settings(vec![
                "`start` and `stop` are the same voltage".to_owned(),
            ]));
        }
        let step = (stop - start) / f64::from(points - 1);
        let output = point(circuit, &made, &output_name(circuit, analysis)?)?;
        let deck = Deck {
            lines: vec![format!(".dc {element} {start:e} {stop:e} {step:e}")],
            ..Deck::default()
        };
        let outcome = self.run(made, deck).await?;
        let mut part = Part::new();
        part.ran(&outcome);
        let plot = outcome.plots.first().ok_or_else(no_results)?;
        let sweep = plot.vectors.first().ok_or_else(no_results)?.real.clone();
        let out = output.read.real(plot).ok_or_else(no_results)?;
        let unit = output.read.unit();
        let (first, last) = (out[0], out[out.len() - 1]);
        part.summary.push(format!(
            "{} goes from {} to {} as {swept} goes from {} to {}",
            output.name,
            eng(first, unit),
            eng(last, unit),
            eng(start, "V"),
            eng(stop, "V")
        ));
        let found = level(&out);
        if found.highest - found.lowest < 1e-4 * (stop - start).abs() {
            part.summary.push(format!(
                "{} does not move: a capacitor in the path keeps a steady voltage from it; \
                 a `transfer` analysis traces the curve with a sine",
                output.name
            ));
        } else {
            let steepest = (1..out.len())
                .max_by(|a, b| {
                    (out[*a] - out[a - 1])
                        .abs()
                        .total_cmp(&(out[*b] - out[b - 1]).abs())
                })
                .unwrap_or(1);
            let slope = (out[steepest] - out[steepest - 1]) / step;
            part.summary.push(format!(
                "it reaches from {} to {}; steepest at {swept} = {}, where it moves {} for a volt",
                eng(found.lowest, unit),
                eng(found.highest, unit),
                eng((sweep[steepest] + sweep[steepest - 1]) / 2.0, "V"),
                eng(slope, unit),
            ));
        }
        part.headline = format!(
            "{} from {} to {}",
            output.name,
            eng(found.lowest, unit),
            eng(found.highest, unit)
        );
        part.tables.push(Table {
            name: "sweep".to_owned(),
            rows: Vec::new(),
            columns: vec![
                Column::new(&swept, "V", sweep),
                Column::new(&output.name, unit, out),
            ],
        });
        Ok(part)
    }

    /// How many samples a second a transient run gives.
    fn rate(&self) -> Result<f64, RunError> {
        self.quantity("rate", self.analysis.rate.as_ref(), Unit::Hertz, USUAL_RATE)
    }

    /// The same for a run whose signal has a highest tone: where no
    /// `rate` is given, enough for that tone's harmonics, and whether
    /// that is more than the usual.
    fn rate_for(&self, highest: f64) -> Result<(f64, bool), RunError> {
        let rate = self.rate()?;
        let wanted = OVER_A_TONE * highest;
        Ok(if self.analysis.rate.is_none() && wanted > rate {
            (wanted, true)
        } else {
            (rate, false)
        })
    }

    /// The highest tone a signal is made of, where it is made of tones:
    /// what the rate of its run has to leave room over.
    fn highest(&self, signal: &Signal) -> Result<f64, RunError> {
        let hertz = |written| self.quantity("f", Some(written), Unit::Hertz, 0.0);
        Ok(match signal {
            Signal::Sine { frequency, .. } | Signal::Burst { frequency, .. } => hertz(frequency)?,
            Signal::TwoTone { frequencies, .. } => {
                hertz(&frequencies[0])?.max(hertz(&frequencies[1])?)
            }
            Signal::Generator(generated) => {
                match crate::generator::generator(generated).map(|made| made.wave) {
                    Ok(Wave::Sine { frequency }) => frequency,
                    _ => 0.0,
                }
            }
            _ => 0.0,
        })
    }

    /// What the source does for a signal, as SPICE writes it, and how
    /// long the run is if the settings do not say.
    fn stimulus(&self, signal: &Signal, time: Option<f64>) -> Result<(Driven, f64), RunError> {
        let hertz = |name: &str, written| self.quantity(name, Some(written), Unit::Hertz, 0.0);
        let volts = |name: &str, written| self.quantity(name, Some(written), Unit::Volt, 0.0);
        let usual = time.unwrap_or(20e-3);
        let (written, time) = match signal {
            Signal::Sine {
                frequency,
                amplitude,
            } => {
                let frequency = hertz("signal.frequency", frequency)?;
                let amplitude = volts("signal.amplitude", amplitude)?;
                (format!("DC 0 SIN(0 {amplitude:e} {frequency:e})"), usual)
            }
            Signal::TwoTone {
                frequencies: [first, second],
                amplitude,
            } => {
                let first = TAU * hertz("signal.frequencies", first)?;
                let second = TAU * hertz("signal.frequencies", second)?;
                let amplitude = volts("signal.amplitude", amplitude)?;
                (
                    format!("V={amplitude:e}*(sin({first:e}*time)+sin({second:e}*time))"),
                    usual,
                )
            }
            Signal::Step { from, to, at, rise } => {
                let from = volts("signal.from", from)?;
                let to = volts("signal.to", to)?;
                let at = self.quantity("signal.at", at.as_ref(), Unit::Second, usual / 10.0)?;
                let rise = self.quantity("signal.rise", rise.as_ref(), Unit::Second, 1e-6)?;
                (
                    format!("DC {from:e} PULSE({from:e} {to:e} {at:e} {rise:e} {rise:e} 1e6 2e6)"),
                    usual,
                )
            }
            Signal::Burst {
                frequency,
                amplitude,
                cycles,
            } => {
                let frequency = hertz("signal.frequency", frequency)?;
                let amplitude = volts("signal.amplitude", amplitude)?;
                let ends = f64::from(*cycles) / frequency;
                (
                    format!(
                        "V=time < {ends:e} ? {amplitude:e}*sin({:e}*time) : 0",
                        TAU * frequency
                    ),
                    time.unwrap_or(ends * 3.0),
                )
            }
            Signal::Clip { .. } | Signal::Sound { .. } => {
                let (clip, scale, _) = self.heard(signal)?;
                let length = time.unwrap_or_else(|| clip.seconds().min(LONGEST_CLIP));
                if length > LONGEST_CLIP {
                    return Err(RunError::Settings(vec![format!(
                        "a transient run takes at most {LONGEST_CLIP} s of a clip; `time` asks \
                         for {}",
                        eng(length, "s")
                    )]));
                }
                let rate = f64::from(clip.rate);
                let samples = clip.mono();
                let count = ((length * rate).ceil() as usize + 1).min(samples.len());
                let volts = samples[..count]
                    .iter()
                    .map(|sample| f64::from(*sample) * scale)
                    .collect();
                return Ok((
                    Driven::Samples {
                        volts: Arc::new(volts),
                        rate,
                    },
                    length,
                ));
            }
            Signal::Generator(generated) => {
                let made = crate::generator::generator(generated).map_err(RunError::Settings)?;
                let length = time.unwrap_or_else(|| generated.seconds());
                match crate::generator::written(&made) {
                    Some(written) => (written, length),
                    None => {
                        // What SPICE has no word for is given as samples
                        // at the run's own rate.
                        let rate = self.rate()?;
                        too_many(length, rate)?;
                        let volts = crate::generator::volts(&made, rate, length)
                            .map_err(RunError::Settings)?;
                        return Ok((
                            Driven::Samples {
                                volts: Arc::new(volts),
                                rate,
                            },
                            length,
                        ));
                    }
                }
            }
        };
        Ok((Driven::Written(written), time))
    }

    /// A transient run, and evenly spaced samples of the input, of what
    /// is measured and of every probe.
    async fn waves(
        &self,
        circuit: &Circuit,
        driven: &Driven,
        time: f64,
        rate: f64,
    ) -> Result<Waves, RunError> {
        // A source that follows samples is given them as the run goes;
        // in the netlist it is one that can take them.
        let stimulus = match driven {
            Driven::Written(written) => written.as_str(),
            Driven::Samples { .. } => "DC 0 PWL(0 0 1 0)",
            Driven::Started(_) => "DC 0",
        };
        let analysis = self.analysis;
        // What the run is against: the input that is driven, or the
        // first supply where the supplies are what start it.
        let port = match driven {
            Driven::Started(_) => circuit
                .ports
                .iter()
                .find(|port| port.kind == "supply")
                .ok_or_else(nothing_starts)?,
            _ => input_port(circuit, analysis.input.as_deref())?,
        };
        let made = self.netlist(
            circuit,
            match driven {
                Driven::Started(over) => Options {
                    switched_on: Some(*over),
                    ..Options::default()
                },
                _ => Options {
                    stimulus,
                    input: Some(&port.name),
                    ..Options::default()
                },
            },
        )?;
        let output = point(circuit, &made, &output_name(circuit, analysis)?)?;
        let mut points = vec![
            Point {
                name: port.name.clone(),
                read: Read::Voltage(
                    made.map
                        .node_of(&port.net)
                        .unwrap_or("0")
                        .to_ascii_lowercase(),
                    None,
                ),
            },
            output,
        ];
        for probe in &circuit.probes {
            let read = made
                .map
                .probes
                .get(&probe.name)
                .and_then(|read| Read::of(read));
            if let Some(read) = read.filter(|_| points.iter().all(|p| p.name != probe.name)) {
                points.push(Point {
                    name: probe.name.clone(),
                    read,
                });
            }
        }
        let mut save: Vec<String> = points.iter().flat_map(|point| point.read.save()).collect();
        save.sort();
        save.dedup();
        let step = 1.0 / rate;
        let deck = Deck {
            tran: Some(Tran {
                step,
                stop: time,
                start: 0.0,
                max_step: Some(match driven {
                    Driven::Started(_) => step / STARTED_FINER,
                    _ => step,
                }),
            }),
            save,
            follow: match driven {
                Driven::Written(_) | Driven::Started(_) => None,
                Driven::Samples { volts, rate } => Some(Follow {
                    source: made.map.inputs[&port.name].to_ascii_lowercase(),
                    rate: *rate,
                    samples: volts.clone(),
                }),
            },
            ..Deck::default()
        };
        let hash = daudio_core::netlist::hash_of(&format!("{}\n{}", made.hash(), deck.key()));
        let outcome = self.run(made, deck).await?;
        let plot = outcome
            .plots
            .iter()
            .find(|plot| plot.vector("time").is_some())
            .ok_or_else(no_results)?;
        let times = &plot.vector("time").ok_or_else(no_results)?.real;
        let count = (time * rate + 1e-6).floor() as usize + 1;
        let mut traces = Vec::new();
        for point in &points {
            let values = point.read.real(plot).ok_or_else(no_results)?;
            traces.push((
                point.name.clone(),
                point.read.unit(),
                resample::uniform(times, &values, 0.0, rate, count),
            ));
        }
        Ok(Waves {
            rate,
            traces,
            outcome,
            netlist: hash,
        })
    }

    /// What each part dissipates on average with a sine at the input, at
    /// each of a few shares of its amplitude: a run for each, and the
    /// mean of every part's power over the whole cycles of its second
    /// half.
    async fn dissipation(&self, circuit: &Circuit) -> Result<Part, RunError> {
        let analysis = self.analysis;
        let (usual, usual_said) = usual_signal(circuit, analysis.input.as_deref());
        let Signal::Sine {
            frequency,
            amplitude,
        } = analysis.signal.as_ref().unwrap_or(&usual)
        else {
            return Err(RunError::Settings(vec![
                "dissipation is found under a sine: give `signal` as one".to_owned(),
            ]));
        };
        let frequency = self.quantity("signal.frequency", Some(frequency), Unit::Hertz, 0.0)?;
        let amplitude = self.quantity("signal.amplitude", Some(amplitude), Unit::Volt, 0.0)?;
        if frequency <= 0.0 {
            return Err(RunError::Settings(vec![
                "`signal.frequency` must be more than nothing".to_owned(),
            ]));
        }
        // Twenty cycles, of which the last ten are measured.
        let time = self.quantity(
            "time",
            analysis.time.as_ref(),
            Unit::Second,
            20.0 / frequency,
        )?;
        let rate = self.rate()?;
        too_many(time, rate)?;
        let levels = analysis
            .levels
            .clone()
            .unwrap_or_else(|| daudio_core::heat::LEVELS.to_vec());
        let port = input_port(circuit, analysis.input.as_deref())?;
        let count = (time * rate + 1e-6).floor() as usize + 1;
        let window = tone::whole_cycles(rate, frequency, count / 2);
        if window == 0 {
            return Err(RunError::Settings(vec![format!(
                "the run is too short to hold a whole cycle of the signal in its second half; it \
                 needs at least {}",
                eng(2.0 / frequency, "s")
            )]));
        }
        let rows: Vec<String> = circuit
            .components
            .iter()
            .map(|component| component.reference.clone())
            .collect();
        let mut part = Part::new();
        if analysis.signal.is_none() {
            part.note(usual_said);
        }
        let mut columns: Vec<Vec<f64>> = Vec::new();
        // The least and the most each net is at over all of every run,
        // from where it rests: what copper on it is spaced for.
        let mut swing: BTreeMap<String, [f64; 2]> = BTreeMap::new();
        for share in &levels {
            let stimulus = format!("DC 0 SIN(0 {:e} {frequency:e})", amplitude * share);
            let made = self.netlist(
                circuit,
                Options {
                    stimulus: &stimulus,
                    input: Some(&port.name),
                    pin_currents: true,
                    ..Options::default()
                },
            )?;
            let map = made.map.clone();
            let mut save = Vec::new();
            for name in map.elements.keys() {
                let asked: &[&str] = match name.as_bytes().first() {
                    Some(b'r' | b'q' | b'j' | b'm') => &["p"],
                    Some(b'd') => &["id", "vd"],
                    _ => &[],
                };
                save.extend(asked.iter().map(|asked| format!("@{name}[{asked}]")));
            }
            for pins in map.pins.values() {
                for (_, outside, source) in pins {
                    if outside != "0" {
                        save.push(format!("v({outside})"));
                    }
                    save.push(format!("i({source})"));
                }
            }
            save.extend(map.nodes.keys().map(|node| format!("v({node})")));
            save.sort();
            save.dedup();
            let step = 1.0 / rate;
            let deck = Deck {
                tran: Some(Tran {
                    step,
                    stop: time,
                    start: 0.0,
                    max_step: Some(step),
                }),
                save,
                ..Deck::default()
            };
            let outcome = self.run(made, deck).await?;
            part.ran(&outcome);
            let plot = outcome
                .plots
                .iter()
                .find(|plot| plot.vector("time").is_some())
                .ok_or_else(no_results)?;
            let times = &plot.vector("time").ok_or_else(no_results)?.real;
            let series = |name: &str| plot.vector(name).map(|vector| vector.real.as_slice());
            let asked = |element: &str, asked: &str| {
                let name = format!("@{element}[{asked}]");
                series(&name)
                    .or_else(|| series(&format!("i({name})")))
                    .or_else(|| series(&format!("v({name})")))
            };
            for (node, net) in &map.nodes {
                let Some(volts) = series(&format!("v({node})")) else {
                    continue;
                };
                let (least, most) = volts.iter().filter(|volts| volts.is_finite()).fold(
                    (f64::INFINITY, f64::NEG_INFINITY),
                    |(least, most), volts| (least.min(*volts), most.max(*volts)),
                );
                if least <= most {
                    let known = swing.entry(net.clone()).or_insert([least, most]);
                    *known = [known[0].min(least), known[1].max(most)];
                }
            }
            // The mean over the whole cycles at the end, of the power
            // as it is at each moment.
            let mean = |watts: &[f64]| {
                let even = resample::uniform(times, watts, 0.0, rate, count);
                level(&even[count - window..]).mean
            };
            let mut column = Vec::new();
            for component in &circuit.components {
                let reference = component.reference.as_str();
                let mut watts: Option<Vec<f64>> = None;
                let add = |more: Option<Vec<f64>>, watts: &mut Option<Vec<f64>>| {
                    if let Some(more) = more {
                        *watts = Some(match watts.take() {
                            Some(had) => had.iter().zip(&more).map(|(a, b)| a + b).collect(),
                            None => more,
                        });
                    }
                };
                if let Some(pins) = map.pins.get(reference) {
                    let mut sum = Some(vec![0.0; times.len()]);
                    for (_, outside, source) in pins {
                        let into = series(&format!("i({source})"));
                        let volts = if outside == "0" {
                            None
                        } else {
                            series(&format!("v({outside})"))
                        };
                        sum = match (sum, into, volts, outside == "0") {
                            (Some(sum), Some(_), _, true) => Some(sum),
                            (Some(sum), Some(into), Some(volts), false) => Some(
                                sum.iter()
                                    .zip(into.iter().zip(volts))
                                    .map(|(sum, (i, v))| sum + i * v)
                                    .collect(),
                            ),
                            _ => None,
                        };
                    }
                    add(sum, &mut watts);
                } else {
                    for (element, origin) in &map.elements {
                        if *origin != Origin::Component(reference.to_owned()) {
                            continue;
                        }
                        match element.as_bytes().first() {
                            Some(b'r' | b'q' | b'j' | b'm') => {
                                add(asked(element, "p").map(<[f64]>::to_vec), &mut watts);
                            }
                            Some(b'd') => {
                                let through = asked(element, "id");
                                let across = asked(element, "vd");
                                add(
                                    through.zip(across).map(|(i, v)| {
                                        i.iter().zip(v).map(|(i, v)| i * v).collect()
                                    }),
                                    &mut watts,
                                );
                            }
                            Some(b'l' | b'c') => add(Some(vec![0.0; times.len()]), &mut watts),
                            _ => {}
                        }
                    }
                }
                column.push(watts.map_or(f64::NAN, |watts| mean(&watts)));
            }
            columns.push(column);
        }
        // The most of each part, and the level it is at.
        let (mut worst, mut at) = (Vec::new(), Vec::new());
        for row in 0..rows.len() {
            let found = columns
                .iter()
                .zip(&levels)
                .map(|(column, level)| (column[row], *level))
                .filter(|(watts, _)| watts.is_finite())
                .max_by(|a, b| a.0.total_cmp(&b.0));
            worst.push(found.map_or(f64::NAN, |(watts, _)| watts));
            at.push(found.map_or(f64::NAN, |(_, level)| level));
        }
        let mut hot: Vec<(&str, f64, f64)> = rows
            .iter()
            .map(String::as_str)
            .zip(worst.iter().copied().zip(at.iter().copied()))
            .map(|(reference, (watts, level))| (reference, watts, level))
            .filter(|(_, watts, _)| watts.is_finite() && *watts > 0.0)
            .collect();
        hot.sort_by(|a, b| b.1.total_cmp(&a.1));
        part.summary.push(format!(
            "a sine of {} at {} of {} peak, the mean over {} cycles of each",
            eng(frequency, "Hz"),
            levels
                .iter()
                .map(|level| format!("{level}"))
                .collect::<Vec<_>>()
                .join(", "),
            eng(amplitude, "V"),
            (window as f64 * frequency / rate).round()
        ));
        if !hot.is_empty() {
            let said: Vec<String> = hot
                .iter()
                .take(8)
                .map(|(reference, watts, level)| {
                    format!("{reference} {} at {level}", eng(*watts, "W"))
                })
                .collect();
            let more = if hot.len() > 8 {
                format!(" (the 8 largest of {})", hot.len())
            } else {
                String::new()
            };
            part.summary
                .push(format!("most dissipation: {}{more}", said.join(", ")));
        }
        part.headline = match hot.first() {
            Some((reference, watts, level)) => format!(
                "{reference} dissipates most: {} at {level} of the signal",
                eng(*watts, "W")
            ),
            None => "nothing dissipates".to_owned(),
        };
        let mut table = vec![Column::new("most", "W", worst), Column::new("at", "", at)];
        for (level, column) in levels.iter().zip(columns) {
            table.push(Column::new(&format!("at {level}"), "W", column));
        }
        part.tables.push(Table {
            name: "dissipation".to_owned(),
            rows,
            columns: table,
        });
        if !swing.is_empty() {
            part.tables.push(Table {
                name: "swing".to_owned(),
                rows: swing.keys().cloned().collect(),
                columns: vec![
                    Column::new("least", "V", swing.values().map(|found| found[0]).collect()),
                    Column::new("most", "V", swing.values().map(|found| found[1]).collect()),
                ],
            });
        }
        Ok(part)
    }

    /// What a circuit that has no input does from the moment its
    /// supplies are switched on: an oscillator, a supply, a bias that
    /// takes its time. At rest nothing of it moves, so a run from rest
    /// would show nothing.
    async fn started(&self, circuit: &Circuit) -> Result<Part, RunError> {
        let analysis = self.analysis;
        let time = self.quantity("time", analysis.time.as_ref(), Unit::Second, 20e-3)?;
        let rate = self.rate()?;
        // The limit is on what ngspice is asked for, which here is
        // `STARTED_FINER` steps to a sample.
        if time * rate * STARTED_FINER > MOST_POINTS {
            return Err(RunError::Settings(vec![format!(
                "{} at {} is {:.0} points, since a run that the supplies start is held to \
                 {STARTED_FINER} steps a sample, and a run gives at most 4 million; shorten \
                 `time` or lower `rate`",
                eng(time, "s"),
                eng(rate, "Hz"),
                time * rate * STARTED_FINER
            )]));
        }
        let waves = self
            .waves(circuit, &Driven::Started(SWITCHED_OVER), time, rate)
            .await?;
        let mut part = Part::new();
        part.ran(&waves.outcome);
        let (name, unit, out) = waves.output();
        let count = out.len();
        let supplies: Vec<&str> = circuit
            .ports
            .iter()
            .filter(|port| port.kind == "supply")
            .map(|port| port.name.as_str())
            .collect();
        part.note(format!(
            "the circuit has no input to drive, so this is what it does from nothing once {} \
             switched on: {} at nothing where the run starts and at {} voltage {} later, \
             which is ours",
            if supplies.len() == 1 {
                "its supply is"
            } else {
                "its supplies are"
            },
            supplies.join(", "),
            if supplies.len() == 1 { "its" } else { "their" },
            eng(SWITCHED_OVER, "s"),
        ));
        let later = &out[count / 2..];
        part.summary
            .push(format!("{name} over the whole run: {}", swing(out, unit)));
        match tone::repeats(later, rate) {
            Some(hertz) => {
                part.summary.push(format!(
                    "over its second half {name} repeats at {}: {}",
                    eng(hertz, "Hz"),
                    swing(later, unit)
                ));
                part.headline = format!("{name} repeats at {}", eng(hertz, "Hz"));
            }
            None => {
                let end = level(&out[count - (count / 20).max(1)..]);
                let still = end.peak() <= 1e-3 * level(out).peak().max(f64::MIN_POSITIVE);
                if still {
                    part.summary.push(format!(
                        "{name} does not repeat: it ends at {}",
                        eng(end.mean, unit)
                    ));
                    part.headline = format!("{name} ends at {}", eng(end.mean, unit));
                } else {
                    part.summary.push(format!(
                        "{name} neither repeats over the second half of the run nor has come to \
                         rest by its end: a longer `time` shows which it does"
                    ));
                    part.headline = format!("{name} {}", swing(later, unit));
                }
            }
        }
        part.tables.push(waves.table("waveforms", 0));
        Ok(part)
    }

    /// What the circuit does over time with a signal at its input.
    async fn tran(&self, circuit: &Circuit) -> Result<Part, RunError> {
        let analysis = self.analysis;
        if analysis.signal.is_none() && analysis.input.is_none() && !has_input(circuit) {
            return self.started(circuit).await;
        }
        let (usual, usual_said) = usual_signal(circuit, analysis.input.as_deref());
        let signal = analysis.signal.as_ref().unwrap_or(&usual);
        let asked = match &analysis.time {
            Some(time) => Some(self.quantity("time", Some(time), Unit::Second, 0.0)?),
            None => None,
        };
        let (stimulus, time) = self.stimulus(signal, asked)?;
        let (rate, raised) = self.rate_for(self.highest(signal)?)?;
        too_many(time, rate)?;
        let waves = self.waves(circuit, &stimulus, time, rate).await?;
        let mut part = Part::new();
        part.ran(&waves.outcome);
        if raised {
            part.note(format!(
                "the run is at {} and not the usual {}: {OVER_A_TONE} times its highest tone, \
                 so that its harmonics are under half the rate. `rate` asks for another",
                eng(rate, "Hz"),
                eng(USUAL_RATE, "Hz")
            ));
        }
        if analysis.signal.is_none() {
            part.note(usual_said);
        }
        let input = waves.input();
        let (name, unit, out) = waves.output();
        let count = out.len();
        part.summary.push(format!("{name}: {}", swing(out, unit)));
        part.summary
            .push(format!("{}: {}", waves.traces[0].0, swing(input, "V")));
        part.headline = format!("{name} {}", swing(out, unit));
        match signal {
            Signal::Sine { frequency, .. } => {
                let frequency = self.quantity("f", Some(frequency), Unit::Hertz, 0.0)?;
                sine_report(&mut part, &waves, frequency);
            }
            Signal::TwoTone { frequencies, .. } => {
                let first = self.quantity("f", Some(&frequencies[0]), Unit::Hertz, 0.0)?;
                let second = self.quantity("f", Some(&frequencies[1]), Unit::Hertz, 0.0)?;
                // Whole cycles of what the two have in common hold whole
                // cycles of both and of everything they make together.
                let common = {
                    let (mut a, mut b) = (first.round() as u64, second.round() as u64);
                    while b != 0 {
                        (a, b) = (b, a % b);
                    }
                    a.max(1) as f64
                };
                let window = tone::whole_cycles(rate, common, count / 2);
                if window == 0 {
                    part.note(format!(
                        "the run is too short to tell the tones from what they make together; \
                         it needs at least {}",
                        eng(4.0 / common, "s")
                    ));
                } else {
                    let block = &out[count - window..];
                    let amplitude = |frequency: f64| tone::component(block, rate, frequency).0;
                    let (a1, a2) = (amplitude(first), amplitude(second));
                    part.summary.push(format!(
                        "at {} and {}: {} and {} peak",
                        eng(first, "Hz"),
                        eng(second, "Hz"),
                        eng(a1, unit),
                        eng(a2, unit)
                    ));
                    let tones = (a1 + a2) / 2.0;
                    let products = [
                        ("f2-f1", (second - first).abs()),
                        ("f1+f2", first + second),
                        ("2f1-f2", (2.0 * first - second).abs()),
                        ("2f2-f1", (2.0 * second - first).abs()),
                    ];
                    let mut rows = Vec::new();
                    let (mut at, mut levels) = (Vec::new(), Vec::new());
                    for (what, frequency) in products {
                        if frequency > 0.0 && frequency < rate / 2.0 {
                            rows.push(what.to_owned());
                            at.push(frequency);
                            levels.push(decibels(amplitude(frequency) / tones));
                        }
                    }
                    let said: Vec<String> = rows
                        .iter()
                        .zip(at.iter().zip(&levels))
                        .map(|(what, (f, level))| {
                            format!("{what} ({}) {}", eng(*f, "Hz"), db(*level))
                        })
                        .collect();
                    part.summary.push(format!(
                        "intermodulation, against the tones: {}",
                        said.join(", ")
                    ));
                    let worst = levels.iter().copied().fold(f64::MIN, f64::max);
                    part.headline = format!("intermodulation at most {}", db(worst));
                    part.tables.push(Table {
                        name: "intermodulation".to_owned(),
                        rows,
                        columns: vec![
                            Column::new("frequency", "Hz", at),
                            Column::new("level", "dB", levels),
                        ],
                    });
                }
            }
            Signal::Step { at, .. } => {
                let at = self.quantity("signal.at", at.as_ref(), Unit::Second, time / 10.0)?;
                let before = ((at * rate).floor() as usize).min(count - 1);
                let rest = out[before];
                let tail = &out[count - (count / 20).max(1)..];
                let end = level(tail).mean;
                let (peak_at, peak) = out[before..]
                    .iter()
                    .copied()
                    .enumerate()
                    .max_by(|a, b| (a.1 - rest).abs().total_cmp(&(b.1 - rest).abs()))
                    .unwrap_or((0, rest));
                part.summary.push(format!(
                    "{name} rests at {}, is furthest from it at {} ({} after the step), and \
                     ends at {}",
                    eng(rest, unit),
                    eng(peak, unit),
                    eng(peak_at as f64 / rate, "s"),
                    eng(end, unit)
                ));
                let moved = end - rest;
                if moved.abs() > 0.1 * (peak - rest).abs() && moved != 0.0 {
                    let along = |share: f64| {
                        out[before..]
                            .iter()
                            .position(|value| (value - rest) / moved >= share)
                    };
                    if let (Some(tenth), Some(most)) = (along(0.1), along(0.9)) {
                        part.summary.push(format!(
                            "it goes from 10 % to 90 % of the way in {}; overshoot {}",
                            eng((most - tenth) as f64 / rate, "s"),
                            percent(((peak - rest) / moved - 1.0).max(0.0))
                        ));
                    }
                } else {
                    part.summary.push(format!(
                        "{name} comes back to where it rests: a steady voltage does not pass"
                    ));
                }
                part.headline = format!(
                    "{name} from {} to {}, by way of {}",
                    eng(rest, unit),
                    eng(end, unit),
                    eng(peak, unit)
                );
            }
            Signal::Burst {
                frequency, cycles, ..
            } => {
                let frequency = self.quantity("f", Some(frequency), Unit::Hertz, 0.0)?;
                let ends = ((f64::from(*cycles) / frequency * rate).ceil() as usize).min(count - 1);
                let rest = out[0];
                let during = level(&out[..=ends]);
                let reach = (during.highest - rest).max(rest - during.lowest);
                part.summary.push(format!(
                    "during the burst {name} goes from {} to {} about its rest at {}",
                    eng(during.lowest, unit),
                    eng(during.highest, unit),
                    eng(rest, unit)
                ));
                let away = out[ends..]
                    .iter()
                    .rposition(|value| (value - rest).abs() > 0.05 * reach);
                part.summary.push(match away {
                    None => format!("{name} is back at rest as the burst ends"),
                    Some(last) if ends + last + 1 >= count => format!(
                        "{name} has not come back to within 5 % of that swing by the end of \
                         the run; it is at {}",
                        eng(out[count - 1], unit)
                    ),
                    Some(last) => format!(
                        "{name} is back within 5 % of that swing {} after the burst ends",
                        eng((last + 1) as f64 / rate, "s")
                    ),
                });
            }
            Signal::Clip { .. } | Signal::Sound { .. } => levels_report(&mut part, &waves),
            Signal::Generator(generated) => self.generated(&mut part, &waves, generated)?,
        }
        part.tables.insert(0, waves.table("waveforms", 0));
        Ok(part)
    }

    /// The output against the input over one cycle of a sine.
    async fn transfer(&self, circuit: &Circuit) -> Result<Part, RunError> {
        let usual = Signal::Sine {
            frequency: "1kHz".into(),
            amplitude: "1V".into(),
        };
        let signal = self.analysis.signal.as_ref().unwrap_or(&usual);
        let Signal::Sine { frequency, .. } = signal else {
            return Err(RunError::Settings(vec![
                "a transfer curve is traced with a sine: give `signal` as one".to_owned(),
            ]));
        };
        let frequency = self.quantity("signal.frequency", Some(frequency), Unit::Hertz, 0.0)?;
        // Five cycles to settle, and the sixth is the curve.
        const IN_A_CYCLE: usize = 1000;
        let rate = frequency * IN_A_CYCLE as f64;
        let time = 6.0 / frequency;
        let (stimulus, _) = self.stimulus(signal, Some(time))?;
        let waves = self.waves(circuit, &stimulus, time, rate).await?;
        let mut part = Part::new();
        part.ran(&waves.outcome);
        let last = waves.input().len() - 1 - IN_A_CYCLE;
        let input = &waves.input()[last..last + IN_A_CYCLE];
        let (name, unit, out) = waves.output();
        let out = &out[last..last + IN_A_CYCLE];
        let from = &waves.traces[0].0;
        let around =
            |n: usize, by: isize| (n as isize + by).rem_euclid(IN_A_CYCLE as isize) as usize;
        // Where the input crosses nothing, going up and going down.
        let crossing = |rising: bool| {
            (0..IN_A_CYCLE)
                .filter(|n| (input[around(*n, 1)] > input[around(*n, -1)]) == rising)
                .min_by(|a, b| input[*a].abs().total_cmp(&input[*b].abs()))
                .unwrap_or(0)
        };
        let (up, down) = (crossing(true), crossing(false));
        let rest = (out[up] + out[down]) / 2.0;
        let slope = |n: usize| {
            (out[around(n, 2)] - out[around(n, -2)]) / (input[around(n, 2)] - input[around(n, -2)])
        };
        let gain = (slope(up) + slope(down)) / 2.0;
        let (of_in, of_out) = (level(input), level(out));
        part.summary.push(format!(
            "{name} swings from {} to {} as {from} swings from {} to {} at {}",
            eng(of_out.lowest, unit),
            eng(of_out.highest, unit),
            eng(of_in.lowest, "V"),
            eng(of_in.highest, "V"),
            eng(frequency, "Hz")
        ));
        if (out[up] - out[down]).abs() > 0.05 * (of_out.highest - of_out.lowest) {
            // The output leads or lags, so there is no one curve to read
            // a slope or a bend from.
            part.summary.push(format!(
                "{name} is not in step with {from} at {}, so the curve is a loop: trace it at a \
                 frequency in the middle of the circuit's band, or with less signal",
                eng(frequency, "Hz")
            ));
            part.headline = format!(
                "{name} from {} to {}, as a loop",
                eng(of_out.lowest, unit),
                eng(of_out.highest, unit)
            );
        } else {
            let turned = if gain < 0.0 { ", turned over" } else { "" };
            part.summary.push(format!(
                "where {from} crosses nothing {name} is at {} and moves {} for a volt ({}{turned})",
                eng(rest, unit),
                eng(gain, unit),
                db(decibels(gain))
            ));
            // How far the input goes, each way, before the output is a
            // tenth off the straight line through the crossing (and a
            // hundredth of its swing, so that nothing is made of the
            // crossing itself).
            let least = 0.01 * (of_out.highest - of_out.lowest);
            let follows = |start: usize, sign: f64| {
                (0..IN_A_CYCLE / 4)
                    .map(|k| around(start, k as isize))
                    .find(|n| {
                        let straight = gain * input[*n];
                        input[*n] * sign > 0.0
                            && (out[*n] - rest - straight).abs() > 0.1 * straight.abs() + least
                    })
            };
            let said = |left: Option<usize>| match left {
                Some(n) => eng(input[n], "V"),
                None => "the whole swing".to_owned(),
            };
            let (above, below) = (follows(up, 1.0), follows(down, -1.0));
            if above.is_none() && below.is_none() {
                part.summary.push(format!(
                    "{name} follows {from} in a straight line, within a tenth, over the whole swing"
                ));
            } else {
                part.summary.push(format!(
                    "{name} follows {from} in a straight line, within a tenth, up to {from} = {} \
                     and down to {}",
                    said(above),
                    said(below)
                ));
            }
            part.headline = format!(
                "{name} from {} to {}; straight up to {} and down to {}",
                eng(of_out.lowest, unit),
                eng(of_out.highest, unit),
                said(above),
                said(below)
            );
        }
        part.tables.push(Table {
            name: "curve".to_owned(),
            rows: Vec::new(),
            columns: vec![
                Column::new(from, "V", input.to_vec()),
                Column::new(name, unit, out.to_vec()),
            ],
        });
        Ok(part)
    }
}

fn no_results() -> RunError {
    RunError::Io("ngspice's results do not hold what was asked of it".to_owned())
}

/// Runs an analysis on the circuit of the project in `directory`, with
/// the models of `library`.
pub async fn run(
    runner: &Runner,
    library: &Library,
    sounds: &crate::sounds::Library,
    directory: &Path,
    project: &ProjectPath,
    analysis: &Analysis,
) -> Result<Report, RunError> {
    let (_, circuit) = circuits::read(&directory.join(CIRCUIT_FILE))
        .map_err(|error| RunError::Io(format!("the circuit cannot be read: {error}")))?;
    run_on(
        runner, library, sounds, circuit, directory, project, analysis,
    )
    .await
}

/// Runs an analysis on a circuit. `directory` is where the files its
/// settings name are looked for.
pub async fn run_on(
    runner: &Runner,
    library: &Library,
    sounds: &crate::sounds::Library,
    circuit: Circuit,
    directory: &Path,
    project: &ProjectPath,
    analysis: &Analysis,
) -> Result<Report, RunError> {
    // Nobody can give this one up: its runs of ngspice are stopped
    // through the runner, and its own work goes to its end.
    let (_, never) = watch::channel(false);
    run_on_until(
        runner, library, sounds, circuit, directory, project, analysis, &never,
    )
    .await
}

/// [`run_on`], until `given_up` holds `true`: from then on it starts no
/// run of ngspice, and ends as a cancelled run does at the next run it
/// would have started or within milliseconds of work on a sound. The
/// runs of ngspice that are going are the runner's to stop.
#[allow(clippy::too_many_arguments)]
pub async fn run_on_until(
    runner: &Runner,
    library: &Library,
    sounds: &crate::sounds::Library,
    mut circuit: Circuit,
    directory: &Path,
    project: &ProjectPath,
    analysis: &Analysis,
    given_up: &watch::Receiver<bool>,
) -> Result<Report, RunError> {
    let problems = analysis.problems();
    if !problems.is_empty() {
        return Err(RunError::Settings(problems));
    }
    let found = circuit.problems();
    if !found.is_empty() {
        return Err(RunError::Circuit(
            found.iter().map(ToString::to_string).collect(),
        ));
    }
    let settings = |problem: String| RunError::Settings(vec![problem]);
    for (control, setting) in &analysis.controls {
        hold(&mut circuit, control, setting).map_err(settings)?;
    }
    // A sound of the library brings what full scale stands for and the
    // source to model behind it, which the analysis's own `driver`
    // goes before.
    let mut played = None;
    let mut behind = None;
    if let Some(Signal::Sound { name, .. }) = &analysis.signal {
        let record = sounds
            .find(name)
            .map_err(|error| settings(error.to_string()))?;
        let sound = sounds
            .audio(record)
            .map_err(|error| settings(error.to_string()))?;
        played = Some(Played {
            sound,
            scale: record.volts().unwrap_or(1.0),
        });
        behind.clone_from(&record.source);
    }
    // What drives the input and what the output drives, where this
    // analysis says other than the circuit does.
    if let Some(driver) = analysis.driver.as_ref().or(behind.as_ref()) {
        let name = input_port(&circuit, analysis.input.as_deref())?
            .name
            .clone();
        for port in circuit.ports.iter_mut().filter(|port| port.name == name) {
            port.source = Some(driver.clone());
        }
    }
    // Where a `load` went, where that is not the output port that was
    // named or the only one there is to mean.
    let mut loaded = None;
    if let Some(load) = &analysis.load {
        let named = analysis.output.as_deref();
        let is_output = |port: &&mut Port| port.kind == "output";
        let port_named = |name: &str| {
            circuit
                .ports
                .iter()
                .any(|p| p.kind == "output" && p.name == name)
        };
        let a_net = |name: &str| {
            circuit.probes.iter().all(|probe| probe.name != name)
                && circuit.nets.iter().any(|net| net.name == name)
        };
        let found = match named {
            Some(name) if port_named(name) => circuit
                .ports
                .iter_mut()
                .filter(is_output)
                .find(|port| port.name == name),
            // A net that is read is the net that is loaded: the load is
            // an output there for this run, under the net's own name,
            // which is how what is measured is looked for.
            Some(name) if a_net(name) => {
                loaded = Some(format!(
                    "the load is on the net `{name}`, where the output is read, and no output \
                     port's load is changed"
                ));
                circuit.ports.push(Port {
                    name: name.to_owned(),
                    kind: "output".to_owned(),
                    net: name.to_owned(),
                    source: None,
                    load: None,
                    voltage: None,
                    resistance: None,
                    level: None,
                    at: None,
                    rot: 0,
                });
                circuit.ports.last_mut()
            }
            _ => {
                let first = circuit.ports.iter_mut().find(is_output);
                if let (Some(name), Some(port)) = (named, &first) {
                    loaded = Some(format!(
                        "the load is on `{}`, the first output port: `{name}` is a probe, and \
                         a load goes on an output port or a net",
                        port.name
                    ));
                }
                first
            }
        };
        match found {
            Some(port) => port.load = Some(load.clone()),
            None => {
                return Err(settings(
                    "`load` is what an output port or a net drives, and the circuit has no \
                     output port: name a net with `output`"
                        .to_owned(),
                ));
            }
        }
    }
    let volume = match &analysis.volume {
        None => None,
        Some(volume) => {
            let port = input_port(&circuit, analysis.input.as_deref())?;
            if port
                .source
                .as_ref()
                .is_none_or(|source| source.kind != "pickup")
            {
                return Err(settings(format!(
                    "`volume` is a guitar's volume control, and the source at `{}` is not a \
                     pickup: give `driver` as one, {{\"kind\": \"pickup\", \"resistance\": \
                     \"6k\", \"inductance\": \"2.5\", \"capacitance\": \"500p\"}}",
                    port.name
                )));
            }
            let pot = amount("volume.pot", Some(&volume.pot), Unit::Ohm, 0.0).map_err(settings)?;
            Some((pot, volume.at))
        }
    };
    // A render of twenty seconds takes minutes.
    let usual = if analysis.kind == Kind::Render {
        900.0
    } else {
        60.0
    };
    let limit = amount("limit", analysis.limit.as_ref(), Unit::Second, usual).map_err(settings)?;
    let bench = Bench {
        runner,
        library,
        project,
        directory,
        analysis,
        limit: Duration::from_secs_f64(limit.clamp(0.1, 3600.0)),
        volume,
        played: played.as_ref(),
        given_up,
    };
    let mut report = Report {
        project: project.clone(),
        name: analysis.name.clone(),
        kind: analysis.kind,
        summary: Vec::new(),
        notes: Vec::new(),
        warnings: Vec::new(),
        tables: Vec::new(),
        audio: Vec::new(),
        cached: true,
        seconds: 0.0,
    };
    report.notes.extend(loaded);
    if let Some(degrees) = analysis.temperature
        && (degrees - daudio_core::analysis::ROOM).abs() > f64::EPSILON
    {
        report
            .notes
            .push(daudio_core::analysis::temperature_said(degrees));
    }
    report
        .notes
        .extend(daudio_core::netlist::passives_said(&circuit, library));
    report
        .notes
        .extend(daudio_core::netlist::tracks_said(&circuit, library));
    report
        .notes
        .extend(daudio_core::netlist::records_said(&circuit, library));
    report
        .notes
        .extend(daudio_core::netlist::transistors_said(&circuit, library));
    let mut take = |part: Part, at: Option<&str>| {
        report.cached &= part.cached;
        report.seconds += part.seconds;
        report.audio.extend(part.audio.map(|sound| Rendered {
            at: at.map(str::to_owned),
            ..sound
        }));
        for note in part.notes {
            if !report.notes.contains(&note) {
                report.notes.push(note);
            }
        }
        match at {
            None => {
                report.summary = part.summary;
                report.tables = part.tables;
                report.warnings = part.warnings;
            }
            Some(at) => {
                report
                    .warnings
                    .extend(part.warnings.into_iter().map(|mut warning| {
                        warning.message = format!("with {at}, {}", warning.message);
                        warning
                    }));
                report.summary.push(format!("{at}: {}", part.headline));
                report
                    .tables
                    .extend(part.tables.into_iter().map(|mut table| {
                        table.name = format!("{} with {at}", table.name);
                        table
                    }));
            }
        }
    };
    match &analysis.sweep {
        None => take(bench.one(&circuit).await?, None),
        Some(sweep) if SIGNAL_SWEEPS.contains(&sweep.control.as_str()) => {
            let stepped = signal_steps(analysis, sweep).map_err(settings)?;
            let benches: Vec<Bench<'_>> = stepped
                .iter()
                .map(|step| Bench {
                    analysis: &step.analysis,
                    ..bench
                })
                .collect();
            let parts =
                futures_util::future::join_all(benches.iter().map(|bench| bench.one(&circuit)))
                    .await;
            let mut distortion = Distortion::default();
            for (step, part) in stepped.iter().zip(parts) {
                let part = part?;
                distortion.add(step, &part);
                take(part, Some(&step.at));
            }
            if let Some(table) = distortion.table() {
                report.tables.push(table);
            }
        }
        Some(sweep) => {
            let mut held = Vec::new();
            for setting in sweep_settings(&circuit, sweep).map_err(settings)? {
                let mut circuit = circuit.clone();
                hold(&mut circuit, &sweep.control, &setting).map_err(settings)?;
                held.push((format!("{} at {setting}", sweep.control), circuit));
            }
            let parts =
                futures_util::future::join_all(held.iter().map(|(_, circuit)| bench.one(circuit)))
                    .await;
            for ((at, _), part) in held.iter().zip(parts) {
                take(part?, Some(at));
            }
        }
    }
    Ok(report)
}

/// The names of the controls a circuit has, for saying what can be swept.
pub fn controls(circuit: &Circuit) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for component in &circuit.components {
        let control = kind_named(&component.kind).and_then(|kind| kind.control);
        let what = match control {
            Some(ControlKind::Rotation) => "turned from 0 to 1".to_owned(),
            Some(ControlKind::Positions(positions)) => format!("at {}", positions.join(" or ")),
            None => continue,
        };
        found.insert(device(&component.reference).to_owned(), what);
    }
    found
}
