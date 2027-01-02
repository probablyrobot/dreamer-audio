//! A circuit made ready for the live engine (`docs/live.md`): the
//! netlist the offline run is given, compiled by `daudio-live`, with
//! what each of its parts was taken from and what is left out of it.
//!
//! Nothing here plays. The compiled model is bytes for whatever does:
//! the page's worklet, or the command that plays natively.

use std::collections::{BTreeMap, BTreeSet};

use daudio_core::circuit::{Circuit, ControlKind, Setting, Taper, kind_named};
use daudio_core::models::Library;
use daudio_core::netlist::{self, Options, Origin, SWITCH_OFF, SWITCH_ON};
use daudio_core::parts::{Part, key};
use daudio_live::{Compiled, Cut, Deck, Hints, Knob, Split, Wanted};
use serde::Serialize;

/// The rates a sound card usually gives (`daudio_core::live::RATES`):
/// what is played at where nobody says is the second. A model is
/// compiled for any rate [`rate_problem`] has nothing to say of: there
/// was a list, of four and then of six, and an output running at any
/// other was refused.
pub use daudio_core::live::{JUDGED_TO, RATES, rate_problem};

/// What the live model leaves out of each kind of part at this stage,
/// said wherever a model is shown.
pub const LEFT_OUT: [(&str, &str); 18] = [
    (
        "resistor",
        "temperature and noise. The tolerance of the part that is fitted is not in what plays: \
         `daudio live spread` draws it",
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
        "transformer",
        "nothing of what ngspice is given for it, which is its windings' inductances, their \
         resistances and how much of each one's flux goes through the others; neither has \
         the saturation of its core, the core's losses or the capacitance of its windings",
    ),
    ("diode", DIODE),
    ("led", DIODE),
    ("zener", DIODE),
    ("npn", BIPOLAR),
    ("pnp", BIPOLAR),
    ("jfet_n", JFET),
    ("jfet_p", JFET),
    (
        "opamp",
        "nothing of its model where that is made of parts the engine plays, which are then \
         played as they are and leave out what their own kinds leave out; what the model itself \
         leaves out of the part (the ones that come with the app have one pole, no noise and \
         take nothing from their supplies, and each says in the library whether it has a slew \
         limit) is left out here too. One written from a part's own figures (`daudio parts \
         live ID --stated`) has that part's gain-bandwidth, slew rate, swing and input \
         current, and nothing else of it. One whose model has other parts is ideal, and is \
         said to be: no limit of gain or bandwidth, and no supplies to stop at; so is one \
         whose model is OPAMP_IDEAL, which is chosen to hear what a circuit owes its op-amp",
    ),
    ("triode", TUBE),
    ("pentode", TUBE),
    (
        "rectifier_tube",
        "nothing of its model, whose diodes are played as diodes; what the model leaves out of \
         the tube is left out here too: its warming up, and the sag of a supply is only what \
         its diodes' resistance gives",
    ),
    (
        "potentiometer",
        "the tolerance of its taper, its noise when turned. The tolerance of its track is not in \
         what plays: `daudio live spread` draws it",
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

const TUBE: &str = "nothing of its model: the expressions of its sources are played as they are \
    written, and its other parts as their kinds are. What the model itself leaves out of the tube \
    is left out here too: its heater and its warming up, microphonics, noise, how its figures \
    change as it ages and from one tube to the next, and any grid current but what the model's \
    one diode gives";
const DIODE: &str = "its warming and anything else of temperature (it is at 27 degrees), noise, \
    and what its model's card says besides what is taken of it, which is named with the part";
const BIPOLAR: &str = "the change of its base resistance with current, quasi-saturation, the \
    change of its transit time with bias, its substrate, its warming and anything else of \
    temperature (it is at 27 degrees), noise, and what its model's card says besides what is \
    taken of it, which is named with the part";
const JFET: &str = "what its model says of the channel beyond the square law, its warming and \
    anything else of temperature (it is at 27 degrees), noise, and what its model's card says \
    besides what is taken of it, which is named with the part";

/// What of a model's card the live model takes, written out, and what
/// the card says besides.
fn of_card(letter: &str, card: &daudio_live::Card) -> (String, Vec<String>) {
    let takes = daudio_core::reduced::taken(letter);
    let taken: Vec<String> = takes
        .iter()
        .filter_map(|(key, unit)| {
            Some(daudio_core::reduced::figure(
                key,
                *card.parameters.get(*key)?,
                unit,
            ))
        })
        .collect();
    let besides: Vec<String> = card
        .parameters
        .keys()
        .filter(|key| !takes.iter().any(|(taken, _)| taken == key))
        .map(|key| key.to_ascii_uppercase())
        .collect();
    (taken.join(", "), besides)
}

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
    /// Whether it plays the usual model of its kind because nothing
    /// names one for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub usual: bool,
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

/// The frequencies a model's stepping is judged at: thirds of an
/// octave from 20 Hz to 20 kHz.
fn judged_at() -> Vec<f64> {
    (0..31)
        .map(|n| (20.0 * 2.0_f64.powf(f64::from(n) / 3.0)).min(20_000.0))
        .collect()
}

/// A model steps often enough when its gain for a small signal from
/// 20 Hz to 20 kHz, with its controls as they stand and with each at
/// each end, is within this, in decibels, of what stepping eight times
/// gives, and so are the fundamental and the harmonics of a sine it
/// bends. Ours: it leaves 0.2 dB of [`LIMIT`] for what else differs from
/// ngspice.
pub const STEPPED_WITHIN: f64 = 0.3;

/// The library ngspice runs a circuit with, and the one the live engine
/// is compiled from: the same, but for a model that a part's fitted
/// figures stand in for.
#[derive(Clone, Copy)]
pub struct Both<'a> {
    pub whole: &'a Library,
    pub playing: &'a Library,
    /// The cuts the live model is made with: none, for the circuit as
    /// it is. ngspice runs the circuit uncut whatever these are.
    pub cuts: &'a [Cut],
}

impl<'a> From<&'a Library> for Both<'a> {
    fn from(library: &'a Library) -> Self {
        Self {
            whole: library,
            playing: library,
            cuts: &[],
        }
    }
}

/// A circuit made ready for the live engine with the catalogue.
#[derive(Debug, Clone)]
pub struct Ready {
    /// The circuit, with a model for each device that names none: its
    /// part's, or the usual one of its kind. ngspice runs this one too.
    pub circuit: Circuit,
    /// The library the live engine is compiled from.
    pub playing: Library,
    /// What was done for a component, by its reference.
    pub said: BTreeMap<String, String>,
    /// The models that fitted figures stand in for.
    pub stands: Vec<String>,
}

/// Makes a circuit ready: a diode, a transistor or a JFET that names no
/// model is given its part's, or where the part has none or none is
/// chosen the usual one of its kind, and that is said; and each model a
/// part's fitted figures stand for is their card in the library the
/// engine is compiled from.
pub fn ready(circuit: &Circuit, library: &Library, parts: &[Part]) -> Ready {
    let mut circuit = circuit.clone();
    let mut said = BTreeMap::new();
    for component in &mut circuit.components {
        if component.model.is_some() || daudio_core::reduced::device_of(&component.kind).is_none() {
            continue;
        }
        let part = component
            .part
            .as_ref()
            .and_then(|id| parts.iter().find(|part| key(&part.id) == key(id)));
        let usual = crate::reduce::usual(&component.kind);
        let (model, why) = match (part, usual) {
            (Some(part), _) if library.get(&part.model).is_some() => (
                part.model.clone(),
                format!(
                    "the circuit names no model for it: it plays {}, the model of the part \
                     chosen, {}, here and in ngspice",
                    part.model, part.id
                ),
            ),
            (Some(part), Some(usual)) => (
                usual.to_owned(),
                format!(
                    "the part chosen, {}, has no model, and the circuit names none: it plays the \
                     usual one of its kind, {usual}, here and in ngspice, and not the part",
                    part.id
                ),
            ),
            (None, Some(usual)) => (
                usual.to_owned(),
                format!(
                    "no part and no model is chosen for it: it plays the usual one of its kind, \
                     {usual}, here and in ngspice"
                ),
            ),
            (_, None) => continue,
        };
        component.model = Some(model);
        said.insert(component.reference.clone(), why);
    }
    let (playing, stands) = crate::reduce::standing_in(library, parts);
    Ready {
        circuit,
        playing,
        said,
        stands,
    }
}

/// Says of each component what the catalogue knows of what it plays:
/// where a device's figures came from, and a part's tolerance and taper.
pub fn told(live: &mut Live, ready: &Ready, parts: &[Part]) {
    for taken in &mut live.taken {
        let component = ready
            .circuit
            .components
            .iter()
            .find(|component| component.reference == taken.reference);
        let part = taken
            .part
            .as_ref()
            .and_then(|id| parts.iter().find(|part| key(&part.id) == key(id)));
        let mut more: Vec<String> = Vec::new();
        if let Some(why) = ready.said.get(&taken.reference) {
            taken.usual = true;
            more.push(why.clone());
        }
        let model = component.and_then(|component| component.model.as_deref());
        if daudio_core::reduced::device_of(&taken.kind).is_some() {
            match (part, part.and_then(|part| part.live.as_ref()), model) {
                (Some(part), Some(record), Some(model))
                    if record.of.eq_ignore_ascii_case(model) =>
                {
                    if ready
                        .stands
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(model))
                    {
                        more.push(format!(
                            "{model} is a subcircuit the engine does not play part by part: a \
                             card stands in for it here, and ngspice runs the model itself"
                        ));
                    }
                    more.push(format!("{}'s live figures were {}", part.id, record.from()));
                    if !record.note.is_empty() {
                        more.push(record.note.trim_end_matches('.').to_owned());
                    }
                    if let Some(swing) =
                        component.and_then(|one| swing_said(&ready.circuit, one, part, record))
                    {
                        more.push(swing);
                    }
                }
                (Some(part), Some(record), Some(model)) => more.push(format!(
                    "the live figures kept for {} are of {}, not of {model}, and are not what \
                     plays",
                    part.id,
                    if record.of.is_empty() {
                        "no model"
                    } else {
                        &record.of
                    }
                )),
                (Some(part), None, _) => more.push(format!(
                    "no record of where these figures came from is kept with {} (`daudio parts \
                     live {}` keeps one)",
                    part.id, part.id
                )),
                (None, _, _) if taken.part.is_some() => more.push(format!(
                    "the part chosen, {}, is not in the catalogue",
                    taken.part.as_deref().unwrap_or_default()
                )),
                _ => {}
            }
        } else if let Some(part) = part {
            let mut of_part = Vec::new();
            if let Some(tolerance) = part.params.get("tolerance") {
                of_part.push(format!("tolerance {tolerance}"));
            }
            if let Some(taper) = part.params.get("taper") {
                of_part.push(format!("taper {taper}"));
            }
            if of_part.is_empty() {
                more.push(format!("{} states no tolerance", part.id));
            } else {
                more.push(format!(
                    "{} states {}: the model plays the value as written, and `daudio live \
                     spread` draws it within that",
                    part.id,
                    of_part.join(" and ")
                ));
            }
        }
        for one in more {
            taken.from.push_str("; ");
            taken.from.push_str(&one);
        }
    }
}

/// What an op-amp's swing leaves its output in this circuit, where the
/// swing is ours and not the part's: an op-amp written from a record
/// that states none is given one (`reduce::OURS`), a usual audio
/// op-amp's, which is said in its record; here it is said what that
/// does between the supplies this circuit gives it. On a few volts it
/// leaves next to nothing, or less than nothing, and what plays, in
/// ngspice too, is then our figure and not the part.
fn swing_said(
    circuit: &Circuit,
    component: &daudio_core::circuit::Component,
    part: &Part,
    record: &daudio_core::reduced::Reduced,
) -> Option<String> {
    use daudio_core::circuit::{Unit, parse_quantity};
    use daudio_core::results::eng;
    if record.device != "opamp" || record.how != "stated" || part.number("swing").is_some() {
        return None;
    }
    let swing = record.number("swing")?;
    // The voltage a supply pin is at, where the circuit says it: the
    // ground, or a supply port's.
    let volts = |pin: &str| -> Option<f64> {
        let net = component.pins.get(pin)?.as_ref()?;
        if circuit
            .nets
            .iter()
            .any(|one| one.name == *net && one.class == "ground")
        {
            return Some(0.0);
        }
        circuit
            .ports
            .iter()
            .find(|port| port.kind == "supply" && port.net == *net)
            .and_then(|port| parse_quantity(port.voltage.as_deref()?, Unit::Volt))
    };
    let ours = format!(
        "how far its output stops short of each supply, {}, is ours and not {}'s, whose record \
         states no `swing`",
        eng(swing, "V"),
        part.id
    );
    let state = format!(
        "state the part's own (`daudio parts edit {} --set swing=...`, then `daudio parts live \
         {} --stated`)",
        part.id, part.id
    );
    Some(match (volts("v+"), volts("v-")) {
        (Some(up), Some(down)) => {
            let between = up - down;
            let room = between - 2.0 * swing;
            if room <= 0.0 {
                format!(
                    "{ours}: between the {} of its supplies here that leaves its output no room \
                     at all, its two limits cross, and what comes out is our figure's doing and \
                     not the part's; {state}",
                    eng(between, "V")
                )
            } else if room < between / 2.0 {
                format!(
                    "{ours}: between the {} of its supplies here that leaves its output {}, \
                     less than half of them, and where it stops is our figure's doing and not \
                     the part's; {state}",
                    eng(between, "V"),
                    eng(room, "V")
                )
            } else {
                format!(
                    "{ours}: between the {} of its supplies here that leaves its output {}",
                    eng(between, "V"),
                    eng(room, "V")
                )
            }
        }
        _ => format!(
            "{ours}: what that leaves its output here is not worked out, its supply pins not \
             both being on a supply port or the ground"
        ),
    })
}

/// A circuit compiled for the live engine.
#[derive(Debug, Clone)]
pub struct Live {
    pub model: Compiled,
    /// How many times a sample a model of this circuit is advised to
    /// step, and why.
    pub advised: usize,
    pub advice: String,
    /// What the model is apart from where its controls stand: two
    /// models of one shape differ only in positions, and one that plays
    /// is turned to the other's and need not be put in its place.
    pub shape: String,
    /// The hash of the netlist it was compiled from.
    pub netlist: String,
    pub input: String,
    pub output: String,
    pub controls: Vec<Turned>,
    pub taken: Vec<Taken>,
    /// Kinds in the circuit, each with what the model leaves out of it.
    pub left_out: Vec<(String, String)>,
    /// The cuts it was made with, each in words: none for the circuit
    /// as it is.
    pub cut: Vec<String>,
    /// The peak voltages of the sine it is judged and held to ngspice
    /// with ([`levels`]), and why they are those.
    pub levels: [f64; 3],
    pub levels_said: String,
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
    compiled(
        circuit,
        library,
        rate,
        None,
        input,
        Heard::Port(output),
        Cuts::These(&[]),
    )
    .map(|(live, _)| live)
}

/// The same, stepping a said number of times a sample and not the
/// number advised.
pub fn compile_stepping(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    over: Option<usize>,
) -> Result<Live, Vec<String>> {
    compile_cut(circuit, library, rate, over, &[])
}

/// The same, with cuts (`daudio_live::split`): a model of the circuit
/// split, which is the circuit only as far as it has been held to it.
pub fn compile_cut(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    over: Option<usize>,
    cuts: &[Cut],
) -> Result<Live, Vec<String>> {
    compiled(
        circuit,
        library,
        rate,
        over,
        None,
        Heard::Port(None),
        Cuts::These(cuts),
    )
    .map(|(live, _)| live)
}

/// Cuts that were held to ngspice and met its limits: the shape of the
/// whole model they were made for, and how often it stepped.
#[derive(Debug, Clone, PartialEq)]
pub struct Accepted {
    pub shape: String,
    pub over: usize,
    pub cuts: Vec<Cut>,
}

/// What is said wherever a split model is: it is not the circuit.
pub const SPLIT_SAID: &str = "this is the circuit split, each cut letting one side see the \
    other a step of the model late: not the circuit as it is, and held to ngspice as split by \
    `daudio live check --split`; `daudio live check --whole` goes back to the whole";

/// How near the uncut model's a split model's gain for a small signal
/// is to be for its cuts to be proposed, in decibels. Ours: a fifth of
/// [`LIMIT`], so that most of that is left for what else differs.
pub const SPLIT_WITHIN: f64 = 0.1;

/// Looks for cuts that make the circuit cheaper to solve, stepping a
/// said number of times a sample and as its controls stand: the model
/// with them, and what was found. A proposal only: [`check`] and
/// [`bent`] with the cuts say whether it is the circuit.
pub fn proposed(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    over: usize,
) -> Result<(Live, Split), Vec<String>> {
    let (live, split) = compiled(
        circuit,
        library,
        rate,
        Some(over),
        None,
        Heard::Port(None),
        Cuts::Proposed,
    )?;
    Ok((live, split.expect("a proposal was asked for")))
}

/// The same, heard at a net of the circuit and not at an output: what
/// the input itself does, for one, which a gain is taken against.
pub fn compile_at(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    over: usize,
    input: Option<&str>,
    net: &str,
) -> Result<Live, Vec<String>> {
    compile_at_cut(circuit, library, rate, over, input, net, &[])
}

fn compile_at_cut(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    over: usize,
    input: Option<&str>,
    net: &str,
    cuts: &[Cut],
) -> Result<Live, Vec<String>> {
    compiled(
        circuit,
        library,
        rate,
        Some(over),
        input,
        Heard::Net(net),
        Cuts::These(cuts),
    )
    .map(|(live, _)| live)
}

enum Heard<'a> {
    Port(Option<&'a str>),
    Net(&'a str),
}

enum Cuts<'a> {
    These(&'a [Cut]),
    Proposed,
}

/// How many things [`side_by_side`] does at a time: half as many as
/// the computer does at once, and one at the least. Half, since what a
/// model is made for is often playing meanwhile, and that is not to
/// be late for it. Ours.
fn beside() -> usize {
    std::thread::available_parallelism().map_or(1, |most| (most.get() / 2).max(1))
}

/// What a function gives for each of some things, in their order,
/// with [`beside`] of them worked out at a time. Each is worked out by
/// itself as it would be one after another, so what comes of it is the
/// same to the last bit: playing a model at a setting takes nothing
/// from playing it at another.
fn side_by_side<T: Sync, R: Send>(all: &[T], of: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = beside().min(all.len());
    if threads < 2 {
        return all.iter().map(of).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut found: Vec<Option<R>> = all.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(one) = all.get(index) else {
                            return mine;
                        };
                        mine.push((index, of(one)));
                    }
                })
            })
            .collect();
        for worker in workers {
            match worker.join() {
                Ok(mine) => {
                    for (index, one) in mine {
                        found[index] = Some(one);
                    }
                }
                // What it failed on fails here as it would have.
                Err(failed) => std::panic::resume_unwind(failed),
            }
        }
    });
    found
        .into_iter()
        .map(|one| one.expect("each was worked out"))
        .collect()
}

#[allow(clippy::too_many_lines)]
/// How many models that were made are remembered, and how many full
/// scales.
const REMEMBERED: usize = 8;

/// The models made last, each by what it was made of. Making one plays
/// sines through it to advise its stepping, which for a large circuit
/// takes seconds, and a model is asked for several times for one thing
/// played: by the start, by what says what plays, by what keeps a
/// recording. The same circuit with the same models at the same rate is
/// the same model, so it is made once. In memory only.
static MADE: std::sync::Mutex<Vec<(String, Live)>> = std::sync::Mutex::new(Vec::new());
/// And the full scales found last, by the model and what goes in.
static SCALES: std::sync::Mutex<Vec<(String, f64)>> = std::sync::Mutex::new(Vec::new());

fn remembered<T: Clone>(kept: &std::sync::Mutex<Vec<(String, T)>>, key: &str) -> Option<T> {
    let kept = kept
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    kept.iter()
        .find(|(of, _)| of == key)
        .map(|(_, found)| found.clone())
}

fn remember<T>(kept: &std::sync::Mutex<Vec<(String, T)>>, key: String, made: T) {
    let mut kept = kept
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    kept.retain(|(of, _)| *of != key);
    if kept.len() >= REMEMBERED {
        kept.remove(0);
    }
    kept.push((key, made));
}

fn compiled(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    over: Option<usize>,
    input: Option<&str>,
    heard: Heard<'_>,
    cuts: Cuts<'_>,
) -> Result<(Live, Option<Split>), Vec<String>> {
    // What a model is made of: the netlist, which has every value and
    // every model's text in it, the circuit, which has what a netlist
    // leaves out of what is said of a part, and what was asked. Cuts
    // that are proposed are tried anew each time.
    let key = match &cuts {
        Cuts::Proposed => None,
        Cuts::These(these) => netlist::netlist(
            circuit,
            library,
            Options {
                input,
                ..Options::default()
            },
        )
        .ok()
        .map(|made| {
            netlist::hash_of(&format!(
                "{}\n{}\n{rate} {over:?} {input:?} {} {these:?}",
                made.text,
                serde_json::to_string(circuit).unwrap_or_default(),
                match &heard {
                    Heard::Port(port) => format!("port {port:?}"),
                    Heard::Net(net) => format!("net {net}"),
                },
            ))
        }),
    };
    if let Some(found) = key.as_deref().and_then(|key| remembered(&MADE, key)) {
        return Ok((found, None));
    }
    let (live, split) = compiled_anew(circuit, library, rate, over, input, heard, cuts)?;
    if let (Some(key), None) = (key, &split) {
        remember(&MADE, key, live.clone());
    }
    Ok((live, split))
}

/// The netlist's elements of a component.
fn elements_of<'a>(made: &'a netlist::Netlist, reference: &str) -> Vec<&'a str> {
    made.map
        .elements
        .iter()
        .filter(|(_, origin)| matches!(origin, Origin::Component(name) if name == reference))
        .map(|(element, _)| element.as_str())
        .collect()
}

/// A potentiometer or a switch as the live model has it, with where it
/// stands: none for another kind, and for one the netlist has not the
/// elements of.
fn control_of(
    circuit: &Circuit,
    component: &daudio_core::circuit::Component,
    kind: &daudio_core::circuit::Kind,
    elements: &[&str],
    library: &Library,
) -> Option<(Knob, Turned)> {
    let reference = component.reference.as_str();
    match kind.name {
        "potentiometer" | "trimmer" => {
            // The law the netlist wrote the track by.
            let track = netlist::track(
                component.value.as_deref().unwrap_or_default(),
                component.part.as_deref(),
                library,
            )?;
            let (ohms, taper) = (track.ohms, track.taper);
            let end = |suffix: &str| {
                elements
                    .iter()
                    .find(|element| element.ends_with(suffix))
                    .map(|element| (*element).to_owned())
            };
            let (lo, hi) = (end("_lo")?, end("_hi")?);
            let at = position(circuit, reference).unwrap_or(0.5);
            Some((
                Knob::Pot {
                    name: reference.to_owned(),
                    lo,
                    hi,
                    ohms,
                    taper: match taper {
                        Taper::Linear => daudio_live::Taper::Linear,
                        Taper::Logarithmic => daudio_live::Taper::Logarithmic,
                        Taper::ReverseLogarithmic => daudio_live::Taper::ReverseLogarithmic,
                    },
                    end: track.end,
                    base: track.base,
                    at,
                },
                Turned {
                    reference: reference.to_owned(),
                    positions: vec!["rotation".to_owned()],
                    at,
                },
            ))
        }
        "switch_spst" | "switch_spdt" => {
            let Some(ControlKind::Positions(positions)) = kind.control else {
                return None;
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
                return None;
            }
            let at = position(circuit, reference).unwrap_or(0.0);
            Some((
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                Knob::Switch {
                    name: reference.to_owned(),
                    contacts,
                    positions: positions.len(),
                    closed: SWITCH_ON,
                    open: SWITCH_OFF,
                    at: at as usize,
                },
                Turned {
                    reference: reference.to_owned(),
                    positions: positions.iter().map(|one| (*one).to_owned()).collect(),
                    at,
                },
            ))
        }
        _ => None,
    }
}

/// Where a circuit's controls stand as its live model counts them, and
/// what the model is made of apart from that, found without making the
/// model: a knob turned on a model that plays is known in the time a
/// netlist takes to write, where making the model again plays sines
/// through it to advise its stepping.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stand {
    /// What the model is made of but for where its controls stand: two
    /// circuits of the same differ in that only, and the model of one,
    /// stepping as often, is the other's with its controls turned.
    pub still: String,
    pub controls: Vec<Turned>,
}

/// See [`Stand`]. `over` is how often the model was asked to step, and
/// `accepted` the cuts that are held for the circuit. None for a
/// circuit that has no netlist.
pub fn stand(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    over: Option<usize>,
    accepted: Option<&Accepted>,
) -> Option<Stand> {
    let made = netlist::netlist(circuit, library, Options::default()).ok()?;
    let controls = circuit
        .components
        .iter()
        .filter_map(|component| {
            let kind = kind_named(&component.kind)?;
            let elements = elements_of(&made, &component.reference);
            control_of(circuit, component, kind, &elements, library).map(|(_, turned)| turned)
        })
        .collect();
    // The same circuit with every control at the same place: a knob
    // in the middle, a switch at its first position.
    let mut still = circuit.clone();
    for control in &mut still.controls {
        match &mut control.setting {
            Setting::Rotation(turn) => *turn = 0.5,
            Setting::Position(name) => {
                let first = circuit
                    .components
                    .iter()
                    .find(|component| component.reference == control.reference)
                    .and_then(|component| kind_named(&component.kind))
                    .and_then(|kind| match kind.control {
                        Some(ControlKind::Positions(all)) => all.first(),
                        _ => None,
                    });
                if let Some(first) = first {
                    *name = (*first).to_owned();
                }
            }
        }
    }
    let text = netlist::netlist(&still, library, Options::default())
        .ok()?
        .text;
    Some(Stand {
        still: netlist::hash_of(&format!(
            "{text}\n{}\n{rate} {over:?} {accepted:?}",
            serde_json::to_string(&still).unwrap_or_default()
        )),
        controls,
    })
}

fn compiled_anew(
    circuit: &Circuit,
    library: &Library,
    rate: f64,
    over: Option<usize>,
    input: Option<&str>,
    heard: Heard<'_>,
    cuts: Cuts<'_>,
) -> Result<(Live, Option<Split>), Vec<String>> {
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
    let of = |reference: &str| elements_of(&made, reference);
    let mut opamps = BTreeSet::new();
    // The parts whose model is read from the netlist: what each is in
    // the live model is said once the netlist is read.
    let mut devices: Vec<(&str, &str, Vec<&str>, usize)> = Vec::new();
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
            "triode" | "pentode" | "rectifier_tube" => {
                kinds.insert(kind.name);
                devices.push((reference, kind.name, elements.clone(), taken.len()));
                taken.push(Taken {
                    reference: reference.to_owned(),
                    kind: kind.name.to_owned(),
                    is: String::new(),
                    part: component.part.clone(),
                    from: String::new(),
                    usual: false,
                });
            }
            "opamp" => {
                opamps.extend(elements.iter().copied());
                kinds.insert("opamp");
                devices.push((reference, kind.name, elements.clone(), taken.len()));
                taken.push(Taken {
                    reference: reference.to_owned(),
                    kind: kind.name.to_owned(),
                    is: String::new(),
                    part: component.part.clone(),
                    from: String::new(),
                    usual: false,
                });
            }
            "diode" | "led" | "zener" | "npn" | "pnp" | "jfet_n" | "jfet_p" => {
                kinds.insert(kind.name);
                devices.push((reference, kind.name, elements.clone(), taken.len()));
                taken.push(Taken {
                    reference: reference.to_owned(),
                    kind: kind.name.to_owned(),
                    is: String::new(),
                    part: component.part.clone(),
                    from: String::new(),
                    usual: false,
                });
            }
            "potentiometer" | "trimmer" => {
                let Some((knob, turned)) = control_of(circuit, component, kind, &elements, library)
                else {
                    continue;
                };
                knobs.push(knob);
                controls.push(turned);
                kinds.insert("potentiometer");
                taken.push(Taken {
                    reference: reference.to_owned(),
                    kind: kind.name.to_owned(),
                    is: value.clone(),
                    part: component.part.clone(),
                    from: chosen("its resistance with its taper"),
                    usual: false,
                });
            }
            "switch_spst" | "switch_spdt" => {
                let Some((knob, turned)) = control_of(circuit, component, kind, &elements, library)
                else {
                    continue;
                };
                knobs.push(knob);
                controls.push(turned);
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
                    usual: false,
                });
            }
            "transformer" => {
                kinds.insert(kind.name);
                taken.push(Taken {
                    reference: reference.to_owned(),
                    kind: kind.name.to_owned(),
                    is: format!("{value}, as coupled windings"),
                    part: component.part.clone(),
                    from: chosen(
                        "its ratio, with the inductances, the resistances and the couplings \
                         the netlist works out of it,",
                    ),
                    usual: false,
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
    let origin = |element: &str| {
        let outer = element.split('.').next().unwrap_or(element);
        made.map.origin_of(outer).map(ToString::to_string)
    };
    if !deck.refused.is_empty() {
        let mut said = BTreeSet::new();
        for (element, why) in &deck.refused {
            said.insert(match origin(element) {
                Some(origin) => format!("{origin} is {why}"),
                None => format!("{element} is {why}"),
            });
        }
        return Err(said.into_iter().collect());
    }
    // What each device is in the model: the figures of its model's card
    // that the engine takes, and where the model came from.
    for (reference, kind, elements, at) in devices {
        let component = circuit
            .components
            .iter()
            .find(|component| component.reference == reference);
        let part = component.and_then(|component| component.part.clone());
        let chosen = component.and_then(|component| component.model.clone());
        let lower: Vec<String> = elements.iter().map(|e| e.to_ascii_lowercase()).collect();
        // A device whose model is a subcircuit is played as its model
        // is written, as an op-amp or a tube is.
        let is_device = deck.elements.iter().any(|element| {
            matches!(
                element,
                daudio_live::Element::Diode { name, .. }
                    | daudio_live::Element::Bipolar { name, .. }
                    | daudio_live::Element::Jfet { name, .. }
                    if lower.contains(name)
            )
        });
        let (is, from) = if matches!(kind, "opamp" | "triode" | "pentode" | "rectifier_tube")
            || !is_device
        {
            let ideal = deck.ideal.iter().find(|(name, _)| lower.contains(name));
            let model = made
                .text
                .lines()
                .find_map(|line| {
                    let mut words = line.split_whitespace();
                    let name = words.next()?;
                    elements
                        .iter()
                        .any(|element| element.eq_ignore_ascii_case(name))
                        .then(|| words.last().map(str::to_owned))?
                })
                .unwrap_or_default();
            match ideal {
                Some((_, why)) => (
                    "ideal".to_owned(),
                    format!(
                        "nothing of its model is taken, because {why}: it is ideal here, with \
                         no supplies to stop at"
                    ),
                ),
                None => {
                    let parts = deck
                        .elements
                        .iter()
                        .filter(|element| {
                            lower
                                .iter()
                                .any(|name| element.name().starts_with(&format!("{name}.")))
                        })
                        .count();
                    // The figures its model's equations are written
                    // with, where it gives them names.
                    let given = deck
                        .given
                        .get(&model.to_ascii_lowercase())
                        .filter(|given| !given.is_empty())
                        .map(|given| {
                            let figures: Vec<String> = given
                                .iter()
                                .map(|(name, value)| format!("{name} {value}"))
                                .collect();
                            format!(" ({})", figures.join(", "))
                        })
                        .unwrap_or_default();
                    // A model that is only gain, with nothing in it
                    // that takes time or bends: said as what it is.
                    let only_gain = kind == "opamp"
                        && deck
                            .elements
                            .iter()
                            .filter(|element| {
                                lower
                                    .iter()
                                    .any(|name| element.name().starts_with(&format!("{name}.")))
                            })
                            .all(|element| {
                                matches!(
                                    element,
                                    daudio_live::Element::Follower { .. }
                                        | daudio_live::Element::Resistor { .. }
                                )
                            });
                    (
                        if only_gain {
                            format!(
                                "{model}, ideal: the model is only a gain, with no pole, no slew \
                                 limit and no supplies to stop at"
                            )
                        } else {
                            format!("{model}{given}, part by part")
                        },
                        match &part {
                            Some(part) => format!(
                                "the {parts} parts of the model {model}, the one the offline \
                                 run uses for the part chosen, {part}"
                            ),
                            None => format!(
                                "the {parts} parts of the model {model}; no part is chosen \
                                 for it"
                            ),
                        },
                    )
                }
            }
        } else {
            let found = deck.elements.iter().find_map(|element| match element {
                daudio_live::Element::Diode { name, model, .. } if lower.contains(name) => {
                    Some(("d", model))
                }
                daudio_live::Element::Bipolar { name, model, .. } if lower.contains(name) => {
                    Some(("q", model))
                }
                daudio_live::Element::Jfet { name, model, .. } if lower.contains(name) => {
                    Some(("j", model))
                }
                _ => None,
            });
            let Some((letter, model)) = found else {
                continue;
            };
            let Some(card) = deck.models.get(model) else {
                continue;
            };
            let (is, besides) = of_card(letter, card);
            let name = model.to_ascii_uppercase();
            let whose = match (&part, &chosen) {
                (Some(part), _) => format!(
                    "the model {name}, the one the offline run uses for the part chosen, {part}"
                ),
                (None, Some(_)) => format!("the model {name}; no part is chosen for it"),
                (None, None) => format!(
                    "the model {name}, the usual one of its kind: no part and no model is \
                     chosen for it"
                ),
            };
            (
                is,
                if besides.is_empty() {
                    whose
                } else {
                    format!("{whose}. Not taken of it: {}", besides.join(", "))
                },
            )
        };
        taken[at].is = is;
        taken[at].from = from;
    }
    let wanted = |over: usize| Wanted {
        rate,
        over,
        output: node.clone(),
        knobs: knobs.clone(),
    };
    // The levels of the sine it is judged with, from the circuit whole
    // and from what its input is said to be.
    let port = circuit.ports.iter().find(|port| port.name == *input);
    let guitar = port
        .and_then(|port| port.source.as_ref())
        .is_some_and(|source| source.kind == "pickup");
    // The largest its source gives, where the input states it.
    let stated = port
        .and_then(|port| port.level.as_deref())
        .and_then(|text| {
            daudio_core::circuit::parse_quantity(text, daudio_core::circuit::Unit::Volt)
        })
        .filter(|volts| *volts > 0.0 && volts.is_finite());
    let (levels, levels_said) = levels(
        &daudio_live::compile(&deck, &wanted(8))?,
        guitar,
        stated.map(|volts| (volts, input.as_str())),
    );
    // The cuts, given or looked for; an element of one is said as the
    // component it is of.
    let mut deck = deck;
    let (cuts, split) = match cuts {
        Cuts::These(cuts) => (cuts.to_vec(), None),
        Cuts::Proposed => {
            let split =
                daudio_live::propose(&deck, &wanted(over.unwrap_or(1)), SPLIT_WITHIN, &levels)?;
            (split.cuts.clone(), Some(split))
        }
    };
    let mut cut = Vec::new();
    for (number, one) in cuts.iter().enumerate() {
        deck.cut(one, number).map_err(|why| vec![why])?;
        let moved: Vec<String> = one
            .moved
            .iter()
            .map(|element| origin(element).unwrap_or_else(|| element.clone()))
            .collect();
        cut.push(format!(
            "at the node {}, {} a step late",
            one.node,
            moved.join(" and ")
        ));
    }
    // How often to step. A circuit with nothing that bends a signal
    // may step once a sample; one with devices steps at least twice.
    // Either steps as often as it takes for what it does to a small
    // signal to be what stepping eight times gives, and one with
    // devices for what it does to a sine as well, at every setting it
    // is held to ngspice at: how hard a circuit clips is what decides
    // how much folds back, and no small signal says it.
    let most = daudio_live::compile(&deck, &wanted(8))?;
    let frequencies = judged_at();
    // As the controls stand, and with each at each end: a knob turned
    // can make a response steep where it was flat.
    let mut turns: Vec<Vec<(usize, f64)>> = vec![Vec::new()];
    turns.extend(
        settings(&controls, levels)
            .into_iter()
            .filter_map(|(_, turned)| turned.map(|turned| vec![turned])),
    );
    // The gain is from the input's own net on, as it is when the model
    // is held to ngspice (`check`): what a source's own impedance does
    // before the circuit is not the circuit's gain.
    let within = circuit
        .ports
        .iter()
        .find(|port| port.name == *input)
        .and_then(|port| made.map.node_of(&port.net))
        .map(str::to_owned);
    let responses = |model: &Compiled, over: usize| -> Result<Vec<f64>, Vec<String>> {
        let into = match &within {
            Some(node) if *node != wanted(over).output => Some(daudio_live::compile(
                &deck,
                &Wanted {
                    output: node.clone(),
                    ..wanted(over)
                },
            )?),
            _ => None,
        };
        let each = side_by_side(&turns, |turned| {
            let out = response(model, turned, &frequencies);
            match &into {
                Some(into) => out
                    .iter()
                    .zip(response(into, turned, &frequencies))
                    .map(|(out, into)| out / into)
                    .collect(),
                None => out,
            }
        });
        Ok(each.into_iter().flatten().collect())
    };
    let reference = responses(&most, 8)?;
    let least = if most.devices.is_empty() { 1 } else { 2 };
    let settings = if most.devices.is_empty() {
        Vec::new()
    } else {
        settings(&controls, levels)
    };
    // What stepping eight times gives at a setting, asked for when a
    // stepping gets as far as that setting: a model that is slow is
    // not played more than the question takes.
    let mut sines: Vec<Option<daudio_dsp::tone::Harmonics>> = vec![None; settings.len()];
    let mut advised = 8;
    let (mut differs, mut bends) = (0.0_f64, 0.0_f64);
    // Why a stepping less often was not enough: the small signal, or
    // the sine. And how far each was, for whoever would rather step
    // less often and know what it costs.
    let mut by_sine = false;
    let mut short: Vec<String> = Vec::new();
    for over in [1, 2, 4] {
        if over < least {
            continue;
        }
        let model = daudio_live::compile(&deck, &wanted(over))?;
        let worst = responses(&model, over)?
            .iter()
            .zip(&reference)
            .map(|(ours, theirs)| (20.0 * (ours / theirs).log10()).abs())
            .fold(0.0_f64, larger);
        // What is no number is not within anything.
        if worst.is_nan() || worst > STEPPED_WITHIN {
            by_sine = false;
            short.push(format!("{} its gain is {worst:.2} dB from it", times(over)));
            continue;
        }
        let mut bent = 0.0_f64;
        // As many settings at a time as are played side by side, in
        // their order, and no more of them once one has said no.
        let mut at = 0;
        'settings: while at < settings.len() {
            let some = at..(at + beside()).min(settings.len());
            let played = side_by_side(&some.clone().collect::<Vec<_>>(), |index| {
                (
                    sine_through(&model, settings[*index], rate),
                    sines[*index]
                        .is_none()
                        .then(|| sine_through(&most, settings[*index], rate)),
                )
            });
            for (index, (ours, theirs)) in some.clone().zip(played) {
                if let Some(theirs) = theirs {
                    sines[index] = Some(theirs);
                }
                let theirs = sines[index].as_ref().expect("it was played just now");
                bent = larger(bent, sines_apart(&ours, theirs));
                if bent.is_nan() || bent > STEPPED_WITHIN {
                    break 'settings;
                }
            }
            at = some.end;
        }
        if bent <= STEPPED_WITHIN {
            advised = over;
            differs = worst;
            bends = bent;
            break;
        }
        by_sine = true;
        short.push(format!(
            "{} a sine is more than {STEPPED_WITHIN} dB from it",
            times(over)
        ));
    }
    let advice = format!(
        "{} a sample is advised: {}{}",
        times(advised),
        if most.devices.is_empty() {
            "nothing in it bends a signal, so nothing folds back from above half the rate"
        } else {
            "it has parts that bend a signal, and what they make above half the rate folds \
             back less the more often it steps"
        },
        if advised == 8 && by_sine {
            format!(
                "; stepping less often, the fundamental or a harmonic of a {TONE} Hz sine of \
                 up to {} V peak is more than {STEPPED_WITHIN} dB from this (stepping {})",
                levels[2],
                short.join(", ")
            )
        } else if advised == 8 {
            format!(
                "; stepping less often, its gain for a small signal from 20 Hz to 20 kHz is more \
                 than {STEPPED_WITHIN} dB from this (stepping {})",
                short.join(", ")
            )
        } else if settings.is_empty() {
            format!(
                ", and its gain for a small signal from 20 Hz to 20 kHz is within {differs:.2} dB \
                 of stepping 8 times"
            )
        } else {
            format!(
                ", and its gain for a small signal from 20 Hz to 20 kHz is within {differs:.2} dB \
                 of stepping 8 times, and what it does to a {TONE} Hz sine of up to {} V peak within \
                 {bends:.2} dB, over {} setting{}",
                levels[2],
                settings.len(),
                if settings.len() == 1 { "" } else { "s" },
            )
        }
    );
    let over = over.unwrap_or(advised);
    let model = if over == 8 {
        most
    } else {
        daudio_live::compile(&deck, &wanted(over))?
    };
    let shape = {
        use std::hash::{Hash, Hasher};
        let mut still = daudio_live::compile(&deck, &wanted(over))?;
        for control in &mut still.controls {
            control.at = 0.0;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        still.to_bytes().hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    };
    Ok((
        Live {
            cut,
            levels,
            levels_said,
            model,
            advised,
            advice,
            shape,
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
        },
        split,
    ))
}

/// The settings a model's bending of a sine is judged at: each level
/// with the circuit as it stands, the largest first since it is the
/// likeliest to say no, and the middle one with each control at each
/// end. A level, and the control turned with where to, or none.
fn settings(controls: &[Turned], levels: [f64; 3]) -> Vec<(f64, Option<(usize, f64)>)> {
    let mut settings: Vec<(f64, Option<(usize, f64)>)> =
        levels.iter().rev().map(|level| (*level, None)).collect();
    for (index, control) in controls.iter().enumerate() {
        let ends: Vec<f64> = if control.positions == ["rotation"] {
            vec![0.0, 1.0]
        } else {
            #[allow(clippy::cast_precision_loss)]
            (0..control.positions.len()).map(|at| at as f64).collect()
        };
        for end in ends {
            if (end - control.at).abs() > 1e-9 {
                settings.push((levels[1], Some((index, end))));
            }
        }
    }
    settings
}

/// How long a sine is played to judge a stepping, in seconds. The two
/// that are compared are the same circuit from the same rest, so
/// neither needs to have settled: twenty cycles, of which the last ten
/// are measured.
const JUDGED_FOR: f64 = 0.02;

/// The fundamental and the harmonics of a [`TONE`] sine through a live
/// model at one setting.
fn sine_through(
    model: &Compiled,
    (level, turned): (f64, Option<(usize, f64)>),
    rate: f64,
) -> daudio_dsp::tone::Harmonics {
    let mut runtime = daudio_live::Runtime::new(model.clone());
    if let Some((control, position)) = turned {
        runtime.set(control, position);
        runtime.settle();
    }
    let delay = runtime.delay();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let input: Vec<f64> = (0..(JUDGED_FOR * rate) as usize + delay)
        .map(|n| level * (std::f64::consts::TAU * TONE * n as f64 / rate).sin())
        .collect();
    let mut output = vec![0.0; input.len()];
    runtime.process(&input, &mut output);
    let output = &output[delay..];
    let window = daudio_dsp::tone::whole_cycles(rate, TONE, output.len() / 2);
    daudio_dsp::tone::harmonics(
        &output[output.len() - window..],
        rate,
        TONE,
        harmonics(TONE),
    )
}

/// How far the fundamental and the harmonics of one sine are from
/// another's, in decibels: the largest, of the harmonics the other has
/// above [`FLOOR`].
fn sines_apart(ours: &daudio_dsp::tone::Harmonics, theirs: &daudio_dsp::tone::Harmonics) -> f64 {
    let decibels = |a: f64, b: f64| 20.0 * (a / b).log10();
    ours.harmonics
        .iter()
        .zip(&theirs.harmonics)
        .filter(|(_, theirs_one)| decibels(**theirs_one, theirs.fundamental) > FLOOR)
        .map(|(ours, theirs)| decibels(*ours, *theirs).abs())
        .fold(decibels(ours.fundamental, theirs.fundamental).abs(), larger)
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
/// The most a live model's gain may differ from ngspice's from 20 Hz to
/// 20 kHz, in decibels, before it is said not to meet it. Ours. The
/// band ended at 10 kHz until circuits that are not ours were held to
/// it: one that stepped once a sample was 7 dB off above that, judged
/// by nothing.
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
    /// Whether both are within [`LIMIT`].
    pub meets: bool,
}

/// Holds a circuit's live model to ngspice: at five positions of each
/// control, the others as they stand, the frequency response of both
/// from 20 Hz to 20 kHz. ngspice is given the netlist with every part's
/// full model; the live model is what plays. A circuit with no control
/// is held as it stands.
#[allow(clippy::too_many_arguments)]
pub async fn check<'a>(
    runner: &crate::sim::Runner,
    library: impl Into<Both<'a>>,
    sounds: &crate::sounds::Library,
    circuit: &Circuit,
    directory: &std::path::Path,
    project: &daudio_core::ProjectPath,
    rate: f64,
    over: Option<usize>,
) -> Result<Vec<Held>, Vec<String>> {
    check_with(
        runner,
        library,
        sounds,
        circuit,
        directory,
        project,
        rate,
        over,
        Asked::default(),
    )
    .await
}

/// As [`check`], with the time a run may take as it is asked.
#[allow(clippy::too_many_arguments)]
pub async fn check_with<'a>(
    runner: &crate::sim::Runner,
    library: impl Into<Both<'a>>,
    sounds: &crate::sounds::Library,
    circuit: &Circuit,
    directory: &std::path::Path,
    project: &daudio_core::ProjectPath,
    rate: f64,
    over: Option<usize>,
    asked: Asked,
) -> Result<Vec<Held>, Vec<String>> {
    if let Some(problem) = asked.problem() {
        return Err(vec![problem]);
    }
    let within = asked.within.unwrap_or(HELD_WITHIN);
    let Both {
        whole: library,
        playing,
        cuts,
    } = library.into();
    let out = compile_cut(circuit, playing, rate, over, cuts)?;
    // The report's gain is against the input's own net.
    let port = circuit
        .ports
        .iter()
        .find(|port| port.name == out.input)
        .ok_or_else(|| vec!["the circuit has no input".to_owned()])?;
    let into = compile_at_cut(
        circuit,
        playing,
        rate,
        out.model.over,
        Some(&out.input),
        &port.net,
        cuts,
    )?;
    let analysis: daudio_core::analysis::Analysis = serde_json::from_value(serde_json::json!({
        "name": "live-check", "kind": "ac", "start": "20Hz", "stop": format!("{JUDGED_TO}Hz"),
        "points": 20, "limit": format!("{within}s"),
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
                to_10k = larger(to_10k, error);
            } else {
                to_20k = larger(to_20k, error);
            }
        }
        held.push(Held {
            control: reference,
            position,
            to_10k,
            to_20k,
            meets: larger(to_10k, to_20k) <= LIMIT,
        });
    }
    Ok(held)
}

/// The larger of two differences, and no number where either is none:
/// `f64::max` passes over what is not a number, so that a model that
/// gave no answer at all would be found to differ by nothing and to
/// meet every limit.
fn larger(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() {
        f64::NAN
    } else {
        one.max(other)
    }
}

/// The peak voltages of the sine a live model is held to ngspice with
/// unless the circuit moves them or whoever asks states others: small,
/// as a guitar gives, and hot. Ours, and a default: a guitar's because
/// nothing in a circuit says how large what goes into it is, unless its
/// input is said to be a pickup.
pub const LEVELS: [f64; 3] = [0.01, 0.1, 1.0];
/// A circuit bends a sine when this share of what comes out is
/// harmonics. Ours.
pub const BENDS: f64 = 0.01;
/// The most the levels are raised by for a circuit that does not bend
/// the largest, and lowered by for one that bends the smallest. Ours.
pub const RAISED: f64 = 100.0;
pub const LOWERED: f64 = 100.0;

/// The levels a circuit's model is judged and held to ngspice with, and
/// why they are those, in words. They are [`LEVELS`], moved tenfold at
/// a time, all three, to where the circuit starts to bend a [`TONE`]
/// sine ([`BENDS`]):
///
/// - raised until it bends the largest, [`RAISED`] times at most: a
///   volt is hot for a pedal and nothing to a line stage or a power
///   amplifier, whose clipping would be held to nothing at it;
/// - lowered until it does not bend the smallest, to a [`LOWERED`]th
///   at least: ten millivolts are already past what a stage with a
///   gain of some thousands gives cleanly, and it would be held
///   nowhere that it is clean. Not where the input is said to be a
///   pickup (`guitar`): a guitar gives what a guitar gives, and a pedal
///   that bends all of it is meant to.
///
/// A circuit with nothing that bends is left at [`LEVELS`].
///
/// That is what is assumed of a circuit whose input does not say how
/// large what goes into it is. One that does (`stated`: the port's
/// `level`, the largest its source gives as a peak voltage, and the
/// port's name) is held at that, a tenth and a hundredth of it, and
/// nothing is moved: a pedal driven far past where it clips and a
/// phono stage a few millivolts go into are each held where they are
/// used. The words say which of the two it was.
pub fn levels(model: &Compiled, guitar: bool, stated: Option<(f64, &str)>) -> ([f64; 3], String) {
    let Some((most, port)) = stated else {
        let (levels, said) = assumed(model, guitar);
        return (
            levels,
            format!(
                "{said} They are assumed: its input states no level (`level`, the largest its \
                 source gives)."
            ),
        );
    };
    // As they are written: a tenth of 0.3 is not 0.03 to a computer.
    let at = [0.01, 0.1, 1.0].map(|share: f64| {
        format!("{:.6e}", most * share)
            .parse::<f64>()
            .unwrap_or(most * share)
    });
    let volts = at
        .map(|level| daudio_core::results::eng(level, "V"))
        .join(", ");
    let mut said = format!(
        "The levels are {volts}, as stated: the largest the source of its input {port} gives \
         (its `level`), a tenth and a hundredth of it."
    );
    if !model.devices.is_empty() {
        let bends = |level: f64| sine_through(model, (level, None), model.rate).thd() >= BENDS;
        let percent = 100.0 * BENDS;
        if !bends(at[2]) {
            said.push_str(&format!(
                " The circuit does not bend the largest of them (less than {percent} % of what \
                 comes out is harmonics), so what it does when it clips is held to nothing, \
                 which is as its input is stated."
            ));
        } else if bends(at[0]) {
            said.push_str(
                " The circuit bends the smallest of them too, so it is held nowhere that it is \
                 clean, which is as its input is stated.",
            );
        }
    }
    said.push_str(" `--levels` states others for one check.");
    (at, said)
}

/// The levels of a circuit whose input states none.
fn assumed(model: &Compiled, guitar: bool) -> ([f64; 3], String) {
    // The usual levels times a power of ten, as they are written: a
    // hundredth of a volt times a tenth is not 0.001 in a computer's
    // arithmetic, and a level is said in every answer.
    let moved = |by: f64| {
        LEVELS.map(|level| {
            format!("{:.6e}", level * by)
                .parse::<f64>()
                .unwrap_or(level * by)
        })
    };
    let volts = |levels: [f64; 3]| {
        levels
            .map(|level| daudio_core::results::eng(level, "V"))
            .join(", ")
    };
    if model.devices.is_empty() {
        return (
            LEVELS,
            format!(
                "Nothing in it bends a signal, and the levels are the usual {}, a guitar's.",
                volts(LEVELS)
            ),
        );
    }
    let bends = |level: f64| sine_through(model, (level, None), model.rate).thd() >= BENDS;
    let percent = 100.0 * BENDS;
    let mut by = 1.0;
    if !bends(LEVELS[2]) {
        while by < RAISED {
            by *= 10.0;
            if bends(LEVELS[2] * by) {
                let at = moved(by);
                return (
                    at,
                    format!(
                        "The levels are {}, the usual ones (a guitar's, {}) raised to where \
                         the circuit bends the largest: less than {percent} % of what comes out \
                         of it for {} is harmonics.",
                        volts(at),
                        volts(LEVELS),
                        daudio_core::results::eng(at[2] / 10.0, "V"),
                    ),
                );
            }
        }
        let at = moved(by);
        return (
            at,
            format!(
                "The levels are {}, the usual ones (a guitar's, {}) raised {RAISED} times, the \
                 most they are raised, which is a limit of ours: the circuit does not bend the \
                 largest of them either (less than {percent} % of what comes out is harmonics), \
                 so what it does when it clips is held to nothing. `--levels` states others.",
                volts(at),
                volts(LEVELS),
            ),
        );
    }
    if guitar || !bends(LEVELS[0]) {
        return (
            LEVELS,
            format!(
                "The levels are the usual {}, a guitar's{}: the circuit bends the largest of \
                 them. `--levels` states others.",
                volts(LEVELS),
                if guitar {
                    ", which its input is said to be"
                } else {
                    ""
                },
            ),
        );
    }
    // Counted up and turned over, so that it stops where it is said
    // to: a tenth of a tenth is not a hundredth to a computer.
    let mut lowered = 1.0;
    while lowered < LOWERED {
        lowered *= 10.0;
        by = 1.0 / lowered;
        if !bends(LEVELS[0] * by) {
            let at = moved(by);
            return (
                at,
                format!(
                    "The levels are {}, the usual ones (a guitar's, {}) lowered to where the \
                     circuit does not bend the smallest: it bends {} already, and its input is \
                     not said to be a guitar's pickup. `--levels` states others.",
                    volts(at),
                    volts(LEVELS),
                    daudio_core::results::eng(at[0] * 10.0, "V"),
                ),
            );
        }
    }
    let at = moved(by);
    (
        at,
        format!(
            "The levels are {}, the usual ones (a guitar's, {}) lowered to a {LOWERED}th, the \
             most they are lowered, which is a limit of ours: the circuit bends the smallest \
             of them too. `--levels` states others.",
            volts(at),
            volts(LEVELS),
        ),
    )
}
/// The sine's frequency, in hertz, unless another is asked.
pub const TONE: f64 = 1000.0;

/// The order of the last harmonic of a sine that is compared: every one
/// from the second that lies in the band a model is judged in, up to
/// [`JUDGED_TO`]. It was the fifth whatever the sine, so that nothing a
/// circuit did to a 1 kHz sine above 5 kHz was held to anything, which
/// is where what folds back from above half the rate lands first.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn harmonics(tone: f64) -> usize {
    ((JUDGED_TO / tone).floor() as usize).max(2)
}

/// How far below the fundamental a harmonic may be and still be
/// compared, in decibels, unless another is asked. Ours, and no
/// circuit's: a hundredth of the fundamental, the share of harmonics at
/// which a circuit is said to bend a sine at all ([`BENDS`]). A
/// harmonic under it is given and not judged.
pub const FLOOR: f64 = -40.0;
/// The most the fundamental and a harmonic of a live model may differ
/// from ngspice's, in decibels, before it is said not to meet it.
/// Ours: the same figure as [`LIMIT`].
pub const BENT_LIMIT: f64 = 0.5;

/// ngspice's relative tolerance (`reltol`) for the run a model's
/// bending is held to, and for the run that is made beside it to see
/// how far ngspice is from itself. Ours. At its usual thousandth
/// ngspice chooses steps under which a harmonic 22 dB below the
/// fundamental of a circuit with eight valves and an output transformer
/// was 1.0 dB from what it settles to as the tolerance is tightened
/// (and 0.05 dB at this one): a model was held to an answer that was
/// further out than the limit it was held by.
pub const HELD_AT: f64 = 1e-5;
pub const ASKED_AGAIN_AT: f64 = 1e-4;
/// How near each other ngspice's two answers for the fundamental or a
/// harmonic are to be, in decibels, for a model to be judged by it. A
/// harmonic they differ more on is one ngspice has not settled: it is
/// given, with how far apart they are, and not judged. Ours: a fifth of
/// [`BENT_LIMIT`].
pub const AGREES: f64 = 0.1;

/// How long a holding to ngspice, and each run of ngspice in it, may
/// take unless another time is asked, in seconds. Ours, and no
/// circuit's: how long a run takes is the circuit's and the
/// computer's, and whoever asks may give it longer.
pub const HELD_WITHIN: f64 = 1800.0;

/// What a holding to ngspice is asked otherwise than as usual: nothing,
/// for the usual.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Asked {
    /// The sine's frequency, in hertz: [`TONE`] unless said.
    pub tone: Option<f64>,
    /// The sine's three peak voltages: the ones the circuit is compiled
    /// with ([`levels`]) unless said.
    pub levels: Option<[f64; 3]>,
    /// How far below the fundamental a harmonic is still compared, in
    /// decibels and negative: [`FLOOR`] unless said.
    pub floor: Option<f64>,
    /// How long each run of ngspice may take, in seconds:
    /// [`HELD_WITHIN`] unless said.
    pub within: Option<f64>,
}

impl Asked {
    /// What is wrong with what is asked, if anything.
    pub fn problem(&self) -> Option<String> {
        if let Some(tone) = self.tone
            && !(tone.is_finite() && tone >= 20.0 && 2.0 * tone <= JUDGED_TO)
        {
            return Some(format!(
                "a model is held with a sine from 20 Hz to {} Hz, whose second harmonic is \
                 in the band it is judged in, not one of {tone} Hz",
                JUDGED_TO / 2.0
            ));
        }
        if let Some(levels) = self.levels
            && !levels.iter().all(|level| level.is_finite() && *level > 0.0)
        {
            return Some(
                "the levels a model is held at are three voltages above nothing".to_owned(),
            );
        }
        if let Some(levels) = self.levels
            && !(levels[0] < levels[1] && levels[1] < levels[2])
        {
            return Some(
                "the levels a model is held at are three, from the smallest to the largest"
                    .to_owned(),
            );
        }
        if let Some(floor) = self.floor
            && !(floor.is_finite() && (-200.0..0.0).contains(&floor))
        {
            return Some(format!(
                "the floor is how many decibels below the fundamental a harmonic is still \
                 compared, from 0 to 200, and {} is not that",
                -floor
            ));
        }
        if let Some(within) = self.within
            && !(within.is_finite() && within > 0.0)
        {
            return Some("the time a holding may take is more than nothing".to_owned());
        }
        None
    }
}

/// A live model's bending of a sine against ngspice's, at one level.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bent {
    /// The source's peak voltage.
    pub level: f64,
    /// The control that was turned for it, and to where; none where the
    /// circuit is as it stands.
    pub control: String,
    pub position: f64,
    /// How far the fundamental is from ngspice's, in decibels.
    pub fundamental: f64,
    /// The largest difference of a harmonic that is judged, in
    /// decibels; nothing where none is.
    pub harmonics: f64,
    /// The fundamental that comes out, in volts peak: ngspice's, and
    /// the live model's.
    pub out_ngspice: f64,
    pub out_live: f64,
    /// Each harmonic from the second on, in decibels below its own
    /// fundamental: ngspice's, and the live model's.
    pub ngspice: Vec<f64>,
    pub live: Vec<f64>,
    /// How far ngspice's two answers are from each other, in decibels:
    /// for the fundamental, and for each harmonic.
    pub own: f64,
    pub apart: Vec<f64>,
    /// Whether each harmonic is judged: it is above the floor, and
    /// ngspice's two answers for it are within [`AGREES`].
    pub judged: Vec<bool>,
    /// How many harmonics above the floor are not judged because
    /// ngspice's two answers for them are further apart than that.
    pub unsettled: usize,
    /// The floor that was used, in decibels.
    pub floor: f64,
    /// The distortion ngspice finds, and the live model, as shares.
    pub thd_ngspice: f64,
    pub thd_live: f64,
    /// How large the difference of the two waveforms is against
    /// ngspice's own, in decibels.
    pub wave: f64,
    /// Whether the fundamental and the harmonics are within
    /// [`BENT_LIMIT`] and ngspice's two answers within [`AGREES`] for
    /// the fundamental and for every harmonic above the floor: where
    /// ngspice has not settled the model is held to nothing, and a sine
    /// with such a harmonic is not said to meet the limit for the ones
    /// that were judged.
    pub meets: bool,
    /// Why it does not meet, in a few words; nothing where it does.
    pub why: String,
    /// Where it is over the limit: the same sine through the model at
    /// each stepping that is offered beyond the one it was held at,
    /// against the same answers of ngspice. Nothing where it is within
    /// the limit, or was held at the most there is.
    pub more: Vec<More>,
}

/// A sine that was over the limit, through the model stepping more
/// often.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct More {
    /// How many times a sample it stepped.
    pub over: usize,
    /// How far the fundamental is from ngspice's, and the harmonic that
    /// is judged and furthest, in decibels.
    pub fundamental: f64,
    pub harmonics: f64,
    /// Whether both are within [`BENT_LIMIT`].
    pub within: bool,
}

impl Bent {
    /// Where no stepping that is offered brings it within the limit:
    /// the stepping at which it is nearest, and how far its fundamental
    /// and its harmonics are there. Nothing where it is within the
    /// limit at the stepping it was held at or at one beyond, and
    /// nothing where a stepping beyond was not played: what was not
    /// tried is not said to be outside.
    #[must_use]
    pub fn outside(&self, held_at: usize) -> Option<More> {
        let all = daudio_live::OVER
            .iter()
            .filter(|over| **over > held_at)
            .all(|over| self.more.iter().any(|more| more.over == *over));
        if self.why != "over the limit" || !all || self.more.iter().any(|more| more.within) {
            return None;
        }
        let far = |one: &More| larger(one.fundamental, one.harmonics);
        std::iter::once(More {
            over: held_at,
            fundamental: self.fundamental,
            harmonics: self.harmonics,
            within: false,
        })
        .chain(self.more.iter().cloned())
        .min_by(|a, b| far(a).total_cmp(&far(b)))
    }
}

/// Holds what a live model does to a sine to what ngspice does to it:
/// a 1 kHz sine at three levels with the circuit as it stands, and at
/// the middle level with each control at each end. ngspice is run at
/// eight times the rate and brought down to it, so that both are
/// without what lies above half the rate; and it is run twice, at two
/// tolerances ([`HELD_AT`], [`ASKED_AGAIN_AT`]), so that the model is
/// judged only by what ngspice agrees with itself on.
#[allow(clippy::too_many_arguments)]
pub async fn bent<'a>(
    runner: &crate::sim::Runner,
    library: impl Into<Both<'a>>,
    sounds: &crate::sounds::Library,
    circuit: &Circuit,
    directory: &std::path::Path,
    project: &daudio_core::ProjectPath,
    rate: f64,
    over: Option<usize>,
) -> Result<Vec<Bent>, Vec<String>> {
    bent_with(
        runner,
        library,
        sounds,
        circuit,
        directory,
        project,
        rate,
        over,
        Asked::default(),
    )
    .await
}

/// As [`bent`], with what is asked otherwise than as usual: the sine's
/// frequency, its levels, the floor, the time a run may take.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub async fn bent_with<'a>(
    runner: &crate::sim::Runner,
    library: impl Into<Both<'a>>,
    sounds: &crate::sounds::Library,
    circuit: &Circuit,
    directory: &std::path::Path,
    project: &daudio_core::ProjectPath,
    rate: f64,
    over: Option<usize>,
    asked: Asked,
) -> Result<Vec<Bent>, Vec<String>> {
    if let Some(problem) = asked.problem() {
        return Err(vec![problem]);
    }
    let tone = asked.tone.unwrap_or(TONE);
    let floor = asked.floor.unwrap_or(FLOOR);
    let within = asked.within.unwrap_or(HELD_WITHIN);
    let Both {
        whole: library,
        playing,
        cuts,
    } = library.into();
    let out = compile_cut(circuit, playing, rate, over, cuts)?;
    let levels = asked.levels.unwrap_or(out.levels);
    let mut places: Vec<(f64, usize, String, f64)> = levels
        .iter()
        .map(|level| (*level, usize::MAX, String::new(), 0.0))
        .collect();
    for (index, control) in out.controls.iter().enumerate() {
        let ends: Vec<f64> = if control.positions == ["rotation"] {
            vec![0.0, 1.0]
        } else {
            #[allow(clippy::cast_precision_loss)]
            (0..control.positions.len()).map(|at| at as f64).collect()
        };
        for end in ends {
            if (end - control.at).abs() > 1e-9 {
                places.push((levels[1], index, control.reference.clone(), end));
            }
        }
    }
    // Sixty cycles of the sine, and 60 ms at least: the last third is
    // measured, so a low sine is given as many cycles as a high one.
    let seconds = (60.0 / tone).max(0.06);
    let orders = harmonics(tone);
    let mut found = Vec::new();
    // The model at each stepping that is offered beyond this one, made
    // when a sine is first over the limit: a circuit that meets it is
    // not compiled again for nothing.
    let mut oftener: Option<Vec<(usize, daudio_live::Compiled)>> = None;
    for (level, index, reference, position) in places {
        let mut turned = circuit.clone();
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
        }
        // The sine through a model with the control so, and what its
        // filters hold it back by taken off.
        let through = |model: &daudio_live::Compiled| -> Vec<f64> {
            let mut runtime = daudio_live::Runtime::new(model.clone());
            if index != usize::MAX {
                runtime.set(index, position);
                runtime.settle();
            }
            let delay = runtime.delay();
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            let input: Vec<f64> = (0..(seconds * rate) as usize + delay)
                .map(|n| level * (std::f64::consts::TAU * tone * n as f64 / rate).sin())
                .collect();
            let mut ours = vec![0.0; input.len()];
            runtime.process(&input, &mut ours);
            ours.split_off(delay)
        };
        // ngspice's answer at a tolerance, brought down to the rate.
        let ngspice = |reltol: f64, turned: Circuit| {
            let output = out.output.clone();
            async move {
                let analysis: daudio_core::analysis::Analysis =
                    serde_json::from_value(serde_json::json!({
                        "name": "live-bent", "kind": "tran", "output": output,
                        "signal": {
                            "kind": "sine", "frequency": format!("{tone}Hz"),
                            "amplitude": format!("{level}V"),
                        },
                        "time": format!("{seconds}s"), "rate": format!("{}Hz", rate * 8.0),
                        "reltol": reltol, "limit": format!("{within}s"),
                    }))
                    .map_err(|error| vec![error.to_string()])?;
                let report = crate::sim::analyses::run_on(
                    runner, library, sounds, turned, directory, project, &analysis,
                )
                .await
                .map_err(|error| vec![error.to_string()])?;
                report
                    .table("waveforms")
                    .and_then(|table| table.columns.get(2))
                    .map(|column| daudio_dsp::resample::to_rate(&column.values, rate * 8.0, rate))
                    .ok_or_else(|| vec!["the run gave no waveform".to_owned()])
            }
        };
        // The two at once: each is a process of its own, and the
        // runner lets no more run together than it has room for.
        let (theirs, again) = tokio::join!(
            ngspice(HELD_AT, turned.clone()),
            ngspice(ASKED_AGAIN_AT, turned)
        );
        let (theirs, again) = (theirs?, again?);
        let played = through(&out.model);
        let ours = &played[..];
        let count = ours.len().min(theirs.len()).min(again.len());
        let window = daudio_dsp::tone::whole_cycles(rate, tone, count / 3);
        if window == 0 {
            return Err(vec!["the run is too short to measure".to_owned()]);
        }
        let (ours, theirs, again) = (
            &ours[count - window..count],
            &theirs[count - window..count],
            &again[count - window..count],
        );
        let of_ours = daudio_dsp::tone::harmonics(ours, rate, tone, orders);
        let of_theirs = daudio_dsp::tone::harmonics(theirs, rate, tone, orders);
        let of_again = daudio_dsp::tone::harmonics(again, rate, tone, orders);
        let decibels = |a: f64, b: f64| 20.0 * (a / b).log10();
        let fundamental = decibels(of_ours.fundamental, of_theirs.fundamental).abs();
        let own = decibels(of_again.fundamental, of_theirs.fundamental).abs();
        let apart: Vec<f64> = of_again
            .harmonics
            .iter()
            .zip(&of_theirs.harmonics)
            .map(|(again, theirs)| decibels(*again, *theirs).abs())
            .collect();
        let above: Vec<bool> = of_theirs
            .harmonics
            .iter()
            .map(|theirs| decibels(*theirs, of_theirs.fundamental) > floor)
            .collect();
        // What is no number agrees with nothing.
        let judged: Vec<bool> = above
            .iter()
            .zip(&apart)
            .map(|(above, apart)| *above && *apart <= AGREES)
            .collect();
        // How far the harmonics that are judged are from ngspice's.
        let furthest = |of_ours: &daudio_dsp::tone::Harmonics| {
            of_ours
                .harmonics
                .iter()
                .zip(&of_theirs.harmonics)
                .zip(&judged)
                .filter(|(_, judged)| **judged)
                .map(|((ours, theirs), _)| decibels(*ours, *theirs).abs())
                .fold(0.0_f64, larger)
        };
        let harmonics = furthest(&of_ours);
        #[allow(clippy::cast_precision_loss)]
        let mean = theirs.iter().sum::<f64>() / window as f64;
        let (mut differ, mut whole) = (0.0, 0.0);
        for (a, b) in ours.iter().zip(theirs) {
            differ += (a - b) * (a - b);
            whole += (b - mean) * (b - mean);
        }
        let unsettled = above
            .iter()
            .zip(&judged)
            .filter(|(above, judged)| **above && !**judged)
            .count();
        let inside = |fundamental: f64, harmonics: f64| {
            fundamental.is_finite()
                && harmonics.is_finite()
                && fundamental <= BENT_LIMIT
                && harmonics <= BENT_LIMIT
        };
        let within = inside(fundamental, harmonics);
        // Over the limit, it is played at each stepping beyond this
        // one against the same answers of ngspice, so that what is said
        // of it is of every stepping there is and not of this one.
        let mut more = Vec::new();
        if !within {
            if oftener.is_none() {
                let mut models = Vec::new();
                // A stepping the circuit is not compiled at, as with
                // cuts found for another, is not played, and nothing
                // is then said of every stepping ([`Bent::outside`]).
                for over in daudio_live::OVER {
                    if over > out.model.over
                        && let Ok(more) = compile_cut(circuit, playing, rate, Some(over), cuts)
                    {
                        models.push((over, more.model));
                    }
                }
                oftener = Some(models);
            }
            for (over, model) in oftener.iter().flatten() {
                let played = through(model);
                let at = played.len().min(count);
                let of_ours = daudio_dsp::tone::harmonics(
                    &played[at.saturating_sub(window)..at],
                    rate,
                    tone,
                    orders,
                );
                let fundamental = decibels(of_ours.fundamental, of_theirs.fundamental).abs();
                let harmonics = furthest(&of_ours);
                more.push(More {
                    over: *over,
                    fundamental,
                    harmonics,
                    within: inside(fundamental, harmonics),
                });
            }
        }
        let settled = own <= AGREES && unsettled == 0;
        let why = if !within {
            "over the limit".to_owned()
        } else if own.is_nan() || own > AGREES {
            "ngspice has not settled on its fundamental".to_owned()
        } else if unsettled > 0 {
            format!(
                "ngspice has not settled on {unsettled} of its harmonics, and what was judged \
                 is within the limit"
            )
        } else {
            String::new()
        };
        found.push(Bent {
            level,
            control: reference,
            position,
            fundamental,
            harmonics,
            out_ngspice: of_theirs.fundamental,
            out_live: of_ours.fundamental,
            ngspice: of_theirs
                .harmonics
                .iter()
                .map(|one| decibels(*one, of_theirs.fundamental))
                .collect(),
            live: of_ours
                .harmonics
                .iter()
                .map(|one| decibels(*one, of_ours.fundamental))
                .collect(),
            own,
            unsettled,
            apart,
            judged,
            floor,
            thd_ngspice: of_theirs.thd(),
            thd_live: of_ours.thd(),
            wave: 10.0 * (differ / whole).log10(),
            meets: within && settled,
            why,
            more,
        });
    }
    Ok(found)
}

/// The most of a signal that is gone round, in seconds.
pub const MOST: f64 = 30.0;

/// What goes into a live model: the source's voltage, a sample at a
/// time, at its own rate.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub volts: Vec<f64>,
    pub rate: f64,
    /// The voltage that is full scale going in: the largest of a
    /// signal that goes round, and what a sound input's full scale
    /// stands for.
    pub into: f64,
    /// The voltage that is full scale going out ([`full_scale`]): until
    /// the circuit is compiled, four times what goes in.
    pub scale: f64,
    pub said: String,
    /// A sound input goes in, and `volts` only stands for it where a
    /// block is timed before sound starts.
    pub listen: Option<Listen>,
}

/// A sound input that goes into a live model.
#[derive(Debug, Clone, PartialEq)]
pub struct Listen {
    /// The volts a full-scale sample of it stands for.
    pub full_scale: f64,
    /// Nobody said that: it is what is assumed.
    pub assumed: bool,
    /// Which channel, from 1.
    pub channel: u32,
    /// A part of the name of the input, for the native engine.
    pub device: Option<String>,
}

/// How many times the largest that goes in full scale going out is at
/// least, so that a circuit with a little gain has room. Ours.
pub const ROOM: f64 = 4.0;

/// The voltage that is full scale going out of a model, for a signal
/// whose largest going in is `into`: the largest the circuit gives for
/// a [`TONE`] sine that large, with its controls as they stand and with
/// each at each end, set just under the limiter's ceiling; and [`ROOM`]
/// times what goes in where the circuit gives less. So an amplifier
/// that makes forty volts of a tenth of one is heard as it is, and not
/// as the limiter leaves it, and a circuit that loses level is as much
/// quieter as it is. The rule is ours: a sound that is larger at
/// another frequency, or with two controls turned at once, is still
/// the limiter's to hold.
pub fn full_scale(model: &Compiled, controls: &[Turned], into: f64) -> f64 {
    let key = netlist::hash_of(&format!(
        "{:?} {:?} {into}",
        model.to_bytes(),
        controls
            .iter()
            .map(|control| (control.positions.len(), control.at))
            .collect::<Vec<_>>()
    ));
    if let Some(found) = remembered(&SCALES, &key) {
        return found;
    }
    let found = full_scale_anew(model, controls, into);
    remember(&SCALES, key, found);
    found
}

fn full_scale_anew(model: &Compiled, controls: &[Turned], into: f64) -> f64 {
    let least = ROOM * into;
    let ends = settings(controls, LEVELS)
        .into_iter()
        .filter_map(|(_, turned)| turned);
    let all: Vec<Option<(usize, f64)>> = std::iter::once(None).chain(ends.map(Some)).collect();
    let largest = side_by_side(&all, |turned| {
        let mut runtime = daudio_live::Runtime::new(model.clone());
        if let Some((control, position)) = *turned {
            runtime.set(control, position);
            runtime.settle();
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let input: Vec<f64> = (0..(SCALED_FOR * model.rate) as usize + runtime.delay())
            .map(|n| into * (std::f64::consts::TAU * TONE * n as f64 / model.rate).sin())
            .collect();
        let mut output = vec![0.0; input.len()];
        runtime.process(&input, &mut output);
        output
            .iter()
            .filter(|volt| volt.is_finite())
            .fold(0.0_f64, |most, volt| most.max(volt.abs()))
    });
    let most = largest.into_iter().fold(0.0_f64, f64::max);
    // A hair under the ceiling, so that rounding does not put the
    // largest sample a bit of a number over it.
    (most / (daudio_live::ends::CEILING * (1.0 - 1e-9))).max(least)
}

/// How long the sine is played that full scale is taken from, in
/// seconds: ten cycles.
const SCALED_FOR: f64 = 0.01;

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
    if let Some(input) = &asked.input {
        use daudio_core::circuit::{LOAD_KINDS, SOURCE_KINDS};
        // What is modelled between the input and the circuit, and what
        // the circuit drives, as a run is given them.
        for (said, end, kinds) in [
            ("driver", &input.driver, &SOURCE_KINDS[..]),
            ("load", &input.load, &LOAD_KINDS[..]),
        ] {
            let Some(end) = end else {
                continue;
            };
            if !kinds.contains(&end.kind.as_str()) {
                return Err(one(format!(
                    "the input's `{said}` is of kind `{}`; there are {}",
                    end.kind,
                    kinds.join(", ")
                )));
            }
            let kind = if said == "driver" { "input" } else { "output" };
            let port = circuit
                .ports
                .iter_mut()
                .find(|port| port.kind == kind)
                .ok_or_else(|| one(format!("the circuit has no {kind} to give a {said}")))?;
            if said == "driver" {
                port.source = Some(end.clone());
            } else {
                port.load = Some(end.clone());
            }
        }
        let full_scale = volts_of(&input.full_scale, daudio_core::live::ASSUMED)?;
        if let Some(problem) = rate_problem(rate) {
            return Err(one(format!("the sound input: {problem}")));
        }
        let mut said = asked.said();
        if input.full_scale.is_none() {
            said.push_str(&format!(
                " (its full scale is taken to be {} V: nobody said what the interface's is)",
                daudio_core::live::ASSUMED
            ));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let stand_in = daudio_dsp::signal::sine(220.0, 0.1 * full_scale, rate, rate as usize);
        return Ok(Source {
            volts: stand_in,
            rate,
            // The same room as a signal has: four times the largest
            // that can go in.
            into: full_scale,
            scale: ROOM * full_scale,
            said,
            listen: Some(Listen {
                full_scale,
                assumed: input.full_scale.is_none(),
                channel: input.channel.unwrap_or(1),
                device: input.device.clone(),
            }),
        });
    }
    let (volts, rate, said): (Vec<f64>, f64, String) = match asked.signal.as_ref() {
        Some(Signal::Generator(generated)) => {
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
        Some(Signal::Clip { file, full_scale }) => {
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
        Some(Signal::Sound { name, full_scale }) => {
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
                "live play takes the generator, a sound of the library, a clip or this \
                 computer's sound input"
                    .to_owned(),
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
    if let Some(problem) = rate_problem(rate) {
        return Err(one(format!("{said}: {problem}")));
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
    let into = peak.max(0.25e-3);
    Ok(Source {
        into,
        scale: ROOM * into,
        volts,
        rate,
        said,
        listen: None,
    })
}

/// What a check found, in a sentence or two.
pub fn held_said(held: &[Held], rate: f64) -> String {
    let worst = |of: fn(&Held) -> f64| held.iter().map(of).fold(0.0, larger);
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
            " It meets the limit of {LIMIT} dB to 20 kHz, which is ours, everywhere."
        ));
    } else {
        said.push_str(&format!(
            " It does not meet the limit of {LIMIT} dB to 20 kHz, which is ours, with {}.",
            over.join(", ")
        ));
    }
    said
}

/// `once`, `twice`, `4 times`.
pub fn times(over: usize) -> String {
    match over {
        1 => "once".to_owned(),
        2 => "twice".to_owned(),
        n => format!("{n} times"),
    }
}

/// How a setting of a sine is named: its level, and the control that
/// was turned for it.
fn setting_said(one: &Bent) -> String {
    if one.control.is_empty() {
        format!("{} V", one.level)
    } else {
        format!("{} V and {} at {}", one.level, one.control, one.position)
    }
}

/// The sines that no stepping that is offered brings within the limit,
/// in a line: which, and how far the nearest is. Nothing where there
/// is none. It is what the pane says beside what plays.
#[must_use]
pub fn bent_outside(bent: &[Bent], over: usize) -> Option<String> {
    let outside: Vec<String> = bent
        .iter()
        .filter_map(|one| {
            one.outside(over).map(|nearest| {
                format!(
                    "{} ({:.2} dB at best, stepping {})",
                    setting_said(one),
                    larger(nearest.fundamental, nearest.harmonics),
                    times(nearest.over)
                )
            })
        })
        .collect();
    (!outside.is_empty()).then(|| {
        format!(
            "Outside the limit of {BENT_LIMIT} dB at every stepping there is, with {}: Render with \
             ngspice is the exact one.",
            outside.join(", ")
        )
    })
}

/// The same in brief, for where there is little room: the one that is
/// furthest at its best, and how many more there are. The list is
/// [`bent_outside`]'s.
#[must_use]
pub fn bent_outside_short(bent: &[Bent], over: usize) -> Option<String> {
    let far = |one: &More| larger(one.fundamental, one.harmonics);
    let outside: Vec<(&Bent, More)> = bent
        .iter()
        .filter_map(|one| one.outside(over).map(|nearest| (one, nearest)))
        .collect();
    let (worst, nearest) = outside
        .iter()
        .max_by(|a, b| far(&a.1).total_cmp(&far(&b.1)))?;
    let more = outside.len() - 1;
    Some(format!(
        "Outside {BENT_LIMIT} dB at every stepping: {:.2} dB at best at {}{}. Render with \
         ngspice is the exact one.",
        far(nearest),
        setting_said(worst),
        match more {
            0 => String::new(),
            1 => ", and 1 more setting".to_owned(),
            more => format!(", and {more} more settings"),
        }
    ))
}

/// What is said of sines that are over the limit at the stepping they
/// were held at: what stepping more often brings within it, and what
/// no stepping does.
fn bent_beyond(bent: &[Bent], stepping: usize) -> String {
    let over: Vec<&Bent> = bent
        .iter()
        .filter(|one| one.why == "over the limit")
        .collect();
    let mut said = String::new();
    // What stepping more often does for them, at each stepping beyond.
    for more in daudio_live::OVER {
        let within = over
            .iter()
            .filter(|one| {
                one.more
                    .iter()
                    .any(|other| other.over == more && other.within)
            })
            .count();
        if more > stepping && within > 0 {
            said.push_str(&format!(
                " Stepping {} a sample (`--over {more}`), {} within it{}.",
                times(more),
                match (within == over.len(), within) {
                    (true, 1) => "it is".to_owned(),
                    (true, 2) => "both are".to_owned(),
                    (true, _) => format!("all {within} are"),
                    (false, 1) => format!("1 of those {} is", over.len()),
                    (false, _) => format!("{within} of those {} are", over.len()),
                },
                if within == over.len() {
                    ": hold it again there"
                } else {
                    ""
                }
            ));
        }
    }
    if let Some(outside) = bent_outside(bent, stepping) {
        said.push_str(&format!(
            " {outside} Live play is not to be taken for the circuit there, however often it \
             steps: a `render` of it, which is what the pane's Render with ngspice plays, is \
             ngspice's own answer."
        ));
    }
    said
}

/// What the model does to a sine against ngspice, in a sentence or
/// two: `tone` is the sine's frequency.
pub fn bent_said(bent: &[Bent], tone: f64, over: usize) -> String {
    let stepping = over;
    let worst = |of: fn(&Bent) -> f64| bent.iter().map(of).fold(0.0, larger);
    let over: Vec<String> = bent
        .iter()
        .filter(|one| !one.meets)
        .map(setting_said)
        .collect();
    // The levels it was held at, as the circuit stands.
    let levels = bent
        .iter()
        .filter(|one| one.control.is_empty())
        .map(|one| format!("{} V", one.level))
        .collect::<Vec<_>>()
        .join(", ");
    let floor = bent.first().map_or(FLOOR, |one| one.floor);
    let mut said = format!(
        "A {tone} Hz sine of {levels} peak comes out with its fundamental within {:.2} dB of \
         ngspice's and its harmonics up to {JUDGED_TO} Hz within {:.2} dB, of those less than \
         {} dB below the fundamental, over {} setting{}. ngspice was run with `reltol` at \
         {HELD_AT:e}, and again at {ASKED_AGAIN_AT:e} to see how far it is from itself.",
        worst(|one| one.fundamental),
        worst(|one| one.harmonics),
        -floor,
        bent.len(),
        if bent.len() == 1 { "" } else { "s" },
    );
    let unsettled: usize = bent.iter().map(|one| one.unsettled).sum();
    if unsettled > 0 {
        let most = bent
            .iter()
            .flat_map(|one| {
                one.apart
                    .iter()
                    .zip(&one.ngspice)
                    .zip(&one.judged)
                    .filter(|((_, level), judged)| !**judged && **level > one.floor)
                    .map(|((apart, _), _)| *apart)
            })
            .fold(0.0, larger);
        said.push_str(&format!(
            " {unsettled} harmonic{} above that floor {} given and not judged: ngspice's two \
             answers for {} are more than {AGREES} dB apart, as much as {most:.2} dB, so the \
             model is held to nothing there, and a sine with such a harmonic is not said to \
             meet the limit.",
            if unsettled == 1 { "" } else { "s" },
            if unsettled == 1 { "is" } else { "are" },
            if unsettled == 1 { "it" } else { "them" },
        ));
    }
    let own = worst(|one| one.own);
    if own.is_nan() || own > AGREES {
        said.push_str(&format!(
            " ngspice's two answers for the fundamental are {own:.2} dB apart, more than the \
             {AGREES} dB within which it is taken to have settled: a sine it has not settled \
             holds the model to nothing, and is said not to meet the limit."
        ));
    }
    if over.is_empty() {
        said.push_str(&format!(
            " It meets the limit of {BENT_LIMIT} dB, which is ours, everywhere."
        ));
    } else {
        let beyond = bent.iter().any(|one| one.why == "over the limit");
        said.push_str(&format!(
            " It {} the limit of {BENT_LIMIT} dB, which is ours, with {}.",
            if beyond {
                "does not meet"
            } else {
                "is not said to meet"
            },
            over.join(", ")
        ));
        if beyond {
            said.push_str(&bent_beyond(bent, stepping));
        }
    }
    said
}

/// Why nothing was made to be played live, and whether it is that no
/// live model can be made of the circuit: whoever asked may then play
/// ngspice's render in its place, which nothing else that is wrong is a
/// reason for.
#[derive(Debug)]
pub(crate) struct Unmade {
    pub problems: Vec<String>,
    pub no_model: bool,
}

impl From<Vec<String>> for Unmade {
    fn from(problems: Vec<String>) -> Self {
        Self {
            problems,
            no_model: false,
        }
    }
}

/// A project's circuit as it is tried, made ready for what is asked,
/// with the samples that go in and the catalogue's parts.
fn readied(
    shared: &crate::Shared,
    project: &daudio_core::ProjectPath,
    file: &std::path::Path,
    asked: &daudio_core::live::Asked,
    rate: f64,
    forced: bool,
) -> Result<(Ready, Source, Vec<Part>), Unmade> {
    let library = shared.library().map_err(|problem| vec![problem])?;
    let sounds = shared.sounds().map_err(|problem| vec![problem])?;
    let (_, circuit) = crate::circuits::read(file)
        .map_err(|error| vec![format!("the circuit cannot be read: {error}")])?;
    let mut circuit = shared.tried(project, &circuit);
    let directory = file.parent().unwrap_or(file);
    let source = source(asked, directory, &sounds, &mut circuit, rate, forced)?;
    let parts = {
        let database = shared.database.lock().expect("database lock");
        crate::parts::all(&database).map_err(|error| vec![error.to_string()])?
    };
    let ready = ready(&circuit, &library, &parts);
    Ok((ready, source, parts))
}

/// Where the controls of a project's circuit stand as it is tried, for
/// what is asked ([`Stand`]): what [`made`] would make a model of, and
/// no model made.
pub(crate) fn stands(
    shared: &crate::Shared,
    project: &daudio_core::ProjectPath,
    file: &std::path::Path,
    asked: &daudio_core::live::Asked,
    rate: f64,
    forced: bool,
) -> Option<Stand> {
    let (ready, source, _) = readied(shared, project, file, asked, rate, forced).ok()?;
    let accepted = shared
        .splits
        .lock()
        .expect("splits lock")
        .get(project)
        .cloned();
    stand(
        &ready.circuit,
        &ready.playing,
        source.rate,
        asked.over,
        accepted.as_ref(),
    )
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
) -> Result<(Live, Source), Unmade> {
    let no_model = |problems: Vec<String>| Unmade {
        problems,
        no_model: true,
    };
    let (ready, source, parts) = readied(shared, project, file, asked, rate, forced)?;
    let mut live = compile_stepping(&ready.circuit, &ready.playing, source.rate, asked.over)
        .map_err(no_model)?;
    // Split, where cuts were held to ngspice for this very model.
    let accepted = shared
        .splits
        .lock()
        .expect("splits lock")
        .get(project)
        .cloned();
    if let Some(accepted) = accepted
        && accepted.shape == live.shape
        && accepted.over == live.model.over
    {
        live = compile_cut(
            &ready.circuit,
            &ready.playing,
            source.rate,
            Some(accepted.over),
            &accepted.cuts,
        )?;
    }
    told(&mut live, &ready, &parts);
    let mut source = source;
    source.scale = full_scale(&live.model, &live.controls, source.into);
    Ok((live, source))
}

/// Writes what was recorded as two clips of the project: what went in
/// and what came out, each of full scale as it was played. `bytes` is
/// frames of two numbers of 32 bits. The clips are `NAME-in.wav` and
/// `NAME-out.wav`, or `live-N` for the first N that is free.
pub fn keep(
    directory: &std::path::Path,
    name: Option<&str>,
    bytes: &[u8],
    rate: f64,
    full_scale: (f64, f64),
) -> Result<(Vec<String>, String), String> {
    use daudio_dsp::wav::{Format, Wav, write};
    let (frames, _) = bytes.as_chunks::<8>();
    if frames.is_empty() {
        return Err("nothing was recorded: there is nothing to keep".to_owned());
    }
    let side = |which: usize| -> Vec<f32> {
        frames
            .iter()
            .map(|frame| {
                let four = [
                    frame[4 * which],
                    frame[4 * which + 1],
                    frame[4 * which + 2],
                    frame[4 * which + 3],
                ];
                let sample = f32::from_le_bytes(four);
                if sample.is_finite() { sample } else { 0.0 }
            })
            .collect()
    };
    let audio = directory.join("audio");
    let name = match name {
        Some(name) if daudio_core::live::clip_name(name) => name.to_owned(),
        Some(name) => return Err(format!("`{name}` is not a name for clips")),
        None => (1..)
            .map(|n| format!("live-{n}"))
            .find(|name| {
                !audio.join(format!("{name}-in.wav")).exists()
                    && !audio.join(format!("{name}-out.wav")).exists()
            })
            .unwrap_or_default(),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = rate.round() as u32;
    let mut files = Vec::new();
    for (which, end) in ["in", "out"].into_iter().enumerate() {
        let wav = Wav {
            rate: at,
            channels: vec![side(which)],
        };
        files.push(crate::audio::put_clip(
            directory,
            format!("{name}-{end}.wav"),
            &write(&wav, Format::Float32),
        )?);
    }
    #[allow(clippy::cast_precision_loss)]
    let seconds = frames.len() as f64 / rate.max(1.0);
    let said = format!(
        "kept {seconds:.1} s as audio/{} (what went in; full scale is {}) and audio/{} (what \
         came out, after the limiter; full scale is {})",
        files[0],
        daudio_core::results::eng(full_scale.0, "V"),
        files[1],
        daudio_core::results::eng(full_scale.1, "V"),
    );
    Ok((files, said))
}

#[cfg(test)]
mod tests {
    use super::larger;

    /// A sine as a check leaves it: over the limit by `far` at the
    /// eight steps it was held at, and by `best` at sixteen.
    fn over(level: f64, control: &str, position: f64, far: f64, best: f64) -> super::Bent {
        super::Bent {
            level,
            control: control.to_owned(),
            position,
            fundamental: 0.1,
            harmonics: far,
            out_ngspice: 1.0,
            out_live: 1.0,
            ngspice: Vec::new(),
            live: Vec::new(),
            own: 0.0,
            apart: Vec::new(),
            judged: Vec::new(),
            unsettled: 0,
            floor: -100.0,
            thd_ngspice: 0.0,
            thd_live: 0.0,
            wave: 0.0,
            meets: best <= super::BENT_LIMIT,
            why: if far > super::BENT_LIMIT {
                "over the limit".to_owned()
            } else {
                String::new()
            },
            more: if far > super::BENT_LIMIT {
                vec![super::More {
                    over: 16,
                    fundamental: 0.05,
                    harmonics: best,
                    within: best <= super::BENT_LIMIT,
                }]
            } else {
                Vec::new()
            },
        }
    }

    /// The line for where there is little room names the setting that
    /// is furthest at its best and counts the others; the list names
    /// each. Neither says anything where sixteen steps bring every sine
    /// within the limit.
    #[test]
    fn what_is_outside_at_every_stepping_is_said_in_brief_by_the_furthest_and_a_count() {
        let within = over(0.1, "", 0.0, 0.7, 0.3);
        let small = over(0.01, "", 0.0, 0.1, 0.1);
        let far = over(1.0, "", 0.0, 5.836, 3.528);
        let nearer = over(0.1, "RV3", 1.0, 0.9, 0.52);
        let other = over(0.1, "RV6", 1.0, 4.0, 2.97);
        assert_eq!(
            super::bent_outside_short(&[within.clone(), small.clone()], 8),
            None
        );
        assert_eq!(
            super::bent_outside(&[within.clone(), small.clone()], 8),
            None
        );
        assert_eq!(
            super::bent_outside_short(&[small.clone(), nearer.clone()], 8).as_deref(),
            Some(
                "Outside 0.5 dB at every stepping: 0.52 dB at best at 0.1 V and RV3 at 1. \
                 Render with ngspice is the exact one."
            )
        );
        assert_eq!(
            super::bent_outside_short(&[nearer.clone(), far.clone()], 8).as_deref(),
            Some(
                "Outside 0.5 dB at every stepping: 3.53 dB at best at 1 V, and 1 more setting. \
                 Render with ngspice is the exact one."
            )
        );
        let all = [within, nearer, small, far, other];
        assert_eq!(
            super::bent_outside_short(&all, 8).as_deref(),
            Some(
                "Outside 0.5 dB at every stepping: 3.53 dB at best at 1 V, and 2 more settings. \
                 Render with ngspice is the exact one."
            )
        );
        let list = super::bent_outside(&all, 8).unwrap();
        for named in ["1 V (3.53 dB", "RV3 at 1 (0.52 dB", "RV6 at 1 (2.97 dB"] {
            assert!(list.contains(named), "{list}");
        }
    }

    /// What is worked out side by side comes back in the order it was
    /// asked in, each thing once, however many there are.
    #[test]
    fn what_is_worked_out_side_by_side_keeps_its_order() {
        for count in [0_u64, 1, 2, 7, 500] {
            let all: Vec<u64> = (0..count).collect();
            let found = super::side_by_side(&all, |one| {
                // Some take longer than others.
                if one % 7 == 0 {
                    std::thread::sleep(std::time::Duration::from_micros(200));
                }
                one * one
            });
            assert_eq!(found, all.iter().map(|one| one * one).collect::<Vec<_>>());
        }
    }

    /// A zener that names no model is given none: it was played as one
    /// of 9.1 V, the usual of its kind, whatever the circuit was for.
    /// Its neighbour, a diode, plays the usual diode and says so.
    #[test]
    fn a_zener_with_no_model_is_not_given_a_voltage() {
        let circuit = daudio_core::circuit::Circuit::from_json(
            &serde_json::json!({
                "format": 1,
                "name": "A shunt regulator's reference",
                "components": [
                    {"ref": "R1", "kind": "resistor", "value": "1k",
                     "pins": {"1": "feed", "2": "held"}, "at": [0, 0]},
                    {"ref": "D1", "kind": "zener", "pins": {"a": "com", "k": "held"}, "at": [0, 12]},
                    {"ref": "D2", "kind": "diode", "pins": {"a": "held", "k": "feed"}, "at": [0, 24]},
                ],
                "nets": [
                    {"name": "com", "class": "ground"},
                    {"name": "feed", "class": "signal"},
                    {"name": "held", "class": "signal"},
                ],
                "controls": [],
                "ports": [
                    {"name": "from", "kind": "input", "net": "feed", "at": [-12, 0],
                     "source": {"kind": "line", "resistance": "600"}},
                    {"name": "to", "kind": "output", "net": "held", "at": [-12, 12],
                     "load": {"kind": "resistive", "resistance": "100k"}},
                ],
            })
            .to_string(),
        )
        .unwrap();
        let library = daudio_core::models::Library::generic();
        let ready = super::ready(&circuit, library, &[]);
        let model = |reference: &str| {
            ready
                .circuit
                .components
                .iter()
                .find(|one| one.reference == reference)
                .and_then(|one| one.model.clone())
        };
        assert_eq!(model("D1"), None);
        assert_eq!(model("D2").as_deref(), Some("D_SIGNAL"));
        assert!(ready.said["D2"].contains("the usual one of its kind"));
        let refused =
            super::compile_stepping(&ready.circuit, &ready.playing, 48_000.0, None).unwrap_err();
        assert_eq!(
            refused,
            ["D1.model: missing; a zener diode needs the model it is simulated with"]
        );
    }

    /// A difference that is no number stays none through a fold, where
    /// `f64::max` would let the comparison pass as if nothing differed.
    #[test]
    fn a_difference_that_is_no_number_is_not_folded_away() {
        let found = [0.1, f64::NAN, 0.3];
        assert!(found.iter().copied().fold(0.0, larger).is_nan());
        assert_eq!(found.iter().copied().fold(0.0, f64::max), 0.3);
        assert_eq!([0.1, 0.4, 0.3].iter().copied().fold(0.0, larger), 0.4);
        // And none meets a limit.
        let worst = found.iter().copied().fold(0.0, larger);
        assert!(!(worst.is_finite() && worst <= 0.5));
    }
}
