//! From a deck to a compiled model: the circuit's equations written
//! once (modified nodal analysis, with each capacitor and inductor as
//! its trapezoidal companion), solved once, and what a control changes
//! kept apart as a low-rank update.

use std::collections::BTreeMap;

use crate::deck::{Deck, Element};
use crate::linear::{inverse, product};
use crate::model::{Compiled, Control, Law, Taper};

/// A control and the elements of the netlist it is made of, by their
/// names there.
#[derive(Debug, Clone, PartialEq)]
pub enum Knob {
    Pot {
        name: String,
        lo: String,
        hi: String,
        ohms: f64,
        taper: Taper,
        end: f64,
        base: f64,
        at: f64,
    },
    Switch {
        name: String,
        /// Each contact, and the position it is closed at.
        contacts: Vec<(String, usize)>,
        positions: usize,
        closed: f64,
        open: f64,
        at: usize,
    },
}

/// What a model is wanted of.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    /// Samples a second.
    pub rate: f64,
    /// The node whose voltage is the output.
    pub output: String,
    pub knobs: Vec<Knob>,
}

/// The conductance a switch's contact has in the model's fixed part: a
/// kilohm, between closed and open, so that neither is far from it.
const SWITCH_NOMINAL: f64 = 1e-3;

/// Compiles a deck. What cannot be is said in sentences: an element the
/// engine does not play, a control whose element is not in the netlist,
/// a node that nothing holds.
pub fn compile(deck: &Deck, wanted: &Wanted) -> Result<Compiled, Vec<String>> {
    let mut problems: Vec<String> = deck
        .refused
        .iter()
        .map(|(name, why)| format!("{name} is {why}"))
        .collect();
    if !(wanted.rate >= 1.0 && wanted.rate.is_finite()) {
        problems.push("a model needs a rate of samples a second".to_owned());
    }

    // The variable resistances, and which control each belongs to.
    let mut variable: BTreeMap<String, usize> = BTreeMap::new();
    let mut nominal: Vec<f64> = Vec::new();
    let mut controls = Vec::new();
    let mut claim = |name: &str, conductance: f64, problems: &mut Vec<String>, of: &str| {
        let key = name.to_ascii_lowercase();
        let known = deck
            .elements
            .iter()
            .any(|element| matches!(element, Element::Resistor { name, .. } if *name == key));
        if !known {
            problems.push(format!(
                "{of} is made of {name}, which is not a resistance of the netlist"
            ));
        }
        if variable.contains_key(&key) {
            problems.push(format!("{name} belongs to two controls"));
        }
        let index = nominal.len();
        variable.insert(key, index);
        nominal.push(conductance);
        index
    };
    for knob in &wanted.knobs {
        match knob {
            Knob::Pot {
                name,
                lo,
                hi,
                ohms,
                taper,
                end,
                base,
                at,
            } => {
                if !(*ohms > 0.0 && *end > 0.0 && *base > 1.0) {
                    problems.push(format!("{name} has no resistance to turn"));
                    continue;
                }
                let middle = 1.0 / (ohms / 2.0 + end);
                let lo = claim(lo, middle, &mut problems, name);
                let hi = claim(hi, middle, &mut problems, name);
                controls.push(Control {
                    name: name.clone(),
                    law: Law::Pot {
                        lo,
                        hi,
                        ohms: *ohms,
                        taper: *taper,
                        end: *end,
                        base: *base,
                    },
                    at: at.clamp(0.0, 1.0),
                });
            }
            Knob::Switch {
                name,
                contacts,
                positions,
                closed,
                open,
                at,
            } => {
                if !(*closed > 0.0 && *open > 0.0) {
                    problems.push(format!("{name} has contacts of no resistance"));
                    continue;
                }
                let contacts = contacts
                    .iter()
                    .map(|(element, closed_at)| {
                        (
                            claim(element, SWITCH_NOMINAL, &mut problems, name),
                            *closed_at,
                        )
                    })
                    .collect();
                #[allow(clippy::cast_precision_loss)]
                controls.push(Control {
                    name: name.clone(),
                    law: Law::Switch {
                        contacts,
                        positions: *positions,
                        closed: *closed,
                        open: *open,
                    },
                    at: *at as f64,
                });
            }
        }
    }

    // The unknowns: every node but ground, then a current for each
    // source and each op-amp's output.
    let mut nodes: Vec<String> = Vec::new();
    let mut place = |node: &str| -> Option<usize> {
        if node == "0" {
            return None;
        }
        Some(nodes.iter().position(|has| has == node).unwrap_or_else(|| {
            nodes.push(node.to_owned());
            nodes.len() - 1
        }))
    };
    // Each element with its nodes placed.
    let mut placed = Vec::new();
    for element in &deck.elements {
        let ends = match element {
            Element::Resistor { a, b, .. }
            | Element::Capacitor { a, b, .. }
            | Element::Inductor { a, b, .. }
            | Element::Source { a, b, .. } => [place(a), place(b), None],
            Element::OpAmp {
                plus, minus, out, ..
            } => [place(plus), place(minus), place(out)],
        };
        placed.push(ends);
    }
    let output = wanted.output.to_ascii_lowercase();
    let Some(output) = nodes.iter().position(|node| *node == output) else {
        problems.push(format!(
            "the output's node {} is not in the netlist",
            wanted.output
        ));
        return Err(problems);
    };
    if !problems.is_empty() {
        return Err(problems);
    }
    let extra = deck
        .elements
        .iter()
        .filter(|element| matches!(element, Element::Source { .. } | Element::OpAmp { .. }))
        .count();
    let states = deck
        .elements
        .iter()
        .filter(|element| {
            matches!(
                element,
                Element::Capacitor { .. } | Element::Inductor { .. }
            )
        })
        .count();
    let m = nodes.len() + extra;
    let variables = nominal.len();
    let step = 1.0 / wanted.rate;

    // `system` times the unknowns is `from_state` times the state plus
    // `from_input` times the input and a one.
    let mut system = vec![0.0; m * m];
    let mut from_state = vec![0.0; m * states];
    let mut from_input = vec![0.0; m * 2];
    // The next state is `keeps` times the state plus `to_state` times
    // the unknowns.
    let mut to_state = vec![0.0; states * m];
    let mut keeps = vec![0.0; states];
    // What each variable resistance lies across.
    let mut across = vec![0.0; variables * m];
    let conductance = |system: &mut [f64], a: Option<usize>, b: Option<usize>, g: f64| {
        for (row, sign) in [(a, 1.0), (b, -1.0)] {
            let Some(row) = row else { continue };
            if let Some(a) = a {
                system[row * m + a] += sign * g;
            }
            if let Some(b) = b {
                system[row * m + b] -= sign * g;
            }
        }
    };
    let mut state = 0;
    let mut branch = nodes.len();
    for (element, ends) in deck.elements.iter().zip(&placed) {
        let [a, b, c] = *ends;
        match element {
            Element::Resistor { name, ohms, .. } => match variable.get(name) {
                Some(index) => {
                    conductance(&mut system, a, b, nominal[*index]);
                    if let Some(a) = a {
                        across[index * m + a] += 1.0;
                    }
                    if let Some(b) = b {
                        across[index * m + b] -= 1.0;
                    }
                }
                None => conductance(&mut system, a, b, 1.0 / ohms),
            },
            Element::Capacitor { farads, .. }
            | Element::Inductor {
                henries: farads, ..
            } => {
                // The current from a to b is `g` times the voltage
                // across, less the state for a capacitor and plus it for
                // an inductor; the next state is twice `g` times the
                // voltage, less the state or plus it.
                let capacitor = matches!(element, Element::Capacitor { .. });
                let g = if capacitor {
                    2.0 * farads / step
                } else {
                    step / (2.0 * farads)
                };
                let sign = if capacitor { 1.0 } else { -1.0 };
                conductance(&mut system, a, b, g);
                if let Some(a) = a {
                    from_state[a * states + state] += sign;
                    to_state[state * m + a] += 2.0 * g;
                }
                if let Some(b) = b {
                    from_state[b * states + state] -= sign;
                    to_state[state * m + b] -= 2.0 * g;
                }
                keeps[state] = -sign;
                state += 1;
            }
            Element::Source { volts, driven, .. } => {
                // Its current leaves a and enters b; its row says the
                // voltage across it.
                if let Some(a) = a {
                    system[a * m + branch] += 1.0;
                    system[branch * m + a] += 1.0;
                }
                if let Some(b) = b {
                    system[b * m + branch] -= 1.0;
                    system[branch * m + b] -= 1.0;
                }
                if *driven {
                    from_input[branch * 2] = 1.0;
                } else {
                    from_input[branch * 2 + 1] = *volts;
                }
                branch += 1;
            }
            Element::OpAmp { .. } => {
                // Whatever current its output must give, so that its
                // inputs are at one voltage; none goes into them.
                if let Some(out) = c {
                    system[out * m + branch] += 1.0;
                }
                if let Some(plus) = a {
                    system[branch * m + plus] += 1.0;
                }
                if let Some(minus) = b {
                    system[branch * m + minus] -= 1.0;
                }
                branch += 1;
            }
        }
    }

    let solved = match inverse(&system, m) {
        Ok(solved) => solved,
        Err(at) => {
            let what = if at < nodes.len() {
                format!(
                    "the node {} is held by nothing the live engine can solve for: an op-amp \
                     with no feedback, a node with no way to ground, or two sources across \
                     one another",
                    nodes[at]
                )
            } else {
                let named: Vec<&str> = deck
                    .elements
                    .iter()
                    .filter(|element| {
                        matches!(element, Element::Source { .. } | Element::OpAmp { .. })
                    })
                    .map(Element::name)
                    .collect();
                format!(
                    "the current of {} cannot be solved for: an op-amp with no feedback, or \
                     two sources across one another",
                    named[at - nodes.len()]
                )
            };
            return Err(vec![what]);
        }
    };

    // The unknowns from the state and from the input.
    let by_state = product(&solved, &from_state, m, m, states);
    let by_input = product(&solved, &from_input, m, m, 2);
    let width = states + 2;
    let mut whole = vec![0.0; (states + 1) * width];
    let next_state = product(&to_state, &by_state, states, m, states);
    let next_input = product(&to_state, &by_input, states, m, 2);
    for row in 0..states {
        for column in 0..states {
            whole[row * width + column] = next_state[row * states + column];
        }
        whole[row * width + row] += keeps[row];
        whole[row * width + states] = next_input[row * 2];
        whole[row * width + states + 1] = next_input[row * 2 + 1];
    }
    for column in 0..states {
        whole[states * width + column] = by_state[output * states + column];
    }
    whole[states * width + states] = by_input[output * 2];
    whole[states * width + states + 1] = by_input[output * 2 + 1];

    // What a change of the variable resistances does to all that.
    let mut across_t = vec![0.0; m * variables];
    for row in 0..variables {
        for column in 0..m {
            across_t[column * variables + row] = across[row * m + column];
        }
    }
    let spread = product(&solved, &across_t, m, m, variables);
    let mut left = product(&to_state, &spread, states, m, variables);
    left.extend_from_slice(&spread[output * variables..(output + 1) * variables]);
    let seen = product(&across, &solved, variables, m, m);
    let right_state = product(&seen, &from_state, variables, m, states);
    let right_input = product(&seen, &from_input, variables, m, 2);
    let mut right = vec![0.0; variables * width];
    for row in 0..variables {
        for column in 0..states {
            right[row * width + column] = right_state[row * states + column];
        }
        right[row * width + states] = right_input[row * 2];
        right[row * width + states + 1] = right_input[row * 2 + 1];
    }
    let between = product(&seen, &across_t, variables, m, variables);

    let model = Compiled {
        rate: wanted.rate,
        states,
        variables,
        whole,
        left,
        right,
        between,
        nominal,
        controls,
    };
    if model
        .whole
        .iter()
        .chain(&model.left)
        .chain(&model.right)
        .chain(&model.between)
        .any(|x| !x.is_finite())
    {
        return Err(vec![
            "the circuit's equations gave numbers that are not finite".to_owned(),
        ]);
    }
    Ok(model)
}
