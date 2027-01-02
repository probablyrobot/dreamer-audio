//! From a deck to a compiled model: the circuit's equations written
//! once (modified nodal analysis, with each capacitor and inductor as
//! its trapezoidal companion), solved once, and what a control changes
//! kept apart as a low-rank update.

use std::collections::BTreeMap;

use crate::deck::{Deck, Element};
use crate::device::Part;
use crate::linear::{inverse, product};
use crate::model::{Compiled, Control, Law, OVER, Taper};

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
    /// How many steps the model makes for each: 1, 2, 4, 8 or 16.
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
    /// A winding that shares a core with others: its current is what
    /// the voltage across each winding of the core, its own among them,
    /// makes of it, by the inverse of their inductances, each `by` in
    /// one over henries.
    Wound {
        a: Option<usize>,
        b: Option<usize>,
        with: Vec<(Option<usize>, Option<usize>, f64)>,
    },
    /// A cut a step late: `b` at what `a` was, and what that takes
    /// out of `a` the step after.
    Late { a: Option<usize>, b: Option<usize> },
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
    /// A fixed current, out of `a` and into `b`.
    Current {
        a: Option<usize>,
        b: Option<usize>,
        amps: f64,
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

/// The windings on one core: their names, what each lies between, and
/// the inverse of their inductances, own and mutual, in one over
/// henries.
struct Core {
    names: Vec<String>,
    ends: Vec<(String, String)>,
    inverse: Vec<f64>,
}

/// The cores of a netlist: the inductors its couplings join, each
/// group with the inverse of its inductances. The mutual inductance of
/// two windings is their coupling times the root of the product of
/// their own; two that no coupling names share nothing. A group whose
/// couplings no real core could have (more flux shared than there is)
/// is refused.
fn cores(deck: &Deck) -> Result<Vec<Core>, Vec<String>> {
    let mut problems = Vec::new();
    let inductor = |name: &str| {
        deck.elements.iter().find_map(|element| match element {
            Element::Inductor {
                name: has,
                a,
                b,
                henries,
            } if has == name => Some((a.clone(), b.clone(), *henries)),
            _ => None,
        })
    };
    let mut groups: Vec<Vec<String>> = Vec::new();
    for (name, one, other, _) in &deck.couplings {
        for wound in [one, other] {
            if inductor(wound).is_none() {
                problems.push(format!(
                    "{name} couples {wound}, and there is no such inductor"
                ));
            }
        }
        let at = |groups: &Vec<Vec<String>>, wound: &String| {
            groups.iter().position(|group| group.contains(wound))
        };
        match (at(&groups, one), at(&groups, other)) {
            (Some(a), Some(b)) if a != b => {
                let moved = groups.remove(a.max(b));
                groups[a.min(b)].extend(moved);
            }
            (Some(_), Some(_)) => {}
            (Some(a), None) => groups[a].push(other.clone()),
            (None, Some(b)) => groups[b].push(one.clone()),
            (None, None) => groups.push(vec![one.clone(), other.clone()]),
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let mut cores = Vec::new();
    for names in groups {
        let count = names.len();
        let wound: Vec<(String, String, f64)> =
            names.iter().filter_map(|name| inductor(name)).collect();
        let mut henries = vec![0.0; count * count];
        for (i, (_, _, own)) in wound.iter().enumerate() {
            henries[i * count + i] = *own;
        }
        for (_, one, other, share) in &deck.couplings {
            let (Some(i), Some(j)) = (
                names.iter().position(|name| name == one),
                names.iter().position(|name| name == other),
            ) else {
                continue;
            };
            let mutual = share * (wound[i].2 * wound[j].2).sqrt();
            henries[i * count + j] = mutual;
            henries[j * count + i] = mutual;
        }
        // A core that can be stores energy whatever the currents: its
        // inductances have a root, Cholesky's.
        let mut root = henries.clone();
        let mut real = true;
        for i in 0..count {
            for j in 0..=i {
                let mut sum = root[i * count + j];
                for k in 0..j {
                    sum -= root[i * count + k] * root[j * count + k];
                }
                if i == j {
                    real = real && sum > 0.0;
                    root[i * count + i] = sum.max(0.0).sqrt();
                } else {
                    root[i * count + j] = sum / root[j * count + j];
                }
            }
        }
        match inverse(&henries, count) {
            Ok(inverse) if real && inverse.iter().all(|x| x.is_finite()) => cores.push(Core {
                ends: wound.into_iter().map(|(a, b, _)| (a, b)).collect(),
                names,
                inverse,
            }),
            _ => problems.push(format!(
                "the windings {} share more flux than a core can give them: their couplings \
                 cannot all be so",
                names.join(", ")
            )),
        }
    }
    if problems.is_empty() {
        Ok(cores)
    } else {
        Err(problems)
    }
}

/// Two pairs of nodes: what a transistor's two junctions lie between.
type Pairs = [(usize, usize); 2];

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
/// A device is its ports here, and its series resistances: what its
/// junctions carry and hold is the runtime's to solve at each step.
pub fn compile(deck: &Deck, wanted: &Wanted) -> Result<Compiled, Vec<String>> {
    // As the circuit is; and where a node of it is held by nothing
    // linear, once more with each junction split (`device::HELD`),
    // which holds a node that only junctions hold: between two diodes
    // in series, or a transistor and one stacked on it. What is still
    // held by nothing then is refused as it was at first.
    match compile_held(deck, wanted, false) {
        Err((problems, true))
            if deck.elements.iter().any(|e| {
                matches!(
                    e,
                    Element::Diode { .. } | Element::Bipolar { .. } | Element::Jfet { .. }
                )
            }) =>
        {
            compile_held(deck, wanted, true).map_err(|_| problems)
        }
        other => other.map_err(|(problems, _)| problems),
    }
}

/// Compiles a deck, with each junction split or not. A refusal
/// says whether it was of a node nothing holds.
#[allow(clippy::too_many_lines)]
fn compile_held(deck: &Deck, wanted: &Wanted, held: bool) -> Result<Compiled, (Vec<String>, bool)> {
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
    let cores = cores(deck).map_err(|problems| (problems, false))?;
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
            Element::Inductor {
                name,
                a,
                b,
                henries,
            } => match cores.iter().find(|core| core.names.contains(name)) {
                None => stamps.push(Stamp::Storage {
                    a: place(a),
                    b: place(b),
                    value: *henries,
                    capacitor: false,
                }),
                Some(core) => {
                    let at = core.names.iter().position(|one| one == name).unwrap_or(0);
                    let count = core.names.len();
                    stamps.push(Stamp::Wound {
                        a: place(a),
                        b: place(b),
                        with: core
                            .ends
                            .iter()
                            .enumerate()
                            .map(|(other, (a, b))| {
                                (place(a), place(b), core.inverse[at * count + other])
                            })
                            .collect(),
                    });
                }
            },
            Element::Late { name, a, b } => {
                branches.push(name);
                stamps.push(Stamp::Late {
                    a: place(a),
                    b: place(b),
                });
            }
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
            Element::Current { a, b, amps, .. } => stamps.push(Stamp::Current {
                a: place(a),
                b: place(b),
                amps: *amps,
            }),
            Element::Behaved {
                a,
                b,
                reads,
                written,
                ..
            } => {
                // Each voltage it reads; its current goes with the
                // first, and nothing with the rest.
                for (at, (from, to)) in reads.iter().enumerate() {
                    stamps.push(Stamp::Port {
                        a: place(from),
                        b: place(to),
                        from: if at == 0 { place(a) } else { None },
                        to: if at == 0 { place(b) } else { None },
                        sign: 1.0,
                    });
                }
                ports += reads.len();
                devices.push(crate::device::Device::Behaved(*written));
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
                let mut part = match Part::of(letter, name, card) {
                    Ok(part) => part,
                    Err(problem) => {
                        problems.push(problem);
                        continue;
                    }
                };
                if held {
                    match &mut part.device {
                        crate::device::Device::Diode(diode) => diode.shunt = crate::device::HELD,
                        crate::device::Device::Bipolar(q) => q.shunt = crate::device::HELD,
                        crate::device::Device::Jfet(j) => j.shunt = crate::device::HELD,
                        crate::device::Device::Behaved(_) => {}
                    }
                }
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
                // A junction that is split has the other half here: a
                // diode's between its two pins, a transistor's from the
                // middle pin (base, gate) to each of the others.
                let halves: (f64, &[(usize, usize)]) = match &part.device {
                    crate::device::Device::Diode(diode) => (diode.shunt, &[(0, 1)]),
                    crate::device::Device::Bipolar(q) => (q.shunt, &[(1, 2), (1, 0)]),
                    crate::device::Device::Jfet(j) => (j.shunt, &[(1, 2), (1, 0)]),
                    crate::device::Device::Behaved(_) => (0.0, &[]),
                };
                if halves.0 > 0.0 {
                    for (a, b) in halves.1 {
                        stamps.push(Stamp::Conductance {
                            a: inner[*a],
                            b: inner[*b],
                            siemens: halves.0,
                        });
                    }
                }
                let size = part.device.size();
                // The junctions: what each voltage is across, and where
                // each current goes.
                let (sign, across, through): (f64, Pairs, Pairs) = match part.device {
                    crate::device::Device::Diode(_) => (1.0, [(0, 1); 2], [(0, 1); 2]),
                    crate::device::Device::Bipolar(q) => {
                        (q.sign, [(1, 2), (1, 0)], [(0, 2), (1, 2)])
                    }
                    crate::device::Device::Jfet(j) => (j.sign, [(1, 2), (1, 0)], [(0, 2), (1, 2)]),
                    crate::device::Device::Behaved(_) => continue,
                };
                for n in 0..size {
                    stamps.push(Stamp::Port {
                        a: inner[across[n].0],
                        b: inner[across[n].1],
                        from: inner[through[n].0],
                        to: inner[through[n].1],
                        sign,
                    });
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
        return Err((problems, false));
    };
    if !problems.is_empty() {
        return Err((problems, false));
    }
    let states = stamps
        .iter()
        .map(|stamp| match stamp {
            Stamp::Storage { .. } | Stamp::Wound { .. } => 1,
            Stamp::Late { .. } => 2,
            _ => 0,
        })
        .sum::<usize>();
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
            Stamp::Wound { a, b, with } => {
                // As an inductor, with the voltage across every winding
                // of the core where an inductor has its own: the
                // current from a to b is half a step times `by` times
                // each voltage, plus the state, and the next state is
                // twice that of the voltages, plus the state.
                for (plus, minus, by) in with {
                    let g = step / 2.0 * by;
                    for (row, sign) in [(a, 1.0), (b, -1.0)] {
                        let Some(row) = row else { continue };
                        if let Some(plus) = plus {
                            system[row * m + plus] += sign * g;
                        }
                        if let Some(minus) = minus {
                            system[row * m + minus] -= sign * g;
                        }
                    }
                    if let Some(plus) = plus {
                        pick[state * m + plus] += 2.0 * g;
                    }
                    if let Some(minus) = minus {
                        pick[state * m + minus] -= 2.0 * g;
                    }
                }
                if let Some(a) = a {
                    from[a * columns + state] -= 1.0;
                }
                if let Some(b) = b {
                    from[b * columns + state] += 1.0;
                }
                keeps[state] = 1.0;
                state += 1;
            }
            Stamp::Late { a, b } => {
                // Two things kept from a step to the next: the voltage
                // of `a`, which `b` is held at, and the current that
                // holding takes, which leaves `a`.
                branch_of(&mut system, *b, None, branch);
                from[branch * columns + state] = 1.0;
                if let Some(a) = a {
                    pick[state * m + a] = 1.0;
                    from[a * columns + state + 1] += 1.0;
                }
                pick[(state + 1) * m + branch] = 1.0;
                state += 2;
                branch += 1;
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
            Stamp::Current { a, b, amps } => {
                if let Some(a) = a {
                    from[a * columns + states + 1] -= amps;
                }
                if let Some(b) = b {
                    from[b * columns + states + 1] += amps;
                }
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
                // A node of a part's own, behind its series resistance,
                // is said as the part's: nobody drew `d2#0`.
                let said = match nodes[at].split_once('#') {
                    Some((part, _)) => format!("a node inside {}", part.to_uppercase()),
                    None => format!("the node {}", nodes[at]),
                };
                format!(
                    "{said} is held by nothing the live engine can solve for: an op-amp \
                     with no feedback, a node with no way to ground, two sources across one \
                     another, or a node that only devices hold, as between two diodes in \
                     series or a transistor and one stacked on it"
                )
            } else {
                format!(
                    "the current of {} cannot be solved for: an op-amp with no feedback, or \
                     two sources across one another",
                    branches[at - nodes.len()]
                )
            };
            return Err((vec![what], at < nodes.len()));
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
        return Err((
            vec!["the circuit's equations gave numbers that are not finite".to_owned()],
            false,
        ));
    }
    model.fits().map_err(|why| (vec![why], false))?;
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
