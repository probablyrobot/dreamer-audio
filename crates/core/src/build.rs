//! A production plan (`docs/build.md`): what stands between a project
//! and a built unit, worked out from the project each time and kept
//! nowhere.
//!
//! Nothing here asks anybody anything or runs anything. What a plan
//! says of the circuit, the board, the enclosure, the bill, the offers,
//! the heat and the targets is what those already say: it is given
//! them. What is its own is the order of the work, the wires that are
//! in no schematic, the spares and the tolerances of the test sheet;
//! each of those is a rule of ours, and is said as such where it is
//! used.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::board::{Board, Fault, Left, OffKey, Placed, devices, hole_said, of_package};
use crate::bom::{Bom, money, money_text};
use crate::buying::Buying;
use crate::circuit::Circuit;
use crate::enclosure::{Check, Enclosure, hazardous};
use crate::heat::Heat;
use crate::measure::{State, Verdict};
use crate::parts::Part;
use crate::results::{OperatingPoint, eng};
use crate::scene::{Palette, Picture, esc, on_sheet};

/// The file a project keeps its choices for building in.
pub const FILE: &str = "build.json";

/// How thick a board is ordered when nobody says, in millimetres, and
/// its finish. Ours: the usual for a hobby board.
pub const THICKNESS: &str = "1.6";
pub const FINISH: &str = "HASL";

/// How much is added to a straight line for a wire to be long enough to
/// work with, in millimetres, and what a length is rounded up to. Ours.
pub const SLACK: u32 = 30;
pub const ROUND: u32 = 10;

/// How far a voltage may be from the run's, as a part of it and at
/// least in volts; and a supply's current likewise, at least in
/// amperes. Ours: parts of 1% and 10% and a meter's last digit.
pub const VOLTS_WITHIN: f64 = 0.10;
pub const VOLTS_AT_LEAST: f64 = 0.1;
pub const AMPS_WITHIN: f64 = 0.20;
pub const AMPS_AT_LEAST: f64 = 0.0001;

/// What a project keeps for building: only what nothing else says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    /// How many are built.
    pub units: u32,
    /// The board's thickness in millimetres and its finish, as a maker
    /// is told. Empty for the usual.
    pub thickness: String,
    pub finish: String,
    /// What a serial number starts with: `OD` gives `OD-0001`. Empty for
    /// the project's name.
    pub serial: String,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            units: 1,
            thickness: String::new(),
            finish: String::new(),
            serial: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OnDisk {
    format: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    units: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    thickness: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    finish: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    serial: String,
}

/// A change to what a project keeps for building.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum BuildOp {
    /// How many are built.
    Units { units: u32 },
    /// The board as a maker is told: its thickness in millimetres, its
    /// finish. One left out is left as it is; an empty one is the usual.
    Board {
        #[serde(default)]
        thickness: Option<String>,
        #[serde(default)]
        finish: Option<String>,
    },
    /// What a serial number starts with; empty for the project's name.
    Serial { prefix: String },
}

fn plain(text: &str, what: &str, most: usize) -> Result<(), String> {
    if text.chars().count() > most || text.chars().any(char::is_control) {
        return Err(format!("{what} is one line of at most {most} characters"));
    }
    Ok(())
}

/// What is wrong with the start of a serial number.
pub fn serial_problem(text: &str) -> Option<String> {
    (text.len() > 16
        || !text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then(|| {
        "a serial number is letters, digits, `-` and `_`, at most 16 of them before its number"
            .to_owned()
    })
}

impl Choices {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn problems(&self) -> Result<(), String> {
        if self.units == 0 || self.units > 10_000 {
            return Err("how many are built is from 1 to 10000".to_owned());
        }
        if !self.thickness.is_empty()
            && !self
                .thickness
                .parse::<f64>()
                .is_ok_and(|mm| (0.2..=6.0).contains(&mm))
        {
            return Err("a board's thickness is in millimetres, from 0.2 to 6: 1.6".to_owned());
        }
        plain(&self.finish, "a board's finish", 40)?;
        match serial_problem(&self.serial) {
            Some(problem) => Err(problem),
            None => Ok(()),
        }
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let read: OnDisk = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if read.format != 1 {
            return Err(format!(
                "its format is {}, and this version reads 1",
                read.format
            ));
        }
        let choices = Self {
            units: read.units.unwrap_or(1),
            thickness: read.thickness,
            finish: read.finish,
            serial: read.serial,
        };
        choices.problems()?;
        Ok(choices)
    }

    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(&OnDisk {
            format: 1,
            units: (self.units != 1).then_some(self.units),
            thickness: self.thickness.clone(),
            finish: self.finish.clone(),
            serial: self.serial.clone(),
        })
        .expect("choices are plain");
        text.push('\n');
        text
    }

    /// These with one change made, and what it did in a sentence.
    pub fn changed_by(&self, op: &BuildOp) -> Result<(Self, String), String> {
        let mut next = self.clone();
        let said = match op {
            BuildOp::Units { units } => {
                next.units = *units;
                format!("{units} {} built", if *units == 1 { "is" } else { "are" })
            }
            BuildOp::Board { thickness, finish } => {
                if thickness.is_none() && finish.is_none() {
                    return Err("say the board's thickness or its finish".to_owned());
                }
                if let Some(thickness) = thickness {
                    next.thickness = thickness.trim().to_owned();
                }
                if let Some(finish) = finish {
                    next.finish = finish.trim().to_owned();
                }
                format!(
                    "the board is ordered {} mm thick, finished {}",
                    next.thick(),
                    next.finished()
                )
            }
            BuildOp::Serial { prefix } => {
                next.serial = prefix.trim().to_owned();
                if next.serial.is_empty() {
                    "serial numbers start with the project's name".to_owned()
                } else {
                    format!("serial numbers start with {}", next.serial)
                }
            }
        };
        next.problems()?;
        Ok((next, said))
    }

    fn thick(&self) -> &str {
        if self.thickness.is_empty() {
            THICKNESS
        } else {
            &self.thickness
        }
    }

    fn finished(&self) -> &str {
        if self.finish.is_empty() {
            FINISH
        } else {
            &self.finish
        }
    }
}

/// How many of a kind are bought beyond what is fitted, for a number
/// fitted in the whole batch. Ours: small cheap parts get lost and
/// burnt, so one in ten more of them and never fewer than two; parts
/// with legs that break, one in twenty and never fewer than one; of the
/// rest none, and one from ten units on.
pub fn spares(kind: &str, fitted: u32, units: u32) -> u32 {
    match kind {
        "resistor" | "capacitor" | "diode" | "zener" | "led" => fitted.div_ceil(10).max(2),
        "capacitor_polarized"
        | "trimmer"
        | "npn"
        | "pnp"
        | "jfet_n"
        | "jfet_p"
        | "mosfet_n"
        | "mosfet_p" => fitted.div_ceil(20).max(1),
        _ => u32::from(units >= 10),
    }
}

/// The bill for a whole batch: each fitted line's quantity for every
/// unit and its spares. It is what is bought, so what the offers are
/// asked of.
pub fn batch_bill(bom: &Bom, units: u32) -> Bom {
    let mut batch = bom.clone();
    for line in &mut batch.lines {
        if line.fit {
            let fitted = line.quantity.saturating_mul(units);
            line.quantity = fitted + spares(&line.kind, fitted, units);
        }
    }
    batch
}

/// What a plan is made of. Everything is as the workbench already has
/// it; nothing is worked out twice.
pub struct Inputs<'a> {
    /// The project's name, for a title and a serial number.
    pub name: &'a str,
    pub circuit: &'a Circuit,
    pub catalogue: &'a [Part],
    pub board: Option<&'a Board>,
    /// The enclosure, where the project has one with a shape.
    pub enclosure: Option<&'a Enclosure>,
    /// The bill for one unit.
    pub bom: &'a Bom,
    /// What to buy where for the whole batch ([`batch_bill`]), or why
    /// there is no saying.
    pub buying: Result<&'a Buying, &'a str>,
    /// The run at rest, where there is one of the circuit as it is.
    pub point: Option<&'a OperatingPoint>,
    /// Each supply at rest: its name, its volts, the amperes it gives.
    pub supplies: &'a [(String, f64, f64)],
    pub heat: Option<&'a Heat>,
    /// How many targets the project has, and what each was found to be;
    /// none where nothing was measured.
    pub targets: usize,
    pub verdicts: Option<&'a [Verdict]>,
    /// What is wrong with what is recorded of sources.
    pub refs: &'a [String],
    pub choices: &'a Choices,
    /// What all of this was read from, as one name: when it is another,
    /// a plan written before is out of date.
    pub of: &'a str,
}

/// One thing that must hold before anything is ordered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    /// `circuit`, `targets`, `board`, `footprints`, `enclosure`, `heat`,
    /// `bill`, `offers`, `sources`.
    pub name: String,
    /// `pass`, `fail`, or `unknown` where nothing says.
    pub state: String,
    pub said: String,
    /// The command that shows it.
    pub command: String,
}

/// One order to place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    /// A seller's id, `board` or `enclosure`.
    pub from: String,
    pub name: String,
    /// What is ordered, a line each.
    pub lines: Vec<String>,
    /// What it comes to, where pages said: `9.85 USD`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub amount: String,
    /// The longest lead time a page stated, in weeks; none where none
    /// did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weeks: Option<u32>,
    /// The lead time in words.
    pub lead: String,
    /// The command that writes what the seller or maker is given.
    pub command: String,
}

/// A part in a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepPart {
    #[serde(rename = "ref")]
    pub reference: String,
    /// Its value and its part: `10k, MFR-25FTE52-10K`.
    pub what: String,
    /// Where it is on the board, from the board's top left corner as it
    /// is seen from the front: `12.7, 30.5 mm`; empty off the board.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub at: String,
}

/// One step of the assembly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub title: String,
    /// What to mind: polarity, orientation.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<StepPart>,
    /// What else is done, a line each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    /// Whether the board's picture with these parts marked goes with it.
    pub picture: bool,
}

/// One wire that is on no board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wire {
    pub from: String,
    pub to: String,
    /// What it carries: `in`, `ground`, `9V`.
    pub carries: String,
    /// How long to cut it, in millimetres, where both ends have a place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
}

/// One thing to measure on a built unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// `9V current`, `vref`.
    pub name: String,
    /// What the run at rest gives, and between what it may be.
    pub expect: String,
    pub low: f64,
    pub high: f64,
    pub unit: String,
}

/// What a built unit is held to.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Tests {
    pub before_power: Vec<String>,
    pub first_power: Vec<Reading>,
    /// Why there are no figures, where there are none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub no_figures: String,
    pub signal: Vec<String>,
    pub trimmers: Vec<String>,
    pub listening: Vec<String>,
    /// The fields of the record filled in for a unit.
    pub record: Vec<String>,
}

/// A production plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub name: String,
    /// What it was made from: another name means it is out of date.
    pub of: String,
    pub units: u32,
    /// Whether every gate passes.
    pub ready: bool,
    pub gates: Vec<Gate>,
    /// In the order to place them: the longest lead first.
    pub orders: Vec<Order>,
    /// What the batch and one unit come to, by currency, as far as
    /// pages said.
    pub costs: Vec<String>,
    pub assembly: Vec<Step>,
    pub wiring: Vec<Wire>,
    pub tests: Tests,
    pub safety: Vec<String>,
    /// What one unit is kitted with, a line each, and how units are
    /// numbered.
    pub kit: Vec<String>,
    pub serial: String,
    /// The rules of ours a figure here rests on, and what is not known.
    pub notes: Vec<String>,
}

fn gate(name: &str, state: &str, said: String, command: &str) -> Gate {
    Gate {
        name: name.to_owned(),
        state: state.to_owned(),
        said,
        command: command.to_owned(),
    }
}

fn count(number: usize, one: &str, many: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { many })
}

fn first_of(count_said: String, first: &str) -> String {
    format!("{count_said}; the first: {first}")
}

fn gates(
    inputs: &Inputs<'_>,
    faults: Option<&[Fault]>,
    left: Option<&[Left]>,
    check: Option<&Check>,
) -> Vec<Gate> {
    let mut gates = Vec::new();

    let problems = inputs.circuit.problems();
    gates.push(match problems.first() {
        None => gate(
            "circuit",
            "pass",
            "the circuit has no problems".to_owned(),
            "daudio circuit check",
        ),
        Some(first) => gate(
            "circuit",
            "fail",
            first_of(
                count(
                    problems.len(),
                    "problem in the circuit",
                    "problems in the circuit",
                ),
                &format!("{}: {}", first.at, first.message),
            ),
            "daudio circuit check",
        ),
    });

    gates.push(match (inputs.targets, inputs.verdicts) {
        (0, _) => gate(
            "targets",
            "unknown",
            "the project has no targets to be held to".to_owned(),
            "daudio measure targets",
        ),
        (_, None) => gate(
            "targets",
            "unknown",
            "the targets were not measured".to_owned(),
            "daudio measure check",
        ),
        (_, Some(verdicts)) => {
            let failing: Vec<&Verdict> = verdicts
                .iter()
                .filter(|verdict| verdict.state == State::Fail)
                .collect();
            let unknown = verdicts
                .iter()
                .filter(|verdict| verdict.state == State::Unknown)
                .count();
            match failing.first() {
                Some(first) => gate(
                    "targets",
                    "fail",
                    first_of(
                        count(failing.len(), "target is missed", "targets are missed"),
                        first.text.trim(),
                    ),
                    "daudio measure check",
                ),
                None if unknown > 0 => gate(
                    "targets",
                    "unknown",
                    count(
                        unknown,
                        "target was not measured",
                        "targets were not measured",
                    ),
                    "daudio measure check",
                ),
                None => gate(
                    "targets",
                    "pass",
                    count(verdicts.len(), "target is met", "targets are met"),
                    "daudio measure check",
                ),
            }
        }
    });

    gates.push(match (inputs.board, left, faults) {
        (None, ..) => gate(
            "board",
            "fail",
            "the project has no board".to_owned(),
            "daudio board new",
        ),
        (Some(_), Some([first, ..]), _) => gate(
            "board",
            "fail",
            first_of(
                count(
                    left.map_or(0, <[Left]>::len),
                    "thing is left to do on the board",
                    "things are left to do on the board",
                ),
                &first.text,
            ),
            "daudio board left",
        ),
        (Some(_), _, Some([first, ..])) => gate(
            "board",
            "fail",
            first_of(
                count(
                    faults.map_or(0, <[Fault]>::len),
                    "thing on the board is against its rules",
                    "things on the board are against its rules",
                ),
                &first.text,
            ),
            "daudio board faults",
        ),
        (Some(board), ..) => gate(
            "board",
            "pass",
            format!(
                "the board is its circuit and passes the rules of `{}`",
                board.rules.set().name
            ),
            "daudio board faults",
        ),
    });

    // A part's package against the footprint its place has: only where
    // the part's record states a package that has a footprint here.
    if let Some(board) = inputs.board {
        let mut differ = Vec::new();
        let mut unstated = 0;
        for device in devices(inputs.circuit) {
            let Some(placed) = board
                .parts
                .iter()
                .find(|placed| placed.reference.as_deref() == Some(device.reference.as_str()))
            else {
                continue;
            };
            let Some(part) = device.part(inputs.catalogue) else {
                continue;
            };
            match part.params.get("package") {
                None => unstated += 1,
                Some(package) => match of_package(device.kind(), package) {
                    Some(wanted) if wanted != placed.footprint => differ.push(format!(
                        "{}'s part {} is a {package}, whose footprint is {wanted}, and the \
                         board has it as {}",
                        device.reference, part.id, placed.footprint
                    )),
                    Some(_) => {}
                    None => unstated += 1,
                },
            }
        }
        gates.push(match differ.first() {
            Some(first) => gate(
                "footprints",
                "fail",
                first_of(
                    count(
                        differ.len(),
                        "part does not match its footprint",
                        "parts do not match their footprints",
                    ),
                    first,
                ),
                "daudio board footprints",
            ),
            None if unstated > 0 => gate(
                "footprints",
                "unknown",
                format!(
                    "{}: {} not checked against the board",
                    count(
                        unstated,
                        "chosen part's record states no package that has a footprint here",
                        "chosen parts' records state no package that has a footprint here",
                    ),
                    if unstated == 1 { "it is" } else { "they are" }
                ),
                "daudio board footprints",
            ),
            None => gate(
                "footprints",
                "pass",
                "every chosen part that states a package has that package's footprint".to_owned(),
                "daudio board footprints",
            ),
        });
    }

    gates.push(match (inputs.enclosure, check) {
        (Some(_), Some(check)) => match check.faults.first().or(check.left.first()) {
            Some(first) => gate(
                "enclosure",
                "fail",
                first_of(
                    count(
                        check.faults.len() + check.left.len(),
                        "thing is wrong or left to do in the enclosure",
                        "things are wrong or left to do in the enclosure",
                    ),
                    first,
                ),
                "daudio enclosure",
            ),
            None => gate(
                "enclosure",
                "pass",
                "everything fits the enclosure".to_owned(),
                "daudio enclosure",
            ),
        },
        _ => gate(
            "enclosure",
            "fail",
            "the project has no enclosure".to_owned(),
            "daudio enclosure box NAME",
        ),
    });

    gates.push(match inputs.heat {
        None => gate(
            "heat",
            "unknown",
            "there is no run at rest of the circuit as it is to work the heat out from".to_owned(),
            "daudio heat",
        ),
        Some(heat) => {
            let over: Vec<&str> = heat
                .parts
                .iter()
                .filter(|part| part.state == "over")
                .map(|part| part.text.as_str())
                .collect();
            let unknown = heat
                .parts
                .iter()
                .filter(|part| part.state == "unknown")
                .count();
            match over.first() {
                Some(first) => gate(
                    "heat",
                    "fail",
                    first_of(
                        count(
                            over.len(),
                            "part is over its limit",
                            "parts are over their limits",
                        ),
                        first,
                    ),
                    "daudio heat",
                ),
                None if heat.over() => gate(
                    "heat",
                    "fail",
                    "a heatsink is over what it can carry".to_owned(),
                    "daudio heat",
                ),
                None if unknown > 0 => gate(
                    "heat",
                    "unknown",
                    count(
                        unknown,
                        "part that dissipates has no record to hold it to",
                        "parts that dissipate have no record to hold them to",
                    ),
                    "daudio heat",
                ),
                None => gate(
                    "heat",
                    "pass",
                    "no part is over its limit".to_owned(),
                    "daudio heat",
                ),
            }
        }
    });

    let bad: Vec<String> = inputs
        .bom
        .lines
        .iter()
        .filter(|line| line.fit)
        .flat_map(|line| {
            line.marks
                .iter()
                .filter(|mark| {
                    matches!(
                        mark.kind.as_str(),
                        "under_rated" | "reversed" | "wrong_kind" | "not_made"
                    )
                })
                .map(|mark| mark.message.clone())
        })
        .collect();
    gates.push(if inputs.bom.needs > 0 {
        gate(
            "bill",
            "fail",
            format!(
                "{} still only {}: no real part with a maker's number confirmed on a page",
                count(inputs.bom.needs as usize, "line is", "lines are"),
                if inputs.bom.needs == 1 {
                    "a need"
                } else {
                    "needs"
                }
            ),
            "daudio bom",
        )
    } else if let Some(first) = bad.first() {
        gate(
            "bill",
            "fail",
            first_of(
                count(
                    bad.len(),
                    "chosen part will not do",
                    "chosen parts will not do",
                ),
                first,
            ),
            "daudio bom",
        )
    } else if !inputs.bom.measured {
        gate(
            "bill",
            "unknown",
            "every line is a real part, but no run at rest says what they must withstand"
                .to_owned(),
            "daudio bom",
        )
    } else {
        gate(
            "bill",
            "pass",
            "every line is a real part that withstands what the run shows".to_owned(),
            "daudio bom",
        )
    });

    gates.push(match inputs.buying {
        Err(why) => gate("offers", "fail", why.to_owned(), "daudio bom region CC"),
        Ok(buying) => {
            let stale = buying
                .lines
                .iter()
                .filter(|line| {
                    line.chosen
                        .is_some_and(|at| line.offers.get(at).is_some_and(|offer| offer.stale))
                })
                .count();
            if buying.unoffered > 0 {
                gate(
                    "offers",
                    "fail",
                    format!(
                        "{} no offer in {}",
                        count(buying.unoffered as usize, "line has", "lines have"),
                        buying.region
                    ),
                    "daudio bom buy",
                )
            } else if buying.short > 0 {
                gate(
                    "offers",
                    "unknown",
                    format!(
                        "{} bought where the page did not say there are enough",
                        count(buying.short as usize, "line is", "lines are")
                    ),
                    "daudio bom buy",
                )
            } else if stale > 0 {
                gate(
                    "offers",
                    "unknown",
                    format!(
                        "{} stale: look {} up again",
                        count(stale, "offer is", "offers are"),
                        if stale == 1 { "it" } else { "them" }
                    ),
                    "daudio bom source",
                )
            } else {
                gate(
                    "offers",
                    "pass",
                    format!("every line has an offer in {}", buying.region),
                    "daudio bom buy",
                )
            }
        }
    });

    let unverified = inputs
        .circuit
        .origin
        .as_ref()
        .filter(|origin| origin.unverified());
    gates.push(match (unverified, inputs.refs.first()) {
        (Some(origin), _) => gate(
            "sources",
            "fail",
            format!(
                "the circuit is a transcription that nothing was held against its source: {}",
                origin.said()
            ),
            "daudio circuit show",
        ),
        (None, Some(first)) => gate(
            "sources",
            "fail",
            first_of(
                count(
                    inputs.refs.len(),
                    "reference cannot be used",
                    "references cannot be used",
                ),
                first,
            ),
            "daudio ref list",
        ),
        (None, None) => gate(
            "sources",
            "pass",
            "nothing recorded of the project's sources is wrong".to_owned(),
            "daudio ref list",
        ),
    });
    gates
}

/// The weeks a lead time in words stands for: `18 Weeks`, `10 days`.
fn weeks_of(lead: &str) -> Option<u32> {
    let lower = lead.to_ascii_lowercase();
    let mut words = lower.split_whitespace();
    let number: u32 = words.next()?.parse().ok()?;
    match words.next()? {
        unit if unit.starts_with("week") => Some(number),
        unit if unit.starts_with("day") => Some(number.div_ceil(7)),
        _ => None,
    }
}

fn orders(inputs: &Inputs<'_>) -> Vec<Order> {
    let mut orders = Vec::new();
    if let Ok(buying) = inputs.buying {
        for seller in &buying.sellers {
            let mut lines = Vec::new();
            let mut weeks: Option<u32> = None;
            for line in &buying.lines {
                let Some(offer) = line.chosen.and_then(|at| line.offers.get(at)) else {
                    continue;
                };
                if offer.seller != seller.seller {
                    continue;
                }
                lines.push(format!(
                    "{} x {} {} ({})",
                    offer.buy,
                    line.maker,
                    line.number,
                    line.refs.join(", ")
                ));
                for note in &offer.notes {
                    if let Some(found) = note.strip_prefix("lead time ").and_then(weeks_of) {
                        weeks = Some(weeks.map_or(found, |had| had.max(found)));
                    }
                }
            }
            orders.push(Order {
                from: seller.seller.clone(),
                name: seller.name.clone(),
                lines,
                amount: format!(
                    "{} {}{}; shipping {}",
                    seller.amount,
                    seller.currency,
                    if seller.unpriced > 0 {
                        format!(" without {} that have no price", seller.unpriced)
                    } else {
                        String::new()
                    },
                    seller.shipping
                ),
                weeks,
                lead: weeks.map_or_else(
                    || "no page read states a lead time".to_owned(),
                    |weeks| format!("up to {weeks} weeks where it has none, as its pages said"),
                ),
                command: format!(
                    "daudio build plan --to DIR, which writes order-{}.txt",
                    seller.seller
                ),
            });
        }
    }
    if let Some(board) = inputs.board {
        let size = board.extent().map_or_else(
            || "of no size yet".to_owned(),
            |[l, t, r, b]| format!("{} x {} mm", mm(r - l), mm(b - t)),
        );
        let lines = match &board.strips {
            Some(strips) => vec![format!(
                "{} of stripboard, {} holes across and {} down, strips running {}",
                count(inputs.choices.units as usize, "piece", "pieces"),
                strips.across,
                strips.down,
                strips.run
            )],
            None => vec![
                format!(
                    "{} of the board, {size}, {} of copper",
                    count(inputs.choices.units as usize, "piece", "pieces"),
                    count(usize::from(board.layers), "layer", "layers"),
                ),
                format!(
                    "{} mm thick, finished {}",
                    inputs.choices.thick(),
                    inputs.choices.finished()
                ),
                format!(
                    "checked against the rules of `{}`: {}",
                    board.rules.set().name,
                    board.rules.set().about
                ),
            ],
        };
        orders.push(Order {
            from: "board".to_owned(),
            name: if board.strips.is_some() {
                "The stripboard".to_owned()
            } else {
                "The board, from a maker".to_owned()
            },
            lines,
            amount: String::new(),
            weeks: None,
            lead: "not known: a maker says it with its price".to_owned(),
            command: if board.strips.is_some() {
                "daudio board strips".to_owned()
            } else {
                "daudio board export DIR".to_owned()
            },
        });
    }
    if let Some(enclosure) = inputs.enclosure {
        let mut lines = vec![format!(
            "{} of the enclosure: {}",
            count(inputs.choices.units as usize, "piece", "pieces"),
            enclosure.shape.as_ref().map_or_else(
                || "no shape yet".to_owned(),
                |shape| match shape {
                    crate::enclosure::Shape::Box { name } => format!("a {name} box"),
                    other => format!("{}, made to its drawing", other.name()),
                }
            )
        )];
        let holes = enclosure
            .items
            .iter()
            .filter(|item| item.kind != "foot")
            .count();
        lines.push(format!(
            "{} through its panels, drilled or machined from the template at full size",
            count(holes, "opening", "openings")
        ));
        lines.extend(
            enclosure
                .hardware()
                .iter()
                .map(|extra| format!("{} x {} for each", extra.quantity, extra.description)),
        );
        if !enclosure.artwork.is_empty() {
            lines
                .push("its artwork, from the printer's files written with the template".to_owned());
        }
        orders.push(Order {
            from: "enclosure".to_owned(),
            name: "The enclosure and its drilling".to_owned(),
            lines,
            amount: String::new(),
            weeks: None,
            lead: "not known".to_owned(),
            command: "daudio enclosure export DIR".to_owned(),
        });
    }
    // The longest lead first; what states none after what does, since
    // nothing says it is short.
    orders.sort_by_key(|order| std::cmp::Reverse(order.weeks.unwrap_or(0)));
    orders
}

fn costs(inputs: &Inputs<'_>) -> Vec<String> {
    let Ok(buying) = inputs.buying else {
        return Vec::new();
    };
    let mut sums: BTreeMap<&str, (i64, u32)> = BTreeMap::new();
    for seller in &buying.sellers {
        let sum = sums.entry(seller.currency.as_str()).or_default();
        sum.0 += money(&seller.amount).unwrap_or(0);
        sum.1 += seller.unpriced;
    }
    let units = i64::from(inputs.choices.units.max(1));
    let mut said: Vec<String> = sums
        .iter()
        .map(|(currency, (amount, unpriced))| {
            format!(
                "{} {currency} for the parts of {}, {} {currency} a unit{}",
                money_text(*amount),
                count(inputs.choices.units as usize, "unit", "units"),
                // Rounded up to the ten-thousandth: a unit never costs
                // less than its share.
                money_text((*amount + units - 1) / units),
                if *unpriced > 0 {
                    format!(", short of {unpriced} lines with no price")
                } else {
                    String::new()
                }
            )
        })
        .collect();
    if sums.len() > 1 {
        said.push("amounts in two currencies are not added: no rate is looked up".to_owned());
    }
    said.push(
        "not in it: shipping, the board, the enclosure and its drilling, and lines with no offer"
            .to_owned(),
    );
    said
}

fn mm(micrometres: i32) -> String {
    let tenths = (f64::from(micrometres) / 100.0).round() / 10.0;
    format!("{tenths}")
}

/// The order parts go onto a board in, the lowest first, with what to
/// mind for each. Ours: the order a hand build is soldered in.
const CLASSES: [(&[&str], &str, &str); 10] = [
    (&["resistor"], "Resistors", ""),
    (
        &["diode", "zener"],
        "Diodes",
        "The band on the body goes where the outline has its band.",
    ),
    (
        &["opamp"],
        "Integrated circuits",
        "Pin 1 is at the notch. Solder a socket where one is used, and fit the circuit last.",
    ),
    (&["capacitor"], "Small capacitors", ""),
    (
        &[
            "led", "npn", "pnp", "jfet_n", "jfet_p", "mosfet_n", "mosfet_p",
        ],
        "Transistors and lamps",
        "The flat side goes as the outline shows. A lamp's longer lead is its anode.",
    ),
    (&["trimmer"], "Trimmers", ""),
    (
        &["capacitor_polarized"],
        "Electrolytic capacitors",
        "The stripe on the can is the negative lead: it goes away from the pad marked +.",
    ),
    (
        &["inductor", "transformer"],
        "Inductors and transformers",
        "",
    ),
    (
        &["potentiometer", "switch_spst", "switch_spdt"],
        "Controls and switches on the board",
        "Seat them flat against the board before soldering: they set where the panel's holes are.",
    ),
    (
        &["triode", "pentode", "rectifier_tube"],
        "Tube sockets",
        "Solder the sockets, and fit the tubes only after the first power checks.",
    ),
];

fn what_of(device: &crate::board::Device<'_>) -> String {
    let first = device.components[0];
    let said: Vec<&str> = [first.value.as_deref(), first.part.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if said.is_empty() {
        first.kind.replace('_', " ")
    } else {
        said.join(", ")
    }
}

fn assembly(inputs: &Inputs<'_>, wires: &[Wire]) -> Vec<Step> {
    let mut steps = Vec::new();
    let all = devices(inputs.circuit);
    let corner = inputs
        .board
        .and_then(Board::extent)
        .map_or([0, 0], |[l, t, ..]| [l, t]);
    let placed =
        |reference: &str| -> Option<&Placed> {
            inputs.board?.parts.iter().find(|placed| {
                placed.reference.as_deref() == Some(reference) && placed.at.is_some()
            })
        };
    if let Some(strips) = inputs.board.and_then(|board| board.strips.as_ref()) {
        steps.push(Step {
            title: "Cut the strips".to_owned(),
            mind: "Seen from the copper side, left and right are the other way round: count \
                   the holes from the same corner as the picture from the back."
                .to_owned(),
            parts: Vec::new(),
            lines: if strips.cuts.is_empty() {
                vec!["No strip is cut.".to_owned()]
            } else {
                vec![format!(
                    "{} at the holes (across, down): {}",
                    count(strips.cuts.len(), "cut", "cuts"),
                    strips
                        .cuts
                        .iter()
                        .map(|hole| hole_said(*hole))
                        .collect::<Vec<_>>()
                        .join("; ")
                )]
            },
            picture: false,
        });
        steps.push(Step {
            title: "Solder the links".to_owned(),
            mind: String::new(),
            parts: Vec::new(),
            lines: if strips.links.is_empty() {
                vec!["There are no links.".to_owned()]
            } else {
                strips
                    .links
                    .iter()
                    .map(|[a, b]| format!("a link from {} to {}", hole_said(*a), hole_said(*b)))
                    .collect()
            },
            picture: false,
        });
    }
    let mut off = Vec::new();
    let mut done: Vec<&str> = Vec::new();
    for (kinds, title, mind) in CLASSES {
        let mut parts = Vec::new();
        for device in all.iter().filter(|device| kinds.contains(&device.kind())) {
            done.push(&device.reference);
            match placed(&device.reference) {
                Some(placed) => {
                    let [x, y] = placed.at.unwrap_or([0, 0]);
                    parts.push(StepPart {
                        reference: device.reference.clone(),
                        what: what_of(device),
                        at: format!(
                            "{}, {} mm{}",
                            mm(x - corner[0]),
                            mm(y - corner[1]),
                            if placed.side == "back" {
                                ", on the back"
                            } else {
                                ""
                            }
                        ),
                    });
                }
                None => off.push(device),
            }
        }
        if !parts.is_empty() {
            steps.push(Step {
                title: title.to_owned(),
                mind: mind.to_owned(),
                parts,
                lines: Vec::new(),
                picture: true,
            });
        }
    }
    // A kind no class has is not left out: on the board it comes after
    // the kinds that have an order, off it with the rest that are off.
    let mut others = Vec::new();
    for device in all
        .iter()
        .filter(|device| !done.contains(&device.reference.as_str()))
    {
        match placed(&device.reference) {
            Some(placed) => {
                let [x, y] = placed.at.unwrap_or([0, 0]);
                others.push(StepPart {
                    reference: device.reference.clone(),
                    what: what_of(device),
                    at: format!(
                        "{}, {} mm{}",
                        mm(x - corner[0]),
                        mm(y - corner[1]),
                        if placed.side == "back" {
                            ", on the back"
                        } else {
                            ""
                        }
                    ),
                });
            }
            None => off.push(device),
        }
    }
    if !others.is_empty() {
        steps.push(Step {
            title: "The other parts on the board".to_owned(),
            mind: "Each as its outline on the board shows.".to_owned(),
            parts: others,
            lines: Vec::new(),
            picture: true,
        });
    }
    if !off.is_empty() {
        steps.push(Step {
            title: "Parts off the board".to_owned(),
            mind: "These have no place on the board: they are mounted on a panel or wired by \
                   hand."
                .to_owned(),
            parts: off
                .iter()
                .map(|device| StepPart {
                    reference: device.reference.clone(),
                    what: what_of(device),
                    at: String::new(),
                })
                .collect(),
            lines: off
                .iter()
                .filter_map(|device| {
                    let item = inputs
                        .enclosure?
                        .items
                        .iter()
                        .find(|item| item.what == device.reference)?;
                    Some(format!(
                        "{} is on the {} panel, at {}, {} mm",
                        device.reference,
                        item.panel,
                        mm(item.at[0]),
                        mm(item.at[1])
                    ))
                })
                .collect(),
            picture: false,
        });
    }
    if let Some(enclosure) = inputs.enclosure {
        let mut holes: Vec<String> = Vec::new();
        for item in enclosure.items.iter().filter(|item| item.kind != "foot") {
            holes.push(format!(
                "{} panel, {}, {} mm: {} ({}){}",
                item.panel,
                mm(item.at[0]),
                mm(item.at[1]),
                item.what,
                item.kind,
                item.drill
                    .map_or_else(String::new, |drill| format!(", {} mm", mm(drill)))
            ));
        }
        steps.push(Step {
            title: "Drill and finish the enclosure".to_owned(),
            mind: "Print the template at full size and check its ruler before marking. A \
                   place is from the panel's top left corner as it is seen from outside."
                .to_owned(),
            parts: Vec::new(),
            lines: holes,
            picture: false,
        });
        steps.push(Step {
            title: "Mount the hardware".to_owned(),
            mind: "Jacks, sockets, switches and lamps go in before the board; tighten each \
                   nut against its washer."
                .to_owned(),
            parts: Vec::new(),
            lines: enclosure
                .items
                .iter()
                .map(|item| format!("{} ({}) on the {} panel", item.what, item.kind, item.panel))
                .collect(),
            picture: false,
        });
    }
    if !wires.is_empty() {
        steps.push(Step {
            title: "Wire it".to_owned(),
            mind: "Cut each wire to its length, which is a straight line and some slack: \
                   measure in the box before cutting the first."
                .to_owned(),
            parts: Vec::new(),
            lines: vec![format!(
                "the {} of the section Wiring, by their numbers in its diagram",
                count(wires.len(), "wire", "wires")
            )],
            picture: false,
        });
    }
    steps.push(Step {
        title: "Final assembly".to_owned(),
        mind: String::new(),
        parts: Vec::new(),
        lines: vec![
            "Do the checks before power and at first power with the board still out of the \
             box, where it can be."
                .to_owned(),
            "Fit the board, the knobs and the lid, and do the signal tests again closed."
                .to_owned(),
            "Fill in the unit's record with its serial number.".to_owned(),
        ],
        picture: false,
    });
    steps
}

impl Wire {
    fn said(&self) -> String {
        format!(
            "{} to {}: {}{}",
            self.from,
            self.to,
            self.carries,
            self.length.map_or_else(
                || ", length not known".to_owned(),
                |length| format!(", {length} mm")
            )
        )
    }
}

/// The wires that are on no board, for a box with a board in it. The
/// circuit says what each of its ports is; what goes between the jacks
/// and a footswitch, and a lamp, is in no schematic: those are the
/// usual true bypass, ours, and said as such in the plan.
fn wiring(inputs: &Inputs<'_>, notes: &mut Vec<String>) -> Vec<Wire> {
    let (Some(board), Some(enclosure)) = (inputs.board, inputs.enclosure) else {
        return Vec::new();
    };
    let size = enclosure.shape.as_ref().and_then(|shape| shape.size());
    let corner = board.extent().map_or([0, 0], |[l, t, ..]| [l, t]);
    // Where a thing is in the box, in micrometres.
    let item_at = |what: &str| -> Option<[i32; 3]> {
        let item = enclosure.items.iter().find(|item| item.what == what)?;
        enclosure.spot(item)
    };
    let pad_at = |placed: &Placed| -> Option<[i32; 3]> {
        let place = enclosure.board.as_ref()?;
        let [x, y] = placed.at?;
        Some([
            place.at[0] + x - corner[0],
            place.at[1] + y - corner[1],
            place.under,
        ])
    };
    let pad_of_port = |name: &str| {
        board
            .parts
            .iter()
            .find(|placed| placed.port.as_deref() == Some(name))
    };
    // The ground is the net of that class, whatever it is called.
    let is_ground = |net: &str| {
        inputs
            .circuit
            .nets
            .iter()
            .any(|known| known.name == net && known.class == "ground")
    };
    let ground_pad = board
        .parts
        .iter()
        .find(|placed| placed.pad.is_some() && placed.net.as_deref().is_some_and(is_ground));
    let ground_name = inputs
        .circuit
        .nets
        .iter()
        .find(|net| net.class == "ground")
        .map_or("ground", |net| net.name.as_str());
    let has = |what: &str, kind: &str| {
        enclosure
            .items
            .iter()
            .any(|item| item.what == what && item.kind == kind)
    };
    let footswitch = enclosure
        .items
        .iter()
        .find(|item| item.kind == "footswitch")
        .map(|item| item.what.clone());
    // The lamp that says the circuit is in: one the box has and the
    // circuit has not. A lamp that is a component of the circuit is
    // wired as its schematic says, which is not this lamp's wiring.
    let of_circuit = |what: &str| {
        inputs
            .circuit
            .components
            .iter()
            .any(|component| component.reference == what)
    };
    let lamp = enclosure
        .items
        .iter()
        .find(|item| item.kind == "lamp" && !of_circuit(&item.what))
        .map(|item| item.what.clone());

    // A thing named as its kind is said once: the footswitch.
    let named = |kind: &str, what: &str| {
        if what == kind {
            format!("the {kind}")
        } else {
            format!("the {kind} {what}")
        }
    };
    let mut wires: Vec<Wire> = Vec::new();
    let mut wire = |from: (&str, Option<[i32; 3]>), to: (&str, Option<[i32; 3]>), carries: &str| {
        let length = match (from.1, to.1) {
            (Some(a), Some(b)) => {
                let straight = (0..3)
                    .map(|axis| (f64::from(a[axis]) - f64::from(b[axis])).powi(2))
                    .sum::<f64>()
                    .sqrt()
                    / 1000.0;
                // A whole number of millimetres, far below what a u32
                // holds.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let cut = (straight.ceil() as u32 + SLACK).div_ceil(ROUND) * ROUND;
                Some(cut)
            }
            _ => None,
        };
        wires.push(Wire {
            from: from.0.to_owned(),
            to: to.0.to_owned(),
            carries: carries.to_owned(),
            length,
        });
    };
    let board_pad = |placed: Option<&Placed>, name: &str| -> (String, Option<[i32; 3]>) {
        (format!("the board's pad {name}"), placed.and_then(pad_at))
    };
    let ground = board_pad(ground_pad, ground_name);
    let ground = (ground.0.as_str(), ground.1);

    let inputs_of = |kind: &str| -> Vec<&str> {
        inputs
            .circuit
            .ports
            .iter()
            .filter(|port| port.kind == kind)
            // One that is off the board is wired as a thing off it is.
            .filter(|port| !board.is_off(OffKey::Port(&port.name)))
            .map(|port| port.name.as_str())
            .collect()
    };
    let (ins, outs, supplies) = (inputs_of("input"), inputs_of("output"), inputs_of("supply"));
    let bypass = match (&footswitch, ins.as_slice(), outs.as_slice()) {
        (Some(switch), [input], [output]) if has(input, "jack") && has(output, "jack") => {
            Some((switch.clone(), *input, *output))
        }
        _ => None,
    };
    for name in supplies {
        let pad = board_pad(pad_of_port(name), name);
        if has(name, "socket") {
            let socket = named("socket", name);
            // A supply under the ground has its negative pole on its
            // pad, and the ground takes the positive one.
            let under = inputs
                .circuit
                .ports
                .iter()
                .find(|port| port.kind == "supply" && port.name == name)
                .and_then(|port| port.voltage.as_deref())
                .and_then(|volts| crate::circuit::parse_quantity(volts, crate::circuit::Unit::Volt))
                .is_some_and(|volts| volts < 0.0);
            let (its, grounds) = if under {
                ("negative", "positive")
            } else {
                ("positive", "negative")
            };
            wire(
                (&format!("{socket}, its {its} pole"), item_at(name)),
                (&pad.0, pad.1),
                name,
            );
            wire(
                (&format!("{socket}, its {grounds} pole"), item_at(name)),
                ground,
                "ground",
            );
            notes.push(format!(
                "which contact of {socket} is positive is the supply's doing and no record \
                 says it: a barrel plug has its centre positive on some supplies and \
                 negative on others; measure before soldering"
            ));
        } else {
            notes.push(format!(
                "the supply {name} has no socket in the enclosure: how it reaches the board's \
                 pad is not known"
            ));
        }
    }
    match &bypass {
        Some((switch, input, output)) => {
            let switch_said = named("footswitch", switch);
            let at = item_at(switch);
            let (in_pad, out_pad) = (
                board_pad(pad_of_port(input), input),
                board_pad(pad_of_port(output), output),
            );
            wire(
                (
                    &format!("{}, its tip", named("jack", input)),
                    item_at(input),
                ),
                (&format!("{switch_said}, pole 1, common"), at),
                "the signal in",
            );
            wire(
                (&format!("{switch_said}, pole 1, on"), at),
                (&in_pad.0, in_pad.1),
                input,
            );
            wire(
                (&out_pad.0, out_pad.1),
                (&format!("{switch_said}, pole 2, on"), at),
                output,
            );
            wire(
                (&format!("{switch_said}, pole 2, common"), at),
                (
                    &format!("{}, its tip", named("jack", output)),
                    item_at(output),
                ),
                "the signal out",
            );
            wire(
                (&format!("{switch_said}, pole 1, off"), at),
                (&format!("{switch_said}, pole 2, off"), at),
                "the signal past the circuit when it is off",
            );
            notes.push(
                "the wires between the jacks, the footswitch and the board are the usual true \
                 bypass with a switch of three poles: no schematic of the project says them, \
                 so they are a rule of ours"
                    .to_owned(),
            );
        }
        None => {
            if let Some(switch) = &footswitch {
                // Said, and not left out without a word: a bypass is
                // between one input and one output.
                notes.push(format!(
                    "{} is not wired: a bypass goes between one input and one output with a \
                     jack each, and the circuit has {} and {}; what else it switches no \
                     schematic of the project says",
                    named("footswitch", switch),
                    count(
                        ins.iter().filter(|name| has(name, "jack")).count(),
                        "input",
                        "inputs"
                    ),
                    count(
                        outs.iter().filter(|name| has(name, "jack")).count(),
                        "output",
                        "outputs"
                    ),
                ));
            }
            for (name, word) in ins
                .iter()
                .map(|name| (name, "the signal in"))
                .chain(outs.iter().map(|name| (name, "the signal out")))
            {
                let pad = board_pad(pad_of_port(name), name);
                if has(name, "jack") {
                    wire(
                        (&format!("{}, its tip", named("jack", name)), item_at(name)),
                        (&pad.0, pad.1),
                        word,
                    );
                } else {
                    notes.push(format!(
                        "the port {name} has no jack in the enclosure: how it leaves the board \
                         is not known"
                    ));
                }
            }
        }
    }
    for name in ins.iter().chain(outs.iter()) {
        if has(name, "jack") {
            wire(
                (
                    &format!("{}, its sleeve", named("jack", name)),
                    item_at(name),
                ),
                ground,
                "ground",
            );
        }
    }
    if let Some(lamp) = &lamp {
        let lamp_said = named("lamp", lamp);
        let supply = inputs
            .circuit
            .ports
            .iter()
            .find(|port| port.kind == "supply")
            .map(|port| port.name.as_str());
        match (supply, &bypass) {
            (Some(supply), Some((switch, ..))) => {
                let pad = board_pad(pad_of_port(supply), supply);
                wire(
                    (&pad.0, pad.1),
                    (
                        &format!("{lamp_said}, its anode, through its resistor"),
                        item_at(lamp),
                    ),
                    supply,
                );
                wire(
                    (&format!("{lamp_said}, its cathode"), item_at(lamp)),
                    (
                        &format!("{}, pole 3, on", named("footswitch", switch)),
                        item_at(switch),
                    ),
                    "the lamp's return",
                );
                wire(
                    (
                        &format!("{}, pole 3, common", named("footswitch", switch)),
                        item_at(switch),
                    ),
                    ground,
                    "ground",
                );
                notes.push(format!(
                    "{lamp_said} and its resistor are in no schematic and its resistor in no \
                     bill: add the resistor as an extra line (`daudio bom extra`), of a value \
                     for the lamp's current at the supply's voltage"
                ));
            }
            _ => notes.push(format!(
                "{lamp_said} is in no schematic: how it is wired is not known"
            )),
        }
    }
    // What stands off the board on wires, whatever it is: a wire from
    // each of its pads on the board to the pin the pad is for. The
    // circuit says which net each carries; nothing here is a rule of
    // ours but the length.
    let pads = board.pads(inputs.circuit, inputs.catalogue);
    let said_of = |reference: &str| {
        inputs
            .circuit
            .components
            .iter()
            .find(|component| component.reference == reference)
            .map_or_else(
                || reference.to_owned(),
                |component| format!("the {} {reference}", component.kind.replace('_', " ")),
            )
    };
    let mut standing: Vec<&str> = Vec::new();
    for placed in &board.parts {
        let Some(reference) = placed.reference.as_deref() else {
            continue;
        };
        if !crate::board::on_wires(&placed.footprint) {
            continue;
        }
        standing.push(reference);
        let there = item_at(reference);
        for pad in pads.iter().filter(|pad| pad.of == reference) {
            let from = enclosure.board.as_ref().map(|place| {
                [
                    place.at[0] + pad.at[0] - corner[0],
                    place.at[1] + pad.at[1] - corner[1],
                    place.under,
                ]
            });
            // The pins of the circuit on this pad: `RV1.2`, or a
            // section's, `U1a.out`.
            let pins: Vec<&str> = pad
                .pins
                .iter()
                .map(|pin| pin.split_once('.').map_or(pin.as_str(), |(_, pin)| pin))
                .collect();
            let to = if pins.is_empty() {
                format!("{}, a pin nothing is connected to", said_of(reference))
            } else {
                format!(
                    "{}, its pin{} {}",
                    said_of(reference),
                    if pins.len() == 1 { "" } else { "s" },
                    pins.join(" and ")
                )
            };
            let Some(net) = &pad.net else {
                continue;
            };
            wire(
                (
                    &format!("the board's pad {reference}.{}", pad.pad),
                    placed.at.and(from),
                ),
                (&to, there),
                net,
            );
        }
        if there.is_none() {
            notes.push(format!(
                "{reference} stands off the board and the enclosure has no place for it: its \
                 wires have no lengths"
            ));
        }
    }
    // What is said to be off the board: a wire from each pin to the pad
    // of the board on its net. A pin whose net has nothing on the board
    // is wired to other things off it, which the schematic says and
    // nothing here places.
    let mut elsewhere = 0;
    for off in board.off_wires(inputs.circuit) {
        let Some(first) = off.to.first() else {
            elsewhere += usize::from(matches!(off.how, "chassis" | "wired"));
            continue;
        };
        let placed = board
            .parts
            .iter()
            .find(|placed| placed.key().is_some_and(|key| &key.to_string() == first));
        let name = |pad: &String| {
            pad.strip_prefix("pad ")
                .or_else(|| pad.strip_prefix("port "))
                .unwrap_or(pad)
                .to_owned()
        };
        let names: Vec<String> = off.to.iter().map(name).collect();
        let from = board_pad(
            // Where there are several, which one is the builder's to
            // choose, and the length is not worked out.
            placed.filter(|_| names.len() == 1),
            &names.join(" or "),
        );
        // A part's pin is `V1a.p`; a port is named whole.
        let (to, what) = match off.pin.split_once('.') {
            Some((component, pin)) => (
                format!("{}, its pin {pin}", said_of(component)),
                off.of.as_str(),
            ),
            None => (
                format!("the {}", off.pin),
                off.of.strip_prefix("port ").unwrap_or(&off.of),
            ),
        };
        wire((&from.0, from.1), (&to, item_at(what)), &off.net);
    }
    if elsewhere > 0 {
        notes.push(format!(
            "{} of what is off the board {} on no net of the board: {} wired off it as the \
             schematic says, and no length is worked out",
            count(elsewhere, "pin", "pins"),
            if elsewhere == 1 { "is" } else { "are" },
            if elsewhere == 1 { "it is" } else { "they are" },
        ));
    }
    // What is on a panel and has pads of its own on the board: nothing
    // says whether it stands on the board there or is wired to it.
    for item in &enclosure.items {
        let Some(placed) = board
            .parts
            .iter()
            .find(|placed| placed.reference.as_deref() == Some(item.what.as_str()))
        else {
            continue;
        };
        if standing.contains(&item.what.as_str())
            || board
                .footprint(&placed.footprint)
                .is_none_or(|footprint| footprint.panel.is_some())
        {
            continue;
        }
        notes.push(format!(
            "{} is on the {} of the enclosure and has the footprint {} on the board: whether it \
             stands on the board there or is wired to it nothing says, and no wires are listed \
             for it; a footprint of wires (`WIRE-n`) says that it is wired",
            item.what, item.panel, placed.footprint
        ));
    }
    if size.is_none() || enclosure.board.is_none() {
        notes.push(
            "the wires have no lengths: the enclosure does not say where the board sits".to_owned(),
        );
    } else if !wires.is_empty() {
        notes.push(format!(
            "a wire's length is the straight line between its ends in the box and {SLACK} mm of \
             slack, rounded up to {ROUND} mm: an estimate of ours, to be measured before the \
             first is cut"
        ));
    }
    wires
}

fn tests(inputs: &Inputs<'_>) -> Tests {
    let circuit = inputs.circuit;
    let mut tests = Tests::default();
    let polar: Vec<String> = devices(circuit)
        .iter()
        .filter(|device| {
            matches!(
                device.kind(),
                "capacitor_polarized" | "diode" | "zener" | "led" | "opamp"
            )
        })
        .map(|device| device.reference.clone())
        .collect();
    tests
        .before_power
        .push("Look at every joint: none dull or bridged, no lead touching another.".to_owned());
    if !polar.is_empty() {
        tests
            .before_power
            .push(format!("Check the way round of {}.", polar.join(", ")));
    }
    for port in circuit.ports.iter().filter(|port| port.kind == "supply") {
        tests.before_power.push(format!(
            "With no power, measure the resistance from {} to ground: it must not be a short \
             (a few ohms or less). A reading that climbs is a capacitor charging.",
            port.name
        ));
    }
    match inputs.point {
        None => {
            tests.no_figures = "there is no run at rest of the circuit as it is: run it \
                                (`daudio sim run op`) for the voltages and the current"
                .to_owned();
        }
        Some(point) => {
            for (name, volts, amps) in inputs.supplies {
                let within = (amps.abs() * AMPS_WITHIN).max(AMPS_AT_LEAST);
                tests.first_power.push(Reading {
                    name: format!("{name} current"),
                    expect: format!(
                        "{} at {}, between {} and {}",
                        eng(amps.abs(), "A"),
                        eng(*volts, "V"),
                        eng((amps.abs() - within).max(0.0), "A"),
                        eng(amps.abs() + within, "A")
                    ),
                    low: (amps.abs() - within).max(0.0),
                    high: amps.abs() + within,
                    unit: "A".to_owned(),
                });
            }
            for (net, volts) in &point.nets {
                if volts.abs() < 0.05 {
                    continue;
                }
                let within = (volts.abs() * VOLTS_WITHIN).max(VOLTS_AT_LEAST);
                tests.first_power.push(Reading {
                    name: net.clone(),
                    expect: format!(
                        "{}, between {} and {}",
                        eng(*volts, "V"),
                        eng(volts - within, "V"),
                        eng(volts + within, "V")
                    ),
                    low: volts - within,
                    high: volts + within,
                    unit: "V".to_owned(),
                });
            }
        }
    }
    match inputs.verdicts {
        Some(verdicts) if !verdicts.is_empty() => {
            for verdict in verdicts {
                tests.signal.push(format!(
                    "{}: the design gives {}",
                    verdict.target,
                    verdict.text.trim()
                ));
            }
        }
        _ if inputs.targets > 0 => tests.signal.push(
            "The project's targets were not measured: `daudio measure check` says what a unit \
             is held to."
                .to_owned(),
        ),
        _ => tests.signal.push(
            "The project has no targets: with a signal in, check that there is one out, and \
             that each control does what its name says."
                .to_owned(),
        ),
    }
    for device in devices(circuit)
        .iter()
        .filter(|device| device.kind() == "trimmer")
    {
        let at = circuit
            .controls
            .iter()
            .find(|control| control.reference == device.reference)
            .map(|control| control.name.clone());
        tests.trimmers.push(format!(
            "{}{}: set it to its position in the circuit before power; no procedure for \
             adjusting it is recorded",
            device.reference,
            at.map_or_else(String::new, |name| format!(" ({name})"))
        ));
    }
    tests.listening = vec![
        "With an instrument and an amplifier: no hum or crackle with every control at its \
         least and its most."
            .to_owned(),
        "Each control changes what its name says, smoothly over its whole turn.".to_owned(),
    ];
    tests.record = ["serial number", "day", "built by"]
        .into_iter()
        .map(str::to_owned)
        .chain(tests.first_power.iter().map(|reading| reading.name.clone()))
        .chain(["signal tests passed", "listening check passed", "notes"].map(str::to_owned))
        .collect();
    tests
}

fn safety(inputs: &Inputs<'_>, check: Option<&Check>) -> Vec<String> {
    let mains = check.is_some_and(|check| check.mains);
    let mut said = Vec::new();
    // What the supplies say, and what the run at rest found on any net:
    // a circuit makes voltages its supply ports do not state, behind a
    // transformer, a rectifier or a converter.
    let highest = inputs.point.map(|point| {
        point
            .nets
            .values()
            .fold(0.0_f64, |highest, volts| highest.max(volts.abs()))
    });
    let high = highest.is_some_and(|volts| volts > crate::enclosure::HAZARDOUS);
    if mains || high || hazardous(inputs.circuit) {
        said.push(
            "This build has voltages that can kill. Nothing here is a certification, and no \
             check below makes it one."
                .to_owned(),
        );
        said.push(
            "Work on it only unplugged, and with its supply capacitors discharged through a \
             resistor and measured to be empty."
                .to_owned(),
        );
        if mains {
            said.push(
                "Mains: a fuse in the live wire before anything else, the earth wire to the \
                 chassis by its own bolt and longer than live and neutral, every mains joint \
                 covered, and a strain relief on the cable."
                    .to_owned(),
            );
            said.push(
                "Before the first power: measure earth from the plug's pin to every metal \
                 part that can be touched; it must be a fraction of an ohm."
                    .to_owned(),
            );
        }
        said.push(
            "First power through a lamp limiter or a variable transformer, one hand away \
             from the chassis."
                .to_owned(),
        );
    } else if highest.is_some() {
        said.push(
            "A low-voltage build: nothing in it is a hazardous voltage. Check the supply's \
             polarity before plugging it in."
                .to_owned(),
        );
    } else {
        said.push(
            "Its supplies are low voltages, but no run at rest says the same of every net: \
             what a transformer, a rectifier or a converter makes of them is not known. Run \
             it at rest (`daudio sim run op`) before taking it for a low-voltage build, and \
             check the supply's polarity before plugging it in."
                .to_owned(),
        );
    }
    said
}

/// Works a plan out.
pub fn derive(inputs: &Inputs<'_>) -> Plan {
    let left = inputs
        .board
        .map(|board| board.left(inputs.circuit, inputs.catalogue));
    let faults = inputs
        .board
        .map(|board| board.faults(inputs.circuit, inputs.catalogue, inputs.point));
    let check = inputs
        .enclosure
        .map(|enclosure| enclosure.check(inputs.circuit, inputs.board, inputs.catalogue));
    let gates = gates(inputs, faults.as_deref(), left.as_deref(), check.as_ref());
    let mut notes = Vec::new();
    let wires = wiring(inputs, &mut notes);
    let units = inputs.choices.units;
    let prefix = if inputs.choices.serial.is_empty() {
        inputs
            .name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(16)
            .collect::<String>()
    } else {
        inputs.choices.serial.clone()
    };
    let kit = inputs
        .bom
        .lines
        .iter()
        .filter(|line| line.fit)
        .map(|line| {
            let fitted = line.quantity.saturating_mul(units);
            let spare = spares(&line.kind, fitted, units);
            format!(
                "{} x {} ({}){}",
                line.quantity,
                line.description,
                line.refs.join(", "),
                if units == 1 {
                    format!("; {spare} spare")
                } else {
                    format!("; the batch has {spare} spare")
                }
            )
        })
        .chain(inputs.bom.extras.iter().map(|extra| {
            format!(
                "{} x {} ({})",
                extra.extra.quantity, extra.extra.description, extra.extra.id
            )
        }))
        .collect();
    notes.push(
        "spares are a rule of ours: of resistors, small capacitors and diodes one in ten more \
         and at least two; of electrolytics, trimmers and transistors one in twenty and at \
         least one; of the rest none, and one from ten units on"
            .to_owned(),
    );
    notes.push(format!(
        "at first power a voltage may be {}% or {} V from the run's, whichever is more, and a \
         supply's current {}% or {} mA: tolerances of ours",
        VOLTS_WITHIN * 100.0,
        VOLTS_AT_LEAST,
        AMPS_WITHIN * 100.0,
        AMPS_AT_LEAST * 1000.0
    ));
    notes.push(
        "the order of soldering is by kind, the lowest first as a rule of ours: no record \
         states a part's height"
            .to_owned(),
    );
    Plan {
        name: inputs.name.to_owned(),
        of: inputs.of.to_owned(),
        units,
        ready: gates.iter().all(|gate| gate.state == "pass"),
        orders: orders(inputs),
        costs: costs(inputs),
        assembly: assembly(inputs, &wires),
        wiring: wires,
        tests: tests(inputs),
        safety: safety(inputs, check.as_ref()),
        kit,
        serial: format!("{prefix}-0001, {prefix}-0002, and on"),
        gates,
        notes,
    }
}

/// The headings of a plan's document, in order.
pub const HEADINGS: [&str; 8] = [
    "Readiness",
    "Orders",
    "Assembly",
    "Wiring",
    "Test and set-up",
    "Safety",
    "Batch",
    "What this rests on",
];

impl Plan {
    /// Whether a plan made from `of` is this one's project still.
    pub fn out_of_date(&self, of: &str) -> bool {
        self.of != of
    }

    fn head(&self) -> String {
        format!(
            "{}: a production plan for {}",
            self.name,
            count(self.units as usize, "unit", "units")
        )
    }

    /// The parts of the document: a heading and its lines, where a line
    /// that starts a step or a list is marked by what it begins with
    /// (`## `, `- `, `  `).
    fn sections(&self, boxes: bool) -> Vec<(&'static str, Vec<String>)> {
        let tick = if boxes { "- [ ] " } else { "- " };
        let mut sections = Vec::new();

        let mut lines = vec![if self.ready {
            "Every gate passes: the orders can be placed.".to_owned()
        } else {
            format!(
                "Not ready: {} of {} gates do not pass. Nothing should be ordered yet.",
                self.gates
                    .iter()
                    .filter(|gate| gate.state != "pass")
                    .count(),
                self.gates.len()
            )
        }];
        for gate in &self.gates {
            lines.push(format!(
                "- {} {}: {} (`{}`)",
                match gate.state.as_str() {
                    "pass" => "pass",
                    "fail" => "FAIL",
                    _ => "not known",
                },
                gate.name,
                gate.said,
                gate.command
            ));
        }
        sections.push((HEADINGS[0], lines));

        let mut lines = vec!["Place them in this order: the longest lead first.".to_owned()];
        for (at, order) in self.orders.iter().enumerate() {
            lines.push(format!("## {}. {}", at + 1, order.name));
            lines.extend(order.lines.iter().map(|line| format!("{tick}{line}")));
            if !order.amount.is_empty() {
                lines.push(format!("  comes to {}", order.amount));
            }
            lines.push(format!("  lead time: {}", order.lead));
            lines.push(format!("  what to give it: `{}`", order.command));
        }
        if self.orders.is_empty() {
            lines.push(
                "Nothing can be ordered yet: there is no board, no enclosure and no offer."
                    .to_owned(),
            );
        }
        lines.extend(self.costs.iter().map(|cost| format!("- {cost}")));
        sections.push((HEADINGS[1], lines));

        let mut lines = Vec::new();
        for (at, step) in self.assembly.iter().enumerate() {
            lines.push(format!("## Step {}. {}", at + 1, step.title));
            if !step.mind.is_empty() {
                lines.push(format!("  {}", step.mind));
            }
            if step.picture {
                lines.push(format!("!picture step-{}", at + 1));
            }
            for part in &step.parts {
                lines.push(format!(
                    "{tick}{}: {}{}",
                    part.reference,
                    part.what,
                    if part.at.is_empty() {
                        String::new()
                    } else {
                        format!(", at {}", part.at)
                    }
                ));
            }
            lines.extend(step.lines.iter().map(|line| format!("{tick}{line}")));
        }
        sections.push((HEADINGS[2], lines));

        let mut lines = Vec::new();
        if self.wiring.is_empty() {
            lines.push(
                "No wire is worked out: that takes a board with its wire pads and an \
                 enclosure with its jacks."
                    .to_owned(),
            );
        } else {
            lines.push("!picture wiring".to_owned());
            lines.extend(
                self.wiring
                    .iter()
                    .enumerate()
                    .map(|(at, wire)| format!("{tick}{}. {}", at + 1, wire.said())),
            );
        }
        sections.push((HEADINGS[3], lines));

        let tests = &self.tests;
        let mut lines = vec!["## Before power".to_owned()];
        lines.extend(
            tests
                .before_power
                .iter()
                .map(|line| format!("{tick}{line}")),
        );
        lines.push("## First power".to_owned());
        if !tests.no_figures.is_empty() {
            lines.push(format!("  No figures: {}.", tests.no_figures));
        }
        lines.extend(
            tests
                .first_power
                .iter()
                .map(|reading| format!("{tick}{}: {}", reading.name, reading.expect)),
        );
        lines.push("## Signal".to_owned());
        lines.extend(tests.signal.iter().map(|line| format!("{tick}{line}")));
        if !tests.trimmers.is_empty() {
            lines.push("## Trimmers".to_owned());
            lines.extend(tests.trimmers.iter().map(|line| format!("{tick}{line}")));
        }
        lines.push("## Listening".to_owned());
        lines.extend(tests.listening.iter().map(|line| format!("{tick}{line}")));
        lines.push("## The unit's record".to_owned());
        lines.extend(
            tests
                .record
                .iter()
                .map(|field| format!("- {field}: ______")),
        );
        sections.push((HEADINGS[4], lines));

        sections.push((
            HEADINGS[5],
            self.safety.iter().map(|line| format!("- {line}")).collect(),
        ));

        let mut lines = vec![format!(
            "{} built. Serial numbers: {}.",
            count(self.units as usize, "unit is", "units are"),
            self.serial
        )];
        lines.push("## A unit's kit".to_owned());
        lines.extend(self.kit.iter().map(|line| format!("{tick}{line}")));
        lines.push(
            "  Each built unit is logged with its readings: `daudio build unit SERIAL`.".to_owned(),
        );
        sections.push((HEADINGS[6], lines));

        let mut lines: Vec<String> = self.notes.iter().map(|note| format!("- {note}")).collect();
        lines.push(format!(
            "- made from the project as `{}` names it: after any change to the circuit, the \
             board, the enclosure, the bill or the offers this plan is out of date",
            self.of
        ));
        sections.push((HEADINGS[7], lines));
        sections
    }

    /// The plan as Markdown, with its pictures named as files beside it.
    pub fn markdown(&self) -> String {
        self.written(false)
    }

    /// The same as lists to tick.
    pub fn checklist(&self) -> String {
        self.written(true)
    }

    fn written(&self, boxes: bool) -> String {
        let mut text = format!("# {}\n", self.head());
        for (heading, lines) in self.sections(boxes) {
            write!(text, "\n## {heading}\n\n").ok();
            for line in lines {
                if let Some(title) = line.strip_prefix("## ") {
                    write!(text, "\n### {title}\n\n").ok();
                } else if let Some(name) = line.strip_prefix("!picture ") {
                    writeln!(text, "\n![{name}]({name}.svg)\n").ok();
                } else if let Some(rest) = line.strip_prefix("  ") {
                    writeln!(text, "{rest}\n").ok();
                } else {
                    writeln!(text, "{line}").ok();
                }
            }
        }
        text
    }

    /// The plan as text for a terminal: the Markdown without its
    /// pictures.
    pub fn text(&self) -> String {
        self.markdown()
            .lines()
            .filter(|line| !line.starts_with("!["))
            .fold(String::new(), |mut text, line| {
                // No two empty lines in a row.
                if !(line.is_empty() && text.ends_with("\n\n")) {
                    text.push_str(line);
                    text.push('\n');
                }
                text
            })
    }

    /// The diagram of the wires: each thing a box with the ends it has,
    /// the things on the panels at the left, a footswitch in the middle
    /// and the board at the right, and each wire a line with its number
    /// in the list. It says what joins what, not where anything is.
    pub fn wiring_picture(&self, palette: &Palette) -> Option<Picture> {
        // An end is a thing and which of its ends: `the jack in` and
        // `its tip`; every pad of the board is the board's.
        fn end(said: &str) -> (String, String) {
            if let Some(pad) = said.strip_prefix("the board's pad ") {
                return ("the board".to_owned(), format!("pad {pad}"));
            }
            match said.split_once(", ") {
                Some((thing, which)) => (thing.to_owned(), which.to_owned()),
                None => (said.to_owned(), String::new()),
            }
        }
        struct Thing {
            name: String,
            column: usize,
            ends: Vec<String>,
            top: f64,
        }
        const ROW: f64 = 5.0;
        const WIDE: f64 = 58.0;
        const LEFT: [f64; 3] = [0.0, 92.0, 184.0];
        if self.wiring.is_empty() {
            return None;
        }
        let mut things: Vec<Thing> = Vec::new();
        for wire in &self.wiring {
            for said in [&wire.from, &wire.to] {
                let (name, which) = end(said);
                let column = if name == "the board" {
                    2
                } else if name.starts_with("the footswitch") {
                    1
                } else {
                    0
                };
                let at = match things.iter().position(|thing| thing.name == name) {
                    Some(at) => at,
                    None => {
                        things.push(Thing {
                            name,
                            column,
                            ends: Vec::new(),
                            top: 0.0,
                        });
                        things.len() - 1
                    }
                };
                if !things[at].ends.contains(&which) {
                    things[at].ends.push(which);
                }
            }
        }
        let mut next = [0.0_f64; 3];
        for thing in &mut things {
            thing.ends.sort();
            thing.top = next[thing.column];
            next[thing.column] += (thing.ends.len() as f64 + 1.0) * ROW + 8.0;
        }
        let tall = next.iter().copied().fold(0.0, f64::max);
        let mut pieces = Vec::new();
        for thing in &things {
            let x = LEFT[thing.column];
            let high = (thing.ends.len() as f64 + 1.0) * ROW + 2.0;
            let mut piece = format!(
                "<g class=\"thing\"><rect x=\"{x:.1}\" y=\"{:.1}\" width=\"{WIDE}\" \
                 height=\"{high:.1}\"/><text class=\"name\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                thing.top,
                x + 2.0,
                thing.top + ROW * 0.75,
                esc(&thing.name)
            );
            for (row, which) in thing.ends.iter().enumerate() {
                write!(
                    piece,
                    "<text x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                    x + 4.0,
                    thing.top + ROW * (row as f64 + 1.75),
                    esc(if which.is_empty() { "its lead" } else { which })
                )
                .ok();
            }
            piece.push_str("</g>");
            pieces.push(piece);
        }
        // Where a wire leaves an end: the side of its box that faces the
        // other end's column, the right side between two of one column.
        let anchor = |said: &str, other: &str| -> (f64, f64, f64) {
            let (name, which) = end(said);
            let (other_name, _) = end(other);
            let thing = things.iter().find(|thing| thing.name == name);
            let other = things.iter().find(|thing| thing.name == other_name);
            let (Some(thing), Some(other)) = (thing, other) else {
                return (0.0, 0.0, 1.0);
            };
            let row = thing.ends.iter().position(|had| *had == which).unwrap_or(0);
            let y = thing.top + ROW * (row as f64 + 1.5);
            if other.column < thing.column {
                (LEFT[thing.column], y, -1.0)
            } else {
                (LEFT[thing.column] + WIDE, y, 1.0)
            }
        };
        for (at, wire) in self.wiring.iter().enumerate() {
            let (x1, y1, out1) = anchor(&wire.from, &wire.to);
            let (x2, y2, out2) = anchor(&wire.to, &wire.from);
            // Each wire bends at its own distance, so that two do not
            // lie on each other.
            let bend = 10.0 + (at % 6) as f64 * 2.5;
            pieces.push(format!(
                "<g class=\"wire\"><path d=\"M{x1:.1} {y1:.1} C{:.1} {y1:.1} {:.1} {y2:.1} \
                 {x2:.1} {y2:.1}\"/><circle cx=\"{x1:.1}\" cy=\"{y1:.1}\" r=\"0.8\"/>\
                 <circle cx=\"{x2:.1}\" cy=\"{y2:.1}\" r=\"0.8\"/>\
                 <text x=\"{:.1}\" y=\"{:.1}\">{}</text></g>",
                x1 + out1 * bend,
                x2 + out2 * bend,
                x1 + out1 * 2.0 - if out1 < 0.0 { 3.0 } else { 0.0 },
                y1 - 0.9,
                at + 1
            ));
        }
        let style = format!(
            ".thing rect{{fill:{paper};stroke:{ink};stroke-width:0.3}}\
             .thing text{{fill:{faint};font-family:ui-monospace,monospace;font-size:2.6px}}\
             .thing .name{{fill:{ink};font-family:system-ui,sans-serif;font-weight:600;\
             font-size:2.8px}}\
             .wire path{{fill:none;stroke:{wire};stroke-width:0.35}}\
             .wire circle{{fill:{wire}}}\
             .wire text{{fill:{ink};font-family:ui-monospace,monospace;font-size:2.4px;\
             font-weight:600}}",
            paper = palette.paper,
            ink = palette.ink,
            faint = palette.faint,
            wire = palette.probes[0],
        );
        Some(on_sheet(
            [-18.0, -6.0, LEFT[2] + WIDE + 18.0, tall + 2.0],
            &style,
            palette,
            None,
            pieces.iter().map(String::as_str),
        ))
    }

    /// The plan as pages of a document, each an SVG of an A4 sheet in a
    /// 96th of an inch, with the headings that begin on it. `pictures`
    /// are by the names the Markdown gives them (`step-3`, `wiring`).
    pub fn pages(&self, pictures: &BTreeMap<String, Picture>, palette: &Palette) -> Vec<Page> {
        let mut layout = Layout::new(palette);
        layout.title(&self.head());
        for (heading, lines) in self.sections(true) {
            layout.heading(heading);
            for line in lines {
                if let Some(title) = line.strip_prefix("## ") {
                    layout.sub(title);
                } else if let Some(name) = line.strip_prefix("!picture ") {
                    if let Some(picture) = pictures.get(name) {
                        layout.picture(picture);
                    }
                } else if let Some(rest) = line.strip_prefix("- [ ] ") {
                    layout.item(rest, true);
                } else if let Some(rest) = line.strip_prefix("- ") {
                    layout.item(rest, false);
                } else {
                    layout.prose(line.trim_start());
                }
            }
        }
        layout.finish()
    }
}

/// A document of a title and sections, laid out as a plan's pages are:
/// a line that begins `- ` is an item of a list, another is prose.
pub fn document(
    title: &str,
    sections: &[(&'static str, Vec<String>)],
    palette: &Palette,
) -> Vec<Page> {
    let mut layout = Layout::new(palette);
    layout.title(title);
    for (heading, lines) in sections {
        layout.heading(heading);
        for line in lines {
            match line.strip_prefix("- ") {
                Some(rest) => layout.item(rest, false),
                None => layout.prose(line),
            }
        }
    }
    layout.finish()
}

/// One page of a plan's document.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// The headings that begin on it.
    pub headings: Vec<String>,
    pub svg: String,
}

/// An A4 sheet in a 96th of an inch, and its margin.
const SHEET: [f64; 2] = [793.7, 1122.5];
const MARGIN: f64 = 56.0;
/// How wide a character is taken to be, as a part of its height: no
/// font is measured here, so a line is broken early rather than late.
const WIDE: f64 = 0.56;

struct Layout<'a> {
    palette: &'a Palette,
    pages: Vec<Page>,
    body: String,
    headings: Vec<String>,
    y: f64,
}

impl<'a> Layout<'a> {
    fn new(palette: &'a Palette) -> Self {
        Self {
            palette,
            pages: Vec::new(),
            body: String::new(),
            headings: Vec::new(),
            y: MARGIN,
        }
    }

    fn room(&mut self, needed: f64) {
        if self.y + needed > SHEET[1] - MARGIN {
            self.turn();
        }
    }

    fn turn(&mut self) {
        let number = self.pages.len() + 1;
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" \
             height=\"{h}\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"{paper}\"/>\n{body}\
             <text x=\"{x}\" y=\"{y}\" style=\"font-family:ui-monospace,monospace;font-size:9px;\
             fill:{faint};text-anchor:end\">{number}</text>\n</svg>\n",
            w = SHEET[0],
            h = SHEET[1],
            paper = self.palette.paper,
            body = self.body,
            x = SHEET[0] - MARGIN,
            y = SHEET[1] - MARGIN / 2.0,
            faint = self.palette.faint,
        );
        self.pages.push(Page {
            headings: std::mem::take(&mut self.headings),
            svg,
        });
        self.body.clear();
        self.y = MARGIN;
    }

    fn line(&mut self, text: &str, x: f64, size: f64, style: &str) {
        self.y += size * 1.45;
        writeln!(
            self.body,
            "<text x=\"{x}\" y=\"{:.1}\" style=\"font-size:{size}px;fill:{};{style}\">{}</text>",
            self.y,
            self.palette.ink,
            esc(text)
        )
        .ok();
    }

    /// Text in lines no wider than the sheet, broken at spaces.
    fn wrapped(&mut self, text: &str, x: f64, size: f64, style: &str) {
        // A whole number of characters, never many.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let most = (((SHEET[0] - MARGIN - x) / (size * WIDE)) as usize).max(20);
        let mut line = String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > most {
                self.room(size * 1.45);
                self.line(&line, x, size, style);
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            self.room(size * 1.45);
            self.line(&line, x, size, style);
        }
    }

    fn title(&mut self, text: &str) {
        self.wrapped(
            text,
            MARGIN,
            20.0,
            "font-family:system-ui,sans-serif;font-weight:600",
        );
        self.y += 8.0;
    }

    fn heading(&mut self, text: &str) {
        // A heading is never the last thing on a page.
        self.room(90.0);
        self.y += 14.0;
        self.headings.push(text.to_owned());
        self.line(
            text,
            MARGIN,
            15.0,
            "font-family:system-ui,sans-serif;font-weight:600",
        );
        self.y += 4.0;
    }

    fn sub(&mut self, text: &str) {
        self.room(60.0);
        self.y += 8.0;
        self.wrapped(
            text,
            MARGIN,
            11.5,
            "font-family:system-ui,sans-serif;font-weight:600",
        );
    }

    fn prose(&mut self, text: &str) {
        self.wrapped(text, MARGIN, 10.0, "font-family:system-ui,sans-serif");
    }

    fn item(&mut self, text: &str, tick: bool) {
        self.room(10.0 * 1.45);
        let top = self.y + 6.0;
        if tick {
            writeln!(
                self.body,
                "<rect x=\"{}\" y=\"{top:.1}\" width=\"8\" height=\"8\" fill=\"none\" \
                 stroke=\"{}\" stroke-width=\"0.8\"/>",
                MARGIN, self.palette.ink
            )
            .ok();
        } else {
            writeln!(
                self.body,
                "<circle cx=\"{}\" cy=\"{:.1}\" r=\"1.6\" fill=\"{}\"/>",
                MARGIN + 4.0,
                top + 4.0,
                self.palette.ink
            )
            .ok();
        }
        self.wrapped(
            text,
            MARGIN + 16.0,
            10.0,
            "font-family:ui-monospace,monospace",
        );
    }

    fn picture(&mut self, picture: &Picture) {
        let [w, h] = picture.size;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let wide = SHEET[0] - 2.0 * MARGIN;
        // No taller than a third of the sheet, so that a step and its
        // picture stay together.
        let scale = (wide / w).min(SHEET[1] / 3.0 / h);
        let (width, height) = (w * scale, h * scale);
        self.room(height + 12.0);
        self.y += 8.0;
        // The picture's own sheet is ten units to one of its size.
        writeln!(
            self.body,
            "<svg x=\"{MARGIN}\" y=\"{:.1}\" width=\"{width:.1}\" height=\"{height:.1}\" \
             viewBox=\"0 0 {} {}\">{}</svg>",
            self.y,
            w * 10.0,
            h * 10.0,
            picture.svg
        )
        .ok();
        self.y += height + 4.0;
    }

    fn finish(mut self) -> Vec<Page> {
        if !self.body.is_empty() || self.pages.is_empty() {
            self.turn();
        }
        self.pages
    }
}

/// A unit that was built, with what was measured on it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub serial: String,
    /// The day it was built: `2027-01-31`.
    pub built: String,
    /// What the plan it was built to was made from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub of: String,
    /// What was measured, by the name the test sheet gives it, as it was
    /// written down: `vref` to `4.48`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub readings: BTreeMap<String, String>,
    /// `pass`, `fail`, or empty where nobody said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub result: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl Unit {
    /// What is wrong with the record; none when it can be kept.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        if self.serial.is_empty() || self.serial.len() > 32 {
            found.push("a unit has a serial number, of at most 32 characters".to_owned());
        } else if !self
            .serial
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            found.push("a serial number is letters, digits, `-` and `_`".to_owned());
        }
        let day = self.built.as_bytes();
        if !(day.len() == 10
            && day.iter().enumerate().all(|(at, b)| {
                if at == 4 || at == 7 {
                    *b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            }))
        {
            found.push("the day a unit was built is written 2027-01-31".to_owned());
        }
        if !matches!(self.result.as_str(), "" | "pass" | "fail") {
            found.push("a unit's result is pass or fail".to_owned());
        }
        for (name, value) in &self.readings {
            if name.is_empty()
                || name.chars().count() > 64
                || value.chars().count() > 64
                || name.chars().chain(value.chars()).any(char::is_control)
            {
                found.push("a reading is a name and what was read, a line each".to_owned());
                break;
            }
        }
        if plain(&self.note, "a note", 400).is_err()
            || plain(&self.of, "what it was built to", 80).is_err()
        {
            found.push("a unit's note is one line of at most 400 characters".to_owned());
        }
        found
    }

    /// The readings against a plan's test sheet: each that is a number
    /// outside what the sheet allows, in words.
    pub fn outside(&self, tests: &Tests) -> Vec<String> {
        let mut found = Vec::new();
        for reading in &tests.first_power {
            let Some(read) = self.readings.get(&reading.name) else {
                continue;
            };
            match read.trim().parse::<f64>() {
                Ok(value) if value < reading.low || value > reading.high => found.push(format!(
                    "{} read {read} {}, and the sheet expects {}",
                    reading.name, reading.unit, reading.expect
                )),
                Ok(_) => {}
                Err(_) => found.push(format!(
                    "{} was written `{read}`, which is not a number in {}",
                    reading.name, reading.unit
                )),
            }
        }
        found
    }
}
