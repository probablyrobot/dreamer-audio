//! A part's live figures: got from its model, kept beside it, and said
//! with where they came from. The only writer of them.
//!
//! The live engine plays what the netlist says, and so does ngspice.
//! So figures are got in one of three ways, and none makes the two
//! differ. Read: the part's model is a card, and its figures are the
//! card's. Fitted: the model is a subcircuit the engine cannot play part
//! by part; it is run in ngspice, a card is fitted to what it did, and
//! the card plays in its place, with how far it is from the model.
//! Taken: figures of somebody else's (`daudio_core::reduced::offered`)
//! are made a model of the library, run in its kind's test circuit like
//! any import, and made the part's model, for ngspice and live alike.
//!
//! A tube's model is a subcircuit the engine plays as it is written, so
//! its figures are read: the numbers its equations are written with,
//! and its capacitances. An op-amp's are what its own record states
//! (`stated`), written as a model of the library with ours for what the
//! record does not state, each said; that model is then the part's, for
//! both.

use std::collections::BTreeMap;
use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::analysis::{Analysis, Kind};
use daudio_core::circuit::Circuit;
use daudio_core::models::{Library, ModelKind, Trust};
use daudio_core::parts::{Part, key};
use daudio_core::reduced::{
    NONE_STATED, Offered, Origin, Reduced, device_of, family, is_card, offered, taken,
};
use daudio_core::results::eng;
use serde_json::json;

use crate::db::Database;
use crate::models::{Import, circuit, device, operating_point, part as resistor_of, supply};
use crate::parts::PartError;
use crate::sim::RunError;
use crate::sim::Runner;
use crate::sim::analyses;

/// The model a kind of component plays when neither its part nor the
/// circuit names one: ours, of `generic.lib`. A zener has none: the
/// voltage it breaks down at is what it is, and a usual one would be a
/// voltage nobody chose (it was 9.1 V, whatever the circuit was for).
pub const USUAL: [(&str, &str); 6] = [
    ("diode", "D_SIGNAL"),
    ("led", "D_LED"),
    ("npn", "QN_GP"),
    ("pnp", "QP_GP"),
    ("jfet_n", "JN_MID"),
    ("jfet_p", "JP_MID"),
];

/// The usual model of a kind, where it has one.
pub fn usual(kind: &str) -> Option<&'static str> {
    USUAL
        .iter()
        .find(|(of, _)| *of == kind)
        .map(|(_, model)| *model)
}

/// The thermal voltage at 27 degrees, as SPICE has it.
const VT: f64 = 0.025_864_186;

/// What the fit of a diode runs it through: from 9 V through each of
/// these, in ohms, which is from 90 nA to most of an ampere.
const THROUGH: [f64; 9] = [1e8, 1e7, 1e6, 1e5, 1e4, 1e3, 100.0, 30.0, 10.0];

fn written(value: f64) -> String {
    // Six digits: more than a fit knows.
    let text = format!("{value:.5e}");
    let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
    let digits = digits.trim_end_matches('0').trim_end_matches('.');
    if power == "0" {
        digits.to_owned()
    } else {
        format!("{digits}e{power}")
    }
}

/// A model's card, read as the live engine reads it.
fn card_of(text: &str, name: &str) -> Option<daudio_live::Card> {
    daudio_live::Deck::read(text, &daudio_live::Hints::default())
        .models
        .remove(&name.to_ascii_lowercase())
}

/// Where a model's own figures are from, and under what terms.
fn whose(model: &daudio_core::models::Model) -> (String, String) {
    if model.about.shipped {
        return (
            "the library that comes with the app (crates/core/models/generic.lib), written for it \
             as a usual part of its kind and not from any maker's model"
                .to_owned(),
            "the app's own (Apache-2.0)".to_owned(),
        );
    }
    let source = if model.about.source.is_empty() {
        "an imported model that names no source".to_owned()
    } else {
        format!("the imported model's source: {}", model.about.source)
    };
    let license = if model.about.license.is_empty() {
        NONE_STATED.to_owned()
    } else {
        model.about.license.clone()
    };
    (source, license)
}

/// The figures of a part whose model is a card, and what the card says
/// besides that the live engine does not take.
pub fn read(library: &Library, part: &Part, today: &str) -> Result<(Reduced, Vec<String>), String> {
    let Some(device) = device_of(&part.kind) else {
        return Err(no_device(part));
    };
    if device == "opamp" {
        return Err(format!(
            "an op-amp's live figures are not read from its model. One whose model was brought \
             in (its maker's) has them fitted to runs of that model, and the model that comes \
             with the app is played as it is written. For any other they are the ones its own \
             record states, written as a model: `daudio parts live {} --stated` does that",
            part.id
        ));
    }
    let Some(model) = library.get(&part.model) else {
        return Err(no_model(part));
    };
    if !is_card(device) {
        return read_tube(device, model, part, today);
    }
    let ModelKind::Device(_) = &model.kind else {
        return Err(format!(
            "the model of {}, {}, is a subcircuit: its figures are fitted, not read",
            part.id, model.name
        ));
    };
    let card = card_of(&model.text, &model.name)
        .ok_or_else(|| format!("the model {} has no card that reads", model.name))?;
    let takes = taken(family(device).unwrap_or("d"));
    let params: BTreeMap<String, String> = takes
        .iter()
        .filter_map(|(name, _)| {
            Some((
                (*name).to_owned(),
                daudio_core::netlist::num(*card.parameters.get(*name)?),
            ))
        })
        .collect();
    let besides: Vec<String> = card
        .parameters
        .keys()
        .filter(|key| !takes.iter().any(|(name, _)| name == key))
        .map(|key| key.to_ascii_uppercase())
        .collect();
    let (source, license) = whose(model);
    let note = if besides.is_empty() {
        String::new()
    } else {
        format!("Not taken of the card: {}.", besides.join(", "))
    };
    if params.is_empty() {
        return Err(format!(
            "the card of {} states none of the figures the live engine takes: it plays with the \
             usual ones of SPICE, and there is nothing to keep",
            model.name
        ));
    }
    Ok((
        Reduced {
            device: device.to_owned(),
            params,
            how: "read".to_owned(),
            of: model.name.clone(),
            source,
            license,
            day: today.to_owned(),
            error: String::new(),
            note,
        },
        besides,
    ))
}

/// The figures of a tube whose model is a subcircuit of Koren's
/// equations: the numbers its `.param` line gives them, and the
/// capacitors and the grid's resistor beside them.
fn read_tube(
    device: &str,
    model: &daudio_core::models::Model,
    part: &Part,
    today: &str,
) -> Result<(Reduced, Vec<String>), String> {
    let ModelKind::Subcircuit(_) = &model.kind else {
        return Err(format!(
            "the model of {}, {}, is a card, and a tube's is a subcircuit",
            part.id, model.name
        ));
    };
    let deck = daudio_live::Deck::read(&model.text, &daudio_live::Hints::default());
    let given = deck
        .given
        .get(&model.name.to_ascii_lowercase())
        .cloned()
        .unwrap_or_default();
    let takes = taken(device);
    let mut params: BTreeMap<String, String> = takes
        .iter()
        .filter_map(|(name, _)| {
            Some((
                (*name).to_owned(),
                daudio_core::netlist::num(*given.get(*name)?),
            ))
        })
        .collect();
    // The parts beside the equations, by the names the tubes that come
    // with the app give them.
    for line in model.text.lines() {
        let mut words = line.split_whitespace();
        let (Some(name), Some(_), Some(_), Some(value)) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            continue;
        };
        let name = name.to_ascii_lowercase();
        if matches!(name.as_str(), "cgk" | "cgp" | "cpk" | "rgi")
            && let Some(value) = daudio_core::circuit::parse_quantity(
                value,
                if name == "rgi" {
                    daudio_core::circuit::Unit::Ohm
                } else {
                    daudio_core::circuit::Unit::Farad
                },
            )
        {
            params.insert(name, daudio_core::netlist::num(value));
        }
    }
    let lacks: Vec<&str> = daudio_core::reduced::needs(device)
        .iter()
        .copied()
        .filter(|name| !params.contains_key(*name))
        .collect();
    if !lacks.is_empty() {
        return Err(format!(
            "the model of {}, {}, does not give {} in a `.param` line: it is not written with \
             Koren's equations as the triodes that come with the app are, and there are no \
             figures of his to keep. The live engine plays it as it is written all the same",
            part.id,
            model.name,
            lacks.join(", ")
        ));
    }
    // The figures are Koren's only where the equations are: a model
    // that gives numbers of those names to other equations (a pentode
    // whose screen shares the cathode's current with its plate) has
    // nothing of his to keep, and is not to be written out as his.
    let sources = |text: &str| -> Vec<String> {
        let mut lines: Vec<String> = text
            .lines()
            .filter(|line| line.starts_with(['B', 'b']))
            .map(|line| {
                line.split_whitespace()
                    .collect::<String>()
                    .to_ascii_lowercase()
            })
            .collect();
        lines.sort();
        lines
    };
    let his = Reduced {
        device: device.to_owned(),
        params: params.clone(),
        ..Reduced::default()
    };
    if sources(&his.card(&model.name)) != sources(&model.text) {
        return Err(format!(
            "the model of {}, {}, is not written with Koren's equations as the triodes that \
             come with the app are (its `B` sources are others), and there are no figures of \
             his to keep. The live engine plays it as it is written all the same",
            part.id, model.name
        ));
    }
    let besides: Vec<String> = given
        .keys()
        .filter(|key| !takes.iter().any(|(name, _)| name == key))
        .map(|key| key.to_ascii_uppercase())
        .collect();
    let (source, license) = whose(model);
    Ok((
        Reduced {
            device: device.to_owned(),
            params,
            how: "read".to_owned(),
            of: model.name.clone(),
            source,
            license,
            day: today.to_owned(),
            error: String::new(),
            note: if besides.is_empty() {
                String::new()
            } else {
                format!("Not taken of the model: {}.", besides.join(", "))
            },
        },
        besides,
    ))
}

/// What an op-amp is written with where its record does not say: ours,
/// and said with each record they are in. The gain, how far short of a
/// supply the output stops, and the resistance and capacitance of the
/// inputs and of the output are those of a usual audio op-amp, as the
/// ones that come with the app have them; no input current.
pub const OURS: [(&str, f64); 6] = [
    ("aol", 100.0),
    ("swing", 1.5),
    ("ib", 0.0),
    ("rin", 1e6),
    ("cin", 3e-12),
    ("rout", 100.0),
];

/// An op-amp's figures as its own record states them, with [`OURS`]
/// for what it does not, each said in the note.
pub fn stated(part: &Part, today: &str) -> Result<Reduced, String> {
    if device_of(&part.kind) != Some("opamp") {
        return Err(format!(
            "figures a record states are made a model for an op-amp, and {} is a {}",
            part.id, part.kind
        ));
    }
    let lacks: Vec<&str> = ["gbw", "slew"]
        .into_iter()
        .filter(|name| part.number(name).is_none_or(|value| value <= 0.0))
        .collect();
    if !lacks.is_empty() {
        return Err(format!(
            "the record of {} does not state {}: without its gain-bandwidth product (`gbw`) and \
             its slew rate (`slew`, in volts a microsecond) there is no op-amp to write. \
             `daudio parts edit {} --set gbw=... --set slew=...` with its datasheet's figures",
            part.id,
            lacks.join(" or "),
            part.id
        ));
    }
    let mut params = BTreeMap::new();
    let mut ours = Vec::new();
    for (name, unit) in taken("opamp") {
        let value = match part.number(name) {
            Some(value) => value,
            None => {
                let Some((_, value)) = OURS.iter().find(|(of, _)| of == name) else {
                    continue;
                };
                ours.push(daudio_core::reduced::figure(name, *value, unit));
                *value
            }
        };
        params.insert((*name).to_owned(), daudio_core::netlist::num(value));
    }
    let source = match (part.datasheet.is_empty(), part.source.is_empty()) {
        (false, _) => format!(
            "the record of {} in the catalogue, whose datasheet is {}",
            part.id, part.datasheet
        ),
        (true, false) => format!(
            "the record of {} in the catalogue, from {}",
            part.id, part.source
        ),
        (true, true) => format!(
            "the record of {} in the catalogue, which names no datasheet",
            part.id
        ),
    };
    Ok(Reduced {
        device: "opamp".to_owned(),
        params,
        how: "stated".to_owned(),
        of: String::new(),
        source,
        license: NONE_STATED.to_owned(),
        day: today.to_owned(),
        error: String::new(),
        note: format!(
            "One pole, and an input stage that runs out of current at the slew rate. {}It has \
             no noise of its own and takes no current from its supplies.",
            if ours.is_empty() {
                String::new()
            } else {
                format!(
                    "The record does not state, and ours are used for: {}. ",
                    ours.join(", ")
                )
            }
        ),
    })
}

/// What to say of a part of a kind the engine has no equations for.
fn no_device(part: &Part) -> String {
    let a = if part.kind.starts_with(['a', 'e', 'i', 'o']) {
        "an"
    } else {
        "a"
    };
    format!(
        "the live engine has no device's equations for {a} {}: there are no live figures to \
         keep for {}",
        part.kind, part.id
    )
}

/// What to say of a part that has no model.
pub fn no_model(part: &Part) -> String {
    match (part.model.is_empty(), usual(&part.kind)) {
        (true, Some(usual)) => format!(
            "{} has no model: a component with it plays the model the circuit names for it, and \
             where that is none the usual one of its kind, {usual}, and is said to",
            part.id
        ),
        (true, None) => format!("{} has no model", part.id),
        (false, _) => format!(
            "the model of {}, {}, is not in the library",
            part.id, part.model
        ),
    }
}

/// How far backwards a fit looks for a diode's breakdown where its
/// part's record says nothing of one, in volts. Ours.
pub const LOOKS_BACK: f64 = 100.0;

/// How far backwards the fit of a part looks, in volts, and whether the
/// part's record is what said so: twice the voltage the record says a
/// zener holds (`zener_voltage`) or the part is rated for in reverse
/// (`voltage`), the larger, and [`LOOKS_BACK`] at least. It looked 100 V
/// back whatever the part, and a zener of 150 V was fitted as a diode
/// that never breaks down.
fn looks_back(part: &Part) -> (f64, bool) {
    let stated = ["zener_voltage", "voltage"]
        .into_iter()
        .filter_map(|name| part.number(name))
        .filter(|volts| *volts > 0.0)
        .fold(0.0, f64::max);
    if 2.0 * stated > LOOKS_BACK {
        (2.0 * stated, true)
    } else {
        (LOOKS_BACK, false)
    }
}

/// The share of the voltage it is run from backwards under which a
/// diode is taken to have broken down: one that holds more than this
/// of it is only leaking.
const BROKEN_UNDER: f64 = 0.95;

/// Runs a diode's model from 9 V through each of [`THROUGH`], and from
/// `back` volts backwards through what lets a milliampere go: the
/// voltage across it at each, and backwards.
async fn swept(
    runner: &Runner,
    library: &Library,
    kind: &str,
    model: &str,
    back: f64,
) -> Result<(Vec<f64>, f64), String> {
    let mut components = Vec::new();
    for (at, ohms) in THROUGH.iter().enumerate() {
        components.push(resistor_of(
            &format!("R{}", at + 1),
            "resistor",
            &format!("{ohms}"),
            &[("1", "vcc"), ("2", &format!("a{at}"))],
        ));
        components.push(device(
            &format!("D{}", at + 1),
            kind,
            model,
            &[("a", &format!("a{at}")), ("k", "gnd")],
        ));
    }
    components.push(resistor_of(
        "R90",
        "resistor",
        &format!("{}", back / BACK_AMPS),
        &[("1", "high"), ("2", "k")],
    ));
    components.push(device("D90", kind, model, &[("a", "gnd"), ("k", "k")]));
    let bench = circuit(
        components,
        vec![supply("9V", "vcc", 9.0), supply("back", "high", back)],
    );
    let bench = Circuit::from_json(&bench.to_string())
        .map_err(|error| format!("the circuit a diode is fitted in: {error}"))?;
    let report = analyses::run_on(
        runner,
        library,
        &crate::sounds::Library::starter_only(),
        bench,
        Path::new(""),
        &ProjectPath::root(),
        &Analysis::new("fit", Kind::Op),
    )
    .await
    .map_err(|error| match error {
        RunError::Circuit(problems) => format!(
            "{model} cannot be put in the circuit a {kind} is fitted in: {}",
            problems.join("; ")
        ),
        other => format!("{model} did not run in the circuit a {kind} is fitted in: {other}"),
    })?;
    let volts = operating_point(&report);
    let forward: Vec<f64> = (0..THROUGH.len())
        .map(|at| volts(&format!("a{at}")))
        .collect();
    let back = volts("k");
    if forward.iter().any(|v| !v.is_finite()) || !back.is_finite() {
        return Err(format!(
            "{model} gave no voltage in the circuit a {kind} is fitted in"
        ));
    }
    Ok((forward, back))
}

/// The current a diode is run at backwards, in amperes, were it to
/// hold nothing.
const BACK_AMPS: f64 = 1e-3;

/// The card of a diode that does what was measured: `IS` and `N` from
/// the straight line the small currents make, `RS` from what the large
/// ones are above it, and a breakdown where it broke down: `back` is
/// what it held of the `looked` volts it was run from backwards.
fn diode_from(forward: &[f64], back: f64, looked: f64) -> Result<BTreeMap<String, String>, String> {
    let points: Vec<(f64, f64)> = forward
        .iter()
        .zip(THROUGH)
        .map(|(volts, ohms)| (*volts, (9.0 - volts) / ohms))
        .collect();
    // ln(I + IS) = ln IS + V / (N Vt), over the currents a series
    // resistance does nothing to. IS is on both sides: the line is
    // fitted with none, and again with the one it gave, until it stays.
    let small: Vec<(f64, f64)> = points
        .iter()
        .filter(|(volts, amps)| *amps <= 2e-4 && *volts > 4.0 * VT && *amps > 0.0)
        .copied()
        .collect();
    if small.len() < 3 {
        return Err(
            "it does not conduct as a junction does over the small currents: there is no line \
             to fit"
                .to_owned(),
        );
    }
    #[allow(clippy::cast_precision_loss)]
    let count = small.len() as f64;
    let (mut saturation, mut emission) = (0.0, 1.0);
    for _ in 0..8 {
        let logs: Vec<f64> = small
            .iter()
            .map(|(_, amps)| (amps + saturation).ln())
            .collect();
        let mean_v = small.iter().map(|(volts, _)| volts).sum::<f64>() / count;
        let mean_l = logs.iter().sum::<f64>() / count;
        let (over, under) =
            small
                .iter()
                .zip(&logs)
                .fold((0.0, 0.0), |(over, under), ((volts, _), log)| {
                    (
                        over + (volts - mean_v) * (log - mean_l),
                        under + (volts - mean_v) * (volts - mean_v),
                    )
                });
        let slope = over / under;
        if !slope.is_finite() || slope <= 0.0 {
            return Err("its current does not rise with its voltage".to_owned());
        }
        emission = 1.0 / (slope * VT);
        saturation = (mean_l - slope * mean_v).exp();
    }
    // V = N Vt ln(I / IS + 1) + I RS, over the large currents.
    let (over, under) = points.iter().filter(|(_, amps)| *amps >= 5e-3).fold(
        (0.0, 0.0),
        |(over, under), (volts, amps)| {
            let junction = emission * VT * (amps / saturation + 1.0).ln();
            (over + (volts - junction) * amps, under + amps * amps)
        },
    );
    let series = if under > 0.0 {
        (over / under).max(0.0)
    } else {
        0.0
    };
    let mut params = BTreeMap::new();
    params.insert("is".to_owned(), written(saturation));
    params.insert("n".to_owned(), written(emission));
    if series > 1e-4 {
        params.insert("rs".to_owned(), written(series));
    }
    if back < BROKEN_UNDER * looked {
        params.insert("bv".to_owned(), written(back));
        params.insert(
            "ibv".to_owned(),
            written((looked - back) / (looked / BACK_AMPS)),
        );
    }
    Ok(params)
}

/// Fits a card to a part whose model is a subcircuit, by running the
/// model in ngspice, and says how far the card is from it. Diodes, LEDs
/// and zeners: a transistor's subcircuit is not fitted yet, and is said
/// not to be.
pub async fn fit(
    runner: &Runner,
    library: &Library,
    part: &Part,
    today: &str,
) -> Result<Reduced, String> {
    let Some(model) = library.get(&part.model) else {
        return Err(no_model(part));
    };
    if device_of(&part.kind) == Some("opamp") {
        return fit_opamp(runner, library, part, today).await;
    }
    if device_of(&part.kind) != Some("d") {
        return Err(format!(
            "the model of {}, {}, is a subcircuit, and only a diode's and an op-amp's are fitted so far: a {} \
             whose model is a subcircuit is played part by part where the engine plays every \
             part of it, and refused by name where it does not",
            part.id, model.name, part.kind
        ));
    }
    let (looked, stated) = looks_back(part);
    let (forward, back) = swept(runner, library, &part.kind, &model.name, looked).await?;
    let broke = back < BROKEN_UNDER * looked;
    // A zener is the voltage it breaks down at: a card of one that
    // never does is a diode, and would play as one without a word in
    // the circuit.
    if part.kind == "zener" && !broke {
        return Err(format!(
            "{} does not break down up to the {} backwards the fit looks to, and a zener with \
             no breakdown is no zener: {}",
            model.name,
            eng(BROKEN_UNDER * looked, "V"),
            if stated {
                format!(
                    "that is twice what the record of {} says it holds or is rated for",
                    part.id
                )
            } else {
                format!(
                    "the fit looks {} back where a part's record states no voltage, which is \
                     ours; say what it holds (`daudio parts edit {} --set zener_voltage=...`) \
                     and it looks twice as far as that",
                    eng(LOOKS_BACK, "V"),
                    part.id
                )
            }
        ));
    }
    let params = diode_from(&forward, back, looked)
        .map_err(|why| format!("{} cannot be fitted as a diode: {why}", model.name))?;
    let mut record = Reduced {
        device: "d".to_owned(),
        params,
        how: "fitted".to_owned(),
        of: model.name.clone(),
        source: String::new(),
        license: String::new(),
        day: today.to_owned(),
        error: "not yet known".to_owned(),
        note: "Its charge is not fitted: the card has no capacitance and no transit time, and \
               the live model of it has none."
            .to_owned(),
    };
    (record.source, record.license) = whose(model);
    record.source = format!("a fit to runs of it in ngspice; {}", record.source);
    // The card in the same circuit, beside what it was fitted to.
    let stand_in = "LIVE_FIT_CHECK";
    let with = Library::parse(&format!(
        "*> for: {}\n*> what: a fit\n{}\n",
        part.kind,
        record.card(stand_in)
    ))
    .and_then(|fitted| library.with(fitted.models().cloned()))
    .map_err(|problem| format!("the fitted card does not read: {problem}"))?;
    let (again, back_again) = swept(runner, &with, &part.kind, stand_in, looked).await?;
    let worst = forward
        .iter()
        .zip(&again)
        .map(|(was, is)| (was - is).abs())
        .fold(0.0_f64, f64::max);
    record.error = format!(
        "within {} of the model's forward voltage from {} to {}",
        eng(worst, "V"),
        eng((9.0 - forward[0]) / THROUGH[0], "A"),
        eng(
            (9.0 - forward[THROUGH.len() - 1]) / THROUGH[THROUGH.len() - 1],
            "A"
        ),
    );
    if broke {
        record.error.push_str(&format!(
            ", and {} of where it breaks down",
            eng((back - back_again).abs(), "V")
        ));
    } else {
        // How far back the fit looks follows from the part's record,
        // and is ours where the record says nothing: a breakdown beyond
        // it is not in the card, and that is said.
        record.error.push_str(&format!(
            ". It does not break down up to the {} backwards the fit looks to ({}): one that \
             does further back is not in the card, which never breaks down",
            eng(BROKEN_UNDER * looked, "V"),
            if stated {
                "twice what its record says it holds or is rated for"
            } else {
                "ours, where its record states no `voltage`; with one it looks twice as far \
                 as that"
            },
        ));
    }
    Ok(record)
}

/// An op-amp's live figures from runs of its own model: the
/// gain-bandwidth product, the slew rate and the swing the model shows
/// in ngspice, in the one pole the live engine plays. The rest is the
/// record's, or ours where it states none, each said. The part's model
/// stays what it is: ngspice runs that, and live play this.
async fn fit_opamp(
    runner: &Runner,
    library: &Library,
    part: &Part,
    today: &str,
) -> Result<Reduced, String> {
    let Some(model) = library.get(&part.model) else {
        return Err(no_model(part));
    };
    let figures = crate::modelfigures::measured(runner, library, &model.name, "opamp").await?;
    let of = |name: &str| -> Vec<f64> {
        figures
            .iter()
            .filter(|figure| figure.name == name && figure.value.is_finite() && figure.value > 0.0)
            .map(|figure| figure.value)
            .collect()
    };
    let (gbw, slew, swing) = (of("gbw"), of("slew"), of("swing"));
    let lacks: Vec<&str> = [
        ("its gain-bandwidth product", gbw.is_empty()),
        ("its slew rate", slew.is_empty()),
        ("how near its supplies its output goes", swing.is_empty()),
    ]
    .into_iter()
    .filter_map(|(what, lacks)| lacks.then_some(what))
    .collect();
    if !lacks.is_empty() {
        return Err(format!(
            "{} did not show {} in the test circuits, and an op-amp is not fitted without: \
             `daudio models verify {}` says what each run gave. `daudio parts live {} --stated` \
             writes one from the figures its record states",
            model.name,
            lacks.join(" or "),
            model.name,
            part.id
        ));
    }
    // One figure for the two ways the output goes: their middle.
    let swing_mid = swing.iter().sum::<f64>() / swing.len() as f64;
    let mut params = BTreeMap::new();
    let num = daudio_core::netlist::num;
    let mut measured = Vec::new();
    for (name, value, unit) in [
        ("gbw", gbw[0], "Hz"),
        ("slew", slew[0], "V/µs"),
        ("swing", swing_mid, "V"),
    ] {
        params.insert(name.to_owned(), num(value));
        measured.push(daudio_core::reduced::figure(name, value, unit));
    }
    let (mut records, mut ours) = (Vec::new(), Vec::new());
    for (name, unit) in taken("opamp") {
        if params.contains_key(*name) {
            continue;
        }
        let (value, whose) = match part.number(name) {
            Some(value) => (value, &mut records),
            None => {
                let Some((_, value)) = OURS.iter().find(|(of, _)| of == name) else {
                    continue;
                };
                (*value, &mut ours)
            }
        };
        whose.push(daudio_core::reduced::figure(name, value, unit));
        params.insert((*name).to_owned(), num(value));
    }
    let said = |what: &str, figures: &[String]| {
        if figures.is_empty() {
            String::new()
        } else {
            format!(" {what}: {}.", figures.join(", "))
        }
    };
    let mut record = Reduced {
        device: "opamp".to_owned(),
        params,
        how: "fitted".to_owned(),
        of: model.name.clone(),
        source: String::new(),
        license: String::new(),
        day: today.to_owned(),
        error: format!(
            "one pole with the model's own {}; nothing else of the model is in it",
            measured.join(", ")
        ),
        note: format!(
            "One pole, and an input stage that runs out of current at the slew rate, for live \
             play; ngspice runs the model itself. Measured on the model in ngspice: {}.{}{} \
             It has no noise of its own and takes no current from its supplies.",
            measured.join(", "),
            said("From the part's record", &records),
            said(
                "Neither the model's runs nor the record give, and ours are used for",
                &ours
            ),
        ),
    };
    (record.source, record.license) = whose(model);
    record.source = format!("a fit to runs of it in ngspice; {}", record.source);
    Ok(record)
}

/// The library the live engine is compiled from: the library, with each
/// model that a part's fitted figures stand for replaced by their card.
/// Which were replaced, by name.
pub fn standing_in(library: &Library, parts: &[Part]) -> (Library, Vec<String>) {
    let fitted: Vec<&Reduced> = parts
        .iter()
        .filter_map(|part| part.live.as_ref())
        .filter(|live| live.how == "fitted")
        .filter(|live| {
            library
                .get(&live.of)
                .is_some_and(|model| matches!(model.kind, ModelKind::Subcircuit(_)))
        })
        .collect();
    if fitted.is_empty() {
        return (library.clone(), Vec::new());
    }
    let mut names: Vec<String> = Vec::new();
    let mut cards = Vec::new();
    for live in fitted {
        let Some(model) = library.get(&live.of) else {
            continue;
        };
        if names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&model.name))
        {
            continue;
        }
        let kinds = model.about.kinds.join(", ");
        let Ok(card) = Library::parse(&format!(
            "*> for: {kinds}\n*> what: a card fitted to {}\n{}\n",
            model.name,
            live.card(&model.name)
        )) else {
            continue;
        };
        names.push(model.name.clone());
        cards.extend(card.models().cloned());
    }
    let kept = library
        .models()
        .filter(|model| {
            !names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&model.name))
        })
        .cloned();
    match Library::default().with(kept.chain(cards)) {
        Ok(with) => (with.with_parts_of(library), names),
        Err(_) => (library.clone(), Vec::new()),
    }
}

/// The figures somebody else's source offers for a part, by the part's
/// number or its id.
pub fn offers_for(part: &Part) -> Vec<(Origin, Offered)> {
    let (origins, records, _) = offered();
    records
        .into_iter()
        .filter(|offer| {
            (key(&offer.part) == key(&part.id) || key(&offer.part) == key(&part.number))
                && device_of(&part.kind) == Some(offer.device.as_str())
        })
        .filter_map(|offer| {
            let origin = origins.iter().find(|origin| origin.id == offer.from)?;
            Some((origin.clone(), offer))
        })
        .collect()
}

/// What taking an offer for a part brings in: the model to import, under
/// the name it will have, and the record that goes with it.
pub fn taking(part: &Part, from: &str) -> Result<(Import, Reduced), String> {
    let offers = offers_for(part);
    let Some((origin, offer)) = offers.iter().find(|(origin, _)| origin.id == from) else {
        let (origins, _, _) = offered();
        return Err(if origins.iter().any(|origin| origin.id == from) {
            format!(
                "{from} has no figures for {}; `daudio parts live --offered` lists what there is",
                part.id
            )
        } else {
            format!(
                "{} is not a source that comes with the app: {}",
                from.replace(|c: char| c.is_control(), " "),
                origins
                    .iter()
                    .map(|origin| origin.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        });
    };
    let name: String = format!("{}_{}", offer.part, origin.id)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let record = offer.record(origin, &name);
    let import = Import {
        text: format!("{}\n", record.card(&name)),
        names: Vec::new(),
        kind: Some(part.kind.clone()),
        pins: None,
        trust: if offer.how == "measured" {
            Trust::Measured
        } else {
            Trust::Generic
        },
        what: format!(
            "{} as {} has it: {}",
            offer.part,
            origin.name,
            record.figures()
        ),
        like: vec![offer.part.clone()],
        source: record.source.clone(),
        license: origin.license.clone(),
        note: record.note.clone(),
        replace: true,
        beside: None,
    };
    Ok((import, record))
}

/// Keeps a part's live figures, or takes them away, and its model where
/// one is given. The part, and whether anything was different.
pub fn keep(
    database: &mut Database,
    id: &str,
    live: Option<Reduced>,
    model: Option<&str>,
) -> Result<(Part, bool), PartError> {
    let parts = crate::parts::all(database)?;
    let had = crate::parts::find(&parts, id)?;
    let mut now = had.clone();
    now.live = live;
    if let Some(model) = model {
        model.clone_into(&mut now.model);
    }
    let problems = now.problems();
    if !problems.is_empty() {
        return Err(PartError::Refused(problems));
    }
    let changed = &now != had;
    if changed {
        database
            .put_part(&now)
            .map_err(|error| PartError::Io(format!("the parts cannot be written: {error}")))?;
    }
    Ok((now, changed))
}

/// What is said of a part's live figures, in lines: what is kept, or why
/// nothing is, and what somebody else's sources offer for it.
pub fn said(library: &Library, part: &Part) -> Vec<String> {
    let mut lines = Vec::new();
    match &part.live {
        Some(live) => {
            lines.push(format!("{}: {}", part.id, live.figures()));
            lines.push(format!("  {}", live.from()));
            if !live.note.is_empty() {
                lines.push(format!("  {}", live.note));
            }
            if !live.of.eq_ignore_ascii_case(&part.model) {
                lines.push(format!(
                    "  these are not what plays: they are of {}, and the part's model is {}",
                    if live.of.is_empty() {
                        "no model"
                    } else {
                        &live.of
                    },
                    if part.model.is_empty() {
                        "none"
                    } else {
                        &part.model
                    }
                ));
            }
        }
        None if device_of(&part.kind).is_none() => {
            lines.push(format!("{}: {}", part.id, no_device(part)))
        }
        None if library.get(&part.model).is_none() => lines.push(no_model(part)),
        None => lines.push(format!(
            "{}: no live figures are kept for it; it plays its model, {}, as the netlist has it. \
             `daudio parts live {}` keeps them with where they are from",
            part.id, part.model, part.id
        )),
    }
    for (origin, offer) in offers_for(part) {
        lines.push(format!(
            "  {} offers {} for it ({}; {}): `daudio parts live {} --take {}` makes them its \
             model, for ngspice and live alike",
            origin.name,
            offer.record(&origin, "").figures(),
            origin.license,
            origin.copyright,
            part.id,
            origin.id
        ));
    }
    lines
}

/// The offers, as data for whoever lists them.
pub fn offered_said() -> serde_json::Value {
    let (origins, records, left) = offered();
    json!({ "origins": origins, "records": records, "left": left })
}

/// What is asked about a part's live figures.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Asked {
    /// Get them from the part's model: read from a card, or fitted to a
    /// subcircuit.
    Model,
    /// Make the figures a source that comes with the app offers the
    /// part's model, and keep them.
    Take { from: String },
    /// Make figures somebody gives the part's model, and keep them:
    /// `how` is `typed` or `measured`, and `of` is not said.
    Given { record: Reduced },
    /// Write an op-amp's model from the figures its own record states,
    /// make it the part's and keep them.
    Stated,
    /// Take the record away. The part's model stays.
    Forget,
}

/// What was done.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Changed {
    pub part: Part,
    pub changed: bool,
    /// What the part's live figures are now, in lines.
    pub said: Vec<String>,
    /// What a model that was made did in its kind's test circuit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<String>,
}

fn refused(problem: impl Into<String>) -> PartError {
    PartError::Refused(vec![problem.into()])
}

/// Does what is asked for one part, through the backend's database and
/// its runner. All of it or none.
pub(crate) async fn change(
    shared: &crate::Shared,
    id: &str,
    asked: Asked,
    today: &str,
) -> Result<Changed, PartError> {
    let library = shared.library().map_err(PartError::Io)?;
    let part = {
        let database = shared.database.lock().expect("database lock");
        let parts = crate::parts::all(&database)?;
        crate::parts::find(&parts, id)?.clone()
    };
    let mut checks = Vec::new();
    let (live, model) = match asked {
        Asked::Forget => (None, None),
        Asked::Model => {
            if device_of(&part.kind).is_none() {
                return Err(refused(no_device(&part)));
            }
            let read_as_it_is = library
                .get(&part.model)
                .is_some_and(|model| matches!(model.kind, ModelKind::Device(_)))
                || !is_card(device_of(&part.kind).unwrap_or_default());
            // An op-amp whose model was brought in is fitted to runs of
            // it; one whose model was written from its own figures
            // (`--stated`, `--given`) already is those figures.
            let fits_opamp = device_of(&part.kind) == Some("opamp")
                && library.get(&part.model).is_some_and(|model| {
                    matches!(model.kind, ModelKind::Subcircuit(_)) && !model.about.shipped
                })
                && !part.live.as_ref().is_some_and(|live| {
                    live.how != "fitted" && live.of.eq_ignore_ascii_case(&part.model)
                });
            let record = if fits_opamp {
                fit(&shared.runner, &library, &part, today)
                    .await
                    .map_err(refused)?
            } else if read_as_it_is || library.get(&part.model).is_none() {
                read(&library, &part, today).map_err(refused)?.0
            } else {
                fit(&shared.runner, &library, &part, today)
                    .await
                    .map_err(refused)?
            };
            (Some(record), None)
        }
        Asked::Take { from } => {
            let (import, record) = taking(&part, &from).map_err(refused)?;
            let name = record.of.clone();
            checks = imported(shared, &library, &import, today).await?;
            (Some(record), Some(name))
        }
        Asked::Stated => {
            let record = stated(&part, today).map_err(refused)?;
            let (record, name, said) = made(shared, &library, &part, record, today).await?;
            checks = said;
            (Some(record), Some(name))
        }
        Asked::Given { record } => {
            if !matches!(record.how.as_str(), "typed" | "measured") {
                return Err(refused(
                    "figures that are given were `typed` or `measured`: ones read from a model \
                     or fitted to one are got with the part's model",
                ));
            }
            if device_of(&part.kind) != Some(record.device.as_str()) {
                return Err(refused(format!(
                    "a {} is played by the device `{}`",
                    part.kind,
                    device_of(&part.kind).unwrap_or("none")
                )));
            }
            let (record, name, said) = made(shared, &library, &part, record, today).await?;
            checks = said;
            (Some(record), Some(name))
        }
    };
    let (part, changed) = {
        let mut database = shared.database.lock().expect("database lock");
        keep(&mut database, id, live, model.as_deref())?
    };
    let library = shared.library().map_err(PartError::Io)?;
    Ok(Changed {
        said: said(&library, &part),
        part,
        changed,
        checks,
    })
}

/// Makes a record's figures a model of the library under the part's
/// name, run in its kind's test circuit first: the record as it is
/// kept, the model's name and what the model did there.
async fn made(
    shared: &crate::Shared,
    library: &Library,
    part: &Part,
    mut record: Reduced,
    today: &str,
) -> Result<(Reduced, String, Vec<String>), PartError> {
    let name: String = format!("{}_LIVE", part.id)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    record.of.clone_from(&name);
    today.clone_into(&mut record.day);
    let problems = record.problems();
    if !problems.is_empty() {
        return Err(PartError::Refused(problems));
    }
    let import = Import {
        text: format!("{}\n", record.card(&name)),
        names: Vec::new(),
        kind: Some(part.kind.clone()),
        pins: None,
        trust: if record.how == "measured" {
            Trust::Measured
        } else {
            Trust::Generic
        },
        what: format!(
            "{} as its live figures have it: {}",
            part.id,
            record.figures()
        ),
        like: vec![part.id.clone()],
        source: record.source.clone(),
        license: record.license.clone(),
        note: record.note.clone(),
        replace: true,
        beside: None,
    };
    let checks = imported(shared, library, &import, today).await?;
    Ok((record, name, checks))
}

/// Brings a card in as a model of the library, as any import is: run in
/// its kind's test circuit first.
async fn imported(
    shared: &crate::Shared,
    library: &Library,
    import: &Import,
    today: &str,
) -> Result<Vec<String>, PartError> {
    let (models, imported) = crate::models::prepare(&shared.runner, library, import, today)
        .await
        .map_err(|error| refused(error.to_string()))?;
    shared
        .database
        .lock()
        .expect("database lock")
        .put_models(&models)
        .map_err(|error| PartError::Io(format!("the model cannot be written: {error}")))?;
    Ok(imported.checks)
}
