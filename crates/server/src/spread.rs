//! A spread: the circuit played, and where asked run in ngspice, with
//! its parts' values drawn within their tolerances, and how far its
//! gain, its response and its clipping move (`daudio_core::spread`).
//! Nothing is stored: a draw is a circuit in memory.

use daudio_core::circuit::Circuit;
use daudio_core::parts::Part;
use daudio_core::results::eng;
use daudio_core::spread::{MOST, Plan, RULE, USUAL, drawn, matched_problems, plan, with_cards};
use serde::{Deserialize, Serialize};

use crate::live::{Both, TONE, compile_at, compile_stepping, harmonics, response};

/// What a spread is asked.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Asked {
    /// How many draws: [`USUAL`] unless said, [`MOST`] at most.
    pub draws: Option<usize>,
    /// The same seed gives the same draws. 1 unless said.
    pub seed: Option<u64>,
    /// Components that are matched: each group gets one share of its
    /// tolerance.
    pub matched: Vec<Vec<String>>,
    /// The peak of the 1 kHz sine clipping is measured with, in volts:
    /// 0.1 unless said.
    pub level: Option<f64>,
    /// Run every draw in ngspice too.
    pub ngspice: bool,
    /// Draw the values alone, and leave every transistor and JFET the
    /// model it names.
    pub values_only: bool,
    pub rate: Option<f64>,
    pub over: Option<usize>,
}

/// What one circuit does.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Figures {
    /// Its gain at 1 kHz for a small signal, in decibels.
    pub gain: f64,
    /// The most its response from 20 Hz to 20 kHz differs from the
    /// circuit's as written once both are set to the same gain at
    /// 1 kHz, in decibels.
    pub shape: f64,
    /// The peak of the fundamental that comes out for the sine, in volts.
    pub out: f64,
    /// The distortion of the sine, as a share of one.
    pub thd: f64,
}

/// What a spread found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spread {
    pub plan: Plan,
    pub rule: String,
    pub seed: u64,
    pub level: f64,
    pub rate: f64,
    pub over: usize,
    /// The circuit as written, in the live model.
    pub written: Figures,
    /// Each draw in the live model.
    pub live: Vec<Figures>,
    /// The circuit as written and each draw in ngspice, where asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ngspice: Option<(Figures, Vec<Figures>)>,
    pub said: String,
}

/// Thirds of an octave about 1 kHz, from 20 Hz to 20 kHz.
fn frequencies() -> Vec<f64> {
    (-17..=13)
        .map(|n| 1000.0 * 2.0_f64.powf(f64::from(n) / 3.0))
        .collect()
}

fn decibels(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

/// The response in decibels at each frequency, and the sine's
/// fundamental and distortion, of a circuit in the live model.
fn played(
    circuit: &Circuit,
    playing: &daudio_core::models::Library,
    rate: f64,
    over: Option<usize>,
    level: f64,
) -> Result<(Vec<f64>, f64, f64, usize), Vec<String>> {
    let out = compile_stepping(circuit, playing, rate, over)?;
    let port = circuit
        .ports
        .iter()
        .find(|port| port.name == out.input)
        .ok_or_else(|| vec!["the circuit has no input".to_owned()])?;
    let into = compile_at(
        circuit,
        playing,
        rate,
        out.model.over,
        Some(&out.input),
        &port.net,
    )?;
    let at = frequencies();
    let ours = response(&out.model, &[], &at);
    let against = response(&into.model, &[], &at);
    let gains: Vec<f64> = ours
        .iter()
        .zip(&against)
        .map(|(ours, against)| decibels(ours / against))
        .collect();
    let mut runtime = daudio_live::Runtime::new(out.model.clone());
    let delay = runtime.delay();
    let seconds = 0.06;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let input: Vec<f64> = (0..(seconds * rate) as usize + delay)
        .map(|n| level * (std::f64::consts::TAU * TONE * n as f64 / rate).sin())
        .collect();
    let mut sound = vec![0.0; input.len()];
    runtime.process(&input, &mut sound);
    let sound = &sound[delay..];
    let window = daudio_dsp::tone::whole_cycles(rate, TONE, sound.len() / 3);
    if window == 0 {
        return Err(vec!["the rate is too low to measure a sine at".to_owned()]);
    }
    let of =
        daudio_dsp::tone::harmonics(&sound[sound.len() - window..], rate, TONE, harmonics(TONE));
    Ok((gains, of.fundamental, of.thd(), out.model.over))
}

/// The same of a circuit in ngspice: its response at the frequencies
/// the run has, with them.
#[allow(clippy::too_many_arguments)]
async fn run(
    runner: &crate::sim::Runner,
    library: &daudio_core::models::Library,
    sounds: &crate::sounds::Library,
    circuit: &Circuit,
    directory: &std::path::Path,
    project: &daudio_core::ProjectPath,
    output: &str,
    rate: f64,
    level: f64,
) -> Result<(Vec<f64>, Vec<f64>, f64, f64), Vec<String>> {
    let wrong = |error: crate::sim::RunError| vec![error.to_string()];
    let analysis: daudio_core::analysis::Analysis = serde_json::from_value(serde_json::json!({
        "name": "spread", "kind": "ac", "start": "20Hz", "stop": "20kHz", "points": 20,
    }))
    .map_err(|error| vec![error.to_string()])?;
    let report = crate::sim::analyses::run_on(
        runner,
        library,
        sounds,
        circuit.clone(),
        directory,
        project,
        &analysis,
    )
    .await
    .map_err(wrong)?;
    let table = report
        .table("response")
        .ok_or_else(|| vec!["the run gave no response".to_owned()])?;
    let (Some(frequency), Some(gain)) = (table.column("frequency"), table.column("gain")) else {
        return Err(vec!["the run gave no gain".to_owned()]);
    };
    let (frequency, gain) = (frequency.to_vec(), gain.to_vec());
    let seconds = 0.06;
    let analysis: daudio_core::analysis::Analysis = serde_json::from_value(serde_json::json!({
        "name": "spread-sine", "kind": "tran", "output": output,
        "signal": { "kind": "sine", "frequency": format!("{TONE}Hz"), "amplitude": format!("{level}V") },
        "time": format!("{seconds}s"), "rate": format!("{}Hz", rate * 8.0),
    }))
    .map_err(|error| vec![error.to_string()])?;
    let report = crate::sim::analyses::run_on(
        runner,
        library,
        sounds,
        circuit.clone(),
        directory,
        project,
        &analysis,
    )
    .await
    .map_err(wrong)?;
    let sound = report
        .table("waveforms")
        .and_then(|table| table.columns.get(2))
        .map(|column| daudio_dsp::resample::to_rate(&column.values, rate * 8.0, rate))
        .ok_or_else(|| vec!["the run gave no waveform".to_owned()])?;
    let window = daudio_dsp::tone::whole_cycles(rate, TONE, sound.len() / 3);
    if window == 0 {
        return Err(vec!["the run is too short to measure".to_owned()]);
    }
    let of =
        daudio_dsp::tone::harmonics(&sound[sound.len() - window..], rate, TONE, harmonics(TONE));
    Ok((frequency, gain, of.fundamental, of.thd()))
}

/// The gain at the frequency nearest 1 kHz, and the most a response
/// differs from another once both have that gain taken off.
fn figures(at: &[f64], gains: &[f64], written: Option<&[f64]>, out: f64, thd: f64) -> Figures {
    let middle = at
        .iter()
        .enumerate()
        .min_by(|a, b| {
            (a.1 / 1000.0)
                .ln()
                .abs()
                .total_cmp(&(b.1 / 1000.0).ln().abs())
        })
        .map_or(0, |(n, _)| n);
    let gain = gains.get(middle).copied().unwrap_or(f64::NAN);
    let shape = written.map_or(0.0, |written| {
        let was = written.get(middle).copied().unwrap_or(f64::NAN);
        gains
            .iter()
            .zip(written)
            .map(|(is, written)| ((is - gain) - (written - was)).abs())
            .fold(0.0_f64, f64::max)
    });
    Figures {
        gain,
        shape,
        out,
        thd,
    }
}

fn range(all: &[Figures], of: impl Fn(&Figures) -> f64) -> (f64, f64) {
    all.iter().fold((f64::MAX, f64::MIN), |(least, most), one| {
        (least.min(of(one)), most.max(of(one)))
    })
}

/// A circuit as written and its draws, in a sentence or two.
fn told(written: &Figures, draws: &[Figures]) -> String {
    let (gain, out, thd) = (
        range(draws, |one| one.gain),
        range(draws, |one| one.out),
        range(draws, |one| one.thd),
    );
    let shape = draws.iter().map(|one| one.shape).fold(0.0_f64, f64::max);
    format!(
        "gain at 1 kHz {:.2} dB as written, from {:.2} to {:.2} dB over the draws; the shape of \
         the response from 20 Hz to 20 kHz moves by up to {:.2} dB; the sine comes out at {}, \
         from {} to {}, with {:.2} % distortion, from {:.2} to {:.2} %",
        written.gain,
        gain.0,
        gain.1,
        shape,
        eng(written.out, "V"),
        eng(out.0, "V"),
        eng(out.1, "V"),
        written.thd * 100.0,
        thd.0 * 100.0,
        thd.1 * 100.0,
    )
}

/// Runs a spread of a circuit made ready for the live engine.
#[allow(clippy::too_many_arguments)]
pub async fn spread<'a>(
    runner: &crate::sim::Runner,
    library: impl Into<Both<'a>>,
    sounds: &crate::sounds::Library,
    circuit: &Circuit,
    catalogue: &[Part],
    directory: &std::path::Path,
    project: &daudio_core::ProjectPath,
    asked: &Asked,
) -> Result<Spread, Vec<String>> {
    let Both {
        whole: library,
        playing,
        ..
    } = library.into();
    let rate = asked.rate.unwrap_or(crate::live::RATES[1]);
    if let Some(problem) = crate::live::rate_problem(rate) {
        return Err(vec![problem]);
    }
    if let Some(over) = asked.over
        && !daudio_core::live::OVER.contains(&over)
    {
        return Err(vec![format!(
            "a model steps 1, 2, 4, 8 or 16 times a sample, not {over}"
        )]);
    }
    let count = asked.draws.unwrap_or(USUAL);
    if count == 0 || count > MOST {
        return Err(vec![format!("a spread makes from 1 to {MOST} draws")]);
    }
    let level = asked.level.unwrap_or(0.1);
    if !(level.is_finite() && level > 0.0 && level <= 100.0) {
        return Err(vec![
            "the sine's peak is a voltage above nothing, 100 V at most".to_owned(),
        ]);
    }
    let seed = asked.seed.unwrap_or(1);
    let mut plan = plan(circuit, catalogue, library);
    if asked.values_only {
        plan.devices.clear();
        plan.undrawn.clear();
        plan.tapers.clear();
    }
    let problems = matched_problems(&plan, &asked.matched);
    if !problems.is_empty() {
        return Err(problems);
    }
    if plan.is_empty() {
        let mut problems = vec![
            "no component of the circuit has a part that states a tolerance, and no transistor \
             or JFET one that states a range: there is nothing to draw. Choose parts for its \
             resistors and capacitors (`daudio circuit set R1 part R-MF-0.25W-1`)"
                .to_owned(),
        ];
        problems.extend(plan.fixed.iter().chain(&plan.undrawn).take(8).cloned());
        return Err(problems);
    }
    let at = frequencies();
    let (gains, out, thd, over) = played(circuit, playing, rate, asked.over, level)?;
    let written = figures(&at, &gains, None, out, thd);
    // Every draw steps as the circuit as written does.
    let mut live = Vec::new();
    let mut circuits = Vec::new();
    for draw in 0..count {
        let (one, _, cards) = drawn(circuit, &plan, library, &asked.matched, seed, draw);
        // Each library gets the cards made of its own model: the one
        // that plays may have a part's fitted figures under the name.
        let with = with_cards(playing, &cards).map_err(|problem| vec![problem])?;
        let (these, out, thd, _) = played(&one, &with, rate, Some(over), level)?;
        live.push(figures(&at, &these, Some(&gains), out, thd));
        circuits.push((one, cards));
    }
    let devices = match plan.devices.len() {
        0 => String::new(),
        1 => " and of 1 transistor or JFET within the range its part states".to_owned(),
        many => format!(" and of {many} transistors and JFETs within the ranges their parts state"),
    };
    let devices = match plan.tapers.len() {
        0 => devices,
        1 => format!("{devices}, and of 1 potentiometer's taper"),
        many => format!("{devices}, and of {many} potentiometers' tapers"),
    };
    let mut said = format!(
        "{count} draws of {} components within their parts' tolerances{devices} (seed {seed}), \
         and a 1 kHz sine of {} peak. In the live model: {}.",
        plan.varied.len(),
        eng(level, "V"),
        told(&written, &live)
    );
    let ngspice = if asked.ngspice {
        let output = compile_stepping(circuit, playing, rate, Some(over))?.output;
        let (at, gains, out, thd) = run(
            runner, library, sounds, circuit, directory, project, &output, rate, level,
        )
        .await?;
        let first = figures(&at, &gains, None, out, thd);
        let mut all = Vec::new();
        for (one, cards) in &circuits {
            let with = with_cards(library, cards).map_err(|problem| vec![problem])?;
            let (_, these, out, thd) = run(
                runner, &with, sounds, one, directory, project, &output, rate, level,
            )
            .await?;
            all.push(figures(&at, &these, Some(&gains), out, thd));
        }
        said.push_str(&format!(" In ngspice: {}.", told(&first, &all)));
        Some((first, all))
    } else {
        None
    };
    if !plan.fixed.is_empty() {
        said.push_str(&format!(
            " {} left at {} as written, a tolerance not being known for {}.",
            if plan.fixed.len() == 1 {
                "1 component is".to_owned()
            } else {
                format!("{} components are", plan.fixed.len())
            },
            if plan.fixed.len() == 1 {
                "its value"
            } else {
                "their values"
            },
            if plan.fixed.len() == 1 { "it" } else { "them" },
        ));
    }
    if !plan.undrawn.is_empty() {
        said.push_str(&format!(
            " {} as written, no range being known for {}.",
            if plan.undrawn.len() == 1 {
                "1 transistor or JFET keeps its model".to_owned()
            } else {
                format!(
                    "{} transistors and JFETs keep their models",
                    plan.undrawn.len()
                )
            },
            if plan.undrawn.len() == 1 {
                "it"
            } else {
                "them"
            },
        ));
    }
    Ok(Spread {
        plan,
        rule: RULE.to_owned(),
        seed,
        level,
        rate,
        over,
        written,
        live,
        ngspice,
        said,
    })
}
