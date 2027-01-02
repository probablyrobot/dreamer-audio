//! A circuit with its parts' values drawn within their tolerances: which
//! components vary, by how much, and the circuit of one draw. No I/O.
//!
//! A tolerance is a part's, as its record states it: a component with
//! no part chosen, or whose part states none, is left at its value and
//! said to be. The rule of the draw is ours and said: each value evenly
//! within its tolerance, the same every time for the same seed.
//!
//! A transistor and a JFET have no tolerance: their parts state a range
//! of gain, or of saturation current and cut-off voltage, and one part
//! is anywhere in it. Where the part states the range and the model is
//! a card, each draw has a card of its own for the device, with the
//! figure drawn within the range.

use serde::{Deserialize, Serialize};

use crate::circuit::{Circuit, parse_pot, parse_pot_made, parse_quantity};
use crate::models::{Library, Model, ModelKind};
use crate::netlist::num;
use crate::parts::{Part, key, value_unit};

/// The most draws one spread makes.
pub const MOST: usize = 64;
/// How many it makes unless told.
pub const USUAL: usize = 8;

/// The rule of a draw, in words.
pub const RULE: &str = "each value is drawn evenly within its part's tolerance, and components \
    said to be matched get the same share of theirs; a maker's parts are not spread evenly \
    within a tolerance, and no record says how they are, so the range found is a wide one. A \
    transistor whose part states a range of gain has its gain drawn evenly within it, at the \
    collector current its record states that range for (1 mA, ours, where it states none): its \
    model's BF and ISE are moved together, so that its gain at every current moves by as \
    much. A JFET whose part states its ranges has one share drawn for both, its saturation \
    current and its cut-off voltage going up together as they do from one part to the next, \
    with BETA what those two make; the model's other figures stay. A potentiometer whose \
    part states from and to how much of its track is under the wiper at half its rotation has \
    that share drawn evenly between them, each potentiometer its own";

/// A component whose value is drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Varied {
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: String,
    pub part: String,
    /// How far from its value it may be, in percent.
    pub tolerance: f64,
}

/// A transistor or a JFET whose model is drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: String,
    pub part: String,
    /// The model it names, which each draw has a card of its own of.
    pub model: String,
    /// A transistor's gain: the least and the most its part states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain: Option<(f64, f64)>,
    /// The collector current its record states that gain at, in
    /// amperes. Where it states none the draw is at
    /// [`crate::parts::Ranges::GAIN_AT`], which is ours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain_at: Option<f64>,
    /// A JFET's saturation current, in amperes: the least and the most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idss: Option<(f64, f64)>,
    /// How far from its source a JFET's gate cuts it off, in volts and
    /// without its sign: the least and the most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_off: Option<(f64, f64)>,
}

/// A potentiometer whose taper is drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tapered {
    #[serde(rename = "ref")]
    pub reference: String,
    pub part: String,
    /// The share of its track between pin 1 and the wiper at half its
    /// rotation, from 0 to 1: the least and the most its part states.
    pub mid: (f64, f64),
}

/// What a spread of a circuit draws, and what it leaves.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Plan {
    pub varied: Vec<Varied>,
    /// The components with a value that are left at it, each with why.
    pub fixed: Vec<String>,
    /// The transistors and JFETs whose models are drawn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<Device>,
    /// The ones that keep their model as it is, each with why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undrawn: Vec<String>,
    /// The potentiometers whose taper's mid-point is drawn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tapers: Vec<Tapered>,
}

impl Plan {
    /// Whether a draw changes nothing.
    pub fn is_empty(&self) -> bool {
        self.varied.is_empty() && self.devices.is_empty() && self.tapers.is_empty()
    }
}

/// A device of the plan, or why it is none.
fn device(
    component: &crate::circuit::Component,
    catalogue: &[Part],
    library: &Library,
) -> Result<Device, String> {
    let reference = &component.reference;
    let jfet = component.kind.starts_with("jfet");
    let what = if jfet {
        "ranges of current and cut-off voltage are"
    } else {
        "range of gain is"
    };
    let Some(id) = &component.part else {
        return Err(format!(
            "{reference}: no part is chosen for it, so its {what} not known"
        ));
    };
    let Some(part) = catalogue.iter().find(|part| key(&part.id) == key(id)) else {
        return Err(format!(
            "{reference}: its part, {id}, is not in the catalogue"
        ));
    };
    let Some(model) = component
        .model
        .as_deref()
        .and_then(|name| library.get(name))
    else {
        return Err(format!("{reference}: it names no model of the library"));
    };
    let wanted: &[&str] = if jfet {
        &["NJF", "PJF"]
    } else {
        &["NPN", "PNP"]
    };
    if !matches!(&model.kind, ModelKind::Device(device) if wanted.contains(&device.as_str())) {
        return Err(format!(
            "{reference}: its model, {}, is not a card with such a figure in it",
            model.name
        ));
    }
    let range = |least: &str, most: &str| {
        let (a, b) = (part.number(least)?.abs(), part.number(most)?.abs());
        let (least, most) = (a.min(b), a.max(b));
        (least > 0.0 && most.is_finite()).then_some((least, most))
    };
    let mut device = Device {
        reference: reference.clone(),
        kind: component.kind.clone(),
        part: part.id.clone(),
        model: model.name.clone(),
        gain: None,
        gain_at: None,
        idss: None,
        cut_off: None,
    };
    if jfet {
        device.idss = range("idss_min", "idss_max");
        device.cut_off = range("vgs_off_min", "vgs_off_max");
        if device.idss.is_none() || device.cut_off.is_none() {
            return Err(format!(
                "{reference}: its part, {}, does not state both its saturation current and its \
                 cut-off voltage from and to",
                part.id
            ));
        }
    } else {
        device.gain = range("gain_min", "gain_max");
        device.gain_at = part.ranges().and_then(|ranges| ranges.gain_at);
        if device.gain.is_none() {
            return Err(format!(
                "{reference}: its part, {}, does not state its gain from and to",
                part.id
            ));
        }
    }
    Ok(device)
}

/// Which components of a circuit a spread draws. `library` is the one
/// the circuit's models are in.
pub fn plan(circuit: &Circuit, catalogue: &[Part], library: &Library) -> Plan {
    let mut plan = Plan::default();
    for component in &circuit.components {
        if matches!(component.kind.as_str(), "npn" | "pnp" | "jfet_n" | "jfet_p") {
            match device(component, catalogue, library) {
                Ok(device) => plan.devices.push(device),
                Err(why) => plan.undrawn.push(why),
            }
            continue;
        }
        if value_unit(&component.kind).is_none() {
            continue;
        }
        let reference = &component.reference;
        let Some(id) = &component.part else {
            plan.fixed.push(format!(
                "{reference}: no part is chosen for it, so its tolerance is not known"
            ));
            continue;
        };
        let Some(part) = catalogue.iter().find(|part| key(&part.id) == key(id)) else {
            plan.fixed.push(format!(
                "{reference}: its part, {id}, is not in the catalogue"
            ));
            continue;
        };
        // A track's mid-point, where the part states its range and the
        // value does not state the one this potentiometer has.
        if let Some(mid) = part.track().and_then(|track| track.mid_range)
            && component
                .value
                .as_deref()
                .and_then(parse_pot_made)
                .is_some_and(|pot| pot.mid.is_none())
        {
            plan.tapers.push(Tapered {
                reference: reference.clone(),
                part: part.id.clone(),
                mid,
            });
        }
        match part.number("tolerance") {
            Some(tolerance) if tolerance > 0.0 && tolerance < 100.0 => plan.varied.push(Varied {
                reference: reference.clone(),
                kind: component.kind.clone(),
                part: part.id.clone(),
                tolerance,
            }),
            _ => plan.fixed.push(format!(
                "{reference}: its part, {}, states no tolerance",
                part.id
            )),
        }
    }
    plan
}

/// What is wrong with the components said to be matched: each is one a
/// spread draws, and in one group only.
pub fn matched_problems(plan: &Plan, matched: &[Vec<String>]) -> Vec<String> {
    let mut found = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for group in matched {
        if group.len() < 2 {
            found.push("components are matched two or more at a time".to_owned());
        }
        for reference in group {
            if !plan.varied.iter().any(|one| &one.reference == reference)
                && !plan.devices.iter().any(|one| &one.reference == reference)
            {
                found.push(format!(
                    "{} is not a component whose value is drawn",
                    reference.replace(|c: char| c.is_control(), " ")
                ));
            }
            if seen.contains(&reference.as_str()) {
                found.push(format!("{reference} is matched twice"));
            }
            seen.push(reference);
        }
    }
    found
}

/// A number from -1 to 1, the same every time for the same seed, draw
/// and name.
fn share(seed: u64, draw: usize, name: &str) -> f64 {
    // FNV-1a over what is drawn for, then SplitMix64's finisher.
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    let mut take = |byte: u8| {
        state ^= u64::from(byte);
        state = state.wrapping_mul(0x0000_0100_0000_01b3);
    };
    seed.to_le_bytes().into_iter().for_each(&mut take);
    (draw as u64).to_le_bytes().into_iter().for_each(&mut take);
    name.bytes().for_each(&mut take);
    let mut z = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    #[allow(clippy::cast_precision_loss)]
    let unit = (z >> 11) as f64 / (1_u64 << 53) as f64;
    2.0 * unit - 1.0
}

/// A value in its unit, written so that a circuit reads it back.
fn written(value: f64) -> String {
    let text = format!("{value:.20}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The card of one device in one draw: a model's, under another name
/// and with some of its figures changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub name: String,
    /// The model it is a card of.
    pub of: String,
    /// The figures that are changed, as a card names them.
    pub figures: Vec<(&'static str, f64)>,
}

/// A card's text under another name, with figures of it changed or
/// added. Nothing for text that is no `.model`.
pub(crate) fn card_text(text: &str, name: &str, figures: &[(&'static str, f64)]) -> Option<String> {
    let mut joined = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        joined.push(' ');
        joined.push_str(line.strip_prefix('+').unwrap_or(line));
    }
    let joined = joined.replace(['(', ')'], " ");
    let mut words = joined.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case(".model") {
        return None;
    }
    let (_, device) = (words.next()?, words.next()?);
    // `BF = 100` is `BF=100`.
    let rest = words.collect::<Vec<_>>().join(" ");
    let rest = rest.replace(" =", "=").replace("= ", "=");
    let mut kept: Vec<String> = rest
        .split_whitespace()
        .filter(|word| {
            let named = word.split('=').next().unwrap_or("");
            !figures
                .iter()
                .any(|(figure, _)| figure.eq_ignore_ascii_case(named))
        })
        .map(str::to_owned)
        .collect();
    for (figure, value) in figures {
        kept.push(format!("{figure}={}", num(*value)));
    }
    Some(format!(".model {name} {device}({})\n", kept.join(" ")))
}

/// A library with the cards of a draw in it, each made of the model it
/// is a card of as that is in this library.
pub fn with_cards(library: &Library, cards: &[Card]) -> Result<Library, String> {
    let mut models = Vec::new();
    for card in cards {
        let Some(of) = library.get(&card.of) else {
            return Err(format!("there is no model {} to draw a card of", card.of));
        };
        let Some(text) = card_text(&of.text, &card.name, &card.figures) else {
            return Err(format!("{} is not a card", card.of));
        };
        models.push(Model {
            name: card.name.clone(),
            text,
            ..of.clone()
        });
    }
    library.with(models)
}

/// The circuit of one draw, what each drawn component is in it, as a
/// share of its value, and the cards its devices name. `library` is
/// the one the plan was made with: a transistor's card is its model's
/// there, moved.
pub fn drawn(
    circuit: &Circuit,
    plan: &Plan,
    library: &Library,
    matched: &[Vec<String>],
    seed: u64,
    draw: usize,
) -> (Circuit, Vec<(String, f64)>, Vec<Card>) {
    let mut circuit = circuit.clone();
    let mut factors = Vec::new();
    let mut cards = Vec::new();
    for device in &plan.devices {
        // Matched devices share what the first of them draws.
        let name = matched
            .iter()
            .find(|group| group.contains(&device.reference))
            .and_then(|group| group.iter().min())
            .unwrap_or(&device.reference);
        // From 0 to 1 of the way from the least to the most.
        let along = f64::midpoint(share(seed, draw, name), 1.0);
        let within = |(least, most): (f64, f64)| least + (most - least) * along;
        let mut figures = Vec::new();
        if let Some(gain) = device.gain {
            // Its gain at the current its range is stated for, by the
            // model's whole curve moved there, as a single run does it
            // for the middle of the range.
            let at = device.gain_at.unwrap_or(crate::parts::Ranges::GAIN_AT);
            match library
                .get(&device.model)
                .and_then(|model| crate::netlist::Gain::of(&model.text))
            {
                Some(class) => figures.extend(class.moved_to(within(gain), at)),
                None => figures.push(("BF", within(gain))),
            }
        }
        if let (Some(idss), Some(cut_off)) = (device.idss, device.cut_off) {
            let (amperes, volts) = (within(idss), within(cut_off));
            // A depletion JFET's VTO is negative for either channel.
            figures.push(("VTO", -volts));
            figures.push(("BETA", amperes / (volts * volts)));
        }
        let Some(component) = circuit
            .components
            .iter_mut()
            .find(|component| component.reference == device.reference)
        else {
            continue;
        };
        let card = Card {
            name: format!(
                "{}_D{draw}_{}",
                device.model,
                device
                    .reference
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect::<String>()
            ),
            of: device.model.clone(),
            figures,
        };
        component.model = Some(card.name.clone());
        cards.push(card);
    }
    for varied in &plan.varied {
        // Matched components share what the first of them draws.
        let name = matched
            .iter()
            .find(|group| group.contains(&varied.reference))
            .and_then(|group| group.iter().min())
            .unwrap_or(&varied.reference);
        let factor = 1.0 + varied.tolerance / 100.0 * share(seed, draw, name);
        let Some(component) = circuit
            .components
            .iter_mut()
            .find(|component| component.reference == varied.reference)
        else {
            continue;
        };
        let Some(text) = component.value.as_deref() else {
            continue;
        };
        let new = if matches!(component.kind.as_str(), "potentiometer" | "trimmer") {
            // Its resistance alone: its taper and whatever else the
            // value says stay as they are written.
            parse_pot(text).map(|(ohms, _)| {
                let rest: Vec<&str> = text.split_whitespace().skip(1).collect();
                if rest.is_empty() {
                    written(ohms * factor)
                } else {
                    format!("{} {}", written(ohms * factor), rest.join(" "))
                }
            })
        } else {
            value_unit(&component.kind)
                .and_then(|unit| parse_quantity(text, unit))
                .map(|value| written(value * factor))
        };
        if let Some(new) = new {
            component.value = Some(new);
            factors.push((varied.reference.clone(), factor));
        }
    }
    for tapered in &plan.tapers {
        let along = f64::midpoint(
            share(seed, draw, &format!("{} taper", tapered.reference)),
            1.0,
        );
        let mid = tapered.mid.0 + (tapered.mid.1 - tapered.mid.0) * along;
        let Some(component) = circuit
            .components
            .iter_mut()
            .find(|component| component.reference == tapered.reference)
        else {
            continue;
        };
        if let Some(text) = component.value.as_deref() {
            component.value = Some(format!("{text} mid={}%", written(mid * 100.0)));
        }
    }
    (circuit, factors, cards)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(id: &str, kind: &str, tolerance: Option<&str>) -> Part {
        Part {
            id: id.to_owned(),
            kind: kind.to_owned(),
            params: tolerance
                .map(|tolerance| ("tolerance".to_owned(), tolerance.to_owned()))
                .into_iter()
                .collect(),
            ..Part::default()
        }
    }

    fn circuit() -> Circuit {
        Circuit::from_json(
            r#"{"format": 1, "name": "Spread", "components": [
              {"ref": "R1", "kind": "resistor", "value": "10k", "part": "R5", "pins": {"1": "in", "2": "out"}},
              {"ref": "R2", "kind": "resistor", "value": "10k", "part": "R5", "pins": {"1": "out", "2": "gnd"}},
              {"ref": "R3", "kind": "resistor", "value": "1k", "pins": {"1": "out", "2": "gnd"}},
              {"ref": "C1", "kind": "capacitor", "value": "10n", "part": "C10", "pins": {"1": "out", "2": "gnd"}},
              {"ref": "C2", "kind": "capacitor", "value": "10n", "part": "CX", "pins": {"1": "out", "2": "gnd"}},
              {"ref": "RV1", "kind": "potentiometer", "value": "100k log", "part": "P20", "pins": {"1": "out", "2": "w", "3": "gnd"}}
            ], "nets": [{"name": "gnd", "class": "ground"}], "ports": []}"#,
        )
        .unwrap()
    }

    fn catalogue() -> Vec<Part> {
        vec![
            part("R5", "resistor", Some("5%")),
            part("C10", "capacitor", Some("10%")),
            part("CX", "capacitor", None),
            part("P20", "potentiometer", Some("20%")),
        ]
    }

    #[test]
    fn what_has_a_parts_tolerance_is_drawn_and_what_has_not_is_said() {
        let plan = plan(&circuit(), &catalogue(), Library::generic());
        let varied: Vec<(&str, f64)> = plan
            .varied
            .iter()
            .map(|one| (one.reference.as_str(), one.tolerance))
            .collect();
        assert_eq!(
            varied,
            [("R1", 5.0), ("R2", 5.0), ("C1", 10.0), ("RV1", 20.0)]
        );
        assert_eq!(
            plan.fixed,
            [
                "R3: no part is chosen for it, so its tolerance is not known",
                "C2: its part, CX, states no tolerance"
            ]
        );
    }

    /// Every drawn value is within its tolerance and reads back, the same
    /// seed gives the same circuit, another seed another, and over many
    /// draws the values reach towards both ends.
    #[test]
    fn a_draw_is_within_tolerance_the_same_for_a_seed_and_matched_where_said() {
        let (circuit, catalogue) = (circuit(), catalogue());
        let plan = plan(&circuit, &catalogue, Library::generic());
        let (mut least, mut most) = (f64::MAX, f64::MIN);
        for draw in 0..MOST {
            let (one, factors, _) = drawn(&circuit, &plan, Library::generic(), &[], 7, draw);
            assert_eq!(
                drawn(&circuit, &plan, Library::generic(), &[], 7, draw).0,
                one
            );
            assert_ne!(
                drawn(&circuit, &plan, Library::generic(), &[], 8, draw).0,
                one
            );
            assert_eq!(factors.len(), 4);
            for (reference, factor) in &factors {
                let varied = plan
                    .varied
                    .iter()
                    .find(|one| &one.reference == reference)
                    .unwrap();
                assert!(
                    (factor - 1.0).abs() <= varied.tolerance / 100.0,
                    "{reference}"
                );
                let component = one
                    .components
                    .iter()
                    .find(|component| &component.reference == reference)
                    .unwrap();
                let text = component.value.as_deref().unwrap();
                let (read, was) = match reference.as_str() {
                    "RV1" => (parse_pot(text).unwrap().0, 100e3),
                    "C1" => (
                        parse_quantity(text, crate::circuit::Unit::Farad).unwrap(),
                        10e-9,
                    ),
                    _ => (
                        parse_quantity(text, crate::circuit::Unit::Ohm).unwrap(),
                        10e3,
                    ),
                };
                assert!(
                    (read / was / factor - 1.0).abs() < 1e-9,
                    "{reference}: {text}"
                );
                if reference == "R1" {
                    least = least.min(*factor);
                    most = most.max(*factor);
                }
            }
            assert!(
                one.components[5]
                    .value
                    .as_deref()
                    .unwrap()
                    .ends_with(" log")
            );
            // Unmatched, two resistors of one part go their own ways.
            assert!((factors[0].1 - factors[1].1).abs() > 1e-12);
            let pair = [vec!["R2".to_owned(), "R1".to_owned()]];
            let (_, together, _) = drawn(&circuit, &plan, Library::generic(), &pair, 7, draw);
            assert!((together[0].1 - together[1].1).abs() < 1e-15);
        }
        assert!(least < 0.96 && most > 1.04, "{least} to {most}");
        assert_eq!(matched_problems(&plan, &[]), Vec::<String>::new());
        let wrong = matched_problems(
            &plan,
            &[
                vec!["R1".to_owned(), "R3".to_owned()],
                vec!["R1".to_owned()],
            ],
        )
        .join("; ");
        assert!(
            wrong.contains("R3 is not a component whose value is drawn"),
            "{wrong}"
        );
        assert!(
            wrong.contains("R1 is matched twice") && wrong.contains("two or more"),
            "{wrong}"
        );
    }

    /// A transistor's BF is drawn within its part's range of gain, a
    /// JFET's current and cut-off go up together, and what has no range
    /// or no card keeps its model and is said to.
    #[test]
    fn a_transistor_and_a_jfet_are_drawn_within_the_ranges_their_parts_state() {
        let circuit = Circuit::from_json(
            r#"{"format": 1, "name": "Devices", "components": [
              {"ref": "Q1", "kind": "npn", "part": "T1", "model": "QN_SMALL", "pins": {"c": "a", "b": "b", "e": "gnd"}},
              {"ref": "Q2", "kind": "npn", "part": "T1", "model": "QN_SMALL", "pins": {"c": "a", "b": "b", "e": "gnd"}},
              {"ref": "Q3", "kind": "npn", "model": "QN_SMALL", "pins": {"c": "a", "b": "b", "e": "gnd"}},
              {"ref": "Q4", "kind": "pnp", "part": "T2", "model": "QP_SMALL", "pins": {"c": "a", "b": "b", "e": "gnd"}},
              {"ref": "J1", "kind": "jfet_n", "part": "F1", "model": "JN_LOW", "pins": {"d": "a", "g": "b", "s": "gnd"}},
              {"ref": "J2", "kind": "jfet_n", "part": "F2", "model": "JN_LOW", "pins": {"d": "a", "g": "b", "s": "gnd"}},
              {"ref": "U1", "kind": "opamp", "part": "T1", "model": "OPAMP_JFET", "pins": {"+": "a", "-": "b", "out": "b", "v+": "a", "v-": "gnd"}}
            ], "nets": [{"name": "gnd", "class": "ground"}], "ports": []}"#,
        )
        .unwrap();
        let with = |id: &str, kind: &str, params: &[(&str, &str)]| Part {
            id: id.to_owned(),
            kind: kind.to_owned(),
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            ..Part::default()
        };
        let catalogue = vec![
            with("T1", "npn", &[("gain_min", "300"), ("gain_max", "900")]),
            with("T2", "pnp", &[("gain_min", "200")]),
            with(
                "F1",
                "jfet_n",
                &[
                    ("idss_min", "0.2m"),
                    ("idss_max", "1m"),
                    ("vgs_off_min", "-1.5"),
                    ("vgs_off_max", "-0.3"),
                ],
            ),
            with("F2", "jfet_n", &[("idss_min", "0.2m"), ("idss_max", "1m")]),
        ];
        let library = Library::generic();
        let plan = plan(&circuit, &catalogue, library);
        assert!(plan.varied.is_empty() && !plan.is_empty());
        let devices: Vec<&str> = plan
            .devices
            .iter()
            .map(|one| one.reference.as_str())
            .collect();
        assert_eq!(devices, ["Q1", "Q2", "J1"]);
        assert_eq!(plan.devices[0].gain, Some((300.0, 900.0)));
        assert_eq!(plan.devices[2].cut_off, Some((0.3, 1.5)));
        assert_eq!(
            plan.undrawn,
            [
                "Q3: no part is chosen for it, so its range of gain is not known",
                "Q4: its part, T2, does not state its gain from and to",
                "J2: its part, F2, does not state both its saturation current and its cut-off \
                 voltage from and to",
            ]
        );

        let (mut least, mut most) = (f64::MAX, f64::MIN);
        for draw in 0..MOST {
            let (one, factors, cards) = drawn(&circuit, &plan, Library::generic(), &[], 3, draw);
            assert!(factors.is_empty());
            assert_eq!(cards.len(), 3);
            assert_eq!(
                cards,
                drawn(&circuit, &plan, Library::generic(), &[], 3, draw).2
            );
            // Each device names its own card, which the library has once
            // they are put in, as the model it is of but for the figures.
            assert_eq!(
                one.components[0].model.as_deref(),
                Some(cards[0].name.as_str())
            );
            assert_eq!(cards[0].name, format!("QN_SMALL_D{draw}_Q1"));
            let drawn_library = with_cards(library, &cards).unwrap();
            let text = &drawn_library.get(&cards[0].name).unwrap().text;
            // Its gain at 1 mA, ours for a part that states no current,
            // is what is drawn: the card's BF and ISE give it.
            let forward = cards[0].figures[0].1;
            let gain = crate::netlist::Gain::of(text).unwrap().at(1e-3);
            assert!((299.999..=900.001).contains(&gain), "{gain}");
            assert!(
                text.starts_with(&format!(
                    ".model QN_SMALL_D{draw}_Q1 NPN(IS=20f NF=1 VAF=100 "
                )) && text.contains(&format!(" BF={}", num(forward)))
                    && text.contains(&format!(" ISE={}", num(cards[0].figures[1].1)))
                    && !text.contains("BF=450")
                    && !text.contains("ISE=50f"),
                "{text}"
            );
            least = least.min(gain);
            most = most.max(gain);
            // Two of one part go their own ways unless they are matched.
            assert!((forward - cards[1].figures[0].1).abs() > 1e-9);
            let pair = [vec!["Q2".to_owned(), "Q1".to_owned()]];
            let together = drawn(&circuit, &plan, Library::generic(), &pair, 3, draw).2;
            assert!((together[0].figures[0].1 - together[1].figures[0].1).abs() < 1e-12);
            // A JFET: more cut-off with more current, and a BETA that
            // gives that current at that cut-off.
            let (cut_off, beta) = (-cards[2].figures[0].1, cards[2].figures[1].1);
            assert!((0.3..=1.5).contains(&cut_off), "{cut_off}");
            let current = beta * cut_off * cut_off;
            assert!((0.2e-3..=1e-3).contains(&current), "{current}");
            let along = (cut_off - 0.3) / 1.2;
            assert!((current - (0.2e-3 + 0.8e-3 * along)).abs() < 1e-12);
            let text = &drawn_library.get(&cards[2].name).unwrap().text;
            assert!(text.contains(" NJF(") && text.contains(" VTO=-"), "{text}");
        }
        assert!(least < 340.0 && most > 860.0, "{least} to {most}");
        assert_eq!(
            matched_problems(&plan, &[vec!["Q1".to_owned(), "Q2".to_owned()]]),
            Vec::<String>::new()
        );
        assert!(
            with_cards(
                library,
                &[Card {
                    name: "X".to_owned(),
                    of: "OPAMP_JFET".to_owned(),
                    figures: vec![("BF", 1.0)],
                }]
            )
            .is_err()
        );
    }

    /// A potentiometer whose part states the range of its taper's
    /// mid-point has it drawn, written into the value beside whatever
    /// the value says; one whose value states its own keeps it.
    #[test]
    fn a_tapers_mid_point_is_drawn_within_what_its_part_states() {
        let circuit = Circuit::from_json(
            r#"{"format": 1, "name": "Tapers", "components": [
              {"ref": "RV1", "kind": "potentiometer", "value": "100k log end=20", "part": "PA", "pins": {"1": "a", "2": "w", "3": "gnd"}},
              {"ref": "RV2", "kind": "potentiometer", "value": "100k log mid=12%", "part": "PA", "pins": {"1": "a", "2": "v", "3": "gnd"}},
              {"ref": "RV3", "kind": "potentiometer", "value": "10k", "part": "PB", "pins": {"1": "a", "2": "u", "3": "gnd"}}
            ], "nets": [{"name": "gnd", "class": "ground"}], "ports": []}"#,
        )
        .unwrap();
        let with = |id: &str, params: &[(&str, &str)]| Part {
            id: id.to_owned(),
            kind: "potentiometer".to_owned(),
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            ..Part::default()
        };
        let catalogue = vec![
            with(
                "PA",
                &[
                    ("tolerance", "20%"),
                    ("taper_mid_min", "10%"),
                    ("taper_mid_max", "25%"),
                ],
            ),
            with("PB", &[("taper_mid_min", "40%"), ("taper_mid_max", "60%")]),
        ];
        let plan = plan(&circuit, &catalogue, Library::generic());
        let tapers: Vec<(&str, (f64, f64))> = plan
            .tapers
            .iter()
            .map(|one| (one.reference.as_str(), one.mid))
            .collect();
        assert_eq!(tapers, [("RV1", (0.1, 0.25)), ("RV3", (0.4, 0.6))]);
        assert_eq!(plan.varied.len(), 2);
        let (mut least, mut most) = (f64::MAX, f64::MIN);
        for draw in 0..MOST {
            let (one, ..) = drawn(&circuit, &plan, Library::generic(), &[], 5, draw);
            assert_eq!(
                one,
                drawn(&circuit, &plan, Library::generic(), &[], 5, draw).0
            );
            let value =
                |n: usize| parse_pot_made(one.components[n].value.as_deref().unwrap()).unwrap();
            let first = value(0);
            // Its resistance within 20 %, its end as written, its
            // mid-point within the range.
            assert!((first.ohms / 100e3 - 1.0).abs() <= 0.2 && first.end == Some(20.0));
            let mid = first.mid.unwrap();
            assert!((0.1..=0.25).contains(&mid), "{mid}");
            least = least.min(mid);
            most = most.max(mid);
            assert_eq!(value(1).mid, Some(0.12));
            let third = value(2);
            assert!(third.ohms == 10e3 && (0.4..=0.6).contains(&third.mid.unwrap()));
        }
        assert!(least < 0.12 && most > 0.23, "{least} to {most}");
    }
}
