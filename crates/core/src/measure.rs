//! Measurements: the numbers an agent reasons from, what they are kept
//! with, the targets a project sets for them, and two sets side by side.
//!
//! A measurement is one number about a circuit: its gain at a frequency,
//! where it clips. What is measured together under the same conditions
//! is a set (`Measurement`), kept with the hash of the circuit it was
//! made on and the commit of the projects repository, so that "what did
//! this change do" has an answer. Nothing here runs anything: the
//! backend makes the numbers (`daudio-server`'s `measure`) from the
//! analyses.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ProjectPath;
use crate::analysis::Amount;
use crate::circuit::{Setting, Termination, Unit, parse_quantity};
use crate::results::eng;

/// The file of a project that holds its targets.
pub const FILE: &str = "targets.json";

/// The runs a quantity comes from: the quantities of one group are made
/// together, and a group nobody asked for is not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// The circuit at rest.
    Rest,
    /// A small signal over frequency.
    Response,
    /// A sine at the level.
    Sine,
    /// Sines of rising level, to where the output stops following.
    Clipping,
    /// Noise over the audio band.
    Noise,
}

/// Something that can be measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity {
    pub name: &'static str,
    /// `dB`, `%`, `V`, `A`, `W`, `Hz` or `ohm`.
    pub unit: &'static str,
    pub group: Group,
    /// Whether there is one for each of several things, named after a
    /// dot: `dissipation.Q1`.
    pub each: bool,
    pub about: &'static str,
}

const fn quantity_of(
    name: &'static str,
    unit: &'static str,
    group: Group,
    about: &'static str,
) -> Quantity {
    Quantity {
        name,
        unit,
        group,
        each: false,
        about,
    }
}

/// Everything that can be measured, in the order it is listed.
pub const QUANTITIES: [Quantity; 23] = [
    quantity_of(
        "gain",
        "dB",
        Group::Response,
        "the gain from the input to the output at `frequency`",
    ),
    quantity_of(
        "low_corner",
        "Hz",
        Group::Response,
        "where the response is 3 dB under its largest, on the low side",
    ),
    quantity_of(
        "high_corner",
        "Hz",
        Group::Response,
        "where the response is 3 dB under its largest, on the high side",
    ),
    quantity_of(
        "bandwidth",
        "Hz",
        Group::Response,
        "from the low corner to the high one",
    ),
    quantity_of(
        "input_impedance",
        "ohm",
        Group::Response,
        "what the source sees at `frequency`",
    ),
    quantity_of(
        "output_impedance",
        "ohm",
        Group::Response,
        "what the load sees at `frequency`",
    ),
    quantity_of(
        "thd",
        "%",
        Group::Sine,
        "the harmonics together against the fundamental, for a sine of `frequency` at `level`",
    ),
    Quantity {
        name: "harmonic",
        unit: "dB",
        group: Group::Sine,
        each: true,
        about: "each harmonic against the fundamental: `harmonic.2` to `harmonic.5`",
    },
    quantity_of(
        "output_level",
        "V",
        Group::Sine,
        "the fundamental at the output, by root mean square",
    ),
    quantity_of(
        "output_power",
        "W",
        Group::Sine,
        "that level into the load's resistance",
    ),
    quantity_of(
        "input_level",
        "V",
        Group::Sine,
        "the source's own peak voltage the sine was measured at: `level`, or what `power` needed",
    ),
    quantity_of(
        "clipping",
        "V",
        Group::Clipping,
        "the source's peak voltage at which the distortion reaches `clips_at` (1 %)",
    ),
    quantity_of(
        "headroom",
        "dB",
        Group::Clipping,
        "how far `level` is under where it clips",
    ),
    quantity_of(
        "max_output",
        "V",
        Group::Clipping,
        "the output where it clips, by root mean square",
    ),
    quantity_of(
        "max_power",
        "W",
        Group::Clipping,
        "that into the load's resistance",
    ),
    quantity_of(
        "noise",
        "V",
        Group::Noise,
        "the noise at the output from 20 Hz to 20 kHz, by root mean square",
    ),
    quantity_of(
        "input_noise",
        "V",
        Group::Noise,
        "that noise as a signal at the input",
    ),
    quantity_of(
        "signal_to_noise",
        "dB",
        Group::Noise,
        "the output at `level` over the noise",
    ),
    quantity_of(
        "supply_current",
        "A",
        Group::Rest,
        "what the supplies give together at rest",
    ),
    quantity_of(
        "supply_power",
        "W",
        Group::Rest,
        "the power the supplies give at rest",
    ),
    quantity_of(
        "output_rest",
        "V",
        Group::Rest,
        "the direct voltage the output rests at",
    ),
    Quantity {
        name: "supply",
        unit: "A",
        group: Group::Rest,
        each: true,
        about: "the current of each supply at rest: `supply.V1`",
    },
    Quantity {
        name: "dissipation",
        unit: "W",
        group: Group::Rest,
        each: true,
        about: "what each part dissipates at rest, where that is a milliwatt or more: \
                `dissipation.Q1`",
    },
];

/// The quantity a name is of: `gain`, or `dissipation.Q1` for the one of
/// a part.
pub fn quantity(name: &str) -> Option<&'static Quantity> {
    let (kind, subject) = match name.split_once('.') {
        Some((kind, subject)) => (kind, Some(subject)),
        None => (name, None),
    };
    QUANTITIES
        .iter()
        .find(|quantity| quantity.name == kind)
        .filter(|quantity| match subject {
            None => true,
            Some(subject) => quantity.each && !subject.is_empty(),
        })
}

/// A value in a unit as a reader wants it: `20.1 dB`, `0.032 %`, `4.7 kΩ`.
pub fn written(value: f64, unit: &str) -> String {
    match unit {
        "dB" => format!("{value:+.1} dB").replace('+', ""),
        "%" if value.abs() >= 10.0 => format!("{value:.1} %"),
        "%" if value.abs() >= 1.0 => format!("{value:.2} %"),
        "%" if value.abs() >= 0.01 => format!("{value:.3} %"),
        "%" => format!("{value:.4} %"),
        "ohm" => eng(value, "Ω"),
        unit => eng(value, unit),
    }
}

/// Reads a value written in a unit: `20dB`, `0.1%`, `4k7`, `1W`.
pub fn read(text: &str, unit: &str) -> Option<f64> {
    let text = text.trim();
    let plain = |suffix: &str| {
        let body = text.strip_suffix(suffix).unwrap_or(text).trim();
        body.parse::<f64>().ok().filter(|value| value.is_finite())
    };
    match unit {
        "dB" => plain("dB"),
        "%" => plain("%"),
        "V" => parse_quantity(text, Unit::Volt),
        "A" => parse_quantity(text, Unit::Ampere),
        "W" => parse_quantity(text, Unit::Watt),
        "Hz" => parse_quantity(text, Unit::Hertz),
        "ohm" => parse_quantity(text, Unit::Ohm),
        _ => None,
    }
}

/// What a set of measurements is made under. Whatever is not said is the
/// usual: 1 kHz, 100 mV, the circuit's own ports and controls.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conditions {
    /// Where the gain and the impedances are read, and the sine's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency: Option<Amount>,
    /// The source's own peak voltage for the sine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Amount>,
    /// In place of `level`: the output power into the load to measure
    /// the sine at. The level that gives it is found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<Amount>,
    /// The distortion that counts as clipping: `1%`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clips_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// What drives the input and what the output drives, where other
    /// than the circuit's ports say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<Termination>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<Termination>,
    /// Controls held somewhere else than the circuit has them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub controls: BTreeMap<String, Setting>,
}

impl Conditions {
    pub const FREQUENCY: f64 = 1000.0;
    pub const LEVEL: f64 = 0.1;
    pub const CLIPS_AT: f64 = 1.0;

    /// What is wrong with them, a line for each.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut positive = |name: &str, amount: Option<&Amount>, unit: Unit| {
            if let Some(amount) = amount
                && parse_quantity(&amount.0, unit).is_none_or(|value| value <= 0.0)
            {
                problems.push(format!(
                    "`{name}` is `{}`, which is not a {} above nothing; write it like {}",
                    amount.0,
                    unit.quantity(),
                    unit.examples()
                ));
            }
        };
        positive("frequency", self.frequency.as_ref(), Unit::Hertz);
        positive("level", self.level.as_ref(), Unit::Volt);
        positive("power", self.power.as_ref(), Unit::Watt);
        if self.level.is_some() && self.power.is_some() {
            problems.push(
                "`level` and `power` both say how large the sine is: give one of them".to_owned(),
            );
        }
        if let Some(text) = &self.clips_at
            && read(text, "%").is_none_or(|percent| !(0.01..=30.0).contains(&percent))
        {
            problems.push(format!(
                "`clips_at` is `{text}`; it is the distortion that counts as clipping, from \
                 0.01% to 30%"
            ));
        }
        problems
    }

    pub fn frequency(&self) -> f64 {
        self.frequency
            .as_ref()
            .and_then(|amount| parse_quantity(&amount.0, Unit::Hertz))
            .unwrap_or(Self::FREQUENCY)
    }

    pub fn level(&self) -> f64 {
        self.level
            .as_ref()
            .and_then(|amount| parse_quantity(&amount.0, Unit::Volt))
            .unwrap_or(Self::LEVEL)
    }

    pub fn power(&self) -> Option<f64> {
        self.power
            .as_ref()
            .and_then(|amount| parse_quantity(&amount.0, Unit::Watt))
    }

    /// The distortion that counts as clipping, in percent.
    pub fn clips_at(&self) -> f64 {
        self.clips_at
            .as_deref()
            .and_then(|text| read(text, "%"))
            .unwrap_or(Self::CLIPS_AT)
    }

    /// The one way they are written, to keep them by: the same
    /// conditions are the same text, however they were given. The usual
    /// values said outright are left out, but for the level, and amounts
    /// are in base units.
    pub fn key(&self) -> String {
        let amount = |value: f64| Amount(format!("{value}"));
        let plain = Self {
            frequency: Some(self.frequency())
                .filter(|hertz| *hertz != Self::FREQUENCY)
                .map(amount),
            level: match self.power() {
                Some(_) => None,
                // A level that is given is kept, the usual one too:
                // with none given the sine is the circuit's input's
                // own where it states one, and that is another
                // measuring.
                None => self.level.as_ref().map(|_| amount(self.level())),
            },
            power: self.power().map(amount),
            clips_at: Some(self.clips_at())
                .filter(|percent| *percent != Self::CLIPS_AT)
                .map(|percent| format!("{percent}%")),
            ..self.clone()
        };
        serde_json::to_string(&plain).expect("conditions are plain data")
    }

    /// The sine's peak voltage at the source: the one given, else the
    /// one the circuit's input states (`stated`), else [`Self::LEVEL`],
    /// which is ours.
    pub fn level_at(&self, stated: Option<f64>) -> f64 {
        match &self.level {
            Some(_) => self.level(),
            None => stated.unwrap_or(Self::LEVEL),
        }
    }

    /// In words: `1 kHz, 100 mV peak, RV1 at 0.5`. Where they give no
    /// level it is the circuit's to say, and they cannot.
    pub fn said(&self) -> String {
        self.said_at(None)
    }

    /// In words, for a measuring whose sine was `sine` at its peak.
    pub fn said_at(&self, sine: Option<f64>) -> String {
        let mut said = vec![eng(self.frequency(), "Hz")];
        said.push(match (self.power(), &self.level, sine) {
            (Some(watts), ..) => format!("{} into the load", eng(watts, "W")),
            (None, Some(_), _) => format!("{} peak", eng(self.level(), "V")),
            (None, None, Some(sine)) => format!("{} peak", eng(sine, "V")),
            (None, None, None) => format!(
                "the level the input states, or {} peak where it states none",
                eng(Self::LEVEL, "V")
            ),
        });
        if self.clips_at() != Self::CLIPS_AT {
            said.push(format!("clipping at {} %", self.clips_at()));
        }
        if let Some(input) = &self.input {
            said.push(format!("into {input}"));
        }
        if let Some(output) = &self.output {
            said.push(format!("at {output}"));
        }
        if let Some(driver) = &self.driver {
            said.push(format!("driven by a {} source", driver.kind));
        }
        if let Some(load) = &self.load {
            said.push(match &load.resistance {
                Some(resistance) => format!("into a {} load of {resistance}", load.kind),
                None => format!("into a {} load", load.kind),
            });
        }
        for (control, setting) in &self.controls {
            said.push(format!("{control} at {setting}"));
        }
        said.join(", ")
    }
}

/// One number that was measured.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    /// `gain`, `dissipation.Q1`.
    pub quantity: String,
    pub value: f64,
    pub unit: String,
    /// What a reader should know of it: `the level that gives 1 W`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl Measured {
    pub fn new(quantity: &str, value: f64, unit: &str) -> Self {
        Self {
            quantity: quantity.to_owned(),
            value,
            unit: unit.to_owned(),
            note: String::new(),
        }
    }

    #[must_use]
    pub fn noted(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    /// `gain: 20.1 dB`.
    pub fn line(&self) -> String {
        let mut line = format!("{}: {}", self.quantity, written(self.value, &self.unit));
        if !self.note.is_empty() {
            line.push_str(&format!(" ({})", self.note));
        }
        line
    }
}

/// What was measured together, and what of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    pub project: ProjectPath,
    /// Its place in the project's history: 1 for the first that was kept.
    /// Nothing for one that is not kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<u32>,
    /// The hash of the circuit's netlist: the same circuit is the same
    /// hash, wherever its parts are drawn.
    pub circuit: String,
    /// The commit of the projects repository it was made at; empty where
    /// there is none.
    #[serde(default)]
    pub revision: String,
    /// Whether the circuit was other than that commit has it.
    #[serde(default)]
    pub changed: bool,
    /// The day it was first made.
    #[serde(default)]
    pub day: String,
    #[serde(default)]
    pub conditions: Conditions,
    pub values: Vec<Measured>,
    /// What could not be measured, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

impl Measurement {
    pub fn value(&self, quantity: &str) -> Option<&Measured> {
        self.values.iter().find(|value| value.quantity == quantity)
    }

    /// `#3 a1b2c3d4 (changed since) 2027-01-31: 1 kHz, 100 mV peak`.
    pub fn heading(&self) -> String {
        let mut heading = match self.serial {
            Some(serial) => format!("#{serial} "),
            None => String::new(),
        };
        heading.push_str(&format!("circuit {}", short(&self.circuit)));
        if self.revision.is_empty() {
            heading.push_str(", no commit");
        } else {
            heading.push_str(&format!(", commit {}", short(&self.revision)));
            if self.changed {
                heading.push_str(" and changed since");
            }
        }
        if !self.day.is_empty() {
            heading.push_str(&format!(", {}", self.day));
        }
        // The sine's level where the conditions give none: what was
        // measured going in, which is the input's own or the usual.
        let sine = self.value("input_level").map(|input| input.value);
        heading.push_str(&format!(": {}", self.conditions.said_at(sine)));
        heading
    }

    pub fn text(&self) -> String {
        let mut text = format!("{}\n", self.heading());
        for value in &self.values {
            text.push_str(&format!("  {}\n", value.line()));
        }
        for missing in &self.missing {
            text.push_str(&format!("  not measured: {missing}\n"));
        }
        text
    }
}

/// The first of a hash, as git shows one.
pub fn short(hash: &str) -> &str {
    hash.get(..hash.len().min(10)).unwrap_or(hash)
}

/// What a project wants a quantity to be.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    /// What to call it: `gain`, `thd at 1 W`.
    pub name: String,
    /// The quantity: `gain`, `thd`, `dissipation.Q1`.
    pub measure: String,
    /// The value it should have, with `within`: `20dB` and `1dB`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is: Option<String>,
    /// How far from `is` it may be, in the quantity's unit, or as a part
    /// of `is`: `5%`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
    /// What it should be under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
    /// What it should be over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<String>,
    /// What it is measured under, where other than the usual.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub conditions: Conditions,
}

fn is_usual(conditions: &Conditions) -> bool {
    *conditions == Conditions::default()
}

/// The lowest and the highest a target allows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bound {
    pub low: Option<f64>,
    pub high: Option<f64>,
}

/// Why a name is not one for a target, if it is not.
pub fn name_problem(name: &str) -> Option<String> {
    let fine = !name.is_empty()
        && name.len() <= 60
        && name == name.trim()
        && name.chars().all(|c| !c.is_control());
    (!fine)
        .then(|| format!("`{name}` is not a name for a target: a few words, at most 60 characters"))
}

impl Target {
    /// The lowest and highest it allows, or what is wrong with how it is
    /// written.
    pub fn bound(&self) -> Result<Bound, String> {
        let Some(quantity) = quantity(&self.measure) else {
            return Err(format!(
                "`{}` is not something that is measured: {}",
                self.measure,
                QUANTITIES
                    .iter()
                    .map(|quantity| quantity.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        };
        if quantity.each && !self.measure.contains('.') {
            return Err(format!(
                "`{0}` is one for each of several: say which, like `{0}.{1}`",
                self.measure,
                if quantity.name == "harmonic" {
                    "2"
                } else {
                    "Q1"
                }
            ));
        }
        let unit = quantity.unit;
        let value = |name: &str, text: &str| {
            read(text, unit).ok_or_else(|| {
                format!(
                    "`{name}` is `{text}`, which is not a value in {}: write it like `{}`",
                    if unit == "ohm" { "ohms" } else { unit },
                    example(unit)
                )
            })
        };
        match (&self.is, &self.within, &self.under, &self.over) {
            (Some(is), within, None, None) => {
                let centre = value("is", is)?;
                let Some(within) = within else {
                    return Err(format!(
                        "`is` needs `within`: how far from {is} it may be, like `{}` or `5%`",
                        example(unit)
                    ));
                };
                let by = match within.trim().strip_suffix('%') {
                    Some(part) if unit != "%" => part
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|part| part.is_finite() && *part >= 0.0)
                        .map(|part| centre.abs() * part / 100.0)
                        .ok_or_else(|| format!("`within` is `{within}`, which is not a part"))?,
                    _ => value("within", within)?.abs(),
                };
                Ok(Bound {
                    low: Some(centre - by),
                    high: Some(centre + by),
                })
            }
            (None, None, under, over) if under.is_some() || over.is_some() => {
                let high = under
                    .as_deref()
                    .map(|text| value("under", text))
                    .transpose()?;
                let low = over
                    .as_deref()
                    .map(|text| value("over", text))
                    .transpose()?;
                if let (Some(low), Some(high)) = (low, high)
                    && low >= high
                {
                    return Err("`over` is not under `under`: nothing would pass".to_owned());
                }
                Ok(Bound { low, high })
            }
            (None, Some(_), ..) => Err("`within` goes with `is`".to_owned()),
            (Some(_), ..) => Err("give `is` with `within`, or `under` and `over`: not \
                                  both"
                .to_owned()),
            _ => Err(
                "say what it should be: `is` with `within`, or `under`, or `over`, or both of \
                 those"
                    .to_owned(),
            ),
        }
    }

    /// What is wrong with it, a line for each.
    pub fn problems(&self) -> Vec<String> {
        let mut problems: Vec<String> = name_problem(&self.name).into_iter().collect();
        if let Err(problem) = self.bound() {
            problems.push(problem);
        }
        problems.append(&mut self.conditions.problems());
        problems
    }

    /// `gain 20.0 dB ± 1.0 dB`, `thd under 0.100 %`.
    pub fn wanted(&self) -> String {
        let unit = quantity(&self.measure).map_or("", |quantity| quantity.unit);
        let Ok(bound) = self.bound() else {
            return self.measure.clone();
        };
        let wanted = match (bound.low, bound.high, &self.is) {
            (Some(low), Some(high), Some(_)) => format!(
                "{} ± {}",
                written((low + high) / 2.0, unit),
                written((high - low) / 2.0, unit)
            ),
            (Some(low), Some(high), None) => {
                format!("from {} to {}", written(low, unit), written(high, unit))
            }
            (None, Some(high), _) => format!("under {}", written(high, unit)),
            (Some(low), None, _) => format!("over {}", written(low, unit)),
            (None, None, _) => String::new(),
        };
        format!("{} {wanted}", self.measure)
    }
}

fn example(unit: &str) -> &'static str {
    match unit {
        "dB" => "1dB",
        "%" => "0.1%",
        "V" => "100mV",
        "A" => "10mA",
        "W" => "1W",
        "Hz" => "20kHz",
        _ => "10k",
    }
}

/// The targets of a project: what `targets.json` holds.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Targets {
    pub version: u32,
    #[serde(default)]
    pub targets: Vec<Target>,
}

impl Targets {
    pub const VERSION: u32 = 1;

    pub fn empty() -> Self {
        Self {
            version: Self::VERSION,
            targets: Vec::new(),
        }
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let targets: Self = serde_json::from_str(text)
            .map_err(|error| format!("{FILE} cannot be read: {error}"))?;
        if targets.version != Self::VERSION {
            return Err(format!(
                "{FILE} is version {}, and this reads version {}",
                targets.version,
                Self::VERSION
            ));
        }
        Ok(targets)
    }

    /// The one way the file is written.
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("targets are plain data");
        text.push('\n');
        text
    }

    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for (n, target) in self.targets.iter().enumerate() {
            for problem in target.problems() {
                problems.push(format!("{}: {problem}", target.name));
            }
            if self.targets[..n]
                .iter()
                .any(|other| other.name == target.name)
            {
                problems.push(format!("there are two targets called `{}`", target.name));
            }
        }
        problems
    }

    /// With a target put in place of the one of its name, or added.
    pub fn with(&self, target: Target) -> Result<Self, String> {
        let problems = target.problems();
        if !problems.is_empty() {
            return Err(problems.join("; "));
        }
        let mut targets = self.clone();
        match targets
            .targets
            .iter_mut()
            .find(|old| old.name == target.name)
        {
            Some(old) => *old = target,
            None => targets.targets.push(target),
        }
        Ok(targets)
    }

    /// Without the target of a name.
    pub fn without(&self, name: &str) -> Result<Self, String> {
        if !self.targets.iter().any(|target| target.name == name) {
            return Err(format!("there is no target `{name}`"));
        }
        let mut targets = self.clone();
        targets.targets.retain(|target| target.name != name);
        Ok(targets)
    }

    /// The conditions the targets are measured under, each once, with
    /// the quantities wanted under it.
    pub fn plan(&self) -> Vec<(Conditions, Vec<String>)> {
        let mut plan: Vec<(Conditions, Vec<String>)> = Vec::new();
        for target in &self.targets {
            let at = match plan
                .iter()
                .position(|(conditions, _)| conditions.key() == target.conditions.key())
            {
                Some(at) => at,
                None => {
                    plan.push((target.conditions.clone(), Vec::new()));
                    plan.len() - 1
                }
            };
            if !plan[at].1.contains(&target.measure) {
                plan[at].1.push(target.measure.clone());
            }
        }
        plan
    }
}

/// Whether a target is met.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Pass,
    Fail,
    /// There was nothing to hold against it.
    Unknown,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "FAIL",
            Self::Unknown => "not measured",
        }
    }
}

/// A target held against what was measured.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub target: String,
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// `pass  gain: 20.3 dB (wanted gain 20.0 dB ± 1.0 dB)`.
    pub text: String,
}

/// Holds a target against the measurement made under its conditions.
pub fn check(target: &Target, measurement: Option<&Measurement>) -> Verdict {
    let unit = quantity(&target.measure).map_or("", |quantity| quantity.unit);
    let found = measurement.and_then(|measurement| measurement.value(&target.measure));
    let (state, said) = match (target.bound(), found) {
        (Err(problem), _) => (State::Unknown, problem),
        (Ok(_), None) => {
            // What could not be had is said for the quantities it took
            // with it, by name: `thd, harmonic: the reason`.
            let kind = target.measure.split('.').next().unwrap_or_default();
            let why = measurement
                .and_then(|measurement| {
                    measurement.missing.iter().find(|missing| {
                        missing.split_once(": ").is_some_and(|(names, _)| {
                            names
                                .split(", ")
                                .any(|name| name == target.measure || name == kind)
                        })
                    })
                })
                .and_then(|missing| missing.split_once(": "))
                .map(|(_, reason)| reason.to_owned())
                .unwrap_or_else(|| format!("{} was not measured", target.measure));
            (State::Unknown, why)
        }
        (Ok(bound), Some(found)) => {
            let fine = bound.low.is_none_or(|low| found.value >= low)
                && bound.high.is_none_or(|high| found.value <= high);
            (
                if fine { State::Pass } else { State::Fail },
                written(found.value, unit),
            )
        }
    };
    let mut text = format!(
        "{}  {}: {said} (wanted {}",
        state.word(),
        target.name,
        target.wanted()
    );
    if !is_usual(&target.conditions) {
        text.push_str(&format!(", {}", target.conditions.said()));
    }
    text.push(')');
    Verdict {
        target: target.name.clone(),
        state,
        value: found.map(|found| found.value),
        text,
    }
}

/// One quantity in two measurements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Compared {
    pub quantity: String,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<f64>,
}

impl Compared {
    /// How B differs from A: in decibels for a level, in times for a
    /// distortion, as a part for anything else. Nothing where it does not differ, or one is absent.
    pub fn change(&self) -> String {
        let (Some(a), Some(b)) = (self.a, self.b) else {
            return String::new();
        };
        if a == b {
            return String::new();
        }
        match self.unit.as_str() {
            "dB" => format!("{:+.1} dB", b - a),
            _ if a == 0.0 => String::new(),
            // A part of a part reads badly: how many times as much.
            "%" => {
                let times = b / a;
                if (times - 1.0).abs() < 0.005 {
                    String::new()
                } else if times >= 10.0 {
                    format!("×{times:.0}")
                } else {
                    format!("×{times:.2}")
                }
            }
            _ => {
                let part = (b / a - 1.0) * 100.0;
                if part.abs() < 0.05 {
                    String::new()
                } else if part.abs() >= 1000.0 {
                    format!("×{:.1}", b / a)
                } else {
                    format!("{part:+.1} %")
                }
            }
        }
    }
}

/// Two measurements side by side: every quantity either has, in the
/// order of the first and then what only the second has.
pub fn compare(a: &Measurement, b: &Measurement) -> Vec<Compared> {
    let mut rows: Vec<Compared> = a
        .values
        .iter()
        .map(|value| Compared {
            quantity: value.quantity.clone(),
            unit: value.unit.clone(),
            a: Some(value.value),
            b: b.value(&value.quantity).map(|other| other.value),
        })
        .collect();
    for value in &b.values {
        if a.value(&value.quantity).is_none() {
            rows.push(Compared {
                quantity: value.quantity.clone(),
                unit: value.unit.clone(),
                a: None,
                b: Some(value.value),
            });
        }
    }
    rows
}

/// A comparison as a table of text, under what each side is.
pub fn table(a: &str, b: &str, rows: &[Compared]) -> String {
    let cell =
        |value: Option<f64>, unit: &str| value.map_or_else(|| "-".to_owned(), |v| written(v, unit));
    let lines: Vec<[String; 4]> = rows
        .iter()
        .map(|row| {
            [
                row.quantity.clone(),
                cell(row.a, &row.unit),
                cell(row.b, &row.unit),
                row.change(),
            ]
        })
        .collect();
    let width = |column: usize, heading: &str| {
        lines
            .iter()
            .map(|line| line[column].chars().count())
            .chain([heading.chars().count()])
            .max()
            .unwrap_or(0)
    };
    let widths = [width(0, ""), width(1, "A"), width(2, "B")];
    let mut text = format!("A: {a}\nB: {b}\n");
    let row = |cells: [&str; 4]| {
        format!(
            "{:<w0$}  {:>w1$}  {:>w2$}  {}",
            cells[0],
            cells[1],
            cells[2],
            cells[3],
            w0 = widths[0],
            w1 = widths[1],
            w2 = widths[2]
        )
        .trim_end()
        .to_owned()
    };
    text.push_str(&row(["", "A", "B", "change"]));
    text.push('\n');
    for line in &lines {
        text.push_str(&row([&line[0], &line[1], &line[2], &line[3]]));
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(json: &str) -> Target {
        serde_json::from_str(json).unwrap()
    }

    fn measurement(values: &[(&str, f64, &str)]) -> Measurement {
        Measurement {
            project: ProjectPath::parse("amp").unwrap(),
            serial: Some(1),
            circuit: "0123456789abcdef".to_owned(),
            revision: String::new(),
            changed: false,
            day: "2027-01-31".to_owned(),
            conditions: Conditions::default(),
            values: values
                .iter()
                .map(|(quantity, value, unit)| Measured::new(quantity, *value, unit))
                .collect(),
            missing: Vec::new(),
        }
    }

    #[test]
    fn a_value_is_written_and_read_in_its_unit() {
        assert_eq!(written(20.06, "dB"), "20.1 dB");
        assert_eq!(written(-3.0, "dB"), "-3.0 dB");
        assert_eq!(written(0.0312, "%"), "0.031 %");
        assert_eq!(written(4.2, "%"), "4.20 %");
        assert_eq!(written(4700.0, "ohm"), "4.70 kΩ");
        assert_eq!(written(0.012, "A"), "12.0 mA");
        assert_eq!(read("20dB", "dB"), Some(20.0));
        assert_eq!(read("-3 dB", "dB"), Some(-3.0));
        assert_eq!(read("0.1%", "%"), Some(0.1));
        assert_eq!(read("4k7", "ohm"), Some(4700.0));
        assert_eq!(read("1W", "W"), Some(1.0));
        assert_eq!(read("loud", "dB"), None);
    }

    #[test]
    fn a_quantity_is_found_by_its_name_and_its_subject() {
        assert_eq!(quantity("gain").unwrap().unit, "dB");
        assert_eq!(quantity("dissipation.Q1").unwrap().unit, "W");
        assert_eq!(quantity("harmonic.3").unwrap().unit, "dB");
        assert!(quantity("gain.Q1").is_none());
        assert!(quantity("dissipation.").is_none());
        assert!(quantity("loudness").is_none());
    }

    #[test]
    fn the_same_conditions_are_the_same_key_however_they_are_written() {
        let usual = Conditions::default();
        assert_eq!(usual.key(), "{}");
        let said: Conditions =
            serde_json::from_str(r#"{"frequency": "1kHz", "clips_at": "1%"}"#).unwrap();
        assert_eq!(said.key(), "{}");
        // A level that is given is not the same as none: with none the
        // sine is as large as the circuit's input says its source is.
        let level: Conditions = serde_json::from_str(r#"{"level": "100mV"}"#).unwrap();
        assert_eq!(level.key(), r#"{"level":"0.1"}"#);
        assert_eq!(level.said(), "1.00 kHz, 100 mV peak");
        assert_eq!(
            usual.said(),
            "1.00 kHz, the level the input states, or 100 mV peak where it states none"
        );
        assert_eq!(usual.said_at(Some(2.0)), "1.00 kHz, 2.00 V peak");
        assert_eq!(level.said_at(Some(2.0)), "1.00 kHz, 100 mV peak");
        assert_eq!(usual.level_at(Some(2.0)), 2.0);
        assert_eq!(usual.level_at(None), 0.1);
        assert_eq!(level.level_at(Some(2.0)), 0.1);
        let other: Conditions = serde_json::from_str(
            r#"{"frequency": "10k", "level": 0.5, "controls": {"RV2": 0.5, "RV1": 1}}"#,
        )
        .unwrap();
        assert_eq!(
            other.key(),
            r#"{"frequency":"10000","level":"0.5","controls":{"RV1":1.0,"RV2":0.5}}"#
        );
        assert_eq!(other.said(), "10.0 kHz, 500 mV peak, RV1 at 1, RV2 at 0.5");
        let power: Conditions = serde_json::from_str(r#"{"power": "1W"}"#).unwrap();
        assert_eq!(power.key(), r#"{"power":"1"}"#);
        assert_eq!(power.said(), "1.00 kHz, 1.00 W into the load");

        let wrong: Conditions =
            serde_json::from_str(r#"{"level": "1V", "power": "1W", "frequency": "fast"}"#).unwrap();
        let problems = wrong.problems().join("\n");
        assert!(problems.contains("`frequency` is `fast`"), "{problems}");
        assert!(problems.contains("give one of them"), "{problems}");
    }

    #[test]
    fn a_target_says_what_it_allows_and_is_held_against_a_measurement() {
        let gain = target(r#"{"name": "gain", "measure": "gain", "is": "20dB", "within": "1dB"}"#);
        assert_eq!(
            gain.bound().unwrap(),
            Bound {
                low: Some(19.0),
                high: Some(21.0)
            }
        );
        assert_eq!(gain.wanted(), "gain 20.0 dB ± 1.0 dB");
        let thd = target(
            r#"{"name": "thd at 1 W", "measure": "thd", "under": "0.1%",
                "conditions": {"power": "1W"}}"#,
        );
        assert_eq!(thd.wanted(), "thd under 0.100 %");
        let part = target(
            r#"{"name": "input", "measure": "input_impedance", "is": "1M", "within": "10%"}"#,
        );
        assert_eq!(
            part.bound().unwrap(),
            Bound {
                low: Some(900e3),
                high: Some(1.1e6)
            }
        );

        let measured = measurement(&[("gain", 20.3, "dB"), ("thd", 0.25, "%")]);
        let verdict = check(&gain, Some(&measured));
        assert_eq!(verdict.state, State::Pass);
        assert_eq!(
            verdict.text,
            "pass  gain: 20.3 dB (wanted gain 20.0 dB ± 1.0 dB)"
        );
        let verdict = check(&thd, Some(&measured));
        assert_eq!(verdict.state, State::Fail);
        assert_eq!(
            verdict.text,
            "FAIL  thd at 1 W: 0.250 % (wanted thd under 0.100 %, 1.00 kHz, 1.00 W into the load)"
        );
        let verdict = check(&part, Some(&measured));
        assert_eq!(verdict.state, State::Unknown);
        assert!(
            verdict.text.contains("input_impedance was not measured"),
            "{}",
            verdict.text
        );
        let mut without = measured.clone();
        without.values.clear();
        without.missing = vec!["gain, thd, harmonic: the run did not settle".to_owned()];
        let verdict = check(&thd, Some(&without));
        assert_eq!(
            verdict.text,
            "not measured  thd at 1 W: the run did not settle (wanted thd under 0.100 %, 1.00 kHz, \
             1.00 W into the load)"
        );
    }

    #[test]
    fn a_target_that_says_nothing_or_too_much_is_refused() {
        for (json, said) in [
            (
                r#"{"name": "x", "measure": "loudness", "under": "1"}"#,
                "is not something that is measured",
            ),
            (
                r#"{"name": "x", "measure": "gain"}"#,
                "say what it should be",
            ),
            (
                r#"{"name": "x", "measure": "gain", "is": "20dB"}"#,
                "`is` needs `within`",
            ),
            (
                r#"{"name": "x", "measure": "gain", "within": "1dB"}"#,
                "`within` goes with `is`",
            ),
            (
                r#"{"name": "x", "measure": "gain", "is": "20dB", "within": "1dB", "under": "30dB"}"#,
                "not both",
            ),
            (
                r#"{"name": "x", "measure": "gain", "over": "30dB", "under": "20dB"}"#,
                "nothing would pass",
            ),
            (
                r#"{"name": "x", "measure": "thd", "under": "quiet"}"#,
                "is not a value in %",
            ),
            (
                r#"{"name": "x", "measure": "dissipation", "under": "1W"}"#,
                "say which, like `dissipation.Q1`",
            ),
            (
                r#"{"name": "", "measure": "gain", "under": "1dB"}"#,
                "is not a name for a target",
            ),
        ] {
            let problems = target(json).problems().join("\n");
            assert!(problems.contains(said), "{json}: {problems}");
        }
    }

    #[test]
    fn targets_are_kept_by_name_and_planned_by_their_conditions() {
        let targets = Targets::empty()
            .with(target(r#"{"name": "gain", "measure": "gain", "is": "20dB", "within": "1dB"}"#))
            .unwrap()
            .with(target(r#"{"name": "quiet", "measure": "noise", "under": "100uV"}"#))
            .unwrap()
            .with(target(
                r#"{"name": "clean", "measure": "thd", "under": "0.1%", "conditions": {"power": "1W"}}"#,
            ))
            .unwrap();
        // A target of the same name takes the place of the old one.
        let targets = targets
            .with(target(
                r#"{"name": "gain", "measure": "gain", "is": "26dB", "within": "1dB"}"#,
            ))
            .unwrap();
        assert_eq!(targets.targets.len(), 3);
        assert_eq!(targets.targets[0].is.as_deref(), Some("26dB"));
        assert_eq!(Targets::from_json(&targets.to_json()).unwrap(), targets);
        let plan = targets.plan();
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].1, ["gain", "noise"]);
        assert_eq!(plan[1].1, ["thd"]);
        assert!(
            targets
                .with(target(r#"{"name": "bad", "measure": "gain"}"#))
                .is_err()
        );
        assert_eq!(targets.without("quiet").unwrap().targets.len(), 2);
        assert_eq!(
            targets.without("absent").unwrap_err(),
            "there is no target `absent`"
        );
        assert!(
            Targets::from_json(r#"{"version": 2}"#)
                .unwrap_err()
                .contains("version 2")
        );
    }

    #[test]
    fn two_measurements_are_laid_side_by_side() {
        let a = measurement(&[
            ("gain", 20.0, "dB"),
            ("thd", 0.5, "%"),
            ("noise", 20e-6, "V"),
        ]);
        let b = measurement(&[
            ("gain", 26.0, "dB"),
            ("thd", 1.0, "%"),
            ("clipping", 0.2, "V"),
        ]);
        let rows = compare(&a, &b);
        let changes: Vec<(String, String)> = rows
            .iter()
            .map(|row| (row.quantity.clone(), row.change()))
            .collect();
        assert_eq!(
            changes,
            [
                ("gain".to_owned(), "+6.0 dB".to_owned()),
                ("thd".to_owned(), "×2.00".to_owned()),
                ("noise".to_owned(), String::new()),
                ("clipping".to_owned(), String::new()),
            ]
        );
        assert_eq!(
            table("before", "after", &rows),
            "A: before\nB: after\n\
             \x20               A        B  change\n\
             gain      20.0 dB  26.0 dB  +6.0 dB\n\
             thd       0.500 %   1.00 %  ×2.00\n\
             noise     20.0 µV        -\n\
             clipping        -   200 mV\n"
        );
    }
}
