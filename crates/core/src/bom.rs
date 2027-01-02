//! The bill of materials: what to buy to build a circuit.
//!
//! It is derived, every time, from the circuit, the parts catalogue and
//! what a run at rest found; it is never kept as a list of its own. What
//! a project does keep is what cannot be derived: a note on a component,
//! that one is not to be fitted, prices, and the hardware that is in no
//! schematic. That is `bom.json` in the project's folder ([`Kept`]).
//!
//! Nothing here reads or writes.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::circuit::{
    Circuit, Component, kind_named, kinds, natural_order, parse_pot, parse_quantity,
    split_reference,
};
use crate::parts::{Condition, Part, Query, key, value_unit};
use crate::reference::is_day;
use crate::results::{OperatingPoint, eng};

/// The file of what a project keeps for its bill of materials.
pub const FILE: &str = "bom.json";

/// A rated voltage should be this many times what the part sees at rest:
/// a signal swings above it, a supply runs high unloaded, and ratings
/// are for a part that is new and cool.
pub const VOLTAGE_MARGIN: f64 = 1.25;
/// A rated power should be this many times what the part dissipates at
/// rest: ratings are for 25 °C in free air.
pub const POWER_MARGIN: f64 = 2.0;

/// The least dissipation that a part with no power rating on record is
/// remarked on for, in watts.
pub const UNRATED: f64 = 0.001;
/// The power ratings resistors are sold in, in watts.
const POWERS: [f64; 10] = [0.25, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0, 25.0, 50.0, 100.0];
/// The working voltages capacitors are sold in.
const VOLTAGES: [f64; 12] = [
    16.0, 25.0, 35.0, 50.0, 63.0, 100.0, 160.0, 250.0, 400.0, 450.0, 630.0, 1000.0,
];

/// The kinds of component that are in a circuit only to simulate it.
pub const NOT_PARTS: [&str; 2] = ["voltage_source", "current_source"];

/// An amount of money as text, in ten-thousandths: `0.12` is 1200.
/// `None` if it is not an amount: digits, and up to four after a point.
pub fn money(text: &str) -> Option<i64> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || whole.len() > 12 || !digits(whole) || part.len() > 4 || !digits(part) {
        return None;
    }
    if text.contains('.') && part.is_empty() {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let part: i64 = format!("{part:0<4}").parse().ok()?;
    Some(whole * 10_000 + part)
}

/// Ten-thousandths as an amount, with two places or as many as it needs.
pub fn money_text(amount: i64) -> String {
    let (whole, part) = (amount / 10_000, amount % 10_000);
    let part = format!("{part:04}");
    let part = part.trim_end_matches('0');
    format!("{whole}.{part:0<2}")
}

/// What something cost, where and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    /// For one: `0.12`.
    pub each: String,
    /// `EUR`, `USD`.
    pub currency: String,
    /// The day it was read.
    pub date: String,
    /// Where: a shop's page, an invoice.
    pub source: String,
}

impl Price {
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        if money(&self.each).is_none() {
            found.push(format!(
                "a price is an amount such as 0.12 or 14, with at most four places; `{}` is not \
                 one",
                self.each.replace(|c: char| c.is_control(), " ")
            ));
        }
        if self.currency.len() != 3 || !self.currency.bytes().all(|b| b.is_ascii_uppercase()) {
            found.push("a currency is three capital letters: EUR, USD, GBP".to_owned());
        }
        if !is_day(&self.date) {
            found.push("the day of a price is written as 2027-01-31".to_owned());
        }
        if self.source.trim().is_empty() || self.source.chars().any(char::is_control) {
            found.push(
                "a price says where it was read, in a line: a shop's page, an invoice".to_owned(),
            );
        }
        found
    }

    fn text(&self) -> String {
        format!(
            "{} {} each ({}, {})",
            self.each, self.currency, self.source, self.date
        )
    }
}

/// What is kept of one device of the circuit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfDevice {
    /// Whether it is to be soldered in. One that is not stays in the
    /// list, costs nothing and is counted apart.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub fit: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

fn yes() -> bool {
    true
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde gives a reference")]
fn is_yes(fit: &bool) -> bool {
    *fit
}

impl Default for OfDevice {
    fn default() -> Self {
        Self {
            fit: true,
            note: String::new(),
        }
    }
}

/// A line for something that is in no schematic: an enclosure, knobs,
/// sockets, a battery clip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extra {
    /// A name to change or remove it by.
    pub id: String,
    pub description: String,
    #[serde(default = "one")]
    pub quantity: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
}

fn one() -> u32 {
    1
}

/// What a project keeps for its bill of materials.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Kept {
    /// By device: `R1`, `V1` (not `V1a`).
    pub devices: BTreeMap<String, OfDevice>,
    /// By a line's key.
    pub prices: BTreeMap<String, Price>,
    pub extras: Vec<Extra>,
    /// Where the parts are bought for, when the project says: else it
    /// is where the repository says.
    pub place: crate::buying::Place,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OnDisk {
    format: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    devices: BTreeMap<String, OfDevice>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    prices: BTreeMap<String, Price>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extras: Vec<Extra>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    region: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    currency: String,
}

fn name_of_extra(id: &str) -> Option<String> {
    let fits = !id.is_empty()
        && id.len() <= 40
        && id.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    (!fits).then(|| {
        format!(
            "`{}` is not a name for an extra line: use small letters, digits and `-`, as in \
             enclosure or knob-chicken-head",
            id.replace(|c: char| c.is_control(), " ")
        )
    })
}

impl Extra {
    pub fn problems(&self) -> Vec<String> {
        let mut found: Vec<String> = name_of_extra(&self.id).into_iter().collect();
        let line = |what: &str, text: &str| {
            (text.chars().any(char::is_control) || text.chars().count() > 400)
                .then(|| format!("{what} is one line of text, of at most 400 characters"))
        };
        if self.description.trim().is_empty() {
            found.push("an extra line says what it is: \"1590B enclosure\"".to_owned());
        }
        found.extend(line("the description", &self.description));
        found.extend(line("the note", &self.note));
        if self.quantity == 0 || self.quantity > 10_000 {
            found.push("the quantity is from 1 to 10000".to_owned());
        }
        if let Some(price) = &self.price {
            found.extend(price.problems());
        }
        found
    }
}

impl Kept {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let read: OnDisk = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if read.format != 1 {
            return Err(format!(
                "it is in format {}, and this dreamer-audio reads format 1",
                read.format
            ));
        }
        for (device, of) in &read.devices {
            if split_reference(device).is_none_or(|(_, section)| section.is_some()) {
                return Err(format!("`{device}` is not a device's reference"));
            }
            if of.note.chars().any(char::is_control) || of.note.chars().count() > 400 {
                return Err(format!("the note on {device} is not one line of text"));
            }
        }
        for (line, price) in &read.prices {
            if let Some(problem) = price.problems().first() {
                return Err(format!("the price of `{line}`: {problem}"));
            }
        }
        let mut seen = Vec::new();
        for extra in &read.extras {
            if let Some(problem) = extra.problems().first() {
                return Err(format!("the extra line `{}`: {problem}", extra.id));
            }
            if seen.contains(&&extra.id) {
                return Err(format!("the extra line `{}` is there twice", extra.id));
            }
            seen.push(&extra.id);
        }
        let place = crate::buying::Place {
            region: read.region,
            currency: read.currency,
        };
        if let Some(problem) = place.problems().first() {
            return Err(problem.clone());
        }
        Ok(Self {
            devices: read.devices,
            prices: read.prices,
            extras: read.extras,
            place,
        })
    }

    /// The file's text: the same things kept give the same bytes, and a
    /// device of which nothing is kept is not written.
    pub fn to_json(&self) -> String {
        let mut extras = self.extras.clone();
        extras.sort_by(|a, b| a.id.cmp(&b.id));
        let mut text = serde_json::to_string_pretty(&OnDisk {
            format: 1,
            devices: self
                .devices
                .iter()
                .filter(|(_, of)| **of != OfDevice::default())
                .map(|(device, of)| (device.clone(), of.clone()))
                .collect(),
            prices: self.prices.clone(),
            extras,
            region: self.place.region.clone(),
            currency: self.place.currency.clone(),
        })
        .expect("what is kept is JSON");
        text.push('\n');
        text
    }

    pub fn is_empty(&self) -> bool {
        self.devices.values().all(|of| *of == OfDevice::default())
            && self.prices.is_empty()
            && self.extras.is_empty()
            && self.place.is_empty()
    }
}

/// One change to what a project keeps for its bill of materials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum BomOp {
    /// A note on these components; an empty one takes it away.
    Note { refs: Vec<String>, note: String },
    /// Whether these components are to be fitted.
    Fit { refs: Vec<String>, fit: bool },
    /// The price of the line this component is in, or none any more.
    Price {
        #[serde(rename = "ref")]
        reference: String,
        #[serde(default)]
        price: Option<Price>,
    },
    /// An extra line, new or in place of the one of its name.
    Extra(Extra),
    /// An extra line taken out.
    RemoveExtra { id: String },
    /// Where this project's parts are bought for: a country, and a
    /// currency if it is not the country's. An empty region is the
    /// repository's again.
    Region {
        region: String,
        #[serde(default)]
        currency: String,
    },
}

/// The device of a reference that is in the circuit and is a part.
fn device_in<'a>(circuit: &'a Circuit, reference: &str) -> Result<&'a str, String> {
    let wanted = split_reference(reference).map(|(device, _)| device);
    circuit
        .components
        .iter()
        .filter(|component| !NOT_PARTS.contains(&component.kind.as_str()))
        .filter_map(|component| split_reference(&component.reference))
        .map(|(device, _)| device)
        .find(|device| Some(*device) == wanted)
        .ok_or_else(|| {
            format!(
                "there is no {} in the circuit's bill of materials",
                reference.replace(|c: char| c.is_control(), " ")
            )
        })
}

impl Kept {
    /// What is kept after a change, and what the change did, in words.
    /// The circuit and the catalogue say which line a component is in.
    pub fn changed_by(
        &self,
        circuit: &Circuit,
        catalogue: &[Part],
        op: &BomOp,
    ) -> Result<(Self, String), String> {
        let mut kept = self.clone();
        let said = match op {
            BomOp::Note { refs, note } => {
                let note = note.trim();
                if note.chars().any(char::is_control) || note.chars().count() > 400 {
                    return Err("a note is one line of text, of at most 400 characters".to_owned());
                }
                let devices = devices_of(circuit, refs)?;
                for device in &devices {
                    note.clone_into(&mut kept.devices.entry(device.clone()).or_default().note);
                }
                if note.is_empty() {
                    format!("took the note off {}", devices.join(", "))
                } else {
                    format!("noted on {}: {note}", devices.join(", "))
                }
            }
            BomOp::Fit { refs, fit } => {
                let devices = devices_of(circuit, refs)?;
                for device in &devices {
                    kept.devices.entry(device.clone()).or_default().fit = *fit;
                }
                format!(
                    "{} {} {}",
                    devices.join(", "),
                    if devices.len() == 1 { "is" } else { "are" },
                    if *fit { "fitted" } else { "not fitted" }
                )
            }
            BomOp::Price { reference, price } => {
                let device = device_in(circuit, reference)?;
                let component = circuit
                    .components
                    .iter()
                    .find(|component| {
                        split_reference(&component.reference).map(|(device, _)| device)
                            == Some(device)
                    })
                    .expect("the device was found among them");
                let line = line_key(component, catalogue);
                match price {
                    Some(price) => {
                        let problems = price.problems();
                        if !problems.is_empty() {
                            return Err(problems.join("; "));
                        }
                        let mut price = price.clone();
                        price.source = price.source.trim().to_owned();
                        let said = format!("the line of {device} costs {}", price.text());
                        kept.prices.insert(line, price);
                        said
                    }
                    None => {
                        if kept.prices.remove(&line).is_none() {
                            return Err(format!("the line of {device} has no price to take away"));
                        }
                        format!("the line of {device} has no price any more")
                    }
                }
            }
            BomOp::Extra(extra) => {
                let problems = extra.problems();
                if !problems.is_empty() {
                    return Err(problems.join("; "));
                }
                let mut extra = extra.clone();
                extra.description = extra.description.trim().to_owned();
                extra.note = extra.note.trim().to_owned();
                let had = kept.extras.iter().position(|old| old.id == extra.id);
                let said = format!(
                    "{} the extra line {}: {} x {}",
                    if had.is_some() { "changed" } else { "added" },
                    extra.id,
                    extra.quantity,
                    extra.description
                );
                match had {
                    Some(at) => kept.extras[at] = extra,
                    None => kept.extras.push(extra),
                }
                kept.extras.sort_by(|a, b| a.id.cmp(&b.id));
                said
            }
            BomOp::RemoveExtra { id } => {
                let Some(at) = kept.extras.iter().position(|old| &old.id == id) else {
                    return Err(format!(
                        "there is no extra line `{}`",
                        id.replace(|c: char| c.is_control(), " ")
                    ));
                };
                kept.extras.remove(at);
                format!("took out the extra line {id}")
            }
            BomOp::Region { region, currency } => {
                let place = crate::buying::Place {
                    region: region.clone(),
                    currency: currency.clone(),
                };
                if let Some(problem) = place.problems().first() {
                    return Err(problem.clone());
                }
                if region.is_empty() && !currency.is_empty() {
                    return Err("a currency goes with a region: DE, US".to_owned());
                }
                kept.place = place;
                match (region.is_empty(), kept.place.pays_in()) {
                    (true, _) => "this project is bought for where the repository says".to_owned(),
                    (false, Some(currency)) => {
                        format!("this project is bought for {region}, in {currency}")
                    }
                    (false, None) => format!(
                        "this project is bought for {region}; what it pays in is not in the \
                         short table, so say it with a currency"
                    ),
                }
            }
        };
        kept.devices.retain(|_, of| *of != OfDevice::default());
        Ok((kept, said))
    }
}

fn devices_of(circuit: &Circuit, refs: &[String]) -> Result<Vec<String>, String> {
    if refs.is_empty() {
        return Err("name the components: R1, C3".to_owned());
    }
    let mut devices = Vec::new();
    for reference in refs {
        let device = device_in(circuit, reference)?.to_owned();
        if !devices.contains(&device) {
            devices.push(device);
        }
    }
    Ok(devices)
}

/// A number to nine digits, so that 100n is the same however it was
/// worked out: `1e-7`, `2.2e6`.
fn rounded(number: f64) -> String {
    let text = format!("{number:.8e}");
    let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
    let digits = digits.trim_end_matches('0').trim_end_matches('.');
    format!("{digits}e{power}")
}

/// A value as it is compared: `4k7` and `4.7k` are the same resistor.
fn value_key(kind: &str, value: &str) -> String {
    let text = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(number) = value_unit(kind).and_then(|unit| parse_quantity(&text, unit)) {
        return rounded(number);
    }
    if matches!(kind, "potentiometer" | "trimmer")
        && let Some((ohms, taper)) = parse_pot(&text)
    {
        return format!("{} {taper:?}", rounded(ohms)).to_lowercase();
    }
    text.to_lowercase()
}

/// The part a component names, if it names one.
fn named_part(component: &Component) -> Option<&str> {
    component
        .part
        .as_deref()
        .map(str::trim)
        .filter(|part| !part.is_empty())
}

/// The key of the line a component is in: what its price is kept under.
/// A chosen part's is its id; an unchosen one's is what would be bought.
pub fn line_key(component: &Component, catalogue: &[Part]) -> String {
    if let Some(part) = named_part(component) {
        let id = catalogue
            .iter()
            .find(|have| key(&have.id) == key(part))
            .map_or(part, |have| have.id.as_str());
        return format!("part:{}", key(id));
    }
    let what = match (&component.value, &component.model) {
        (Some(value), _) => value_key(&component.kind, value),
        (None, Some(model)) => model.to_lowercase(),
        (None, None) => String::new(),
    };
    format!("any:{}:{what}", component.kind)
}

/// Something a part must withstand, as a run at rest found it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Need {
    /// `voltage`, `power` or `supply`.
    pub what: String,
    /// `V` or `W`.
    pub unit: String,
    /// The most any component of the line sees.
    pub seen: f64,
    /// That, with room: what the part should be rated for.
    pub wanted: f64,
    /// The component that sees it.
    pub at: String,
    /// What the chosen part is rated for, if its record says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    /// `seen`, `wanted` and `rating` as they are read out: `297 V`. A
    /// page shows these and formats no number of its own.
    pub seen_text: String,
    pub wanted_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating_text: Option<String>,
    /// How many times what is seen the rating is, read out: `2.5 times`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_text: Option<String>,
}

/// Something to look at in a line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// `not_chosen`, `unknown_part`, `wrong_kind`, `not_made`,
    /// `parts_differ`, `under_rated`, `little_margin`, `no_rating`,
    /// `reversed`, `other_model` or `no_price`.
    pub kind: String,
    /// A sentence.
    pub message: String,
}

fn mark(kind: &str, message: String) -> Mark {
    Mark {
        kind: kind.to_owned(),
        message,
    }
}

/// One line: the same thing to buy, for one or more components.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// What its price is kept under.
    pub key: String,
    /// The devices: `R1`, `R4`, `V1`.
    pub refs: Vec<String>,
    pub quantity: u32,
    pub kind: String,
    /// As the circuit writes it; empty for a kind that has none.
    pub value: String,
    /// The chosen part, as the catalogue has it if it does; empty if
    /// none is chosen.
    pub part: String,
    /// Whether the catalogue has the chosen part.
    pub known: bool,
    /// What to buy, in words: the part, or "any 4.7k resistor, 1%, 0.25
    /// W or more".
    pub description: String,
    /// The address of the chosen part's datasheet.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub datasheet: String,
    /// What it must withstand.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    /// Parts of the catalogue that would do, when none is chosen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    pub fit: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
    /// The price times the quantity, for a line that is fitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    /// What the live engine plays for the chosen part, and where that
    /// came from, as its record has it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub live: String,
}

/// An extra line, with what it costs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraLine {
    #[serde(flatten)]
    pub extra: Extra,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
}

/// What the priced lines come to, in one currency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Total {
    pub currency: String,
    pub amount: String,
    /// The day of the oldest price in it.
    pub since: String,
}

/// A bill of materials.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Bom {
    pub lines: Vec<Line>,
    pub extras: Vec<ExtraLine>,
    /// By currency. Lines that are not fitted are in none.
    pub totals: Vec<Total>,
    /// How many things to buy: fitted components and extras.
    pub count: u32,
    /// How many fitted lines have no price, so that the totals are short.
    pub unpriced: u32,
    /// How many fitted lines are still only needs: no part chosen, or
    /// one that is not a real, orderable part (a maker, the maker's
    /// number, a datasheet, and the page its number was confirmed on).
    #[serde(default)]
    pub needs: u32,
    /// Whether a run at rest said what the parts must withstand.
    pub measured: bool,
    pub notes: Vec<String>,
}

/// A device of the circuit, with what is known of it.
struct Device<'a> {
    reference: String,
    sections: Vec<&'a Component>,
    needs: Vec<Need>,
    marks: Vec<Mark>,
    of: OfDevice,
}

/// The voltage on a component's pin.
fn volts(
    component: &Component,
    pin: &str,
    point: &OperatingPoint,
    ground: Option<&str>,
) -> Option<f64> {
    let net = component.pins.get(pin)?.as_deref()?;
    point
        .nets
        .get(net)
        .copied()
        .or_else(|| (Some(net) == ground).then_some(0.0))
}

/// What a run at rest says a device must withstand.
fn needs_of(device: &mut Device<'_>, point: &OperatingPoint, ground: Option<&str>) {
    let mut worst: BTreeMap<&'static str, (f64, &'static str, f64, String)> = BTreeMap::new();
    let mut see = |what: &'static str, unit: &'static str, margin: f64, seen: f64, at: &str| {
        if !seen.is_finite() {
            return;
        }
        let entry = worst
            .entry(what)
            .or_insert((f64::NEG_INFINITY, unit, margin, String::new()));
        if seen > entry.0 {
            *entry = (seen, unit, margin, at.to_owned());
        }
    };
    for component in &device.sections {
        let at = component.reference.as_str();
        let between = |a: &str, b: &str| {
            Some(volts(component, a, point, ground)? - volts(component, b, point, ground)?)
        };
        let power = point
            .components
            .get(at)
            .and_then(|reading| reading.power)
            .map(f64::abs);
        match component.kind.as_str() {
            "capacitor" => {
                if let Some(across) = between("1", "2") {
                    see("voltage", "V", VOLTAGE_MARGIN, across.abs(), at);
                }
            }
            "capacitor_polarized" => {
                if let Some(across) = between("+", "-") {
                    see("voltage", "V", VOLTAGE_MARGIN, across.abs(), at);
                    if across < -0.05 {
                        device.marks.push(mark(
                            "reversed",
                            format!(
                                "{at} is the wrong way round at rest: its + is {} below its -",
                                eng(-across, "V")
                            ),
                        ));
                    }
                }
            }
            "resistor" | "potentiometer" | "trimmer" | "zener" => {
                if let Some(power) = power {
                    see("power", "W", POWER_MARGIN, power, at);
                }
            }
            "npn" | "pnp" => {
                if let Some(across) = between("c", "e") {
                    see("voltage", "V", VOLTAGE_MARGIN, across.abs(), at);
                }
                if let Some(power) = power {
                    see("power", "W", POWER_MARGIN, power, at);
                }
            }
            "jfet_n" | "jfet_p" | "mosfet_n" | "mosfet_p" => {
                if let Some(across) = between("d", "s") {
                    see("voltage", "V", VOLTAGE_MARGIN, across.abs(), at);
                }
                if let Some(power) = power {
                    see("power", "W", POWER_MARGIN, power, at);
                }
            }
            "diode" => {
                // Only what it blocks: forward it drops what it drops.
                if let Some(reverse) = between("k", "a").filter(|reverse| *reverse > 0.0) {
                    see("voltage", "V", VOLTAGE_MARGIN, reverse, at);
                }
            }
            // A tube's plate is run near what it is rated for, and an
            // op-amp's supply limit is a limit: neither is given room.
            "triode" | "pentode" => {
                if let Some(power) = power {
                    see("power", "W", 1.0, power, at);
                }
            }
            "opamp" => {
                if let Some(supply) = between("v+", "v-") {
                    see("supply", "V", 1.0, supply.abs(), at);
                }
            }
            _ => {}
        }
    }
    device.needs = worst
        .into_iter()
        .map(|(what, (seen, unit, margin, at))| Need {
            what: what.to_owned(),
            unit: unit.to_owned(),
            seen,
            wanted: seen * margin,
            at,
            rating: None,
            seen_text: eng(seen, unit),
            wanted_text: eng(seen * margin, unit),
            rating_text: None,
            margin_text: None,
        })
        .collect();
}

/// The parameter of a part's record that a need is held against.
fn rating_param(what: &str) -> &'static str {
    match what {
        "power" => "power",
        "supply" => "supply_max",
        _ => "voltage",
    }
}

/// The least of the ratings things are sold in that is at least this.
fn at_least(ratings: &[f64], wanted: f64) -> Option<f64> {
    ratings
        .iter()
        .copied()
        .find(|rating| *rating >= wanted * (1.0 - 1e-9))
}

/// A number without a tail of zeros: 0.25, 16, 2.
fn plain(number: f64) -> String {
    let text = format!("{number:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A kind in words, without its article: "polarized capacitor".
fn words(kind: &str) -> String {
    kind_named(kind).map_or_else(
        || kind.replace('_', " "),
        |kind| {
            kind.phrase
                .strip_prefix("an ")
                .or_else(|| kind.phrase.strip_prefix("a "))
                .unwrap_or(kind.phrase)
                .to_owned()
        },
    )
}

/// What to buy for an unchosen component, and what it asks of a part.
fn any(component: &Component, needs: &[Need]) -> (String, Vec<Condition>) {
    let kind = component.kind.as_str();
    let need = |what: &str| needs.iter().find(|need| need.what == what);
    let mut conditions = Vec::new();
    let mut said = match (&component.value, &component.model) {
        (Some(value), _) => format!("any {} {}", value.trim(), words(kind)),
        (None, Some(model)) => format!("any {} like {model}", words(kind)),
        (None, None) => format!("any {}", words(kind)),
    };
    match kind {
        "resistor" | "potentiometer" | "trimmer" => {
            if kind == "resistor" {
                said.push_str(", 1%");
            }
            if let Some(need) = need("power") {
                match at_least(&POWERS, need.wanted) {
                    Some(rating) => {
                        write!(said, ", {} W or more", plain(rating)).ok();
                        conditions.push(format!("power>={rating}"));
                    }
                    None => {
                        write!(said, ", {} or more", eng(need.wanted, "W")).ok();
                        conditions.push(format!("power>={}", need.wanted));
                    }
                }
            }
        }
        "capacitor" | "capacitor_polarized" => {
            if let Some(need) = need("voltage") {
                match at_least(&VOLTAGES, need.wanted) {
                    Some(rating) => {
                        write!(said, ", {} V or more", plain(rating)).ok();
                        conditions.push(format!("voltage>={rating}"));
                    }
                    None => {
                        write!(said, ", {} or more", eng(need.wanted, "V")).ok();
                        conditions.push(format!("voltage>={}", need.wanted));
                    }
                }
            }
        }
        _ => {
            // Nothing is asked where nothing is seen: a part that
            // carries no current at rest is not one that takes none.
            for need in needs.iter().filter(|need| need.wanted > 0.0) {
                write!(said, ", {} or more", eng(need.wanted, &need.unit)).ok();
                conditions.push(format!("{}>={}", rating_param(&need.what), need.wanted));
            }
        }
    }
    let conditions = conditions
        .iter()
        .filter_map(|text| Condition::parse(text).ok())
        .collect();
    (said, conditions)
}

/// Derives the bill of materials of a circuit: from its components, the
/// catalogue's records of the parts they name, what the project keeps,
/// and what a run at rest found, if there is one.
pub fn derive(
    circuit: &Circuit,
    catalogue: &[Part],
    kept: &Kept,
    point: Option<&OperatingPoint>,
) -> Bom {
    let ground = circuit
        .nets
        .iter()
        .find(|net| net.class == "ground")
        .map(|net| net.name.as_str());
    let mut notes = Vec::new();

    // The devices, each with its sections.
    let mut devices: Vec<Device<'_>> = Vec::new();
    for component in &circuit.components {
        if NOT_PARTS.contains(&component.kind.as_str()) {
            continue;
        }
        let reference = split_reference(&component.reference)
            .map_or(component.reference.as_str(), |(device, _)| device);
        match devices
            .iter_mut()
            .find(|device| device.reference == reference)
        {
            Some(device) => device.sections.push(component),
            None => devices.push(Device {
                reference: reference.to_owned(),
                sections: vec![component],
                needs: Vec::new(),
                marks: Vec::new(),
                of: kept.devices.get(reference).cloned().unwrap_or_default(),
            }),
        }
    }
    for device in &mut devices {
        if let Some(point) = point {
            needs_of(device, point, ground);
        }
        let named: Vec<&str> = device
            .sections
            .iter()
            .filter_map(|c| named_part(c))
            .collect();
        if named.iter().any(|part| key(part) != key(named[0])) {
            device.marks.push(mark(
                "parts_differ",
                format!(
                    "the sections of {} name different parts: {}",
                    device.reference,
                    named.join(", ")
                ),
            ));
        }
    }
    for device in kept.devices.keys() {
        if !devices.iter().any(|have| &have.reference == device) {
            notes.push(format!(
                "{FILE} keeps something for {device}, which the circuit does not have"
            ));
        }
    }

    // The lines: devices that are the same thing to buy, kept alike.
    let order = |kind: &str| {
        kinds()
            .position(|known| known.name == kind)
            .unwrap_or(usize::MAX)
    };
    let mut groups: BTreeMap<(usize, String, String, bool, String), Vec<Device<'_>>> =
        BTreeMap::new();
    for device in devices {
        // The section that names a part speaks for the device.
        let first = device
            .sections
            .iter()
            .find(|component| named_part(component).is_some())
            .unwrap_or(&device.sections[0]);
        // Unchosen, two of one value are one line only if the same is
        // asked of them: a 10k that must take 2 W is another thing to buy.
        let asked = match named_part(first) {
            Some(_) => String::new(),
            None => any(first, &device.needs).0,
        };
        let group = (
            order(&first.kind),
            line_key(first, catalogue),
            asked,
            device.of.fit,
            device.of.note.clone(),
        );
        groups.entry(group).or_default().push(device);
    }

    let mut lines = Vec::new();
    for ((_, line, _, fit, note), mut group) in groups {
        group.sort_by(|a, b| natural_order(&a.reference, &b.reference));
        let first: &Component = group[0]
            .sections
            .iter()
            .find(|component| named_part(component).is_some())
            .copied()
            .unwrap_or(group[0].sections[0]);
        let kind = first.kind.clone();
        let value = first.value.clone().unwrap_or_default();
        let chosen = named_part(first);
        let part = chosen.and_then(|id| catalogue.iter().find(|have| key(&have.id) == key(id)));

        // The most any device of the line sees, of each thing.
        let mut needs: Vec<Need> = Vec::new();
        for need in group.iter().flat_map(|device| &device.needs) {
            match needs.iter_mut().find(|have| have.what == need.what) {
                Some(have) if need.seen > have.seen => *have = need.clone(),
                Some(_) => {}
                None => needs.push(need.clone()),
            }
        }
        let mut marks: Vec<Mark> = group
            .iter_mut()
            .flat_map(|device| std::mem::take(&mut device.marks))
            .collect();

        let mut candidates = Vec::new();
        let (description, datasheet) = match (chosen, part) {
            (Some(_), Some(part)) => {
                let made = match (part.manufacturer.as_str(), part.number.as_str()) {
                    ("" | "any", "") => String::new(),
                    ("" | "any", number) => number.to_owned(),
                    (maker, number) if number.is_empty() || key(number) == key(&part.id) => {
                        maker.to_owned()
                    }
                    (maker, number) => format!("{maker} {number}"),
                };
                let said = if made.is_empty() {
                    part.id.clone()
                } else {
                    format!("{} ({made})", part.id)
                };
                (said, part.datasheet.clone())
            }
            (Some(id), None) => (id.to_owned(), String::new()),
            (None, _) => {
                let (said, conditions) = any(first, &needs);
                let query = Query {
                    kind: Some(kind.clone()),
                    // A potentiometer's without its taper.
                    value: match parse_pot(&value) {
                        Some((ohms, _)) if matches!(kind.as_str(), "potentiometer" | "trimmer") => {
                            Some(format!("{ohms}"))
                        }
                        _ => value_unit(&kind)
                            .is_some()
                            .then(|| value.clone())
                            .filter(|value| !value.is_empty()),
                    },
                    conditions,
                    model: first.value.is_none().then(|| first.model.clone()).flatten(),
                    ..Query::default()
                };
                // Only when something is asked: every part of a kind is
                // no help.
                if query.value.is_some() || query.model.is_some() {
                    candidates = catalogue
                        .iter()
                        .filter(|part| query.finds(part))
                        .map(|part| part.id.clone())
                        .take(4)
                        .collect();
                }
                (said, String::new())
            }
        };

        match (chosen, part) {
            (None, _) => marks.push(mark(
                "not_chosen",
                "no part is chosen: choose one with `daudio circuit set REF part ID`".to_owned(),
            )),
            (Some(id), None) => marks.push(mark(
                "unknown_part",
                format!(
                    "{id} is not in the parts catalogue, so nothing is known of what it \
                     withstands: add it with `daudio parts add`"
                ),
            )),
            (Some(_), Some(part)) => {
                if part.kind != kind {
                    marks.push(mark(
                        "wrong_kind",
                        format!(
                            "{} is {}, and {} {} {}",
                            part.id,
                            kind_named(&part.kind).map_or(part.kind.as_str(), |kind| kind.phrase),
                            group[0].reference,
                            if group.len() == 1 {
                                "is"
                            } else {
                                "and the others are"
                            },
                            kind_named(&kind).map_or(kind.as_str(), |kind| kind.phrase)
                        ),
                    ));
                }
                let asked = value_unit(&kind)
                    .and_then(|unit| parse_quantity(&value, unit))
                    .or_else(|| parse_pot(&value).map(|(ohms, _)| ohms));
                if let (Some(asked), Some(least), Some(most)) =
                    (asked, part.number("value_min"), part.number("value_max"))
                    && part.kind == kind
                    && (asked < least * (1.0 - 1e-9) || asked > most * (1.0 + 1e-9))
                {
                    marks.push(mark(
                        "not_made",
                        format!(
                            "{} is made from {} to {}, and not in {}",
                            part.id,
                            part.params["value_min"],
                            part.params["value_max"],
                            value.trim()
                        ),
                    ));
                }
                if let Some(model) = &first.model
                    && !part.model.is_empty()
                    && !part.model.eq_ignore_ascii_case(model)
                {
                    marks.push(mark(
                        "other_model",
                        format!(
                            "it is simulated as {model}, and {}'s model is {}",
                            part.id, part.model
                        ),
                    ));
                }
                for need in &mut needs {
                    let param = rating_param(&need.what);
                    need.rating = part.number(param);
                    let Some(rating) = need.rating else {
                        // What a part dissipates is said to be unchecked
                        // where its record gives nothing to check it by.
                        if need.what == "power" && need.seen >= UNRATED {
                            marks.push(mark(
                                "no_rating",
                                format!(
                                    "{}'s record states no `power` it may dissipate: {} \
                                     dissipates {} at rest, and that could not be checked",
                                    part.id,
                                    need.at,
                                    eng(need.seen, &need.unit)
                                ),
                            ));
                        }
                        continue;
                    };
                    need.rating_text = Some(eng(rating, &need.unit));
                    if need.seen > 0.0 {
                        let times = rating / need.seen;
                        need.margin_text = Some(if times >= 100.0 {
                            "over 100 times".to_owned()
                        } else {
                            format!("{} times", plain((times * 10.0).floor() / 10.0))
                        });
                    }
                    let written = &part.params[param];
                    let unit = need.unit.as_str();
                    if rating < need.seen * (1.0 - 1e-9) {
                        marks.push(mark(
                            "under_rated",
                            format!(
                                "{} is rated {written} {unit}, and {} sees {} at rest",
                                part.id,
                                need.at,
                                eng(need.seen, unit)
                            ),
                        ));
                    } else if rating < need.wanted * (1.0 - 1e-9) {
                        marks.push(mark(
                            "little_margin",
                            format!(
                                "{} is rated {written} {unit}; {} sees {} at rest, and {} would \
                                 leave room",
                                part.id,
                                need.at,
                                eng(need.seen, unit),
                                eng(need.wanted, unit)
                            ),
                        ));
                    }
                }
            }
        }

        let quantity = u32::try_from(group.len()).unwrap_or(u32::MAX);
        let price = kept.prices.get(&line).cloned();
        let cost = price
            .as_ref()
            .filter(|_| fit)
            .and_then(|price| money(&price.each))
            .map(|each| money_text(each * i64::from(quantity)));
        if fit && price.is_none() {
            marks.push(mark("no_price", "it has no price".to_owned()));
        }
        lines.push(Line {
            key: line,
            refs: group.into_iter().map(|device| device.reference).collect(),
            quantity,
            kind,
            value,
            part: part.map_or_else(
                || chosen.unwrap_or_default().to_owned(),
                |part| part.id.clone(),
            ),
            known: part.is_some(),
            description,
            datasheet,
            needs,
            candidates,
            fit,
            note,
            price,
            cost,
            marks,
            live: part
                .and_then(|part| part.live.as_ref())
                .map(|live| format!("{}; {}", live.figures(), live.from()))
                .unwrap_or_default(),
        });
    }
    // Within a kind, by value and then by the first reference.
    lines.sort_by(|a, b| {
        let value = |line: &Line| {
            value_unit(&line.kind)
                .and_then(|unit| parse_quantity(&line.value, unit))
                .or_else(|| parse_pot(&line.value).map(|(ohms, _)| ohms))
        };
        order(&a.kind)
            .cmp(&order(&b.kind))
            .then_with(|| match (value(a), value(b)) {
                (Some(a), Some(b)) => a.total_cmp(&b),
                _ => std::cmp::Ordering::Equal,
            })
            .then_with(|| natural_order(&a.refs[0], &b.refs[0]))
    });

    let extras: Vec<ExtraLine> = kept
        .extras
        .iter()
        .map(|extra| ExtraLine {
            cost: extra
                .price
                .as_ref()
                .and_then(|price| money(&price.each))
                .map(|each| money_text(each * i64::from(extra.quantity))),
            marks: if extra.price.is_none() {
                vec![mark("no_price", "it has no price".to_owned())]
            } else {
                Vec::new()
            },
            extra: extra.clone(),
        })
        .collect();

    // What it comes to, a currency at a time.
    let mut sums: BTreeMap<String, (i64, String)> = BTreeMap::new();
    let priced = lines
        .iter()
        .filter(|line| line.fit)
        .filter_map(|line| Some((line.price.as_ref()?, line.quantity)))
        .chain(
            extras
                .iter()
                .filter_map(|line| Some((line.extra.price.as_ref()?, line.extra.quantity))),
        );
    for (price, quantity) in priced {
        let Some(each) = money(&price.each) else {
            continue;
        };
        let sum = sums
            .entry(price.currency.clone())
            .or_insert((0, price.date.clone()));
        sum.0 += each * i64::from(quantity);
        if price.date < sum.1 {
            sum.1.clone_from(&price.date);
        }
    }
    let unpriced = lines
        .iter()
        .filter(|line| line.fit && line.price.is_none())
        .count()
        + extras
            .iter()
            .filter(|line| line.extra.price.is_none())
            .count();
    if point.is_none() {
        notes.push(
            "no run at rest says what the parts must withstand: ratings are not checked".to_owned(),
        );
    }
    let needs = lines
        .iter()
        .filter(|line| line.fit)
        .filter(|line| {
            catalogue
                .iter()
                .find(|part| !line.part.is_empty() && part.id.eq_ignore_ascii_case(&line.part))
                .is_none_or(|part| !crate::buying::unresolved(part).is_empty())
        })
        .count();
    Bom {
        needs: u32::try_from(needs).unwrap_or(u32::MAX),
        count: lines
            .iter()
            .filter(|line| line.fit)
            .map(|line| line.quantity)
            .sum::<u32>()
            + extras.iter().map(|line| line.extra.quantity).sum::<u32>(),
        unpriced: u32::try_from(unpriced).unwrap_or(u32::MAX),
        totals: sums
            .into_iter()
            .map(|(currency, (amount, since))| Total {
                currency,
                amount: money_text(amount),
                since,
            })
            .collect(),
        lines,
        extras,
        measured: point.is_some(),
        notes,
    }
}

impl Line {
    /// What the line needs and is rated for, in a phrase; empty if a run
    /// found nothing to say.
    pub fn need_text(&self) -> String {
        let said: Vec<String> = self
            .needs
            .iter()
            .map(|need| {
                let seen = format!("{} at {}", eng(need.seen, &need.unit), need.at);
                match need.rating {
                    Some(rating) => format!(
                        "{seen}, rated {}{}",
                        eng(rating, &need.unit),
                        need.margin_text
                            .as_ref()
                            .map_or_else(String::new, |times| format!(" ({times})"))
                    ),
                    None => seen,
                }
            })
            .collect();
        said.join("; ")
    }
}

impl Bom {
    /// The list as text, a line for each thing to buy and under it what
    /// there is to look at.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for line in &self.lines {
            write!(
                text,
                "{} x {}: {}",
                line.quantity,
                line.refs.join(", "),
                line.description
            )
            .ok();
            if !line.fit {
                text.push_str(" [not fitted]");
            }
            if let Some(price) = &line.price {
                write!(text, "; {} {} each", price.each, price.currency).ok();
            }
            text.push('\n');
            let need = line.need_text();
            if !need.is_empty() {
                writeln!(text, "    at rest: {need}").ok();
            }
            if !line.candidates.is_empty() {
                writeln!(text, "    in the catalogue: {}", line.candidates.join(", ")).ok();
            }
            if !line.live.is_empty() {
                writeln!(text, "    live: {}", line.live).ok();
            }
            if !line.note.is_empty() {
                writeln!(text, "    note: {}", line.note).ok();
            }
            for mark in &line.marks {
                if !matches!(mark.kind.as_str(), "not_chosen" | "no_price") {
                    writeln!(text, "    ! {}", mark.message).ok();
                }
            }
        }
        for line in &self.extras {
            let extra = &line.extra;
            write!(
                text,
                "{} x {}: {}",
                extra.quantity, extra.id, extra.description
            )
            .ok();
            if let Some(price) = &extra.price {
                write!(text, "; {} {} each", price.each, price.currency).ok();
            }
            text.push('\n');
            if !extra.note.is_empty() {
                writeln!(text, "    note: {}", extra.note).ok();
            }
        }
        let lines = self.lines.len() + self.extras.len();
        let unchosen = self
            .lines
            .iter()
            .filter(|line| line.marks.iter().any(|mark| mark.kind == "not_chosen"))
            .count();
        write!(
            text,
            "{lines} line{}, {} to buy",
            if lines == 1 { "" } else { "s" },
            self.count
        )
        .ok();
        if unchosen > 0 {
            write!(text, "; {unchosen} with no part chosen").ok();
        }
        text.push('\n');
        if self.needs > 0 {
            writeln!(
                text,
                "{} still only {}: no real part with a maker's number confirmed on a page",
                if self.needs == 1 {
                    "1 line is".to_owned()
                } else {
                    format!("{} lines are", self.needs)
                },
                if self.needs == 1 { "a need" } else { "needs" }
            )
            .ok();
        }
        for total in &self.totals {
            writeln!(
                text,
                "total: {} {}, at prices since {}",
                total.amount, total.currency, total.since
            )
            .ok();
        }
        if self.unpriced > 0 && (lines > 0) {
            writeln!(
                text,
                "{} line{} no price{}",
                self.unpriced,
                if self.unpriced == 1 { " has" } else { "s have" },
                if self.totals.is_empty() {
                    ""
                } else {
                    ": the total is short of them"
                }
            )
            .ok();
        }
        for note in &self.notes {
            writeln!(text, "note: {note}").ok();
        }
        text
    }
}

/// A field of a CSV file. One that a spreadsheet would take for a
/// formula is written as text: the list holds what was read from the
/// web, and opening it must run nothing.
pub(crate) fn csv_field(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text = if text.starts_with(['=', '+', '-', '@']) {
        format!("'{text}")
    } else {
        text
    };
    if text.contains([',', '"']) || text.starts_with(' ') || text.ends_with(' ') {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

/// A cell of a text table: one line, and no bar that would end it.
fn cell(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .replace('|', "\\|")
}

impl Line {
    /// The marks, in words a table has room for.
    pub fn mark_text(&self) -> String {
        let said: Vec<String> = self
            .marks
            .iter()
            .map(|mark| mark.kind.replace('_', " "))
            .collect();
        said.join(", ")
    }
}

impl Bom {
    /// The list as a CSV file: a header, a row for each line and each
    /// extra, CRLF between them as such files have.
    pub fn csv(&self) -> String {
        let mut rows = vec![
            [
                "Quantity",
                "References",
                "Kind",
                "Value",
                "Part",
                "Description",
                "Fitted",
                "At rest",
                "Marks",
                "Note",
                "Each",
                "Currency",
                "Cost",
                "Price source",
                "Price date",
                "Datasheet",
            ]
            .map(str::to_owned)
            .to_vec(),
        ];
        let price = |price: Option<&Price>, cost: Option<&String>| {
            [
                price.map_or_else(String::new, |price| price.each.clone()),
                price.map_or_else(String::new, |price| price.currency.clone()),
                cost.cloned().unwrap_or_default(),
                price.map_or_else(String::new, |price| price.source.clone()),
                price.map_or_else(String::new, |price| price.date.clone()),
            ]
        };
        for line in &self.lines {
            let mut row = vec![
                line.quantity.to_string(),
                line.refs.join(" "),
                line.kind.clone(),
                line.value.clone(),
                line.part.clone(),
                line.description.clone(),
                if line.fit { "yes" } else { "no" }.to_owned(),
                line.need_text(),
                line.mark_text(),
                line.note.clone(),
            ];
            row.extend(price(line.price.as_ref(), line.cost.as_ref()));
            row.push(line.datasheet.clone());
            rows.push(row);
        }
        for line in &self.extras {
            let extra = &line.extra;
            let mut row = vec![
                extra.quantity.to_string(),
                extra.id.clone(),
                "extra".to_owned(),
                String::new(),
                String::new(),
                extra.description.clone(),
                "yes".to_owned(),
                String::new(),
                if extra.price.is_none() {
                    "no price"
                } else {
                    ""
                }
                .to_owned(),
                extra.note.clone(),
            ];
            row.extend(price(extra.price.as_ref(), line.cost.as_ref()));
            row.push(String::new());
            rows.push(row);
        }
        let mut text = String::new();
        for row in rows {
            let fields: Vec<String> = row.iter().map(|field| csv_field(field)).collect();
            text.push_str(&fields.join(","));
            text.push_str("\r\n");
        }
        text
    }

    /// The list for whoever puts the board together: what to buy and
    /// the footprint each thing has on the board. A line whose devices
    /// have different footprints is a row for each.
    pub fn csv_with_footprints(
        &self,
        footprints: &std::collections::BTreeMap<String, String>,
    ) -> String {
        let mut text =
            String::from("Quantity,References,Kind,Value,Part,Description,Footprint,Fitted\r\n");
        for line in &self.lines {
            let mut by_footprint: Vec<(String, Vec<&str>)> = Vec::new();
            for reference in &line.refs {
                let footprint = footprints.get(reference).cloned().unwrap_or_default();
                match by_footprint
                    .iter_mut()
                    .find(|(known, _)| *known == footprint)
                {
                    Some((_, refs)) => refs.push(reference),
                    None => by_footprint.push((footprint, vec![reference])),
                }
            }
            for (footprint, refs) in by_footprint {
                let row = [
                    refs.len().to_string(),
                    refs.join(" "),
                    line.kind.clone(),
                    line.value.clone(),
                    line.part.clone(),
                    line.description.clone(),
                    footprint,
                    if line.fit { "yes" } else { "no" }.to_owned(),
                ];
                let fields: Vec<String> = row.iter().map(|field| csv_field(field)).collect();
                text.push_str(&fields.join(","));
                text.push_str("\r\n");
            }
        }
        text
    }

    /// The list as a table of text, for a project's notes: the marks
    /// that say something is wrong, and under it what it comes to.
    pub fn table(&self) -> String {
        let mut text = String::from(
            "| Qty | References | What | At rest | Note | Each |\n| ---: | --- | --- | --- | --- | \
             ---: |\n",
        );
        let each = |price: Option<&Price>| {
            price.map_or_else(String::new, |price| {
                format!("{} {}", price.each, price.currency)
            })
        };
        for line in &self.lines {
            let mut note = Vec::new();
            if !line.fit {
                note.push("not fitted".to_owned());
            }
            if !line.note.is_empty() {
                note.push(line.note.clone());
            }
            note.extend(
                line.marks
                    .iter()
                    .filter(|mark| !matches!(mark.kind.as_str(), "not_chosen" | "no_price"))
                    .map(|mark| mark.message.clone()),
            );
            writeln!(
                text,
                "| {} | {} | {} | {} | {} | {} |",
                line.quantity,
                cell(&line.refs.join(", ")),
                cell(&line.description),
                cell(&line.need_text()),
                cell(&note.join("; ")),
                cell(&each(line.price.as_ref())),
            )
            .ok();
        }
        for line in &self.extras {
            let extra = &line.extra;
            writeln!(
                text,
                "| {} | {} | {} |  | {} | {} |",
                extra.quantity,
                cell(&extra.id),
                cell(&extra.description),
                cell(&extra.note),
                cell(&each(extra.price.as_ref())),
            )
            .ok();
        }
        text.push('\n');
        write!(text, "{} to buy.", self.count).ok();
        for total in &self.totals {
            write!(
                text,
                " Total {} {}, at prices since {}.",
                total.amount, total.currency, total.since
            )
            .ok();
        }
        if self.unpriced > 0 {
            write!(
                text,
                " {} line{} no price.",
                self.unpriced,
                if self.unpriced == 1 { " has" } else { "s have" }
            )
            .ok();
        }
        if !self.measured {
            text.push_str(" Ratings were not checked against a run.");
        }
        text.push('\n');
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::seed;

    fn fixture(name: &str) -> Circuit {
        let text = match name {
            "booster" => include_str!("../../../fixtures/circuits/booster.json"),
            "overdrive" => include_str!("../../../fixtures/circuits/overdrive.json"),
            _ => include_str!("../../../fixtures/circuits/tube-amp.json"),
        };
        Circuit::from_json(text).unwrap()
    }

    /// The booster at rest, as a run would find it: 9 V of supply, the
    /// collector at 5 V.
    fn booster_at_rest() -> OperatingPoint {
        let nets = [
            ("vcc", 9.0),
            ("c", 5.0),
            ("b", 0.62),
            ("in", 0.0),
            ("o", 0.0),
            ("out", 0.0),
            ("sw", 0.0),
        ];
        let parts = [
            ("R1", 3.8e-6, 31.9e-6),
            ("R2", 0.4e-3, 1.6e-3),
            ("Q1", 0.4e-3, 2.0e-3),
        ];
        OperatingPoint {
            nets: nets
                .iter()
                .map(|(net, volts)| ((*net).to_owned(), *volts))
                .collect(),
            components: parts
                .iter()
                .map(|(reference, current, power)| {
                    (
                        (*reference).to_owned(),
                        crate::results::Reading {
                            current: Some(*current),
                            power: Some(*power),
                        },
                    )
                })
                .collect(),
            ..OperatingPoint::default()
        }
    }

    fn with_part(mut circuit: Circuit, reference: &str, part: &str) -> Circuit {
        let component = circuit
            .components
            .iter_mut()
            .find(|component| component.reference == reference)
            .unwrap();
        component.part = Some(part.to_owned());
        circuit
    }

    fn line<'a>(bom: &'a Bom, reference: &str) -> &'a Line {
        bom.lines
            .iter()
            .find(|line| line.refs.iter().any(|have| have == reference))
            .unwrap_or_else(|| panic!("no line of {reference}"))
    }

    fn kinds_of(line: &Line) -> Vec<&str> {
        line.marks.iter().map(|mark| mark.kind.as_str()).collect()
    }

    fn price(each: &str) -> Price {
        Price {
            each: each.to_owned(),
            currency: "EUR".to_owned(),
            date: "2027-01-02".to_owned(),
            source: "a shop's page".to_owned(),
        }
    }

    fn capacitor(id: &str, volts: &str) -> Part {
        Part {
            id: id.to_owned(),
            kind: "capacitor".to_owned(),
            params: [("voltage", volts), ("value_min", "1n"), ("value_max", "1u")]
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .into(),
            ..Part::default()
        }
    }

    #[test]
    fn the_list_is_derived_from_the_circuit_the_catalogue_and_a_run() {
        let circuit = fixture("booster");
        let bom = derive(
            &circuit,
            &seed(),
            &Kept::default(),
            Some(&booster_at_rest()),
        );
        assert_eq!(
            bom.text(),
            "1 x R2: any 10k resistor, 1%, 0.25 W or more\n    \
             at rest: 1.60 mW at R2\n    \
             in the catalogue: R-CF-0.25W-5, R-MF-0.25W-1, R-MF-0.6W-1, R-MOX-1W-5\n\
             1 x R1: any 2.2M resistor, 1%, 0.25 W or more\n    \
             at rest: 31.9 µW at R1\n    \
             in the catalogue: R-CF-0.25W-5, R-MF-0.25W-1, R-MF-0.6W-1\n\
             1 x RV1: any 100k log potentiometer\n    \
             in the catalogue: POT-16MM-A, POT-16MM-B, POT-16MM-C\n\
             1 x C3: any 1n capacitor, 16 V or more\n    \
             at rest: 0 V at C3\n    \
             in the catalogue: C-C0G-50V, C-FILM-100V, C-FILM-400V, C-FILM-63V\n\
             2 x C1, C2: any 100n capacitor, 16 V or more\n    \
             at rest: 5.00 V at C2\n    \
             in the catalogue: C-FILM-100V, C-FILM-400V, C-FILM-63V, C-PP-630V\n\
             1 x Q1: 2N5088 (onsemi)\n    \
             at rest: 2.00 mW at Q1, rated 625 mW (over 100 times); 5.00 V at Q1, rated 30.0 V \
             (6 times)\n\
             1 x SW1: any SPST switch\n\
             7 lines, 8 to buy; 6 with no part chosen\n\
             7 lines are still only needs: no real part with a maker's number confirmed on a page\n\
             7 lines have no price\n"
        );
        assert!(bom.measured && bom.totals.is_empty() && bom.unpriced == 7);
        let q1 = line(&bom, "Q1");
        assert_eq!(
            (q1.part.as_str(), q1.known, q1.key.as_str()),
            ("2N5088", true, "part:2n5088")
        );
        assert_eq!(kinds_of(q1), ["no_price"]);
        assert_eq!(kinds_of(line(&bom, "C1")), ["not_chosen", "no_price"]);
        assert_eq!(line(&bom, "C1").key, "any:capacitor:1e-7");

        // Without a run nothing is said of what the parts must take.
        let unmeasured = derive(&circuit, &seed(), &Kept::default(), None);
        assert!(!unmeasured.measured);
        assert_eq!(line(&unmeasured, "R2").description, "any 10k resistor, 1%");
        assert!(line(&unmeasured, "Q1").needs.is_empty());
        assert_eq!(
            unmeasured.notes,
            ["no run at rest says what the parts must withstand: ratings are not checked"]
        );
        // The same every time, and as JSON and back.
        assert_eq!(
            derive(
                &circuit,
                &seed(),
                &Kept::default(),
                Some(&booster_at_rest())
            ),
            bom
        );
        let json = serde_json::to_string(&bom).unwrap();
        assert_eq!(serde_json::from_str::<Bom>(&json).unwrap(), bom);
    }

    #[test]
    fn a_part_chosen_below_what_the_run_shows_is_marked() {
        let mut catalogue = seed();
        catalogue.push(capacitor("C-TEST-4V", "4"));
        catalogue.push(capacitor("C-TEST-6V", "6"));
        let point = booster_at_rest();

        // C2 sees the collector's 5 V. Rated 4 V, it is under-rated.
        let circuit = with_part(fixture("booster"), "C2", "c-test-4v");
        let bom = derive(&circuit, &catalogue, &Kept::default(), Some(&point));
        let c2 = line(&bom, "C2");
        assert_eq!(c2.refs, ["C2"]);
        assert_eq!(c2.part, "C-TEST-4V");
        assert_eq!(c2.needs[0].rating, Some(4.0));
        assert!(
            (c2.needs[0].seen - 5.0).abs() < 1e-12 && (c2.needs[0].wanted - 6.25).abs() < 1e-12
        );
        assert_eq!(kinds_of(c2), ["under_rated", "no_price"]);
        assert_eq!(
            c2.marks[0].message,
            "C-TEST-4V is rated 4 V, and C2 sees 5.00 V at rest"
        );
        // C1 is another line now: nothing is chosen for it.
        assert_eq!(line(&bom, "C1").refs, ["C1"]);

        // Rated 6 V it holds, with less room than there should be.
        let circuit = with_part(fixture("booster"), "C2", "C-TEST-6V");
        let bom = derive(&circuit, &catalogue, &Kept::default(), Some(&point));
        assert_eq!(kinds_of(line(&bom, "C2")), ["little_margin", "no_price"]);
        assert_eq!(
            line(&bom, "C2").marks[0].message,
            "C-TEST-6V is rated 6 V; C2 sees 5.00 V at rest, and 6.25 V would leave room"
        );
        // Rated 63 V there is nothing to say, and without a run nothing is.
        let circuit = with_part(fixture("booster"), "C2", "C-FILM-63V");
        let bom = derive(&circuit, &catalogue, &Kept::default(), Some(&point));
        assert_eq!(kinds_of(line(&bom, "C2")), ["no_price"]);
        let circuit = with_part(fixture("booster"), "C2", "C-TEST-4V");
        let bom = derive(&circuit, &catalogue, &Kept::default(), None);
        assert_eq!(kinds_of(line(&bom, "C2")), ["no_price"]);

        // A resistor that dissipates more than a quarter watt is asked
        // for by what it must take, apart from others of its value.
        let mut hot = point.clone();
        hot.components.get_mut("R2").unwrap().power = Some(0.8);
        let mut circuit = fixture("booster");
        let mut twin = circuit
            .components
            .iter()
            .find(|component| component.reference == "R2")
            .unwrap()
            .clone();
        "R3".clone_into(&mut twin.reference);
        circuit.components.push(twin);
        let bom = derive(&circuit, &catalogue, &Kept::default(), Some(&hot));
        assert_eq!(
            line(&bom, "R2").description,
            "any 10k resistor, 1%, 2 W or more"
        );
        assert_eq!(line(&bom, "R2").candidates, ["R-MOX-2W-5", "R-WW-5W-5"]);
        assert_eq!(line(&bom, "R3").description, "any 10k resistor, 1%");
        let circuit = with_part(circuit, "R2", "R-MF-0.25W-1");
        let bom = derive(&circuit, &catalogue, &Kept::default(), Some(&hot));
        assert_eq!(
            line(&bom, "R2").marks[0].message,
            "R-MF-0.25W-1 is rated 0.25 W, and R2 sees 800 mW at rest"
        );
        // With the rating comes how many times over it is: 0.25 W for
        // the 1.6 mW the run at rest shows is 156 times, said as far as
        // a hundred.
        let bom = derive(&circuit, &catalogue, &Kept::default(), Some(&point));
        assert_eq!(
            line(&bom, "R2").needs[0].margin_text.as_deref(),
            Some("over 100 times")
        );
        let mut warm = point.clone();
        warm.components.get_mut("R2").unwrap().power = Some(0.1);
        let bom = derive(&circuit, &catalogue, &Kept::default(), Some(&warm));
        assert_eq!(
            line(&bom, "R2").needs[0].margin_text.as_deref(),
            Some("2.5 times")
        );

        // A part whose record states no power is not held to one, and
        // that is said of what it dissipates, not passed over.
        let mut bare = catalogue.clone();
        bare.push(Part {
            id: "R-BARE".to_owned(),
            kind: "resistor".to_owned(),
            ..Part::default()
        });
        let circuit = with_part(circuit, "R2", "R-BARE");
        let bom = derive(&circuit, &bare, &Kept::default(), Some(&hot));
        assert_eq!(kinds_of(line(&bom, "R2")), ["no_rating", "no_price"]);
        assert_eq!(
            line(&bom, "R2").marks[0].message,
            "R-BARE's record states no `power` it may dissipate: R2 dissipates 800 mW at rest, \
             and that could not be checked"
        );
        assert_eq!(line(&bom, "R2").needs[0].margin_text, None);
    }

    #[test]
    fn sections_are_one_device_and_what_is_wrong_with_a_choice_is_said() {
        // The overdrive's two op-amps are one JRC4558, which the
        // catalogue does not have.
        let bom = derive(&fixture("overdrive"), &seed(), &Kept::default(), None);
        let u1 = line(&bom, "U1");
        assert_eq!(
            (u1.refs.as_slice(), u1.quantity),
            (["U1".to_owned()].as_slice(), 1)
        );
        assert_eq!((u1.part.as_str(), u1.known), ("JRC4558", false));
        assert_eq!(kinds_of(u1), ["unknown_part", "no_price"]);
        let diodes = line(&bom, "D1");
        assert_eq!(
            (diodes.refs.as_slice(), diodes.quantity),
            (["D1".to_owned(), "D2".to_owned()].as_slice(), 2)
        );
        assert_eq!(diodes.description, "1N914 (onsemi)");
        let tens = line(&bom, "R1");
        assert_eq!(tens.refs, ["R1", "R2", "R5", "R6", "R14", "R16"]);
        assert_eq!(bom.count, 35);

        // The tube amplifier's six triodes are three 12AX7, and a plate
        // that dissipates more than the tube is rated for is marked.
        let amp = fixture("tube-amp");
        let mut point = OperatingPoint::default();
        for (reference, power) in [("V4", 31.0), ("V5", 24.0), ("V1a", 0.4)] {
            point.components.insert(
                reference.to_owned(),
                crate::results::Reading {
                    current: None,
                    power: Some(power),
                },
            );
        }
        let bom = derive(&amp, &seed(), &Kept::default(), Some(&point));
        let triodes = line(&bom, "V1");
        assert_eq!(triodes.quantity, 3);
        assert_eq!(triodes.description, "12AX7 (JJ Electronic ECC83S)");
        assert_eq!(kinds_of(triodes), ["no_price"]);
        let power = line(&bom, "V4");
        assert_eq!(power.refs, ["V4", "V5"]);
        assert_eq!(
            power.marks[0].message,
            "EL34 is rated 25 W, and V4 sees 31.0 W at rest"
        );

        // A choice that cannot be right.
        let catalogue = seed();
        let circuit = with_part(fixture("booster"), "C1", "R-MF-0.25W-1");
        let bom = derive(&circuit, &catalogue, &Kept::default(), None);
        assert_eq!(
            line(&bom, "C1").marks[0].message,
            "R-MF-0.25W-1 is a resistor, and C1 is a capacitor"
        );
        let circuit = with_part(fixture("booster"), "R1", "R-WW-5W-5");
        let bom = derive(&circuit, &catalogue, &Kept::default(), None);
        assert_eq!(
            line(&bom, "R1").marks[0].message,
            "R-WW-5W-5 is made from 0.1 to 10k, and not in 2.2M"
        );
        let circuit = with_part(fixture("booster"), "Q1", "2N3904");
        let bom = derive(&circuit, &catalogue, &Kept::default(), None);
        assert_eq!(
            line(&bom, "Q1").marks[0].message,
            "it is simulated as QN_SMALL, and 2N3904's model is QN_GP"
        );
        let circuit = with_part(fixture("overdrive"), "U1b", "TL072");
        let bom = derive(&circuit, &catalogue, &Kept::default(), None);
        assert_eq!(
            line(&bom, "U1").marks[0].message,
            "the sections of U1 name different parts: JRC4558, TL072"
        );

        // A polarized capacitor the wrong way round at rest.
        let mut circuit = fixture("booster");
        let c2 = circuit
            .components
            .iter_mut()
            .find(|component| component.reference == "C2")
            .unwrap();
        "capacitor_polarized".clone_into(&mut c2.kind);
        c2.pins = [("+", "o"), ("-", "c")]
            .map(|(pin, net)| (pin.to_owned(), Some(net.to_owned())))
            .into();
        let bom = derive(
            &circuit,
            &catalogue,
            &Kept::default(),
            Some(&booster_at_rest()),
        );
        assert_eq!(
            line(&bom, "C2").marks[0].message,
            "C2 is the wrong way round at rest: its + is 5.00 V below its -"
        );
        assert_eq!(
            line(&bom, "C2").description,
            "any 100n polarized capacitor, 16 V or more"
        );
    }

    #[test]
    fn what_a_project_keeps_is_changed_by_operations_and_priced() {
        let circuit = with_part(fixture("booster"), "C1", "C-FILM-63V");
        let circuit = with_part(circuit, "C2", "c-film-63v");
        let catalogue = seed();
        let mut kept = Kept::default();
        let apply = |kept: &mut Kept, op: BomOp| -> String {
            let (now, said) = kept.changed_by(&circuit, &catalogue, &op).unwrap();
            *kept = now;
            said
        };
        assert_eq!(
            apply(
                &mut kept,
                BomOp::Price {
                    reference: "C2".to_owned(),
                    price: Some(price("0.21"))
                }
            ),
            "the line of C2 costs 0.21 EUR each (a shop's page, 2027-01-02)"
        );
        assert_eq!(
            apply(
                &mut kept,
                BomOp::Price {
                    reference: "Q1".to_owned(),
                    price: Some(price("0.4"))
                }
            ),
            "the line of Q1 costs 0.4 EUR each (a shop's page, 2027-01-02)"
        );
        let dollars = Price {
            currency: "USD".to_owned(),
            date: "2026-12-01".to_owned(),
            ..price("1.5")
        };
        assert_eq!(
            apply(
                &mut kept,
                BomOp::Price {
                    reference: "R1".to_owned(),
                    price: Some(dollars)
                }
            ),
            "the line of R1 costs 1.5 USD each (a shop's page, 2026-12-01)"
        );
        assert_eq!(
            apply(
                &mut kept,
                BomOp::Fit {
                    refs: vec!["C3".to_owned(), "SW1".to_owned()],
                    fit: false
                }
            ),
            "C3, SW1 are not fitted"
        );
        assert_eq!(
            apply(
                &mut kept,
                BomOp::Note {
                    refs: vec!["C2".to_owned()],
                    note: " film, not ceramic ".to_owned()
                }
            ),
            "noted on C2: film, not ceramic"
        );
        let enclosure = Extra {
            id: "enclosure".to_owned(),
            description: "1590B die-cast enclosure".to_owned(),
            quantity: 1,
            note: String::new(),
            price: Some(price("7.9")),
        };
        assert_eq!(
            apply(&mut kept, BomOp::Extra(enclosure.clone())),
            "added the extra line enclosure: 1 x 1590B die-cast enclosure"
        );
        let knobs = Extra {
            id: "knob".to_owned(),
            description: "knob, 6.35 mm shaft".to_owned(),
            quantity: 2,
            note: "black".to_owned(),
            price: None,
        };
        apply(&mut kept, BomOp::Extra(knobs));

        let bom = derive(&circuit, &catalogue, &kept, None);
        // The note sets C2 apart from C1; both are priced as the part.
        assert_eq!(line(&bom, "C1").refs, ["C1"]);
        assert_eq!(line(&bom, "C2").note, "film, not ceramic");
        assert_eq!(line(&bom, "C1").cost.as_deref(), Some("0.21"));
        assert_eq!(line(&bom, "C2").cost.as_deref(), Some("0.21"));
        assert!(!line(&bom, "C3").fit);
        assert_eq!(kinds_of(line(&bom, "C3")), ["not_chosen"]);
        assert_eq!(
            bom.totals,
            [
                Total {
                    currency: "EUR".to_owned(),
                    amount: "8.72".to_owned(),
                    since: "2027-01-02".to_owned()
                },
                Total {
                    currency: "USD".to_owned(),
                    amount: "1.50".to_owned(),
                    since: "2026-12-01".to_owned()
                },
            ]
        );
        // R2, RV1 and the knobs.
        assert_eq!(bom.unpriced, 3);
        // Eight components less the two not fitted, and three extras.
        assert_eq!(bom.count, 9);
        let text = bom.text();
        assert!(
            text.contains("1 x C3: any 1n capacitor [not fitted]\n"),
            "{text}"
        );
        assert!(text.contains("1 x C2: C-FILM-63V (polyester film box capacitor); 0.21 EUR each\n    note: film, not ceramic\n"), "{text}");
        assert!(
            text.contains("2 x knob: knob, 6.35 mm shaft\n    note: black\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "10 lines, 9 to buy; 5 with no part chosen\n6 lines are still only needs: no real part with a maker's number confirmed on a page\ntotal: 8.72 EUR, at prices since \
                 2027-01-02\ntotal: 1.50 USD, at prices since 2026-12-01\n3 lines have no \
                 price: the total is short of them\n"
            ),
            "{text}"
        );

        // The file is the same for the same things, and reads back.
        let file = kept.to_json();
        assert_eq!(Kept::from_json(&file).unwrap(), kept);
        assert!(file.starts_with("{\n  \"format\": 1,\n  \"devices\": {\n    \"C2\": {\n      \"note\": \"film, not ceramic\""), "{file}");
        assert!(
            file.contains("\"part:c-film-63v\"") && file.contains("\"any:resistor:2.2e6\""),
            "{file}"
        );

        // Taking things back leaves nothing kept.
        apply(
            &mut kept,
            BomOp::Note {
                refs: vec!["C2".to_owned()],
                note: String::new(),
            },
        );
        assert_eq!(
            apply(
                &mut kept,
                BomOp::Fit {
                    refs: vec!["C3".to_owned(), "SW1".to_owned()],
                    fit: true
                }
            ),
            "C3, SW1 are fitted"
        );
        for reference in ["C1", "Q1", "R1"] {
            apply(
                &mut kept,
                BomOp::Price {
                    reference: reference.to_owned(),
                    price: None,
                },
            );
        }
        assert_eq!(
            apply(
                &mut kept,
                BomOp::Extra(Extra {
                    quantity: 2,
                    ..enclosure
                })
            ),
            "changed the extra line enclosure: 2 x 1590B die-cast enclosure"
        );
        apply(
            &mut kept,
            BomOp::RemoveExtra {
                id: "enclosure".to_owned(),
            },
        );
        apply(
            &mut kept,
            BomOp::RemoveExtra {
                id: "knob".to_owned(),
            },
        );
        assert!(kept.is_empty());
        assert_eq!(kept.to_json(), "{\n  \"format\": 1\n}\n");
    }

    #[test]
    fn what_cannot_be_kept_is_refused() {
        let circuit = fixture("booster");
        let catalogue = seed();
        let kept = Kept::default();
        let refused = |op: BomOp| kept.changed_by(&circuit, &catalogue, &op).unwrap_err();
        assert_eq!(
            refused(BomOp::Note {
                refs: vec!["R9".to_owned()],
                note: "x".to_owned()
            }),
            "there is no R9 in the circuit's bill of materials"
        );
        assert_eq!(
            refused(BomOp::Fit {
                refs: Vec::new(),
                fit: false
            }),
            "name the components: R1, C3"
        );
        assert_eq!(
            refused(BomOp::Note {
                refs: vec!["R1".to_owned()],
                note: "a\nb".to_owned()
            }),
            "a note is one line of text, of at most 400 characters"
        );
        assert_eq!(
            refused(BomOp::Price {
                reference: "R1".to_owned(),
                price: None
            }),
            "the line of R1 has no price to take away"
        );
        let bad = Price {
            each: "1,20".to_owned(),
            currency: "euro".to_owned(),
            date: "today".to_owned(),
            source: " ".to_owned(),
        };
        assert_eq!(
            refused(BomOp::Price {
                reference: "R1".to_owned(),
                price: Some(bad)
            }),
            "a price is an amount such as 0.12 or 14, with at most four places; `1,20` is not \
             one; a currency is three capital letters: EUR, USD, GBP; the day of a price is \
             written as 2027-01-31; a price says where it was read, in a line: a shop's page, \
             an invoice"
        );
        let extra = |id: &str, description: &str, quantity: u32| {
            BomOp::Extra(Extra {
                id: id.to_owned(),
                description: description.to_owned(),
                quantity,
                note: String::new(),
                price: None,
            })
        };
        assert!(refused(extra("Enclosure 1", "box", 1)).starts_with("`Enclosure 1` is not a name"));
        assert_eq!(
            refused(extra("box", " ", 1)),
            "an extra line says what it is: \"1590B enclosure\""
        );
        assert_eq!(
            refused(extra("box", "a box", 0)),
            "the quantity is from 1 to 10000"
        );
        assert_eq!(
            refused(BomOp::RemoveExtra {
                id: "box".to_owned()
            }),
            "there is no extra line `box`"
        );

        // A file that is not one says why, and something kept for a
        // component that is gone is said and not lost.
        assert!(Kept::from_json("{}").is_err());
        assert_eq!(
            Kept::from_json("{\"format\": 1, \"devices\": {\"../x\": {}}}").unwrap_err(),
            "`../x` is not a device's reference"
        );
        assert_eq!(
            Kept::from_json("{\"format\": 1, \"devices\": {\"V1a\": {}}}").unwrap_err(),
            "`V1a` is not a device's reference"
        );
        let stale =
            Kept::from_json("{\"format\": 1, \"devices\": {\"R77\": {\"note\": \"x\"}}}").unwrap();
        let bom = derive(&circuit, &catalogue, &stale, None);
        assert_eq!(
            bom.notes[0],
            "bom.json keeps something for R77, which the circuit does not have"
        );
        assert!(stale.to_json().contains("R77"));
    }

    #[test]
    fn the_list_is_exported_as_a_file_and_as_a_table() {
        let mut catalogue = seed();
        catalogue.push(Part {
            datasheet: "https://www.example.com/c.pdf".to_owned(),
            ..capacitor("C-TEST-4V", "4")
        });
        let circuit = with_part(fixture("booster"), "C2", "C-TEST-4V");
        let kept = Kept {
            devices: [(
                "C1".to_owned(),
                OfDevice {
                    fit: false,
                    note: "=cmd|' /C calc'!A0, \"or\" not".to_owned(),
                },
            )]
            .into(),
            prices: [("part:2n5088".to_owned(), price("0.35"))].into(),
            extras: vec![Extra {
                id: "enclosure".to_owned(),
                description: "1590B, die-cast".to_owned(),
                quantity: 1,
                note: String::new(),
                price: Some(price("7.9")),
            }],
            ..Kept::default()
        };
        let bom = derive(&circuit, &catalogue, &kept, Some(&booster_at_rest()));
        let csv = bom.csv();
        let rows: Vec<&str> = csv.split("\r\n").collect();
        assert_eq!(
            rows.len(),
            11,
            "a header, eight lines, an extra and the end"
        );
        assert_eq!(
            rows[0],
            "Quantity,References,Kind,Value,Part,Description,Fitted,At rest,Marks,Note,Each,\
             Currency,Cost,Price source,Price date,Datasheet"
        );
        assert_eq!(
            rows[1],
            "1,R2,resistor,10k,,\"any 10k resistor, 1%, 0.25 W or more\",yes,1.60 mW at \
             R2,\"not chosen, no price\",,,,,,,"
        );
        // A note that a spreadsheet would run is text, and quoted.
        assert_eq!(
            rows[5],
            "1,C1,capacitor,100n,,\"any 100n capacitor, 16 V or more\",no,620 mV at C1,not \
             chosen,\"'=cmd|' /C calc'!A0, \"\"or\"\" not\",,,,,,"
        );
        assert_eq!(
            rows[6],
            "1,C2,capacitor,100n,C-TEST-4V,C-TEST-4V,yes,\"5.00 V at C2, rated 4.00 \
             V (0.8 times)\",\"under rated, no price\",,,,,,,https://www.example.com/c.pdf"
        );
        assert_eq!(
            rows[7],
            "1,Q1,npn,,2N5088,2N5088 (onsemi),yes,\"2.00 mW at Q1, rated 625 mW (over 100 times); \
             5.00 V at Q1, rated 30.0 V (6 times)\",,,0.35,EUR,0.35,a shop's page,2027-01-02,\
             https://www.onsemi.com/pdf/datasheet/2n5088-d.pdf"
        );
        assert_eq!(
            rows[9],
            "1,enclosure,extra,,,\"1590B, die-cast\",yes,,,,7.9,EUR,7.90,a shop's page,2027-01-02,"
        );
        assert_eq!(rows[10], "");

        let table = bom.table();
        let lines: Vec<&str> = table.lines().collect();
        assert_eq!(
            lines[0],
            "| Qty | References | What | At rest | Note | Each |"
        );
        assert_eq!(lines[1], "| ---: | --- | --- | --- | --- | ---: |");
        assert_eq!(
            lines[6],
            "| 1 | C1 | any 100n capacitor, 16 V or more | 620 mV at C1 | not fitted; =cmd\\|' /C \
             calc'!A0, \"or\" not |  |"
        );
        assert_eq!(
            lines[7],
            "| 1 | C2 | C-TEST-4V | 5.00 V at C2, rated 4.00 V (0.8 times) | C-TEST-4V is rated 4 V, and C2 \
             sees 5.00 V at rest |  |"
        );
        assert_eq!(
            lines[10],
            "| 1 | enclosure | 1590B, die-cast |  |  | 7.9 EUR |"
        );
        assert_eq!(
            lines[12],
            "8 to buy. Total 8.25 EUR, at prices since 2027-01-02. 6 lines have no price."
        );
        // Every row has the header's cells.
        for line in &lines[..11] {
            assert_eq!(line.replace("\\|", "").matches('|').count(), 7, "{line}");
        }
    }

    #[test]
    fn money_is_counted_in_whole_units() {
        for (text, amount) in [
            ("0.12", 1200),
            ("14", 140_000),
            ("0.0001", 1),
            ("7.9", 79_000),
            ("0", 0),
        ] {
            assert_eq!(money(text), Some(amount), "{text}");
        }
        for text in ["", "1.", ".5", "1,2", "-1", "1.23456", "1e3", "abc", " 1"] {
            assert_eq!(money(text), None, "{text}");
        }
        assert_eq!(money_text(1200), "0.12");
        assert_eq!(money_text(140_000), "14.00");
        assert_eq!(money_text(79_000), "7.90");
        assert_eq!(money_text(1), "0.0001");
        // Three at 0.1 are 0.3, which floating point would not give.
        assert_eq!(money_text(money("0.1").unwrap() * 3), "0.30");
    }
}
