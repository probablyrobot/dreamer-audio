//! From a deck to a compiled model: the circuit's equations written
//! once (modified nodal analysis, with each capacitor and inductor as
//! its trapezoidal companion), solved once, and what a control changes
//! kept apart as a low-rank update.

use std::collections::BTreeMap;

use crate::deck::{Deck, Element};
use crate::device::Part;
use crate::linear::{inverse, product};
use crate::model::{Compiled, Control, Law, OVER, Taper};
use crate::runtime::Runtime;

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
    /// How many steps the model makes for each: 1, 2, 4 or 8.
    pub over: usize,
    /// The node whose voltage is the output.
    pub output: String,
    pub knobs: Vec<Knob>,
}

impl Wanted {
    /// The same with other controls.
    #[must_use]
    pub fn with(mut self, knobs: Vec<Knob>) -> Self {
        self.knobs = knobs;
        self
    }
}

/// The conductance a switch's contact has in the model's fixed part: a
/// kilohm, between closed and open, so that neither is far from it.
const SWITCH_NOMINAL: f64 = 1e-3;

/// A current is taken to have nothing to do with a voltage when what
/// it does to it is less than this share of the most any current does.
const NOTHING: f64 = 1e-7;

/// One thing written into the circuit's equations, between unknowns
/// that are placed. A node that is ground has no place.
enum Stamp {
    Conductance {
        a: Option<usize>,
        b: Option<usize>,
        siemens: f64,
    },
    Variable {
        a: Option<usize>,
        b: Option<usize>,
        index: usize,
    },
    /// A capacitor or an inductor as its trapezoidal companion.
    Storage {
        a: Option<usize>,
        b: Option<usize>,
        value: f64,
        capacitor: bool,
    },
    Source {
        a: Option<usize>,
        b: Option<usize>,
        volts: f64,
        driven: bool,
    },
    Follower {
        a: Option<usize>,
        b: Option<usize>,
        terms: Vec<(Option<usize>, f64)>,
        volts: f64,
    },
    Transconductance {
        a: Option<usize>,
        b: Option<usize>,
        plus: Option<usize>,
        minus: Option<usize>,
        siemens: f64,
    },
    Nullor {
        plus: Option<usize>,
        minus: Option<usize>,
        out: Option<usize>,
    },
    /// One voltage a device is asked at, from `a` to `b`, and one
    /// current it gives, out of `from` and into `to`, both counted as
    /// its polarity has them.
    Port {
        a: Option<usize>,
        b: Option<usize>,
        from: Option<usize>,
        to: Option<usize>,
        sign: f64,
    },
}

/// The groups devices are solved in: `depends[a][b]` says that a
/// voltage of `a` is moved by a current of `b`. Devices that move each
/// other, directly or round a ring, are one group; a group comes after
/// every group it depends on.
fn groups(depends: &[Vec<bool>]) -> Vec<Vec<usize>> {
    struct Search<'a> {
        depends: &'a [Vec<bool>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on_stack: Vec<bool>,
        stack: Vec<usize>,
        next: usize,
        out: Vec<Vec<usize>>,
    }
    impl Search<'_> {
        fn visit(&mut self, v: usize) {
            self.index[v] = Some(self.next);
            self.low[v] = self.next;
            self.next += 1;
            self.stack.push(v);
            self.on_stack[v] = true;
            for w in 0..self.depends.len() {
                if w == v || !self.depends[v][w] {
                    continue;
                }
                match self.index[w] {
                    None => {
                        self.visit(w);
                        self.low[v] = self.low[v].min(self.low[w]);
                    }
                    Some(index) if self.on_stack[w] => self.low[v] = self.low[v].min(index),
                    Some(_) => {}
                }
            }
            if Some(self.low[v]) == self.index[v] {
                let mut group = Vec::new();
                while let Some(w) = self.stack.pop() {
                    self.on_stack[w] = false;
                    group.push(w);
                    if w == v {
                        break;
                    }
                }
                group.sort_unstable();
                self.out.push(group);
            }
        }
    }
    let n = depends.len();
    let mut search = Search {
        depends,
        index: vec![None; n],
        low: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        next: 0,
        out: Vec::new(),
    };
    for v in 0..n {
        if search.index[v].is_none() {
            search.visit(v);
        }
    }
    search.out
}

/// Compiles a deck. What cannot be is said in sentences: an element the
/// engine does not play, a control whose element is not in the netlist,
/// a node that nothing holds.
///
/// A device's capacitances are the ones it has with the circuit at
/// rest, so a circuit with devices is compiled twice: once to find its
/// rest, and again with what the junctions hold there.
pub fn compile(deck: &Deck, wanted: &Wanted) -> Result<Compiled, Vec<String>> {
    let first = build(deck, wanted, None)?;
    if first.devices.is_empty() {
        return Ok(first);
    }
    let runtime = Runtime::new(first.clone());
    if !runtime.rested() {
        return Ok(first);
    }
    let mut second = build(deck, wanted, Some(runtime.voltages()))?;
    second.at_rest = true;
    Ok(second)
}

/// A deck compiled with its devices' junctions at no voltage: what a
/// model of it is whatever its rest.
pub fn unrested(deck: &Deck, wanted: &Wanted) -> Result<Compiled, Vec<String>> {
    build(deck, wanted, None)
}

/// Compiles a deck with its devices' junctions at some voltages, or at
/// none.
#[allow(clippy::too_many_lines)]
fn build(deck: &Deck, wanted: &Wanted, rest: Option<&[f64]>) -> Result<Compiled, Vec<String>> {
    let mut problems: Vec<String> = deck
        .refused
        .iter()
        .map(|(name, why)| format!("{name} is {why}"))
        .collect();
    if !(wanted.rate >= 1.0 && wanted.rate.is_finite()) {
        problems.push("a model needs a rate of samples a second".to_owned());
    }
    if !OVER.contains(&wanted.over) {
        problems.push(format!(
            "a model steps once, twice, four or eight times a sample, not {} times",
            wanted.over
        ));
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
    // source, each voltage that follows others and each ideal op-amp's
    // output.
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
    let mut stamps: Vec<Stamp> = Vec::new();
    let mut branches: Vec<&str> = Vec::new();
    let mut devices = Vec::new();
    // Where each device's voltages are among all the devices'.
    let mut ports = 0;
    for element in &deck.elements {
        match element {
            Element::Resistor { name, a, b, ohms } => {
                let (a, b) = (place(a), place(b));
                stamps.push(match variable.get(name) {
                    Some(index) => Stamp::Variable {
                        a,
                        b,
                        index: *index,
                    },
                    None => Stamp::Conductance {
                        a,
                        b,
                        siemens: 1.0 / ohms,
                    },
                });
            }
            Element::Capacitor { a, b, farads, .. } => stamps.push(Stamp::Storage {
                a: place(a),
                b: place(b),
                value: *farads,
                capacitor: true,
            }),
            Element::Inductor { a, b, henries, .. } => stamps.push(Stamp::Storage {
                a: place(a),
                b: place(b),
                value: *henries,
                capacitor: false,
            }),
            Element::Source {
                name,
                a,
                b,
                volts,
                driven,
            } => {
                branches.push(name);
                stamps.push(Stamp::Source {
                    a: place(a),
                    b: place(b),
                    volts: *volts,
                    driven: *driven,
                });
            }
            Element::Follower {
                name,
                a,
                b,
                terms,
                volts,
            } => {
                branches.push(name);
                stamps.push(Stamp::Follower {
                    a: place(a),
                    b: place(b),
                    terms: terms.iter().map(|(node, by)| (place(node), *by)).collect(),
                    volts: *volts,
                });
            }
            Element::Transconductance {
                a,
                b,
                plus,
                minus,
                siemens,
                ..
            } => stamps.push(Stamp::Transconductance {
                a: place(a),
                b: place(b),
                plus: place(plus),
                minus: place(minus),
                siemens: *siemens,
            }),
            Element::OpAmp {
                name,
                plus,
                minus,
                out,
            } => {
                branches.push(name);
                stamps.push(Stamp::Nullor {
                    plus: place(plus),
                    minus: place(minus),
                    out: place(out),
                });
            }
            Element::Diode { name, model, .. }
            | Element::Bipolar { name, model, .. }
            | Element::Jfet { name, model, .. } => {
                let (letter, pins): (char, [&String; 3]) = match element {
                    Element::Diode { a, b, .. } => ('d', [a, b, b]),
                    Element::Bipolar { c, b, e, .. } => ('q', [c, b, e]),
                    Element::Jfet { d, g, s, .. } => ('j', [d, g, s]),
                    _ => continue,
                };
                let Some(card) = deck.models.get(model) else {
                    problems.push(format!("{name}'s model {model} is not in the netlist"));
                    continue;
                };
                let part = match Part::of(letter, name, card) {
                    Ok(part) => part,
                    Err(problem) => {
                        problems.push(problem);
                        continue;
                    }
                };
                // Each pin, behind the resistance in series with it.
                let mut inner = [None; 3];
                for (at, pin) in pins.iter().enumerate() {
                    let outer = place(pin);
                    inner[at] = if part.series[at] > 0.0 {
                        let within = place(&format!("{name}#{at}"));
                        stamps.push(Stamp::Conductance {
                            a: outer,
                            b: within,
                            siemens: 1.0 / part.series[at],
                        });
                        within
                    } else {
                        outer
                    };
                }
                let size = part.device.size();
                let at_rest = rest.map_or(&[][..], |rest| &rest[ports..ports + size]);
                let held = part.capacitances(at_rest);
                // The junctions: what each voltage is across, and where
                // each current goes.
                let (sign, across, through): (f64, [(usize, usize); 2], [(usize, usize); 2]) =
                    match part.device {
                        crate::device::Device::Diode(_) => (1.0, [(0, 1); 2], [(0, 1); 2]),
                        crate::device::Device::Bipolar(q) => {
                            (q.sign, [(1, 2), (1, 0)], [(0, 2), (1, 2)])
                        }
                        crate::device::Device::Jfet(j) => {
                            (j.sign, [(1, 2), (1, 0)], [(0, 2), (1, 2)])
                        }
                    };
                for n in 0..size {
                    stamps.push(Stamp::Port {
                        a: inner[across[n].0],
                        b: inner[across[n].1],
                        from: inner[through[n].0],
                        to: inner[through[n].1],
                        sign,
                    });
                    // A capacitance too small to be one is still a
                    // state, so that both compilations have the same.
                    if part
                        .capacitances(&[])
                        .get(n)
                        .is_some_and(|zero| *zero > 0.0)
                    {
                        stamps.push(Stamp::Storage {
                            a: inner[across[n].0],
                            b: inner[across[n].1],
                            value: held[n].max(1e-18),
                            capacitor: true,
                        });
                    }
                }
                ports += size;
                devices.push(part.device);
            }
        }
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
    let states = stamps
        .iter()
        .filter(|stamp| matches!(stamp, Stamp::Storage { .. }))
        .count();
    let m = nodes.len() + branches.len();
    let variables = nominal.len();
    #[allow(clippy::cast_precision_loss)]
    let step = 1.0 / (wanted.rate * wanted.over as f64);
    let (rows, columns) = (states + 1 + ports, states + 2 + ports);

    // `system` times the unknowns is `from` times the state, the input,
    // a one and the devices' currents.
    let mut system = vec![0.0; m * m];
    let mut from = vec![0.0; m * columns];
    // The next state, the output and the devices' voltages are `pick`
    // times the unknowns, and for a state `keeps` times itself besides.
    let mut pick = vec![0.0; rows * m];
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
    // A branch: its current leaves `a` and enters `b`, and its row is
    // begun with the voltage from `a` to `b`.
    let branch_of = |system: &mut [f64], a: Option<usize>, b: Option<usize>, branch: usize| {
        if let Some(a) = a {
            system[a * m + branch] += 1.0;
            system[branch * m + a] += 1.0;
        }
        if let Some(b) = b {
            system[b * m + branch] -= 1.0;
            system[branch * m + b] -= 1.0;
        }
    };
    let (mut state, mut branch, mut port) = (0, nodes.len(), 0);
    pick[states * m + output] = 1.0;
    for stamp in &stamps {
        match stamp {
            Stamp::Conductance { a, b, siemens } => conductance(&mut system, *a, *b, *siemens),
            Stamp::Variable { a, b, index } => {
                conductance(&mut system, *a, *b, nominal[*index]);
                if let Some(a) = a {
                    across[index * m + a] += 1.0;
                }
                if let Some(b) = b {
                    across[index * m + b] -= 1.0;
                }
            }
            Stamp::Storage {
                a,
                b,
                value,
                capacitor,
            } => {
                // The current from a to b is `g` times the voltage
                // across, less the state for a capacitor and plus it for
                // an inductor; the next state is twice `g` times the
                // voltage, less the state or plus it.
                let g = if *capacitor {
                    2.0 * value / step
                } else {
                    step / (2.0 * value)
                };
                let sign = if *capacitor { 1.0 } else { -1.0 };
                conductance(&mut system, *a, *b, g);
                if let Some(a) = a {
                    from[a * columns + state] += sign;
                    pick[state * m + a] += 2.0 * g;
                }
                if let Some(b) = b {
                    from[b * columns + state] -= sign;
                    pick[state * m + b] -= 2.0 * g;
                }
                keeps[state] = -sign;
                state += 1;
            }
            Stamp::Source {
                a,
                b,
                volts,
                driven,
            } => {
                branch_of(&mut system, *a, *b, branch);
                if *driven {
                    from[branch * columns + states] = 1.0;
                } else {
                    from[branch * columns + states + 1] = *volts;
                }
                branch += 1;
            }
            Stamp::Follower { a, b, terms, volts } => {
                branch_of(&mut system, *a, *b, branch);
                for (node, by) in terms {
                    if let Some(node) = node {
                        system[branch * m + node] -= by;
                    }
                }
                from[branch * columns + states + 1] = *volts;
                branch += 1;
            }
            Stamp::Transconductance {
                a,
                b,
                plus,
                minus,
                siemens,
            } => {
                for (row, sign) in [(a, 1.0), (b, -1.0)] {
                    let Some(row) = row else { continue };
                    if let Some(plus) = plus {
                        system[row * m + plus] += sign * siemens;
                    }
                    if let Some(minus) = minus {
                        system[row * m + minus] -= sign * siemens;
                    }
                }
            }
            Stamp::Nullor { plus, minus, out } => {
                // Whatever current its output must give, so that its
                // inputs are at one voltage; none goes into them.
                if let Some(out) = out {
                    system[out * m + branch] += 1.0;
                }
                if let Some(plus) = plus {
                    system[branch * m + plus] += 1.0;
                }
                if let Some(minus) = minus {
                    system[branch * m + minus] -= 1.0;
                }
                branch += 1;
            }
            Stamp::Port {
                a,
                b,
                from: out_of,
                to,
                sign,
            } => {
                let row = states + 1 + port;
                if let Some(a) = a {
                    pick[row * m + a] += sign;
                }
                if let Some(b) = b {
                    pick[row * m + b] -= sign;
                }
                let column = states + 2 + port;
                if let Some(out_of) = out_of {
                    from[out_of * columns + column] -= sign;
                }
                if let Some(to) = to {
                    from[to * columns + column] += sign;
                }
                port += 1;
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
                format!(
                    "the current of {} cannot be solved for: an op-amp with no feedback, or \
                     two sources across one another",
                    branches[at - nodes.len()]
                )
            };
            return Err(vec![what]);
        }
    };

    // The unknowns from the state, the input and the currents; then
    // what is wanted of them.
    let by = product(&solved, &from, m, m, columns);
    let mut whole = product(&pick, &by, rows, m, columns);
    for row in 0..states {
        whole[row * columns + row] += keeps[row];
    }

    // What a change of the variable resistances does to all that.
    let mut across_t = vec![0.0; m * variables];
    for row in 0..variables {
        for column in 0..m {
            across_t[column * variables + row] = across[row * m + column];
        }
    }
    let spread = product(&solved, &across_t, m, m, variables);
    let left = product(&pick, &spread, rows, m, variables);
    let seen = product(&across, &solved, variables, m, m);
    let right = product(&seen, &from, variables, m, columns);
    let between = product(&seen, &across_t, variables, m, variables);

    // Which devices move which: a current that does next to nothing to
    // a voltage is taken to do nothing to it.
    let mut first = Vec::new();
    let mut at = 0;
    for device in &devices {
        first.push(at);
        at += device.size();
    }
    let moved = |voltage: usize, current: usize| -> f64 {
        whole[(states + 1 + voltage) * columns + states + 2 + current].abs()
    };
    let mut depends = vec![vec![false; devices.len()]; devices.len()];
    for (a, one) in devices.iter().enumerate() {
        for voltage in first[a]..first[a] + one.size() {
            let most = (0..ports).fold(0.0_f64, |most, current| most.max(moved(voltage, current)));
            for (b, other) in devices.iter().enumerate() {
                if (first[b]..first[b] + other.size())
                    .any(|current| moved(voltage, current) > NOTHING * most)
                {
                    depends[a][b] = true;
                }
            }
        }
    }
    let blocks = groups(&depends);

    let model = Compiled {
        rate: wanted.rate,
        over: wanted.over,
        states,
        variables,
        devices,
        blocks,
        at_rest: false,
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

#[cfg(test)]
mod tests {
    use super::groups;

    #[test]
    fn devices_that_move_each_other_are_one_group_and_come_after_what_moves_them() {
        // 0 and 2 move each other; both are moved by 1; 3 is moved by 2.
        let mut depends = vec![vec![false; 4]; 4];
        for (a, b) in [(0, 2), (2, 0), (0, 1), (2, 1), (3, 2), (0, 0), (3, 3)] {
            depends[a][b] = true;
        }
        assert_eq!(groups(&depends), [vec![1], vec![0, 2], vec![3]]);
        assert_eq!(groups(&[]), Vec::<Vec<usize>>::new());
    }
}
