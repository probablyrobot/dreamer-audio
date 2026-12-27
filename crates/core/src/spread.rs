//! A circuit with its parts' values drawn within their tolerances: which
//! components vary, by how much, and the circuit of one draw. No I/O.
//!
//! A tolerance is a part's, as its record states it: a component with
//! no part chosen, or whose part states none, is left at its value and
//! said to be. The rule of the draw is ours and said: each value evenly
//! within its tolerance, the same every time for the same seed.

use serde::{Deserialize, Serialize};

use crate::circuit::{Circuit, parse_pot, parse_quantity};
use crate::parts::{Part, key, value_unit};

/// The most draws one spread makes.
pub const MOST: usize = 64;
/// How many it makes unless told.
pub const USUAL: usize = 8;

/// The rule of a draw, in words.
pub const RULE: &str = "each value is drawn evenly within its part's tolerance, and components \
    said to be matched get the same share of theirs; a maker's parts are not spread evenly \
    within a tolerance, and no record says how they are, so the range found is a wide one. A \
    transistor's gain and a JFET's pinch-off are not drawn: their parts state a range, and a \
    model has one figure";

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

/// What a spread of a circuit draws, and what it leaves.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Plan {
    pub varied: Vec<Varied>,
    /// The components with a value that are left at it, each with why.
    pub fixed: Vec<String>,
}

/// Which components of a circuit a spread draws.
pub fn plan(circuit: &Circuit, catalogue: &[Part]) -> Plan {
    let mut plan = Plan::default();
    for component in &circuit.components {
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
            if !plan.varied.iter().any(|one| &one.reference == reference) {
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

/// The circuit of one draw, and what each drawn component is in it, as
/// a share of its value.
pub fn drawn(
    circuit: &Circuit,
    plan: &Plan,
    matched: &[Vec<String>],
    seed: u64,
    draw: usize,
) -> (Circuit, Vec<(String, f64)>) {
    let mut circuit = circuit.clone();
    let mut factors = Vec::new();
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
            parse_pot(text).map(|(ohms, _)| {
                let taper = text.split_whitespace().nth(1);
                match taper {
                    Some(taper) => format!("{} {taper}", written(ohms * factor)),
                    None => written(ohms * factor),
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
    (circuit, factors)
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
        let plan = plan(&circuit(), &catalogue());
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
        let plan = plan(&circuit, &catalogue);
        let (mut least, mut most) = (f64::MAX, f64::MIN);
        for draw in 0..MOST {
            let (one, factors) = drawn(&circuit, &plan, &[], 7, draw);
            assert_eq!(drawn(&circuit, &plan, &[], 7, draw).0, one);
            assert_ne!(drawn(&circuit, &plan, &[], 8, draw).0, one);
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
            let (_, together) = drawn(&circuit, &plan, &pair, 7, draw);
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
}
