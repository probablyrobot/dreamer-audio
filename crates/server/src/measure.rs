//! Measuring a circuit for the agent, and keeping what was measured.
//!
//! A measurement is read out of an analysis's report: nothing here runs
//! ngspice or works a number out of a signal. `measure` turns a set of
//! conditions (`daudio_core::measure`) into the analyses that give the
//! quantities asked for, runs them through `sim::analyses`, and reads
//! the numbers from their tables. `record` keeps a set in `bench.sqlite`
//! with the circuit's hash and the commit of the projects repository;
//! the same circuit measured again under the same conditions writes
//! nothing.

use std::fs;
use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::analysis::Analysis;
use daudio_core::circuit::{Circuit, Unit, parse_quantity};
use daudio_core::measure::{
    Conditions, FILE, Group, Measured, Measurement, QUANTITIES, Quantity, Targets, Verdict, check,
    quantity,
};
use daudio_core::models::Library;
use daudio_core::netlist::{Options, netlist};
use daudio_dsp::{decibels, response, tone};
use serde_json::{Value, json};

use crate::db::Database;
use crate::git::Git;
use crate::projects::{CIRCUIT_FILE, Repository};
use crate::sim::Runner;
use crate::sim::analyses::run_on;
use crate::sim::report::{Report, RunError};

/// The band a response is looked at over, and its points in a decade.
const BAND: (f64, f64, u32) = (1.0, 1e6, 30);
/// The levels a search for clipping starts from: a millivolt to ten
/// volts, four in a decade. What does not clip by then is looked at on
/// to `HIGHEST_LEVEL`.
const COARSE: usize = 17;
/// How many levels are tried between the two the clipping lies between.
const FINE: usize = 7;
/// The highest level a search for a power goes to, in volts.
const HIGHEST_LEVEL: f64 = 100.0;
/// What a part must dissipate to be listed.
const LISTED_FROM: f64 = 1e-3;

/// The quantities a name asks for: itself, or every one where nothing
/// was asked. A name that is not a quantity is said.
pub fn wanted(names: &[String]) -> Result<Vec<&'static Quantity>, String> {
    if names.is_empty() {
        return Ok(QUANTITIES.iter().collect());
    }
    let mut found: Vec<&'static Quantity> = Vec::new();
    for name in names {
        let Some(quantity) = quantity(name) else {
            return Err(format!(
                "`{name}` is not something that is measured: {}",
                QUANTITIES
                    .iter()
                    .map(|quantity| quantity.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        };
        if !found.contains(&quantity) {
            found.push(quantity);
        }
    }
    Ok(found)
}

/// What a measuring gave: the numbers, and what could not be had.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    pub values: Vec<Measured>,
    pub missing: Vec<String>,
}

struct Bench<'a> {
    runner: &'a Runner,
    models: &'a Library,
    circuit: &'a Circuit,
    directory: &'a Path,
    project: &'a ProjectPath,
    conditions: &'a Conditions,
}

impl Bench<'_> {
    /// An analysis of a kind with what the conditions say of the ports
    /// and the controls, and what else it needs.
    async fn run(&self, kind: &str, more: Value) -> Result<Report, RunError> {
        let mut settings = json!({
            "name": format!("measure-{kind}"),
            "kind": kind,
            "controls": self.conditions.controls,
        });
        let conditions = self.conditions;
        for (name, value) in [
            ("input", json!(conditions.input)),
            ("output", json!(conditions.output)),
            ("driver", json!(conditions.driver)),
            ("load", json!(conditions.load)),
        ] {
            if !value.is_null() {
                settings[name] = value;
            }
        }
        if let (Some(settings), Some(more)) = (settings.as_object_mut(), more.as_object()) {
            settings.extend(more.clone());
        }
        let analysis: Analysis = serde_json::from_value(settings)
            .map_err(|error| RunError::Settings(vec![error.to_string()]))?;
        run_on(
            self.runner,
            self.models,
            // A measurement plays no sound.
            &crate::sounds::Library::starter_only(),
            self.circuit.clone(),
            self.directory,
            self.project,
            &analysis,
        )
        .await
    }

    /// The resistance the output works into, if it is said.
    fn load(&self) -> Option<f64> {
        let conditions = self.conditions;
        let outputs = || {
            self.circuit
                .ports
                .iter()
                .filter(|port| port.kind == "output")
        };
        let port = match &conditions.output {
            Some(name) => outputs().find(|port| &port.name == name),
            None => outputs().next(),
        };
        conditions
            .load
            .as_ref()
            .or_else(|| port.and_then(|port| port.load.as_ref()))
            .and_then(|load| load.resistance.as_deref())
            .and_then(|text| parse_quantity(text, Unit::Ohm))
            .filter(|ohms| *ohms > 0.0)
    }

    /// The net the output is, where it is a port.
    fn output_net(&self) -> Option<&str> {
        let outputs = || {
            self.circuit
                .ports
                .iter()
                .filter(|port| port.kind == "output")
        };
        match &self.conditions.output {
            Some(name) => outputs().find(|port| &port.name == name),
            None => outputs().next(),
        }
        .map(|port| port.net.as_str())
    }

    /// A sine at a level: its harmonics at the output, and their unit.
    async fn sine(&self, level: f64) -> Result<Option<(tone::Harmonics, String)>, RunError> {
        let frequency = self.conditions.frequency();
        let report = self
            .run(
                "tran",
                json!({
                    "signal": { "kind": "sine", "frequency": frequency, "amplitude": level },
                    "time": (20.0 / frequency).max(0.02),
                }),
            )
            .await?;
        Ok(report
            .table("harmonics")
            .and_then(|table| table.columns.first())
            .map(|column| {
                (
                    tone::Harmonics {
                        fundamental: column.values.first().copied().unwrap_or(0.0),
                        harmonics: column.values.iter().skip(1).copied().collect(),
                    },
                    column.unit.clone(),
                )
            }))
    }

    /// The distortion at each of some levels: the level, the output's
    /// fundamental and the distortion in percent.
    async fn distortion(&self, levels: &[f64]) -> Result<Vec<(f64, f64, f64)>, RunError> {
        let frequency = self.conditions.frequency();
        let report = self
            .run(
                "tran",
                json!({
                    "signal": { "kind": "sine", "frequency": frequency, "amplitude": levels[0] },
                    "time": (20.0 / frequency).max(0.02),
                    "sweep": {
                        "control": "amplitude",
                        "values": levels.iter().map(|level| format!("{level}")).collect::<Vec<_>>(),
                    },
                }),
            )
            .await?;
        let Some(table) = report.table("distortion") else {
            return Ok(Vec::new());
        };
        let column = |name: &str| table.column(name).unwrap_or(&[]);
        let (input, output, thd) = (column("input"), column("output"), column("thd"));
        Ok((0..input.len().min(output.len()).min(thd.len()))
            .map(|n| (input[n], output[n], thd[n]))
            .filter(|(.., thd)| thd.is_finite())
            .collect())
    }
}

/// Where between two points a rising value reaches a mark, the points
/// being a ratio apart: both the place and another value read there.
fn crossing(below: (f64, f64, f64), above: (f64, f64, f64), mark: f64) -> (f64, f64) {
    let (a0, out0, t0) = below;
    let (a1, out1, t1) = above;
    let part = if t0 > 0.0 && t1 > t0 {
        ((mark / t0).ln() / (t1 / t0).ln()).clamp(0.0, 1.0)
    } else {
        1.0
    };
    (a0 * (a1 / a0).powf(part), out0 + (out1 - out0) * part)
}

/// Measures a circuit: the quantities asked for, or every one, under
/// some conditions. A quantity that cannot be had is said in `missing`
/// with the reason; a circuit that cannot be simulated at all is an
/// error.
pub async fn measure(
    runner: &Runner,
    models: &Library,
    circuit: &Circuit,
    directory: &Path,
    project: &ProjectPath,
    conditions: &Conditions,
    names: &[String],
) -> Result<Found, RunError> {
    let asked = wanted(names).map_err(|problem| RunError::Settings(vec![problem]))?;
    let problems = conditions.problems();
    if !problems.is_empty() {
        return Err(RunError::Settings(problems));
    }
    let found = circuit.problems();
    if !found.is_empty() {
        return Err(RunError::Circuit(
            found.iter().map(ToString::to_string).collect(),
        ));
    }
    let bench = Bench {
        runner,
        models,
        circuit,
        directory,
        project,
        conditions,
    };
    let needs = |group: Group| asked.iter().any(|quantity| quantity.group == group);
    let asks = |name: &str| asked.iter().any(|quantity| quantity.name == name);
    let mut all = Found::default();
    // A group that fails takes its quantities with it and no other's;
    // a run that was stopped stops the measuring.
    let failed = |all: &mut Found, group: Group, error: RunError| -> Result<(), RunError> {
        if matches!(error.code(), "cancelled" | "no_ngspice") {
            return Err(error);
        }
        let names: Vec<&str> = asked
            .iter()
            .filter(|quantity| quantity.group == group)
            .map(|quantity| quantity.name)
            .collect();
        let said = error.to_string().replace('\n', "; ");
        all.missing.push(format!("{}: {said}", names.join(", ")));
        Ok(())
    };
    let frequency = conditions.frequency();
    let load = bench.load();
    let no_load = "the output has no load with a resistance: give the output port one, or `load`";

    if needs(Group::Response) {
        let (start, stop, points) = BAND;
        match bench
            .run(
                "ac",
                json!({ "start": start, "stop": stop, "points": points }),
            )
            .await
        {
            Err(error) => failed(&mut all, Group::Response, error)?,
            Ok(report) => {
                let table = report.table("response");
                let column = |name: &str| table.and_then(|table| table.column(name));
                let hertz = column("frequency").unwrap_or(&[]);
                let at = |name: &str| {
                    column(name)
                        .and_then(|values| response::at(hertz, values, frequency))
                        .filter(|value| value.is_finite())
                };
                let mut put = |name: &str, unit: &str, value: Option<f64>, why: &str| {
                    if !asks(name) {
                        return;
                    }
                    match value {
                        Some(value) => all.values.push(Measured::new(name, value, unit)),
                        None => all.missing.push(format!("{name}: {why}")),
                    }
                };
                put("gain", "dB", at("gain"), "the response gave no gain there");
                let band = column("gain").and_then(|gain| response::band(hertz, gain, 3.0));
                let (low, high) = band.map_or((None, None), |band| (band.low, band.high));
                let down_to = format!(
                    "the response is within 3 dB of its largest down to {start} Hz: there is \
                     no corner to give"
                );
                let up_to = format!(
                    "the response is within 3 dB of its largest up to {} MHz: there is no \
                     corner to give",
                    stop / 1e6
                );
                put("low_corner", "Hz", low, &down_to);
                put("high_corner", "Hz", high, &up_to);
                put(
                    "bandwidth",
                    "Hz",
                    low.zip(high).map(|(low, high)| high - low),
                    if low.is_none() { &down_to } else { &up_to },
                );
                put(
                    "input_impedance",
                    "ohm",
                    at("input impedance"),
                    "the response gave no input impedance",
                );
                put(
                    "output_impedance",
                    "ohm",
                    at("output impedance"),
                    "the output impedance is measured at an output port, and this output is \
                     not one",
                );
            }
        }
    }

    // The sine: at the level, or at the level that gives the power.
    // Where the conditions give none, the largest the input's source
    // gives if the circuit says it, and else the usual, which is ours.
    let stated = circuit.stated_level(conditions.input.as_deref());
    let mut level = conditions.level_at(stated.map(|(volts, _)| volts));
    let mut out_rms = None;
    let sine_wanted = needs(Group::Sine)
        || asks("signal_to_noise")
        || (asks("headroom") && conditions.power().is_some());
    // What goes in where the conditions leave it to the circuit is said
    // with whatever is measured, asked for or not: it is what a kept
    // measurement is known to have been made at.
    let unsaid = conditions.level.is_none() && conditions.power().is_none();
    let level_unsaid = unsaid.then(|| {
        Measured::new("input_level", level, "V").noted(&match stated {
            Some((_, port)) => format!(
                "the largest the source of the input `{port}` gives, as the circuit states (its \
                 `level`)"
            ),
            None => "ours, about what a guitar's pickup gives: neither the circuit's input nor \
                     the conditions state a level"
                .to_owned(),
        })
    });

    if sine_wanted {
        let sine: Result<Option<(tone::Harmonics, String)>, RunError> = async {
            match (conditions.power(), load) {
                (None, _) => bench.sine(level).await,
                (Some(_), None) => Err(RunError::Settings(vec![format!(
                    "`power` is into the load, and {no_load}"
                )])),
                (Some(watts), Some(ohms)) => {
                    // The level that gives it: twice from what the last
                    // try gave, a circuit being nearly a straight line
                    // under where it clips.
                    let wanted = (watts * ohms).sqrt() * std::f64::consts::SQRT_2;
                    let mut found = bench.sine(level).await?;
                    for _ in 0..3 {
                        let Some((harmonics, _)) = &found else { break };
                        if harmonics.fundamental <= 0.0
                            || (harmonics.fundamental / wanted - 1.0).abs() < 0.005
                        {
                            break;
                        }
                        // Past a hundred volts at the source nothing is
                        // being measured that a source would give.
                        let next = level * wanted / harmonics.fundamental;
                        if next > HIGHEST_LEVEL {
                            break;
                        }
                        level = next;
                        found = bench.sine(level).await?;
                    }
                    // A circuit that does not give that power is not
                    // measured at it: what it gave instead is not what
                    // was asked.
                    if let Some((harmonics, _)) = &found
                        && (harmonics.fundamental / wanted - 1.0).abs() > 0.02
                    {
                        let gave = harmonics.fundamental * harmonics.fundamental / 2.0 / ohms;
                        return Err(RunError::Settings(vec![format!(
                            "the circuit does not give {} into its load of {}: with {} at \
                             the source it gives {}",
                            daudio_core::results::eng(watts, "W"),
                            daudio_core::results::eng(ohms, "Ω"),
                            daudio_core::results::eng(level, "V"),
                            daudio_core::results::eng(gave, "W"),
                        )]));
                    }
                    Ok(found)
                }
            }
        }
        .await;
        match sine {
            Err(error) => failed(&mut all, Group::Sine, error)?,
            Ok(None) => all.missing.push(
                "thd, harmonic, output_level, output_power: the run was too short to measure \
                 the sine"
                    .to_owned(),
            ),
            Ok(Some((harmonics, unit))) => {
                let rms = harmonics.fundamental / std::f64::consts::SQRT_2;
                out_rms = Some(rms);
                if asks("thd") {
                    all.values
                        .push(Measured::new("thd", harmonics.thd() * 100.0, "%"));
                }
                if asks("harmonic") {
                    for order in 2..=5 {
                        if let Some(amplitude) = harmonics.order(order)
                            && harmonics.fundamental > 0.0
                        {
                            all.values.push(Measured::new(
                                &format!("harmonic.{order}"),
                                decibels(amplitude / harmonics.fundamental),
                                "dB",
                            ));
                        }
                    }
                }
                if asks("output_level") {
                    all.values.push(Measured::new("output_level", rms, &unit));
                }
                if asks("output_power") {
                    match load.filter(|_| unit == "V") {
                        Some(ohms) => {
                            all.values
                                .push(Measured::new("output_power", rms * rms / ohms, "W"))
                        }
                        None => all.missing.push(format!("output_power: {no_load}")),
                    }
                }
                if asks("input_level") && !unsaid {
                    let mut input = Measured::new("input_level", level, "V");
                    if conditions.power().is_some() {
                        input = input.noted("the level that gives that power");
                    }
                    all.values.push(input);
                }
            }
        }
    }

    if needs(Group::Clipping) {
        let mark = conditions.clips_at();
        let coarse: Vec<f64> = (0..COARSE)
            .map(|k| 1e-3 * 10f64.powf(k as f64 / 4.0))
            .collect();
        // How far up a level was looked at, and why no further.
        let mut reached = (coarse[COARSE - 1], String::new());
        let clipping: Result<Option<(f64, f64, String)>, RunError> = async {
            let mut rough = bench.distortion(&coarse).await?;
            // And on to the highest a level is looked for at: a stage
            // on thirty volts and more clips above ten, and one that
            // is over the mark at ten may be under it again at thirty.
            // A run that fails up there leaves what was found below.
            let further: Vec<f64> = (COARSE..)
                .map(|k| 1e-3 * 10f64.powf(k as f64 / 4.0))
                .take_while(|level| *level <= HIGHEST_LEVEL * (1.0 + 1e-9))
                .collect();
            match bench.distortion(&further).await {
                Ok(more) => {
                    reached.0 = more.last().map_or(reached.0, |(level, ..)| *level);
                    rough.extend(more);
                }
                Err(error) => {
                    reached.1 = format!("; above that the run failed: {error}");
                }
            }
            // Clipping is where the distortion goes over the mark and
            // stays over: after the last level that is under it. What is
            // over the mark lower down and comes back under (a stage
            // that distorts a small signal where its halves cross) is
            // not clipping, and is said.
            let Some(under) = rough.iter().rposition(|(.., thd)| *thd < mark) else {
                let Some((level, out, _)) = rough.first().copied() else {
                    return Ok(None);
                };
                return Ok(Some((
                    level,
                    out,
                    format!(
                        "the distortion is over {mark} % at {} mV already and at every level \
                         above: it clips at or under this",
                        level * 1e3
                    ),
                )));
            };
            if under + 1 == rough.len() {
                return Ok(None);
            }
            let lower = rough[..under]
                .iter()
                .filter(|(.., thd)| *thd >= mark)
                .map(|(level, ..)| *level)
                .fold(None, |most: Option<f64>, level| {
                    Some(most.map_or(level, |most| most.max(level)))
                });
            let note = lower.map_or(String::new(), |level| {
                format!(
                    "the distortion is also over {mark} % at {} and under, and comes back \
                     under it above: that is not clipping, and this is where it goes over for \
                     good",
                    crate::sim::report::eng(level, "V")
                )
            });
            // Between the last level under the mark and the next.
            let (below, above) = (rough[under], rough[under + 1]);
            let step = (above.0 / below.0).powf(1.0 / (FINE + 1) as f64);
            let between: Vec<f64> = (1..=FINE).map(|k| below.0 * step.powi(k as i32)).collect();
            let mut fine = vec![below];
            fine.extend(bench.distortion(&between).await?);
            fine.push(above);
            let at = fine
                .iter()
                .rposition(|(.., thd)| *thd < mark)
                .map_or(1, |under| under + 1)
                .min(fine.len() - 1);
            let (level, out) = crossing(fine[at - 1], fine[at], mark);
            Ok(Some((level, out, note)))
        }
        .await;
        match clipping {
            Err(error) => failed(&mut all, Group::Clipping, error)?,
            Ok(None) => all.missing.push(format!(
                "clipping, headroom, max_output, max_power: the distortion stays under {mark} % \
                 up to {} V at the source: it does not clip there. A level is looked for up \
                 to {HIGHEST_LEVEL} V, which is a limit of ours{}",
                reached.0, reached.1
            )),
            Ok(Some((at, out, note))) => {
                let rms = out / std::f64::consts::SQRT_2;
                if asks("clipping") {
                    all.values
                        .push(Measured::new("clipping", at, "V").noted(note.clone()));
                }
                if asks("headroom") {
                    all.values
                        .push(Measured::new("headroom", decibels(at / level), "dB"));
                }
                if asks("max_output") {
                    all.values.push(Measured::new("max_output", rms, "V"));
                }
                if asks("max_power") {
                    match load {
                        Some(ohms) => {
                            all.values
                                .push(Measured::new("max_power", rms * rms / ohms, "W"));
                        }
                        None => all.missing.push(format!("max_power: {no_load}")),
                    }
                }
            }
        }
    }

    if needs(Group::Noise) {
        match bench
            .run("noise", json!({ "start": 20, "stop": 20e3 }))
            .await
        {
            Err(error) => failed(&mut all, Group::Noise, error)?,
            Ok(report) => {
                let total = |row: &str| {
                    report
                        .table("totals")
                        .and_then(|table| table.value(row, "voltage"))
                        .filter(|volts| volts.is_finite())
                };
                let out = total("output");
                for (name, value) in [("noise", out), ("input_noise", total("input"))] {
                    if !asks(name) {
                        continue;
                    }
                    match value {
                        Some(volts) => all.values.push(Measured::new(name, volts, "V")),
                        None => all.missing.push(format!("{name}: the run gave no total")),
                    }
                }
                if asks("signal_to_noise") {
                    match (out_rms, out.filter(|volts| *volts > 0.0)) {
                        (Some(signal), Some(noise)) => all.values.push(Measured::new(
                            "signal_to_noise",
                            decibels(signal / noise),
                            "dB",
                        )),
                        _ => all.missing.push(
                            "signal_to_noise: it needs the output's level and its noise, and one \
                             of them was not had"
                                .to_owned(),
                        ),
                    }
                }
            }
        }
    }

    if needs(Group::Rest) {
        match bench.run("op", json!({})).await {
            Err(error) => failed(&mut all, Group::Rest, error)?,
            Ok(report) => {
                let supplies = report.table("supplies");
                let column =
                    |name: &str| supplies.and_then(|table| table.column(name)).unwrap_or(&[]);
                if asks("supply_current") {
                    all.values.push(Measured::new(
                        "supply_current",
                        column("current").iter().map(|amps| amps.abs()).sum(),
                        "A",
                    ));
                }
                if asks("supply_power") {
                    all.values.push(Measured::new(
                        "supply_power",
                        column("power").iter().sum(),
                        "W",
                    ));
                }
                if asks("supply")
                    && let Some(table) = supplies
                {
                    for (name, amps) in table.rows.iter().zip(column("current")) {
                        all.values
                            .push(Measured::new(&format!("supply.{name}"), *amps, "A"));
                    }
                }
                if asks("output_rest") {
                    let rest = bench.output_net().and_then(|net| {
                        report
                            .table("nets")
                            .and_then(|table| table.value(net, "voltage"))
                    });
                    match rest {
                        Some(volts) => all.values.push(Measured::new("output_rest", volts, "V")),
                        None => all.missing.push(
                            "output_rest: the output is not a port on a net of its own".to_owned(),
                        ),
                    }
                }
                if asks("dissipation")
                    && let Some(table) = report.table("components")
                {
                    let powers = table.column("power").unwrap_or(&[]);
                    for (reference, watts) in table.rows.iter().zip(powers) {
                        if watts.is_finite() && watts.abs() >= LISTED_FROM {
                            all.values.push(Measured::new(
                                &format!("dissipation.{reference}"),
                                *watts,
                                "W",
                            ));
                        }
                    }
                }
            }
        }
    }

    // In the order the quantities are listed, whatever order they were
    // measured in.
    let place = |name: &str| {
        let kind = name.split('.').next().unwrap_or(name);
        QUANTITIES
            .iter()
            .position(|quantity| quantity.name == kind)
            .unwrap_or(QUANTITIES.len())
    };
    all.values.sort_by_key(|value| place(&value.quantity));
    // Only what was asked for by name, where one of several was.
    if !names.is_empty() {
        all.values.retain(|value| {
            names.iter().any(|name| {
                *name == value.quantity
                    || (!name.contains('.') && value.quantity.split('.').next() == Some(name))
            })
        });
    }
    // With what was measured, where it stands among the quantities, as
    // a kept measurement has it; and not alone, where nothing was.
    if let Some(input) = level_unsaid.filter(|_| !all.values.is_empty()) {
        let place = |name: &str| {
            QUANTITIES
                .iter()
                .position(|quantity| Some(quantity.name) == name.split('.').next())
                .unwrap_or(QUANTITIES.len())
        };
        let own = place("input_level");
        let at = all
            .values
            .iter()
            .position(|value| place(&value.quantity) > own)
            .unwrap_or(all.values.len());
        all.values.insert(at, input);
    }
    Ok(all)
}

/// Where a project's circuit stands in the projects repository: the
/// commit it is at, and whether its file is other than that commit's.
pub fn revision(git: &Git, repository: &Repository, project: &ProjectPath) -> (String, bool) {
    let root = repository.root();
    let Ok(head) = git.run(root, &["rev-parse", "--verify", "--quiet", "HEAD"]) else {
        return (String::new(), false);
    };
    let head = head.trim().to_owned();
    if head.len() < 7 || !head.chars().all(|c| c.is_ascii_hexdigit()) {
        return (String::new(), false);
    }
    let file = format!("projects/{project}/{CIRCUIT_FILE}");
    let changed = git
        .run(root, &["status", "--porcelain", "--", file.as_str()])
        .is_ok_and(|said| !said.trim().is_empty());
    (head, changed)
}

/// Why a text is not a commit to ask git for, if it is not: a hash or a
/// name, and nothing git would take for an option or a range.
pub fn revision_problem(text: &str) -> Option<String> {
    let fine = !text.is_empty()
        && text.len() <= 100
        && !text.starts_with('-')
        && !text.contains("..")
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '~' | '^'));
    (!fine).then(|| {
        format!("`{text}` is not a commit: give its hash, a branch, or the like of `HEAD~1`")
    })
}

/// The circuit of a project as a commit has it, with the commit's whole
/// hash.
pub fn circuit_at(
    git: &Git,
    repository: &Repository,
    project: &ProjectPath,
    commit: &str,
) -> Result<(String, Circuit), String> {
    if let Some(problem) = revision_problem(commit) {
        return Err(problem);
    }
    let root = repository.root();
    let hash = git
        .run(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{commit}^{{commit}}"),
            ],
        )
        .map_err(|_| format!("there is no commit `{commit}` in the projects repository"))?
        .trim()
        .to_owned();
    let text = git
        .run(
            root,
            &["show", &format!("{hash}:projects/{project}/{CIRCUIT_FILE}")],
        )
        .map_err(|_| {
            format!(
                "the commit {} has no circuit for {project}",
                daudio_core::measure::short(&hash)
            )
        })?;
    let circuit = Circuit::from_json(&text).map_err(|error| {
        format!(
            "the circuit of {project} at {} cannot be read: {error}",
            daudio_core::measure::short(&hash)
        )
    })?;
    Ok((hash, circuit))
}

/// The name a circuit's runs and measurements are kept under: the hash
/// of its netlist.
pub fn circuit_hash(circuit: &Circuit, models: &Library) -> Result<String, RunError> {
    netlist(circuit, models, Options::default())
        .map(|made| made.hash())
        .map_err(|problems| RunError::Circuit(problems.iter().map(ToString::to_string).collect()))
}

/// Keeps a measurement: its place in the project's history is given
/// back. The same circuit under the same conditions is the same entry,
/// and what is already there as it is is not written again.
pub fn record(database: &mut Database, measurement: &Measurement) -> Result<u32, String> {
    database
        .put_measurement(measurement)
        .map_err(|error| format!("the measurement was not kept: {error}"))
}

/// What was kept for a project, the oldest first.
pub fn history(database: &Database, project: &ProjectPath) -> Result<Vec<Measurement>, String> {
    database
        .measurements(project)
        .map_err(|error| format!("the measurements cannot be read: {error}"))
}

/// The history of a project of a projects repository, read without the
/// backend.
pub fn history_of(
    repository: &Repository,
    project: &ProjectPath,
) -> Result<Vec<Measurement>, String> {
    let file = repository.database();
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let database = Database::open_read_only(&file)
        .map_err(|error| format!("the measurements cannot be read: {error}"))?;
    history(&database, project)
}

/// The targets of the project in `directory`: none where there is no
/// file.
pub fn targets(directory: &Path) -> Result<Targets, String> {
    let file = directory.join(FILE);
    match fs::read_to_string(&file) {
        Ok(text) => Targets::from_json(&text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Targets::empty()),
        Err(error) => Err(format!("{}: {error}", file.display())),
    }
}

/// Writes a project's targets: the only thing that writes a
/// `targets.json`. Nothing is written when the file already says so.
pub fn write_targets(directory: &Path, targets: &Targets) -> Result<(), String> {
    let problems = targets.problems();
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let file = directory.join(FILE);
    let text = targets.to_json();
    if fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return Ok(());
    }
    let beside = directory.join(format!(".{FILE}.part"));
    let io = |error: std::io::Error| format!("{}: {error}", file.display());
    fs::write(&beside, text).map_err(io)?;
    fs::rename(&beside, &file).map_err(io)
}

/// Holds each target against the measurement made under its conditions.
pub fn verdicts(targets: &Targets, measured: &[Measurement]) -> Vec<Verdict> {
    targets
        .targets
        .iter()
        .map(|target| {
            let under = measured
                .iter()
                .find(|measurement| measurement.conditions.key() == target.conditions.key());
            check(target, under)
        })
        .collect()
}
