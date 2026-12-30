//! Heat, part by part: what each device dissipates, how warm its
//! junction gets, and the heatsink it needs. No I/O.
//!
//! Every watt here comes from a run: the circuit at rest, and, where a
//! signal is stated, the average over whole cycles of it at each of a
//! few levels, the worst kept. A class AB output stage is warmest well
//! under full power, which is why there are levels.
//!
//! Temperatures come from the parts' records: the hottest a junction may
//! be and the thermal resistances from it outwards. What no record
//! states is not guessed, and the device is then said to be unknown.
//!
//! It is a chain of resistances, as a datasheet reckons it:
//!
//! ```text
//! junction --rth_jc-- case --interface-- sink --rth_sa-- ambient
//! junction --rth_ja-- ambient                 (with no sink)
//! ```
//!
//! and nothing finer: a temperature here is good to some ten kelvin, is
//! read out in whole degrees, and is held to a junction's limit with
//! [`HEADROOM`] to spare.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::analysis::Signal;
use crate::circuit::{Circuit, split_reference};
use crate::parts::Part;
use crate::results::{OperatingPoint, eng};

/// The file a project keeps its heat's settings in.
pub const FILE: &str = "heat.json";
/// The air about the equipment, in degrees Celsius, unless said.
pub const AMBIENT: f64 = 25.0;
/// From a device's case to its sink, in kelvin a watt, unless said: an
/// insulating washer with compound.
pub const INTERFACE: f64 = 0.5;
/// How far under its limit a junction is to stay.
pub const HEADROOM: f64 = 25.0;
/// A part that dissipates less than this with no power rating on record
/// is not remarked on.
pub const WORTH_SAYING: f64 = 0.1;
/// The levels a stated signal is tried at, as shares of its amplitude,
/// unless said. An ideal class B stage is warmest at 2/π of full swing.
pub const LEVELS: [f64; 5] = [1.0, 0.8, 0.64, 0.5, 0.35];
/// The kind of a catalogue part that is a heatsink.
pub const HEATSINK: &str = crate::parts::CATALOGUE_ONLY[0];

/// Devices on one heatsink.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sink {
    pub name: String,
    pub devices: Vec<String>,
    /// The catalogue's heatsink it is, if it is one of those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// Or its resistance to the air, in kelvin a watt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rth: Option<f64>,
    /// From each case to it, in kelvin a watt; [`INTERFACE`] unless said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<f64>,
    /// Whether it stands outside the enclosure, in the room's air; one
    /// that does not warms the air inside.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside: bool,
}

/// What a project keeps about heat. Nothing here can be had from a run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Kept {
    /// Degrees Celsius.
    pub ambient: Option<f64>,
    /// The signal dissipation is also found under: a sine at the level
    /// that is full power.
    pub signal: Option<Signal>,
    /// Shares of its amplitude to try; [`LEVELS`] unless said.
    pub levels: Vec<f64>,
    pub sinks: Vec<Sink>,
    /// The devices that are fixed to a wall of the enclosure, which is
    /// then their heatsink.
    pub fixed: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OnDisk {
    format: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ambient: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signal: Option<Signal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    levels: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sinks: Vec<Sink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fixed: Vec<String>,
}

/// One change to what is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum HeatOp {
    /// The air's temperature in degrees Celsius; none for the usual.
    Ambient {
        #[serde(default)]
        celsius: Option<f64>,
    },
    /// The signal to find dissipation under, and the levels to try it
    /// at; none to look at rest only.
    Signal {
        #[serde(default)]
        signal: Option<Signal>,
        #[serde(default)]
        levels: Option<Vec<f64>>,
    },
    /// A heatsink with these devices on it, new or in place of the one
    /// of its name.
    Sink(Sink),
    /// A heatsink taken away.
    Unsink { name: String },
    /// Devices fixed to a wall of the enclosure, with a washer between:
    /// the wall is their heatsink. A device comes off any heatsink.
    Fix { devices: Vec<String> },
    /// Devices taken off the wall.
    Unfix { devices: Vec<String> },
}

fn name_problem(name: &str) -> Option<String> {
    let fits = !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    (!fits).then(|| {
        "a heatsink's name is letters, figures, `-` and `_`, at most 40 of them".to_owned()
    })
}

/// The devices of a circuit: `V1` for `V1a` and `V1b`.
fn devices(circuit: &Circuit) -> Vec<&str> {
    let mut found: Vec<&str> = Vec::new();
    for component in &circuit.components {
        let device = split_reference(&component.reference)
            .map_or(component.reference.as_str(), |(device, _)| device);
        if !found.contains(&device) {
            found.push(device);
        }
    }
    found
}

impl Kept {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What is wrong with it by itself, in words.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        if let Some(ambient) = self.ambient
            && !(-40.0..=100.0).contains(&ambient)
        {
            found.push("the ambient temperature is from -40 to 100 degrees Celsius".to_owned());
        }
        if let Some(signal) = &self.signal
            && !matches!(signal, Signal::Sine { .. })
        {
            found.push("dissipation is found under a sine: give `signal` as one".to_owned());
        }
        if self.levels.len() > 12
            || self
                .levels
                .iter()
                .any(|level| !(level.is_finite() && *level > 0.0 && *level <= 1.0))
        {
            found.push(
                "levels are shares of the signal's amplitude, each above 0 and at most 1, and at \
                 most 12 of them"
                    .to_owned(),
            );
        }
        let mut names: Vec<&str> = Vec::new();
        let mut on: Vec<&str> = Vec::new();
        for sink in &self.sinks {
            found.extend(name_problem(&sink.name));
            if names.contains(&sink.name.as_str()) {
                found.push(format!("two heatsinks are called `{}`", sink.name));
            }
            names.push(&sink.name);
            if sink.devices.is_empty() {
                found.push(format!("the heatsink `{}` has no device on it", sink.name));
            }
            for device in &sink.devices {
                if on.contains(&device.as_str()) {
                    found.push(format!("{device} is on two heatsinks"));
                }
                if self.fixed.contains(device) {
                    found.push(format!(
                        "{device} is on a heatsink and fixed to the wall: it is one or the other"
                    ));
                }
                on.push(device);
            }
            if sink.part.is_some() && sink.rth.is_some() {
                found.push(format!(
                    "the heatsink `{}` is a part or has a resistance said, not both",
                    sink.name
                ));
            }
            for (what, value) in [("resistance", sink.rth), ("interface", sink.interface)] {
                if value.is_some_and(|value| !(value.is_finite() && value > 0.0 && value < 1000.0))
                {
                    found.push(format!(
                        "the {what} of the heatsink `{}` is in kelvin a watt, above 0",
                        sink.name
                    ));
                }
            }
        }
        found
    }

    /// Reads a `heat.json`. Why not, in words.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let read: OnDisk = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if read.format != 1 {
            return Err(format!(
                "it is in format {}, and this dreamer-audio reads format 1",
                read.format
            ));
        }
        let kept = Self {
            ambient: read.ambient,
            signal: read.signal,
            levels: read.levels,
            sinks: read.sinks,
            fixed: read.fixed,
        };
        match kept.problems().into_iter().next() {
            Some(problem) => Err(problem),
            None => Ok(kept),
        }
    }

    /// The one way it is written.
    pub fn to_json(&self) -> String {
        let mut sinks = self.sinks.clone();
        sinks.sort_by(|a, b| a.name.cmp(&b.name));
        let mut text = serde_json::to_string_pretty(&OnDisk {
            format: 1,
            ambient: self.ambient,
            signal: self.signal.clone(),
            levels: self.levels.clone(),
            sinks,
            fixed: self.fixed.clone(),
        })
        .expect("what is kept is JSON");
        text.push('\n');
        text
    }

    /// What is kept after a change, and what the change did. Refused is
    /// what cannot be: a device the circuit has not, a heatsink the
    /// catalogue has not.
    pub fn changed_by(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        op: &HeatOp,
    ) -> Result<(Self, String), String> {
        let mut kept = self.clone();
        let said = match op {
            HeatOp::Ambient { celsius } => {
                kept.ambient = *celsius;
                match celsius {
                    Some(celsius) => format!("the air is at {} °C", plain(*celsius)),
                    None => format!("the air is at the usual {} °C", plain(AMBIENT)),
                }
            }
            HeatOp::Signal { signal, levels } => {
                kept.signal.clone_from(signal);
                if let Some(levels) = levels {
                    kept.levels.clone_from(levels);
                }
                match signal {
                    Some(_) => "dissipation is found under that signal, and at rest".to_owned(),
                    None => {
                        kept.levels.clear();
                        "dissipation is found at rest only".to_owned()
                    }
                }
            }
            HeatOp::Sink(sink) => {
                let known = devices(circuit);
                let mut sink = sink.clone();
                for device in &mut sink.devices {
                    let wanted = split_reference(device).map(|(device, _)| device);
                    match known.iter().find(|known| Some(**known) == wanted) {
                        Some(found) => *device = (*found).to_owned(),
                        None => return Err(format!("there is no {device} in the circuit")),
                    }
                }
                sink.devices.dedup();
                if let Some(part) = &sink.part {
                    let found = catalogue
                        .iter()
                        .find(|known| known.id.eq_ignore_ascii_case(part))
                        .ok_or_else(|| format!("the catalogue has no part `{part}`"))?;
                    if found.kind != HEATSINK {
                        return Err(format!("{} is a {}, not a heatsink", found.id, found.kind));
                    }
                    if found.number("rth_sa").is_none() {
                        return Err(format!(
                            "{}'s record does not say its `rth_sa`, its resistance to the air",
                            found.id
                        ));
                    }
                    sink.part = Some(found.id.clone());
                }
                // A device goes on one sink: it comes off any other.
                for other in &mut kept.sinks {
                    if other.name != sink.name {
                        other
                            .devices
                            .retain(|device| !sink.devices.contains(device));
                    }
                }
                kept.sinks
                    .retain(|other| other.name != sink.name && !other.devices.is_empty());
                kept.fixed.retain(|device| !sink.devices.contains(device));
                let said = format!(
                    "the heatsink {} holds {}",
                    sink.name,
                    sink.devices.join(", ")
                );
                kept.sinks.push(sink);
                said
            }
            HeatOp::Unsink { name } => {
                let before = kept.sinks.len();
                kept.sinks.retain(|sink| &sink.name != name);
                if kept.sinks.len() == before {
                    return Err(format!("there is no heatsink `{name}`"));
                }
                format!("the heatsink {name} is gone")
            }
            HeatOp::Fix { devices: wanted } | HeatOp::Unfix { devices: wanted } => {
                let known = devices(circuit);
                let mut named = Vec::new();
                for device in wanted {
                    let wanted = split_reference(device).map_or(device.as_str(), |(of, _)| of);
                    match known.iter().find(|known| **known == wanted) {
                        Some(found) => named.push((*found).to_owned()),
                        None => return Err(format!("there is no {device} in the circuit")),
                    }
                }
                if named.is_empty() {
                    return Err("no device was named".to_owned());
                }
                if matches!(op, HeatOp::Fix { .. }) {
                    for sink in &mut kept.sinks {
                        sink.devices.retain(|device| !named.contains(device));
                    }
                    kept.sinks.retain(|sink| !sink.devices.is_empty());
                    kept.fixed.extend(named.iter().cloned());
                    kept.fixed
                        .sort_by(|a, b| crate::circuit::natural_order(a, b));
                    kept.fixed.dedup();
                    format!(
                        "{} {} fixed to the enclosure's wall",
                        named.join(", "),
                        if named.len() == 1 { "is" } else { "are" }
                    )
                } else {
                    if let Some(loose) = named.iter().find(|device| !kept.fixed.contains(device)) {
                        return Err(format!("{loose} is not fixed to the wall"));
                    }
                    kept.fixed.retain(|device| !named.contains(device));
                    format!(
                        "{} {} off the enclosure's wall",
                        named.join(", "),
                        if named.len() == 1 { "is" } else { "are" }
                    )
                }
            }
        };
        match kept.problems().into_iter().next() {
            Some(problem) => Err(problem),
            None => Ok((kept, said)),
        }
    }
}

/// A number without a tail of zeros.
fn plain(number: f64) -> String {
    let text = format!("{number:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A temperature as it is read out: whole degrees.
pub fn degrees(celsius: f64) -> String {
    format!("{} °C", celsius.round())
}

/// A thermal resistance as it is read out.
pub fn resistance(rth: f64) -> String {
    format!("{} K/W", plain(rth))
}

/// What a component dissipates under the stated signal: the most of the
/// levels tried, and the level it was at.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Under {
    pub power: f64,
    pub level: f64,
}

/// One device and its heat.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartHeat {
    /// The device: `Q28`, `V1`.
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: String,
    /// The chosen part, as the catalogue has it; empty if none is.
    pub part: String,
    /// What it dissipates at rest, where the run says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rest: Option<f64>,
    /// And under the signal: the most of the levels tried.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub under: Option<Under>,
    /// The more of the two: what it has to get rid of.
    pub power: f64,
    /// What it may dissipate as it is mounted, in this air.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed: Option<f64>,
    /// Its junction, or its body where it has no junction to speak of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub junction: Option<f64>,
    /// The hottest that may be.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub case: Option<f64>,
    /// The heatsink it is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sink: Option<String>,
    /// With no sink and too warm: the most a sink's resistance to the
    /// air may be for this device alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs: Option<f64>,
    /// The share of what it may take that it uses: its rise over the air
    /// against the rise to its limit where its junction is found, and
    /// else its power against what it may dissipate. None where no record
    /// says what it may.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
    /// `fine`, `warm` (within [`HEADROOM`] of its limit, or with little
    /// margin to its rating), `over`, or `unknown` (no record to hold it
    /// to).
    pub state: &'static str,
    /// A sentence, starting with the reference.
    pub text: String,
}

/// A heatsink and what is on it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SinkHeat {
    pub name: String,
    pub devices: Vec<String>,
    /// What they put into it together.
    pub power: f64,
    /// Its resistance to the air, where said or on its part's record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rth: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// The most its resistance may be for every junction on it to keep
    /// its headroom; none where a device's record does not say enough.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needed: Option<f64>,
    /// The device that asks for that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub for_device: Option<String>,
    /// Heatsinks of the catalogue that would do, the smallest first.
    pub candidates: Vec<String>,
    pub state: &'static str,
    pub text: String,
}

/// The heat of a circuit's parts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Heat {
    pub ambient: f64,
    /// Whether dissipation under a signal went into it.
    pub under_signal: bool,
    /// The devices that dissipate, the warmest first.
    pub parts: Vec<PartHeat>,
    pub sinks: Vec<SinkHeat>,
    /// What the whole circuit dissipates: every device at its most.
    pub total: f64,
    /// What it rests on, said with every result.
    pub assumptions: Vec<String>,
}

/// What the catalogue says of a device's heat.
struct Record<'a> {
    part: Option<&'a Part>,
    tj_max: Option<f64>,
    rth_jc: Option<f64>,
    rth_ja: Option<f64>,
    power: Option<f64>,
    temp_max: Option<f64>,
    derate_above: Option<f64>,
}

/// Heatsinks of the catalogue of at most this resistance, the smallest
/// (the most resistance) first.
fn sinks_for(catalogue: &[Part], needed: f64) -> Vec<String> {
    let mut found: Vec<(f64, &str)> = catalogue
        .iter()
        .filter(|part| part.kind == HEATSINK)
        .filter_map(|part| Some((part.number("rth_sa")?, part.id.as_str())))
        .filter(|(rth, _)| *rth <= needed * (1.0 + 1e-9))
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
    found
        .into_iter()
        .take(4)
        .map(|(rth, id)| format!("{id} ({})", resistance(rth)))
        .collect()
}

/// The heat of each device that dissipates: from the run at rest, from
/// what was found under a signal if anything was, from the catalogue's
/// records and from what the project keeps.
pub fn derive(
    circuit: &Circuit,
    catalogue: &[Part],
    kept: &Kept,
    rest: &OperatingPoint,
    under: Option<&BTreeMap<String, Under>>,
) -> Heat {
    let ambient = kept.ambient.unwrap_or(AMBIENT);
    let mut parts = Vec::new();
    // By device: its components' dissipation together.
    struct Found<'a> {
        device: &'a str,
        kind: &'a str,
        chosen: Option<&'a str>,
        rest: Option<f64>,
        under: Option<Under>,
    }
    let mut found: Vec<Found<'_>> = Vec::new();
    for component in &circuit.components {
        let device = split_reference(&component.reference)
            .map_or(component.reference.as_str(), |(device, _)| device);
        let at_rest = rest
            .components
            .get(&component.reference)
            .and_then(|reading| reading.power);
        let with = under
            .and_then(|under| under.get(&component.reference))
            .copied();
        match found.iter_mut().find(|known| known.device == device) {
            Some(known) => {
                if let Some(power) = at_rest {
                    known.rest = Some(known.rest.unwrap_or(0.0) + power);
                }
                if let Some(with) = with {
                    known.under = Some(known.under.map_or(with, |had| Under {
                        power: had.power + with.power,
                        level: had.level,
                    }));
                }
                if known.chosen.is_none() {
                    known.chosen = component.part.as_deref();
                }
            }
            None => found.push(Found {
                device,
                kind: &component.kind,
                chosen: component.part.as_deref(),
                rest: at_rest,
                under: with,
            }),
        }
    }
    let record = |chosen: Option<&str>| -> Record<'_> {
        let part = chosen.and_then(|chosen| {
            catalogue
                .iter()
                .find(|part| part.id.eq_ignore_ascii_case(chosen))
        });
        let number = |name: &str| part.and_then(|part| part.number(name));
        Record {
            part,
            tj_max: number("tj_max"),
            rth_jc: number("rth_jc"),
            rth_ja: number("rth_ja"),
            power: number("power"),
            temp_max: number("temp_max"),
            derate_above: number("derate_above"),
        }
    };
    let mut sinks = Vec::new();
    // Each sink first: its temperature is what its devices stand on.
    let mut sink_of: BTreeMap<&str, (&Sink, Option<f64>)> = BTreeMap::new();
    for sink in &kept.sinks {
        let interface = sink.interface.unwrap_or(INTERFACE);
        let rth = sink.rth.or_else(|| {
            sink.part.as_deref().and_then(|part| {
                catalogue
                    .iter()
                    .find(|known| known.id.eq_ignore_ascii_case(part))
                    .and_then(|part| part.number("rth_sa"))
            })
        });
        let on: Vec<&Found<'_>> = found
            .iter()
            .filter(|known| sink.devices.iter().any(|device| device == known.device))
            .collect();
        let power_of = |known: &Found<'_>| {
            known
                .rest
                .unwrap_or(0.0)
                .max(known.under.map_or(0.0, |under| under.power))
                .max(0.0)
        };
        let power: f64 = on.iter().map(|known| power_of(known)).sum();
        let temperature = rth.map(|rth| ambient + rth * power);
        // The most the sink's resistance may be: for each device, what
        // is left of its rise after its own chain, over all the power.
        let mut needed: Option<(f64, &str)> = None;
        let mut every = true;
        for known in &on {
            let of = record(known.chosen);
            match (of.tj_max, of.rth_jc) {
                (Some(tj_max), Some(rth_jc)) if power > 0.0 => {
                    let left = tj_max - HEADROOM - ambient - power_of(known) * (rth_jc + interface);
                    let most = left / power;
                    if needed.is_none_or(|(known, _)| most < known) {
                        needed = Some((most, known.device));
                    }
                }
                _ => every = false,
            }
        }
        let needed = needed.filter(|_| every);
        let candidates = needed
            .filter(|(needed, _)| *needed > 0.0)
            .map_or_else(Vec::new, |(needed, _)| sinks_for(catalogue, needed));
        let state = match (needed, rth) {
            (Some((needed, _)), _) if needed <= 0.0 => "over",
            (Some((needed, _)), Some(rth)) if rth > needed * (1.0 + 1e-9) => "over",
            (Some(_), Some(_)) => "fine",
            _ => "unknown",
        };
        let mut text = format!(
            "{} holds {} and takes {}",
            sink.name,
            sink.devices.join(", "),
            eng(power, "W")
        );
        match (rth, temperature) {
            (Some(rth), Some(temperature)) => {
                let _ = write!(
                    text,
                    "; at {} it is at about {}",
                    resistance(rth),
                    degrees(temperature)
                );
            }
            _ => text.push_str("; its resistance to the air is not said"),
        }
        match needed {
            Some((needed, device)) if needed <= 0.0 => {
                let _ = write!(
                    text,
                    "; no heatsink is enough for {device}: it is too warm by its own case and \
                     washer"
                );
            }
            Some((needed, device)) => {
                let _ = write!(
                    text,
                    "; it needs {} or less, for {device}",
                    resistance(needed)
                );
                if rth.is_some_and(|rth| rth > needed * (1.0 + 1e-9)) {
                    text.push_str(", and has more");
                }
                if rth.is_none() || state == "over" {
                    if candidates.is_empty() {
                        text.push_str("; the catalogue has no heatsink that would do");
                    } else {
                        let _ = write!(text, "; of the catalogue: {}", candidates.join(", "));
                    }
                }
            }
            None => text.push_str(
                "; what it needs cannot be said: a device on it has no `tj_max` and `rth_jc` on \
                 record",
            ),
        }
        sink_of.insert(sink.name.as_str(), (sink, temperature));
        sinks.push(SinkHeat {
            name: sink.name.clone(),
            devices: sink.devices.clone(),
            power,
            rth,
            temperature,
            needed: needed.map(|(needed, _)| needed),
            for_device: needed.map(|(_, device)| device.to_owned()),
            candidates,
            state,
            text,
        });
    }
    for known in &found {
        let power = known
            .rest
            .unwrap_or(0.0)
            .max(known.under.map_or(0.0, |under| under.power));
        if known.rest.is_none() && known.under.is_none() {
            continue;
        }
        let of = record(known.chosen);
        let device = known.device;
        let said_power = match (known.rest, known.under) {
            (rest, Some(under)) if rest.is_none_or(|rest| under.power > rest) => format!(
                "{device} dissipates {} under signal at {} of its level{}",
                eng(under.power, "W"),
                plain(under.level),
                rest.map_or_else(String::new, |rest| format!(" ({} at rest)", eng(rest, "W")))
            ),
            (Some(rest), Some(under)) => format!(
                "{device} dissipates {} at rest ({} under signal)",
                eng(rest, "W"),
                eng(under.power, "W")
            ),
            _ => format!("{device} dissipates {} at rest", eng(power, "W")),
        };
        let on = kept
            .sinks
            .iter()
            .find(|sink| sink.devices.iter().any(|on| on == device));
        let mut heat = PartHeat {
            reference: device.to_owned(),
            kind: known.kind.to_owned(),
            part: of.part.map_or_else(String::new, |part| part.id.clone()),
            rest: known.rest,
            under: known.under,
            power,
            allowed: None,
            junction: None,
            limit: of.tj_max.or(of.temp_max),
            case: None,
            sink: on.map(|sink| sink.name.clone()),
            needs: None,
            share: None,
            state: "unknown",
            text: String::new(),
        };
        let judged = |junction: f64, limit: f64| {
            if junction > limit {
                "over"
            } else if junction > limit - HEADROOM {
                "warm"
            } else {
                "fine"
            }
        };
        let rest_of = match (on, of.tj_max, of.rth_jc, of.rth_ja) {
            // On a sink, with a record that says its chain.
            (Some(sink), Some(tj_max), Some(rth_jc), _) => {
                let interface = sink.interface.unwrap_or(INTERFACE);
                match sink_of.get(sink.name.as_str()).and_then(|(_, at)| *at) {
                    Some(sink_at) => {
                        let case = sink_at + power * interface;
                        let junction = case + power * rth_jc;
                        heat.case = Some(case);
                        heat.junction = Some(junction);
                        heat.state = judged(junction, tj_max);
                        format!(
                            "on {}: its case at about {}, its junction at about {} of {}{}",
                            sink.name,
                            degrees(case),
                            degrees(junction),
                            degrees(tj_max),
                            match heat.state {
                                "over" => ": too hot",
                                "warm" => ", with little to spare",
                                _ => "",
                            }
                        )
                    }
                    None => format!(
                        "on {}, whose resistance to the air is not said: its junction is {} K \
                         above the sink, and may be at {}",
                        sink.name,
                        (power * (rth_jc + interface)).round(),
                        degrees(tj_max)
                    ),
                }
            }
            (Some(sink), ..) => format!(
                "on {}; its junction cannot be said: {}",
                sink.name,
                match of.part {
                    Some(part) => format!("{}'s record has no `tj_max` and `rth_jc`", part.id),
                    None => "no part is chosen for it".to_owned(),
                }
            ),
            // In free air, with a record that says so.
            (None, Some(tj_max), rth_jc, Some(rth_ja)) => {
                let junction = ambient + power * rth_ja;
                heat.junction = Some(junction);
                heat.allowed = Some(((tj_max - ambient) / rth_ja).max(0.0));
                heat.state = judged(junction, tj_max);
                let mut said = format!(
                    "in free air: its junction at about {} of {}",
                    degrees(junction),
                    degrees(tj_max)
                );
                if heat.state != "fine" {
                    said.push_str(if heat.state == "over" {
                        ": too hot"
                    } else {
                        ", with little to spare"
                    });
                    if let Some(rth_jc) = rth_jc.filter(|_| power > 0.0) {
                        let needs = (tj_max - HEADROOM - ambient) / power - rth_jc - INTERFACE;
                        if needs > 0.0 {
                            heat.needs = Some(needs);
                            let candidates = sinks_for(catalogue, needs);
                            let _ = write!(
                                said,
                                "; it needs a heatsink of {} or less{}",
                                resistance(needs),
                                if candidates.is_empty() {
                                    String::new()
                                } else {
                                    format!(": {}", candidates.join(", "))
                                }
                            );
                        } else {
                            said.push_str("; no heatsink is enough for it");
                        }
                    }
                }
                said
            }
            // A power rating and nothing finer.
            (None, _, _, _) if of.power.is_some() => {
                let rated = of.power.unwrap_or(0.0);
                // Less in warm air, where the record says from where.
                let allowed = match (of.temp_max, of.derate_above) {
                    (Some(most), Some(above)) if ambient > above && most > above => {
                        (rated * (most - ambient) / (most - above)).max(0.0)
                    }
                    _ => rated,
                };
                heat.allowed = Some(allowed);
                heat.state = if power > allowed * (1.0 + 1e-9) {
                    "over"
                } else if power * crate::bom::POWER_MARGIN > allowed * (1.0 + 1e-9) {
                    "warm"
                } else {
                    "fine"
                };
                let tail = match heat.state {
                    "over" => ": under-rated".to_owned(),
                    "warm" => format!(
                        ", which leaves little margin: {} would leave room",
                        eng(power * crate::bom::POWER_MARGIN, "W")
                    ),
                    _ => String::new(),
                };
                format!(
                    "it may dissipate {}{}{tail}",
                    eng(allowed, "W"),
                    if allowed < rated {
                        format!(
                            " in air at {} (it is rated {})",
                            degrees(ambient),
                            eng(rated, "W")
                        )
                    } else {
                        String::new()
                    },
                )
            }
            _ => match of.part {
                Some(part) => format!(
                    "{}'s record says no power it may dissipate, so the check could not be made",
                    part.id
                ),
                None => "no part is chosen for it, so there is no rating to hold it to".to_owned(),
            },
        };
        heat.share = match (heat.junction, of.tj_max, heat.allowed) {
            (Some(junction), Some(tj_max), _) if tj_max > ambient => {
                Some(((junction - ambient) / (tj_max - ambient)).max(0.0))
            }
            (_, _, Some(allowed)) if allowed > 0.0 => Some(power.max(0.0) / allowed),
            _ => None,
        };
        let used = heat.share.map_or_else(String::new, |share| {
            format!(", {} of what it may take", crate::mark::percent(share))
        });
        heat.text = format!("{said_power}{used}; {rest_of}");
        // What is unknown is said only where it matters.
        if heat.state == "unknown" && power < WORTH_SAYING && on.is_none() {
            continue;
        }
        parts.push(heat);
    }
    parts.sort_by(|a, b| {
        b.power
            .total_cmp(&a.power)
            .then_with(|| crate::circuit::natural_order(&a.reference, &b.reference))
    });
    let mut assumptions = vec![
        format!("the air about the parts is at {}", degrees(ambient)),
        "a junction's temperature is its power through the resistances its record states, \
         one after the other, and nothing finer: take it as good to some 10 K"
            .to_owned(),
        format!(
            "a junction is to stay {} K under its limit, and a heatsink is asked for to that",
            plain(HEADROOM)
        ),
    ];
    if !kept.sinks.is_empty() {
        assumptions.push(format!(
            "from a case to its heatsink is {} unless said: an insulating washer with compound; \
             a heatsink's resistance is its maker's, in still air with its fins upright",
            resistance(INTERFACE)
        ));
    }
    assumptions.push(if under.is_some() {
        "under signal is the average over whole cycles of a steady sine, the worst of the levels \
         tried: music asks less"
            .to_owned()
    } else {
        "only the circuit at rest was looked at: a stage that works harder with signal is warmer \
         than this"
            .to_owned()
    });
    // A source gives power and does not turn it into heat here.
    let total = found
        .iter()
        .filter(|known| !matches!(known.kind, "voltage_source" | "current_source"))
        .map(|known| {
            known
                .rest
                .unwrap_or(0.0)
                .max(known.under.map_or(0.0, |under| under.power))
                .max(0.0)
        })
        .sum();
    Heat {
        ambient,
        under_signal: under.is_some(),
        parts,
        sinks,
        total,
        assumptions,
    }
}

impl Heat {
    /// Whether anything is too hot or under-rated.
    pub fn over(&self) -> bool {
        self.parts.iter().any(|part| part.state == "over")
            || self.sinks.iter().any(|sink| sink.state == "over")
    }

    /// As a command and a tool say it.
    pub fn text(&self) -> String {
        let mut text = String::new();
        if self.parts.is_empty() {
            text.push_str("nothing dissipates enough to speak of\n");
        }
        for part in &self.parts {
            let _ = writeln!(text, "{:<8}{}", part.state, part.text);
        }
        for sink in &self.sinks {
            let _ = writeln!(text, "{:<8}heatsink {}", sink.state, sink.text);
        }
        text.push_str("resting on:\n");
        for assumption in &self.assumptions {
            let _ = writeln!(text, "  {assumption}");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::Reading;

    fn circuit() -> Circuit {
        Circuit::from_json(
            r#"{"format": 1, "components": [
                {"ref": "Q1", "kind": "npn", "model": "QN_POWER", "part": "Q-TEST", "pins": {"c": "v", "b": "b", "e": "o"}},
                {"ref": "Q2", "kind": "pnp", "model": "QP_POWER", "part": "Q-TEST-P", "pins": {"c": "n", "b": "b", "e": "o"}},
                {"ref": "Q3", "kind": "npn", "model": "QN_SMALL", "part": "Q-SMALL", "pins": {"c": "v", "b": "b", "e": "o"}},
                {"ref": "R1", "kind": "resistor", "value": "100", "part": "R-TEST", "pins": {"1": "v", "2": "o"}},
                {"ref": "R2", "kind": "resistor", "value": "100", "pins": {"1": "v", "2": "o"}},
                {"ref": "R3", "kind": "resistor", "value": "100", "part": "R-BARE", "pins": {"1": "v", "2": "o"}}
            ], "nets": [{"name": "gnd", "class": "ground"}], "ports": []}"#,
        )
        .unwrap()
    }

    fn part(id: &str, kind: &str, params: &[(&str, &str)]) -> Part {
        Part {
            id: id.to_owned(),
            kind: kind.to_owned(),
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            ..Part::default()
        }
    }

    fn catalogue() -> Vec<Part> {
        vec![
            part(
                "Q-TEST",
                "npn",
                &[("tj_max", "150"), ("rth_jc", "0.7"), ("rth_ja", "35")],
            ),
            part(
                "Q-TEST-P",
                "pnp",
                &[("tj_max", "150"), ("rth_jc", "0.7"), ("rth_ja", "35")],
            ),
            part(
                "Q-SMALL",
                "npn",
                &[("tj_max", "150"), ("rth_ja", "200"), ("rth_jc", "83")],
            ),
            part(
                "R-TEST",
                "resistor",
                &[
                    ("power", "250m"),
                    ("temp_max", "155"),
                    ("derate_above", "70"),
                ],
            ),
            part("R-BARE", "resistor", &[]),
            part("HS-5", HEATSINK, &[("rth_sa", "5")]),
            part("HS-1.5", HEATSINK, &[("rth_sa", "1.5")]),
            part("HS-0.8", HEATSINK, &[("rth_sa", "0.8")]),
        ]
    }

    fn at_rest(powers: &[(&str, f64)]) -> OperatingPoint {
        OperatingPoint {
            components: powers
                .iter()
                .map(|(reference, power)| {
                    (
                        (*reference).to_owned(),
                        Reading {
                            current: None,
                            power: Some(*power),
                        },
                    )
                })
                .collect(),
            ..OperatingPoint::default()
        }
    }

    fn of<'a>(heat: &'a Heat, reference: &str) -> &'a PartHeat {
        heat.parts
            .iter()
            .find(|part| part.reference == reference)
            .unwrap_or_else(|| panic!("no {reference}"))
    }

    #[test]
    fn a_junction_is_its_power_through_the_resistances_on_record() {
        let (circuit, catalogue) = (circuit(), catalogue());
        let rest = at_rest(&[
            ("Q1", 2.0),
            ("Q2", 2.0),
            ("Q3", 0.3),
            ("R1", 0.1),
            ("R2", 0.3),
            ("R3", 0.3),
        ]);
        // In free air at 25 °C: Q1 is 25 + 2 W x 35 K/W = 95 °C, of 150.
        let heat = derive(&circuit, &catalogue, &Kept::default(), &rest, None);
        let q1 = of(&heat, "Q1");
        assert_eq!(
            (q1.junction, q1.limit, q1.state),
            (Some(95.0), Some(150.0), "fine")
        );
        // (150 - 25) / 35 = 3.57 W it may dissipate so.
        assert!((q1.allowed.unwrap() - 125.0 / 35.0).abs() < 1e-12);
        assert_eq!(
            q1.text,
            "Q1 dissipates 2.00 W at rest, 56 % of what it may take; in free air: its junction at \
             about 95 °C of 150 °C"
        );
        // Q3: 25 + 0.3 x 200 = 85 °C: fine. At 0.55 W it is 135 °C, which
        // is within 25 K of 150: warm, and it is told the sink it needs:
        // (150 - 25 - 25) / 0.55 - 83 - 0.5 = 98.3 K/W.
        assert_eq!(of(&heat, "Q3").junction, Some(85.0));
        let warmer = at_rest(&[("Q3", 0.55)]);
        let heat = derive(&circuit, &catalogue, &Kept::default(), &warmer, None);
        let q3 = of(&heat, "Q3");
        assert_eq!(q3.state, "warm");
        assert!((q3.junction.unwrap() - 135.0).abs() < 1e-9);
        assert!((q3.needs.unwrap() - (100.0 / 0.55 - 83.5)).abs() < 1e-9);
        assert_eq!(
            q3.text,
            "Q3 dissipates 550 mW at rest, 88 % of what it may take; in free air: its junction at \
             about 135 °C of 150 °C, with little to spare; it needs a heatsink of 98.32 K/W or \
             less: HS-5 (5 K/W), HS-1.5 (1.5 K/W), HS-0.8 (0.8 K/W)"
        );
        // And at 0.7 W it is over: 165 °C.
        let hot = at_rest(&[("Q3", 0.7)]);
        let heat = derive(&circuit, &catalogue, &Kept::default(), &hot, None);
        assert_eq!(of(&heat, "Q3").state, "over");
        assert!(heat.over());
    }

    #[test]
    fn a_resistor_is_held_to_its_rating_and_less_in_warm_air() {
        let (circuit, catalogue) = (circuit(), catalogue());
        let rest = at_rest(&[("R1", 0.1), ("R2", 0.3), ("R3", 0.3), ("Q1", 0.01)]);
        let heat = derive(&circuit, &catalogue, &Kept::default(), &rest, None);
        // 0.1 W in a quarter-watt part: fine, with twice to spare.
        assert_eq!(of(&heat, "R1").state, "fine");
        assert_eq!(of(&heat, "R1").allowed, Some(0.25));
        // Nothing chosen, or a record that says no power: said, not
        // guessed. Q1 at 10 mW with a record is fine and listed; one
        // with nothing to hold it to and little power is left out.
        assert_eq!(of(&heat, "R2").state, "unknown");
        assert_eq!(
            of(&heat, "R2").text,
            "R2 dissipates 300 mW at rest; no part is chosen for it, so there is no rating to \
             hold it to"
        );
        assert_eq!(
            of(&heat, "R3").text,
            "R3 dissipates 300 mW at rest; R-BARE's record says no power it may dissipate, so the \
             check could not be made"
        );
        // 0.15 W: within the rating, with less than twice: warm.
        let heat = derive(
            &circuit,
            &catalogue,
            &Kept::default(),
            &at_rest(&[("R1", 0.15)]),
            None,
        );
        assert_eq!(of(&heat, "R1").state, "warm");
        // 0.3 W in it is over.
        let heat = derive(
            &circuit,
            &catalogue,
            &Kept::default(),
            &at_rest(&[("R1", 0.3)]),
            None,
        );
        assert_eq!(of(&heat, "R1").state, "over");
        assert!(
            of(&heat, "R1")
                .text
                .ends_with("it may dissipate 250 mW: under-rated")
        );
        // In air at 100 °C it may take 0.25 x (155 - 100) / (155 - 70):
        // 0.162 W, and 0.2 W is then too much.
        let warm_air = Kept {
            ambient: Some(100.0),
            ..Kept::default()
        };
        let heat = derive(
            &circuit,
            &catalogue,
            &warm_air,
            &at_rest(&[("R1", 0.2)]),
            None,
        );
        let r1 = of(&heat, "R1");
        assert!((r1.allowed.unwrap() - 0.25 * 55.0 / 85.0).abs() < 1e-12);
        assert_eq!(r1.state, "over");
        assert!(
            r1.text
                .contains("it may dissipate 162 mW in air at 100 °C (it is rated 250 mW)")
        );
    }

    #[test]
    fn devices_on_one_heatsink_share_its_rise() {
        let (circuit, catalogue) = (circuit(), catalogue());
        // Q1 and Q2, 20 W each under signal and 2 W at rest, on one sink
        // of 1.5 K/W in air at 30 °C, a washer of 0.5 K/W under each.
        let rest = at_rest(&[("Q1", 2.0), ("Q2", 2.0)]);
        let under: BTreeMap<String, Under> = [("Q1", 20.0), ("Q2", 20.0)]
            .into_iter()
            .map(|(reference, power)| (reference.to_owned(), Under { power, level: 0.64 }))
            .collect();
        let kept = Kept {
            ambient: Some(30.0),
            sinks: vec![Sink {
                name: "main".to_owned(),
                devices: vec!["Q1".to_owned(), "Q2".to_owned()],
                part: None,
                rth: Some(1.5),
                interface: None,
                outside: false,
            }],
            ..Kept::default()
        };
        let heat = derive(&circuit, &catalogue, &kept, &rest, Some(&under));
        // The sink: 30 + 1.5 x 40 = 90 °C. Each case 90 + 20 x 0.5 = 100,
        // each junction 100 + 20 x 0.7 = 114 °C of 150: fine, by 36 K.
        let sink = &heat.sinks[0];
        assert_eq!((sink.power, sink.temperature), (40.0, Some(90.0)));
        let q1 = of(&heat, "Q1");
        assert_eq!(
            (q1.case, q1.junction, q1.state),
            (Some(100.0), Some(114.0), "fine")
        );
        // The most the sink may be: (150 - 25 - 30 - 20 x 1.2) / 40 =
        // 1.775 K/W.
        assert!((sink.needed.unwrap() - 71.0 / 40.0).abs() < 1e-12);
        assert_eq!(sink.state, "fine");
        assert_eq!(
            sink.text,
            "main holds Q1, Q2 and takes 40.0 W; at 1.5 K/W it is at about 90 °C; it needs 1.77 \
             K/W or less, for Q1"
        );
        assert_eq!(
            q1.text,
            "Q1 dissipates 20.0 W under signal at 0.64 of its level (2.00 W at rest), 70 % of what \
             it may take; on main: its case at about 100 °C, its junction at about 114 °C of \
             150 °C"
        );
        // As it is marked on a drawing: the share is the junction's rise
        // of the rise it may have, (114 - 30) / (150 - 30), in the third
        // step, with the sink it is on; and the sink is among what takes
        // the heat away, its rise an estimate.
        let signal = Kept {
            signal: Some(Signal::Sine {
                frequency: "1k".into(),
                amplitude: "3.5".into(),
            }),
            levels: vec![1.0, 0.64],
            ..kept.clone()
        };
        let marks = crate::mark::marks(&circuit, &heat, None, &signal, false);
        let mark = marks.of("Q1").unwrap();
        assert_eq!((mark.band, mark.state), (Some(2), "fine"));
        assert_eq!(
            mark.lines,
            ["20.0 W · 70 % of 28.6 W", "→ main · 114 °C of 150 °C"]
        );
        assert_eq!(mark.classes("sch", false), "heat sch b2 fine");
        let away = &marks.away[0];
        assert_eq!((away.what, away.name.as_str()), ("heatsink", "main"));
        assert_eq!(away.short, "Q1, Q2 · 40.0 W · 1.5 K/W · +60 K → 90 °C");
        assert!(away.estimate);
        // What the figures are for: the signal and its levels, the
        // supply, the air.
        assert_eq!(
            marks.conditions,
            [
                "at rest and under signal, the more of the two: a sine of 3.5 V peak at 1k Hz, \
                 at 100 %, 64 % of its level, the worst for each part",
                "no supply",
                "air at 30 °C"
            ]
        );
        // From a run of a circuit that has changed since, every figure
        // is what it was.
        let old = crate::mark::marks(&circuit, &heat, None, &signal, true);
        assert!(old.stale);
        assert_eq!(
            old.of("Q1").unwrap().lines,
            [
                "was 20.0 W · 70 % of 28.6 W",
                "→ main · was 114 °C of 150 °C"
            ]
        );
        assert_eq!(
            old.of("Q1").unwrap().classes("pcb", true),
            "heat pcb b2 fine stale"
        );
        assert!(old.away[0].short.ends_with("was +60 K → 90 °C"));
        // A sink of 2.5 K/W is not enough: 30 + 100 = 130, junction 154.
        let mut small = kept.clone();
        small.sinks[0].rth = Some(2.5);
        let heat = derive(&circuit, &catalogue, &small, &rest, Some(&under));
        assert_eq!(heat.sinks[0].state, "over");
        assert_eq!(of(&heat, "Q1").junction, Some(154.0));
        assert_eq!(of(&heat, "Q1").state, "over");
        assert!(
            heat.sinks[0].text.ends_with(
                "it needs 1.77 K/W or less, for Q1, and has more; of the catalogue: \
                            HS-1.5 (1.5 K/W), HS-0.8 (0.8 K/W)"
            ),
            "{}",
            heat.sinks[0].text
        );
        // With no resistance said, what it needs is still said.
        let mut unsaid = kept.clone();
        unsaid.sinks[0].rth = None;
        let heat = derive(&circuit, &catalogue, &unsaid, &rest, Some(&under));
        assert_eq!(heat.sinks[0].state, "unknown");
        assert_eq!(
            heat.sinks[0].candidates,
            ["HS-1.5 (1.5 K/W)", "HS-0.8 (0.8 K/W)"]
        );
        assert_eq!(of(&heat, "Q1").junction, None);
        // What it rests on is said with it.
        assert!(heat.assumptions[0].contains("30 °C"));
        assert!(
            heat.text()
                .contains("resting on:\n  the air about the parts is at 30 °C\n")
        );
    }

    #[test]
    fn what_is_kept_is_changed_by_operations_and_written_one_way() {
        let (circuit, catalogue) = (circuit(), catalogue());
        let kept = Kept::default();
        let change = |kept: &Kept, op: serde_json::Value| {
            kept.changed_by(&circuit, &catalogue, &serde_json::from_value(op).unwrap())
        };
        let (kept, said) =
            change(&kept, serde_json::json!({"op": "ambient", "celsius": 40})).unwrap();
        assert_eq!(said, "the air is at 40 °C");
        let (kept, said) = change(
            &kept,
            serde_json::json!({"op": "sink", "name": "main", "devices": ["Q1", "Q2"], "part": "hs-1.5"}),
        )
        .unwrap();
        assert_eq!(said, "the heatsink main holds Q1, Q2");
        assert_eq!(kept.sinks[0].part.as_deref(), Some("HS-1.5"));
        // A device goes on one sink.
        let (kept, _) = change(
            &kept,
            serde_json::json!({"op": "sink", "name": "small", "devices": ["Q2"], "rth": 12}),
        )
        .unwrap();
        assert_eq!(kept.sinks[0].devices, ["Q1"]);
        let (kept, _) = change(
            &kept,
            serde_json::json!({"op": "signal", "signal": {"kind": "sine", "frequency": "1k", "amplitude": "1"}}),
        )
        .unwrap();
        let text = kept.to_json();
        assert_eq!(Kept::from_json(&text).unwrap(), {
            let mut sorted = kept.clone();
            sorted.sinks.sort_by(|a, b| a.name.cmp(&b.name));
            sorted
        });
        assert!(
            text.starts_with("{\n  \"format\": 1,\n  \"ambient\": 40.0,"),
            "{text}"
        );
        for (op, wanted) in [
            (
                serde_json::json!({"op": "ambient", "celsius": 400}),
                "from -40 to 100",
            ),
            (
                serde_json::json!({"op": "sink", "name": "a", "devices": ["Q9"]}),
                "there is no Q9 in the circuit",
            ),
            (
                serde_json::json!({"op": "sink", "name": "a", "devices": ["Q1"], "part": "R-TEST"}),
                "R-TEST is a resistor, not a heatsink",
            ),
            (
                serde_json::json!({"op": "sink", "name": "a", "devices": ["Q1"], "part": "HS-9"}),
                "the catalogue has no part `HS-9`",
            ),
            (
                serde_json::json!({"op": "sink", "name": "a b", "devices": ["Q1"]}),
                "a heatsink's name is",
            ),
            (
                serde_json::json!({"op": "sink", "name": "a", "devices": []}),
                "has no device on it",
            ),
            (
                serde_json::json!({"op": "sink", "name": "a", "devices": ["Q1"], "rth": 0}),
                "in kelvin a watt, above 0",
            ),
            (
                serde_json::json!({"op": "unsink", "name": "none"}),
                "there is no heatsink `none`",
            ),
            (
                serde_json::json!({"op": "signal", "signal": {"kind": "step", "from": "0", "to": "1"}}),
                "under a sine",
            ),
            (
                serde_json::json!({"op": "signal", "signal": {"kind": "sine", "frequency": "1k", "amplitude": "1"}, "levels": [1.5]}),
                "shares of the signal's amplitude",
            ),
        ] {
            let said = change(&kept, op.clone()).unwrap_err();
            assert!(said.contains(wanted), "{op}: {said}");
        }
        assert!(
            Kept::from_json("{\"format\": 2}")
                .unwrap_err()
                .contains("format 2")
        );
    }
}
