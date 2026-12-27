//! A circuit made ready for the live engine (`docs/live.md`): the
//! netlist the offline run is given, compiled by `daudio-live`, with
//! what each of its parts was taken from and what is left out of it.
//!
//! Nothing here plays. The compiled model is bytes for whatever does:
//! the page's worklet, or the command that plays natively.

use std::collections::BTreeSet;

use daudio_core::circuit::{Circuit, ControlKind, Setting, Taper, kind_named, parse_pot};
use daudio_core::models::Library;
use daudio_core::netlist::{self, LOG_BASE, Options, Origin, POT_END, SWITCH_OFF, SWITCH_ON};
use daudio_live::{Compiled, Deck, Hints, Knob, Wanted};
use serde::Serialize;

/// The rates a model is compiled for: what a sound card runs at.
pub const RATES: [f64; 4] = [44_100.0, 48_000.0, 88_200.0, 96_000.0];

/// What the live model leaves out of each kind of part at this stage,
/// said wherever a model is shown.
pub const LEFT_OUT: [(&str, &str); 7] = [
    (
        "resistor",
        "temperature, noise, and the tolerance of the part that is fitted",
    ),
    (
        "capacitor",
        "series resistance (no part's record states one yet), dielectric nonlinearity and \
         absorption, leakage, temperature, microphonics",
    ),
    (
        "inductor",
        "winding resistance (no part's record states one yet), saturation of its core, the \
         capacitance between its turns",
    ),
    (
        "opamp",
        "everything but its feedback: it is ideal here, with no limit of gain or bandwidth, no \
         rails to clip at, no slew rate, no bias current and no noise",
    ),
    (
        "potentiometer",
        "the tolerance of its track and of its taper, its noise when turned",
    ),
    (
        "switch_spst",
        "the bounce of its contacts and the part's own contact resistance: it is 10 milliohms \
         closed and a gigaohm open, as in the netlist",
    ),
    (
        "switch_spdt",
        "the bounce of its contacts and the part's own contact resistance: it is 10 milliohms \
         closed and a gigaohm open, as in the netlist",
    ),
];

/// What a part of the circuit is in the live model, and where that
/// came from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Taken {
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: String,
    /// What it is in the model: `10k`, `100k log`, `ideal`.
    pub is: String,
    /// The part chosen for it, if one is.
    pub part: Option<String>,
    /// Where what it is came from, in words.
    pub from: String,
}

/// A control of the live model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Turned {
    #[serde(rename = "ref")]
    pub reference: String,
    /// `rotation`, or the positions of a switch.
    pub positions: Vec<String>,
    /// Where it stands: a rotation, or the number of a position.
    pub at: f64,
}

/// A circuit compiled for the live engine.
#[derive(Debug, Clone)]
pub struct Live {
    pub model: Compiled,
    /// The hash of the netlist it was compiled from.
    pub netlist: String,
    pub input: String,
    pub output: String,
    pub controls: Vec<Turned>,
    pub taken: Vec<Taken>,
    /// Kinds in the circuit, each with what the model leaves out of it.
    pub left_out: Vec<(String, String)>,
}

/// The position of a control as the live model counts it.
pub fn position(circuit: &Circuit, reference: &str) -> Option<f64> {
    let component = circuit
        .components
        .iter()
        .find(|component| component.reference == reference)?;
    let kind = kind_named(&component.kind)?;
    let setting = circuit
        .controls
        .iter()
        .find(|control| control.reference == reference)
        .map(|control| &control.setting);
    match (kind.control?, setting) {
        (ControlKind::Rotation, Some(Setting::Rotation(turn))) => Some(turn.clamp(0.0, 1.0)),
        (ControlKind::Rotation, _) => Some(0.5),
        (ControlKind::Positions(all), Some(Setting::Position(name))) =>
        {
            #[allow(clippy::cast_precision_loss)]
            all.iter().position(|one| one == name).map(|at| at as f64)
        }
        (ControlKind::Positions(_), _) => Some(0.0),
    }
}

/// Compiles a circuit for a rate. What the engine cannot play, and a
/// circuit that has no netlist, are said in sentences.
pub fn compile(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    input: Option<&str>,
    output: Option<&str>,
) -> Result<Live, Vec<String>> {
    compiled(circuit, library, rate, input, Heard::Port(output))
}

/// The same, heard at a net of the circuit and not at an output: what
/// the input itself does, for one, which a gain is taken against.
pub fn compile_at(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    input: Option<&str>,
    net: &str,
) -> Result<Live, Vec<String>> {
    compiled(circuit, library, rate, input, Heard::Net(net))
}

enum Heard<'a> {
    Port(Option<&'a str>),
    Net(&'a str),
}

fn compiled(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    input: Option<&str>,
    heard: Heard<'_>,
) -> Result<Live, Vec<String>> {
    let made = netlist::netlist(
        circuit,
        library,
        Options {
            input,
            ..Options::default()
        },
    )
    .map_err(|problems| {
        problems
            .into_iter()
            .map(|problem| problem.to_string())
            .collect::<Vec<_>>()
    })?;
    let Some((input, source)) = (match input {
        Some(name) => made.map.inputs.get_key_value(name),
        None => made.map.inputs.iter().next(),
    }) else {
        return Err(vec![
            "the circuit has no input to play into: give it an input port".to_owned(),
        ]);
    };
    let (output, node) = match heard {
        Heard::Port(output) => {
            let Some((output, node)) = (match output {
                Some(name) => made.map.outputs.get_key_value(name),
                None => made.map.outputs.iter().next(),
            }) else {
                return Err(vec![
                    "the circuit has no output to hear: give it an output port".to_owned(),
                ]);
            };
            (output.clone(), node.clone())
        }
        Heard::Net(net) => match made.map.node_of(net) {
            Some(node) => (net.to_owned(), node.to_owned()),
            None => return Err(vec![format!("the circuit has no net {net}")]),
        },
    };
    // The netlist's elements of each component, by what they are of.
    let of = |reference: &str| -> Vec<&str> {
        made.map
            .elements
            .iter()
            .filter(|(_, origin)| matches!(origin, Origin::Component(name) if name == reference))
            .map(|(element, _)| element.as_str())
            .collect()
    };
    let mut opamps = BTreeSet::new();
    let mut knobs = Vec::new();
    let mut controls = Vec::new();
    let mut taken = Vec::new();
    let mut kinds = BTreeSet::new();
    for component in &circuit.components {
        let reference = component.reference.as_str();
        let Some(kind) = kind_named(&component.kind) else {
            continue;
        };
        let elements = of(reference);
        let value = component.value.clone().unwrap_or_default();
        let chosen = |what: &str| match &component.part {
            Some(part) => format!("{what} is the circuit's, and the part chosen is {part}"),
            None => format!("{what} is the circuit's; no part is chosen for it"),
        };
        match kind.name {
            "opamp" => {
                opamps.extend(elements.iter().copied());
                kinds.insert("opamp");
                taken.push(Taken {
                    reference: reference.to_owned(),
                    kind: kind.name.to_owned(),
                    is: "ideal".to_owned(),
                    part: component.part.clone(),
                    from: match (&component.part, &component.model) {
                        (Some(part), _) => format!(
                            "nothing of {part} is taken yet: every op-amp is ideal in the live \
                             model"
                        ),
                        (None, Some(model)) => format!(
                            "nothing of the model {model} is taken yet: every op-amp is ideal \
                             in the live model"
                        ),
                        (None, None) => "the kind's default: ideal".to_owned(),
                    },
                });
            }
            "potentiometer" | "trimmer" => {
                let Some((ohms, taper)) = parse_pot(&value) else {
                    continue;
                };
                let end = |suffix: &str| {
                    elements
                        .iter()
                        .find(|element| element.ends_with(suffix))
                        .map(|element| (*element).to_owned())
                };
                let (Some(lo), Some(hi)) = (end("_lo"), end("_hi")) else {
                    continue;
                };
                let at = position(circuit, reference).unwrap_or(0.5);
                knobs.push(Knob::Pot {
                    name: reference.to_owned(),
                    lo,
                    hi,
                    ohms,
                    taper: match taper {
                        Taper::Linear => daudio_live::Taper::Linear,
                        Taper::Logarithmic => daudio_live::Taper::Logarithmic,
                        Taper::ReverseLogarithmic => daudio_live::Taper::ReverseLogarithmic,
                    },
                    end: POT_END,
                    base: LOG_BASE,
                    at,
                });
                controls.push(Turned {
                    reference: reference.to_owned(),
                    positions: vec!["rotation".to_owned()],
                    at,
                });
                kinds.insert("potentiometer");
                taken.push(Taken {
                    reference: reference.to_owned(),
                    kind: kind.name.to_owned(),
                    is: value.clone(),
                    part: component.part.clone(),
                    from: chosen("its resistance with its taper"),
                });
            }
            "switch_spst" | "switch_spdt" => {
                let Some(ControlKind::Positions(positions)) = kind.control else {
                    continue;
                };
                let closed_at = |name: &str| positions.iter().position(|one| *one == name);
                let contacts: Vec<(String, usize)> = if kind.name == "switch_spst" {
                    elements
                        .iter()
                        .filter_map(|element| Some(((*element).to_owned(), closed_at("on")?)))
                        .collect()
                } else {
                    elements
                        .iter()
                        .filter_map(|element| {
                            let at = if element.ends_with("_1") {
                                closed_at("1")
                            } else if element.ends_with("_2") {
                                closed_at("2")
                            } else {
                                None
                            };
                            Some(((*element).to_owned(), at?))
                        })
                        .collect()
                };
                if contacts.is_empty() {
                    continue;
                }
                let at = position(circuit, reference).unwrap_or(0.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                knobs.push(Knob::Switch {
                    name: reference.to_owned(),
                    contacts,
                    positions: positions.len(),
                    closed: SWITCH_ON,
                    open: SWITCH_OFF,
                    at: at as usize,
                });
                controls.push(Turned {
                    reference: reference.to_owned(),
                    positions: positions.iter().map(|one| (*one).to_owned()).collect(),
                    at,
                });
            }
            "resistor" | "capacitor" | "capacitor_polarized" | "inductor" => {
                kinds.insert(match kind.name {
                    "capacitor_polarized" => "capacitor",
                    other => other,
                });
                taken.push(Taken {
                    reference: reference.to_owned(),
                    kind: kind.name.to_owned(),
                    is: value.clone(),
                    part: component.part.clone(),
                    from: chosen("its value"),
                });
            }
            _ => {}
        }
    }
    let hints = Hints {
        input: source,
        opamps,
    };
    let deck = Deck::read(&made.text, &hints);
    // An element the engine refuses is said as the component it is of.
    if !deck.refused.is_empty() {
        let mut said = BTreeSet::new();
        for (element, why) in &deck.refused {
            said.insert(match made.map.origin_of(element) {
                Some(origin) => format!("{origin} is {why}"),
                None => format!("{element} is {why}"),
            });
        }
        return Err(said.into_iter().collect());
    }
    let model = daudio_live::compile(
        &deck,
        &Wanted {
            rate,
            output: node,
            knobs,
        },
    )?;
    Ok(Live {
        model,
        netlist: made.hash(),
        input: input.clone(),
        output,
        controls,
        taken,
        left_out: LEFT_OUT
            .iter()
            .filter(|(kind, _)| kinds.contains(kind))
            .map(|(kind, what)| ((*kind).to_owned(), (*what).to_owned()))
            .collect(),
    })
}

/// What a live model does to a sine of each of some frequencies, as its
/// controls stand: how many times larger each comes out.
pub fn response(model: &Compiled, positions: &[(usize, f64)], frequencies: &[f64]) -> Vec<f64> {
    let mut runtime = daudio_live::Runtime::new(model.clone());
    for (control, position) in positions {
        runtime.set(*control, *position);
    }
    runtime.settle();
    frequencies
        .iter()
        .map(|frequency| runtime.response(*frequency).0)
        .collect()
}

/// The positions of a knob a model is held to ngspice at.
pub const POSITIONS: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
/// The most a live model may differ from ngspice up to 10 kHz, in
/// decibels, before it is said not to meet it. A first figure, to be
/// set again when circuits with diodes and transistors are measured.
pub const LIMIT: f64 = 0.5;

/// A live model against ngspice at one position of one control.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Held {
    pub control: String,
    pub position: f64,
    /// The largest difference of gain in decibels from 20 Hz to 10 kHz,
    /// and from there to 20 kHz.
    pub to_10k: f64,
    pub to_20k: f64,
    /// Whether it is within [`LIMIT`] up to 10 kHz.
    pub meets: bool,
}

/// Holds a circuit's live model to ngspice: at five positions of each
/// control, the others as they stand, the frequency response of both
/// from 20 Hz to 20 kHz. ngspice is given the netlist with every part's
/// full model; the live model is what plays. A circuit with no control
/// is held as it stands.
pub async fn check(
    runner: &crate::sim::Runner,
    library: &Library,
    sounds: &crate::sounds::Library,
    circuit: &Circuit,
    directory: &std::path::Path,
    project: &daudio_core::ProjectPath,
    rate: f64,
) -> Result<Vec<Held>, Vec<String>> {
    let out = compile(circuit, library, rate, None, None)?;
    // The report's gain is against the input's own net.
    let port = circuit
        .ports
        .iter()
        .find(|port| port.name == out.input)
        .ok_or_else(|| vec!["the circuit has no input".to_owned()])?;
    let into = compile_at(circuit, library, rate, Some(&out.input), &port.net)?;
    let analysis: daudio_core::analysis::Analysis = serde_json::from_value(serde_json::json!({
        "name": "live-check", "kind": "ac", "start": "20Hz", "stop": "20kHz", "points": 20,
    }))
    .map_err(|error| vec![error.to_string()])?;
    let mut places: Vec<(usize, String, f64)> = Vec::new();
    for (index, control) in out.controls.iter().enumerate() {
        if control.positions == ["rotation"] {
            places.extend(POSITIONS.map(|turn| (index, control.reference.clone(), turn)));
        } else {
            #[allow(clippy::cast_precision_loss)]
            places.extend(
                (0..control.positions.len())
                    .map(|at| (index, control.reference.clone(), at as f64)),
            );
        }
    }
    let mut held = Vec::new();
    let mut as_it_stands = vec![(usize::MAX, String::new(), 0.0)];
    for (index, reference, position) in if places.is_empty() {
        as_it_stands.drain(..)
    } else {
        places.drain(..)
    } {
        let mut turned = circuit.clone();
        let mut set = Vec::new();
        if index != usize::MAX {
            let control = &out.controls[index];
            let setting = if control.positions == ["rotation"] {
                Setting::Rotation(position)
            } else {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                Setting::Position(control.positions[position as usize].clone())
            };
            match turned
                .controls
                .iter_mut()
                .find(|one| one.reference == reference)
            {
                Some(one) => one.setting = setting,
                None => continue,
            }
            set.push((index, position));
        }
        let report = crate::sim::analyses::run_on(
            runner, library, sounds, turned, directory, project, &analysis,
        )
        .await
        .map_err(|error| vec![error.to_string()])?;
        let table = report
            .table("response")
            .ok_or_else(|| vec!["the run gave no response".to_owned()])?;
        let (Some(frequency), Some(gain)) = (table.column("frequency"), table.column("gain"))
        else {
            return Err(vec!["the run gave no gain".to_owned()]);
        };
        let ours = response(&out.model, &set, frequency);
        let against = response(&into.model, &set, frequency);
        let (mut to_10k, mut to_20k): (f64, f64) = (0.0, 0.0);
        for (n, hertz) in frequency.iter().enumerate() {
            let error = (20.0 * (ours[n] / against[n]).log10() - gain[n]).abs();
            if *hertz <= 10_000.0 {
                to_10k = to_10k.max(error);
            } else {
                to_20k = to_20k.max(error);
            }
        }
        held.push(Held {
            control: reference,
            position,
            to_10k,
            to_20k,
            meets: to_10k.is_finite() && to_10k <= LIMIT,
        });
    }
    Ok(held)
}

/// The most of a signal that is gone round, in seconds.
pub const MOST: f64 = 30.0;

/// What goes into a live model: the source's voltage, a sample at a
/// time, at its own rate.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub volts: Vec<f64>,
    pub rate: f64,
    /// The voltage that is full scale going out: four times the
    /// largest that goes in, so that a circuit with gain has room.
    pub scale: f64,
    pub said: String,
}

/// Makes what is asked into samples. A sound of the library brings the
/// source to model behind it, as it does for a run: the circuit's input
/// is given it. `rate` is for a signal that has none of its own; with
/// `forced` it is the rate of all, and a sound at another is brought to
/// it.
pub fn source(
    asked: &daudio_core::live::Asked,
    directory: &std::path::Path,
    sounds: &crate::sounds::Library,
    circuit: &mut Circuit,
    rate: f64,
    forced: bool,
) -> Result<Source, Vec<String>> {
    use daudio_core::analysis::Signal;
    use daudio_core::circuit::{Unit, parse_quantity};
    let one = |problem: String| vec![problem];
    let asked_rate = rate;
    let seconds = match &asked.time {
        Some(time) => Some(
            parse_quantity(&time.0, Unit::Second)
                .filter(|seconds| *seconds > 0.0)
                .ok_or_else(|| {
                    one(format!(
                        "the time is {}, which is not a time; write it like 500ms or 2s",
                        time.0
                    ))
                })?,
        ),
        None => None,
    };
    let volts_of = |full_scale: &Option<daudio_core::analysis::Amount>, usual: f64| match full_scale
    {
        Some(written) => parse_quantity(&written.0, Unit::Volt)
            .filter(|volts| *volts > 0.0)
            .ok_or_else(|| {
                one(format!(
                    "full scale is {}, which is not a voltage",
                    written.0
                ))
            }),
        None => Ok(usual),
    };
    let (volts, rate, said): (Vec<f64>, f64, String) = match &asked.signal {
        Signal::Generator(generated) => {
            let made = crate::generator::generator(generated)?;
            let length = seconds
                .unwrap_or_else(|| generated.seconds().max(2.0))
                .min(MOST);
            (
                crate::generator::volts(&made, rate, length)?,
                rate,
                generated.said(),
            )
        }
        Signal::Clip { file, full_scale } => {
            // A name and nothing of a path.
            if std::path::Path::new(file)
                .file_name()
                .and_then(|name| name.to_str())
                != Some(file.as_str())
            {
                return Err(one(format!("{file} is not the name of a clip")));
            }
            let scale = volts_of(full_scale, 1.0)?;
            let bytes = std::fs::read(directory.join("audio").join(file))
                .map_err(|error| one(format!("the clip audio/{file} cannot be read: {error}")))?;
            let clip = daudio_dsp::wav::read(&bytes)
                .map_err(|error| one(format!("the clip audio/{file}: {error}")))?;
            let samples = clip.channels.first().cloned().unwrap_or_default();
            (
                samples
                    .iter()
                    .map(|sample| f64::from(*sample) * scale)
                    .collect(),
                f64::from(clip.rate),
                format!("the clip {file}"),
            )
        }
        Signal::Sound { name, full_scale } => {
            let record = sounds.find(name).map_err(|error| one(error.to_string()))?;
            let sound = sounds
                .audio(record)
                .map_err(|error| one(error.to_string()))?;
            let scale = volts_of(full_scale, record.volts().unwrap_or(1.0))?;
            if let Some(behind) = &record.source
                && let Some(port) = circuit.ports.iter_mut().find(|port| port.kind == "input")
            {
                port.source = Some(behind.clone());
            }
            let samples = sound.channels.first().cloned().unwrap_or_default();
            (
                samples
                    .iter()
                    .map(|sample| f64::from(*sample) * scale)
                    .collect(),
                f64::from(sound.rate),
                format!("the sound {name}"),
            )
        }
        _ => {
            return Err(one(
                "live play takes the generator, a sound of the library or a clip".to_owned(),
            ));
        }
    };
    // A sound output has its own rate: what is at another is brought
    // to it.
    let (volts, own) = (volts, rate);
    let (volts, rate) = if forced && (own - asked_rate).abs() > 0.5 {
        (
            daudio_dsp::resample::to_rate(&volts, own, asked_rate),
            asked_rate,
        )
    } else {
        (volts, own)
    };
    if !RATES.contains(&rate) {
        return Err(one(format!(
            "{said} is at {rate} samples a second; live play is at 44100, 48000, 88200 or 96000"
        )));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let most = (seconds.unwrap_or(MOST).min(MOST) * rate).ceil() as usize;
    let volts: Vec<f64> = volts.into_iter().take(most.max(1)).collect();
    if volts.len() < 2 {
        return Err(one(format!("{said} has nothing in it to play")));
    }
    let peak = volts
        .iter()
        .fold(0.0_f64, |peak, volt| peak.max(volt.abs()));
    Ok(Source {
        scale: (4.0 * peak).max(1e-3),
        volts,
        rate,
        said,
    })
}

/// What a check found, in a sentence or two.
pub fn held_said(held: &[Held], rate: f64) -> String {
    let worst = |of: fn(&Held) -> f64| held.iter().map(of).fold(0.0, f64::max);
    let over: Vec<String> = held
        .iter()
        .filter(|one| !one.meets)
        .map(|one| {
            if one.control.is_empty() {
                "as it stands".to_owned()
            } else {
                format!("{} at {}", one.control, one.position)
            }
        })
        .collect();
    let mut said = format!(
        "At {rate} samples a second the live model is within {:.2} dB of ngspice from 20 Hz to \
         10 kHz and within {:.2} dB from there to 20 kHz, over {} position{} of its controls.",
        worst(|one| one.to_10k),
        worst(|one| one.to_20k),
        held.len(),
        if held.len() == 1 { "" } else { "s" },
    );
    if over.is_empty() {
        said.push_str(&format!(
            " It meets the limit of {LIMIT} dB to 10 kHz everywhere."
        ));
    } else {
        said.push_str(&format!(
            " It does not meet the limit of {LIMIT} dB to 10 kHz with {}.",
            over.join(", ")
        ));
    }
    said
}

/// What a model is apart from where its controls stand: two models of
/// one shape differ only in positions, and one that plays is turned to
/// the other's and need not be put in its place.
pub fn shape(model: &daudio_live::Compiled) -> String {
    use std::hash::{Hash, Hasher};
    let mut still = model.clone();
    for control in &mut still.controls {
        control.at = 0.0;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    still.to_bytes().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// A project's circuit as it is tried, compiled for what is asked, with
/// the samples that go in.
pub(crate) fn made(
    shared: &crate::Shared,
    project: &daudio_core::ProjectPath,
    file: &std::path::Path,
    asked: &daudio_core::live::Asked,
    rate: f64,
    forced: bool,
) -> Result<(Live, Source), Vec<String>> {
    let library = shared.library().map_err(|problem| vec![problem])?;
    let sounds = shared.sounds().map_err(|problem| vec![problem])?;
    let (_, circuit) = crate::circuits::read(file)
        .map_err(|error| vec![format!("the circuit cannot be read: {error}")])?;
    let mut circuit = shared.tried(project, &circuit);
    let directory = file.parent().unwrap_or(file);
    let source = source(asked, directory, &sounds, &mut circuit, rate, forced)?;
    let live = compile(&circuit, &library, source.rate, None, None)?;
    Ok((live, source))
}
